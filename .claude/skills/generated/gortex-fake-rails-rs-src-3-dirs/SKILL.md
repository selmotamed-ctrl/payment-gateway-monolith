---
name: gortex-fake-rails-rs-src-3-dirs
description: "Work in the fake-rails-rs/src +3 dirs area — 1044 symbols across 21 files (88% cohesion)"
---

# fake-rails-rs/src +3 dirs

1044 symbols | 21 files | 88% cohesion

## When to Use

Use this skill when working on files in:
- `backend-rs/bins/core-rs/src/routes/admin_writes/aml.rs`
- `backend-rs/bins/core-rs/src/routes/admin_writes/ops.rs`
- `backend-rs/bins/core-rs/src/routes/health.rs`
- `backend-rs/bins/fake-rails-rs/src/accounts.rs`
- `backend-rs/bins/fake-rails-rs/src/automation.rs`
- `backend-rs/bins/fake-rails-rs/src/chaos.rs`
- `backend-rs/bins/fake-rails-rs/src/config.rs`
- `backend-rs/bins/fake-rails-rs/src/crypto.rs`
- `backend-rs/bins/fake-rails-rs/src/db.rs`
- `backend-rs/bins/fake-rails-rs/src/error.rs`
- `backend-rs/bins/fake-rails-rs/src/events.rs`
- `backend-rs/bins/fake-rails-rs/src/http.rs`
- `backend-rs/bins/fake-rails-rs/src/lib.rs`
- `backend-rs/bins/fake-rails-rs/src/main.rs`
- `backend-rs/bins/fake-rails-rs/src/money.rs`
- `backend-rs/bins/fake-rails-rs/src/portal.rs`
- `backend-rs/bins/fake-rails-rs/src/rails.rs`
- `backend-rs/bins/fake-rails-rs/src/state.rs`
- `backend-rs/bins/fake-rails-rs/src/statements.rs`
- `backend-rs/bins/fake-rails-rs/src/webhook.rs`
- `backend-rs/crates/pg-workers/src/outbox.rs`

## Key Files

| File | Symbols |
|------|---------|
| `backend-rs/bins/core-rs/src/routes/admin_writes/aml.rs` | transaction, transaction, transaction |
| `backend-rs/bins/core-rs/src/routes/admin_writes/ops.rs` | tx |
| `backend-rs/bins/core-rs/src/routes/health.rs` | request, channel, state, channel |
| `backend-rs/bins/fake-rails-rs/src/accounts.rs` | ensure_merchant_presets, currency, input, amount_lyd, rail_code, ... |
| `backend-rs/bins/fake-rails-rs/src/automation.rs` | state, run_auto_approval_tick, transaction_from_row, reference, state, ... |
| `backend-rs/bins/fake-rails-rs/src/chaos.rs` | seed, code, out_of_order_pending_after_paid, magic_input_wins_over_pinned_fate, enabled, ... |
| `backend-rs/bins/fake-rails-rs/src/config.rs` | webhook_timeout_ms, jwt_secret, public_base_url, portal_account_lockout, db_path, ... |
| `backend-rs/bins/fake-rails-rs/src/crypto.rs` | payload, encoding, timestamp_dot_raw_body_covers_exact_bytes, hex_upper, recipe, ... |
| `backend-rs/bins/fake-rails-rs/src/db.rs` | method, list_transactions, migrate_legacy_schema, phase, transaction, ... |
| `backend-rs/bins/fake-rails-rs/src/error.rs` | from, status, f, T, code, ... |
| `backend-rs/bins/fake-rails-rs/src/events.rs` | default, cx, Hub, counter, clients, ... |
| `backend-rs/bins/fake-rails-rs/src/http.rs` | sse, header, Json, raw, bytes, ... |
| `backend-rs/bins/fake-rails-rs/src/lib.rs` | config, build_state |
| `backend-rs/bins/fake-rails-rs/src/main.rs` | Migrate, main, Reset, DbCommand |
| `backend-rs/bins/fake-rails-rs/src/money.rs` | fixed4, normalises_moamalat_integer_dirhams, wire, normalize_amount, dp, ... |
| `backend-rs/bins/fake-rails-rs/src/portal.rs` | state, state, allow_auth_routes, checkout_helper, query_i64, ... |
| `backend-rs/bins/fake-rails-rs/src/rails.rs` | apply_account_outcome, body, reference_and_amount_extraction_prefers_the_seeded_field_names, context, body, ... |
| `backend-rs/bins/fake-rails-rs/src/state.rs` | used_tickets, AppState, login_attempts, db, webhooks, ... |
| `backend-rs/bins/fake-rails-rs/src/statements.rs` | to, lines, format, anomalies_inject_variance_omission_and_unrecorded_lines, settled_at, ... |
| `backend-rs/bins/fake-rails-rs/src/webhook.rs` | event, payload, transaction, transaction, transaction, ... |
| `backend-rs/crates/pg-workers/src/outbox.rs` | tx |

## Connected Communities

- **backup-daemon-rs/src +79 dirs** (182 cross-edges)
- **src/routes +69 dirs** (69 cross-edges)
- **fake-rails-rs/src +2 dirs** (10 cross-edges)
- **src/pki +25 dirs** (4 cross-edges)
- **merchant-edge/tests +4 dirs** (3 cross-edges)
- **fake-rails-rs/src · derives_deterministic_secrets_a…** (2 cross-edges)
- **fake-rails-rs/src · cidr_allowlist_matches_the_ts_m…** (2 cross-edges)
- **bins · profile_for** (2 cross-edges)
- **src/synthetic_seed +3 dirs** (2 cross-edges)
- **routes/admin_writes +13 dirs** (2 cross-edges)
- **fake-rails-rs/src · push_u16** (2 cross-edges)
- **routes/sandbox +1 dirs** (2 cross-edges)
- **fake-rails-rs/src · Persona** (1 cross-edges)
- **src/routes +14 dirs** (1 cross-edges)
- **fake-rails-rs/src · sri_hash** (1 cross-edges)
- **fake-rails-rs/src · moamalat_lightbox_script** (1 cross-edges)
- **fake-rails-rs/src · mask_customer** (1 cross-edges)
- **pg-report-engine/src · catalog · authority · query** (1 cross-edges)

## How to Explore

```
analyze(operation:"communities", id:"community-1460")
explore(operation:"context", task:"understand fake-rails-rs/src +3 dirs", format:"gcx")
```

_`format: "gcx"` returns the [GCX1 compact wire format](../../docs/wire-format.md) — round-trippable, ~27% fewer tokens than JSON. Drop it for JSON output; agents using `@gortex/wire` or the Go `github.com/gortexhq/gcx-go` package decode either._
