# Integration proposal: `tpt-math` → `tpt-logos-rewrite`

Status: draft PR description
Audience: tpt-math maintainers
Crate: `tpt-logos-rewrite` (`0.1.0`)

## Goal

Use equality saturation to prove numeric and matrix identities in `tpt-math` at
compile time, replacing hand-written symbolic-execution harnesses and runtime
assertions.

## What the crate provides

- `MathLanguage`: `Num`, `Var`, scalar `+ - *` and `neg`, matrix `m+`/`m*`, and
  `min`/`max` bounds.
- `builtin_rules()`: commutativity, associativity, distributivity, identities,
  negation involution, min/max laws, and matrix analogues.
- `RewriteRunner`: bounded by node count, iteration count and wall-clock time.
- `check_rust_equivalence(&syn::Expr, &syn::Expr, Limits)`, which lowers Rust
  syntax (`a * (b + c)`, `a.matmul(b)`, `min(x, y)`) into the language.
- The `#[logos::rewrite]` attribute, which extracts `assert_eq!` calls from a
  function and proves each one during expansion.

## Proposed usage in tpt-math

```rust
use tpt_logos as logos;
use tpt_logos::prelude::*;

#[rewrite]
pub fn matrix_distributivity(a: Matrix, b: Matrix, c: Matrix) {
    logos::assert_eq!(a * (b + c), (a * b) + (a * c));
}
```

The function is emitted unchanged and can still be called in tests; the proof is
performed by the macro.

## Rules that may be tpt-math-specific

If `tpt-math` needs extra identities, define them as `egg` rewrites in the crate
that owns the semantics, or expose them through the `RewriteRule` trait
(`name`, `lhs`, `rhs`, `direction`). Rule strings use egg s-expression syntax:

```rust
use tpt_logos_core::rewrite::RuleSpec;
let rule = RuleSpec::new("transpose-involution", "(transpose (transpose ?a))", "?a");
```

Today `RewriteRunner::with_rules` accepts the built-in `MathRewrite` type; a
follow-up can accept `RuleSpec` values directly. For `0.1.0`, add new rules in
`tpt-logos-rewrite/src/rules.rs` and pin the helper crate version.

## Scope and non-goals

- The language is untyped algebra. It proves *shape* identities, not dimensions
  or element types.
- Floating-point arithmetic is out of scope; use symbolic variables.
- Saturation budgets keep proc-macro time in milliseconds. Identities that need
  large search should run in a dedicated build step.

## Acceptance criteria

1. `tpt-math` depends on `tpt-logos-rewrite = "0.1"`.
2. At least distributivity and associativity are proved in CI.
3. `cargo logos verify` records `PASS` for every annotated identity.
4. No runtime dependency on egg or Z3 in `tpt-math`'s produced binary.

## Rollout

1. Add the dependency behind a `logos-proofs` feature.
2. Annotate a small module (`algebra::identities`).
3. Run `cargo check` locally, then `cargo logos verify` in CI.
4. Expand coverage, keeping each proof under the default budgets.
