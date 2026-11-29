//! Resolve the pointer width of the target that `cargo logos verify` builds.
//!
//! A proc macro runs on the host but its expansion is compiled for the target,
//! so `usize`/`isize` bounds must use the target width. Cargo does not expose
//! `CARGO_CFG_TARGET_POINTER_WIDTH` to proc macros, so the CLI detects the
//! target and passes `LOGOS_POINTER_WIDTH` to the child `cargo check`.
//!
//! Sources, in precedence order:
//!
//! 1. `--target` on the `cargo logos verify` command line,
//! 2. `--target` forwarded to `cargo check` after `--`,
//! 3. `CARGO_BUILD_TARGET`,
//! 4. `[build] target` in the nearest `.cargo/config.toml` (or `config`),
//! 5. `LOGOS_POINTER_WIDTH` alone, when no target is configured.
//!
//! An unrecognised triple is an error: guessing the width could accept an
//! unsound overflow proof, so the user must set `LOGOS_POINTER_WIDTH`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use tpt_logos_core::PointerWidth;

/// The resolved width and a human-readable description for logs.
#[derive(Debug)]
pub struct Resolved {
    /// `None` means no target is configured; the macro uses the host width.
    pub width: Option<PointerWidth>,
    pub description: String,
}

/// Resolve the width for a verification run.
pub fn resolve(
    manifest_dir: &Path,
    cli_target: Option<&str>,
    cargo_args: &[OsString],
) -> Result<Resolved, String> {
    let explicit = PointerWidth::from_env_opt()?;

    let forwarded = target_from_args(cargo_args);
    if let (Some(cli), Some(forwarded)) = (cli_target, forwarded.as_deref()) {
        if cli != forwarded {
            return Err(format!(
                "`--target {cli}` conflicts with `--target {forwarded}` forwarded to cargo; \
                 pass the target in one place"
            ));
        }
    }
    let cli_target = cli_target.map(str::to_string).or(forwarded);

    let (triple, origin) = if let Some(triple) = cli_target {
        (Some(triple), "command line".to_string())
    } else if let Some(triple) = env_target() {
        (Some(triple), "CARGO_BUILD_TARGET".to_string())
    } else {
        match config_target(manifest_dir) {
            Some(Ok((triples, path))) => {
                (Some(triples.join(", ")), format!("{}", path.display()))
            }
            Some(Err(error)) => return Err(error),
            None => (None, String::new()),
        }
    };

    let Some(triple) = triple else {
        return match explicit {
            Some(width) => Ok(Resolved {
                width: Some(width),
                description: format!("LOGOS_POINTER_WIDTH={} ({width})", width.bits()),
            }),
            None => Ok(Resolved {
                width: None,
                description: format!("host default ({})", PointerWidth::host()),
            }),
        };
    };

    let width = width_for(&triple).map_err(|error| {
        format!("{error} (from {origin})")
    })?;
    if let Some(explicit) = explicit {
        if explicit != width {
            return Err(format!(
                "LOGOS_POINTER_WIDTH={} conflicts with target `{triple}` ({width}); \
                 remove the override or set it to {}",
                explicit.bits(),
                width.bits()
            ));
        }
    }
    Ok(Resolved {
        width: Some(width),
        description: format!("target `{triple}` ({width})"),
    })
}

/// Map one or more target triples to a single width.
fn width_for(triple: &str) -> Result<PointerWidth, String> {
    let mut widths = Vec::new();
    for target in triple.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        let width = PointerWidth::for_target(target).ok_or_else(|| {
            format!(
                "cannot determine the pointer width of target `{target}`; \
                 set LOGOS_POINTER_WIDTH to 16, 32 or 64"
            )
        })?;
        widths.push((target.to_string(), width));
    }
    let Some((_, first)) = widths.first() else {
        return Err("no target triple was provided".to_string());
    };
    if let Some((target, other)) = widths.iter().find(|(_, width)| width != first) {
        return Err(format!(
            "targets in one build have different pointer widths (`{}` is {}, `{}` is {}); \
             verify one target at a time",
            widths[0].0, widths[0].1, target, other
        ));
    }
    Ok(*first)
}

/// Find `--target <value>` or `--target=<value>` in forwarded cargo arguments.
pub fn target_from_args(args: &[OsString]) -> Option<String> {
    let mut found = None;
    let mut iter = args.iter().map(|arg| arg.to_string_lossy().into_owned());
    while let Some(arg) = iter.next() {
        if arg == "--target" {
            if let Some(value) = iter.next() {
                found = Some(value);
            }
        } else if let Some(value) = arg.strip_prefix("--target=") {
            found = Some(value.to_string());
        }
    }
    found.filter(|value| !value.trim().is_empty())
}

fn env_target() -> Option<String> {
    std::env::var("CARGO_BUILD_TARGET")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// The nearest `.cargo/config.toml` (or `config`) with a `[build] target`,
/// walking up from the manifest directory, then `$CARGO_HOME/config.toml`.
///
/// `None` means no config file declares a target; `Some(Err)` means the nearest
/// declaration is malformed.
fn config_target(manifest_dir: &Path) -> Option<Result<(Vec<String>, PathBuf), String>> {
    let mut dir = Some(manifest_dir);
    while let Some(current) = dir {
        for name in ["config.toml", "config"] {
            let path = current.join(".cargo").join(name);
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Some(targets) = parse_build_target(&text) {
                    return Some(targets.map(|targets| (targets, path)));
                }
            }
        }
        dir = current.parent();
    }

    let cargo_home = std::env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| {
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .map(|home| home.join(".cargo"))
    })?;
    for name in ["config.toml", "config"] {
        let path = cargo_home.join(name);
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Some(targets) = parse_build_target(&text) {
                return Some(targets.map(|targets| (targets, path)));
            }
        }
    }
    None
}

/// Parse `[build] target` from a Cargo config file.
///
/// Returns `None` when the file has no such key, `Some(Err)` when it is
/// malformed, and `Some(Ok(targets))` otherwise. The parser is deliberately
/// small: it only understands the one key it needs.
fn parse_build_target(text: &str) -> Option<Result<Vec<String>, String>> {
    let mut section = String::new();
    let mut lines = text.lines();
    while let Some(raw) = lines.next() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            section = line
                .trim_start_matches('[')
                .trim_end_matches(']')
                .trim()
                .to_string();
            continue;
        }
        if section != "build" {
            continue;
        }
        let Some(rest) = line.strip_prefix("target") else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(value) = rest.strip_prefix('=') else {
            continue;
        };
        let mut value = value.trim().to_string();
        while value.starts_with('[') && !value.contains(']') {
            let Some(next) = lines.next() else {
                return Some(Err("`build.target` array is not closed".to_string()));
            };
            value.push(' ');
            value.push_str(strip_comment(next).trim());
        }
        return Some(parse_target_value(&value));
    }
    None
}

fn parse_target_value(value: &str) -> Result<Vec<String>, String> {
    let mut targets = Vec::new();
    let mut chars = value.char_indices().peekable();
    while let Some((_, ch)) = chars.next() {
        if ch != '"' {
            continue;
        }
        let mut target = String::new();
        while let Some((_, ch)) = chars.next() {
            match ch {
                '\\' => {
                    if let Some((_, escaped)) = chars.next() {
                        target.push(escaped);
                    }
                }
                '"' => break,
                other => target.push(other),
            }
        }
        let target = target.trim().to_string();
        if !target.is_empty() && !targets.contains(&target) {
            targets.push(target);
        }
    }
    if targets.is_empty() {
        return Err(format!("`build.target` value `{value}` is not a quoted triple"));
    }
    Ok(targets)
}

/// Remove a trailing `#` comment, ignoring `#` inside quoted strings.
fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;
    for (index, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '#' if !in_string => return &line[..index],
            _ => {}
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn finds_forwarded_target() {
        assert_eq!(
            target_from_args(&args(&["--release", "--target", "aarch64-apple-darwin"])),
            Some("aarch64-apple-darwin".to_string())
        );
        assert_eq!(
            target_from_args(&args(&["--target=wasm32-unknown-unknown"])),
            Some("wasm32-unknown-unknown".to_string())
        );
        assert_eq!(target_from_args(&args(&["--target-dir", "out"])), None);
    }

    #[test]
    fn parses_string_target() {
        let parsed = parse_build_target("[build]\ntarget = \"i686-unknown-linux-gnu\"\n")
            .unwrap()
            .unwrap();
        assert_eq!(parsed, vec!["i686-unknown-linux-gnu".to_string()]);
    }

    #[test]
    fn parses_array_target() {
        let parsed = parse_build_target(
            "[build]\n# comment\ntarget = [\n  \"thumbv7em-none-eabihf\",\n]\n",
        )
        .unwrap()
        .unwrap();
        assert_eq!(parsed, vec!["thumbv7em-none-eabihf".to_string()]);
    }

    #[test]
    fn ignores_other_sections() {
        assert!(parse_build_target("[profile.release]\ntarget = \"x\"\n").is_none());
        assert!(parse_build_target("[build]\njobs = 4\n").is_none());
    }

    #[test]
    fn rejects_malformed_target() {
        assert!(parse_build_target("[build]\ntarget = 3\n").unwrap().is_err());
    }

    #[test]
    fn maps_targets_to_widths() {
        assert_eq!(width_for("x86_64-unknown-linux-gnu").unwrap().bits(), 64);
        assert_eq!(width_for("i686-unknown-linux-gnu").unwrap().bits(), 32);
        assert_eq!(width_for("msp430-none-elf").unwrap().bits(), 16);
        assert!(width_for("mystery-unknown").is_err());
    }

    #[test]
    fn rejects_mixed_width_targets() {
        let error = width_for("x86_64-unknown-linux-gnu, i686-unknown-linux-gnu").unwrap_err();
        assert!(error.contains("different pointer widths"), "{error}");
    }
}
