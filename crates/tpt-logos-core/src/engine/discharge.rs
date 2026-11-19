//! Orchestration of one verification obligation.
//!
//! This is the single path through which proofs pass: optional Tier 2 pruning,
//! cache lookup, Z3 invocation, verdict comparison and proof logging. Macros and
//! the CLI share it so they cannot drift apart.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Duration;

use crate::cache::{cache_enabled, QueryCache};
use crate::engine::smt::{Expect, SmtQuery};
use crate::oracle::{apply_advice, SmtObligation, VerificationOracle};
use crate::proof::{self, ProofStatus};
use crate::z3::{self, parse_model, SatStatus, Z3Config};

/// Tuning knobs for a discharge.
#[derive(Clone, Debug)]
pub struct DischargeOptions {
    /// Override the Z3 timeout (otherwise `LOGOS_Z3_TIMEOUT_MS`, then 5s).
    pub timeout: Option<Duration>,
    /// Use `target/logos-cache` unless disabled by the environment.
    pub use_cache: bool,
    /// Consult the configured [`VerificationOracle`] when one is supplied.
    pub allow_oracle: bool,
}

impl Default for DischargeOptions {
    fn default() -> Self {
        Self {
            timeout: None,
            use_cache: true,
            allow_oracle: true,
        }
    }
}

/// The outcome of an obligation.
#[derive(Clone, Debug)]
pub struct DischargeReport {
    pub label: String,
    pub expected: Expect,
    pub actual: SatStatus,
    pub cached: bool,
    pub pruned_assertions: usize,
    pub oracle_notes: Vec<String>,
    pub counterexample: Option<String>,
    pub elapsed: Duration,
}

impl DischargeReport {
    /// Did the solver produce exactly the answer the obligation demanded?
    pub fn passed(&self) -> bool {
        self.actual.as_str() == self.expected.as_str()
    }

    /// A fail-closed diagnostic suitable for `compile_error!`.
    pub fn failure_message(&self) -> String {
        let mut message = match (&self.actual, self.expected) {
            (SatStatus::Unknown(reason), _) => {
                let reason = if reason.is_empty() {
                    "no reason supplied".to_string()
                } else {
                    reason.clone()
                };
                format!(
                    "tpt-logos: solver returned `unknown` ({reason}).\n\
                     The proof is fail-closed, so compilation stops. Simplify the predicates, \
                     raise LOGOS_Z3_TIMEOUT_MS, or enable the `eve-prune` feature with an oracle \
                     that can prune the query."
                )
            }
            (SatStatus::Sat, Expect::Unsat) => {
                let model = self
                    .counterexample
                    .as_deref()
                    .map(|model| format!("\nCounterexample:\n{model}"))
                    .unwrap_or_default();
                format!(
                    "tpt-logos: proof failed — the negation of the goal is satisfiable, \
                     so the property does not hold for all inputs.{model}"
                )
            }
            (SatStatus::Unsat, Expect::Sat) => {
                "tpt-logos: refinement predicates are contradictory (the solver returned `unsat` \
                 where a model was required). No value can satisfy them."
                    .to_string()
            }
            _ => format!(
                "tpt-logos: expected `{}` but the solver returned `{}`",
                self.expected.as_str(),
                self.actual.as_str()
            ),
        };
        if self.pruned_assertions > 0 {
            message.push_str(&format!(
                "\n(Tier 2 oracle pruned {} assertion(s).)",
                self.pruned_assertions
            ));
        }
        for note in &self.oracle_notes {
            message.push_str(&format!("\n(oracle: {note})"));
        }
        message.push_str(&format!("\nObligation: {}", self.label));
        message
    }
}

/// Discharge a single obligation.
///
/// Returns `Err` for infrastructure failures (no Z3, IPC errors). A solver
/// verdict that does not match [`SmtQuery::expect`] is *not* an `Err`: it is a
/// [`DischargeReport`] with [`DischargeReport::passed`] `== false`, so callers
/// can attach a model and emit a precise compile error.
pub fn discharge(
    query: &SmtQuery,
    options: &DischargeOptions,
    mut oracle: Option<&mut dyn VerificationOracle>,
) -> Result<DischargeReport, String> {
    let Some(expected) = query.expect else {
        let message = format!("tpt-logos: query `{}` has no expected result", query.label);
        proof::record(ProofStatus::Failed, &query.label, &message);
        return Err(message);
    };

    let mut query = query.clone();
    let mut oracle_notes = Vec::new();
    let mut pruned_assertions = 0;

    if options.allow_oracle && expected == Expect::Unsat {
        if let Some(oracle) = oracle.as_mut() {
            let oracle_name = oracle.name().to_string();
            let probe_timeout = options.timeout.unwrap_or(Duration::from_secs(5));
            let obligation = SmtObligation {
                label: query.label.clone(),
                script: query.script(probe_timeout),
                assertion_count: query.assertions.len(),
            };
            match oracle.prune(&obligation) {
                Ok(advice) => {
                    let note = advice.note.clone();
                    match apply_advice(&mut query, &advice) {
                        Ok(removed) => {
                            pruned_assertions = removed;
                            let detail = match note {
                                Some(note) => format!("{oracle_name}: {note}"),
                                None => format!("{oracle_name}: pruned {removed} assertion(s)"),
                            };
                            oracle_notes.push(detail);
                        }
                        Err(error) => {
                            oracle_notes.push(format!("{oracle_name}: advice ignored ({error})"));
                        }
                    }
                }
                Err(error) => {
                    oracle_notes.push(format!(
                        "{oracle_name}: unavailable ({error}); using Z3 directly"
                    ));
                }
            }
        }
    }

    let mut config = match Z3Config::discover() {
        Ok(config) => config,
        Err(error) => {
            let message = error.to_string();
            proof::record(ProofStatus::Failed, &query.label, &message);
            return Err(message);
        }
    };
    if let Some(timeout) = options.timeout {
        config.timeout = timeout;
    }
    let z3_version = match config.validated_version() {
        Ok(version) => version,
        Err(error) => {
            let message = error.to_string();
            proof::record(ProofStatus::Failed, &query.label, &message);
            return Err(message);
        }
    };

    let cache = QueryCache::for_current_crate();
    let cache_key = cache_key(&query, &z3_version);
    let use_cache = options.use_cache && cache_enabled();

    if use_cache {
        if let Some(status) = cache.get(&cache_key) {
            let report = DischargeReport {
                label: query.label.clone(),
                expected,
                actual: status,
                cached: true,
                pruned_assertions,
                oracle_notes,
                counterexample: None,
                elapsed: Duration::ZERO,
            };
            let proof_status = if report.passed() {
                ProofStatus::Cached
            } else {
                ProofStatus::Failed
            };
            proof::record(
                proof_status,
                &query.label,
                &format!("cached {}", report.actual.as_str()),
            );
            return Ok(report);
        }
    }

    let script = query.script(config.timeout);
    let output = match z3::run_script(&config, &script) {
        Ok(output) => output,
        Err(error) => {
            let message = error.to_string();
            proof::record(ProofStatus::Failed, &query.label, &message);
            return Err(message);
        }
    };

    let mut counterexample = None;
    if matches!(output.status, SatStatus::Sat) && expected == Expect::Unsat {
        // Ask for a model only when it will explain a failed proof.
        if let Ok(model_output) = z3::run_script(&config, &query.script_with_model(config.timeout))
        {
            counterexample = parse_model(&model_output.stdout).map(|model| truncate(&model, 1200));
        }
    }

    let report = DischargeReport {
        label: query.label.clone(),
        expected,
        actual: output.status.clone(),
        cached: false,
        pruned_assertions,
        oracle_notes,
        counterexample,
        elapsed: output.elapsed,
    };

    if report.passed() {
        if use_cache {
            cache.put(&cache_key, &report.actual);
        }
        let detail = format!("{} in {:?}", report.actual.as_str(), report.elapsed);
        proof::record(ProofStatus::Passed, &query.label, &detail);
    } else {
        let detail = match &report.actual {
            SatStatus::Unknown(reason) => format!("unknown: {reason}"),
            status => status.as_str().to_string(),
        };
        proof::record(ProofStatus::Failed, &query.label, &detail);
    }

    Ok(report)
}

fn cache_key(query: &SmtQuery, z3_version: &str) -> String {
    let mut hasher = DefaultHasher::new();
    query.fingerprint().hash(&mut hasher);
    z3_version.hash(&mut hasher);
    z3_version.len().hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn truncate(text: &str, max: usize) -> String {
    if text.len() <= max {
        text.to_string()
    } else {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &text[..end])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oracle::MockOracle;

    fn z3_available() -> bool {
        Z3Config::discover()
            .map(|config| config.probe().is_ok())
            .unwrap_or(false)
    }

    #[test]
    fn discharges_implication() {
        if !z3_available() {
            return;
        }
        let mut query = SmtQuery::new("test:implication").expect(Expect::Unsat);
        query.declare_int("x");
        query.assert("(>= x 0)");
        query.assert("(not (> (+ x 1) 0))");
        let report = discharge(
            &query,
            &DischargeOptions {
                use_cache: false,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert!(report.passed(), "{}", report.failure_message());
        assert_eq!(report.actual, SatStatus::Unsat);
    }

    #[test]
    fn reports_counterexample() {
        if !z3_available() {
            return;
        }
        let mut query = SmtQuery::new("test:counterexample").expect(Expect::Unsat);
        query.declare_int("x");
        query.assert("(not (> x 0))");
        let report = discharge(
            &query,
            &DischargeOptions {
                use_cache: false,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert!(!report.passed());
        assert!(report.counterexample.is_some());
        assert!(report.failure_message().contains("Counterexample"));
    }

    #[test]
    fn contradictory_refinement_is_reported() {
        if !z3_available() {
            return;
        }
        let mut query = SmtQuery::new("test:contradiction").expect(Expect::Sat);
        query.declare_int("x");
        query.assert("(> x 0)");
        query.assert("(< x 0)");
        let report = discharge(
            &query,
            &DischargeOptions {
                use_cache: false,
                ..Default::default()
            },
            None,
        )
        .unwrap();
        assert!(!report.passed());
        assert!(report.failure_message().contains("contradictory"));
    }

    #[test]
    fn oracle_can_prune_irrelevant_assertions() {
        if !z3_available() {
            return;
        }
        let mut query = SmtQuery::new("test:oracle").expect(Expect::Unsat);
        query.declare_int("x");
        query.assert("(> x 0)");
        query.assert("(< x 0)");
        query.assert("(> (* x x) -1)");
        let mut oracle = MockOracle::new(crate::oracle::OracleAdvice::prune(vec![0, 1]));
        let report = discharge(
            &query,
            &DischargeOptions {
                use_cache: false,
                ..Default::default()
            },
            Some(&mut oracle),
        )
        .unwrap();
        assert!(report.passed());
        assert_eq!(report.pruned_assertions, 1);
        assert_eq!(oracle.calls, 1);
    }

    #[test]
    fn oracle_does_not_prune_consistency_checks() {
        if !z3_available() {
            return;
        }
        // If the oracle were allowed to drop the contradictory premise, this
        // `sat` check would incorrectly pass. Tier 2 must never mask an
        // inconsistent refinement set.
        let mut query = SmtQuery::new("test:oracle-sat").expect(Expect::Sat);
        query.declare_int("x");
        query.assert("(> x 0)");
        query.assert("(< x 0)");
        let mut oracle = MockOracle::new(crate::oracle::OracleAdvice::prune(vec![0]));
        let report = discharge(
            &query,
            &DischargeOptions {
                use_cache: false,
                ..Default::default()
            },
            Some(&mut oracle),
        )
        .unwrap();
        assert!(!report.passed());
        assert_eq!(report.pruned_assertions, 0);
        assert_eq!(oracle.calls, 0);
    }
}
