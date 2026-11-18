//! `cargo logos` — Tier 3 exhaustive verification.
//!
//! The subcommand runs `cargo check --workspace --all-targets` with caching and
//! oracle pruning disabled, collects the proof log written by the macros, and
//! fails if any obligation was not proved. This is the only place where the full
//! unguided pipeline runs; the local developer loop stays on Tier 1.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use clap::{Args, Parser, Subcommand};
use tpt_logos_core::cache::{target_directory_for, QueryCache};
use tpt_logos_core::proof::{clear, collect, summarise, ProofSummary};

#[derive(Debug, Parser)]
#[command(
    name = "cargo-logos",
    bin_name = "cargo",
    version,
    about = "Exhaustive compile-time verification for tpt-logos"
)]
struct Cli {
    #[command(subcommand)]
    command: CargoCommand,
}

#[derive(Debug, Subcommand)]
enum CargoCommand {
    /// tpt-logos verification commands.
    #[command(name = "logos")]
    Logos {
        #[command(subcommand)]
        command: LogosCommand,
    },
}

#[derive(Debug, Subcommand)]
enum LogosCommand {
    /// Run the full, uncached, unpruned verification pipeline.
    Verify(VerifyArgs),
    /// Manage the query cache.
    Cache(CacheArgs),
}

#[derive(Debug, Args)]
struct VerifyArgs {
    /// Path to Cargo.toml.
    #[arg(long, value_name = "PATH")]
    manifest_path: Option<PathBuf>,

    /// Verify only these packages (repeatable).
    #[arg(short = 'p', long = "package", value_name = "SPEC")]
    packages: Vec<String>,

    /// Keep the query cache (by default Tier 3 ignores it entirely).
    #[arg(long)]
    keep_cache: bool,

    /// Clean workspace artifacts first so every macro is re-expanded.
    #[arg(long)]
    clean: bool,

    /// Fail when no tpt-logos obligations were recorded at all.
    #[arg(long)]
    require_proofs: bool,

    /// Override the Z3 timeout for every obligation.
    #[arg(long, value_name = "MS")]
    z3_timeout_ms: Option<u64>,
}

#[derive(Debug, Args)]
struct CacheArgs {
    #[command(subcommand)]
    command: CacheCommand,
}

#[derive(Debug, Subcommand)]
enum CacheCommand {
    /// Remove all cached solver verdicts.
    Clean {
        /// Directory containing Cargo.toml (defaults to the current directory).
        #[arg(long, value_name = "PATH")]
        manifest_path: Option<PathBuf>,
    },
}

fn main() {
    // Cargo invokes `cargo-logos logos <args>`; running the binary directly
    // should also work as `cargo-logos <args>`.
    let mut args: Vec<OsString> = std::env::args_os().collect();
    if args.len() > 1 && args[1] != "logos" {
        args.insert(1, OsString::from("logos"));
    }
    let cli = Cli::parse_from(args);
    let code = match cli.command {
        CargoCommand::Logos { command } => match command {
            LogosCommand::Verify(args) => run_verify(args),
            LogosCommand::Cache(args) => run_cache(args),
        },
    };
    std::process::exit(code);
}

fn run_cache(args: CacheArgs) -> i32 {
    match args.command {
        CacheCommand::Clean { manifest_path } => {
            let manifest_dir = manifest_path
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf)
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            let cache = QueryCache::at(target_directory_for(&manifest_dir));
            match cache.clear() {
                Ok(removed) => {
                    println!(
                        "cargo logos: removed {removed} cached verdict(s) from {}",
                        cache.root().display()
                    );
                    0
                }
                Err(error) => {
                    eprintln!("cargo logos: could not clear cache: {error}");
                    1
                }
            }
        }
    }
}

fn run_verify(args: VerifyArgs) -> i32 {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let manifest_dir = args
        .manifest_path
        .as_deref()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let target_dir = target_directory_for(&manifest_dir);
    let proof_log = target_dir.join("logos-proofs.log");
    if let Some(parent) = proof_log.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    clear(&proof_log);

    if args.clean && !args.keep_cache {
        if let Err(error) = clean_workspace(&cargo, args.manifest_path.as_deref()) {
            eprintln!("cargo logos: warning: could not clean workspace artifacts: {error}");
        }
    }

    let mut command = Command::new(&cargo);
    command.arg("check").arg("--workspace").arg("--all-targets");
    if let Some(path) = &args.manifest_path {
        command.arg("--manifest-path").arg(path);
    }
    for package in &args.packages {
        command.arg("--package").arg(package);
    }

    // Tier 3: no cache (unless explicitly kept), no Tier 2 pruning, deterministic
    // proof log.
    if !args.keep_cache {
        command.env("LOGOS_NO_CACHE", "1");
    }
    command.env("LOGOS_EVE_PRUNE", "0");
    command.env("LOGOS_PROOF_LOG", &proof_log);
    if let Some(timeout) = args.z3_timeout_ms {
        command.env("LOGOS_Z3_TIMEOUT_MS", timeout.to_string());
    }

    eprintln!(
        "cargo logos verify: running exhaustive verification (cache disabled) in {}",
        manifest_dir.display()
    );
    let status = match command.status() {
        Ok(status) => status,
        Err(error) => {
            eprintln!("cargo logos: failed to run cargo: {error}");
            return 1;
        }
    };

    let contents = collect(&proof_log);
    let summary = summarise(&contents);
    print_summary(&summary, &proof_log);

    if !status.success() {
        eprintln!("cargo logos: `cargo check` failed");
        return 1;
    }
    if !summary.is_success() {
        eprintln!("cargo logos: one or more obligations failed");
        return 1;
    }
    if summary.total() == 0 {
        if args.require_proofs {
            eprintln!("cargo logos: no tpt-logos obligations were recorded");
            return 1;
        }
        eprintln!("cargo logos: warning: no tpt-logos obligations were recorded");
    }
    0
}

/// Clean artifacts for every workspace member except this CLI.
///
/// Tier 3 must re-expand macros; an incremental `cargo check` on an unchanged
/// workspace would otherwise reuse artifacts and record no proofs.
fn clean_workspace(cargo: &OsString, manifest_path: Option<&Path>) -> Result<(), String> {
    let mut metadata = Command::new(cargo);
    metadata.args(["metadata", "--no-deps", "--format-version", "1"]);
    if let Some(path) = manifest_path {
        metadata.arg("--manifest-path").arg(path);
    }
    let output = metadata
        .output()
        .map_err(|error| format!("cargo metadata failed to start: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let value: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("could not parse cargo metadata: {error}"))?;
    let mut names = Vec::new();
    if let Some(packages) = value.get("packages").and_then(serde_json::Value::as_array) {
        for package in packages {
            if let Some(name) = package.get("name").and_then(serde_json::Value::as_str) {
                if name != "cargo-logos" && !names.iter().any(|existing: &String| existing == name)
                {
                    names.push(name.to_string());
                }
            }
        }
    }
    if names.is_empty() {
        return Ok(());
    }
    let mut clean = Command::new(cargo);
    clean.arg("clean");
    if let Some(path) = manifest_path {
        clean.arg("--manifest-path").arg(path);
    }
    for name in &names {
        clean.arg("-p").arg(name);
    }
    let status = clean
        .status()
        .map_err(|error| format!("cargo clean failed to start: {error}"))?;
    if !status.success() {
        return Err("cargo clean returned a failure status".to_string());
    }
    Ok(())
}

fn print_summary(summary: &ProofSummary, path: &Path) {
    println!(
        "cargo logos: {} obligation(s): {} passed, {} cached, {} skipped, {} failed",
        summary.total(),
        summary.passed,
        summary.cached,
        summary.skipped,
        summary.failed
    );
    if !summary.failed_labels.is_empty() {
        println!("failed obligations:");
        for label in &summary.failed_labels {
            println!("  - {label}");
        }
    }
    println!("proof log: {}", path.display());
}
