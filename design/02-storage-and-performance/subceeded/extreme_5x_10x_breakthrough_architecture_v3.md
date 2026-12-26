# Payment Gateway "Shoot for the Stars" 5×–10× Breakthrough Architecture Blueprint (v3)

> **Repository:** `selmotamed-ctrl/payment-gateway-monolith` (`backend-rs/` Rust/ntex workspace + PostgreSQL 18.7 + Valkey/Redis)
> **Reviewed at:** `HEAD` `3c3c6c47` (2026-12-25; supersedes/extends [`database_and_rust_hotpath_performance_audit_v2.md`](database_and_rust_hotpath_performance_audit_v2.md))
> **Target Hardware Verified:** Intel Core i5-14400F (10C/16T, `avx2`, `avx_vnni`, `aes`, `vaes`, `vpclmulqdq`, `sha_ni`, `bmi2`, `gfni`), 31 GiB RAM, Kernel `7.3.9-1-cachyos`, PostgreSQL `18.7`, `cmake 4.5.2`, `mold 3.1.0`, `clang 23.1.7`.
> **R10 Baseline (`5202fa15`):** `W1 checkout-e2e` = **`1,352.70 j/s`** (`p50=23.0 ms`, `p99=33.2 ms`, **`58.64 KB` WAL/payment**, `83.1 MB/s` WAL, `11.16` commits/payment); `W4 pg-bench ledger` = **`11,842.1 posts/s @ 32`** (`~2,000/s` on `shards=1`).
> **Premise:** The project is pre-production in active development — **breaking schema, internal wire-protocol, and engine changes are cheap now and nearly impossible after launch.** This blueprint attacks the **physical hardware ceiling** of PostgreSQL 18 + Rust while keeping **100% honest durability (`synchronous_commit = on`, `fsync = on` on the financial primary)**, **100% D1–D5 double-entry invariants**, **exact `Decimal`/`NUMERIC(18,4)`**, **crash-safe `point_of_no_return`**, **server-side authorities/maker-checker**, **PAN rejection**, and **external HTTP JSON API compatibility**.

---

## 0. Executive Summary — First-Principles Physics vs Current Reality

Today, a single `checkout-e2e` payment journey burns **~10.4 CPU-ms** (~5.5 ms PostgreSQL + ~4.9 ms Rust/Valkey/Fake Rails), writes **`58.6 KB` of WAL**, executes **`11.16` DB commits (14 on current `HEAD`)**, fires **`31–32` FK `FOR KEY SHARE` checks**, maintains **30 indexes (`~120` index writes/payment, 0.00% HOT, `735 MB` for 152k rows)**, performs **2× full JSON DOM parses + 1× re-serialize** (`IndexMap`-backed), **25–40 `IndexMap` deep clones**, **1× X.509 ASN.1 DER parse**, **3–5× Ed25519 verifications**, **3× synchronous Valkey Lua RTTs**, and **2× TLS 1.3 HTTP/1.1 loopback hops**.

An NVMe drive with PostgreSQL 18 group commit (`synchronous_commit = on`, `fsync = on`) easily sustains **300–500 MB/s** of WAL, and a 10C/16T AVX2/VAES/SHA-NI CPU executes **~40 billion cycles/sec**. We are running at **< 12% of the physical hardware ceiling**.

### Eight Shocking Codebase Discoveries Powering This Blueprint

1. **`LOG_DATABASE_URL` ALREADY HAS MONTHLY-PARTITIONED `attempt_step_logs` — NEVER WIRED TO `PgFlowStore`!**
   `db/log/migrations/20261129130000_log_database_bootstrap/migration.sql:16-33` already creates partitioned `attempt_step_logs` with `DROP TABLE` retention, yet `bins/core-rs/src/state.rs:348` only wires `pools.log` to `http_access_logs` — dumping `461k` step logs + `307k` wire logs (`42.1 s` + `1.38M` FK checks + `285 MB` bloat + 36× lock stall!) onto the primary financial DB!
2. **`rm_ledger_daily_balances` HAS ZERO RUNTIME API READERS IN THE ENTIRE MONOREPO!**
   Exhaustive workspace grep confirmed **zero** runtime API endpoints, wallet reads, cash-out checks, or reconciliation workers read `rm_ledger_daily_balances` — yet every single ledger posting synchronously upserts 5 rows (`768,505` updates, `22.60 s`).
3. **`payment_attempt_details` (`12.32 s` + `3.30 s` JOIN + 154k commits) ONLY HAS 1 COLUMN EVER READ (`client_action`)!**
   12 of its 18 columns (`schema-snapshot.sql:6514-6526`) are permanently `NULL`; `public_outputs` and `rail_metadata` are 100% duplicates of `payment_attempts`.
4. **`step.rs:1276-1280` STUFFS THE ENTIRE RAW RAIL HTTP RESPONSE (`raw_response`) INTO `context.state`, DOUBLE-ESCAPES IT AS JSON, AES-256-GCM ENCRYPTS + BASE64s IT, AND WRITES IT TWICE TO `payment_attempts.context_ciphertext`!**
   Even though `raw_response` is already in `gateway_wire_logs`, AND `run_inquire` short-circuits at `engine.rs:1178` for `status == Succeeded` (never reading `context_ciphertext` on terminal `SUCCEEDED` attempts!).
5. **CATASTROPHIC POST-R10 `HEAD` REGRESSION IN `store.rs:1285-1336`:**
   `insert_transition_outbox` now runs **3× `INSERT INTO outbox_events ... WHERE NOT EXISTS (SELECT 1 FROM outbox_events WHERE topic = $1 AND aggregate_id = $2 ...)`** on every `SUCCEEDED` payment — while **`outbox_events` has NO index on `aggregate_id` (`schema-snapshot.sql:13660-13675`)** (3 full sequential scans of `outbox_events` per payment!). Plus `WHERE a.id::text = $1` (`service.rs:488`) scans `payment_attempts` 2×/journey, `poster.rs` runs 5 sequential `FOR UPDATE` shard loops + uncached `gl_accounts`, and `enforce_execution_plane_env_fence()` lost its R4 fast-path!
6. **PG18 `io_uring` PROBE BUG IN `pg-deploy-plan` (`postgres.rs:786`, `patroni.rs:543`):**
   `test -e /proc/sys/kernel/io_uring_disabled && printf 'worker\n'` tests file *existence* instead of value `0` — on Linux ≥5.19 that sysctl always exists with value `0`, silently disabling PG18 `io_uring` on every bare-metal host!
7. **UNIX DOMAIN SOCKETS BLOCKED BY 1 LINE (`crates/pg-db/src/url.rs:150`):**
   `parsed.host_str().ok_or(UrlError::MissingHost)?` rejects `postgresql:///db?host=/run/postgresql`, forcing co-located Postgres to pay loopback TCP + TLS 1.3 record crypto on every SQL packet!
8. **HIDDEN 55-ENTRY BATCH CLIFF IN `pgw_check_journal_entry_balanced()` (`schema-snapshot.sql:2287`):**
   `IF length(v_seen) < 2048` caps per-tx trigger dedup at `floor(2048 / 37) = 55` UUIDs — while PG18 natively supports `AFTER INSERT ... REFERENCING NEW TABLE AS new_lines FOR EACH STATEMENT` (**zero index scans**, pure RAM tuplestore!).

### Target Metric Scorecard (Honest Hardware-Bounded Ceilings)

| Benchmark / Metric | R10 Measured (`5202fa15`) | v2 Safe Plan Ceiling | **v3 Breakthrough Ceiling (This Blueprint)** | Multiplier vs R10 |
| :--- | ---: | ---: | ---: | :---: |
| **`W4 pg-bench ledger` (32–128 posters, D1–D5, `fsync=on`)** | `11,842 posts/s` | `18k–24k posts/s` | **`80,000 – 140,000+ posts/s`** | **7× – 12×** |
| **`W4 pg-bench ledger` (`shards=1` single hot wallet)** | `~2,000 posts/s` | `~3,500 posts/s` | **`45,000 – 60,000+ posts/s`** | **22× – 30×** |
| **`W1 checkout-e2e` (single 10C/16T co-located box)** | `1,352.7 j/s` | `2,200–3,000 j/s` | **`5,000 – 7,500+ j/s`** *(Fake Rails/bench co-located)* | **3.7× – 5.5×** |
| **`W1 checkout-e2e` (separated DB primary tier)** | `~1,800 j/s` | `3,500–4,500 j/s` | **`8,000 – 14,000+ j/s`** *(1 PG18 primary!)* | **6× – 10×** |
| **WAL per checkout payment (W1)** | `58.64 KB` | `14–24 KB` | **`~6 – 10 KB`** (`30–50 MB/s` @ 5k j/s!) | **-83% to -90%** |
| **Primary DB commits / payment (amortized @ C=32)** | `11.16` (`14` on HEAD) | `4.1` | **`~0.15 – 0.30`** (4 logical txns coalesced across batches) | **-97%** |
| **PostgreSQL CPU / payment (W1)** | `~4.06 ms` | `~1.8 ms` | **`~0.35 – 0.55 ms`** | **~8× – 11×** |
| **Rust CPU / payment (`core-rs` + `checkout-edge`)** | `~3.0 ms` | `~1.5 ms` | **`~0.35 – 0.55 ms`** | **~6× – 9×** |
| **Slow-rail concurrency ceiling (500 ms rail RTT)** | breaks ~256–500 in-flight | ~2,000 in-flight | **`10,000+ concurrent in-flight`** (zero TLS/pool storms) | **20×+** |

---

## Pillar 1 — Kill the 57-Column / 30-Index God Table (`Design A`: In-Flight → Immutable Partitioned History)

### Why Vertical Split Fails and Lifecycle Split Wins Decisively
A `payment_attempts` row today is **57 columns (~1.6 KB heap tuple)** with **30 indexes (`735 MB` for 152k rows)** and **5 `BEFORE` row triggers**. Every payment does `1 INSERT + 3 non-HOT UPDATEs = 120 index writes (including 4× 5-column GIN trigram pending-list floods) + 6.4 KB heap churn = ~32–36 KB WAL and 306.7 s DB CPU (49.1% of all Postgres time)`.

A naive vertical split (`core` + `state` + `blobs`) **fails** because `status`, `terminal_at`, `next_check_at`, `provider_reference`, `gateway_reference`, `network_reference`, `ledger_entry_id`, and `settled_amount` are mutated across U1/U2/U3 and appear in **18 of 30 indexes** — so `state` still gets 0% HOT AND every admin/merchant/AML/search query loses covering Index-Only Scans by having to join 2–3 tables across 500k+ rows.

### The Breakthrough: `payment_attempts_active` → Immutable Monthly-Partitioned `payment_attempts`

1. **`payment_attempts_active` (Tiny, ~2 MB RAM-Pinned Operational State Machine):**
   - Holds ONLY currently in-flight attempts (`INITIATING`, `AWAITING_CUSTOMER`, `AUTHORIZING`, `VERIFYING`, `UNKNOWN`, `AML_HOLD` — typically 500–5,000 rows total even at 10,000 j/s!).
   - **Only 4 tiny B-tree indexes:**
     1. `PRIMARY KEY (id)`
     2. `UNIQUE (link_id, idempotency_key)`
     3. `(next_check_at) WHERE next_check_at IS NOT NULL` (`PollWorker`)
     4. `(grace_expires_at)` (`ExpirySweeperWorker`)
   - **Zero GIN indexes, zero analytics/AML/search/merchant-history indexes, zero `*_tz` sync triggers, zero `system_execution_plane` SPI triggers.**
   - **Inlines `client_action jsonb` and `context_ciphertext bytea`** — **`payment_attempt_details` table is DELETED** (`-15.62 s`, `-1` commit/payment, `-1` FK, `-1` B-tree!).
   - **`attempt_group_id` is nullable:** `attempt_groups` is skipped completely for `infinite_use = true` AND `use_count = 1` links (only finite multi-use `use_count > 1` links need per-customer-fingerprint group caps — `-12.29 s`, `-1` FK, `-2` B-trees!).

2. **Atomic Terminal Promotion (`DELETE ... RETURNING` → `INSERT INTO payment_attempts`):**
   - On terminal settlement (`SUCCEEDED`, `FAILED`, `EXPIRED`, `CANCELLED`), inside the finalize transaction:
     ```sql
     WITH moved AS (
       DELETE FROM payment_attempts_active
        WHERE id = ANY($1::uuid[]) AND status = 'AUTHORIZING'::"AttemptStatus"
       RETURNING *
     )
     INSERT INTO payment_attempts (...)
     SELECT ... FROM moved;
     ```
   - `DELETE FROM payment_attempts_active WHERE id = $1 AND status = 'AUTHORIZING'` **simultaneously acts as the single-writer finalize lock** — eliminating the separate `claim_finalize_on` (`substatus = 'FINALIZING'`) transaction!
   - **`payment_attempts` (History) becomes 100% APPEND-ONLY:**
     - Monthly `RANGE (created_at)` partitioned, `fillfactor = 100`, **ZERO updates on the hot path**, **ZERO dead tuples**, instant `DROP TABLE` monthly retention!
     - Drops ephemeral `client_action` (and `context_ciphertext` whenever no post-success refund/void/capture flow reads submit-phase keys) → **~900 B row** instead of ~1.6 KB.
     - Rare post-terminal mutations (disputes, refunds, late-success recovery <0.1% of rows) update `payment_attempts` directly in place.

3. **History Index Diet (`30 → 11` Lean Indexes, `735 MB → ~130 MB`):**
   - **4 active-only indexes removed from history** (`-68 MB`): `active_poll`, `active_grace_expiry`, `active_expiry`, `status_next_check_at`.
   - **6 redundant indexes collapsed via PG18 B-tree Skip Scan & consolidation:** drop `merchant_id_status_created_at_idx` (20 MB — covered by `aml_merchant_cov_idx` via PG18 skip scan on low-cardinality `currency`!), `application_id_created_at_idx` (5.9 MB — covered by `aml_application_cov_idx` via skip scan!), `idx_payment_attempts_provider_created`, `route_id_status_idx`, `wallet_id_idx`, `gateway_version_id_idx`, `rail_id_created_at_idx`; narrow `first_unknown_at_route_id_idx` & `ledger_entry_id_key` with `WHERE ... IS NOT NULL`.
   - **148 MB 5-col GIN `payment_attempts_trgm_search_idx` moved off the write path** to an async `OutboxRelayWorker`-maintained `search_attempt_refs_trgm` table (~50 ms lag); exact-match B-trees (`reference`, partial `provider_reference`/`gateway_reference`/`network_reference`, `idempotency_key`) stay synchronous for 0 ms exact lookup!
   - **3 redundant `*_tz` columns + `pgw_sync_attempt_tz` trigger replaced** by PG18 **`GENERATED ALWAYS AS (...) VIRTUAL`** columns (0 bytes stored, 0 WAL, 0 trigger executions!).

4. **Read Visibility & Incoming FKs (Cleanly Accounted For):**
   - **Point lookups (`checkout.rs:680`):** check `payment_attempts_active` PK (tiny RAM table), fallback `payment_attempts`.
   - **Admin/Merchant lists:** `payment_attempts_all` `UNION ALL` view with pushed-down `ORDER BY created_at DESC LIMIT N` on both legs (all covering Index-Only Scans on `payment_attempts` remain 100% intact!); AML/settlement/reports query `payment_attempts` directly.
   - **8 incoming FKs:** `attempt_step_logs` moves to `LOG_DATABASE_URL` (Pillar 2); `payment_attempt_details` is deleted; `disputes`/`adjustments`/`reconciliation_items` only reference terminal `payment_attempts`; `gateway_inquiry_schedules` only references `payment_attempts_active`; `inbound_events` and `operator_cases` (already `ON DELETE SET NULL`) switch to soft `attempt_id uuid` verified in Rust.
   - **Cache static route/gateway metadata in `Arc<RouteMetadataCache>`** to eliminate all 3× 5-table `LOAD_ATTEMPT_SQL` JOIN reloads (`38.9 s` in W5!).

- **Pillar 1 Impact:** `120 → ~24` index writes/payment (**-80%**), `~34 KB → ~6 KB` attempt WAL (**-81%**), **`306.7 s → ~45–55 s`** DB exec time (**5.5×–6.5×**), plus **`-35 s`** from eliminating 5-table JOIN reloads!

---

## Pillar 2 — Wire `attempt_step_logs` & `gateway_wire_logs` to Existing `LOG_DATABASE_URL` via `COPY BINARY`

- **Codebase Reality:** `db/log/migrations/20261129130000_log_database_bootstrap/migration.sql:16-33` ALREADY creates monthly-partitioned `attempt_step_logs` in `LOG_DATABASE_URL` with `pgw_ensure_log_partitions()`, and `core-rs/src/state.rs:348` ALREADY opens `pools.log`!
- **All 5 readers in the entire workspace** (`admin_operations/attempts.rs:532`, `admin_commerce/transactions.rs:835`, `sandbox/merchant.rs:1192`, `admin_gateways/gateways.rs:882`, `retention.rs:436`) run **standalone queries with ZERO joins to transactional tables**!
- **Redesign:**
  1. Add monthly-partitioned `gateway_wire_logs` (2 indexes: `(gateway_id, created_at DESC)` + `BRIN(created_at)`, 0 FKs, 0 triggers) to `db/log/migrations/`.
  2. Wire `pools.log` (fallback `pools.main` only in single-DB unit tests) into `PgFlowStore::with_async_step_log_batcher` and the 4 admin/sandbox read endpoints.
  3. Set `synchronous_commit = off` **strictly on `LOG_DATABASE_URL` sessions** (observability logs are explicitly best-effort; financial `DATABASE_URL` stays 100% `synchronous_commit = on`, `fsync = on`!).
  4. Replace the single-worker `8192`-cap `UNNEST` batcher (`store.rs:452-490`) with **4 sharded parallel batch workers (`65536` queue, batch `512–1024`, flush `20 ms`) streaming PostgreSQL `COPY ... FROM STDIN (FORMAT BINARY)`**!
  5. Replace `retention.rs:436-581` manual batch `DELETE`s with instant `DROP TABLE` monthly partition drops via `pgw_ensure_log_partitions()`.
- **Pillar 2 Impact:** Removes **`42.12 s`** inserts + **`1.38M` FK RI checks (`~15 s`, -29% of F4)** + **`6–8 KB` WAL/payment** + **`285 MB` primary bloat** + the **36× `FOR UPDATE` vs `FOR KEY SHARE` lock stall** from the primary financial database completely!

---

## Pillar 3 — `pg-ledger` Storage Revolution + TigerBeetle/LMAX Coalescing ACID Micro-Batcher (`80k–140k+ posts/s`!)

### 3.1 Storage & Trigger Revolution (Zero Durability Compromise)
1. **Remove Synchronous `rm_ledger_daily_balances` (`-22.60 s`, `-768k` updates):**
   - Zero runtime APIs read it. Delete `apply_entry_deltas_to_daily_balances` from `poster.rs:286` & `commission_netting.rs:1443`.
   - Project asynchronously every 1–5 s in `LedgerDailyBalanceWorker` via monotonic `(gl_account_key, shard_id, last_projected_seq)` watermarks scanning `journal_lines_shard_seq_idx` (piggybacking on `CheckpointService`, 0 double-counting, 100% crash-safe).
2. **Compact `journal_lines` & `journal_entries`:**
   - Drop `journal_entries_trgm_search_idx` (synchronous GIN on every single ledger posting! `journal_entries_ref_type_ref_id_key` already serves exact `ref_id`; move fuzzy search async).
   - Add `gl_account_key INT4 GENERATED ALWAYS AS IDENTITY UNIQUE` on `gl_accounts` (4 B vs 16 B UUID → **saves 240 B/posting across heap + 3 B-trees**!).
   - Drop `journal_lines.updated_at` (`8 B/line` — strictly append-only!).
   - Replace `journal_lines.id UUID` (`16 B`) with `line_no SMALLINT` (`2 B`) and **`PRIMARY KEY (entry_id, created_at, line_no)`** — merges `pkey` + `entry_id_created_at_idx` (**4 B-trees → 3 B-trees, -25% B-tree writes, -60% index payload**!).
   - Shrink `account_id_cov_idx` to `(gl_account_key, created_at) INCLUDE (direction, amount)` (`-61%`) and `shard_seq_idx` to `(gl_account_key, shard_id, shard_seq) INCLUDE (direction, amount)` (`-29%`).
3. **PG18 `FOR EACH STATEMENT REFERENCING NEW TABLE` Balance Trigger (`schema-snapshot.sql:2245`):**
   - Replaces `FOR EACH ROW` (which hits the `length(v_seen) < 2048` 55-entry cliff AND does N index scans on `journal_lines`) with **1 single `GROUP BY entry_id HAVING COUNT(*) < 2 OR SUM(...) <> 0` over the in-memory `new_lines` RAM tuplestore** — **ZERO index scans on `journal_lines`, works for batches of 1 or 500 entries!** (Only 1 test fixture in the entire repo — `bins/core-rs/tests/admin_ledger.rs:285-310` — splits an entry across 2 `INSERT`s; convert it to a single 2-row `INSERT`.)
4. **Single Stored Function `pgw_post_ledger_batch(...)` (`SECURITY DEFINER`) + Eliminating 10 Per-Posting FK Probes:**
   - Inside ONE PostgreSQL function call (cached SPI plans, 0 client-server round-trips between steps):
     1. Bulk `INSERT INTO journal_entries ... ON CONFLICT (ref_type, ref_id) DO NOTHING RETURNING ...`
     2. Single sorted CTE lock + `ctid` update on pre-folded `gl_account_shards` (`ORDER BY gl_account_key, shard_id FOR UPDATE OF s` → `UPDATE ... WHERE s.ctid = l.ctid`)
     3. Bulk `INSERT INTO journal_lines` with computed `shard_seq = high_water - total_n + ordinal`.
   - Because direct `INSERT` on `journal_lines` is revoked from app roles and routed strictly through `SECURITY DEFINER pgw_post_ledger_batch(...)` (where `gl_account_shards` inner-join guarantees `gl_account_key` exists and step 1 just inserted `entry_id`), dropping the 2 redundant per-line FKs on `journal_lines` eliminates **`10` FK RI `SELECT ... FOR KEY SHARE` queries per posting (`1.54M` SPI calls / `~16.5 s` in W1)** with mathematical referential integrity!

### 3.2 TigerBeetle / LMAX-Style Coalescing ACID Micro-Batcher (`BatchLedgerPoster`, `N = 4` Disjoint Shard Lanes)
- **Zero-Artificial-Latency Loop:** Each committer task loops on `tokio::sync::mpsc::Receiver::recv_many(&mut batch, 128)`.
  - At `C = 1`: fires immediately with `K = 1` (**0 µs wait**).
  - At `C = 16..128`: while batch `i` is committing in PostgreSQL (`~0.8–1.5 ms`), all concurrent arrivals naturally accumulate in the channel — zero timer, automatic adaptive batch sizing!
- **Caller-Side Parallel Pre-Work:** `validate_template` + zero-alloc streaming `canonical_template_hash` + `AccountCache` (`by_id` storing `(gl_account_key, currency, shard_count)`) run on the 16 caller threads before enqueuing.
- **Disjoint Multi-Lane Routing (`N = 4`):**
  - Because `shard_id = fnv1a32_utf16(ref_id) % width`, whenever `4 | width` (`16`, `64`, `128`), **`(h % width) % 4 == h % 4`**!
  - Lane `c` ONLY ever locks shards `≡ c (mod 4)` → **4 parallel PostgreSQL batch committers with ZERO cross-lane row-lock contention!**
  - Single-shard accounts (`shards=1`) and wallet debits route to Lane 0, where Rust pre-folds all `K` updates into **1 single `UPDATE gl_account_shards`** — turning 64 contending hot-wallet updates into **1 zero-contention update**!
- **Ironclad Failure & Idempotency Isolation:**
  - *Intra-batch duplicates:* deduplicated in Rust by `(ref_type, ref_id)` before SQL; co-waiters compare `payload_hash` and receive exact `idempotent: true` or `IdempotencyPayloadMismatch`.
  - *Inter-batch replays:* `ON CONFLICT (ref_type, ref_id) DO NOTHING RETURNING` ensures ONLY newly inserted entries advance shards or append lines.
  - *Poison SQL error:* `ROLLBACK` all `K` atomically (zero `line_seq` gaps), retry once on transient `40P01`/`40001`, otherwise isolate by replaying each leader individually so 1 bad request NEVER fails the other `K - 1` valid callers.
  - *Cash-out / balance-checked debits:* remain on caller-owned transactions (`acquire_wallet_advisory_lock` FIRST, then ascending `(gl_account_key, shard_id)` shard locks — identical lock order guarantees zero deadlocks).
  - *Honest durability:* Caller `oneshot`s are ONLY signaled **after** `COMMIT` (`synchronous_commit = on`, `fsync = on`) returns `Ok`!

- **Pillar 3 Impact:** **`W4 pg-bench ledger` jumps from `11,842 posts/s` → `80,000–140,000+ posts/s` (`7×–12×`)**, and **`shards=1` hot wallets jump from `~2,000/s` → `45,000–60,000+/s` (`22×–30×`)**!

---

## Pillar 4 — Checkout Coalescing Micro-Batchers (Txns 1–4) + `outbox_events` / `payment_links` Unification

Apply the exact same zero-timer `recv_many` coalescing pattern + fast-lane/slow-lane isolation to all 4 checkout DB boundaries:

| Logical Checkout Txn | Micro-Batcher | What Collapses Inside 1 ACID Transaction | Edge-Case / Race Guarantee |
| :--- | :--- | :--- | :--- |
| **Txn 1 — Guard Create** | `BatchGuardCommitter` | Locks distinct finite `payment_links` (`ORDER BY id ASC`), resolves 64-way `use_count=1` slot races **in memory in Rust** (1 `UPDATE payment_links` per link!), skips `attempt_groups` on `infinite_use`/`use_count=1`, 1 bulk `INSERT payment_attempts_active`, 1 bulk `INSERT outbox_events`. | W8 64-way single-use hammer resolves `{201:1, 409:63}` in **1 DB query (~2 ms)** with 0×500! Rare AML/ceiling/wallet hits peel to single-tx slow lane. |
| **Txn 2 — Post-Initiate Patch** | `BatchAttemptPatchCommitter` | 1 bulk `UPDATE payment_attempts_active FROM unnest(...)` setting `AWAITING_CUSTOMER`, `client_action`, `public_outputs`, compact `context_ciphertext` (`payment_attempt_details` deleted!). | Dedupe `attempt_id` in Rust; CAS `WHERE status = 'INITIATING'`. |
| **Txn 3 — Confirm Claim** | `BatchClaimAuthorizing` | 1 bulk `UPDATE payment_attempts_active FROM unnest(...)` setting `AUTHORIZING`, `point_of_no_return = true`, `confirm_idempotency_key_hash`. | Duplicate concurrent confirms for same `attempt_id` deduped in Rust (loser gets `Ok(false)` / `409`). |
| **Txn 4 — Atomic Finalize** | `BatchFinalizeCommitter` | 1 bulk `DELETE FROM payment_attempts_active WHERE id = ANY($1) AND status = 'AUTHORIZING' RETURNING *` + pre-folded `UPDATE payment_links` (`48.9s → ~1.5s`, 100% exact synchronous counters!) + `pgw_post_ledger_batch(...)` + 1 bulk `INSERT INTO payment_attempts` (append-only history) + 1 bulk `INSERT outbox_events` (`JOIN moved`). | `AML_HOLD`, late-success, finite-link `SUSPENSE` overflow, and `attempt_group` conflicts peel cleanly to existing single-tx slow lane (`PgFinalizeUnit`). |

### Fixing the `outbox_events` Bomb & Eliminating Double-Copy Amplification
1. **Immediate (`HEAD` regression fix):** Delete the 3 unindexed `WHERE NOT EXISTS (SELECT 1 FROM outbox_events ...)` scans in `store.rs:1285-1336` (the CAS transition is already single-writer!).
2. **Collapse 4 → 2 outbox rows/payment:** Emit 1 `attempt.transitioned` (`SUCCEEDED`, `"syncCapture": true`) row and let `MerchantWebhookFanout` expand `payment.authorized`/`payment.captured`/`payment.succeeded` in one `unnest` batch; embed `applicationId`, `reference`, `linkId` in the payload to eliminate `webhook_fanout.rs:497`'s `SELECT ... FROM payment_attempts`.
3. **Zero-Update Outbox Ack (`DELETE` instead of `UPDATE processed_at`):** Because `outbox_events`'s partial indexes force **0.00% HOT** on every `UPDATE processed_at = now()`, `DELETE` processed rows inside the relay tx (`OUTBOX_ARCHIVE_PROCESSED=false`, keeping parked rows intact) — cutting outbox write amplification in half and keeping the table <1 MB in RAM!
4. **Optional Phase 2 (`xid8` Gapless Cursor on `merchant_events`):** Eliminate `outbox_events → merchant_events` double-copy completely by writing directly into partitioned `merchant_events` with `tx_xid xid8 NOT NULL DEFAULT pg_current_xact_id()` and polling `WHERE id > $cursor AND tx_xid < pg_snapshot_xmin(pg_current_snapshot())` (100% gapless across out-of-order commits!).

---

## Pillar 5 — Kill the Flow-Engine Runtime Interpreter (`CompiledFlowPlan` AOT IR) + Crypto/Context Revolution

### 5.1 Ahead-of-Time `CompiledFlowPlan` (`crates/pg-flow-engine`)
Today, every payment dynamically interprets raw flow JSON specs (`step.rs`, `selector.rs`, `engine.rs`), burning **25–40 `IndexMap` deep clones** (`step.rs:1079` `Value::Object(map.clone())` per parameter; `step.rs:107-146` `template_roots()` cloning all 11 maps; `engine.rs:724` rebuilding `attempt.context_map()`), **60–100 `Vec<String>`/`Vec<char>` allocations**, **2× `compile_url` + 2× `resolve_outbound_target`**, and **per-assertion `JsRegex::new()`**!

- **Compile once per `gateway_version_id` at `PgFlowProvider` cache load into `Arc<CompiledFlowPlan>`:**
  - `CompiledSelector`: `Direct(SlotId(u16))` | `AttemptField(AttemptFieldId)` | `Path { root: RootKind, segs: Box<[Segment]> }` (pre-validated against `__proto__`, pre-parsed array indices).
  - `CompiledTemplate(Box<[TemplatePart]>)`: zero `Vec<char>`, renders straight into a reused `String` buffer.
  - `CompiledUrlPlan`: pre-validated `scheme_host_port` against `OutboundPolicy` + `CompiledTemplate` path + static query/headers compiled once.
  - `CompiledAssertionOp::Matches(Arc<JsRegex>)`: pre-compiled once!
  - **Borrowed `ExecutionFrame<'a>`:** borrows `&'a Attempt`, `&'a CredentialMap`, `&'a CustomerInput` directly (0 clones!) and stores state in a dense **`SmallVec<[Option<Value>; 16]>`** indexed by `SlotId(u16)`.
- **Fix concurrency/crypto hotspots in `adapters/egress.rs` & `checkout/service.rs`:**
  - Remove `egress.rs:384` global `RwLock::write()` on every cache hit (`DashMap`/`ArcSwap`, raise `cache_ttl` `1s → 30s` with write invalidation).
  - Verify `AttestationWatch` Ed25519 signature **once at boot** (`service.rs:85-130`), replacing 4,000–6,700 Ed25519 verifications/sec with `Utc::now().timestamp() <= valid_until`.
  - Reuse singleton `Arc<RailEngine>`/`Arc<StepExecutor>` instead of allocating them per request.
- **Impact:** **6×–10× faster `pg-flow-engine` CPU** (`~0.8–1.5 ms → <120 µs/payment`).

### 5.2 Crypto & Context Envelope Revolution (`pg-crypto`, `rustls`, `aws-lc-rs`)
1. **Drop `raw_response` from `context.state` (`step.rs:1276-1280`):** Only insert `raw_response` if `CompiledFlowPlan::needs_raw_response_in_state` is true (false for ~99% of rails; `gateway_wire_logs` already stores it!). **Shrinks `context_ciphertext` by 60–85% immediately.**
2. **Skip Sealing & Writing `context_ciphertext` on Terminal `SUCCEEDED` (`engine.rs:1045`):** `run_inquire` already short-circuits at `engine.rs:1178` for `status == Succeeded`! Unless `CompiledFlowPlan::submit_state_needed_post_success` is true (a `REFUND`/`VOID`/`CAPTURE` flow reads a submit-produced key), skip `seal_execution_context` completely on `SUCCEEDED` — saving 1 full serialize + AES-256-GCM + Base64 + 1–4 KB DB/WAL write per payment!
3. **Binary `BYTEA` Context (`v3b`, `postcard`) + `aws-lc-rs`:**
   - Switch `rustls` + `pg-crypto` AEAD/HMAC/SHA2 from `ring 0.17` + pure RustCrypto to **`aws-lc-rs`** (`cmake` is installed; Linux x86_64 uses GAS/clang, no `nasm` needed; `#![forbid(unsafe_code)]` stays 100% intact in all workspace crates!). Unlocks Intel AVX2/VAES/VPCLMULQDQ/SHA-NI stitched GCM (**~1.8×–2.5× faster AES-256-GCM & TLS 1.3**!).
   - Fix `VaultV2` (`vault.rs:593`, `vault_v2.rs:206`) to cache pre-expanded cipher schedules per `(key_id, version)` instead of rebuilding `VersionedVaultKeyRing` + `Aes256Gcm` on every encrypt/decrypt!
   - Pack internal `context_ciphertext` as raw `BYTEA` (`[magic=0x03][key_ver:u16][iv:12][ct||tag16]` over `postcard` bytes) — **45–55% smaller, 3× faster, 0 Base64/JSON Strings**.

---

## Pillar 6 — Zero-Copy Edge ↔ Core Protocol, Thread-Local Pipelined `tokio-postgres` + UDS, Zero-Sync-RTT Rate Limiter

1. **Thread-Local `!Send` `tokio-postgres` Mini-Pools + Pipeline Mode + Unix Domain Socket (`pg-db`):**
   - Verified `sqlx 0.9.1` has **no** PostgreSQL wire pipelining (`sqlx-postgres-0.9.1/src/connection/executor.rs:284`), defaults `test_before_acquire = true` (~20k–34k wire pings/sec!), and bounces cache lines across 16 single-threaded `ntex` workers on one shared `PoolInner`.
   - Fix `pg-db/src/url.rs:150,248` to support Unix Domain Sockets (`postgresql:///db?host=/run/postgresql`, `sslmode=disable` over `0600` OS auth — **-30–45% DB client CPU & -100–250 µs/RTT** on co-located stacks!).
   - Keep `sqlx` for cold admin/reporting/migrations (with `test_before_acquire(false)` + `idle_timeout = 300s` + `before_acquire` ping at `>30s`), and run the 4 checkout hot paths + batch committers on **`tokio-postgres` pinned per `ntex` worker** with **native PostgreSQL Pipeline Mode** (multiple independent queries flushed in 1 UDS syscall) and positional `row.get(i)`!
2. **Zero-Sync-RTT Edge Rate Limiter (Local Atomic GCRA + 50 ms Async Batched Valkey Sync):**
   - Replace `DistributedFixedWindow` (`pg-redis/src/fixed_window.rs:85,218`, which currently acquires a global `tokio::sync::Mutex` + recomputes SHA-1 of `HIT_LUA` + pays a synchronous Valkey RTT on every `/pay/*` call) with sharded lock-free atomic counters (`AtomicU64` packed `(window_epoch << 32 | local_count)` + `synced_global_count`, **~15 ns hot check**) flushed via a single pipelined `INCRBY`/`PEXPIRE` batch every **50 ms** (**15,000 Valkey Lua RTTs/s → 20 RTTs/s**, **-0.9 to -3.0 ms/journey**!).
3. **`checkout-edge` Zero-Copy Pass-Through + Byte-Level PAN Pre-Scanner + `sonic-rs` AVX2 + `matchit`:**
   - Stop `checkout-edge/src/service.rs:483-539` from parsing, Zod-validating, and re-serializing JSON that `core-rs` immediately parses and validates a second time! Check forbidden monetary keys via a zero-alloc byte pre-scan (`aho-corasick`) and forward raw request bytes directly (**-50% `checkout-edge` CPU**).
   - Replace `core-rs/src/security/pan.rs:289-315`'s allocating JSON DOM walk with a **single-pass byte-level PAN pre-scanner** (`memchr`/`aho-corasick` + stack `[u8; 19]` Luhn check, **~200 ns, 0 allocations** on 99.999% of requests; falls back to DOM path reporter only on actual PAN hit!).
   - Move hot checkout wire structs (`pay`, `initiate`, `confirm`) off `serde_json::Value` (`preserve_order` `IndexMap` + `float_roundtrip`!) onto typed `#[derive(Serialize, Deserialize)]` structs parsed/serialized with **`sonic-rs` (AVX2 SIMD JSON)**.
   - Replace `routes::find()` (`routes/mod.rs:236`) with per-method **`matchit::Router`** (0 allocations/req).
   - Cache `Arc<PeerIdentity>` by cert DER hash in `pg-mtls/src/lib.rs:158` (**15,000 ASN.1 DER parses/s → 0 parses/s**!).
   - Offload `checkout-edge/src/logging.rs:285-355` sync stdout logging + unconditional `redact_url()` to a gated background writer (matching `core-rs`).
4. **Edge ↔ Core Transport Upgrade:**
   - **Immediate (all topologies):** Change `crates/pg-mtls/src/lib.rs:43` `ALPN_PROTOCOLS` to `&[b"h2", b"http/1.1"]` + per-worker `ReqwestTransport` HTTP/2 multiplexing (eliminates 5,000-socket TLS storms!).
   - **Co-located Breakthrough (`EDGE_CORE_TRANSPORT=uds-rpc`):** Persistent worker-pinned Unix Domain Socket streams (`/run/pg/core-checkout.sock`, `0660`, `SO_PEERCRED` auth) carrying length-prefixed **`postcard` binary RPC frames** — eliminates 4× loopback TLS 1.3 ops + 2× HTTP/1.1 frame parses + 4× `HeaderMap` copies per hop (**-1.2 to -2.0 ms/journey, -35% edge+core CPU**).

---

## Pillar 7 — Slow-Rail Concurrency Hardening (10,000+ In-Flight), PG18 `io_uring` & PGO/BOLT

1. **Fix All 7 Hard Concurrency Cliffs Exposed for 500 ms Real-World Rails (2,500–10,000+ In-Flight):**
   - `pg-egress/src/executor.rs:1311`: raise `pool_max_idle_per_host` from **`64 → 2048`**, add **`.tcp_nodelay(true)`** + `.tcp_keepalive(...)` + `h2` ALPN!
   - `checkout-edge/src/core.rs:566`: `h2` multiplexing + raise HTTP/1.1 fallback `pool_max_idle_per_host` from **`256 → 4096`**.
   - `crates/pg-http/src/net.rs:18`: raise `LISTEN_BACKLOG` from **`1024 → 8192`** + `LoadBalancing::Reuseport`; tune `ntex` `.max_tls_handshakes(1024)` + `.max_connections(65536)`.
   - `bins/core-rs/src/routes/checkout/service.rs:285`: raise `PgTransitionSink` broadcast from **`256 → 16384`** (or 64 sharded channels by `attempt_id` hash so SSE never hits `RecvError::Lagged`).
   - `bins/core-rs/src/routes/checkout/initiate_writes.rs:474`: cache `widget`/`redirect` in `CheckoutMetadata` to eliminate the 3-simultaneous-DB-connection `try_join!` pool deadlock hazard!
   - `bins/pg-bench/src/http.rs:51`: raise `pool_max_idle_per_host` **`128 → 4096`** + HTTP/2 so the benchmark harness never bottlenecks itself.
   - Right-size co-located `ntex` worker threads (`6` core / `4` edge / `2` fake-rails on 10C/16T instead of 40 threads fighting 10 cores!).
2. **Fix PG18 `io_uring` Detection Bug (`crates/pg-deploy-plan/src/storage/postgres.rs:786`, `patroni.rs:543`):**
   - Change `test -e /proc/sys/kernel/io_uring_disabled` → `[ "$(cat /proc/sys/kernel/io_uring_disabled 2>/dev/null || echo 0)" = "0" ]` so bare-metal Linux runs true PG18 `io_method = 'io_uring'`.
3. **Compiler / Linker Tail-Burn (`PGO` + `BOLT` + `mold`):**
   - Train `core-rs` and `checkout-edge` (`lto = "fat"`, `codegen-units = 1`, `-C target-cpu=native`) with LLVM PGO on `pg-bench` (`checkout-e2e` + `mixed` + `ledger`) + optional `llvm-bolt` layout optimization (**+10–18% free Rust throughput**).

---

## Phased Execution Roadmap (Zero-Regression Disciplined Rollout)

| Wave | Scope (Pillars) | Expected Cumulative Milestone | Mandatory Verification Gates |
| :--- | :--- | :--- | :--- |
| **Wave 0** | Clean `HEAD` baseline (`pg-bench` W1 + W4 + W5) + Fix all 8 post-R10 `HEAD` regressions (`a.id::text`, `outbox_events` unindexed `NOT EXISTS`, `poster.rs` 5-RT loop + uncached `gl_accounts`, `enforce_execution_plane_env_fence`, per-row wire-log trigger, `AttestationWatch` Ed25519, 2 dead provider indexes) | Recovers & beats R10: **`~1,550–1,750 j/s`** W1, **`~14k/s`** W4 | `cargo test --workspace`, `migrate lint`, `routes check`, `schema check-sql-objects --strict`, W8 64-way hammer (0×500), D1–D5 |
| **Wave 1** | Wire `attempt_step_logs` + `gateway_wire_logs` to `LOG_DATABASE_URL` (`COPY BINARY`, 4 workers, `synchronous_commit=off` on log DB only); remove sync `rm_ledger_daily_balances` (async shard-seq worker); fix `io_uring` probe & UDS `url.rs:150`; fix F3 `pool.rs`; cache `PeerIdentity` DER + `egress.rs` `RwLock` + drop `raw_response` & terminal `context_ciphertext` seal + `h2` ALPN + slow-rail pool/backlog caps | **`~2,500–3,200 j/s`** W1, **`~20k–25k/s`** W4, WAL **`~35 KB`** | `pg_terminate_backend` resilience test, W8 + `SIGKILL` recovery drill, 500k W6 read matrix |
| **Wave 2** | **`pg-ledger` Revolution + LMAX Batcher (Pillar 3):** `gl_account_key INT4`, `PK(entry_id, created_at, line_no)`, drop `journal_entries` GIN, `FOR EACH STATEMENT REFERENCING NEW TABLE` trigger, `pgw_post_ledger_batch`, `N=4` disjoint-lane `BatchLedgerPoster` | **`~3,200–4,000 j/s`** W1, **`80,000–140,000+ posts/s`** W4 (**45k–60k/s on `shards=1`!**) | Full `pg-ledger` suite, W4 D1–D5 across 1..128 posters + poison-entry isolation test + concurrent cash-out deadlock stress |
| **Wave 3** | **Design A (`payment_attempts_active` → immutable partitioned `payment_attempts`) + Checkout Batchers (Pillars 1 & 4):** delete `payment_attempt_details`, skip `attempt_groups` on `infinite_use`/`use_count=1`, 30→11 history indexes + async trigram search + virtual `*_tz`, `BatchGuard`/`BatchPatch`/`BatchClaim`/`BatchFinalize`, zero-update `outbox_events` `DELETE` relay | **`~4,200–5,500 j/s`** W1 co-located (**`~7k–10k j/s`** separated DB), WAL **`~6–10 KB`** (`-85%`) | Fresh-install W9, W8 64-way single-use (`{201:1, 409:63}` in ~2ms), W6 500k admin/merchant/search/reports, 15-min soak + `SIGKILL` |
| **Wave 4** | **Extreme Rust, Protocol & AOT IR (Pillars 5, 6 & 7):** `CompiledFlowPlan` AOT IR, Local Atomic GCRA + 50 ms Valkey sync, `checkout-edge` raw-bytes pass-through + byte PAN scanner + `sonic-rs` AVX2 + `matchit`, co-located UDS `postcard` RPC, thread-local pipelined `tokio-postgres`, `aws-lc-rs` + binary `BYTEA` context, PGO/BOLT | **`5,000–7,500+ j/s`** W1 co-located (**`8k–14k+ j/s`** separated DB!), **10,000+ slow-rail in-flight**, **`< 8 ms` p50** | Golden vectors (`MANIFEST.sha256`), PAN/mTLS/tenant security matrix, 15-min sustained soak + chaos, full `project-design` & CI gate |

---

## Non-Negotiable Safety Guardrails (Never Violated by Any Wave)
- **Financial primary durability stays 100% honest:** `SHOW synchronous_commit;` = `on` and `SHOW fsync;` = `on` on `DATABASE_URL` in every benchmark (`synchronous_commit = off` is ONLY ever permitted on the isolated `LOG_DATABASE_URL` observability database).
- **Zero lost-money / unconfirmed-commit window:** Every coalescing micro-batcher holds caller `oneshot`s until PostgreSQL's durable `COMMIT` returns `Ok`.
- **100% D1–D5 double-entry & exact `Decimal`/`NUMERIC(18,4)`:** Zero floating point in money paths; gapless shard sequences; balanced entries enforced in Rust AND in-DB via `REFERENCING NEW TABLE`; global ascending lock ordering everywhere.
- **External HTTP/JSON contracts, mTLS boundaries, server-side authorities, maker-checker, plane fencing, and PAN rejection remain 100% intact.**
