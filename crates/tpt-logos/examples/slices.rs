//! Shape predicates use an explicit integer view.
//!
//! tpt-logos reasons about integers, not pointers or collection internals. Pass
//! the length alongside the slice (or expose it as an integer field) so the
//! predicate has a value the solver can constrain. `.len()` / `.capacity()` /
//! `.count()` are lowered to integer symbols, but their receiver must still be
//! an integer view the engine can name.
//!
//! Run with `cargo run -p tpt-logos --example slices`.

use tpt_logos::prelude::*;

#[refine(len > 0, len <= MAX_DIM)]
pub fn first(bytes: &[u8], len: usize) -> u8 {
    debug_assert_eq!(bytes.len(), len);
    bytes[0]
}

#[refine(rows > 0, cols > 0, rows <= 64, cols <= 64)]
pub fn matrix_len(rows: usize, cols: usize) -> usize {
    rows * cols
}

fn main() {
    let bytes = [7u8];
    assert_eq!(first(&bytes, bytes.len()), 7);
    assert_eq!(matrix_len(2, 3), 6);
    println!("all shape proofs hold");
}
