//! `tpt-logos-rewrite` — egg-backed equality saturation for the tpt ecosystem.
//!
//! The crate provides a small math language, a bounded runner and a translation
//! from Rust expressions, so `#[logos::rewrite]` can prove algebraic identities
//! at compile time without leaking egg's generic boilerplate into user code.
//!
//! License: MIT OR Apache-2.0 · Copyright TPT Solutions

#![forbid(unsafe_code)]

pub mod language;
pub mod rules;
pub mod runner;
pub mod syn_parse;

pub use egg::{Id, RecExpr};
pub use language::MathLanguage;
pub use rules::{builtin_rule_names, builtin_rules, MathRewrite};
pub use runner::{Limits, ProofOutcome, RewriteRunner};
pub use syn_parse::{parse_expr, parse_sexpr};

/// Prove equivalence of two pre-parsed expressions with the given limits.
pub fn check_equivalence(
    lhs: &RecExpr<MathLanguage>,
    rhs: &RecExpr<MathLanguage>,
    limits: Limits,
) -> ProofOutcome {
    RewriteRunner::new().with_limits(limits).check(lhs, rhs)
}

/// Parse two Rust expressions and prove their algebraic equivalence.
///
/// Returns the lowered expressions alongside the outcome so callers can render
/// precise diagnostics.
pub fn check_rust_equivalence(
    lhs: &syn::Expr,
    rhs: &syn::Expr,
    limits: Limits,
) -> Result<(ProofOutcome, RecExpr<MathLanguage>, RecExpr<MathLanguage>), String> {
    let lhs_rec = parse_expr(lhs)?;
    let rhs_rec = parse_expr(rhs)?;
    let outcome = check_equivalence(&lhs_rec, &rhs_rec, limits);
    Ok((outcome, lhs_rec, rhs_rec))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_to_end_distributivity() {
        let lhs: RecExpr<MathLanguage> = "(* a (+ b c))".parse().unwrap();
        let rhs: RecExpr<MathLanguage> = "(+ (* a b) (* a c))".parse().unwrap();
        let outcome = check_equivalence(&lhs, &rhs, Limits::default());
        assert!(outcome.proved, "{}", outcome.failure_message(&lhs, &rhs));
    }

    #[test]
    fn end_to_end_matrix_algebra() {
        let lhs: RecExpr<MathLanguage> = "(m+ a b)".parse().unwrap();
        let rhs: RecExpr<MathLanguage> = "(m+ b a)".parse().unwrap();
        let outcome = check_equivalence(&lhs, &rhs, Limits::default());
        assert!(outcome.proved);
    }

    #[test]
    fn rust_expression_checker_returns_diagnostics() {
        let lhs: syn::Expr = syn::parse_quote!(a * (b + c));
        let rhs: syn::Expr = syn::parse_quote!((a * b) + (a * c));
        let (outcome, lowered_lhs, lowered_rhs) =
            check_rust_equivalence(&lhs, &rhs, Limits::default()).unwrap();
        assert!(outcome.proved);
        assert_eq!(lowered_lhs.to_string(), "(* a (+ b c))");
        assert_eq!(lowered_rhs.to_string(), "(+ (* a b) (* a c))");
    }
}
