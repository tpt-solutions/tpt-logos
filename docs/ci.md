# CI with the reusable action

The repository root contains a composite GitHub Action (`action.yml`) that:

1. installs Z3 when it is not already on `PATH`,
2. installs `cargo-logos` from the action checkout (no crates.io publish needed),
3. runs `cargo logos doctor`,
4. runs `cargo logos verify` and fails on any unproved obligation.

## Minimal workflow

```yaml
name: logos

on:
  push:
    branches: [main, master]
  pull_request:

jobs:
  verify:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - name: Verify
        uses: tpt-solutions/tpt-logos@v0.1.0
        with:
          args: --clean --require-proofs
```

`--clean` is important: an incremental build can reuse macro artifacts and
record no obligations. `--require-proofs` turns "no annotations at all" into a
failure, so a CI job cannot silently pass after the annotations are removed.

## Inputs

| Input | Default | Purpose |
| --- | --- | --- |
| `args` | `--clean --require-proofs` | Arguments for `cargo logos verify`. |
| `manifest-path` | *(discovery)* | Verify a specific `Cargo.toml`. Passed to `doctor` and `verify`. |
| `working-directory` | `.` | Directory to run from (useful in monorepos). |
| `install-z3` | `true` | Install Z3 when it is missing. |
| `z3-path` | *(empty)* | Explicit solver. Skips installation and sets `LOGOS_Z3_PATH`. |
| `cargo-logos-args` | *(empty)* | Extra arguments for `cargo install`. |

## Operating systems

| Runner | Z3 installation |
| --- | --- |
| Linux | `apt-get install -y z3` (skipped when `z3` is already present). |
| macOS | `brew install z3` (skipped when `z3` is already present). |
| Windows | `choco install z3` (best effort; pass `z3-path` if unavailable). |

The action does not require a published `cargo-logos`: it builds the CLI from
the action checkout with
`cargo install --path crates/cargo-logos --locked --debug`.

## Monorepo

```yaml
- name: Verify the core crate
  uses: tpt-solutions/tpt-logos@v0.1.0
  with:
    manifest-path: crates/core/Cargo.toml
    args: --clean --require-proofs

- name: Verify the service crate
  uses: tpt-solutions/tpt-logos@v0.1.0
  with:
    manifest-path: crates/service/Cargo.toml
    args: --clean --require-proofs
```

Alternatively, pass `-p` through `args` and run from the workspace root:

```yaml
- uses: tpt-solutions/tpt-logos@v0.1.0
  with:
    args: --clean --require-proofs -p core -p service
```

## Manual CI (without the action)

Until `cargo-logos` is published, replace `cargo install cargo-logos` with a
checkout and `cargo install --path crates/cargo-logos`.

```yaml
jobs:
  verify:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
      - run: sudo apt-get update && sudo apt-get install -y z3
      - run: cargo install cargo-logos
      - run: cargo logos doctor
      - run: cargo logos verify --clean --require-proofs
```

## Caching

Tier 3 ignores the query cache unless `--keep-cache` is passed. The reusable
action deliberately does not enable it: CI should ask Z3 again. Cache Cargo
artifacts (for example with `Swatinem/rust-cache`) to speed up the build, not
the solver verdicts.

## Troubleshooting CI

- `Z3: could not run ...` — pass `z3-path` or install Z3 before the action.
- `no tpt-logos obligations were recorded` — `--require-proofs` was set but the
  crate has no annotations, or an incremental build reused artifacts. Keep
  `--clean`.
- A timeout on a large obligation — raise `LOGOS_Z3_TIMEOUT_MS` through `env:`
  on the step, or simplify the predicate.
