//! Matrix identities.
//!
//! Matrix multiplication is **not** commutative, so the engine only ships
//! associativity and distributivity rules for `m*`. Shapes are not analysed
//! yet: the proof assumes the operands are dimension-compatible, which is
//! documented as a caveat in `docs/tier-model.md`.
//!
//! Run with `cargo run -p tpt-logos --example matrix`.

use tpt_logos as logos;
use tpt_logos::prelude::*;

#[rewrite]
pub fn matmul_associative(a: i64, b: i64, c: i64) {
    logos::assert_eq!(a.matmul(b).matmul(c), a.matmul(b.matmul(c)));
}

#[rewrite]
pub fn matmul_distributes(a: i64, b: i64, c: i64) {
    logos::assert_eq!(a.matmul(b.matadd(c)), a.matmul(b).matadd(a.matmul(c)));
}

fn main() {
    matmul_associative(1, 2, 3);
    matmul_distributes(1, 2, 3);
    println!("all matrix proofs hold (shape compatibility is assumed)");
}
