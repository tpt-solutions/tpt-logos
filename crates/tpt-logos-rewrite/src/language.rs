//! The tpt-math expression language used by equality saturation.
//!
//! The language is intentionally untyped: it models the *algebraic shape* of
//! numeric and matrix expressions. Operators are shared where the algebra is
//! shared (commutativity, associativity, distributivity), with distinct
//! constructors for matrix operations so rules can be scoped if needed.

use egg::{Id, Symbol};

egg::define_language! {
    /// Algebraic expression nodes.
    pub enum MathLanguage {
        // Integer literal.
        Num(i64),
        // Symbolic variable.
        Var(Symbol),
        // Scalar addition.
        "+" = Add([Id; 2]),
        // Scalar multiplication.
        "*" = Mul([Id; 2]),
        // Scalar subtraction.
        "-" = Sub([Id; 2]),
        // Scalar negation.
        "neg" = Neg([Id; 1]),
        // Matrix addition.
        "m+" = MAdd([Id; 2]),
        // Matrix multiplication.
        "m*" = MMul([Id; 2]),
        // Lower bound.
        "min" = Min([Id; 2]),
        // Upper bound.
        "max" = Max([Id; 2]),
    }
}
