# tpt-logos TODO

License: MIT OR Apache-2.0 · Copyright TPT Solutions

## Phase 0: Setup
- [x] git init, .gitignore
- [x] LICENSE-MIT / LICENSE-APACHE (TPT Solutions), license fields in Cargo.toml
- [x] README.md, spec.md (from spec.txt)

## Phase 1: Foundation
- [x] Cargo workspace (core, macros, rewrite, facade, cargo-logos)
- [x] VerificationOracle trait
- [x] CapabilityContext trait
- [x] RewriteRule trait
- [x] Facade crate `tpt-logos` with prelude + `eve-prune` feature

## Phase 2: SMT bridge (macros)
- [x] Predicate parser (syn): comparisons, &&, ||, !, arithmetic, ensures
- [x] SMT-LIB v2 emitter
- [x] Const resolution for names like MAX_DIM
- [x] z3 IPC wrapper (spawn, stdin, parse sat/unsat/unknown, soft timeout, hard kill watchdog)
- [x] Missing-z3 fail-closed error + LOGOS_Z3_PATH override
- [x] `#[refine]` macro emitting compile_error! on unsat/unknown
- [x] AST-hash cache in target/logos-cache
- [x] `#[prove_archon(cap = "...")]` obligation macro
- [x] Tier 2: eve-prune path via VerificationOracle
- [x] trybuild tests (pass + compile-fail)

## Phase 3: Equality saturation (rewrite)
- [x] egg dependency
- [x] Math Language (add, mul, matrix ops, bounds)
- [x] `#[rewrite]` macro + assert_eq! handling
- [x] Runner with node/iter/time limits
- [x] Tests: commutativity, associativity, distributivity

## Phase 4: Ecosystem hooks
- [x] Mock VerificationOracle and CapabilityContext
- [x] Draft integration PR doc: tpt-math
- [x] Draft integration PR doc: tpt-archon
- [x] Draft integration note: tpt-eve

## Phase 5: CLI & CI
- [x] cargo-logos binary (`verify` subcommand, unpruned, no cache)
- [x] GitHub Actions workflow (fmt, clippy, test, logos verify)
- [x] Docs: tier model, env vars, troubleshooting

## Post-review hardening
- [x] P0 soundness: reject `as`, `/`, `%` and `u128`, return-range obligation,
      `ensures` name validation, oracle pruning restricted to unsat, remove
      `mmul-comm`
- [x] P1 robustness: one Z3 probe per compiler process, hard process kill,
      `-p` without an implicit `--workspace`, `--clean` independent of
      `--keep-cache`, absolute proof-log paths, `--` Cargo passthrough,
      span-accurate diagnostics
- [ ] P2: interval/bit-vector overflow for intermediate expressions, matrix
      shape analysis, call-site precondition checks, host-width `usize`/`isize`
      bounds, rebuild tracking for `logos.consts` / `logos.caps` / env changes

## Adoption accelerators
- [x] `cargo logos doctor` (Z3, `logos.consts`, `logos.caps`, cache,
      annotations, environment)
- [x] `cargo logos init` (constants, capabilities, example, CI workflow,
      dependency insertion)
- [x] reusable composite GitHub Action (`action.yml`) and `docs/ci.md`
- [x] `cargo-generate` template (`template/`)
- [x] example gallery (`bounds`, `capabilities`, `algebra`, `matrix`, `slices`)
      and `docs/examples.md`
- [x] adoption, migration and comparison guide (`docs/adoption.md`)
- [x] CLI integration tests for `init` and `doctor` (`crates/cargo-logos/tests/cli.rs`)

## Release
- [x] cargo publish dry-run for all crates
- [x] Tag v0.1.0

### Release notes

- `cargo package` / `cargo publish --dry-run` succeeds for `tpt-logos-core`
  directly. Dependent crates need their unpublished `tpt-logos-*` path
  dependencies patched locally, because crates.io cannot resolve them until the
  lower crate is published:
  `--config 'patch.crates-io.<dep>.path="crates/<dep>"'`.
- Publish order: `tpt-logos-core` → `tpt-logos-rewrite` → `tpt-logos-macros` →
  `tpt-logos` → `cargo-logos`. See `docs/release.md` and `scripts/publish.sh`.
- Release gate: `cargo logos verify --clean --require-proofs` (39 proof records
  across all targets, 0 cached, 0 failed). Repeated labels are the same
  obligation re-expanded for the test and example targets; the range check adds
  one `refine:<fn>:range` record per `ensures` function. Proof records are
  written per compiler process (`<LOGOS_PROOF_LOG>.<pid>.log`) and aggregated by
  the CLI.
