//! The Tier 2 neuro-symbolic pruning interface.
//!
//! `tpt-eve` (or any other oracle) can implement [`VerificationOracle`] to
//! discard irrelevant SMT assertions before Z3 sees them. Out-of-process
//! integration is available through [`CommandOracle`], driven by
//! `LOGOS_ORACLE_CMD`.
//!
//! Pruning is a *guide*, never an authority: an oracle may only remove
//! assertions it has been shown, and the reduced query must still receive the
//! expected solver verdict. When no oracle is configured the engine talks to Z3
//! directly (Tier 1).

use std::io::Write;
use std::process::{Command, Stdio};

use crate::engine::smt::SmtQuery;

/// The query handed to an oracle.
#[derive(Clone, Debug)]
pub struct SmtObligation {
    pub label: String,
    pub script: String,
    pub assertion_count: usize,
}

/// An oracle's recommendation.
#[derive(Clone, Debug, Default)]
pub struct OracleAdvice {
    /// `None` means "keep everything" (an explicit no-op).
    pub keep_assertions: Option<Vec<usize>>,
    pub note: Option<String>,
}

impl OracleAdvice {
    pub fn keep_all() -> Self {
        Self::default()
    }

    pub fn prune(indices: Vec<usize>) -> Self {
        Self {
            keep_assertions: Some(indices),
            note: None,
        }
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }
}

/// A pluggable pruner.
pub trait VerificationOracle {
    /// Stable oracle name for logs.
    fn name(&self) -> &str;

    /// Inspect an obligation and return pruning advice.
    fn prune(&mut self, obligation: &SmtObligation) -> Result<OracleAdvice, String>;
}

/// A [`VerificationOracle`] that shells out to an external process.
///
/// Protocol: the process receives the SMT-LIB script on stdin and prints one
/// line:
///
/// * `KEEP` — keep every assertion,
/// * `PRUNE 0 2 5` — keep only these zero-based assertion indices,
/// * `REJECT <reason>` — refuse to prune; the caller falls back to Z3.
///
/// Empty output is treated as `KEEP`.
#[derive(Clone, Debug)]
pub struct CommandOracle {
    command: String,
    name: String,
}

impl CommandOracle {
    pub fn new(command: impl Into<String>) -> Self {
        let command = command.into();
        Self {
            name: format!("command:{command}"),
            command,
        }
    }

    /// Build from `LOGOS_ORACLE_CMD`, if set and non-empty.
    pub fn from_env() -> Option<Self> {
        let command = std::env::var("LOGOS_ORACLE_CMD").ok()?;
        if command.trim().is_empty() {
            return None;
        }
        Some(Self::new(command))
    }

    fn shell(&self) -> Command {
        if cfg!(windows) {
            let mut cmd = Command::new("cmd");
            cmd.arg("/C").arg(&self.command);
            cmd
        } else {
            let mut cmd = Command::new("sh");
            cmd.arg("-c").arg(&self.command);
            cmd
        }
    }
}

impl VerificationOracle for CommandOracle {
    fn name(&self) -> &str {
        &self.name
    }

    fn prune(&mut self, obligation: &SmtObligation) -> Result<OracleAdvice, String> {
        let mut child = self
            .shell()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("failed to spawn oracle `{}`: {error}", self.command))?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(obligation.script.as_bytes())
                .map_err(|error| format!("failed to write to oracle stdin: {error}"))?;
        }

        let output = child
            .wait_with_output()
            .map_err(|error| format!("failed to wait for oracle: {error}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let line = stdout
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("KEEP");

        if line == "KEEP" {
            return Ok(OracleAdvice::keep_all());
        }
        if let Some(reason) = line.strip_prefix("REJECT") {
            return Err(format!("oracle rejected pruning: {}", reason.trim()));
        }
        if let Some(indices) = line.strip_prefix("PRUNE") {
            let mut keep = Vec::new();
            for token in indices.split_whitespace() {
                let index = token
                    .parse::<usize>()
                    .map_err(|_| format!("oracle returned a non-numeric index `{token}`"))?;
                keep.push(index);
            }
            if keep.is_empty() {
                return Err("oracle returned `PRUNE` with no indices".into());
            }
            return Ok(OracleAdvice::prune(keep));
        }
        Err(format!(
            "oracle returned an unrecognised instruction `{line}`; expected KEEP, PRUNE or REJECT"
        ))
    }
}

/// Whether Tier 2 is active for this compilation.
///
/// The `eve-prune` Cargo feature must be enabled *and* the environment must not
/// disable it (`LOGOS_EVE_PRUNE=0`).
pub fn eve_prune_enabled() -> bool {
    if !cfg!(feature = "eve-prune") {
        return false;
    }
    match std::env::var("LOGOS_EVE_PRUNE") {
        Ok(value) => !matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        ),
        Err(_) => true,
    }
}

/// Build the configured oracle when Tier 2 is enabled.
pub fn configured_oracle() -> Option<Box<dyn VerificationOracle>> {
    if !eve_prune_enabled() {
        return None;
    }
    CommandOracle::from_env().map(|oracle| Box::new(oracle) as Box<dyn VerificationOracle>)
}

/// Apply advice to a query, returning the removed assertion count.
pub fn apply_advice(query: &mut SmtQuery, advice: &OracleAdvice) -> Result<usize, String> {
    let Some(keep) = &advice.keep_assertions else {
        return Ok(0);
    };
    let before = query.assertions.len();
    query.retain_assertions(keep)?;
    Ok(before.saturating_sub(query.assertions.len()))
}

/// An in-memory oracle for tests and ecosystem mocks.
#[derive(Clone, Debug, Default)]
pub struct MockOracle {
    pub advice: OracleAdvice,
    pub calls: usize,
}

impl MockOracle {
    pub fn new(advice: OracleAdvice) -> Self {
        Self { advice, calls: 0 }
    }
}

impl VerificationOracle for MockOracle {
    fn name(&self) -> &str {
        "mock-oracle"
    }

    fn prune(&mut self, _obligation: &SmtObligation) -> Result<OracleAdvice, String> {
        self.calls += 1;
        Ok(self.advice.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_pruning() {
        let mut query = SmtQuery::new("q");
        query.assert("a");
        query.assert("b");
        query.assert("c");
        let advice = OracleAdvice::prune(vec![0, 2]);
        let removed = apply_advice(&mut query, &advice).unwrap();
        assert_eq!(removed, 1);
        assert_eq!(query.assertions, vec!["a", "c"]);
    }

    #[test]
    fn mock_oracle_is_callable() {
        let mut oracle = MockOracle::new(OracleAdvice::keep_all());
        let obligation = SmtObligation {
            label: "x".into(),
            script: String::new(),
            assertion_count: 0,
        };
        oracle.prune(&obligation).unwrap();
        assert_eq!(oracle.calls, 1);
    }
}
