use tpt_logos::prelude::*;

#[refine(x == -3, ensures(result == -2))]
fn half(x: i64) -> i64 {
    x / 2
}

fn main() {}
