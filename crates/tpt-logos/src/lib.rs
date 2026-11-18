//! # tpt-logos
//!
//! Compile-time verification orchestration for the tpt ecosystem: refinement
//! predicates discharged by Z3, capability coverage proofs and algebraic
//! identities proved by equality saturation.
//!
//! ```rust
//! use tpt_logos::prelude::*;
//!
//! #[refine(len > 0, len <= 1024)]
//! pub fn create_buffer(len: usize) -> usize {
//!     len
//! }
//! ```
//!
//! The macros run during expansion. If Z3 is missing, answers `unknown`, or the
//! obligation fails, compilation stops (fail-closed). The annotated functions
//! are emitted unchanged, so the checks cost nothing at runtime.
//!
//! ## Tiers
//!
//! * **Tier 1** — cached Z3 queries during `cargo check` (default).
//! * **Tier 2** — `--features tpt-logos/eve-prune` plus `LOGOS_ORACLE_CMD` for
//!   oracle-guided pruning.
//! * **Tier 3** — `cargo logos verify` for exhaustive, uncached CI proofs.
//!
//! See `docs/tier-model.md`, `docs/env-vars.md` and
//! `docs/troubleshooting.md` in the repository.
//!
//! License: MIT OR Apache-2.0 · Copyright TPT Solutions

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub use tpt_logos_core as core;
pub use tpt_logos_macros::{prove_archon, refine, rewrite};
pub use tpt_logos_rewrite as rewrite_engine;

pub use tpt_logos_core::{
    capability::{CapabilityContext, CapabilitySet, CapabilityVerdict},
    engine::discharge::{discharge, DischargeOptions, DischargeReport},
    engine::predicate::{LowerError, Lowerer, Term},
    engine::smt::{Expect, SmtQuery, Sort},
    oracle::{CommandOracle, OracleAdvice, SmtObligation, VerificationOracle},
    rewrite::{RewriteDirection, RewriteRule, RuleSpec},
    ConstResolver,
};
pub use tpt_logos_rewrite::{
    builtin_rule_names, builtin_rules, check_equivalence, MathLanguage, ProofOutcome, RewriteRunner,
};

/// Mark an algebraic identity for `#[rewrite]` to prove.
///
/// The macro is a compile-time marker: `#[rewrite]` consumes the expression
/// trees before expansion, and at runtime this expands to nothing. It is
/// therefore integer/zero-overhead even for types that do not implement
/// `PartialEq`.
#[macro_export]
macro_rules! assert_eq {
    ($lhs:expr, $rhs:expr $(, $($rest:tt)*)?) => {{
        // Proof performed by #[tpt_logos::rewrite] at compile time.
    }};
}

/// The usual imports for annotating code.
pub mod prelude {
    pub use tpt_logos_macros::{prove_archon, refine, rewrite};
    pub use tpt_logos_rewrite::{Limits, ProofOutcome, RewriteRunner};

    pub use tpt_logos_core::capability::{CapabilityContext, CapabilityVerdict};
    pub use tpt_logos_core::oracle::{OracleAdvice, VerificationOracle};
    pub use tpt_logos_core::rewrite::{RewriteDirection, RewriteRule};
}

/// Re-export the mock contexts for downstream testing.
pub mod testing {
    pub use tpt_logos_core::capability::MockCapabilityContext;
    pub use tpt_logos_core::oracle::MockOracle;
    pub use tpt_logos_core::proof::{summarise, ProofStatus, ProofSummary};
}
