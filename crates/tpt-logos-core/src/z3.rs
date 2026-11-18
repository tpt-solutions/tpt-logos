//! A small, synchronous Z3 IPC wrapper.
//!
//! The engine spawns a local `z3` binary for each uncached query, writes an
//! SMT-LIB v2 script to stdin and parses the first `sat` / `unsat` / `unknown`
//! line. There is no long-lived solver process and no FFI: the wrapper is easy
//! to audit and cannot leak memory into the compiler.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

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
    /// milliseconds). This is a *soft* timeout: it aborts the current query but
    /// does not terminate a stuck process. A hard process watchdog is not
    /// implemented yet.
    pub timeout: Duration,
}

impl Z3Config {
    /// Discover `z3` from `LOGOS_Z3_PATH` or `PATH`.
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

        let config = Self { path, timeout };
        config.probe()?;
        Ok(config)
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

    {
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| Z3Error::Io("could not open Z3 stdin".into()))?;
        stdin
            .write_all(script.as_bytes())
            .map_err(|error| Z3Error::Io(format!("writing to Z3 stdin: {error}")))?;
        // Dropping stdin sends EOF, which makes Z3 exit after check-sat.
    }

    let output = child
        .wait_with_output()
        .map_err(|error| Z3Error::Io(format!("waiting for Z3: {error}")))?;
    let elapsed = started.elapsed();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();

    match SatStatus::parse(&stdout) {
        Some(status) => Ok(SolverOutput {
            status,
            stdout,
            stderr,
            elapsed,
        }),
        None => {
            // A hard timeout can kill Z3 before it prints anything.
            let timed_out = elapsed >= config.timeout
                && config.timeout > Duration::from_millis(10)
                && stderr.to_ascii_lowercase().contains("timeout");
            if timed_out {
                Err(Z3Error::Timeout { elapsed })
            } else {
                Err(Z3Error::Protocol { stdout, stderr })
            }
        }
    }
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
        let script = "(set-logic ALL)\n(declare-const x Int)\n(assert (> x 3))\n(check-sat)\n";
        let result = run_script(&config, script).unwrap();
        assert_eq!(result.status, SatStatus::Sat);

        let script = "(set-logic ALL)\n(declare-const x Int)\n(assert (> x 3))\n(assert (< x 1))\n(check-sat)\n";
        let result = run_script(&config, script).unwrap();
        assert_eq!(result.status, SatStatus::Unsat);
    }
}
