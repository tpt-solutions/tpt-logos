use tpt_logos as logos;
use tpt_logos::prelude::*;

#[rewrite]
fn wrong_identity(a: i64, b: i64) {
    logos::assert_eq!(a + b, a * b);
}

fn main() {}
