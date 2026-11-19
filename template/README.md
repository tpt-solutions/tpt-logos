# {{project-name}}

A Rust crate scaffolded with [tpt-logos](https://github.com/tpt-solutions/tpt-logos):
refinement predicates are discharged by Z3, capability coverage is proved
against architectural tokens, and algebraic identities are proved by equality
saturation — all during macro expansion.

## Requirements

- Rust stable
- Z3 on `PATH` (or `LOGOS_Z3_PATH` pointing at it):
  - Windows: `scoop install z3`
  - macOS: `brew install z3`
  - Debian/Ubuntu: `apt-get install z3`

## Try it

```sh
cargo test
cargo install cargo-logos
cargo logos doctor
cargo logos verify --clean --require-proofs
```

`logos.consts` defines integer constants for predicates. `logos.caps` defines
the capability policy used by `#[prove_archon]`. Both are optional but are read
from the crate root.

## CI

`.github/workflows/logos.yml` uses the reusable
`tpt-solutions/tpt-logos@v0.1.0` action, which installs Z3, runs
`cargo logos doctor`, and then verifies the crate fail-closed.
