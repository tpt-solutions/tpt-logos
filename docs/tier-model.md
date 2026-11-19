# The tiered verification model

tpt-logos deliberately separates **fast local feedback** from **exhaustive CI
proofs**. Every tier uses the same engine; they differ in caching and guidance.

## Tier 1 — Fast path (default)

`cargo check` expands each macro. For every obligation the engine:

1. lowers predicates to SMT-LIB v2,
2. fingerprints the query (declarations, assertions, expected answer and engine
   version), then validates the configured Z3 binary and reads its version (at
   most once per compiler process per executable),
3. looks up `target/logos-cache/v1/<hash>.txt`,
4. asks Z3 for a verdict only on a miss,
5. records the verdict for the proof log (if configured).

An unchanged obligation avoids a solver query; the engine still performs a
single `z3 -version` check per process. The cache never stores `unknown`, and a
missing/corrupt cache entry is a miss — never a proof.

**Cost:** first build O(queries); incremental builds avoid solver queries for
unchanged obligations.

## Tier 2 — AI-pruned path

Enable the feature:

```sh
cargo check --features tpt-logos/eve-prune
```

Configure an oracle:

```sh
export LOGOS_ORACLE_CMD="tpt-eve logos-oracle"
```

The engine sends the SMT-LIB script to the command on stdin. The oracle replies
with one line:

| Reply | Meaning |
| --- | --- |
| `KEEP` | Keep every assertion (no-op). |
| `PRUNE 0 2 5` | Keep only these zero-based assertion indices. |
| `REJECT <reason>` | Decline; the engine falls back to the full query. |

Empty output is treated as `KEEP`. Invalid indices, an empty keep-set, an
unknown reply, or a failed process are ignored with a note and the full query is
run. Pruning is therefore an optimisation, not a security boundary: Z3 still has
to produce the expected verdict for the reduced query.

`LOGOS_EVE_PRUNE=0` disables Tier 2 even when the feature is compiled in.
`tpt-eve` implements the same contract in-process through the
[`VerificationOracle`](../crates/tpt-logos-core/src/oracle.rs) trait.

## Tier 3 — Exhaustive CI

```sh
cargo logos verify
```

The subcommand:

1. runs `cargo check --workspace --all-targets`, or `cargo check --all-targets
   -p <spec>` when `-p/--package` is given (`--workspace` would otherwise win),
2. forces `LOGOS_NO_CACHE=1` and `LOGOS_EVE_PRUNE=0` unless `--keep-cache` is
   passed,
3. points `LOGOS_PROOF_LOG` at the absolute path
   `<target>/logos-proofs.log` (each compiler process writes
   `logos-proofs.log.<pid>.log` next to it),
4. summarises every obligation and exits nonzero on any `FAIL`, on a cargo
   failure, or (with `--require-proofs`) when nothing was proved.

Useful flags: `--manifest-path`, `-p/--package`, `--clean` (rebuild workspace
members so macros re-expand; independent of the cache), `--keep-cache` (reuse
cached verdicts; debug only), `--z3-timeout-ms`, `--require-proofs`. Everything
after `--` is forwarded to `cargo check`, for example
`cargo logos verify -- --all-features`.

Other subcommands: `cargo logos doctor` checks Z3, `logos.consts`, `logos.caps`,
the cache and the annotation count without building; `cargo logos init`
scaffolds constants, capabilities, an example and a CI workflow into a crate.

## Fail-closed rules

| Situation | Result |
| --- | --- |
| Z3 missing / cannot spawn | compile error with installation hints |
| Z3 soft timeout (`unknown`) | compile error |
| Z3 ignores the timeout / hangs | process killed after timeout + 1s; compile error |
| `unknown` | compile error |
| Refinement set unsatisfiable | compile error (contradictory predicates) |
| `ensures` violated | compile error with a model |
| Return value outside the declared integer range | compile error (add an overflow-free precondition) |
| Unknown constant or free name | compile error |
| Rewrite budget exhausted | compile error |
| Unknown capability / missing right | compile error |

There is no “warn and continue” mode by design. If you need to bypass a check
temporarily, remove or scope the annotation explicitly.
