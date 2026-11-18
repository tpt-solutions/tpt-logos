# Integration note: `tpt-eve` → Tier 2 pruning

Status: draft integration note
Audience: tpt-eve maintainers
Crate: `tpt-logos-core` (`0.1.0`)

## Goal

When a Z3 obligation is large, `tpt-eve` can prune irrelevant assertions before
the solver runs. This is Tier 2: it improves compile-time predictability without
changing the fail-closed contract.

## In-process interface

```rust
pub trait VerificationOracle {
    fn name(&self) -> &str;
    fn prune(&mut self, obligation: &SmtObligation) -> Result<OracleAdvice, String>;
}

pub struct SmtObligation {
    pub label: String,
    pub script: String,
    pub assertion_count: usize,
}

pub struct OracleAdvice {
    pub keep_assertions: Option<Vec<usize>>, // None = keep all
    pub note: Option<String>,
}
```

The engine applies the advice, then still requires Z3 to return the expected
verdict. Pruning cannot turn a failed proof into a passing one unless Z3 actually
proves the reduced query. Invalid advice is ignored and the full query is run.

## Out-of-process protocol (available today)

Set:

```sh
export LOGOS_ORACLE_CMD="tpt-eve logos-oracle"
```

The command receives the SMT-LIB script on stdin and prints exactly one line:

| Output | Effect |
| --- | --- |
| `KEEP` | Keep all assertions. |
| `PRUNE 0 2 5` | Keep only these zero-based assertion indices. |
| `REJECT <reason>` | Decline; the engine uses the full query. |

Empty output is `KEEP`. Any other output is treated as a failure and ignored.

## What tpt-eve should return

1. **Relevance**: indices of assertions that contribute to the goal. Dropping
   range bounds that constrain a variable usually breaks a proof; dropping
   unrelated invariants is safe.
2. **Notes**: short human-readable explanations, surfaced in compile errors and
   the proof log.
3. **Refusal**: `REJECT` when the query is already minimal or the model is
   uncertain. Refusing is always safe.

Never remove every assertion: the engine rejects an empty keep-set because an
empty antecedent is not a meaningful pruning result.

## Suggested rollout

1. Wrap the existing neuro-symbolic relevance model as `logos-oracle`.
2. Start in `REJECT`/`KEEP` mode (no-op) to validate the protocol.
3. Enable `PRUNE` in CI only, with `LOGOS_EVE_PRUNE=1`.
4. Compare `PASS`/`CACHE` counts and solver time against Tier 1.
5. Keep Tier 3 unpruned: `cargo logos verify` forces `LOGOS_EVE_PRUNE=0`.

## Safety properties

- Pruning is optional; failure falls back to the full query.
- The expected verdict is unchanged.
- The proof log records oracle notes and the number of pruned assertions.
- Tier 3 ignores the oracle entirely.

## Acceptance criteria

- The command exits 0 and prints a valid instruction for a sample obligation.
- A deliberately unsound `PRUNE` (removing a needed bound) still fails closed.
- CI reports the same or better solver time with no lost proofs.
