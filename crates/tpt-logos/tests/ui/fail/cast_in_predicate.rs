use tpt_logos::prelude::*;

#[refine(ensures(result == (x as i32) as i64))]
fn cast(x: i64) -> i64 {
    (x as i32) as i64
}

fn main() {}
