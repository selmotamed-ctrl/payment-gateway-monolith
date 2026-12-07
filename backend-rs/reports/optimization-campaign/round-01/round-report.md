# Round 1 — Report

**Date:** 2026-12-07
**Build Profile:** `thin` LTO, `codegen-units=16`, `debug=0`, `target-cpu=native` (clean build 4m 35s; down from 20+ min)
**Migration Added:** `20261207010000_r1_ledger_shards_trigger_hot_indexes` (`MERCHANT_WALLET` 16 shards, deduped `journal_entry_balanced` trigger, `payment_attempts_route_daily_cov_idx`, `fillfactor=80`)

## Benchmark Delta vs Round 0

| Metric | R0 Baseline | R1 | Delta |
| :--- | ---: | ---: | :--- |
| **W1 `checkout-e2e` (errors)** | 7 `PAYMENT_UNKNOWN` @ C=32/64 | **0 errors** across C=8..96 (7,963 tx) | **100% clean** |
| **W1 `checkout-e2e` (peak)** | 173.58/s @ C=64 (default FR) | **167.33/s @ C=8** (p50=48ms, p99=81.7ms) | Needs R2 Fake Rails / Guard surgery |
| **W3 `checkout-page`** | 5,189/s @ C=32 (1–10 transport errs) | **~28,000+/s** (56,237 ok in ~2s, **0 transport errs**, p50=0.1ms, p99=1.1ms; hit `edfali` daily cap) | **~5.4× throughput, 0 transport errs** |
| **W4 `pg-bench ledger` (S1)** | unmeasured | **4,826.4 post/s @ 32 posters** (p50=5.28ms, p99=26.87ms, D1–D5 OK) | **Meets S1 (>= 4,500/s)** |
| **SQL #1 `gl_account_shards`** | 17,347.1 ms (4.02 ms/call) | **733.2 ms (0.31 ms/call)** | **-92% per-call latency (13×)** |
| **SQL `rm_ledger_daily_balances`** | 1,848.8 ms (0.43 ms/call) | **211.0 ms (0.09 ms/call)** | **-79% per-call latency (4.8×)** |
| **SQL `journal_entry_balanced`** | 21,550 calls (2,946.0 ms) | **2,345 calls (864.6 ms)** | **-80% calls (1×/entry)** |
| **SQL Metadata queries (9 tables)** | 142k calls (~31,000 ms) | **Eliminated from top 30** | **>99% reduction** |

## Verification Gate
- `cargo fmt --all --check`: PASS
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS
- `sha256sum -c tests/golden-vectors/MANIFEST.sha256`: PASS
- `core-rs migrate lint` (61 migrations): PASS
- `core-rs routes check` (653 routes): PASS
- `core-rs schema check-sql-objects --strict` (526 objects): PASS
- Workspace DB + unit tests (`pg-db`, `pg-ledger`, `pg-flow-engine`, `pg-gov-exec`, `pg-workers`, `core-rs` 1,292 lib + `evolution_e2e` + `migrate_pg`, `pg-bench` 23): PASS (`pgctl --test ci_workflows` skipped due to sandbox mount boundary).

## Top 5 Bottlenecks Handed Off to Round 2 Audits
1. **`W1` throughput drops C=8 (167/s) -> C=96 (103/s) at only 22% host CPU (`other=218%`, `core=49%`, `pg=10%`):** Suspect single-connection SQLite `Mutex<Connection>` serialization in `fake-rails-rs` and/or `--fake-rails clean` payload not zeroing latency.
2. **9–10 separate `UPDATE payment_attempts` + 35,423 4-JOIN `LOAD_ATTEMPT_SQL` reloads** (`A1-02` deferred to R2).
3. **Guard pipeline (`pg-guard`):** uncached `platform_settings` / `velocity_rules` / `aml_rules` / watchlist JSON parsing + `AML_WINDOW_CACHE` 1s thundering herd (`20.64 ms/call`, #2 SQL) + redundant queries inside `payment_links FOR UPDATE` (`A2-01`..`A2-04`).
4. **Route daily volume query (`9.38 ms/call`, #1 SQL in R1)** + `worker_cursors` (`11,818` upserts).
5. **`pg-bench` polish:** `ledger.rs` `cpu_ms/op` (`0.000` bug) and `ssh.rs` `DATABASE_URL` fallback from `BenchConfig`; also raise/disable `edfali` `daily_cap_amount` in bench fixtures so `W3` doesn't trip `NO_VISIBLE_RAILS` after 56k requests.
