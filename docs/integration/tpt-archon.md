# Integration proposal: `tpt-archon` → `tpt-logos` capabilities

Status: draft PR description
Audience: tpt-archon maintainers
Crate: `tpt-logos-core` (`0.1.0`)

## Goal

Replace Miri-style pointer simulation with a mathematical capability proof: a
kernel token covers the memory region and rights used by an `unsafe` function.

`tpt-logos` defines the interface and a conservative default policy.
`tpt-archon` supplies the real model.

## Interface

```rust
pub trait CapabilityContext {
    fn check(&self, cap: &str, required: &[String], target: Option<&str>)
        -> CapabilityVerdict;
}

pub enum CapabilityVerdict {
    Granted { rights: Vec<String> },
    Denied { reason: String },
}
```

The macro form is:

```rust
#[logos::prove_archon(cap = "READ_WRITE", requires = "READ", target = "shared-buffer")]
pub unsafe fn write_to_shared_memory(ptr: *mut u8, value: u8) {
    core::ptr::write(ptr, value);
}
```

`cap` names the held capability. `requires` is an optional comma-separated list
of rights the body assumes. `target` is an optional human-readable region used in
diagnostics. Unknown capabilities and missing rights are compile errors.

## What tpt-archon should implement

1. A `CapabilityContext` implementation backed by the kernel's capability table.
2. A mapping from token kinds to rights (`READ`, `WRITE`, `EXEC`, custom).
3. A `target` model that ties a token to an address range or object identity.
4. A compile-time adapter that `tpt-logos` can call during expansion.

Because proc macros cannot link the user's crate directly, the first integration
can be a small `tpt-archon` helper binary that the macro invokes. The intended
long-term shape is an in-process registry or a build-script-generated
`logos.caps` file. For `0.1.0`, `logos.caps` and `LOGOS_CAPS` provide the
out-of-process bridge:

```text
# logos.caps
READ_WRITE = READ,WRITE
DMA = READ,WRITE,EXEC
```

## Proof obligations

For each annotated function, the checker must establish:

- the capability exists,
- it grants every requested right,
- the target is covered (when `target` is supplied).

Failure is a `compile_error!`. There is no runtime check and no fallback.

## Non-goals

- Proving pointer provenance or aliasing inside the function body.
- Replacing the kernel's runtime enforcement. The macro proves the *static*
  contract; the kernel still enforces it at runtime.

## Rollout

1. Add `tpt-archon = "0.1"` (or an internal `[patch]`).
2. Implement `CapabilityContext` and tests with `MockCapabilityContext`.
3. Generate `logos.caps` from the kernel's capability table during the build.
4. Annotate one `unsafe` shim, run `cargo logos verify` in CI.
5. Expand to every `unsafe` block that touches shared memory.

## Acceptance criteria

- A known-good capability passes; a right-missing capability fails with the
  required/available rights in the message.
- `cargo check` does not require a running kernel.
- No solver or capability code is linked into the final binary.
