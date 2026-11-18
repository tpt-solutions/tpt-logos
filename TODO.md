# tpt-logos TODO

License: MIT OR Apache-2.0 · Copyright TPT Solutions

## Phase 0: Setup
- [ ] git init, .gitignore
- [ ] LICENSE-MIT / LICENSE-APACHE (TPT Solutions), license fields in Cargo.toml
- [ ] README.md, spec.md (from spec.txt)

## Phase 1: Foundation
- [ ] Cargo workspace (core, macros, rewrite, facade, cargo-logos)
- [ ] VerificationOracle trait
- [ ] CapabilityContext trait
- [ ] RewriteRule trait
- [ ] Facade crate `tpt-logos` with prelude + `eve-prune` feature

## Phase 2: SMT bridge (macros)
- [ ] Predicate parser (syn): comparisons, &&, ||, !, arithmetic, ensures
- [ ] SMT-LIB v2 emitter
- [ ] Const resolution for names like MAX_DIM
- [ ] z3 IPC wrapper (spawn, stdin, parse sat/unsat/unknown, timeout)
- [ ] Missing-z3 fail-closed error + LOGOS_Z3_PATH override
- [ ] `#[refine]` macro emitting compile_error! on unsat/unknown
- [ ] AST-hash cache in target/logos-cache
- [ ] `#[prove_archon(cap = "...")]` obligation macro
- [ ] Tier 2: eve-prune path via VerificationOracle
- [ ] trybuild tests (pass + compile-fail)

## Phase 3: Equality saturation (rewrite)
- [ ] egg dependency
- [ ] Math Language (add, mul, matrix ops, bounds)
- [ ] `#[rewrite]` macro + assert_eq! handling
- [ ] Runner with node/iter/time limits
- [ ] Tests: commutativity, associativity, distributivity

## Phase 4: Ecosystem hooks
- [ ] Mock VerificationOracle and CapabilityContext
- [ ] Draft integration PR doc: tpt-math
- [ ] Draft integration PR doc: tpt-archon
- [ ] Draft integration note: tpt-eve

## Phase 5: CLI & CI
- [ ] cargo-logos binary (`verify` subcommand, unpruned, no cache)
- [ ] GitHub Actions workflow (fmt, clippy, test, logos verify)
- [ ] Docs: tier model, env vars, troubleshooting

## Release
- [ ] cargo publish dry-run for all crates
- [ ] Tag v0.1.0
