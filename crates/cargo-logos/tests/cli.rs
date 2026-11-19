//! End-to-end tests for the adoption subcommands.
//!
//! These run the real binary in a temporary crate. They deliberately avoid
//! `verify`: `init` and `doctor` do not need a successful proof, and doctor's
//! Z3 failure path is tested with an explicit missing executable.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "cargo-logos-{label}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .subsec_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cargo-logos"))
        .args(args)
        .output()
        .expect("cargo-logos should start")
}

fn manifest(name: &str) -> String {
    format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n"
    )
}

#[test]
fn init_scaffolds_and_is_idempotent() {
    let dir = temp_dir("init");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("Cargo.toml"), manifest("cli-smoke")).unwrap();
    fs::write(dir.join("src/lib.rs"), "// smoke\n").unwrap();

    let first = run(&[
        "logos".as_ref(),
        "init".as_ref(),
        "--path".as_ref(),
        dir.as_os_str(),
    ]);
    assert!(
        first.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&first.stderr)
    );

    for relative in [
        "logos.consts",
        "logos.caps",
        "examples/logos_quickstart.rs",
        ".github/workflows/logos.yml",
    ] {
        assert!(dir.join(relative).is_file(), "missing {relative}");
    }
    let updated = fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert!(
        updated.contains(&format!("tpt-logos = \"{}\"", env!("CARGO_PKG_VERSION"))),
        "dependency not inserted:\n{updated}"
    );

    let second = run(&[
        "logos".as_ref(),
        "init".as_ref(),
        "--path".as_ref(),
        dir.as_os_str(),
    ]);
    assert!(second.status.success());
    let after_second = fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    assert_eq!(updated, after_second, "init must be idempotent");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn init_refuses_a_virtual_workspace() {
    let dir = temp_dir("virtual");
    fs::write(dir.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();

    let output = run(&[
        "logos".as_ref(),
        "init".as_ref(),
        "--path".as_ref(),
        dir.as_os_str(),
    ]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("virtual workspace"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn doctor_fails_closed_when_z3_is_missing() {
    let dir = temp_dir("doctor");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("Cargo.toml"), manifest("doctor-smoke")).unwrap();
    fs::write(dir.join("src/lib.rs"), "// no annotations\n").unwrap();
    let missing_z3 = dir.join("missing-z3");

    let output = Command::new(env!("CARGO_BIN_EXE_cargo-logos"))
        .args([
            "logos".as_ref(),
            "doctor".as_ref(),
            "--manifest-path".as_ref(),
            dir.join("Cargo.toml").as_os_str(),
        ])
        .env("LOGOS_Z3_PATH", &missing_z3)
        .output()
        .expect("cargo-logos should start");
    assert!(!output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("fail  Z3"),
        "expected a Z3 failure, got:\n{stdout}"
    );

    let _ = fs::remove_dir_all(&dir);
}
