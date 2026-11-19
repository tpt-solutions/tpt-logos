//! Proof logging for Tier 3 (`cargo logos verify`).
//!
//! When `LOGOS_PROOF_LOG` points at a file, every discharge appends one
//! tab-separated record to a *per-process* log file next to it
//! (`<name>.<pid>.log`). Cargo compiles crates in parallel, and two rustc
//! processes appending to one file can interleave partial writes; one file per
//! process keeps every record intact. `cargo-logos` clears the previous logs
//! before running and aggregates them afterwards.
//!
//! A `FAIL` record always makes the CLI exit nonzero, even if rustc somehow
//! succeeded.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Status vocabulary shared with the CLI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProofStatus {
    Passed,
    Cached,
    Failed,
    Skipped,
}

impl ProofStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ProofStatus::Passed => "PASS",
            ProofStatus::Cached => "CACHE",
            ProofStatus::Failed => "FAIL",
            ProofStatus::Skipped => "SKIP",
        }
    }
}

/// The per-process log file for a configured base path.
pub fn process_log_path(base: &Path) -> PathBuf {
    let mut path = base.as_os_str().to_os_string();
    path.push(format!(".{}.log", std::process::id()));
    PathBuf::from(path)
}

/// The directory that contains a log file.
///
/// `Path::parent` returns `Some("")` for a bare file name such as
/// `logos-proofs.log`. That empty path is not a usable directory, so such
/// bases resolve to the current directory instead.
fn log_parent(base: &Path) -> &Path {
    match base.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// Append a proof record if logging is enabled. Errors are ignored: logging
/// must never influence whether verification succeeds or fails.
pub fn record(status: ProofStatus, label: &str, detail: &str) {
    let Some(base) = std::env::var_os("LOGOS_PROOF_LOG") else {
        return;
    };
    if base.is_empty() {
        return;
    }
    let path = process_log_path(Path::new(&base));
    let _ = std::fs::create_dir_all(log_parent(&path));
    let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    else {
        return;
    };
    let detail = detail.replace(['\n', '\r', '\t'], " ");
    let _ = writeln!(file, "{}\t{}\t{}", status.as_str(), label, detail);
}

/// Every log file belonging to `base`: the base itself (legacy/manual use) and
/// all `<base>.<pid>.log` files.
pub fn log_files(base: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if base.is_file() {
        files.push(base.to_path_buf());
    }
    let parent = log_parent(base);
    let Some(name) = base.file_name() else {
        return files;
    };
    let prefix = format!("{}.", name.to_string_lossy());
    let Ok(entries) = std::fs::read_dir(parent) else {
        return files;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        if file_name.starts_with(&prefix) && file_name.ends_with(".log") && entry.path().is_file() {
            files.push(entry.path());
        }
    }
    files
}

/// Remove the base log and every per-process log. Missing files are ignored.
pub fn clear(base: &Path) {
    for path in log_files(base) {
        let _ = std::fs::remove_file(path);
    }
}

/// Read and concatenate all log files belonging to `base`.
pub fn collect(base: &Path) -> String {
    let mut contents = String::new();
    for path in log_files(base) {
        if let Ok(text) = std::fs::read_to_string(path) {
            contents.push_str(&text);
            if !text.ends_with('\n') {
                contents.push('\n');
            }
        }
    }
    contents
}

/// A parsed proof log.
#[derive(Clone, Debug, Default)]
pub struct ProofSummary {
    pub passed: usize,
    pub cached: usize,
    pub failed: usize,
    pub skipped: usize,
    pub failed_labels: Vec<String>,
}

impl ProofSummary {
    pub fn total(&self) -> usize {
        self.passed + self.cached + self.failed + self.skipped
    }

    pub fn is_success(&self) -> bool {
        self.failed == 0
    }
}

/// Parse a proof log written by [`record`].
pub fn summarise(contents: &str) -> ProofSummary {
    let mut summary = ProofSummary::default();
    for line in contents.lines() {
        let mut fields = line.splitn(3, '\t');
        let Some(status) = fields.next() else {
            continue;
        };
        let label = fields.next().unwrap_or("<unknown>");
        match status {
            "PASS" => summary.passed += 1,
            "CACHE" => summary.cached += 1,
            "FAIL" => {
                summary.failed += 1;
                summary.failed_labels.push(label.to_string());
            }
            "SKIP" => summary.skipped += 1,
            _ => {}
        }
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarises_records() {
        let text = "PASS\trefine:create\t\nCACHE\trefine:other\tcached\nFAIL\trewrite:dist\tnot equal\nSKIP\tx\tunsupported\n";
        let summary = summarise(text);
        assert_eq!(summary.passed, 1);
        assert_eq!(summary.cached, 1);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.skipped, 1);
        assert_eq!(summary.total(), 4);
        assert!(!summary.is_success());
        assert_eq!(summary.failed_labels, vec!["rewrite:dist"]);
    }

    fn temp_dir(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "tpt-logos-proof-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .subsec_nanos()
        ))
    }

    #[test]
    fn bare_log_filenames_use_the_current_directory() {
        assert_eq!(log_parent(Path::new("proof.log")), Path::new("."));
        assert_eq!(
            log_parent(Path::new("target").join("proof.log").as_path()),
            Path::new("target")
        );
    }

    #[test]
    fn collects_per_process_logs_without_interleaving() {
        let dir = temp_dir("collect");
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.join("proof.log");
        std::fs::write(dir.join("proof.log.11.log"), "PASS\ta\tok\n").unwrap();
        std::fs::write(dir.join("proof.log.22.log"), "FAIL\tb\tbad\n").unwrap();
        std::fs::write(dir.join("unrelated.log"), "PASS\tc\tignored\n").unwrap();

        let summary = summarise(&collect(&base));
        assert_eq!(summary.passed, 1);
        assert_eq!(summary.failed, 1);
        assert_eq!(summary.total(), 2);

        clear(&base);
        assert!(log_files(&base).is_empty());
        assert!(dir.join("unrelated.log").is_file());
        let _ = std::fs::remove_dir_all(dir);
    }
}
