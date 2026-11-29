use tpt_logos::prelude::*;

// The final value `(x + 1) - 1 == x` fits `i64`, but Rust evaluates `x + 1`
// first, which overflows at `x == i64::MAX`.
#[refine(x == i64::MAX, ensures(result == x))]
fn overflowing_intermediate(x: i64) -> i64 {
    (x + 1) - 1
}

fn main() {}
