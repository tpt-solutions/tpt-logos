//! Capability-based architectural immunity.
//!
//! Instead of simulating pointer arithmetic (Miri), tpt-logos verifies that the
//! capability token passed to an `unsafe` function *covers* the rights the
//! function needs. `tpt-archon` implements [`CapabilityContext`] with its kernel
//! model; the engine ships a conservative [`PolicyContext`] built from a
//! `logos.caps` file and `LOGOS_CAPS`, plus a [`MockCapabilityContext`] for
//! tests.
//!
//! Verification is fail-closed: an unknown capability is denied, never assumed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// A named capability and the rights it conveys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilitySet {
    pub name: String,
    pub rights: BTreeSet<String>,
}

impl CapabilitySet {
    pub fn new(
        name: impl Into<String>,
        rights: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            name: name.into(),
            rights: rights.into_iter().map(Into::into).collect(),
        }
    }
}

/// The result of checking a capability obligation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CapabilityVerdict {
    Granted { rights: Vec<String> },
    Denied { reason: String },
}

impl CapabilityVerdict {
    pub fn is_granted(&self) -> bool {
        matches!(self, CapabilityVerdict::Granted { .. })
    }
}

/// Pluggable capability model.
pub trait CapabilityContext {
    /// Check that `cap` conveys every right in `required` for `target`.
    fn check(&self, cap: &str, required: &[String], target: Option<&str>) -> CapabilityVerdict;
}

/// A static policy: capability name → rights.
#[derive(Clone, Debug, Default)]
pub struct PolicyContext {
    caps: BTreeMap<String, CapabilitySet>,
}

impl PolicyContext {
    /// A conservative built-in policy.
    pub fn builtin() -> Self {
        let mut context = Self::default();
        context.insert(CapabilitySet::new("READ", ["READ"]));
        context.insert(CapabilitySet::new("WRITE", ["WRITE"]));
        context.insert(CapabilitySet::new("READ_WRITE", ["READ", "WRITE"]));
        context.insert(CapabilitySet::new("EXEC", ["EXEC"]));
        context.insert(CapabilitySet::new(
            "ADMIN",
            ["READ", "WRITE", "EXEC", "ADMIN"],
        ));
        context
    }

    /// Built-ins plus `logos.caps` and `LOGOS_CAPS`.
    ///
    /// `logos.caps` lines look like `READ_WRITE = READ,WRITE`. `LOGOS_CAPS`
    /// uses the same syntax with `;` between entries:
    /// `READ_WRITE=READ,WRITE;AUDIT=READ`.
    pub fn from_environment() -> Self {
        let mut context = Self::builtin();
        if let Some(dir) = std::env::var_os("CARGO_MANIFEST_DIR") {
            context.load_file(Path::new(&dir).join("logos.caps"));
        }
        if let Ok(value) = std::env::var("LOGOS_CAPS") {
            for entry in value.split(';') {
                context.load_entry(entry);
            }
        }
        context
    }

    pub fn insert(&mut self, cap: CapabilitySet) {
        self.caps.insert(cap.name.clone(), cap);
    }

    /// Load a `NAME = RIGHT[,RIGHT]` file. Missing files are ignored.
    pub fn load_file(&mut self, path: impl AsRef<Path>) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
                continue;
            }
            self.load_entry(line);
        }
    }

    fn load_entry(&mut self, entry: &str) {
        let Some((name, rights)) = entry.split_once('=') else {
            return;
        };
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let rights: Vec<String> = rights
            .split(',')
            .map(str::trim)
            .filter(|right| !right.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if rights.is_empty() {
            return;
        }
        self.insert(CapabilitySet::new(name, rights));
    }

    pub fn get(&self, name: &str) -> Option<&CapabilitySet> {
        self.caps.get(name)
    }

    pub fn known(&self) -> Vec<&str> {
        self.caps.keys().map(String::as_str).collect()
    }
}

impl CapabilityContext for PolicyContext {
    fn check(&self, cap: &str, required: &[String], target: Option<&str>) -> CapabilityVerdict {
        let Some(set) = self.caps.get(cap) else {
            let known = self.known().join(", ");
            return CapabilityVerdict::Denied {
                reason: format!(
                    "unknown capability `{cap}` (known capabilities: {known}). \
                     Declare it in `logos.caps` or `LOGOS_CAPS`."
                ),
            };
        };
        let missing: Vec<&str> = required
            .iter()
            .map(String::as_str)
            .filter(|right| !set.rights.contains(*right))
            .collect();
        if !missing.is_empty() {
            let target = target.map(|t| format!(" for `{t}`")).unwrap_or_default();
            return CapabilityVerdict::Denied {
                reason: format!(
                    "capability `{cap}` does not cover required right(s) `{}`{target}; it grants `{}`",
                    missing.join(", "),
                    set.rights.iter().cloned().collect::<Vec<_>>().join(", ")
                ),
            };
        }
        CapabilityVerdict::Granted {
            rights: set.rights.iter().cloned().collect(),
        }
    }
}

/// A test/ecosystem mock that grants exactly the configured rights.
#[derive(Clone, Debug, Default)]
pub struct MockCapabilityContext {
    grants: BTreeMap<String, BTreeSet<String>>,
}

impl MockCapabilityContext {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn grant(
        &mut self,
        cap: impl Into<String>,
        rights: impl IntoIterator<Item = impl Into<String>>,
    ) -> &mut Self {
        self.grants
            .insert(cap.into(), rights.into_iter().map(Into::into).collect());
        self
    }
}

impl CapabilityContext for MockCapabilityContext {
    fn check(&self, cap: &str, required: &[String], _target: Option<&str>) -> CapabilityVerdict {
        match self.grants.get(cap) {
            Some(rights) => {
                if required.iter().all(|right| rights.contains(right)) {
                    CapabilityVerdict::Granted {
                        rights: rights.iter().cloned().collect(),
                    }
                } else {
                    CapabilityVerdict::Denied {
                        reason: format!("mock capability `{cap}` does not cover {required:?}"),
                    }
                }
            }
            None => CapabilityVerdict::Denied {
                reason: format!("mock capability `{cap}` was not granted"),
            },
        }
    }
}

/// Parse a comma-separated `requires = "READ,WRITE"` string.
pub fn parse_rights(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|right| !right.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_read_write_covers_both() {
        let context = PolicyContext::builtin();
        assert!(context
            .check("READ_WRITE", &parse_rights("READ,WRITE"), None)
            .is_granted());
        assert!(!context
            .check("READ", &parse_rights("WRITE"), None)
            .is_granted());
    }

    #[test]
    fn unknown_capability_is_denied() {
        let context = PolicyContext::builtin();
        let verdict = context.check("TELEPORT", &[], None);
        assert!(!verdict.is_granted());
        if let CapabilityVerdict::Denied { reason } = verdict {
            assert!(reason.contains("unknown capability"));
        }
    }

    #[test]
    fn mock_grants_configured_rights() {
        let mut context = MockCapabilityContext::new();
        context.grant("AUDIT", ["READ"]);
        assert!(context
            .check("AUDIT", &parse_rights("READ"), Some("buf"))
            .is_granted());
        assert!(!context
            .check("AUDIT", &parse_rights("WRITE"), None)
            .is_granted());
    }
}
