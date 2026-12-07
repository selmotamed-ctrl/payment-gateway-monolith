# Round 6 — Report

**Date:** 2026-12-07
**Build Profile:** `thin` LTO, `codegen-units=16`, `debug=0`, `target-cpu=native` (clean build **2m 38s**)
**Migration Added:** `20261207060000_r6_ledger_shard_widen_64_128` (widened `TREASURY`, `GATEWAY_CLEARING`, `PLATFORM_INCOME`, `GATEWAY_FEE_EXPENSE`, `GATEWAY_FEE_ACCRUAL`, `PROVIDER_FEE_EXPENSE` to 128 shards and `MERCHANT_WALLET` to 64 shards)

## Benchmark Delta vs Round 5 (Midpoint)

| Metric | R5 (Midpoint) | R6 | Delta |
| :--- | ---: | ---: | :--- |
| **W1 `checkout-e2e`** | 317.30/s @ C=8 (`p50=23.7ms`, `p99=51.2ms`) | **880.30/s @ C=32** (`0` errs across 40,145 tx, `p50=35.1ms` @ C=32, **`13.3ms` @ C=8**, `p99=18.7ms` @ C=8) | **2.77× R5, 5.07× R0! CPU saturated (87–89%)** |
| **W2 `mixed` (50/50)** | 564.00/s @ C=8 | **1,467.00/s @ C=32** (0 errs, `p50=24.4ms`, `p99=55.9ms`) | **2.60× R5, CPU saturated (88%)** |
| **W3 `checkout-page`** | 38,368.33/s @ C=32 | **33,246.67/s @ C=32** (0 errs, 185.3k ok, `p50=0.9ms`, `p99=1.9ms`) | Clean, 0 errors |
| **W4 `pg-bench ledger` (S1)** | 4,783.9 post/s @ 16 | **4,481.4 post/s @ 32** (0 errs, `cpu_ms/op=0.141–0.188ms`, D1–D5 OK) | Sustained ~4.5k post/s |
| **SQL `gl_account_shards`** | 0.64 ms/call (#1 SQL) | **0.33 ms/call** (#11 SQL) | **-48% per-call latency** |
| **SQL `attempt_step_logs` / `wire_logs`** | 38,134 sync calls | **1,195 batched async calls** | **-97% calls** |
| **Fake Rails CPU @ peak** | 98–115% (1-thread ceiling) | **49% @ 880.3/s** | Bottleneck moved to `PG18` (789%) + `core-rs` (299%) |

## Verification Gate
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`: PASS
- `sha256sum -c tests/golden-vectors/MANIFEST.sha256`: PASS
- `core-rs migrate lint` (66 migrations), `routes check` (653 routes), `schema check-sql-objects --strict` (526 objects): PASS
- All unit & DB tests (`pg-ledger`, `pg-flow-engine`, `fake-rails-rs` 104, `core-rs --lib` 1,294, `evolution_e2e` 3, `migrate_pg` 6): PASS.

## Top Bottlenecks Handed Off to Round 7
1. **`gl_accounts` fallback miss (61,857 calls, 2,288 ms):** `AccountCache` doesn't cache `fallback` hits (`GatewayClearing`), causing 1 DB lookup per confirm.
2. **Duplicate `LOAD_ATTEMPT_SQL` & `payment_links` reads in `confirm_writes.rs` / `initiate_writes.rs`:** `confirm_inner` calls both `super::load_attempt` and `domain_attempt` (61,862 extra reads).
3. **`payment_attempts` write amplification (1 INSERT + 5 UPDATEs per E2E):** Check if any remaining `UPDATE`s can be safely consolidated.
