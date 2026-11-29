//! `cargo logos doctor` — check the local Z3 install, configuration files and
//! cache before a verification run.
//!
//! Every check reports one of `ok`, `warn` or `fail`. Warnings describe a
//! configuration that still builds but is probably not what the user intended
//! (a malformed `logos.consts` line, a disabled cache, an unparsable timeout).
//! Failures describe a configuration that cannot verify anything (Z3 missing).
//!
//! Doctor is read-only: it never rewrites files or touches the cache.

use std::fs;
use std::path::{Path, PathBuf};

use clap::Args;
use tpt_logos_core::cache::{target_directory_for, QueryCache};
use tpt_logos_core::consts::parse_int;
use tpt_logos_core::Z3Config;

#[derive(Debug, Args)]
pub struct DoctorArgs {
    /// Path to Cargo.toml (defaults to the nearest manifest from the current
    /// directory).
    #[arg(long, value_name = "PATH")]
    manifest_path: Option<PathBuf>,

    /// Exit nonzero when a warning is reported.
    #[arg(long)]
    strict: bool,
}

#[derive(Default)]
struct Report {
    failures: usize,
    warnings: usize,
}

impl Report {
    fn ok(&self, label: &str, detail: impl AsRef<str>) {
        println!("  ok    {label}: {}", detail.as_ref());
    }

    fn warn(&mut self, label: &str, detail: impl AsRef<str>) {
        self.warnings += 1;
        println!("  warn  {label}: {}", detail.as_ref());
    }

    fn fail(&mut self, label: &str, detail: impl AsRef<str>) {
        self.failures += 1;
        println!("  fail  {label}: {}", detail.as_ref());
    }
}

pub fn run(args: DoctorArgs) -> i32 {
    let mut report = Report::default();

    let Some(manifest) = resolve_manifest(args.manifest_path.as_deref()) else {
        eprintln!(
            "cargo logos doctor: no Cargo.toml found in {} or its parents",
            std::env::current_dir()
                .map(|dir| dir.display().to_string())
                .unwrap_or_else(|_| ".".to_string())
        );
        return 1;
    };
    let manifest_dir = manifest
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    println!("cargo logos doctor: checking {}", manifest_dir.display());
    report.ok("manifest", manifest.display().to_string());

    check_package(&manifest, &manifest_dir, &mut report);
    check_z3(&mut report);
    check_pointer_width(&manifest_dir, &mut report);
    check_consts(&manifest_dir, &mut report);
    check_caps(&manifest_dir, &mut report);
    check_cache_and_annotations(&manifest, &manifest_dir, &mut report);
    check_environment(&mut report);

    if report.failures > 0 {
        eprintln!(
            "cargo logos doctor: {} failure(s), {} warning(s)",
            report.failures, report.warnings
        );
        return 1;
    }
    if report.warnings > 0 {
        println!(
            "cargo logos doctor: 0 failure(s), {} warning(s)",
            report.warnings
        );
        if args.strict {
            return 1;
        }
        return 0;
    }
    println!("cargo logos doctor: 0 failure(s), 0 warning(s)");
    0
}

/// Walk up from the given path (or the current directory) until a `Cargo.toml`
/// is found, mirroring Cargo's own manifest discovery.
fn resolve_manifest(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit {
        let candidate = if path.is_dir() {
            path.join("Cargo.toml")
        } else {
            path.to_path_buf()
        };
        return candidate.is_file().then_some(candidate);
    }
    let mut dir = std::env::current_dir().ok()?;
    loop {
        let candidate = dir.join("Cargo.toml");
        if candidate.is_file() {
            return Some(candidate);
        }
        if !dir.pop() {
            return None;
        }
    }
}

/// The package name (or a virtual-workspace note) and whether a `tpt-logos`
/// dependency is declared.
fn check_package(manifest: &Path, manifest_dir: &Path, report: &mut Report) {
    let text = match fs::read_to_string(manifest) {
        Ok(text) => text,
        Err(error) => {
            report.warn(
                "package",
                format!("could not read {}: {error}", manifest.display()),
            );
            return;
        }
    };
    match package_name(&text) {
        Some(name) => {
            report.ok("package", &name);
            if name == "tpt-logos" {
                report.ok("dependency", "this crate is the tpt-logos facade");
            } else if declares_dependency(&text) {
                report.ok("dependency", "tpt-logos is declared in Cargo.toml");
            } else {
                report.warn(
                    "dependency",
                    "no `tpt-logos` dependency found; add it with `cargo add tpt-logos`",
                );
            }
        }
        None => {
            let name = manifest_dir
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "<unknown>".to_string());
            report.ok(
                "package",
                format!(
                    "{name} (virtual workspace; run doctor inside a member crate for \
                     dependency and annotation checks)"
                ),
            );
        }
    }
}

pub(crate) fn package_name(text: &str) -> Option<String> {
    let mut in_package = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if in_package {
            if let Some(rest) = line.strip_prefix("name") {
                if let Some(value) = rest.trim_start().strip_prefix('=') {
                    let value = value.trim();
                    let value = value.strip_prefix('"').unwrap_or(value);
                    let value = value.split('"').next().unwrap_or(value);
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

pub(crate) fn declares_dependency(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.trim();
        line.starts_with("tpt-logos ")
            || line.starts_with("tpt-logos=")
            || line == "tpt-logos"
            || line.starts_with("[dependencies.tpt-logos]")
            || line.starts_with("[dev-dependencies.tpt-logos]")
            || line.contains("package = \"tpt-logos\"")
            || line.contains("package=\"tpt-logos\"")
    })
}

fn check_z3(report: &mut Report) {
    match Z3Config::discover() {
        Ok(config) => match config.probe() {
            Ok(version) => report.ok("Z3", format!("{} ({version})", config.path.display())),
            Err(error) => report.fail("Z3", error.to_string()),
        },
        Err(error) => report.fail("Z3", error.to_string()),
    }

    match std::env::var("LOGOS_Z3_TIMEOUT_MS") {
        Err(_) => report.ok("Z3 timeout", "5000 ms (default)"),
        Ok(raw) => match raw.trim().parse::<u64>() {
            Ok(ms) if ms > 0 => report.ok("Z3 timeout", format!("{ms} ms")),
            _ => report.warn(
                "Z3 timeout",
                format!(
                    "LOGOS_Z3_TIMEOUT_MS=`{raw}` is not a positive integer; \
                     the engine falls back to 5000 ms"
                ),
            ),
        },
    }
}

fn check_pointer_width(manifest_dir: &Path, report: &mut Report) {
    match crate::target::resolve(manifest_dir, None, &[]) {
        Ok(resolved) => report.ok("pointer width", resolved.description),
        Err(error) => report.fail("pointer width", error),
    }
}

fn check_consts(manifest_dir: &Path, report: &mut Report) {
    let path = manifest_dir.join("logos.consts");
    if !path.exists() {
        report.ok(
            "logos.consts",
            "not present (optional; predicates can use the built-in integer limits)",
        );
        return;
    }
    let (count, problems) = inspect_consts(&path);
    if problems.is_empty() {
        report.ok(
            "logos.consts",
            format!("{count} constant(s) parsed from {}", path.display()),
        );
    } else {
        report.warn(
            "logos.consts",
            format!(
                "{count} constant(s) parsed, {} malformed line(s): {}",
                problems.len(),
                problems.join("; ")
            ),
        );
    }
}

/// Mirror the engine's parser and report lines it would silently skip.
fn inspect_consts(path: &Path) -> (usize, Vec<String>) {
    let Ok(text) = fs::read_to_string(path) else {
        return (0, vec![format!("could not read {}", path.display())]);
    };
    let mut count = 0;
    let mut problems = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let Some((name, value)) = line.split_once('=') else {
            problems.push(format!("line {} is missing `=`", index + 1));
            continue;
        };
        if name.trim().is_empty() {
            problems.push(format!("line {} has an empty name", index + 1));
            continue;
        }
        if parse_int(value.trim()).is_none() {
            problems.push(format!(
                "line {} value `{}` is not a decimal, 0x-hex or signed integer",
                index + 1,
                value.trim()
            ));
            continue;
        }
        count += 1;
    }
    (count, problems)
}

fn check_caps(manifest_dir: &Path, report: &mut Report) {
    let path = manifest_dir.join("logos.caps");
    if !path.exists() {
        report.ok(
            "logos.caps",
            "not present (optional; the built-in READ/WRITE/READ_WRITE/EXEC/ADMIN policy applies)",
        );
        return;
    }
    let (count, problems) = inspect_caps(&path);
    if problems.is_empty() {
        report.ok(
            "logos.caps",
            format!("{count} capability set(s) parsed from {}", path.display()),
        );
    } else {
        report.warn(
            "logos.caps",
            format!(
                "{count} capability set(s) parsed, {} malformed line(s): {}",
                problems.len(),
                problems.join("; ")
            ),
        );
    }
}

fn inspect_caps(path: &Path) -> (usize, Vec<String>) {
    let Ok(text) = fs::read_to_string(path) else {
        return (0, vec![format!("could not read {}", path.display())]);
    };
    let mut count = 0;
    let mut problems = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let Some((name, rights)) = line.split_once('=') else {
            problems.push(format!("line {} is missing `=`", index + 1));
            continue;
        };
        if name.trim().is_empty() {
            problems.push(format!("line {} has an empty name", index + 1));
            continue;
        }
        if rights.split(',').all(|right| right.trim().is_empty()) {
            problems.push(format!("line {} declares no rights", index + 1));
            continue;
        }
        count += 1;
    }
    (count, problems)
}

fn check_cache_and_annotations(manifest: &Path, manifest_dir: &Path, report: &mut Report) {
    let cache = QueryCache::at(target_directory_for(manifest_dir));
    let cache_root =
        std::path::absolute(cache.root()).unwrap_or_else(|_| cache.root().to_path_buf());
    let entries = fs::read_dir(cache.root())
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "txt"))
                .count()
        })
        .unwrap_or(0);
    if cache.enabled() {
        report.ok(
            "cache",
            format!("{entries} verdict(s) at {}", cache_root.display()),
        );
    } else {
        report.warn(
            "cache",
            format!(
                "disabled by the environment; {} verdict(s) would be reused when enabled",
                entries
            ),
        );
    }

    let text = fs::read_to_string(manifest).unwrap_or_default();
    let name = package_name(&text);
    let is_facade = name.as_deref() == Some("tpt-logos");
    if name.is_none() || (!is_facade && !declares_dependency(&text)) {
        return;
    }
    let annotations: usize = ["src", "examples", "tests", "benches"]
        .iter()
        .map(|dir| count_annotations(&manifest_dir.join(dir)))
        .sum();
    if annotations > 0 {
        report.ok(
            "annotations",
            format!("{annotations} tpt-logos attribute(s) found in src/examples/tests/benches"),
        );
    } else {
        report.warn(
            "annotations",
            "no `refine`, `prove_archon` or `rewrite` attributes found in \
             src/examples/tests/benches",
        );
    }
}

/// Count macro attributes in the crate source. This is deliberately a cheap
/// textual count: doctor only wants to tell the user whether anything will be
/// verified, not build a full AST.
fn count_annotations(dir: &Path) -> usize {
    fn walk(dir: &Path, total: &mut usize, budget: &mut usize) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if *budget == 0 {
                return;
            }
            let path = entry.path();
            if path.is_dir() {
                walk(&path, total, budget);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                *budget -= 1;
                if let Ok(text) = fs::read_to_string(&path) {
                    *total += text.matches("refine(").count();
                    *total += text.matches("prove_archon(").count();
                    *total += text.matches("rewrite(").count();
                    *total += text.matches("#[rewrite]").count();
                }
            }
        }
    }
    let mut total = 0;
    let mut budget = 10_000;
    walk(dir, &mut total, &mut budget);
    total
}

fn check_environment(report: &mut Report) {
    const KEYS: &[&str] = &[
        "LOGOS_Z3_PATH",
        "LOGOS_Z3_TIMEOUT_MS",
        "LOGOS_NO_CACHE",
        "LOGOS_CACHE",
        "LOGOS_EVE_PRUNE",
        "LOGOS_ORACLE_CMD",
        "LOGOS_PROOF_LOG",
        "LOGOS_CAPS",
        "LOGOS_POINTER_WIDTH",
    ];
    let set: Vec<String> = KEYS
        .iter()
        .filter_map(|key| {
            std::env::var(key)
                .ok()
                .filter(|value| !value.is_empty())
                .map(|value| format!("{key}={value}"))
        })
        .collect();
    if set.is_empty() {
        report.ok("environment", "no LOGOS_* overrides set");
    } else {
        report.ok("environment", set.join(", "));
    }

    if std::env::var("LOGOS_NO_CACHE").is_ok() && std::env::var("LOGOS_CACHE").is_ok() {
        report.warn(
            "environment",
            "both LOGOS_NO_CACHE and LOGOS_CACHE are set; LOGOS_NO_CACHE wins",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_package_name() {
        let text = "[workspace]\nmembers = []\n\n[package]\nname = \"demo\"\nversion = \"0.1.0\"\n";
        assert_eq!(package_name(text).as_deref(), Some("demo"));
    }

    #[test]
    fn virtual_workspace_has_no_package_name() {
        assert!(package_name("[workspace]\nmembers = []\n").is_none());
    }

    #[test]
    fn detects_dependency_forms() {
        assert!(declares_dependency("[dependencies]\ntpt-logos = \"0.1\"\n"));
        assert!(declares_dependency(
            "[dependencies]\nlogos = { package = \"tpt-logos\" }\n"
        ));
        assert!(declares_dependency(
            "[dependencies.tpt-logos]\nversion = \"0.1\"\n"
        ));
        assert!(!declares_dependency("[dependencies]\nserde = \"1\"\n"));
    }

    #[test]
    fn flags_malformed_const_lines() {
        let dir = std::env::temp_dir().join(format!(
            "tpt-logos-doctor-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .subsec_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("logos.consts");
        fs::write(
            &path,
            "# comment\nMAX = 10\nHEX = 0x20\nBAD = nope\nBROKEN\n",
        )
        .unwrap();
        let (count, problems) = inspect_consts(&path);
        assert_eq!(count, 2);
        assert_eq!(problems.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }
}
