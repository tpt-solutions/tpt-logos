//! A small, synchronous Z3 IPC wrapper.
//!
//! The engine spawns a local `z3` binary for each uncached query, writes an
//! SMT-LIB v2 script to stdin and parses the first `sat` / `unsat` / `unknown`
//! line. There is no long-lived solver process and no FFI: the wrapper is easy
//! to audit and cannot leak memory into the compiler.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Grace period after the soft timeout before the child process is killed.
const HARD_KILL_GRACE: Duration = Duration::from_secs(1);

/// Poll interval for the process watchdog. Small enough to keep the kill close
/// to the deadline, large enough not to spin.
const WATCHDOG_POLL: Duration = Duration::from_millis(5);

/// Successful `z3 -version` results, keyed by executable path. A compiler
/// process expands many macros; probing once per process turns N subprocess
/// spawns into one.
static PROBED_VERSIONS: OnceLock<Mutex<BTreeMap<PathBuf, String>>> = OnceLock::new();

/// The solver's verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SatStatus {
    Sat,
    Unsat,
    Unknown(String),
}

impl SatStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            SatStatus::Sat => "sat",
            SatStatus::Unsat => "unsat",
            SatStatus::Unknown(_) => "unknown",
        }
    }

    /// Parse the first status line of solver output.
    pub fn parse(output: &str) -> Option<Self> {
        for line in output.lines() {
            let line = line.trim();
            if line == "unsat" {
                return Some(SatStatus::Unsat);
            }
            if line == "sat" {
                return Some(SatStatus::Sat);
            }
            if line == "unknown" {
                return Some(SatStatus::Unknown(String::new()));
            }
            if let Some(reason) = line.strip_prefix("unknown ") {
                return Some(SatStatus::Unknown(reason.trim().to_string()));
            }
        }
        None
    }
}

/// Configuration for a solver invocation.
#[derive(Clone, Debug)]
pub struct Z3Config {
    /// Path to the `z3` executable.
    pub path: PathBuf,
    /// Per-query timeout passed to Z3 as `-t:<ms>` (Z3 interprets this in
    /// milliseconds). A watchdog also kills the process if it is still running
    /// after `timeout + 1s`, so a stuck solver cannot hang the build.
    pub timeout: Duration,
}

impl Z3Config {
    /// Resolve `z3` from `LOGOS_Z3_PATH` or `PATH` and read the timeout. This
    /// does *not* start a solver process; call [`Z3Config::validated_version`]
    /// before relying on the binary.
    pub fn discover() -> Result<Self, Z3Error> {
        let timeout = std::env::var("LOGOS_Z3_TIMEOUT_MS")
            .ok()
            .and_then(|raw| raw.parse::<u64>().ok())
            .filter(|ms| *ms > 0)
            .map(Duration::from_millis)
            .unwrap_or(Duration::from_millis(5000));

        let path = match std::env::var_os("LOGOS_Z3_PATH") {
            Some(path) if !path.is_empty() => PathBuf::from(path),
            _ => PathBuf::from(if cfg!(windows) { "z3.exe" } else { "z3" }),
        };

        Ok(Self { path, timeout })
    }

    /// Verify that the configured binary exists and responds to `-version`.
    pub fn probe(&self) -> Result<String, Z3Error> {
        let output = Command::new(&self.path)
            .arg("-version")
            .stdin(Stdio::null())
            .output()
            .map_err(|error| Z3Error::NotFound {
                path: self.path.clone(),
                detail: error.to_string(),
            })?;
        if !output.status.success() {
            return Err(Z3Error::NotFound {
                path: self.path.clone(),
                detail: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            });
        }
        let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Ok(version)
    }

    /// Probe at most once per process for this executable path. Successful
    /// versions are memoized; failures are not, so a fixed installation is
    /// picked up without restarting the compiler.
    pub fn validated_version(&self) -> Result<String, Z3Error> {
        let cache = PROBED_VERSIONS.get_or_init(|| Mutex::new(BTreeMap::new()));
        {
            let cache = cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(version) = cache.get(&self.path) {
                return Ok(version.clone());
            }
        }
        let version = self.probe()?;
        let mut cache = cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cache.insert(self.path.clone(), version.clone());
        Ok(version)
    }
}

/// The result of one solver call.
#[derive(Clone, Debug)]
pub struct SolverOutput {
    pub status: SatStatus,
    pub stdout: String,
    pub stderr: String,
    pub elapsed: Duration,
}

/// Errors produced by the SMT bridge. Every variant is converted into a
/// fail-closed compile error by the macros.
#[derive(Debug)]
pub enum Z3Error {
    NotFound { path: PathBuf, detail: String },
    Spawn { path: PathBuf, detail: String },
    Io(String),
    Timeout { elapsed: Duration },
    Protocol { stdout: String, stderr: String },
}

impl std::fmt::Display for Z3Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Z3Error::NotFound { path, detail } => write!(
                f,
                "could not run Z3 at `{}` ({detail}).\n\
                 tpt-logos is fail-closed: install Z3 and make it available on PATH, \
                 or set LOGOS_Z3_PATH to the executable.\n\
                 Windows: `scoop install z3` or download from https://github.com/Z3Prover/z3/releases\n\
                 macOS: `brew install z3`\n\
                 Debian/Ubuntu: `apt-get install z3`",
                path.display()
            ),
            Z3Error::Spawn { path, detail } => write!(
                f,
                "failed to spawn Z3 at `{}`: {detail}",
                path.display()
            ),
            Z3Error::Io(detail) => write!(f, "Z3 IPC error: {detail}"),
            Z3Error::Timeout { elapsed } => write!(
                f,
                "Z3 did not answer within {:?}; the proof is fail-closed. \
                 Increase LOGOS_Z3_TIMEOUT_MS or simplify the predicates.",
                elapsed
            ),
            Z3Error::Protocol { stdout, stderr } => write!(
                f,
                "Z3 returned no sat/unsat/unknown status.\nstdout:\n{stdout}\nstderr:\n{stderr}"
            ),
        }
    }
}

impl std::error::Error for Z3Error {}

/// Run a complete SMT-LIB script and return the parsed verdict.
///
/// Z3's `:timeout`/`-t` is only advisory: a solver stuck inside a C call may
/// ignore it. The watchdog kills the child after `config.timeout + 1s`, so a
/// pathological query becomes a fail-closed `Timeout` error instead of a hung
/// compiler.
pub fn run_script(config: &Z3Config, script: &str) -> Result<SolverOutput, Z3Error> {
    let started = Instant::now();
    let timeout_ms = config.timeout.as_millis().max(1).to_string();

    let mut child = Command::new(&config.path)
        .arg("-in")
        .arg("-smt2")
        .arg(format!("-t:{timeout_ms}"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                Z3Error::NotFound {
                    path: config.path.clone(),
                    detail: error.to_string(),
                }
            } else {
                Z3Error::Spawn {
                    path: config.path.clone(),
                    detail: error.to_string(),
                }
            }
        })?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| Z3Error::Io("could not open Z3 stdin".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| Z3Error::Io("could not open Z3 stdout".into()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| Z3Error::Io("could not open Z3 stderr".into()))?;

    // Write and read concurrently with waiting. The script is small, but a
    // stuck child must not block us on a full pipe.
    let script = script.to_string();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(script.as_bytes());
        let _ = stdin.flush();
        // Dropping stdin sends EOF, which makes Z3 exit after check-sat.
    });
    let out_reader = std::thread::spawn(move || read_pipe(stdout));
    let err_reader = std::thread::spawn(move || read_pipe(stderr));

    let deadline = started + config.timeout + HARD_KILL_GRACE;
    let mut timed_out = false;
    let status: Option<ExitStatus> = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                std::thread::sleep(WATCHDOG_POLL);
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = writer.join();
                let _ = out_reader.join();
                let _ = err_reader.join();
                return Err(Z3Error::Io(format!("waiting for Z3: {error}")));
            }
        }
    };

    let _ = writer.join();
    let stdout = out_reader.join().unwrap_or_default();
    let stderr = err_reader.join().unwrap_or_default();
    let elapsed = started.elapsed();

    if timed_out || status.is_none() {
        return Err(Z3Error::Timeout { elapsed });
    }

    match SatStatus::parse(&stdout) {
        Some(status) => Ok(SolverOutput {
            status,
            stdout,
            stderr,
            elapsed,
        }),
        None => Err(Z3Error::Protocol { stdout, stderr }),
    }
}

fn read_pipe(mut pipe: impl Read) -> String {
    let mut bytes = Vec::new();
    let _ = pipe.read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Best-effort extraction of a model from `(get-model)` output.
///
/// Z3 prints either `(model ...)` (older versions) or a bare
/// `((define-fun ...) ...)` block (newer versions), so handle both.
pub fn parse_model(output: &str) -> Option<String> {
    if let Some(start) = output.find("(model") {
        return Some(output[start..].trim().to_string());
    }
    let mut model = String::new();
    let mut started = false;
    for line in output.lines() {
        let trimmed = line.trim();
        if !started {
            if trimmed == "(" || trimmed.starts_with("(define-fun") {
                started = true;
                model.push_str(line);
                model.push('\n');
            }
        } else {
            model.push_str(line);
            model.push('\n');
        }
    }
    let model = model.trim();
    if model.is_empty() {
        None
    } else {
        Some(model.to_string())
    }
}

/// Human-readable Z3 path for diagnostics.
pub fn describe_path(path: &Path) -> String {
    let mut text = OsString::from(path.as_os_str());
    if text.is_empty() {
        text = OsString::from("<unset>");
    }
    text.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status_lines() {
        assert_eq!(SatStatus::parse("sat\n"), Some(SatStatus::Sat));
        assert_eq!(SatStatus::parse("unsat\n"), Some(SatStatus::Unsat));
        assert_eq!(
            SatStatus::parse("unknown (incomplete)\n"),
            Some(SatStatus::Unknown("(incomplete)".into()))
        );
        assert_eq!(SatStatus::parse("error"), None);
    }

    #[test]
    fn solves_when_z3_is_available() {
        let Ok(config) = Z3Config::discover() else {
            eprintln!("skipping: z3 not installed");
            return;
        };
        if config.probe().is_err() {
            eprintln!("skipping: z3 not installed");
            return;
        }
        let script = "(set-logic ALL)\n(declare-const x Int)\n(assert (> x 3))\n(check-sat)\n";
        let result = run_script(&config, script).unwrap();
        assert_eq!(result.status, SatStatus::Sat);

        let script = "(set-logic ALL)\n(declare-const x Int)\n(assert (> x 3))\n(assert (< x 1))\n(check-sat)\n";
        let result = run_script(&config, script).unwrap();
        assert_eq!(result.status, SatStatus::Unsat);
    }

    #[test]
    fn discover_does_not_start_a_process() {
        // A non-existent path must still resolve: discovery is just path and
        // timeout resolution now. The failure surfaces on validation.
        let config = Z3Config {
            path: PathBuf::from("tpt-logos-no-such-z3"),
            timeout: Duration::from_millis(100),
        };
        assert!(config.probe().is_err());
        assert!(config.validated_version().is_err());
    }
}
