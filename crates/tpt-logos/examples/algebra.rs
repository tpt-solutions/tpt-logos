//! Algebraic identities proved by equality saturation.
//!
//! `#[rewrite]` collects every `logos::assert_eq!` in the function, lowers both
//! sides to the math language and proves them with the built-in rewrite rules.
//! The marker expands to nothing at runtime.
//!
//! Run with `cargo run -p tpt-logos --example algebra`.

use tpt_logos as logos;
use tpt_logos::prelude::*;

#[rewrite]
pub fn distributivity(a: i64, b: i64, c: i64) {
    logos::assert_eq!(a * (b + c), (a * b) + (a * c));
}

#[rewrite]
pub fn product_of_sums(a: i64, b: i64, c: i64, d: i64) {
    logos::assert_eq!((a + b) * (c + d), (a * c) + (a * d) + (b * c) + (b * d));
}

#[rewrite]
pub fn double_negation(a: i64) {
    logos::assert_eq!(-(-a), a);
}

#[rewrite]
pub fn min_is_commutative(a: i64, b: i64) {
    logos::assert_eq!(min(a, b), min(b, a));
}

fn main() {
    distributivity(2, 3, 4);
    product_of_sums(1, 2, 3, 4);
    double_negation(5);
    min_is_commutative(3, 8);
    println!("all algebraic proofs hold");
}
