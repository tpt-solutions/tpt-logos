use tpt_logos::prelude::*;

#[refine(ensures(result > missing))]
fn typo(x: i64) -> i64 {
    x
}

fn main() {}
