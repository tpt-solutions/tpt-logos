//! Arithmetic bounds and postconditions.
//!
//! Every postcondition is checked in two steps: the returned expression must
//! stay inside the declared return type's range, then the `ensures` predicates
//! are proved under the preconditions.
//!
//! Run with `cargo run -p tpt-logos --example bounds`.

use tpt_logos::prelude::*;

/// Linear arithmetic keeps the obligations small and fast. The upper bounds
/// also keep `a + b` inside `i64`, which the return-range obligation checks
/// separately.
#[refine(a >= 0, b >= 0, a <= 1000, b <= 1000, ensures(result >= a, result >= b))]
pub fn total(a: i64, b: i64) -> i64 {
    a + b
}

/// A constant coefficient stays in the linear fragment.
#[refine(x >= 0, x <= 100, ensures(result >= 0, result <= 400))]
pub fn quadruple(x: i64) -> i64 {
    x * 4
}

/// Addition is bounded so the result cannot overflow.
#[refine(x >= 0, x <= 50, ensures(result >= x, result <= 100))]
pub fn double(x: i64) -> i64 {
    x + x
}

/// Unsigned parameters carry their type bounds into the solver.
#[refine(n > 0, n < 64, ensures(result > 0, result <= 64))]
pub fn increment(n: u8) -> u8 {
    n + 1
}

fn main() {
    assert_eq!(total(20, 22), 42);
    assert_eq!(quadruple(10), 40);
    assert_eq!(double(21), 42);
    assert_eq!(increment(41), 42);
    println!("all bounds proofs hold");
}
