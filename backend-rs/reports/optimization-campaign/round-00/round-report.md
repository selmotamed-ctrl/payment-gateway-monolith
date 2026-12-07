# Round 0 — Local Deployment & Baseline Report

**Date:** 2026-12-06
**Host:** Garuda Linux (Kernel `7.2.11-zen1-1-zen`), Intel Core i5-14400F (10C/16T), 31 GiB RAM
**Local Stack:** PostgreSQL 18.6 (`shared_buffers=4GB`, `effective_cache_size=16GB`, `work_mem=16MB`, `io_method=worker`, `pg_stat_statements` + `track_io_timing=on`), Valkey/Redis 9.1.2 (`1GB`), `core-rs`, `admin-edge`, `merchant-edge`, `checkout-edge`, `fake-rails-rs`, `object-storage-daemon-rs`

## Local Setup & Pre-Baseline Fixes Discovered
1. `pgctl local` (`commands_local.rs`) cleared child env and omitted `FAKE_RAILS_ALLOW_INSECURE_HTTP=true` and `ALLOW_PRIVATE_OUTBOUND_HOSTS=true` for local HTTP Fake Rails; fixed in `commands_local.rs`.
2. `core-rs/src/routes/checkout/service.rs` hardcoded `extra_ports: vec![4104, 8444, 4000, 4005]`, blocking custom Fake Rails ports (`14104`); fixed to include configured `FAKE_RAILS_PUBLIC_BASE_URL` / `FAKE_RAILS_CONTROL_URL` ports.

## Baseline Results (W1 & W3)

| Workload | Stage | Throughput | Success / Fail | p50 (ms) | p95 (ms) | p99 (ms) | Notes |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | :--- |
| **W1** `checkout-e2e` | C=8 | 25.17/s | 302 / 0 | 313.3 | 462.3 | 494.7 | Fake Rails default scenario (~150ms/call simulated latency) |
| **W1** `checkout-e2e` | C=16 | 50.67/s | 608 / 0 | 312.6 | 466.7 | 496.4 | 0 errors |
| **W1** `checkout-e2e` | C=32 | 99.58/s | 1,193 / 2 | 317.8 | 468.8 | 499.6 | 2× `PAYMENT_UNKNOWN` (Fake Rails default chaos) |
| **W1** `checkout-e2e` | C=64 | **173.58/s** | 2,078 / 5 | 356.7 | 508.5 | 566.1 | 5× `PAYMENT_UNKNOWN` |
| **W3** `checkout-page` | C=16 | 5,038.38/s | 40,306 / 1 | 3.1 | 4.0 | 4.5 | 1 transport error |
| **W3** `checkout-page` | C=32 | **5,189.00/s** | 41,506 / 6 | 6.1 | 7.1 | 7.8 | Peak read throughput |
| **W3** `checkout-page` | C=64 | 4,745.00/s | 37,953 / 10 | 12.2 | 13.7 | 15.3 | Contention/errors |

## Top Bottlenecks Identified for Round 1
1. **10+ uncached metadata queries per `GET /pay/:linkKey` & `POST /initiate`** (`138k–142k` calls each: `rails`, `rail_routes`, `credential_sets`, `platform_settings` ×2, `rail_form_fields`, `gateway_settings`, `commission_profiles`, `commission_tiers`).
2. **9–10 separate `UPDATE payment_attempts` statements per single payment** (massive WAL + MVCC write amplification).
3. **4,310 `gl_account_shards` hot-row upserts (`17.3 s`, `4.02 ms/call`)** — #1 total DB time.
4. **21,550 `pgw_check_journal_entry_balanced` trigger invocations (`2.95 s`, 5× per 5-line entry)**.
5. **`rm_ledger_daily_balances` 3-table join + `to_regclass` round-trip per posting (`1.85 s`)**.
6. **Route dispatch O(N) linear scan + deep clone of `MountedRoute` on every request** (`routes/mod.rs`).
7. **Core terminal request logger `is_terminal()` syscall + global `stdout` lock** (`logging.rs`).
8. **Fake Rails SQLite uncached `prepare()` + sync `Mutex` on async workers** (`fake-rails-rs/src/db.rs`) + Fake Rails default scenario latency/chaos distorting server capacity measurement (need clean preset in local bench).
9. **Missing `pg-bench` localhost sampler/transport & missing Rust ledger throughput harness (S1/S2).**
