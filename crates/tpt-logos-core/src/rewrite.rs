//! The equality-saturation rule interface.
//!
//! `tpt-logos-rewrite` provides the egg-backed implementation and a built-in
//! rule set. Downstream crates (notably `tpt-math`) can describe their own rules
//! through [`RewriteRule`] without depending on egg directly.

/// Direction in which a rule may be applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RewriteDirection {
    /// Only left-to-right. Useful for normalisation rules that would otherwise
    /// loop (for example `(* ?a 0) => 0`).
    Forward,
    /// Both directions. Required for commutativity and associativity proofs.
    Bidirectional,
}

/// A single s-expression rewrite rule.
pub trait RewriteRule {
    /// Stable rule name for logs and diagnostics.
    fn name(&self) -> &str;

    /// The left-hand side, in egg s-expression syntax.
    fn lhs(&self) -> &str;

    /// The right-hand side, in egg s-expression syntax.
    fn rhs(&self) -> &str;

    /// Application direction.
    fn direction(&self) -> RewriteDirection {
        RewriteDirection::Bidirectional
    }
}

/// A concrete [`RewriteRule`] value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleSpec {
    pub name: String,
    pub lhs: String,
    pub rhs: String,
    pub direction: RewriteDirection,
}

impl RuleSpec {
    pub fn new(name: impl Into<String>, lhs: impl Into<String>, rhs: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            lhs: lhs.into(),
            rhs: rhs.into(),
            direction: RewriteDirection::Bidirectional,
        }
    }

    pub fn forward(mut self) -> Self {
        self.direction = RewriteDirection::Forward;
        self
    }

    pub fn bidirectional(mut self) -> Self {
        self.direction = RewriteDirection::Bidirectional;
        self
    }
}

impl RewriteRule for RuleSpec {
    fn name(&self) -> &str {
        &self.name
    }

    fn lhs(&self) -> &str {
        &self.lhs
    }

    fn rhs(&self) -> &str {
        &self.rhs
    }

    fn direction(&self) -> RewriteDirection {
        self.direction
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_spec_reports_fields() {
        let rule = RuleSpec::new("add-comm", "(+ ?a ?b)", "(+ ?b ?a)");
        assert_eq!(rule.name(), "add-comm");
        assert_eq!(rule.lhs(), "(+ ?a ?b)");
        assert_eq!(rule.direction(), RewriteDirection::Bidirectional);
    }
}
