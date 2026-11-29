//! End-to-end macro tests (Tier 1, with a real Z3).

use tpt_logos::prelude::*;
use tpt_logos::testing::{summarise, MockCapabilityContext, ProofStatus};

#[refine(len > 0, len <= MAX_DIM)]
fn create_matrix(len: usize) -> usize {
    len
}

#[refine(x >= 0, x < i64::MAX, ensures(result > x))]
fn successor(x: i64) -> i64 {
    x + 1
}

#[refine(value < MAX_DIM)]
fn bounded(value: usize) -> usize {
    value
}

// Every arithmetic subexpression is checked, not just the final value:
// `(x + 1) + 1` needs `x < i64::MAX - 1`.
#[refine(x >= 0, x < i64::MAX - 1, ensures(result > x))]
fn increment_twice(x: i64) -> i64 {
    (x + 1) + 1
}

// Arithmetic in a condition is not part of the returned value, so a wide `u64`
// operand is not checked against the `u8` return type.
#[refine(x <= 1000, ensures(result == 1))]
fn condition_only(x: u64) -> u8 {
    if x + 1 > 0 {
        1
    } else {
        0
    }
}

#[prove_archon(cap = "READ_WRITE", requires = "READ")]
fn write_shared(bytes: &mut [u8], value: u8) {
    bytes[0] = value;
}

#[rewrite]
fn distributivity(a: i64, b: i64, c: i64) {
    tpt_logos::assert_eq!(a * (b + c), (a * b) + (a * c));
}

#[rewrite]
fn matrix_associativity(a: i64, b: i64, c: i64) {
    tpt_logos::assert_eq!(a.matmul(b).matmul(c), a.matmul(b.matmul(c)));
}

#[test]
fn refined_functions_keep_their_runtime_behaviour() {
    assert_eq!(create_matrix(4), 4);
    assert_eq!(successor(41), 42);
    assert_eq!(bounded(3), 3);
    assert_eq!(increment_twice(40), 42);
    assert_eq!(condition_only(1000), 1);

    let mut bytes = [0u8; 1];
    write_shared(&mut bytes, 9);
    assert_eq!(bytes[0], 9);

    distributivity(2, 3, 4);
    matrix_associativity(5, 6, 7);
}

#[test]
fn mock_capability_context_grant_and_deny() {
    let mut context = MockCapabilityContext::new();
    context.grant("AUDIT", ["READ"]);
    assert!(context
        .check("AUDIT", &["READ".to_string()], None)
        .is_granted());
    assert!(!context
        .check("AUDIT", &["WRITE".to_string()], None)
        .is_granted());
}

#[test]
fn proof_log_summary_is_fail_closed() {
    let summary = summarise("PASS\ta\tok\nFAIL\tb\tbad\n");
    assert_eq!(summary.passed, 1);
    assert_eq!(summary.failed, 1);
    assert!(!summary.is_success());
    assert_eq!(ProofStatus::Failed.as_str(), "FAIL");
}
