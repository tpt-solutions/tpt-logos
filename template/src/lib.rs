//! {{project-name}} — a tpt-logos starter.
//!
//! Proofs run during macro expansion. If Z3 is missing, times out, or answers
//! `unknown`, compilation fails closed. The functions themselves are emitted
//! unchanged, so the proofs cost nothing at runtime.

use tpt_logos::prelude::*;

/// A refinement type: the precondition set must be satisfiable.
#[refine(len > 0, len <= MAX_DIM)]
pub fn create_buffer(len: usize) -> usize {
    len
}

/// A postcondition proved against the returned expression. The explicit upper
/// bound is required because `x + 1` overflows at `i64::MAX`.
#[refine(x >= 0, x < i64::MAX, ensures(result > x))]
pub fn successor(x: i64) -> i64 {
    x + 1
}

/// Capability coverage: `WRITE_AUDIT` is declared in `logos.caps`.
#[prove_archon(cap = "WRITE_AUDIT", requires = "READ,WRITE")]
pub fn write_shared(bytes: &mut [u8], value: u8) {
    bytes[0] = value;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_behave_as_declared() {
        assert_eq!(create_buffer(4), 4);
        assert_eq!(successor(41), 42);

        let mut bytes = [0u8; 1];
        write_shared(&mut bytes, 7);
        assert_eq!(bytes[0], 7);
    }
}
