use tpt_logos::prelude::*;

// Missing `x < i64::MAX`: the mathematical `x + 1 > x` proof is not enough
// because the function can overflow at `i64::MAX`.
#[refine(x >= 0, ensures(result > x))]
fn successor(x: i64) -> i64 {
    x + 1
}

fn main() {}
