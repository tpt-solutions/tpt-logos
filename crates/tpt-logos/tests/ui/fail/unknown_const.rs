use tpt_logos::prelude::*;

#[refine(x <= MISSING_CONST)]
fn missing(x: usize) {
    let _ = x;
}

fn main() {}
