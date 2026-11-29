---
name: gortex-src-routes-get-finance
description: "Work in the src/routes · get · finance area — 872 symbols across 10 files (78% cohesion)"
---

# src/routes · get · finance

872 symbols | 10 files | 78% cohesion

## When to Use

Use this skill when working on files in:
- `backend-rs/bins/core-rs/src/routes/admin_writes/finance.rs`
- `backend-rs/bins/core-rs/src/routes/merchant.rs`
- `backend-rs/bins/core-rs/src/routes/merchant/report_engine.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/admin.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/control.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/fake_rails.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/merchant.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/support.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/tests.rs`
- `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs`

## Key Files

| File | Symbols |
|------|---------|
| `backend-rs/bins/core-rs/src/routes/admin_writes/finance.rs` | row_type, amount, occurred_at, currency, our_reference, ... |
| `backend-rs/bins/core-rs/src/routes/merchant.rs` | iso_timestamptz, value |
| `backend-rs/bins/core-rs/src/routes/merchant/report_engine.rs` | row, chrome_row |
| `backend-rs/bins/core-rs/src/routes/sandbox/admin.rs` | merchant_overview, request, principal_ref, state, audits, ... |
| `backend-rs/bins/core-rs/src/routes/sandbox/control.rs` | value, transaction_summary, a_5xx_control_answer_maps_to_502_with_the_upstream_code, raw, raw, ... |
| `backend-rs/bins/core-rs/src/routes/sandbox/fake_rails.rs` | _payload, _payload, account_id, state, _payload, ... |
| `backend-rs/bins/core-rs/src/routes/sandbox/merchant.rs` | state, principal_ref, created_at, load_payments_summary, merchant_id, ... |
| `backend-rs/bins/core-rs/src/routes/sandbox/support.rs` | principal_ref, key, id, pending_lines, value, ... |
| `backend-rs/bins/core-rs/src/routes/sandbox/tests.rs` | mounted_paths_are_exactly_the_inventory_sandbox_gets |
| `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs` | statement_amounts_round_like_money_from_string, reset_fake_accounts_inner, raw, admin_reset, request, ... |

## Connected Communities

- **src/routes +69 dirs** (68 cross-edges)
- **backup-daemon-rs/src +79 dirs** (59 cross-edges)
- **routes/sandbox +1 dirs** (17 cross-edges)
- **src/synthetic_seed +21 dirs** (10 cross-edges)
- **routes/admin_commerce +12 dirs** (7 cross-edges)
- **pg-domain-auth/src +5 dirs** (7 cross-edges)
- **src/pki +25 dirs** (4 cross-edges)
- **checkout-edge/tests +6 dirs** (2 cross-edges)
- **routes/sandbox · wallet_delta_and_guard_match_th…** (2 cross-edges)
- **src/routes +14 dirs** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-1411")
explore(operation:"context", task:"understand src/routes · get · finance", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
