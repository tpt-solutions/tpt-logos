use tpt_logos as logos;
use tpt_logos::prelude::*;

#[refine(len > 0, len <= 1024)]
fn bounded(len: usize) -> usize {
    len
}

#[refine(x >= 0, x < i64::MAX, ensures(result > x))]
fn successor(x: i64) -> i64 {
    x + 1
}

#[prove_archon(cap = "READ_WRITE")]
fn write(bytes: &mut [u8]) {
    bytes[0] = 1;
}

#[rewrite]
fn distributivity(a: i64, b: i64, c: i64) {
    logos::assert_eq!(a * (b + c), (a * b) + (a * c));
}

fn main() {
    let _ = bounded(1);
    let _ = successor(1);
    write(&mut [0u8; 1]);
    distributivity(1, 2, 3);
}
