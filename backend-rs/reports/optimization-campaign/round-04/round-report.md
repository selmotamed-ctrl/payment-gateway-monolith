# Round 4 — Report

**Date:** 2026-12-07
**Build Profile:** `thin` LTO, `codegen-units=16`, `debug=0`, `target-cpu=native` (clean build **2m 20s**)
**Migration Added:** `20261207040000_r4_plane_fence_trigger_fastpath` (`enforce_execution_plane_env_fence()` short-circuit on unchanged `env` + transaction-local `pgw.exec_plane` GUC cache)

## Benchmark Delta vs Round 3

| Metric | R3 | R4 | Delta |
| :--- | ---: | ---: | :--- |
| **W1 `checkout-e2e`** | 138.50/s @ C=8 (p50=56.5ms, p99=85.3ms) | **369.10/s @ C=8** (0 errs, p50=20.6ms, p99=46.6ms) | **2.66× throughput, p50 -64%, p99 -45%** |
| **W2 `mixed` (full-stack)** | 2,062.40/s @ C=8 (p50=1.2ms, p99=87.5ms) | **5,351.80/s @ C=8** (0 errs, p50=1.1ms, p99=2.0ms) | **2.60× throughput, p99 -98%!** |
| **W3 `checkout-page`** | 37,797.33/s @ C=32 (0 errs) | **37,836.67/s @ C=32** (0 errs, 213.9k ok, p50=0.8ms, p99=1.7ms) | Sustained peak |
| **W4 `pg-bench ledger` (S1)** | 4,733.2 post/s @ 16 (1p: 1,133.9/s) | **4,812.4 post/s @ 16** (1p: **1,372.5/s**, 0 errs, `cpu_ms/op = 0.140–0.184ms`, D1–D5 OK) | **1-poster +21%** |
| **SQL `seal_trusted_success`** | 8,367 calls (1,334.5 ms) | **Eliminated from top 30** | Folded into `run_confirm` |
| **SQL `system_execution_plane`** | 190,676 calls (636.2 ms) | **Eliminated from top 30** | Trigger fastpath |
| **SQL `merchants` + `wallets` (link create)** | 113,008 calls (1,185.1 ms) | **Eliminated from top 30** | Merged into 1 `LEFT JOIN` |
| **SQL `merchant_events` INSERT** | 73,377 calls (1,180.8 ms) | **1,541 calls** (113,218 rows) | **~48× fewer calls (batched `UNNEST`)** |

## Verification Gate
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: PASS
- `sha256sum -c tests/golden-vectors/MANIFEST.sha256`: PASS
- `core-rs migrate lint` (64 migrations), `routes check` (653 routes), `schema check-sql-objects --strict` (526 objects): PASS
- Workspace unit & DB tests (`pg-flow-engine`, `pg-egress`, `pg-workers`, `fake-rails-rs`, `core-rs --lib`, `evolution_e2e`, `migrate_pg`): PASS.

## Top Bottlenecks Handed Off to Round 5 (Midpoint)
1. **`W1 checkout-e2e` C=8 (369/s) -> C=96 (163/s) contention:** Identify whether `fake-rails-rs` writer/read_pool or `postgres` locks are limiting `W1` above C=8.
2. **`load_daily_processed` (`36.47 ms/call` on cache miss):** Scanning growing daily `payment_attempts` rows.
3. **`regulatory_reports` queried 16,939 times (0 rows, 882.4 ms)** on hot payment path.
4. **`operator_cases FOR KEY SHARE` (688,451 calls, 4,196.7 ms):** Identify source of child-table FK checks.
