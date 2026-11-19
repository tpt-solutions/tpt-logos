# tpt-logos

**Compile-time verification orchestration for Rust.** Refinement predicates are
discharged by Z3, capability coverage is proved against architectural tokens, and
algebraic identities are proved by equality saturation — all during macro
expansion, with zero runtime overhead and zero MIR bloat.

If a proof fails, the build fails. Verification is a gatekeeper, not an optional
CI step.

- License: MIT OR Apache-2.0
- Copyright TPT Solutions
- Status: `0.1.0` — initial implementation of the design in [`spec.md`](spec.md)

## Why

Kani and Miri explore programs *after* type checking. tpt-logos works *before*
code generation: it extracts logical predicates from `syn` ASTs, proves them with
the best available tool, and emits plain functions unchanged. The result is an
intrinsic, fail-closed verification layer that does not slow down the compiled
program.

## Requirements

- Rust stable (edition 2021)
- A local [Z3](https://github.com/Z3Prover/z3/releases) binary on `PATH`, or
  `LOGOS_Z3_PATH` pointing at it
  - Windows: `scoop install z3`
  - macOS: `brew install z3`
  - Debian/Ubuntu: `apt-get install z3`

The build fails closed when Z3 is missing, times out, or answers `unknown`.

## Quick start

```rust
use tpt_logos::prelude::*;

// Refinement types: predicates are checked for consistency at compile time.
#[refine(len > 0, len <= MAX_DIM)]
pub fn create_matrix(len: usize) -> usize {
    len
}

// Postconditions are proved against the returned expression. The explicit
// upper bound is required: `x + 1` overflows at `i64::MAX`.
#[refine(x >= 0, x < i64::MAX, ensures(result > x))]
pub fn successor(x: i64) -> i64 {
    x + 1
}

// Architectural immunity: the capability must cover the required rights.
#[prove_archon(cap = "READ_WRITE")]
pub fn write_shared(bytes: &mut [u8], value: u8) {
    bytes[0] = value;
}
```

```rust
use tpt_logos as logos;
use tpt_logos::prelude::*;

// Algebraic identities are proved by equality saturation.
#[rewrite]
pub fn distributivity(a: i64, b: i64, c: i64) {
    logos::assert_eq!(a * (b + c), (a * b) + (a * c));
}
```

Preconditions are assumptions for the proof, not runtime checks: `#[refine]`
proves the body under the stated preconditions and does not insert an `assert!`
at call sites. Pair it with a checked constructor or a `debug_assert!` when the
precondition must hold at runtime. `ensures` proofs also include a range check,
so contracts such as `result > x` require an overflow-free precondition.

Constants such as `MAX_DIM` are resolved from a `logos.consts` file in the crate
root, `LOGOS_CONST_*` environment variables, or the built-in integer limits
(`U8_MAX`, `I64_MIN`, …).

```text
# logos.consts
MAX_DIM = 1024
```

## Adopting tpt-logos

New crate:

```sh
cargo generate --git https://github.com/tpt-solutions/tpt-logos template
```

Existing crate:

```sh
cargo install cargo-logos
cargo logos init       # logos.consts, logos.caps, an example and a CI workflow
cargo logos doctor     # check Z3, configuration, cache and annotations
cargo logos verify --clean --require-proofs
```

`init` is additive and idempotent; it never overwrites files unless `--force` is
passed. `doctor` is read-only and exits nonzero when Z3 or the configuration
cannot support verification.

> Until the crates are published, install the CLI from a checkout with
> `cargo install --path crates/cargo-logos`.

- [Adoption and migration guide](docs/adoption.md)
- [CI with the reusable action](docs/ci.md)
- [Example gallery](docs/examples.md)

## Tiers

| Tier | Command | Behaviour |
| --- | --- | --- |
| **1** | `cargo check` | Cached verdicts; unchanged queries avoid a solver query. |
| **2** | `cargo check --features tpt-logos/eve-prune` | An oracle (`LOGOS_ORACLE_CMD`) may prune irrelevant assertions before Z3. |
| **3** | `cargo logos verify` | Full, uncached, unpruned pipeline with a proof log; used in CI. |

See [`docs/tier-model.md`](docs/tier-model.md) for details.

## Crates

| Crate | Role |
| --- | --- |
| `tpt-logos-core` | Traits (`VerificationOracle`, `CapabilityContext`, `RewriteRule`), predicate lowering, SMT-LIB emitter, Z3 IPC, cache, proof log. |
| `tpt-logos-macros` | `#[refine]`, `#[prove_archon]`, `#[rewrite]`. |
| `tpt-logos-rewrite` | Math language, bounded equality-saturation runner, Rust-expression lowering. |
| `tpt-logos` | Facade: prelude, re-exports, `eve-prune` feature, proof-marker `assert_eq!`. |
| `cargo-logos` | Tier 3 CLI: `cargo logos verify`, `doctor`, `init`, `cache clean`. |

## Environment variables

| Variable | Purpose |
| --- | --- |
| `LOGOS_Z3_PATH` | Explicit Z3 executable. |
| `LOGOS_Z3_TIMEOUT_MS` | Soft per-query timeout (default `5000`); the solver process is killed 1s after it expires. |
| `LOGOS_NO_CACHE` | Disable the query cache (`1`/`true`). |
| `LOGOS_CACHE` | Set to `0` to disable the cache. |
| `LOGOS_CONST_<NAME>` | Define a predicate constant. |
| `LOGOS_CAPS` | Extra capability policy (`NAME=R1,R2;…`). |
| `LOGOS_ORACLE_CMD` | Tier 2 oracle command. |
| `LOGOS_EVE_PRUNE` | Set to `0` to disable Tier 2 even when the feature is on. |
| `LOGOS_PROOF_LOG` | Base path for per-process proof records (`<path>.<pid>.log`). |

Full reference: [`docs/env-vars.md`](docs/env-vars.md).
Troubleshooting: [`docs/troubleshooting.md`](docs/troubleshooting.md).

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p cargo-logos -- verify
```

## Releasing

Publish order, dry-run commands and the tag checklist are in
[`docs/release.md`](docs/release.md). `scripts/publish.sh` automates the
ordered upload for maintainers.

## Ecosystem integration

- [tpt-math](docs/integration/tpt-math.md) — consumer of `tpt-logos-rewrite`.
- [tpt-archon](docs/integration/tpt-archon.md) — implements `CapabilityContext`.
- [tpt-eve](docs/integration/tpt-eve.md) — implements `VerificationOracle`.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
