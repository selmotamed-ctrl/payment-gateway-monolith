# Round 3 — Report

**Date:** 2026-12-07
**Build Profile:** `thin` LTO, `codegen-units=16`, `debug=0`, `target-cpu=native` (clean build **2m 50s**)
**Migration Added:** `20261207030000_r3_aml_cov_indexes` (included `currency, status` in AML covering index keys)

## Benchmark Delta vs Round 2

| Metric | R2 | R3 | Delta |
| :--- | ---: | ---: | :--- |
| **W1 `checkout-e2e`** | 121.80/s @ C=8 | **138.50/s @ C=8** (0 errs, p50=56.5ms, p99=85.3ms) | **+13.7%**, p99 -16% |
| **W2 `mixed` (full-stack)** | 710.20/s @ C=16 | **2,062.40/s @ C=8** (0 errs, p50=1.2ms, p99=87.5ms) | **2.9× throughput, p50 -94%** |
| **W3 `checkout-page`** | 150,819 @ C=16 (61k ok, then 429) | **37,797.33/s @ C=32** (113,392 ok, **0 errs**, p50=0.8ms, p99=1.7ms) | **100% clean, `core` 480% CPU** |
| **W4 `pg-bench ledger` (S1)** | timeout @ 64 | **4,733.2 post/s @ 16** (0 errs across 1..64, `cpu_ms/op = 0.139–0.186ms`, D1–D5 OK) | **Fixed pool override + CPU metric** |
| **SQL `load_daily_processed`** | 246,284.4 ms (16,007 calls) | **3,745.6 ms (152 calls)** | **-98.5% total time** |
| **SQL `collect_aml_window_stats`** | 1,471.8 ms (20.44 ms/call) | **Eliminated from top 30** | **100% off hot list** |
| **SQL `LOAD_ATTEMPT_SQL`** | 4.0×/tx (26,616 calls) | **2.0×/tx** (16,873 / 8,436 tx) | **-50% per-tx calls** |

## Verification Gate
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: PASS
- `sha256sum -c tests/golden-vectors/MANIFEST.sha256`: PASS
- `core-rs migrate lint` (63 migrations), `routes check` (653 routes), `schema check-sql-objects --strict` (526 objects): PASS
- All unit & DB integration tests (`pg-guard`, `pg-flow-engine`, `fake-rails-rs`, `pg-bench`, `checkout-edge`, `merchant-edge`, 480 `pgctl`, 1,293 `core-rs --lib`, 3 `evolution_e2e`, 6 `migrate_pg`): PASS.

## Top Bottlenecks Handed Off to Round 4
1. **`W1 checkout-e2e` plateau at 138.5/s (`other` 213%, `core` 34%, `pg` 9%):** Need per-process breakdown (`fake-rails-rs` vs `checkout-edge` vs `pg-bench`) and trace why `W1` still drops at C=16..96.
2. **`system_execution_plane` queried 190,676 times** (`SELECT "plane" FROM "system_execution_plane" WHERE "id" = $1`).
3. **`link_create` (`W2`, 56,504 calls):** Separate `access_tokens`, `applications`, `merchants`, `wallets` queries per link create.
4. **`seal_trusted_success` (8,367 calls, 1,334.5 ms):** Extra Vault open/seal + `UPDATE payment_attempts` after `verify_trusted_success_facts` already passed.
