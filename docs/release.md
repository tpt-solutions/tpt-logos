# Releasing tpt-logos

The workspace publishes five crates. Path dependencies mean **publish order
matters**: a crate cannot be uploaded until every `tpt-logos-*` dependency is
already on crates.io.

## Publish order

1. `tpt-logos-core`
2. `tpt-logos-rewrite` (depends on core)
3. `tpt-logos-macros` (depends on core, rewrite)
4. `tpt-logos` (depends on core, macros, rewrite)
5. `cargo-logos` (depends on core)

After each upload, crates.io needs a short moment to index the new version
before dependents can resolve it (the helper script waits between uploads).

## Pre-flight checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p cargo-logos
./target/debug/cargo-logos verify --clean --require-proofs
```

`cargo logos verify` is the release gate: it re-expands every macro, disables
the cache and Tier 2 pruning, and fails unless every obligation is proved.

## Dry run

`cargo publish --dry-run` for the first crate works directly. For the others it
needs to resolve unpublished path dependencies, so either publish core first or
patch the missing dependency to the local path:

```sh
cargo publish --dry-run -p tpt-logos-core
cargo publish --dry-run -p tpt-logos-rewrite \
  --config 'patch.crates-io.tpt-logos-core.path="crates/tpt-logos-core"'
cargo publish --dry-run -p tpt-logos-macros \
  --config 'patch.crates-io.tpt-logos-core.path="crates/tpt-logos-core"' \
  --config 'patch.crates-io.tpt-logos-rewrite.path="crates/tpt-logos-rewrite"'
cargo publish --dry-run -p tpt-logos \
  --config 'patch.crates-io.tpt-logos-core.path="crates/tpt-logos-core"' \
  --config 'patch.crates-io.tpt-logos-macros.path="crates/tpt-logos-macros"' \
  --config 'patch.crates-io.tpt-logos-rewrite.path="crates/tpt-logos-rewrite"'
cargo publish --dry-run -p cargo-logos \
  --config 'patch.crates-io.tpt-logos-core.path="crates/tpt-logos-core"'
```

The patch flags only affect resolution during packaging; the published manifests
still point at the registry versions.

## Actual release

```sh
cargo login
./scripts/publish.sh            # asks for confirmation before each upload
./scripts/publish.sh --execute  # non-interactive
```

The script runs `cargo publish --dry-run`-style verification, uploads in order
and waits for the index between steps. `--sleep <seconds>` overrides the wait
(default 30).

PowerShell equivalent, step by step:

```powershell
cargo publish -p tpt-logos-core
Start-Sleep -Seconds 30
cargo publish -p tpt-logos-rewrite
Start-Sleep -Seconds 30
cargo publish -p tpt-logos-macros
Start-Sleep -Seconds 30
cargo publish -p tpt-logos
Start-Sleep -Seconds 30
cargo publish -p cargo-logos
```

## Tagging

After all five uploads succeed:

```sh
git tag -a v0.1.0 -m "tpt-logos 0.1.0"
git push origin v0.1.0
```

## Checklist

- [ ] `Cargo.toml` workspace version is the intended release version.
- [ ] `README.md` and `spec.md` are current.
- [ ] `cargo logos verify --clean --require-proofs` passes with Z3 installed.
- [ ] All five crates package and publish in order.
- [ ] `git tag v0.1.0` exists locally (push when ready).
