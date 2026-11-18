//! An SMT-LIB v2 query builder.
//!
//! Queries are intentionally small and explicit: declarations, a list of
//! assertions and the expected solver answer. Both the text form and a stable
//! fingerprint feed the cache.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Duration;

use crate::ENGINE_VERSION;

/// A logical sort. The engine currently models integers and booleans; real
/// arithmetic and arrays are rejected during lowering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Sort {
    Int,
    Bool,
}

impl Sort {
    pub fn smt_name(self) -> &'static str {
        match self {
            Sort::Int => "Int",
            Sort::Bool => "Bool",
        }
    }
}

/// A declared SMT constant.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Decl {
    pub name: String,
    pub sort: Sort,
}

/// The answer a well-formed obligation must produce.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Expect {
    /// The assertions must be satisfiable (a set of refinements is consistent).
    Sat,
    /// The assertions must be unsatisfiable (a negated goal was refuted).
    Unsat,
}

impl Expect {
    pub fn as_str(self) -> &'static str {
        match self {
            Expect::Sat => "sat",
            Expect::Unsat => "unsat",
        }
    }
}

/// A complete query: declarations plus assertions, with the expected result.
#[derive(Clone, Debug, Default)]
pub struct SmtQuery {
    pub label: String,
    pub decls: Vec<Decl>,
    pub assertions: Vec<String>,
    pub expect: Option<Expect>,
}

impl SmtQuery {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }

    pub fn expect(mut self, expect: Expect) -> Self {
        self.expect = Some(expect);
        self
    }

    /// Declare an integer constant. Re-declaring the same name is a no-op.
    pub fn declare_int(&mut self, name: impl Into<String>) {
        self.declare(name, Sort::Int);
    }

    /// Declare a constant of the given sort. Re-declaring is a no-op.
    pub fn declare(&mut self, name: impl Into<String>, sort: Sort) {
        let name = name.into();
        if !self.decls.iter().any(|d| d.name == name) {
            self.decls.push(Decl { name, sort });
        }
    }

    /// Add an assertion. Empty assertions are ignored.
    pub fn assert(&mut self, predicate: impl Into<String>) {
        let predicate = predicate.into();
        if !predicate.trim().is_empty() {
            self.assertions.push(predicate);
        }
    }

    /// Render the SMT-LIB v2 script. The expected result is *not* included:
    /// the script is the solver input, while [`Expect`] is our contract.
    pub fn script(&self, timeout: Duration) -> String {
        let mut out = String::new();
        out.push_str("; tpt-logos obligation: ");
        out.push_str(&self.label.replace(['\n', '\r'], " "));
        out.push('\n');
        out.push_str("(set-logic ALL)\n");
        out.push_str(&format!("(set-option :timeout {})\n", timeout.as_millis()));
        out.push_str("(set-option :print-success false)\n");
        for decl in &self.decls {
            out.push_str(&format!(
                "(declare-const {} {})\n",
                decl.name,
                decl.sort.smt_name()
            ));
        }
        for assertion in &self.assertions {
            out.push_str(&format!("(assert {})\n", assertion));
        }
        out.push_str("(check-sat)\n");
        out
    }

    /// A script that additionally asks for a model, used only to explain a
    /// failed proof. Never cached.
    pub fn script_with_model(&self, timeout: Duration) -> String {
        let mut script = self.script(timeout);
        script.push_str("(get-model)\n");
        script
    }

    /// Stable content hash for the cache. Includes the engine version, the
    /// expected answer and all assertions, but not the human label.
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        ENGINE_VERSION.hash(&mut hasher);
        self.expect.hash(&mut hasher);
        for decl in &self.decls {
            decl.hash(&mut hasher);
        }
        for assertion in &self.assertions {
            assertion.hash(&mut hasher);
        }
        hasher.finish()
    }

    /// Apply an oracle's pruning advice: keep only the listed assertion indices.
    ///
    /// Returns an error if an index is out of bounds or the advice would remove
    /// every assertion (an empty antecedent is never a safe pruning result).
    pub fn retain_assertions(&mut self, keep: &[usize]) -> Result<(), String> {
        if keep.is_empty() {
            return Err("oracle advised pruning every assertion; refusing".into());
        }
        if let Some(bad) = keep.iter().find(|&&i| i >= self.assertions.len()) {
            return Err(format!(
                "oracle advised keeping assertion {bad}, but the query only has {} assertions",
                self.assertions.len()
            ));
        }
        let mut kept = Vec::with_capacity(keep.len());
        for &index in keep {
            kept.push(self.assertions[index].clone());
        }
        self.assertions = kept;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_is_well_formed() {
        let mut query = SmtQuery::new("demo").expect(Expect::Sat);
        query.declare_int("len");
        query.assert("(> len 0)");
        let script = query.script(Duration::from_millis(500));
        assert!(script.contains("(declare-const len Int)"));
        assert!(script.contains("(assert (> len 0))"));
        assert!(script.contains("(check-sat)"));
        assert!(script.contains(":timeout 500"));
    }

    #[test]
    fn fingerprint_ignores_label() {
        let mut a = SmtQuery::new("a").expect(Expect::Sat);
        let mut b = SmtQuery::new("b").expect(Expect::Sat);
        a.declare_int("x");
        b.declare_int("x");
        a.assert("(> x 0)");
        b.assert("(> x 0)");
        assert_eq!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn fingerprint_tracks_expectation() {
        let mut a = SmtQuery::new("q").expect(Expect::Sat);
        let mut b = SmtQuery::new("q").expect(Expect::Unsat);
        a.declare_int("x");
        b.declare_int("x");
        a.assert("(> x 0)");
        b.assert("(> x 0)");
        assert_ne!(a.fingerprint(), b.fingerprint());
    }
}
