# Environment variables

All variables are read at macro-expansion time (compile time) unless noted.

| Variable | Default | Purpose |
| --- | --- | --- |
| `LOGOS_Z3_PATH` | `z3` (`z3.exe` on Windows) from `PATH` | Z3 executable. |
| `LOGOS_Z3_TIMEOUT_MS` | `5000` | Soft per-obligation timeout passed to Z3 as `-t:<ms>`; the process is killed 1s after it expires. |
| `LOGOS_NO_CACHE` | unset | `1`/`true`/`yes`/`on` disables cache reads and writes. |
| `LOGOS_CACHE` | unset | `0`/`false`/`no`/`off` disables the cache (same effect as `LOGOS_NO_CACHE`). |
| `LOGOS_CONST_<NAME>` | unset | Defines a predicate constant, e.g. `LOGOS_CONST_MAX_DIM=1024`. Takes precedence over `logos.consts`. |
| `LOGOS_CAPS` | unset | Extra capability policy. Syntax: `NAME=RIGHT1,RIGHT2;OTHER=READ`. Overrides built-ins with the same name. |
| `LOGOS_ORACLE_CMD` | unset | Tier 2 oracle command (see `docs/tier-model.md`). |
| `LOGOS_EVE_PRUNE` | unset (enabled when the feature is on) | `0`/`false`/`no`/`off` disables Tier 2 for this build. |
| `LOGOS_PROOF_LOG` | unset | Base path for proof records. Each compiler process writes `<path>.<pid>.log`; `cargo logos verify` aggregates them. |
| `CARGO_TARGET_DIR` | cargo default | Cache and proof-log location. |
| `CARGO_MANIFEST_DIR` | set by cargo | Where `logos.consts` and `logos.caps` are discovered. |

## Files

### `logos.consts`

Placed in the crate root (next to `Cargo.toml`):

```text
# one NAME = value per line
MAX_DIM = 1024
MIN_LEN = 1
HEX_LIMIT = 0x1000
NEGATIVE = -8
```

Values accept decimal, `0x`, `0b`, `0o`, `_` separators and an optional sign.
Unknown names in a predicate are compile errors; add them here or as a function
parameter.

Built-in names: `I8_MIN`, `I8_MAX`, `I16_MIN`, `I16_MAX`, `I32_MIN`, `I32_MAX`,
`I64_MIN`, `I64_MAX`, `ISIZE_MIN`, `ISIZE_MAX`, `U8_MAX`, `U16_MAX`, `U32_MAX`,
`U64_MAX`, `USIZE_MAX`.

### `logos.caps`

Placed in the crate root:

```text
# CAPABILITY = RIGHT[,RIGHT...]
READ_WRITE = READ,WRITE
AUDIT = READ
```

Built-in capabilities: `READ`, `WRITE`, `READ_WRITE`, `EXEC`, `ADMIN`.
An unknown capability is denied (fail-closed).

## Proof log format

Tab-separated, append-only. Each rustc process owns one file named
`<LOGOS_PROOF_LOG>.<pid>.log`, so parallel compilation cannot interleave
records; `cargo logos verify` concatenates them for reporting.

```text
PASS	refine:create_matrix:pre	sat in 3.1ms
CACHE	refine:bounded:pre	cached sat
FAIL	rewrite:wrong#0	saturated
SKIP	some:label	reason
```

`cargo logos verify` truncates the file before running, then prints a summary.
