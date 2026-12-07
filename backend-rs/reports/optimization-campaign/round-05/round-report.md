# Round 5 — Midpoint Report (`fat`-LTO)

**Date:** 2026-12-07
**Build Profile:** Full `fat` LTO, `codegen-units=1`, `strip="symbols"`, `target-cpu=native` (clean build **10m 45s**)
**Migration Added:** `20261207050000_r5_reporting_rules_subject_idx` (partial btree index on `regulatory_reports(subject_id, created_at) WHERE subject_type = 'PAYMENT_ATTEMPT'`)

## Benchmark Delta vs Round 4

| Metric | R4 | R5 (Midpoint) | Delta / Notes |
| :--- | ---: | ---: | :--- |
| **W1 `checkout-e2e`** | 369.10/s @ C=8 | **317.30/s @ C=8** (0 errs, p50=23.7ms, p99=51.2ms) | `fake-rails-rs` single SQLite writer thread + `SAVEPOINT` still bounds E2E |
| **W2 `mixed` (fixed 50/50)** | 5,351.80/s (99.3% link_create) | **564.00/s @ C=8** (true 50/50 mix, 0 errs) | Fixed shared-counter parity bug; true 50/50 mix established |
| **W3 `checkout-page`** | 37,836.67/s @ C=32 | **38,368.33/s @ C=32** (0 errs, 115.1k ok, p50=0.8ms, p99=1.6ms) | **+1.4%, p99 -6%** |
| **W4 `pg-bench ledger` (S1)** | 4,812.4 post/s @ 16 | **4,783.9 post/s @ 16** (`4,778.6/s @ 32`, `4,514.3/s @ 64`, 0 errs, D1–D5 OK) | Sustained ~4.8k post/s |
| **SQL `load_daily_processed`** | 9,227.0 ms (253 calls) | **Eliminated from top 30** | 10s TTL + singleflight coalescing |
| **SQL `regulatory_reports`** | 882.4 ms (16,939 calls) | **Eliminated from top 30** | In-memory rule filter before tx/lock |

## Verification Gate
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: PASS
- `sha256sum -c tests/golden-vectors/MANIFEST.sha256`: PASS
- `core-rs migrate lint` (65 migrations), `routes check` (653 routes), `schema check-sql-objects --strict` (526 objects): PASS
- All unit & DB tests (`pg-guard`, `fake-rails-rs`, `pg-bench`, 1,294 `core-rs --lib`, 3 `evolution_e2e`, 6 `migrate_pg`): PASS.

## Top Bottlenecks Handed Off to Round 6
1. **`fake-rails-rs` single writer thread (`W1` ~317/s -> 152/s @ C=96):** Still executes `SAVEPOINT` per job + `fake_account_holds` / `fake_account_movements` / `fake_clearing_entries` / `fake_webhook_deliveries` SQLite writes on 1 OS thread.
2. **`gl_account_shards` (#1 SQL, `12,209 ms`, `0.64 ms/call`):** Check why `gl_account_shards` doubled from `0.43 ms/call` (R4) to `0.64 ms/call` (R5) and why `gl_accounts` returns `740,025` rows (`39` rows/payment!).
3. **`payment_attempts` `INSERT` + 5 `UPDATE`s + `attempt_step_logs` + `payment_attempt_details` + `gateway_wire_logs`:** Explore safe micro-optimizations (e.g., `gateway_wire_logs` / `attempt_step_logs` async or fast-path, `gl_accounts` caching).
