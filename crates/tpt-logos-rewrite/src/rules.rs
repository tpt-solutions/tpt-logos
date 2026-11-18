//! The built-in algebraic rule set.
//!
//! Rules are one-way normalizations (`=>` rewrites left to right). The set is
//! deliberately small: equality saturation should finish in milliseconds for
//! the expression sizes tpt-math generates.
//!
//! Matrix addition and multiplication are untyped here. The matrix rules assume
//! compatible shapes; shape/dimension analysis is not part of the language yet.
//! Matrix multiplication is **not** commutative, so no commutativity rule is
//! provided for `m*`.

use egg::{rewrite as rw, Rewrite};

use crate::language::MathLanguage;

/// Type alias for a rule over the math language without an analysis.
pub type MathRewrite = Rewrite<MathLanguage, ()>;

/// The default rule set used by [`crate::check_equivalence`].
pub fn builtin_rules() -> Vec<MathRewrite> {
    vec![
        // Addition
        rw!("add-comm"; "(+ ?a ?b)" => "(+ ?b ?a)"),
        rw!("add-assoc"; "(+ (+ ?a ?b) ?c)" => "(+ ?a (+ ?b ?c))"),
        rw!("add-zero-right"; "(+ ?a 0)" => "?a"),
        rw!("add-zero-left"; "(+ 0 ?a)" => "?a"),
        // Multiplication
        rw!("mul-comm"; "(* ?a ?b)" => "(* ?b ?a)"),
        rw!("mul-assoc"; "(* (* ?a ?b) ?c)" => "(* ?a (* ?b ?c))"),
        rw!("mul-one-right"; "(* ?a 1)" => "?a"),
        rw!("mul-one-left"; "(* 1 ?a)" => "?a"),
        rw!("mul-zero-right"; "(* ?a 0)" => "0"),
        rw!("mul-zero-left"; "(* 0 ?a)" => "0"),
        // Distributivity
        rw!("distribute-right"; "(* ?a (+ ?b ?c))" => "(+ (* ?a ?b) (* ?a ?c))"),
        rw!("distribute-left"; "(* (+ ?a ?b) ?c)" => "(+ (* ?a ?c) (* ?b ?c))"),
        // Subtraction and negation
        rw!("sub-def"; "(- ?a ?b)" => "(+ ?a (neg ?b))"),
        rw!("neg-neg"; "(neg (neg ?a))" => "?a"),
        // Bounds
        rw!("min-comm"; "(min ?a ?b)" => "(min ?b ?a)"),
        rw!("max-comm"; "(max ?a ?b)" => "(max ?b ?a)"),
        rw!("min-idem"; "(min ?a ?a)" => "?a"),
        rw!("max-idem"; "(max ?a ?a)" => "?a"),
        // Matrix algebra shares addition/multiplication laws
        rw!("madd-comm"; "(m+ ?a ?b)" => "(m+ ?b ?a)"),
        rw!("madd-assoc"; "(m+ (m+ ?a ?b) ?c)" => "(m+ ?a (m+ ?b ?c))"),
        rw!("mmul-assoc"; "(m* (m* ?a ?b) ?c)" => "(m* ?a (m* ?b ?c))"),
        rw!("mdistribute-right"; "(m* ?a (m+ ?b ?c))" => "(m+ (m* ?a ?b) (m* ?a ?c))"),
        rw!("mdistribute-left"; "(m* (m+ ?a ?b) ?c)" => "(m+ (m* ?a ?c) (m* ?b ?c))"),
    ]
}

/// Names of the built-in rules, for documentation and tests.
pub fn builtin_rule_names() -> Vec<&'static str> {
    vec![
        "add-comm",
        "add-assoc",
        "add-zero-right",
        "add-zero-left",
        "mul-comm",
        "mul-assoc",
        "mul-one-right",
        "mul-one-left",
        "mul-zero-right",
        "mul-zero-left",
        "distribute-right",
        "distribute-left",
        "sub-def",
        "neg-neg",
        "min-comm",
        "max-comm",
        "min-idem",
        "max-idem",
        "madd-comm",
        "madd-assoc",
        "mmul-assoc",
        "mdistribute-right",
        "mdistribute-left",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_well_formed() {
        let rules = builtin_rules();
        assert_eq!(rules.len(), builtin_rule_names().len());
        for (rule, name) in rules.iter().zip(builtin_rule_names()) {
            assert_eq!(rule.name.as_str(), name);
        }
    }

    #[test]
    fn matrix_commutativity_is_not_a_builtin_rule() {
        assert!(!builtin_rule_names().contains(&"mmul-comm"));
    }
}
