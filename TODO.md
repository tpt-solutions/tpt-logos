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

## Review follow-ups (2026-11-29)

### Blockers and CI
- [ ] `cargo fmt --all --check` fails on `crates/cargo-logos/src/target.rs`; run `cargo fmt` and keep the CI gate green
- [ ] Adoption blocker: `template/Cargo.toml` and `cargo logos init` depend on `tpt-logos = "0.1.0"` from crates.io, which is unpublished. Publish first, or fall back to a git/path dependency until then
- [ ] Add a CI matrix for Windows and macOS; the action advertises them but only `ubuntu-latest` is tested
- [ ] Make the Windows Z3 install in `action.yml` fail loudly instead of `continue-on-error`, or document the fallback clearly
- [ ] Reconcile `spec.txt` and `spec.md` (two copies of the same spec) and decide which is canonical

### Soundness and caching
- [ ] Replace the `DefaultHasher` cache key (`engine/smt.rs`, `engine/discharge.rs`) with a SHA-256 digest of the SMT text; `DefaultHasher` is not stable across Rust releases and is only 64 bits
- [ ] Add a test that a cache entry is ignored when the Z3 version or engine version changes

### Diagnostics and tooling
- [ ] `cargo logos verify --message-format json` (and SARIF output for code scanning)
- [ ] `cargo logos explain <fn>`: print the predicate, the generated SMT-LIB script and any counterexample bindings
- [ ] `cargo logos watch`: re-run verification on save, using the cache
- [ ] Action uploads the proof log and SMT scripts as an artifact and writes a job-summary table
- [ ] Pre-commit recipe and VS Code task for `doctor` and `verify`

### Adoption
- [ ] `cargo logos new <name>` built into the CLI, so `cargo-generate` is not required
- [ ] `cargo logos suggest`: scan existing `assert!`/`debug_assert!` checks and propose `#[refine(...)]` preconditions
- [ ] Worked "port an existing crate" example in `docs/examples.md`
- [ ] "First proof in 60 seconds" section near the top of the README using a command that works today
- [ ] Browser playground: paste a predicate, see the SMT and verdict

### Ideas (exploratory)
- [ ] Differential tests: generate random inputs and check that Rust evaluation agrees with the SMT encoding for lowered predicates
- [ ] Suggest `ensures` clauses from a function's return expression
- [ ] Verified-build badge reporting the proof count from the last green run
