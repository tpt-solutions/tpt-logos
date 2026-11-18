//! AST-fingerprint query cache.
//!
//! The cache lives under `target/logos-cache/v1/`. A cache entry records only
//! the solver verdict, keyed by the query fingerprint *and* the discovered Z3
//! version, so upgrading either Z3 or the engine invalidates old answers.
//!
//! Setting `LOGOS_NO_CACHE=1` (or `LOGOS_CACHE=0`) disables both reads and
//! writes; `cargo logos verify` does this for exhaustive CI runs.

use std::fs;
use std::path::{Path, PathBuf};

use crate::z3::SatStatus;

/// A filesystem-backed verdict cache.
#[derive(Clone, Debug)]
pub struct QueryCache {
    root: PathBuf,
    enabled: bool,
}

impl QueryCache {
    /// Create a cache rooted at the current crate's target directory.
    pub fn for_current_crate() -> Self {
        let manifest_dir = std::env::var_os("CARGO_MANIFEST_DIR")
            .map(PathBuf::from)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        Self::at(target_directory_for(&manifest_dir))
    }

    /// Create a cache at `<target>/logos-cache/v1`.
    pub fn at(target_dir: impl AsRef<Path>) -> Self {
        Self {
            root: target_dir.as_ref().join("logos-cache").join("v1"),
            enabled: cache_enabled(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Look up a verdict. Unreadable or malformed entries are treated as a miss
    /// (and never as a proof).
    pub fn get(&self, key: &str) -> Option<SatStatus> {
        if !self.enabled {
            return None;
        }
        let text = fs::read_to_string(self.root.join(format!("{key}.txt"))).ok()?;
        let first = text.lines().next()?.trim();
        match first {
            "sat" => Some(SatStatus::Sat),
            "unsat" => Some(SatStatus::Unsat),
            _ => None,
        }
    }

    /// Store a verdict. Only `sat`/`unsat` are cached; `unknown` must be
    /// re-queried and still fails closed.
    pub fn put(&self, key: &str, status: &SatStatus) {
        if !self.enabled {
            return;
        }
        if !matches!(status, SatStatus::Sat | SatStatus::Unsat) {
            return;
        }
        if fs::create_dir_all(&self.root).is_err() {
            return;
        }
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let body = format!("{}\nunix={timestamp}\n", status.as_str());
        let _ = fs::write(self.root.join(format!("{key}.txt")), body);
    }

    /// Remove every cached verdict. Returns the number of files removed.
    pub fn clear(&self) -> std::io::Result<usize> {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return Ok(0);
        };
        let mut removed = 0;
        for entry in entries.flatten() {
            if entry.path().is_file() && fs::remove_file(entry.path()).is_ok() {
                removed += 1;
            }
        }
        Ok(removed)
    }
}

/// Find the cargo target directory for a manifest directory.
///
/// Honors `CARGO_TARGET_DIR`, then walks up looking for the workspace root (the
/// outermost `Cargo.toml` containing a `[workspace]` table) and uses its
/// `target` directory. Falling back to the nearest existing `target` keeps
/// single-crate workspaces working. This avoids scattering
/// `crates/<member>/target/logos-cache` directories when a crate-local `target`
/// happens to exist.
pub fn target_directory_for(manifest_dir: &Path) -> PathBuf {
    if let Some(dir) = std::env::var_os("CARGO_TARGET_DIR") {
        return PathBuf::from(dir);
    }
    let mut current = Some(manifest_dir);
    let mut nearest_target: Option<PathBuf> = None;
    let mut workspace_target: Option<PathBuf> = None;
    while let Some(dir) = current {
        let candidate = dir.join("target");
        if nearest_target.is_none() && candidate.is_dir() {
            nearest_target = Some(candidate.clone());
        }
        let manifest = dir.join("Cargo.toml");
        if manifest.is_file() {
            let is_workspace_root = fs::read_to_string(&manifest)
                .map(|text| {
                    text.lines()
                        .any(|line| line.trim_start().starts_with("[workspace]"))
                })
                .unwrap_or(false);
            if is_workspace_root {
                workspace_target = Some(candidate);
                break;
            }
        }
        current = dir.parent();
    }
    workspace_target
        .or(nearest_target)
        .unwrap_or_else(|| manifest_dir.join("target"))
}

/// Whether caching is enabled by the environment.
pub fn cache_enabled() -> bool {
    if let Ok(value) = std::env::var("LOGOS_NO_CACHE") {
        if truthy(&value) {
            return false;
        }
    }
    if let Ok(value) = std::env::var("LOGOS_CACHE") {
        if !truthy(&value) {
            return false;
        }
    }
    true
}

fn truthy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_verdicts() {
        let dir = std::env::temp_dir().join(format!(
            "tpt-logos-cache-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .subsec_nanos()
        ));
        let cache = QueryCache::at(&dir);
        assert!(cache.get("k").is_none());
        cache.put("k", &SatStatus::Unsat);
        assert_eq!(cache.get("k"), Some(SatStatus::Unsat));
        cache.put("unknown", &SatStatus::Unknown("x".into()));
        assert!(cache.get("unknown").is_none());
        let removed = cache.clear().unwrap();
        assert_eq!(removed, 1);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn prefers_workspace_target_over_member_target() {
        if std::env::var_os("CARGO_TARGET_DIR").is_some() {
            return;
        }
        let root = std::env::temp_dir().join(format!(
            "tpt-logos-workspace-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .subsec_nanos()
        ));
        let member = root.join("crates").join("member");
        fs::create_dir_all(member.join("target")).unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/member\"]\n",
        )
        .unwrap();
        fs::write(member.join("Cargo.toml"), "[package]\nname = \"member\"\n").unwrap();

        assert_eq!(target_directory_for(&member), root.join("target"));
        let _ = fs::remove_dir_all(root);
    }
}
