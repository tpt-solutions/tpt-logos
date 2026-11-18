//! End-to-end example of the Tier 1 fast path.
//!
//! Run with `cargo run -p tpt-logos --example refine`.

use tpt_logos as logos;
use tpt_logos::prelude::*;

#[refine(len > 0, len <= MAX_DIM)]
pub fn create_matrix(len: usize) -> usize {
    len
}

#[refine(x >= 0, x < i64::MAX, ensures(result > x))]
pub fn successor(x: i64) -> i64 {
    x + 1
}

#[refine(value < MAX_DIM)]
pub fn bounded(value: usize) -> usize {
    value
}

#[prove_archon(cap = "READ_WRITE")]
pub fn write_shared(bytes: &mut [u8], value: u8) {
    bytes[0] = value;
}

#[rewrite]
pub fn distributivity(a: i64, b: i64, c: i64) {
    logos::assert_eq!(a * (b + c), (a * b) + (a * c));
}

#[rewrite]
pub fn associativity(a: i64, b: i64, c: i64) {
    logos::assert_eq!((a + b) + c, a + (b + c));
}

fn main() {
    assert_eq!(create_matrix(4), 4);
    assert_eq!(successor(41), 42);
    assert_eq!(bounded(3), 3);
    let mut bytes = [0u8; 1];
    write_shared(&mut bytes, 7);
    assert_eq!(bytes[0], 7);
    distributivity(2, 3, 4);
    associativity(1, 2, 3);
    println!("all compile-time proofs hold and the functions behave as declared");
}
