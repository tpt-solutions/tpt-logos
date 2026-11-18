//! A bounded equality-saturation runner.
//!
//! Limits are mandatory: the runner never runs unbounded in a proc macro. A
//! proof that does not converge within the node, iteration or wall-clock budget
//! is reported as *not proved* (and therefore fails the build), rather than
//! silently succeeding.

use std::time::{Duration, Instant};

use egg::{EGraph, RecExpr, Runner, StopReason};

use crate::language::MathLanguage;
use crate::rules::{builtin_rules, MathRewrite};

/// Saturation budgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub node_limit: usize,
    pub iter_limit: usize,
    pub time_limit: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            node_limit: 10_000,
            iter_limit: 30,
            time_limit: Duration::from_millis(500),
        }
    }
}

/// The result of attempting an equivalence proof.
#[derive(Clone, Debug)]
pub struct ProofOutcome {
    pub proved: bool,
    pub iterations: usize,
    pub nodes: usize,
    pub classes: usize,
    pub elapsed: Duration,
    pub stop_reason: String,
    pub detail: String,
}

impl ProofOutcome {
    /// A diagnostic suitable for `compile_error!`.
    pub fn failure_message(
        &self,
        lhs: &RecExpr<MathLanguage>,
        rhs: &RecExpr<MathLanguage>,
    ) -> String {
        format!(
            "tpt-logos: could not prove `{}` ≡ `{}` by equality saturation.\n\
             Saturation did not establish equivalence within the configured budgets \
             (reason: {}).\n\
             The proof is fail-closed. Check that the expressions are algebraically equal, or \
             raise the #[rewrite(nodes = ..., iters = ..., time_ms = ...)] limits.",
            lhs, rhs, self.stop_reason
        )
    }
}

/// A reusable equality-saturation runner.
#[derive(Clone, Debug)]
pub struct RewriteRunner {
    pub limits: Limits,
    pub rules: Vec<MathRewrite>,
}

impl Default for RewriteRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl RewriteRunner {
    /// A runner with the built-in tpt-math rule set and default limits.
    pub fn new() -> Self {
        Self {
            limits: Limits::default(),
            rules: builtin_rules(),
        }
    }

    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    pub fn with_node_limit(mut self, node_limit: usize) -> Self {
        self.limits.node_limit = node_limit;
        self
    }

    pub fn with_iter_limit(mut self, iter_limit: usize) -> Self {
        self.limits.iter_limit = iter_limit;
        self
    }

    pub fn with_time_limit(mut self, time_limit: Duration) -> Self {
        self.limits.time_limit = time_limit;
        self
    }

    /// Replace the rule set.
    pub fn with_rules(mut self, rules: Vec<MathRewrite>) -> Self {
        self.rules = rules;
        self
    }

    /// Prove `lhs ≡ rhs` by saturating both in the same e-graph.
    pub fn check(&self, lhs: &RecExpr<MathLanguage>, rhs: &RecExpr<MathLanguage>) -> ProofOutcome {
        let started = Instant::now();
        let limits = self.limits;

        let mut egraph: EGraph<MathLanguage, ()> = EGraph::default();
        let lhs_id = egraph.add_expr(lhs);
        let rhs_id = egraph.add_expr(rhs);

        let runner = Runner::default()
            .with_egraph(egraph)
            .with_node_limit(limits.node_limit)
            .with_iter_limit(limits.iter_limit)
            .with_time_limit(limits.time_limit)
            .run(&self.rules);

        let elapsed = started.elapsed();
        let iterations = runner.iterations.len();
        let last = runner.iterations.last();
        let nodes = last.map(|iteration| iteration.egraph_nodes).unwrap_or(0);
        let classes = last.map(|iteration| iteration.egraph_classes).unwrap_or(0);
        let proved = runner.egraph.find(lhs_id) == runner.egraph.find(rhs_id);
        let stop_reason = runner
            .stop_reason
            .as_ref()
            .map(describe_stop_reason)
            .unwrap_or_else(|| "saturated".to_string());

        ProofOutcome {
            proved,
            iterations,
            nodes,
            classes,
            elapsed,
            stop_reason,
            detail: if proved {
                format!("proved in {elapsed:?}")
            } else {
                "expressions are not equivalent within the given budgets".to_string()
            },
        }
    }
}

fn describe_stop_reason(reason: &StopReason) -> String {
    match reason {
        StopReason::Saturated => "saturated".to_string(),
        StopReason::IterationLimit(limit) => format!("iteration limit ({limit})"),
        StopReason::NodeLimit(limit) => format!("node limit ({limit})"),
        StopReason::TimeLimit(limit) => format!("time limit ({limit:?})"),
        StopReason::Other(reason) => reason.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expr(text: &str) -> RecExpr<MathLanguage> {
        text.parse().expect("valid s-expression")
    }

    #[test]
    fn proves_commutativity() {
        let runner = RewriteRunner::new();
        let outcome = runner.check(&expr("(+ a b)"), &expr("(+ b a)"));
        assert!(outcome.proved, "{}", outcome.detail);
    }

    #[test]
    fn proves_associativity() {
        let runner = RewriteRunner::new();
        let outcome = runner.check(&expr("(+ (+ a b) c)"), &expr("(+ a (+ b c))"));
        assert!(outcome.proved, "{}", outcome.detail);
    }

    #[test]
    fn proves_distributivity() {
        let runner = RewriteRunner::new();
        let outcome = runner.check(&expr("(* a (+ b c))"), &expr("(+ (* a b) (* a c))"));
        assert!(outcome.proved, "{}", outcome.detail);
    }

    #[test]
    fn disproves_wrong_identity() {
        let runner = RewriteRunner::new();
        let outcome = runner.check(&expr("(+ a b)"), &expr("(* a b)"));
        assert!(!outcome.proved);
    }

    #[test]
    fn does_not_prove_matrix_commutativity() {
        let runner = RewriteRunner::new();
        let outcome = runner.check(&expr("(m* a b)"), &expr("(m* b a)"));
        assert!(!outcome.proved);
    }

    #[test]
    fn respects_tiny_node_budget() {
        let runner = RewriteRunner::new()
            .with_node_limit(3)
            .with_time_limit(Duration::from_millis(50));
        let outcome = runner.check(&expr("(+ (+ a b) c)"), &expr("(+ a (+ b c))"));
        // Either it finds the proof before hitting the budget or it reports a
        // bounded failure — never an unbounded hang.
        assert!(outcome.stop_reason == "saturated" || !outcome.proved);
    }
}
