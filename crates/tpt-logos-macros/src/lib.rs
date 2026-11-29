//! `tpt-logos-macros` — the compile-time verification gates.
//!
//! * [`macro@refine`] — refinement predicates and postconditions via Z3.
//! * [`macro@prove_archon`] — capability coverage via [`CapabilityContext`].
//! * [`macro@rewrite`] — algebraic identities via equality saturation.
//!
//! License: MIT OR Apache-2.0 · Copyright TPT Solutions

#![forbid(unsafe_code)]

extern crate proc_macro;

mod archon;
mod common;
mod refine;
mod rewrite;
mod tracking;

use proc_macro::TokenStream;

/// Prove refinement predicates at compile time.
///
/// ```ignore
/// #[tpt_logos::refine(len > 0, len <= MAX_DIM)]
/// pub fn create_matrix(len: usize) -> usize { len }
///
/// #[tpt_logos::refine(x >= 0, x < i64::MAX, ensures(result > x))]
/// pub fn successor(x: i64) -> i64 { x + 1 }
/// ```
///
/// Predicates are translated to SMT-LIB and discharged by Z3. Missing solver,
/// `unknown` answers and failed proofs are compile errors (fail-closed).
/// Tier 2 pruning is enabled with the `eve-prune` feature and
/// `LOGOS_ORACLE_CMD`.
#[proc_macro_attribute]
pub fn refine(attr: TokenStream, item: TokenStream) -> TokenStream {
    refine::expand(attr.into(), item.into()).into()
}

/// Prove that a capability covers the rights required by a function.
///
/// ```ignore
/// #[tpt_logos::prove_archon(cap = "READ_WRITE")]
/// pub unsafe fn write(ptr: *mut u8, value: u8) { core::ptr::write(ptr, value) }
/// ```
///
/// The active policy is the built-in capability table plus `logos.caps` and
/// `LOGOS_CAPS`. Unknown or insufficient capabilities fail the build.
#[proc_macro_attribute]
pub fn prove_archon(attr: TokenStream, item: TokenStream) -> TokenStream {
    archon::expand(attr.into(), item.into()).into()
}

/// Prove algebraic identities by equality saturation.
///
/// ```ignore
/// #[tpt_logos::rewrite]
/// pub fn distributivity(a: i64, b: i64, c: i64) {
///     logos::assert_eq!(a * (b + c), (a * b) + (a * c));
/// }
/// ```
///
/// Optional limits: `#[rewrite(nodes = 20000, iters = 40, time_ms = 800)]`.
#[proc_macro_attribute]
pub fn rewrite(attr: TokenStream, item: TokenStream) -> TokenStream {
    rewrite::expand(attr.into(), item.into()).into()
}
