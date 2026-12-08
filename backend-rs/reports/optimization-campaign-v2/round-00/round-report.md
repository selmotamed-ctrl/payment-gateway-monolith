# Round 0 — Clean Fresh-Install & 500k-Row Scale Baseline (`fat`-LTO)

**Date:** 2026-12-07  
**Base Git HEAD:** `5202fa15` (plus uncommitted Campaign 1 changes verified clean)  
**Build Profile:** **`fat` LTO**, `codegen-units=1`, `target-cpu=native` (all 10 workspace release binaries built cleanly in `target/release/`)  
**Host:** Garuda Linux (`7.2.11-zen1-1-zen`), Intel Core i5-14400F (10C/16T), 31 GiB RAM, PostgreSQL 18.6 (`synchronous_commit=on`, `fsync=on`, `shared_buffers=4GB`, `effective_cache_size=16GB`, `io_method=worker`, `pg_stat_statements` + `track_io_timing=on`), Valkey 9.1.2

---

## 1. W9 — Fresh-Install & Dev-Parity Gate

- **Bootstrap Order:** Clean `DROP DATABASE payment_gateway_monolith` -> `CREATE DATABASE` -> `core-rs migrate deploy` (68 migrations, schema version 48) -> `CREATE EXTENSION pg_stat_statements` -> `core-rs seed base` -> `core-rs seed fake-rails` -> `core-rs admin dev-users`.
- **Durability Confirmed:** `synchronous_commit = on`, `fsync = on`.
- **GL Account Shard Widths (Fresh Install):**
  - **128 shards:** `GATEWAY_CLEARING`, `GATEWAY_FEE_ACCRUAL`, `GATEWAY_FEE_EXPENSE`, `PLATFORM_INCOME`, `PROVIDER_FEE_EXPENSE`, `TREASURY`.
  - **64 shards:** `MERCHANT_WALLET`.
  - **16 shards:** `AML_HOLD`, `CHARGEBACK_RESERVE`, `COMMISSION_RECEIVABLE`, `SUSPENSE`.
- **SQLite Dev-Parity Smoke (`pgctl-dev-parity.toml`, ZERO bench acceleration flags):**
  - `checkout-e2e @ C=2 (5s)`: **295.40/s** (`1,477` ok, `0` errors, `p50=6.4ms`, `p95=7.8ms`, `p99=11.9ms`), `fake-rails.sqlite` (`12,214,272` bytes) created and persisted cleanly.

---

## 2. W1 / W2 / W3 / W4 — Capacity, Co-Located Tax & Ledger Baseline (`fat`-LTO)

### W1 — Checkout E2E Stress (`.local/pgctl/pgctl.toml`, `clean` Fake Rails)
| Concurrency | Achieved/s | Success | Failure | p50 ms | p95 ms | p99 ms | p99.9 ms | Waiting Locks (avg/max) | CPU avg/max | Hottest Tier |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 8 | 930.85 | 18,617 | 0 | 8.3 | 9.9 | 12.3 | 46.4 | 0.1 / 1 | 48% / 50% | postgresql 402% |
| 16 | 1,210.60 | 24,212 | 0 | 12.9 | 15.4 | 17.3 | 59.7 | 0.1 / 1 | 74% / 75% | postgresql 585% |
| **32 (Peak)** | **1,284.55** | **25,691** | **0** | **24.3** | **30.1** | **36.8** | **94.0** | **0.0 / 0** | **88% / 89%** | **postgresql 780%** |
| 64 | 1,229.80 | 24,596 | 0 | 50.9 | 59.4 | 80.5 | 252.9 | 0.3 / 2 | 90% / 91% | postgresql 715% |
| 96 | 1,179.35 | 23,587 | 0 | 79.1 | 96.9 | 133.2 | 293.1 | 2.0 / 6 | 90% / 91% | postgresql 745% |
| 128 | 1,166.30 | 23,326 | 0 | 106.6 | 126.6 | 175.3 | 256.1 | 1.0 / 2 | 88% / 89% | postgresql 718% |

- **C=32 Tier CPU Split:** `postgresql` 780%, `core` 349%, `edges` 85%, `fake-rails` 79%, `redis` 18%.

### W2 — Co-Located Full-Stack Tax (`pgctl-colocated.toml`: Live Core + Sandbox Core + Object Storage + Backup Daemon + 3 Edges + Fake Rails)
- **`checkout-e2e @ C=32 (20s)`:** **1,234.20/s** (`24,684` ok, `0` errors, `p50=24.9ms`, `p95=31.4ms`, `p99=49.2ms`, `p99.9=194.6ms`, `0.8 / 2` waiting locks).
- **Co-Located Tax vs Standalone W1:** **-50.35/s (-3.92%) throughput**, `p99 +12.4ms (+33.7%)`.
- **Service RSS After Load:** Live `core-rs` `116,696 KB`, Sandbox `core-rs` `64,400 KB`, `fake-rails-rs` `197,648 KB`, `checkout-edge` `36,096 KB`, `admin-edge` `35,408 KB`, `merchant-edge` `33,136 KB`, `backup-daemon-rs` `24,056 KB`, `object-storage-daemon-rs` `23,300 KB`, `valkey-server` `11,384 KB`.

### W3 — Mixed, Hot Read & Link Create
| Scenario | Best Safe Stage | Achieved/s | Errors | p50 ms | p99 ms | Notes |
| :--- | ---: | ---: | ---: | ---: | ---: | :--- |
| `mixed` (50/50) | C=64 (`C=32: 1,958.60/s`) | **1,991.27/s** | 0 | 39.5 (`C=32: 18.2ms`) | 68.3 (`C=32: 36.6ms`) | Saturated CPU @ 88% |
| `checkout-page` | C=32 | **32,881.70/s** | 0 | 1.0 | 2.1 | `core` 373%, `edges` 207% |
| `link-create` | C=8 | **7,445.60/s** | 0 | 1.0 | 1.6 | C=16/32 hit `EXTERNAL_RATE_LIMIT_MAX=100,000` |

### W4 — Direct Rust Ledger (`pg-bench ledger`, Stack Stopped)
| Posters | Post/s | OK | Fail | p50 ms | p95 ms | p99 ms | CPU ms/op | D1–D5 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| 1 | 1,828.9 | 27,436 | 0 | 0.52 | 0.61 | 0.83 | 0.088 | OK (32 shards) |
| 8 | 8,818.6 | 132,294 | 0 | 0.87 | 1.11 | 1.35 | 0.148 | OK (32 shards) |
| **16** | **11,174.1** | **167,633** | **0** | **1.36** | **1.91** | **2.23** | **0.159** | **OK (32 shards)** |
| 32 | 10,744.1 | 161,194 | 0 | 2.74 | 4.67 | 6.22 | 0.162 | OK (32 shards) |
| 64 | 9,951.0 | 149,335 | 0 | 5.12 | 14.35 | 27.73 | 0.169 | OK (32 shards) |

---

## 3. W5 — Deep SQL, Index & HOT-Update Profile (Post-W1)

- **`payment_attempts` HOT Updates:** **`3 / 437,696` (`0.00%` HOT!!)** — 26+ indexes including `payment_attempts_trgm_search_idx` (**141 MB**, `idx_scan=0`), `payment_attempts_merchant_keyset_cov_idx` (96 MB, `idx_scan=0`), `payment_attempts_merchant_id_status_created_at_idx` (17 MB, `idx_scan=0`), and non-HOT status/expiry/route indexes block HOT on every state update (`90.38s + 75.33s + 71.75s + 64.78s = 302.2s` PG time).
- **Redundant Hot-Path Reads:** `LOAD_ATTEMPT_SQL` runs **3× per payment** (`15.52s + 13.60s + 8.83s = 37.95s`). `SELECT pg_current_wal_flush_lsn()::text` runs **2× per payment** (`289,885` calls).
- **`outbox_events` HOT Updates:** **`0 / 291,800` (`0.00%` HOT)**; `21.0s` total across insert/poll/ack + `merchant_events` fan-out.
- **Bulk Async Log Flushes:** `attempt_step_logs` `39.39s` (`20.73 ms/batch`), `gateway_wire_logs` `4.50s` (`2.37 ms/batch`).

---

## 4. W6 — 500k-Row Scale Matrix & 60s Idle Worker Tax

**Scale DB (`payment_gateway_monolith_scale`) Cardinality:** `521,406` `payment_attempts`, `1,447,848` `journal_lines`, `1,282,725` `attempt_step_logs`, `150,000` `payment_links`, `301` `merchants`, `17,131` `audit_log`, `1,350` `operator_cases`.

### 60-Second Idle Worker Tax (All 29 Workers Active, Zero Client Traffic)
- **Idle SQL rate:** **`182.25 SQL/s`** (`10,935` calls in 60s — **3.6× over `<50 SQL/s` target!**)
- **Idle `core-rs` CPU:** `0.70%` of 1 core (`0.42s` user+sys CPU time in 60s), RSS `70.6 -> 64.4 MB`.
- **Top Idle Offenders:** `payment_attempts SET next_check_at` (`600` calls / `101.65ms`), `operator_cases` open/lookup churn (`2,587` calls), `platform_settings` uncached reads (`600` calls), `notification_templates` + `notifications` (`600` updates + `300` `communication_channel_status` inserts), `gateway_inquiry_schedules` (`600` queries).

### 500k-Row Endpoint Latency Matrix (All `HTTP 200`/`201`)
| Endpoint | p50 ms | p95/p99 ms | Response Bytes | Primary Bottleneck Observed |
| :--- | ---: | ---: | ---: | :--- |
| **`admin.transactions.p1`** | **1,863.14** | **1,933.56** | 27,305 | Main query `984ms` + full join `COUNT(*) 83.7ms` |
| **`admin.search.global`** (`POST "PL"`) | **472.95** | **493.81** | 11,336 | Multi-table sequential search (`389ms` attempt search) |
| **`admin.transactions.p500`** | **298.29** | **301.26** | 27,429 | Deep `OFFSET 12475` scan + `COUNT(*)` |
| **`merchant.payments.p1`** (35k merchant) | **103.73** | **106.87** | 26,708 | `WHERE pa.merchant_id::text = $1::text` (`65.3ms` list + `33.5ms` `COUNT`) |
| **`admin.stats.overview`** | **40.60** | **41.76** | 2,249 | Uncached full-table aggregations (`24.1ms` + `12.4ms`) |
| **`merchant.wallets.p1`** | **23.21** | **24.14** | 883 | Ledger/wallet balance join (`21.9ms`) |
| **`admin.ledger.journal_entries.p1`** | **14.60** | **16.33** | 7,651 | Unbounded `SELECT count(*) FROM journal_entries` (`13.2ms`) |
| `merchant.links.p1` | 6.57 | 7.13 | 14,273 | Indexed merchant link list |
| `merchant.stats.overview` | 6.99 | 7.56 | 5,276 | Scoped stats query |
| `admin.merchant360.txs` | 4.69 | 5.35 | 72 | Single merchant slice |
| `admin.operations.metrics` | 3.72 | 6.52 | 250 | Fast cached/small tables |
| `admin.transactions.summary_export` | 3.51 | 4.12 | 127 | Summary payload |
| `admin.merchants.search` / `list.p1` | 3.38 / 2.81 | 4.07 / 4.16 | 49 / 37,628 | Only 301 merchants |
| `admin.audit_logs.p1` | 2.51 | 3.10 | 11,660 | Only 17k audit rows |
| `vault.mtls.put_4k` / `get_4k` | 2.21 / 2.03 | 2.73 / 2.69 | 4,096 | Local mTLS round-trip |

---

## 5. W8 — Adversarial Baseline & Newly Discovered R0 Findings

### W8 Results (`reports/optimization-campaign-v2/round-00/w8-adversarial.txt`)
1. **Double-Confirm (64-way race):** **PASS** (`2xx=64`, `5xx=0`, `status=SUCCEEDED`, `journal_entries=1`).
2. **Duplicate-Idempotency Initiate (64-way race):** **PASS** (`ok=64`, `distinct_attempts=1`, `5xx=0`, `db_rows=1`).
3. **Single-Use Link Initiate (64-way race):** **INTEGRITY PASS / HTTP 500 BUG EXPOSED** — `allowed_attempts=1`, `link_slots_used=1` (no slot over-commit!), **HOWEVER 36/64 requests returned `HTTP 500 SERVER_ERROR` (`sqlstate=23505` / `payment_attempts_link_id_idempotency_key_key`)** alongside 27 `BLOCKED (PAYMENT_LINK_SLOT_UNAVAILABLE)` rows and 1 `ok`! Must be eliminated so concurrent single-use races return 0 HTTP 500s (`4xx PAYMENT_IN_PROGRESS`).
4. **Cross-Tenant Isolation (Merchant B -> Merchant A):** **PASS** (`link_http=404`, `wallet_http=404`, `leaked_payments=0`).
5. **Service Log Panics:** **`0` panics** across all service logs.

### Additional Structural Findings Surfaced During R0 Setup
- **`pgctl plan` Compact Profile Hardcoding:** On our 16T/31GiB host, `pgctl plan --config .local/pgctl/pgctl.toml` defaults to `(4096 MiB RAM, 4 CPU, profile=Compact)` -> `core_workers=4`, `edge_workers=2`, `core_db_pool_max=40` (fix in R7).
- **`synthetic_seed` Scale Issues (Fix in R8):** (1) Single-shot `500,000` attempts OOMs 31 GiB host without swap (`exit 137`); (2) `g04_links_attempts.rs:1757` truncates `namespace` to 6 chars (`take(6)`), causing link key collisions on multi-batch seeds; (3) `g06_recon.rs:344` uses un-namespaced `settlement:{batch_reference}`, causing `journal_lines_entry_id_fkey` collisions when layering batches; (4) audit check `WHERE id = ANY(...)` scans all partitions (~`1.68s`/chunk).
- **`pg-bench --route-health override` Cache Timing:** `pg-bench fixtures` updates `rail_routes.health_override_state` directly in SQL while `core-rs`'s `CHECKOUT_METADATA_CACHE` holds stale route health for up to `2,000 ms` (fix in R2/R7).
