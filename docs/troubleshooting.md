# Troubleshooting

Everything in tpt-logos is fail-closed. A failed proof is a failed build; there
is no silent fallback. The messages below tell you which component stopped.

Start with `cargo logos doctor`: it checks the solver, `logos.consts`,
`logos.caps`, the cache and whether the crate has any annotations, without
building.

## “could not run Z3 at `z3`”

Z3 is not installed or not visible to the compiler. Install it:

- Windows: `scoop install z3` (or download a release)
- macOS: `brew install z3`
- Debian/Ubuntu: `apt-get install z3`

Or point at a specific binary:

```sh
export LOGOS_Z3_PATH=/opt/z3/bin/z3
```

Verify outside the build: `z3 -version`.

## “Z3 did not answer within …”

The obligation is too large for the budget. Options, in order:

1. Simplify predicates (fewer nonlinear multiplications/divisions).
2. Raise `LOGOS_Z3_TIMEOUT_MS` (for example `30000`).
3. Enable Tier 2 with an oracle that can prune irrelevant assertions.
4. Split the function so each helper has a smaller contract.

The timeout passed to Z3 is soft; if the solver ignores it, the wrapper kills
the process 1 second later and reports the same fail-closed error. `unknown` is
treated exactly like a timeout: the build stops.

## “refinement predicates are contradictory”

The solver returned `unsat` where a model was required. For example:

```rust
#[refine(x > 0, x < 0)] // impossible
```

Check the conjunction, including type bounds (a `u8` parameter is implicitly
`0..=255`).

## “`ensures` did not verify”

The negated postcondition is satisfiable, so the property does not hold for every
input. The error includes a Z3 model when one is available.

Remember that integer parameters are modelled as unbounded SMT `Int`s with their
Rust type bounds. The tail expression's result is checked against the declared
return type before `ensures` is proved, so `result > x` for `x + 1` requires
`x < i64::MAX`. Intermediate overflows inside a larger expression are **not**
modelled yet; use `checked_*` methods and explicit bounds when they matter.

`ensures` currently requires a body that is a single tail expression or
`return <expr>;`. Move complex bodies into a helper and annotate that helper.

## “`NAME` … is neither a function parameter nor a known constant”

Free names are not guessed. Declare the constant in `logos.consts` or
`LOGOS_CONST_NAME`, or make it a parameter. Only integer parameters can appear in
predicates.

## “unknown capability `…`”

Add it to `logos.caps` or `LOGOS_CAPS`, or use a built-in capability:
`READ`, `WRITE`, `READ_WRITE`, `EXEC`, `ADMIN`. A capability must grant every
right listed in `requires = "..."`.

## “could not prove … by equality saturation”

The rewrite budget was exhausted or the identity is false. Check the identity
first; then raise the limits:

```rust
#[rewrite(nodes = 20000, iters = 40, time_ms = 800)]
```

Equality saturation is not a general theorem prover. It knows the rule set in
`tpt-logos-rewrite/src/rules.rs` (commutativity, associativity, distributivity,
identities, min/max, and matrix analogues).

## Cache surprises

- Cache location: `<target>/logos-cache/v1`.
- Clear it: `cargo logos cache clean`.
- Disable it: `LOGOS_NO_CACHE=1`.
- Cache entries include the engine version and `z3 -version`, so upgrades
  invalidate them automatically. Checking the version costs one `z3 -version`
  probe per compiler process, not one per obligation.
- Tier 3 never reads the cache unless `--keep-cache` is passed.
- `--clean` removes build artifacts but not the query cache; combine it with
  `--keep-cache` to re-expand macros while reusing verdicts.

## Verifying that proofs actually ran

Run:

```sh
cargo logos verify
```

The proof log at `<target>/logos-proofs.log` lists every obligation with
`PASS`/`CACHE`/`FAIL`/`SKIP` (each process writes a sibling
`logos-proofs.log.<pid>.log`; the CLI aggregates them). The CLI passes an
absolute path, so compiler processes with a different working directory still
write where the summary reads. Use `--require-proofs` to fail when a project has
no annotations at all.

## Wasm / cross-compilation

The macros run on the host during expansion. Z3 must be available on the host,
not the target. No solver code is linked into the output binary.
