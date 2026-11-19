# Adopting tpt-logos

tpt-logos is additive: it does not replace your types, runtime checks or test
suite. It adds compile-time obligations to functions you already have and emits
those functions unchanged.

This guide covers three paths:

1. **New crate** — start from the `cargo-generate` template.
2. **Existing crate** — scaffold configuration with `cargo logos init`.
3. **Existing invariants** — migrate comments, assertions and docs into
   refinement predicates.

## New crate

```sh
cargo generate --git https://github.com/tpt-solutions/tpt-logos template
cd <project>
cargo test
```

The template is in [`template/`](../template) and contains:

| File | Purpose |
| --- | --- |
| `src/lib.rs` | Two `#[refine]` contracts (one with `ensures`) and one capability proof. |
| `logos.consts` | Integer constants for predicates (`MAX_DIM`). |
| `logos.caps` | Capability policy (`WRITE_AUDIT = READ,WRITE`). |
| `.github/workflows/logos.yml` | Reusable-action CI, fail-closed. |

The template depends on `tpt-logos = "0.1.0"`. Until the crates are published,
point that line at a local checkout with `path = "..."`.

## Existing crate

Install the CLI once:

```sh
cargo install cargo-logos
```

> Until the crates are published, install from a checkout instead:
> `cargo install --path crates/cargo-logos`.

Then scaffold inside the crate:

```sh
cargo logos init
```

`init` is additive and idempotent. It writes:

| File | Created when | Notes |
| --- | --- | --- |
| `logos.consts` | missing | `MAX_DIM = 1024`, comments explain the syntax. |
| `logos.caps` | missing | `AUDIT` and `WRITE_AUDIT` examples. |
| `examples/logos_quickstart.rs` | missing | A runnable example using both files. |
| `.github/workflows/logos.yml` | missing | Uses `tpt-solutions/tpt-logos@v0.1.0`. |
| `Cargo.toml` | no `tpt-logos` dependency | Inserts one line under `[dependencies]`. |

Existing files are never overwritten unless `--force` is passed. Use
`--skip-dependency` when the dependency is managed elsewhere, and `--path DIR`
to scaffold another crate. Init refuses to run in a virtual workspace; run it
inside a member crate instead.

Review the generated files, then run:

```sh
cargo logos doctor
cargo run --example logos_quickstart
cargo logos verify --clean --require-proofs
```

## Doctor

`cargo logos doctor` is a read-only pre-flight check:

| Check | Failure? | What it reports |
| --- | --- | --- |
| Z3 | yes | Resolved executable and `z3 -version`. |
| Z3 timeout | no | `LOGOS_Z3_TIMEOUT_MS`, or a warning when it is malformed. |
| Package / dependency | no | Package name and whether `tpt-logos` is declared. |
| `logos.consts` | no | Parsed count plus malformed lines the engine would skip. |
| `logos.caps` | no | Parsed capability sets plus malformed lines. |
| Cache | no | Root path, entry count and whether it is enabled. |
| Annotations | no | Number of `refine` / `prove_archon` / `rewrite` attributes. |
| Environment | no | Every set `LOGOS_*` override. |

Failures exit nonzero. Warnings exit zero unless `--strict` is passed. Doctor
never writes files or clears the cache.

## Migrating existing invariants

### Preconditions

Turn assumptions into `#[refine(...)]` predicates:

```rust
// Before: an unchecked assumption in a comment.
/// `len` must be positive and at most 1024.
pub fn create_buffer(len: usize) -> usize { len }

// After: the assumption set is checked for consistency at compile time.
#[refine(len > 0, len <= MAX_DIM)]
pub fn create_buffer(len: usize) -> usize { len }
```

Preconditions are **assumptions for the proof**, not runtime checks. Keep the
existing `assert!`, constructor or `debug_assert!` when the value crosses a
trust boundary. This is deliberate: tpt-logos proves the body under the stated
conditions; it does not insert guards at call sites.

### Postconditions

`ensures(result > x)` is proved against the returned expression. The expression
must fit the declared return type first, which is why the bound below is
required:

```rust
#[refine(x >= 0, x < i64::MAX, ensures(result > x))]
pub fn successor(x: i64) -> i64 { x + 1 }
```

`ensures` bodies must be a single tail expression or `return <expr>;`. Move
branching logic into a helper with its own contract.

### Constants

Lift magic numbers into `logos.consts` or `LOGOS_CONST_*`:

```text
MAX_DIM = 1024
STACK_CAPACITY = 64
```

A name used in a predicate must be a parameter, a declared constant, a built-in
integer limit, or `result` inside `ensures`. Anything else is a compile error,
not an uninterpreted symbol.

### Capabilities

Describe your policy in `logos.caps`, then declare what each privileged function
needs:

```text
WRITE_AUDIT = READ,WRITE
```

```rust
#[prove_archon(cap = "WRITE_AUDIT", requires = "READ,WRITE", target = "audit-log")]
pub fn append(entry: &[u8]) { /* ... */ }
```

Unknown capabilities and missing rights are compile errors.

### Algebraic identities

Move identities from comments or property tests into `#[rewrite]`:

```rust
#[rewrite]
pub fn distributivity(a: i64, b: i64, c: i64) {
    logos::assert_eq!(a * (b + c), (a * b) + (a * c));
}
```

The marker expands to nothing at runtime. Keep the property test if you want to
exercise concrete values; the rewrite proof covers the algebraic law.

## How tpt-logos compares

| Tool | Runs | Strength | Trade-off |
| --- | --- | --- | --- |
| **tpt-logos** | During macro expansion (`syn` AST) | Integer refinements, capability coverage, algebraic identities; fail-closed; zero runtime overhead; stable Rust | Integer-only predicates; no `/`, `%`, `as` or `u128`; `ensures` limited to a tail expression; no call-site checks yet |
| `contracts`-style crates | Runtime assertions | Easy to adopt; works on any type | Checks run in production unless disabled; not a proof |
| `refinement`-style crates | Runtime / const-generic checks | Expressive predicates in Rust syntax | Predicates execute; not discharged by a solver |
| Flux (liquid types) | Rust compiler plugin | Expressive refinement types, indexed types | Nightly toolchain and a separate driver; heavier annotation surface |
| Kani | MIR + bounded model checking | Memory safety, panics, arithmetic, concurrency | Bounded input domains; needs CBMC; slower, whole-program |
| Prusti / Creusot | MIR → Viper / Why3 | Rich functional contracts, quantifiers | Separate verifier and annotation language; heavier setup |
| Miri | MIR interpreter | Undefined behaviour on concrete executions | Dynamic; not a proof over all inputs |

tpt-logos is complementary: use Kani or Miri for pointer-heavy unsafe code, and
tpt-logos for the integer contracts and capability policy that sit at API
boundaries.

## Limitations to plan for

- Predicates are integer-only. Floats, strings, pointers and collections are
  not modelled; expose an integer view instead.
- `/`, `%`, `as` and `u128` are rejected rather than approximated. Rewrite the
  predicate or move the operation outside it.
- Intermediate overflow inside a larger expression is not modelled yet. Bound
  the operands, or use `checked_*` and a helper contract.
- Matrix rules assume compatible shapes. Shape analysis is not implemented.
- Call-site precondition checking is not implemented: a precondition is an
  assumption at the definition, not an obligation at every call.
- Cargo does not track `logos.consts`, `logos.caps` or `LOGOS_*` changes, so an
  incremental `cargo check` can reuse artifacts without re-expanding the macros.
  Touch the crate, or run `cargo logos verify --clean`, after changing them.

## Next steps

- [CI with the reusable action](ci.md)
- [Example gallery](examples.md)
- [Tier model](tier-model.md)
- [Troubleshooting](troubleshooting.md)
