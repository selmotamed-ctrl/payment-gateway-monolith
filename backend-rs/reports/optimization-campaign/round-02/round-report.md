# Round 2 — Report

**Date:** 2026-12-07
**Build Profile:** `thin` LTO, `codegen-units=16`, `debug=0`, `target-cpu=native` (clean build **2m 57s**, down from 4m 35s in R1)
**Migration Added:** `20261207020000_r2_route_daily_cov_idx` (partial expression covering index `payment_attempts_route_daily_cov_idx`)

## Benchmark Delta vs Round 1

| Metric | R1 | R2 | Delta / Notes |
| :--- | ---: | ---: | :--- |
| **W1 `checkout-e2e` (errors)** | 0 errors (7,963 tx) | **0 errors** (5,344 tx across C=8..96) | **100% clean** |
| **W1 `checkout-e2e` (peak)** | 167.33/s @ C=8 | **121.80/s @ C=8** (p50=65.3ms, p99=101.5ms) | `other` 236% CPU; `load_daily_processed` (15.39ms) + `fake-rails-rs` single SQLite `Mutex` still serialize |
| **W2 `mixed` (full-stack)** | unmeasured | **710.20/s @ C=16** (0 errors, p50=20.0ms, p99=129.6ms) | Baseline established |
| **W3 `checkout-page`** | ~28,000+/s (56,237 ok) | **150,819/s @ C=16** (61,345 ok before `NO_VISIBLE_RAILS`, p50=0.1ms, p99=1.0ms) | **~5.4× R1, ~29× R0** (61k ok before `daily_cap_amount` cache/DB hit) |
| **SQL `worker_cursors`** | 11,818 calls (392.4 ms) | **Eliminated from top 30** | **100% eliminated on normal flow** |
| **SQL `last_otp_sent_at` UPDATE** | 2,376 calls (418.4 ms) | **Eliminated** | Folded into `AwaitingCustomer` transition |
| **SQL `LOAD_ATTEMPT_SQL`** | ~15×/tx (35,423 calls) | **~4.0×/tx** (26,616 / 6,650 tx) | **-73% per-tx calls** |
| **SQL `load_daily_processed`** | 9.38 ms/call | **15.39 ms/call** (16,007 calls, 246.3 s!) | **Bug found:** `AT TIME ZONE 'UTC'` on `timestamp` produced `timestamptz`, defeating index; plus `DAILY_CACHE` miss/bypass |

## Verification Gate
- `cargo fmt --all --check`: PASS
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS
- `sha256sum -c tests/golden-vectors/MANIFEST.sha256`: PASS
- `core-rs migrate lint` (62 migrations): PASS
- `core-rs routes check` (653 routes): PASS
- `core-rs schema check-sql-objects --strict` (526 objects): PASS
- Workspace DB + unit tests (`pg-guard`, `pg-flow-engine`, `pg-ledger`, `pg-workers`, `pg-db`, `fake-rails-rs`, `pg-bench`, `admin-edge`, `merchant-edge`, `checkout-edge`, 480 `pgctl`, 1,294 `core-rs --lib`, 3 `evolution_e2e`, 6 `migrate_pg`): PASS (`pgctl` `fresh_mode_...` verified standalone outside `PGCTL_SECRETS_FILE` env).

## Top Bottlenecks Handed Off to Round 3
1. **`load_daily_processed` (246.3s total, 15.39 ms/call, 16,007 calls):** `AT TIME ZONE 'UTC'` on `timestamp` produced `timestamptz` instead of `timestamp without time zone`, preventing Index-Only Scan on `payment_attempts_route_daily_cov_idx`, AND `DAILY_CACHE` wasn't caching across `link-create` / `pay` / `initiate` (16k calls!).
2. **`W3 checkout-page` `NO_VISIBLE_RAILS` after 61,345 requests:** `apply_route_override` only clears `daily_cap_amount` if `route-health override` targets the right route or `MetadataCache` in `core-rs` isn't invalidated / `daily_cap_amount` on `edfali` wasn't cleared for `W3`.
3. **`fake-rails-rs` `W1` ceiling (~122/s):** Still uses a single `Mutex<Connection>` with WAL fsyncs per commit (`spawn_blocking` added thread-handoff overhead without removing single-connection serialization). Need connection pool (readers + writer) and `synchronous = OFF` / fast test-double mode or in-memory SQLite option.
4. **Checkout & Link-Create Hot Queries:** `rails` (16k calls), `credential_sets` (16k calls, 416k rows), `payment_links` (104k calls), `users FOR KEY SHARE` (297k FK checks), and `pg-bench ledger` pool timeout at 64 posters.
