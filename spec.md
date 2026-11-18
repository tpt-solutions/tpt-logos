tpt-logos: Compile-Time Verification Orchestration Layer
Status: Design Spec / Initial Commit
License: MIT OR Apache-2.0
Ecosystem: tpt-solutions
Architectural Twin: tpt-praxis (Runtime orchestration) → tpt-logos (Compile-time orchestration)
1. Vision & Motivation
Kani and Miri represent a post-hoc verification paradigm. They operate on MIR or LLVM IR, attempting to mathematically guarantee properties by simulating or exhaustively exploring program states after the fact. This results in massive state-space explosion, orders-of-magnitude slowdowns, and heavy dependency chains that violate first-principles Rust development.
tpt-logos replaces this paradigm with intrinsic, fail-closed, AST-level verification.
Instead of interpreting memory or exploring paths, tpt-logos acts as a lightweight orchestration facade. It extracts logical predicates directly from source code, proves equivalence via e-graphs, and delegates complex reasoning to neuro-symbolic AI (tpt-eve) and architectural guarantees (tpt-archon).
If the proof fails, compilation fails. Zero runtime overhead. Zero MIR bloat.
2. Core Principles
Fail-Closed Compilation: Verification is not an optional CI step; it is a gatekeeper in the developer loop. Unproven invariants block the build.
AST-Level, Not MIR-Level: Operate on syn/quote abstract syntax trees. Bypass the complexity and heaviness of MIR interpretation entirely.
Composability over Monoliths: Do not build a compiler. Provide lightweight macros and trait interfaces that glue existing, best-in-class tools (z3, egg) to the tpt ecosystem.
Architectural Immunity: Memory safety is proven via capability tokens (tpt-archon), not by simulating pointer arithmetic (miri).
3. Workspace Architecture
The repository is a Cargo workspace containing three tightly scoped crates:
3.1 tpt-logos-core (The Glue)
Defines the foundational trait interfaces that allow the broader tpt ecosystem to plug into the verification pipeline without tight coupling.
trait VerificationOracle: Defines how complex SMT queries can be pruned or guided. (Implemented by tpt-eve).
trait CapabilityContext: Defines how memory access proofs are validated against kernel tokens. (Implemented by tpt-archon).
trait RewriteRule: Standardizes the input/output format for equality saturation.
3.2 tpt-logos-macros (The "Flux" Replacement)
Procedural macros for Refinement Types and lightweight SMT bridging.
#[logos::refine(predicates)]: Parses function signatures and annotated predicates (e.g., len > 0, index < capacity). Translates them into SMT-LIB v2 format, invokes a local z3 binary via IPC, and emits a compile_error! if the solver returns unsat (for negated goals) or unknown.
Performance: Aggressively caches SMT queries based on a hash of the function's AST. Unchanged functions skip the Z3 invocation entirely.
3.3 tpt-logos-rewrite (The "Egg" Integration)
A specialized wrapper around the egg crate, stripped of generic boilerplate and pre-configured for the tpt ecosystem.
Provides the #[logos::rewrite] macro for defining algebraic simplification rules.
Includes a built-in Runner optimized for tpt-math ASTs (e.g., matrix operations, numeric bounds), ensuring equality saturation completes in milliseconds, not minutes.
4. Developer Experience (DX)
Here is how tpt-logos replaces heavy Kani/Miri harnesses with clean, intrinsic annotations.

use tpt_logos::prelude::*;
use tpt_math::{Matrix, MAX_DIM};
use tpt_archon::CapabilityToken;

// 1. REFINEMENT TYPES (Replaces Miri bounds-checking & Kani harnesses)
// Proven at compile-time via Z3. No runtime cost.
#[logos::refine(len > 0, len <= MAX_DIM)]
pub fn create_matrix(len: usize) -> Matrix {
    Matrix::new_unchecked(len) 
}

// 2. E-GRAPHS (Replaces heavy symbolic execution for math)
// Proves algebraic equivalence at compile time using equality saturation.
#[logos::rewrite]
pub fn matrix_distributivity(a: Matrix, b: Matrix, c: Matrix) {
    logos::assert_eq!(a * (b + c), (a * b) + (a * c));
}

// 3. ARCHITECTURAL IMMUNITY (Replaces Miri memory interpretation)
// Proves memory safety via tpt-archon capabilities, not pointer simulation.
#[logos::prove_archon(cap = "READ_WRITE")]
pub unsafe fn write_to_shared_memory(
    cap: CapabilityToken, 
    ptr: *mut u8, 
    val: u8
) {
    // The macro verifies `cap` mathematically covers `ptr`.
    // If valid, the write is guaranteed safe by the kernel architecture.
    core::ptr::write(ptr, val);
}

5. The Tiered Verification Pipeline
To ensure tpt-logos never becomes a "heavy crate" that ruins local compile times, it employs a three-tier execution strategy:
Tier 1: Fast Path (Default cargo check)
tpt-logos-macros performs lightweight AST hashing. If the SMT query for a function is cached and the AST is unchanged, verification is skipped (0ms overhead).
Tier 2: AI-Pruned Path (cargo check --features logos/eve-prune)
For novel or complex functions, the macro passes the SMT query to tpt-eve via the VerificationOracle trait. tpt-eve uses neuro-symbolic reasoning to prune irrelevant branches before the query hits Z3, preventing solver timeout.
Tier 3: Exhaustive CI (cargo logos verify)
A dedicated CLI binary runs the full, unpruned verification pipeline in GitHub Actions. This is the only environment where exhaustive, unguided proofs are executed, keeping the local developer loop blazing fast.
6. Ecosystem Integration Map
tpt Project
Integration with tpt-logos
tpt-eve
Implements VerificationOracle. Prunes SMT state spaces using symbolic reasoning augmentation.
tpt-archon
Implements CapabilityContext. Provides the mathematical proof that a capability token covers a memory address, bypassing Miri.
tpt-math
Primary consumer of tpt-logos-rewrite. Uses e-graphs to prove numeric and matrix algebraic identities at compile time.
tpt-telos
Long-term: The concepts of tpt-logos (refinement types, intrinsic proofs) will be absorbed natively into the tpt-telos compiler, making the macros obsolete.
tpt-praxis
Architectural twin. praxis orchestrates runtime fail-closed execution; logos orchestrates compile-time fail-closed verification.
7. Initial todo.md Checklist
Phase 1: Foundation
Initialize Cargo workspace (tpt-logos-core, tpt-logos-macros, tpt-logos-rewrite).
Define VerificationOracle and CapabilityContext traits in core.
Add dual MIT/Apache-2.0 licenses and spec.md.
Phase 2: The SMT Bridge (logos-macros)
Implement #[logos::refine] procedural macro using syn and quote.
Build lightweight Z3 IPC wrapper (spawn local z3, feed SMT-LIB, parse sat/unsat).
Implement AST-hashing cache to skip redundant Z3 calls.
Phase 3: Equality Saturation (logos-rewrite)
Add egg as a dependency.
Create #[logos::rewrite] macro tailored for tpt-math AST nodes.
Write unit tests proving basic algebraic identities (e.g., commutativity, distributivity).
Phase 4: Ecosystem Hooks
Create mock implementations of VerificationOracle and CapabilityContext for testing.
Draft integration PRs for tpt-math and tpt-archon to consume these traits.
Phase 5: CLI & CI
Build cargo-logos CLI binary for Tier 3 exhaustive CI verification.
Add GitHub Actions workflow for cargo logos verify.