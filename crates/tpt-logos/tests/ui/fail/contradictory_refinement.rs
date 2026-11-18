use tpt_logos::prelude::*;

#[refine(x > 0, x < 0)]
fn impossible(x: usize) {
    let _ = x;
}

fn main() {}
