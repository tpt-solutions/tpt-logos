# Example gallery

Every example is a normal Cargo example in `crates/tpt-logos/examples/`. The
proofs run during compilation, so `cargo check` is enough to verify them.

```sh
cargo check -p tpt-logos --examples
cargo run -p tpt-logos --example bounds
```

Tier 3 also verifies every example because `cargo logos verify` runs
`cargo check --all-targets`.

| Example | Demonstrates | Run |
| --- | --- | --- |
| [`refine.rs`](../crates/tpt-logos/examples/refine.rs) | End-to-end Tier 1: preconditions, a postcondition, capability and rewrite proofs in one file. | `cargo run -p tpt-logos --example refine` |
| [`bounds.rs`](../crates/tpt-logos/examples/bounds.rs) | Linear arithmetic, constant coefficients, unsigned bounds and return-range checks. | `cargo run -p tpt-logos --example bounds` |
| [`capabilities.rs`](../crates/tpt-logos/examples/capabilities.rs) | `#[prove_archon]` with `requires` and `target`; built-in policy. | `cargo run -p tpt-logos --example capabilities` |
| [`algebra.rs`](../crates/tpt-logos/examples/algebra.rs) | Distributivity, expanded products, double negation and `min` commutativity. | `cargo run -p tpt-logos --example algebra` |
| [`matrix.rs`](../crates/tpt-logos/examples/matrix.rs) | Matrix associativity and distributivity; non-commutativity and the shape caveat. | `cargo run -p tpt-logos --example matrix` |
| [`slices.rs`](../crates/tpt-logos/examples/slices.rs) | Shape predicates with an explicit integer view; unsigned dimensions. | `cargo run -p tpt-logos --example slices` |

## What each proof looks like

### Preconditions and postconditions

```rust
#[refine(x >= 0, x <= 50, ensures(result >= x, result <= 100))]
pub fn double(x: i64) -> i64 {
    x + x
}
```

The engine checks that `x >= 0 && x <= 50` is satisfiable, proves that `x + x`
fits `i64`, then proves both `ensures` predicates with `result = x + x`.

### Capability coverage

```rust
#[prove_archon(cap = "READ_WRITE", requires = "READ,WRITE", target = "buffer")]
pub fn write_byte(buffer: &mut [u8], value: u8) {
    buffer[0] = value;
}
```

The body is irrelevant to this proof: `READ_WRITE` must cover both rights in the
active policy. Declare custom capabilities in `logos.caps`.

### Algebraic identities

```rust
#[rewrite]
pub fn distributivity(a: i64, b: i64, c: i64) {
    logos::assert_eq!(a * (b + c), (a * b) + (a * c));
}
```

`logos::assert_eq!` is a proof marker, not a runtime assertion. It expands to
nothing; equality saturation proves the identity during macro expansion.

### Shape predicates

```rust
#[refine(len > 0, len <= MAX_DIM)]
pub fn first(bytes: &[u8], len: usize) -> u8 {
    debug_assert_eq!(bytes.len(), len);
    bytes[0]
}
```

The solver reasons about `len`, an integer. The runtime `debug_assert_eq!` keeps
the view honest without adding a release-mode check.

## Adding your own

1. Create `examples/my_proof.rs` in your crate.
2. Import `tpt_logos::prelude::*`.
3. Annotate a small, single-purpose function.
4. Run `cargo run --example my_proof` and `cargo logos doctor`.

Keep each obligation small: one contract per function is easier to debug and
keeps the solver fast.
