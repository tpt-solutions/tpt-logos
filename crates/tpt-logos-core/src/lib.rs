//! `tpt-logos-core` — foundational trait interfaces and the AST-level SMT engine
//! used by `tpt-logos-macros` and `cargo-logos`.
//!
//! The crate deliberately contains no per-project policy: it parses predicates,
//! emits SMT-LIB v2, talks to a local `z3` binary and caches results. Consumers
//! plug in ecosystem behaviour through [`VerificationOracle`],
//! [`CapabilityContext`] and [`RewriteRule`].
//!
//! License: MIT OR Apache-2.0 · Copyright TPT Solutions

#![forbid(unsafe_code)]

pub mod cache;
pub mod capability;
pub mod consts;
pub mod engine;
pub mod oracle;
pub mod pointer;
pub mod proof;
pub mod rewrite;
pub mod z3;

pub use capability::{
    CapabilityContext, CapabilitySet, CapabilityVerdict, MockCapabilityContext, PolicyContext,
};
pub use consts::ConstResolver;
pub use engine::discharge::{discharge, DischargeOptions, DischargeReport};
pub use engine::predicate::{expr_to_string, Intermediate, LowerError, Lowerer, Term};
pub use engine::smt::{Decl, Expect, SmtQuery, Sort};
pub use oracle::{CommandOracle, OracleAdvice, SmtObligation, VerificationOracle};
pub use pointer::PointerWidth;
pub use rewrite::{RewriteDirection, RewriteRule, RuleSpec};
pub use z3::{SatStatus, SolverOutput, Z3Config, Z3Error};

/// Version of the engine, embedded in cache keys so that upgrading the crate
/// invalidates previously cached solver answers.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");
