# Payment Gateway Database & Rust Performance Audit — Round 2 Deep Research & Breakthrough Plan

> **Repository:** `selmotamed-ctrl/payment-gateway-monolith` (`backend-rs/` Rust/ntex workspace + PostgreSQL 18.6 + Valkey/Redis)
> **Reviewed at:** `HEAD` `3c3c6c47` (2026-12-25; supersedes Round-1 review at `8882fe0`)
> **Baseline telemetry analyzed:** Campaign v2 R10 (`5202fa15`, 2026-12-08: `1,352.70 j/s` checkout-e2e @ C=32, `11,842 posts/s` direct ledger @ 32 posters on i5-14400F 10C/16T, 31 GiB RAM, `synchronous_commit=on`, `fsync=on`) plus R01 `w13-fresh` / `w13-load-spike` and R05 profiles.
> **Paths:** Relative to `backend-rs/` unless prefixed with repo-root path.
> **Document status:** Research audit & implementation blueprint (no runtime code or migrations altered by this document). Every invariant in repo-root `AGENTS.md` (FULL mode) and `ITERATIVE_AUDIT_AND_OPTIMIZATION_PLAN_V2.md` (I1–I9, D1–D5, honest durability) governs execution.

---

## 0. Executive Summary — Why a Safe 2×+ Hot-Path Breakthrough Is Achievable

The Round-1 report (F1–F4) was conservative and correct in spirit, but it missed **three game-changing realities** in the current codebase:

1. **Severe post-R10 regressions landed on `HEAD` between `2026-12-08` (`5202fa15`) and `2026-12-25` (`3c3c6c47`).**
   The Round-1 report assumed R10's `1,352.7 j/s` profile still describes `HEAD`. It does not. Between Dec 8 and Dec 25, feature work for Sandbox/Fake Rails isolation and ledger hardening silently introduced **8 major hot-path regressions** on `HEAD`, including:
   - `WHERE a.id::text = $1` casting the UUID primary key on `payment_attempts` **twice per checkout journey** (`bins/core-rs/src/routes/checkout/service.rs:488`), defeating `payment_attempts_pkey` and forcing an O(N) scan!
   - A **5-iteration sequential `SELECT 1 FROM gl_account_shards ... FOR UPDATE` loop** + an **uncached `SELECT id, currency FROM gl_accounts`** inside `pg-ledger::post_entry` (`crates/pg-ledger/src/poster.rs:344-348, 445-453`), inflating ledger posting from 4 round-trips to **10 round-trips**!
   - Overwriting `enforce_execution_plane_env_fence()` (`db/migrations/20261217090000_provider_identity_and_plane_policy/migration.sql:510-526`), deleting Round-4's `UPDATE` fast-path and GUC cache so PostgreSQL queries `system_execution_plane` **6–7× per journey** instead of 1×.
   - Triggering a **per-row 2-table `LEFT JOIN`** inside `populate_wire_log_provider_identity()` on all **307,585** `gateway_wire_logs` inserts (`store.rs:991`), plus a 2-table JOIN trigger on every `payment_attempts` insert.
   - Running **3–5 full Ed25519 signature verifications + JSON/base64 keyring parses per checkout journey** when `TESTING_SERVER=true` (`service.rs:86-126, 192-203`, `egress.rs:412, 850`).
   - Expanding `checkout-e2e` from **11.00 sync DB commits/journey (R10)** to **14.00 sync DB commits/journey (`HEAD`)**, and replacing 1 finalize `outbox_events` insert with **3× `INSERT ... WHERE NOT EXISTS`**.

2. **F4 (4.77M `FOR KEY SHARE` on `merchants`) is solved with 99.98% mathematical proof — and uncovered a 36× lock-stall bug!**
   - The `4,768,823` calls (`51.29s`, #5 SQL) were **never** 4.77M locks on `merchants`. PostgreSQL 18 `queryid` jumbling merges all `RI_FKey_check` queries across **all 13 UUID-PK parent tables** (which all share alias `x` and column `id uuid`) into one `pg_stat_statements` bucket labeled by whichever table executed first after reset (`"operator_cases"` in R01 `w13-load-spike`, `"merchants"` in R10!).
   - True `merchants` FK locks are only **1/journey (3.2%)**. **61.2%** come from `journal_lines` (10/journey) and `attempt_step_logs` (9/journey = `1.38M` calls).
   - Worse, `load_attempt_for_update_on` (`crates/pg-flow-engine/src/adapters/store.rs:560`) uses **`FOR UPDATE OF pa`** instead of **`FOR NO KEY UPDATE OF pa`**. Because PostgreSQL `FOR UPDATE` conflicts with `FOR KEY SHARE` (from `attempt_step_logs_attempt_id_fkey`), the async step-log batcher stalls behind concurrent `confirm/finalize` transactions — exploding `attempt_step_logs` batch latency **36×** (`0.54 ms/batch` without confirm → **`19.52 ms/batch`, `38.69s` total** in R10!).

3. **Even above R10's clean `1,352.7 j/s` ceiling, there is a clear, safe, non-exotic path to **~2,200–3,000+ j/s** (1.7×–2.2× R10, and ~2.5×–3.5× over current unfixed `HEAD`) AND **~18,000–25,000+ posts/s** on direct `pg-ledger`:**
   - **Slash DB commits/journey:** `14` (`HEAD`) / `11` (R10) → **`4` sync commits** (-64% vs R10, -71% vs `HEAD`).
   - **Slash DB round-trips/journey:** `~30+` (`HEAD`) / `~23` (R10) → **`~8–9` round-trips** (plus eliminating **15–25 `sqlx` `test_before_acquire` wire pings/journey** = **20k–34k pings/sec**!).
   - **Collapse `pg-ledger::post_entry`:** `10` RTs (`HEAD`) / `4` RTs (R10) → **`1` single data-modifying CTE round-trip** with guaranteed `ORDER BY (gl_account_id, shard_id) FOR UPDATE` deadlock-free locking.
   - **Slash `payment_attempts` index footprint & write amplification:** `30` indexes (`625+ MB` for 152k rows, `0.00%` HOT, `~58.6 KB` WAL/payment in W1) → drop **8** dead/redundant indexes, strip `INCLUDE` bloat off 2 mega-indexes (**-228 MB**), partialize 3 nullable indexes, and optionally unlock **HOT updates on U1 & U2** + async trigram search offload (**-60% to -80% index writes & WAL**).
   - **Slash Rust CPU across `core-rs` and `checkout-edge`:** eliminate 4,058 X.509 DER parses/sec, 4,000–6,700 Ed25519 verifications/sec, `checkout-edge` Redis global `Mutex` + 4,058 SHA-1 hashes/sec + synchronous stdout logging, `PgEgressAdapter` `RwLock::write()` on every cache hit, 40-thread `ntex` oversubscription + cross-worker `reqwest::Client` wakeups, `StepExecutor` `Map` deep clones, and missing `TCP_NODELAY` in `pg-egress`.

### High-Level Impact Budget (Honest Decomposition)

| Metric | Current `HEAD` (est., regressed) | R10 Baseline (measured) | After Tiers 0–1 (Fixes + Quick Wins) | After Tier 2 (4-Commit + 1-RT Ledger + Index Cut) | After Tier 3 (HOT + Async Search + H2 + PGO) |
| :--- | ---: | ---: | ---: | ---: | ---: |
| Sync DB commits / journey | **14** | 11 | 9 | **4** (-64% vs R10) | **4** |
| Sync SQL round-trips / journey | **~32** (+pings) | ~23 (+pings) | ~18 (0 pings) | **~8–9** (0 pings) | **~7–8** (0 pings) |
| `pg-ledger::post_entry` SQL RTs | **10** | 4 | 4 | **1** (-75% vs R10) | **1** |
| `payment_attempts` indexes / size @152k | 30 / ~640 MB | 29 / ~625 MB | 29 / ~625 MB | **19–21 / ~280 MB** | **13–15 / ~110 MB** |
| `payment_attempts` HOT update % | 0.00% | 0.00% | 0.00% | 0.00% (far cheaper updates) | **66%+ (U1 & U2 HOT)** |
| WAL per payment (W1 total) | >65 KB | 58.6 KB | ~48 KB | **~24–30 KB** (-50–59%) | **~14–20 KB** (-66–76%) |
| `attempt_step_logs` batch latency | >20 ms | 19.52 ms | **~0.5–1.5 ms** (-92%) | **~0.5 ms** | **~0.5 ms** |
| **Projected `W1 checkout-e2e` @ C=32** | *(measure in Task 0)* | **1,352.7 j/s** | **~1,650–1,850 j/s** | **~2,200–2,600 j/s** | **~2,700–3,200+ j/s** |
| **Projected `W4 pg-bench ledger` @ 32** | *(measure in Task 0)* | **11,842 posts/s** | **~13,500–15,000/s** | **~18,000–24,000/s** | **~22,000–28,000/s** |

> *Projection discipline:* Only R10 numbers above are measured on this hardware; all post-optimization throughput figures are engineering projections to be validated step-by-step via `pg-bench` with `synchronous_commit = on` and `fsync = on`.

---

## 1. Forensic Verification & Critique of Round-1 Findings (F1–F4)

### F1 — Removing `idempotency_key` from `payment_attempts_trgm_search_idx`
- **Verdict:** **VALID (Measured -33% WAL on synthetic updates)**, but **incomplete** and has **5 important edge cases** in `bins/core-rs/src/routes/search/providers.rs:463-825` and `tests.rs:410-476`:
  1. **Exactness contract (`tests.rs:410-476`):** `short_terms_return_the_same_newest_attempts_as_the_unbounded_or` asserts exact parity with the full OR across attempt columns + merchant names. Updating the parity query to `a.idempotency_key = $1` (as Round 1 noted) is mandatory.
  2. **Scoped merchant waste (`providers.rs:577-588`):** `payment_attempts_recent` materializes `LIMIT 20000` *globally* and applies `scoped_merchant_id` *after* the CTE. Sparse merchants under-fill `< take` and pay both the 20k scan and the fallback. Pushing `merchant_id = $x` into the CTE fixes this cleanly.
  3. **1–2 char fallback cliff (`providers.rs:766-820`):** When `payment_attempts_short_term` returns `< take`, it falls back to `payment_attempts_gin_branch`, where `pg_trgm` cannot use GIN for `<3` chars and `WITH matched AS MATERIALIZED` has no `LIMIT`.
  4. **Timestamp tie blowup (`providers.rs:661`):** `a.created_at >= (SELECT min(created_at) ...)` can scan far more than 2,000 rows under high-TPS/seeded ties; use tuple comparison `(a.created_at, a.id) >= (...)`.
  5. **Even bigger win exists:** Even after F1, the 4-column GIN index (`reference`, `provider_reference`, `gateway_reference`, `network_reference`) is still maintained synchronously **4 times per payment** (INSERT + U1 + U2 + U3) because U1/U2/U3 are non-HOT! Restoring HOT on U1/U2 cuts GIN writes in half immediately, and moving trigram search to an async outbox-fed search table (Tier 3) eliminates **100%** of synchronous GIN cost on both `payment_attempts` and `journal_entries`!

### F2 — Dropping 3 Unused `payment_attempts` Indexes
- **Verdict:** **ALL 3 CANDIDATES CONFIRMED — PLUS 5 MORE DEAD INDEXES & 228 MB OF `INCLUDE` BLOAT FOUND!**
  1. `idx_payment_attempts_provider_created` — **Confirmed present** at `db/schema-snapshot.sql:L11035` (added 2026-12-17 in `20261217091000_provider_identity_indexes`). **Zero** SQL `WHERE provider_source = ...` queries exist anywhere in `backend-rs/` → **DROP**.
  2. `payment_attempts_merchant_id_status_created_at_idx` (`L13765`, 20 MB, 0 scans in R5/R10) — Blocks HOT on U1/U2/U3 → **DROP** (verify merchant+status filter with `EXPLAIN` on 500k rows against `(merchant_id, created_at DESC, id DESC)`).
  3. `payment_attempts_status_next_check_at_idx` (`L13825`, 11 MB, 88 scans) — **100% subsumed by `payment_attempts_active_poll_partial_idx` (`L13693`)**. `POLL_CLAIM_SQL` (`crates/pg-workers/src/poll.rs:116-124`) filters `next_check_at IS NOT NULL AND terminal_at IS NULL AND next_check_at <= $1 ORDER BY next_check_at ASC`. The 88 scans were planner misfires onto the full non-partial index (which bloats with all 153k terminal `NULL` rows) → **DROP**.
  4. **Beyond Round 1:** Our exhaustive audit of all **30** indexes (§3.1) found **5 additional dead/zero-caller indexes** (34 MB, 2 of them HOT-blockers!), **2 mega-covering `INCLUDE` indexes wasting 228 MB**, and **3 nullable full indexes that should be `WHERE ... IS NOT NULL` partial indexes**.

### F3 — Disabling `sqlx` `test_before_acquire` (`crates/pg-db/src/pool.rs`)
- **Verdict:** **CONFIRMED HIGH-ROI, BUT ROUND-1'S CODE SNIPPET HAS A SUBTLE DEAD-CODE BUG!**
  - Verified directly in `sqlx-core-0.9.1/src/pool/options.rs:149`: `test_before_acquire` defaults to `true`. Every idle acquire executes `conn.ping().await` (`Sync` → `ReadyForQuery` over TCP/TLS, `sqlx-postgres-0.9.1/src/connection/mod.rs:205-213`), adding **~15–25+ extra DB network round-trips per checkout journey (20,000–34,000 pings/sec at 1,352 j/s!)**.
  - **THE BUG IN ROUND-1'S SNIPPET:** `crates/pg-db/src/pool.rs:30` sets `DEFAULT_IDLE_TIMEOUT_MS = 30_000` (30s). In `sqlx-core-0.9.1/src/pool/inner.rs:476`, `sqlx` evicts connections with `idle_for >= idle_timeout` **before** calling `before_acquire`. Therefore Round-1's `const PING_AFTER_IDLE: Duration = Duration::from_secs(30);` would **NEVER FIRE**!
  - **Corrected implementation:** Either raise `DEFAULT_IDLE_TIMEOUT_MS` to `300_000` (5 min — also prevents discarding 256-entry prepared-statement caches and redoing TLS + `SET TIME ZONE 'UTC'` during 30s lulls!) with `PING_AFTER_IDLE = Duration::from_secs(30)`, OR if keeping 30s `idle_timeout`, set `PING_AFTER_IDLE = Duration::from_secs(15)`. Always keep `PING_AFTER_IDLE < idle_timeout`.

### F4 — Explaining the 4.77M `FOR KEY SHARE` Lookups on `merchants` — **100% SOLVED!**
- **Verdict:** **SOLVED WITH MATHEMATICAL PROOF (99.98%–99.998% EXACT ACROSS 3 INDEPENDENT DATASETS).**
- **Root Cause (PostgreSQL 18 `queryid` merging):**
  - Out of 210 FKs in `schema-snapshot.sql`, only 23 reference `merchants(id)`, and only **1** (`payment_attempts.merchant_id`) is written once per checkout journey (`153,884` times = **3.2%** of 4.77M).
  - In PostgreSQL 18, `RangeTblEntry.relid` is `query_jumble_ignore`; jumbling hashes the table alias/eref name instead of OID. Because every PostgreSQL internal FK trigger (`RI_FKey_check`) generates `SELECT 1 FROM ONLY "public"."<parent>" x WHERE "id" OPERATOR(pg_catalog.=) $1 FOR KEY SHARE OF x` with the **same alias `x`** and the **same column `id uuid` (`uuid_eq`)**, PostgreSQL 18 hashes **all 13 UUID-PK parent tables** to the **identical `queryid`** and merges all their counts and execution times into whichever table executed first after `pg_stat_statements_reset()`!
  - **Smoking-gun proof already in the repo:**
    - `reports/optimization-campaign-v2/round-01/w13-load-spike/w5-profile.txt:L24` shows the exact same ~31×/journey row (`3,978,783` calls for `128,390` journeys) labeled `"public"."operator_cases"` (which only had 1 row!).
    - `reports/optimization-campaign-v2/round-01/w13-fresh/w5-profile.txt:L46` shows `currencies` (`WHERE "code" = $1::text`) in its **own separate row** (`15,214` calls = `1.0000×`) because `texteq` hashes differently from `uuid_eq`!
- **Exact Accounting of All 31.0 Calls / Checkout Journey (`round-10/w5-profile.txt:L24`):**

| # | Write Statement | R10 Rows | UUID-PK FKs Checked (`WHERE "id" = $1`) | Calls / Journey | Exact R10 Calls | Share |
|---:|---|---:|---|---:|---:|---:|
| 1 | `INSERT INTO journal_lines` (`poster.rs:126`) | 768,505 (5/j) | `entry_id→journal_entries`, `gl_account_id→gl_accounts` | **10** | 1,537,010 | **32.2%** |
| 2 | `INSERT INTO payment_attempts` (`pipeline.rs:502`) | 153,884 | 9 UUID FKs (`application`, `attempt_group`, `commission_profile`, `credential_set`, `gateway_version`, `link`, `merchant`, `rail`, `route`) | **9** | 1,384,956 | **29.0%** |
| 3 | `INSERT INTO attempt_step_logs` (`store.rs:951`) | 461,469 (3/j) | 3 FKs/row (`attempt_id`, `gateway_version_id`, `step_id`) | **9** | 1,384,407 | **29.0%** |
| 4 | `INSERT INTO attempt_groups` (`pipeline.rs:2837`) | 153,884 | `link_id → payment_links` | **1** | 153,884 | 3.2% |
| 5 | `INSERT INTO payment_attempt_details` (`service.rs:774`) | 153,884 | `attempt_id → payment_attempts` | **1** | 153,884 | 3.2% |
| 6 | `UPDATE payment_attempts` #3 finalize (`store.rs:620`) | 153,701 | `ledger_entry_id: NULL → uuid` (`→ journal_entries`) | **1** | 153,701 | 3.2% |
| | **Hot-path checkout subtotal** | | | **31.0** | **4,767,842** | **99.98%** |
| 7 | Cold/fixture residual (200 links × 2 FKs + day-1 `rm_ledger_daily_balances` + health samples) | — | `applications`, `wallets`, `gl_accounts`, `rail_routes` | — | +981 | 0.02% |
| | **Observed (`round-10/w5-profile.txt:L24`)** | | | **30.99** | **4,768,823** | **100.00%** |

- **Cross-dataset check:** On `w13-load-spike`, predicted `3,977,668` vs observed `3,978,783` (0.028% residual). On `w13-fresh` (failed initiates), predicted `213,385` vs observed `213,389` (**+4 calls = 0.0019%**).
- **Actionable win without touching any financial FK:** Dropping the 3 FKs on the append-only observability table `attempt_step_logs` (matching `gateway_wire_logs`, which already has 0 FKs; retention deletes by `attempt_id = ANY($1)` at `pg-workers/src/remaining_workers/retention.rs:564`) immediately eliminates **29.0% of F4 (`1.38M` SPI calls, ~15s DB CPU)** AND permanently eliminates the step-log lock stall on `payment_attempts`!

---

## 2. Tier 0 — Post-R10 Regressions on `HEAD` (Fix Immediately)

These **8 regressions** landed after Campaign v2 R10 (`5202fa15`, 2026-12-08) and must be fixed first so `HEAD` recovers and surpasses R10 before deeper work:

| ID | Regression | Exact Location | Cost on `HEAD` | Safe Fix |
| :--- | :--- | :--- | :--- | :--- |
| **REG-01** | **`WHERE a.id::text = $1` defeats `payment_attempts_pkey`** | `bins/core-rs/src/routes/checkout/service.rs:488` (called on initiate `:491` & confirm `:1359`; same bug in `admin_writes/catalog.rs:8235`) | **Full scan of `payment_attempts` 2× per checkout journey** (scales O(N) with table size!) + 2 extra autocommit SELECTs | Fix to `WHERE a.id = $1::uuid` immediately — and better yet, eliminate `attempt_provider_identity` completely by returning `provider_source`/`provider_environment` in `LOAD_ATTEMPT_SQL` and reusing `PgEgressAdapter`'s cached `VersionRow`! |
| **REG-02** | **5× sequential `SELECT 1 FROM gl_account_shards ... FOR UPDATE` loop + uncached `gl_accounts` currency SELECT** | `crates/pg-ledger/src/poster.rs:344-348, 445-453` (commits `cfdc1a4b`, `4945e0f7`) | **+6 sequential DB round-trips per ledger posting** (4 RTs → 10 RTs)! Also runs duplicate `validate_template` at `:325` and uncached `load_shard_widths` on `LookupPlan::Direct` | Cache immutable `(currency, shard_count)` in `AccountCache` (including `Direct(Uuid)`), remove duplicate `validate_template`, and lock shards in global `(gl_account_id, shard_id)` order inside **one** SQL statement (`ORDER BY ... FOR UPDATE OF s`, §4.2). |
| **REG-03** | **`enforce_execution_plane_env_fence()` lost its R4 `UPDATE` fast-path & GUC cache** | `db/migrations/20261217090000_provider_identity_and_plane_policy/migration.sql:510-526` | Overwrote R4's optimization: now queries `SELECT plane FROM system_execution_plane` on **all 6** `payment_attempts` / `payment_links` writes + 1× in `populate_attempt_provider_identity` (**7×/journey**) | Forward migration restoring `IF TG_OP = 'UPDATE' AND NEW."env" IS NOT DISTINCT FROM OLD."env" THEN RETURN NEW; END IF;` AND caching `pgw.exec_plane` in a **session-level** GUC (`set_config(..., false)`, safe because `guard_system_execution_plane()` forbids runtime plane mutation!). |
| **REG-04** | **Per-row trigger JOINs in `populate_attempt_provider_identity` & `populate_wire_log_provider_identity`** | `db/schema-snapshot.sql:L2543-2620`, `pg-guard/src/pipeline.rs:502`, `pg-flow-engine/src/adapters/store.rs:991` | Because `ATTEMPT_INSERT` and `record_steps_on` omit `provider_source`/`provider_environment`, PostgreSQL runs an uncached 2-table `JOIN` trigger on every `payment_attempts` INSERT (154k×) and every `gateway_wire_logs` row (**307,585×**!) | Pass `provider_source` & `provider_environment` explicitly in `ATTEMPT_INSERT` (already in cached `metadata.routes`) and in `record_steps_on`'s `gateway_wire_logs` batch `INSERT` (from cached `gateway_id`/route metadata — also drop the unnecessary `JOIN gateway_versions` inside `store.rs:991`). |
| **REG-05** | **3–5× Ed25519 signature verifications + JSON/base64 keyring parses per journey (`TESTING_SERVER=true`)** | `bins/core-rs/src/routes/checkout/service.rs:86-126, 192-203, 351, 419`, `crates/pg-flow-engine/src/adapters/egress.rs:412, 850` | **4,000–6,700 full Ed25519 verifications/sec** + JSON/base64 parsing on testing/bench Live servers! | Verify the cryptographic Ed25519 signature **once** at startup in `AttestationWatch::capture` (env material is process-immutable) and store `verified_expires_at: i64`; `verify_now()` becomes `Utc::now().timestamp() <= self.verified_expires_at` (~5 ns, 0 allocs). |
| **REG-06** | **Uncached `assert_live_route_not_pinned_to_sandbox` + `PINNED_ROUTE_AVAILABILITY_SQL` per initiate** | `bins/core-rs/src/routes/checkout/initiate_writes.rs:290-296, 1921-1926`, `crates/pg-guard/src/pipeline.rs:1463-1500` | +1 extra autocommit SELECT + 1 extra guard-tx JOIN per LIVE initiate for route metadata already in `CheckoutMetadata` (2s TTL cache) | Serve from `CheckoutMetadata` (with write-path invalidation on gateway/route edit) or include in the single route/link load. |
| **REG-07** | **3× `INSERT INTO outbox_events ... WHERE NOT EXISTS` on finalize + extra `attempt_groups` SELECT/UPDATE** | `crates/pg-flow-engine/src/adapters/store.rs:1203-1285`, `adapters/slots.rs:160-178` (commit `de2cdfe1`) | 3 separate `INSERT ... WHERE NOT EXISTS` probes on `outbox_events` on every `SUCCEEDED` + extra `SELECT attempt_group_id` + `UPDATE attempt_groups` | Collapse outbox inserts to 1 `UNNEST` statement (or emit `payment.authorized`/`payment.captured` in `OutboxRelayWorker` from the single `attempt.transitioned` `SUCCEEDED` row); pass `attempt_group_id` from in-memory `Attempt` instead of re-selecting it, and verify whether `success_count = 0` guard in `slots.rs:178` was only intended for finite links (currently blocks repeat payments from the same customer fingerprint on `infinite_use` links!). |
| **REG-08** | **Two brand-new unqueried provider B-tree indexes** | `db/schema-snapshot.sql:L11035` (`idx_payment_attempts_provider_created`), `idx_gateway_wire_logs_provider_created` (`20261217091000`) | Extra B-tree maintenance on 154k×4 `payment_attempts` writes + 308k `gateway_wire_logs` inserts with **0 SQL callers** | Drop both concurrently (`DROP INDEX CONCURRENTLY IF EXISTS`). |

---

## 3. Deep Database Schema, Index, Lock & Write-Amplification Audit

In Campaign v2 R10 (`w5-profile.txt`), PostgreSQL spent **~625 seconds** across top-30 statements during W1 (`153,884` journeys), generating **9.02 GB of WAL during W1 alone (`58.6 KB/payment`, `83.1 MB/s`)** and **36.58 GB** across the full battery. Over **50%** of all PostgreSQL CPU was `payment_attempts` writes (`306.7s`), `144s` was `pg-ledger`, `51.3s` was FK checks (F4), `48.9s` was `payment_links` updates, and `38.7s` was `attempt_step_logs`.

### 3.1 The 36× `attempt_step_logs` Lock-Stall Bug (`19.52 ms/batch` → `0.54 ms/batch`)
- **Evidence:** `pg-flow-engine/src/adapters/store.rs:475-513` flushes `attempt_step_logs` asynchronously in ~233-row batches every `50ms`.
- `attempt_step_logs` has FK `attempt_step_logs_attempt_id_fkey -> payment_attempts(id)`, which acquires **`FOR KEY SHARE`** on `payment_attempts` for all ~233 attempts in the batch.
- Meanwhile, `confirm` finalizes those exact attempts ~5–50ms later via `load_attempt_for_update_on` (`store.rs:560`), which executes **`FOR UPDATE OF pa`**.
- In PostgreSQL's lock matrix, **`FOR UPDATE` CONFLICTS WITH `FOR KEY SHARE`** (whereas **`FOR NO KEY UPDATE`** does NOT!).
- **Empirical proof in repo:**
  - `round-01/w13-fresh/w5-profile.txt:L34` (no confirm running): `INSERT INTO attempt_step_logs` = **`0.54 ms/batch`**.
  - `round-10/w5-profile.txt:L27` (confirm running): **`19.52 ms/batch` (`38.69s`)** — **36× slower**!
  - `round-01/w13-load-spike/w5-profile.txt`: **`24.02 ms/batch`** — **44× slower**!
- **Two-part fix:**
  1. **1-line Rust fix (immediate):** Change `FOR UPDATE OF pa` → **`FOR NO KEY UPDATE OF pa`** in `crates/pg-flow-engine/src/adapters/store.rs:560` (finalize never modifies `payment_attempts.id` or any unique-referenced key).
  2. **Schema fix (even bigger):** Drop the 3 FKs on append-only observability table `attempt_step_logs` (`attempt_id`, `gateway_version_id`, `step_id`), matching `gateway_wire_logs` (0 FKs). Eliminates **1,384,407 SPI FK calls (29% of F4)** and removes all row-lock coupling between async observability flushes and live checkout!

### 3.2 Complete Audit of All 30 Indexes on `payment_attempts` & Path to HOT Updates

Why is `payment_attempts` **0.00% HOT** (`3 / 459,194` updates) despite `fillfactor=80`?
In PostgreSQL (`RelationGetIndexAttrBitmap`), **any column referenced in an index's key, `INCLUDE`, expression, or `WHERE` predicate blocks HOT**. And HOT is **all-or-nothing per `UPDATE`**: if even 1 index blocks HOT, PostgreSQL inserts new index entries into **every** applicable index (~25–28 indexes per update × 3 updates + 1 insert = **~100 index tuple writes per payment!**):
- **Update #1** (`INITIATING → AWAITING_CUSTOMER`, `65.66s`): blocked by **11 indexes** (all via `status`).
- **Update #2** (`AWAITING_CUSTOMER → AUTHORIZING`, `72.47s`): blocked by **11 indexes** (all via `status`).
- **Update #3** (`AUTHORIZING → SUCCEEDED`, `75.59s`): blocked by **17 indexes** (`status`, `terminal_at`, `next_check_at`, `first_terminal_at`, `substatus`, `ledger_entry_id`, `provider_reference`, `network_reference`).

#### Actionable Index Disposition Matrix (30 Indexes on `schema-snapshot.sql`)

| Action | Indexes (with `schema-snapshot.sql` line & R10 size / scans) | Blocks HOT? | Why Safe & Measurable Impact |
| :--- | :--- | :--- | :--- |
| **DROP immediately (8 dead/redundant indexes)** | 1. `idx_payment_attempts_provider_created` (`L11035`, post-R10, 0 callers)<br>2. `payment_attempts_active_expiry_partial_idx` (`L13681`, 17 MB, 0 callers — superseded by `grace_expiry`)<br>3. `payment_attempts_status_next_check_at_idx` (`L13825`, 11 MB — 100% subsumed by `active_poll_partial_idx`)<br>4. `payment_attempts_merchant_id_status_created_at_idx` (`L13765`, 20 MB, 0 scans)<br>5. `payment_attempts_route_id_status_idx` (`L13807`, 4.3 MB, 0 callers)<br>6. `payment_attempts_wallet_id_idx` (`L13843`, 3.4 MB, 0 callers — wallet queries filter `payment_links.wallet_id`)<br>7. `payment_attempts_gateway_version_id_idx` (`L13741`, 3.4 MB, 0 read callers)<br>8. `payment_attempts_rail_id_created_at_idx` (`L13795`, 5.9 MB, 0 scans — cold admin count only) | **4 of 8 block HOT on U1/U2/U3** | Removes **~65+ MB** @ 152k rows and eliminates **8 B-tree index writes × 4 versions = 32 index writes/payment**! *(Verify #4 & #8 with `EXPLAIN` on 500k rows first.)* |
| **STRIP `INCLUDE` bloat (2 mega-indexes → -228 MB!)** | 9. `payment_attempts_search_recency_cov_idx` (`L13813`, **143 MB** → ~7 MB): `(created_at DESC, id DESC)` without 6-col `INCLUDE`<br>10. `payment_attempts_merchant_keyset_cov_idx` (`L13771`, **99 MB** → ~7 MB, allowlisted): `(merchant_id, created_at DESC, id DESC)` without 6-col `INCLUDE` | **#9 blocks U3; #10 blocks U1/U2/U3!** | In `w5-profile.txt:L274-291`, `search_recency_cov_idx` STILL did 18,190 heap fetches + 5,000 PK probes! Putting mutable `status`/`provider_reference` in `INCLUDE` bloated both indexes **15–20×** and broke HOT. Stripping `INCLUDE` saves **~228 MB** @ 152k rows! |
| **MAKE PARTIAL (`WHERE ... IS NOT NULL`, 3 indexes)** | 11. `payment_attempts_ledger_entry_id_key` (`L13747`, 12 MB) → `UNIQUE (ledger_entry_id) WHERE ledger_entry_id IS NOT NULL`<br>12. `payment_attempts_first_terminal_at_route_id_idx` (`L13723`, 9.5 MB) → `WHERE first_terminal_at IS NOT NULL`<br>13. `payment_attempts_first_unknown_at_route_id_idx` (`L13729`, 3.5 MB) → `WHERE first_unknown_at IS NOT NULL` | U3 only (stops NULL bloat on INSERT+U1+U2) | Eliminates indexing NULLs on INSERT + U1 + U2 (3 wasted writes/attempt; `first_unknown_at` is NULL on 99.9%+ of rows!). Preserves identical uniqueness & query semantics. |
| **NARROW partial active indexes (2 indexes)** | 14. `payment_attempts_active_grace_expiry_partial_idx` (`L13687`, 18 MB) → `(grace_expires_at) WHERE (terminal_at IS NULL)`<br>15. `payment_attempts_active_poll_partial_idx` (`L13693`, 22 MB) → `(next_check_at) WHERE (next_check_at IS NOT NULL AND terminal_at IS NULL)` | **Removes U1 & U2 HOT blockers!** | Dropping `status`/`substatus`/`route_id` from key/`INCLUDE` removes `status` from both indexes so U1 & U2 never touch them! |
| **SLIM or OFFLOAD GIN (1 monster index)** | 16. `payment_attempts_trgm_search_idx` (`L13837`, **148 MB**, allowlisted) | U3 (and U1/U2 while non-HOT) | **Tier 2 (F1):** drop `idempotency_key` from GIN + add B-tree `(idempotency_key)` (-33% WAL). **Tier 3 (Breakthrough):** offload trigram search to an async `OutboxRelayWorker`-maintained table (**-148 MB & 0 sync GIN cost!**). |
| **TIER-3 HOT UNLOCKERS (4 remaining `status` indexes)** | 17. `payment_attempts_aml_application_cov_idx` (`L13699`, **50 MB**)<br>18. `payment_attempts_aml_merchant_cov_idx` (`L13705`, **49 MB**)<br>19. `payment_attempts_succeeded_settled_at_idx` (`L13831`, 7.5 MB)<br>20. `payment_attempts_status_created_at_idx` (`L13819`, 13 MB) | **Last 4 U1/U2 HOT blockers!** | Replacing 24h AML window scans with a 1-minute rolling bucket table (already noted in `docs/reports/2026-12-06-checkout-path-optimization.md`!) drops **99 MB** (#17–#18); reading route daily cap from `rm_route_daily_volumes` drops #19; dropping #20 (or serving dashboard from `rm_merchant_daily_stats` / `(created_at DESC, id DESC)`) removes the final `status` index → **UNLOCKS 100% HOT UPDATES ON U1 AND U2 (`307,585` updates/run stop touching ALL indexes, including GIN!)**. |
| **KEEP AS-IS (10 lean/essential immutable indexes)** | `pkey (id)`, `link_id_idempotency_key_key`, `reference_key`, `link_id_created_at_idx`, `merchant_rail_idx`, `application_id_created_at_idx` (drop if #17 stays), `created_brin_idx` (32 kB), `gateway_ref_idx` (8 kB), `network_ref_idx` (8 kB), `provider_ref_idx` (5 MB) | None on U1/U2; tiny partials on U3 | Essential constraints & hot lookups; immutable keys (zero U1/U2 HOT interference). |

### 3.3 Other Hot Write Tables — Missing `fillfactor`, Redundant Indexes & 0% HOT Proofs

| Table | R10 Hot-Path Cost | Forensic Finding | Safe Fix |
| :--- | :--- | :--- | :--- |
| **`payment_links`** | `48.92s` (`32.22s` + `16.71s`, `307k` updates) | Missing `fillfactor` (default 100 starves HOT on `active_locked_count`/`confirmed_count`!); **2 redundant prefix indexes** (`payment_links_application_id_idx` subsumed by `(application_id, created_at)`, `payment_links_state_idx` subsumed by `(state, created_at)`); `trg_fence_plane_payment_links` queries `system_execution_plane` on every UPDATE (`REG-03`); and `infinite_use = true` links don't even check `active_locked_count` for capacity! | 1. Set `fillfactor=70`.<br>2. Drop 2 redundant prefix indexes.<br>3. Restore trigger `UPDATE` fast-path.<br>4. **Skip `active_locked_count` UPDATEs on `infinite_use = true` links** (and batch/async `confirmed_count` via `OutboxRelayWorker` for `infinite_use` links while keeping exact synchronous row locks for finite `use_count` links) — eliminates **~48s** of hot-row contention! |
| **`rm_ledger_daily_balances`** | `22.60s` (`768k` row-updates) | Missing `fillfactor` (default 100!) despite being a pure HOT update target (0 secondary indexes, non-key numeric columns mutated 5×/journey!). Also `pgw_touch_updated_at` trigger runs redundantly (`APPLY_DELTAS_SQL` already sets `updated_at = now()`). | Set `fillfactor=70`, `autovacuum_vacuum_scale_factor=0.01`, `autovacuum_vacuum_threshold=50` (matching `gl_account_shards`). Drop redundant `pgw_touch_updated_at` trigger (or keep only when `NEW.updated_at IS NOT DISTINCT FROM OLD.updated_at`). |
| **`gl_account_shards`** | `49.69s` (`768k` row-updates) | Already `fillfactor=70` & 0 secondary indexes (good!). Redundant `pgw_touch_updated_at` trigger fires 768k× (`SHARD_UPDATE` already sets `updated_at = now()`). | Guard `pgw_touch_updated_at` (`WHEN (NEW.updated_at IS NOT DISTINCT FROM OLD.updated_at)`) or drop on `gl_account_shards` (saves 768k PL/pgSQL trigger invocations). |
| **`journal_entries`** | `18.90s` (`154k` inserts) | Synchronous GIN trigram index **`journal_entries_trgm_search_idx`** (`L11389`, `(ref_id gin_trgm_ops, description gin_trgm_ops)`) maintained on every single payment confirm! | Tier 3: offload to async search table (or narrow/evaluate usage — `description` is repetitive boilerplate generating huge trigram posting lists!). |
| **`payment_attempt_details`** & **`attempt_groups`** | `12.32s` + `12.29s` | Both default `fillfactor=100` despite being inserted on initiate and updated once on confirm (`success_count` on `attempt_groups` is unindexed!). | Set `fillfactor=80` on both → `attempt_groups` confirm update becomes **100% HOT**! |
| **`outbox_events`** | `20.74s` (`306k` inserts + `306k` updates, **0.00% HOT**) | **Proven why 0% HOT:** partial indexes `outbox_events_pending_active_idx` (`WHERE processed_at IS NULL AND parked_at IS NULL`) and redundant `outbox_events_unprocessed_idx` (`WHERE processed_at IS NULL`) add `processed_at` to `INDEX_ATTR_BITMAP_HOT_BLOCKING`, forcing every ack update non-HOT! | Drop redundant `outbox_events_unprocessed_idx` (verify admin count callers); Tier 3: switch `OutboxRelayWorker` to `DELETE FROM outbox_events WHERE id = ANY($1) RETURNING ...` (if processed rows are not required post-relay; retention already purges them!) to cut outbox write amplification in half. |

---

## 4. End-to-End Checkout & Ledger Consolidation Blueprint (14→4 Commits, 10→1 Ledger RT)

### 4.1 Exact Commit Collapse: `14` (`HEAD`) / `11` (R10) → `4` Sync Commits per Checkout Journey

In R10 `w1-console.txt`, PostgreSQL executed **`1,716,975` commits for `153,884` journeys (`11.16` commits/journey)** — `11.00` sync commits per journey (`7` in `POST /initiate` + `4` in `POST /confirm`) + `0.16` amortized (`GET /pay/:key` 1s link cache misses + step/wire batcher + outbox relay). On `HEAD`, sync commits jumped to **14.00**.

Because external rail HTTP calls (`Initiate` and `Submit`) must NEVER execute inside an open DB transaction (crash recovery + point-of-no-return invariant), **4 sync DB transactions** is the theoretical minimum:

1. **Eliminate 7 standalone autocommit commits (100% safe, zero semantic loss):**
   - **Drop Commit #1 (`load_initiate_link`, `6.16s`) + `resolve_merchant` (`1.82s`) + `count_open_aml_cases` (`1.16s`):** Read cached link metadata for pre-validation (already cached in `load_link_cached`), then perform **one** single `SELECT pl..., a.status, w.status, w.gl_account_id, m...` inside Txn 1 (with `FOR NO KEY UPDATE OF pl` only when `!infinite_use`), and cache `count_open_aml_cases(merchant_id)` in the existing 5s `AmlWindowCacheEntry` (invalidated on `aml_cases` write).
   - **Drop Commit #2 (`find_attempt_by_idempotency`, `3.30s`, returns 0 rows on 99.9% of initiates):** Rely on `UNIQUE (link_id, idempotency_key)` + `run_guard_with_replay`'s existing `23505` conflict handler (`initiate_writes.rs:1822-1851`).
   - **Drop Commits #4 & #11 (`2× SELECT pg_current_wal_flush_lsn()`, `307,585` commits):** Skip completely when `state::read_router_for(pool)` has no read replicas! When replicas exist, attach `pg_current_wal_lsn()::text` to the final `RETURNING` clause of Txn 2 / Txn 4 instead of opening an extra pool checkout + autocommit transaction.
   - **Drop Commit #5 (`load_created_attempt`, `9.28s`):** `ATTEMPT_INSERT` in Txn 1 already has every field; return DB-generated `(id, created_at, expires_at)` via `RETURNING` and build `Attempt` in memory from `link + cached route/gateway metadata`.
   - **Drop Commit #7 (`persist_attempt_details`, `12.32s`):** Fold `INSERT INTO payment_attempt_details ... ON CONFLICT DO UPDATE` into **Txn 2** alongside `UPDATE payment_attempts (AWAITING_CUSTOMER)` in a single multi-CTE statement!
   - **Merge Commit #8 (`load_attempt_with_link_commerce`, `15.53s`) + Commit #9 (`claim_authorizing`, `72.47s`) into Txn 3:** Execute link/commerce status verification + `UPDATE payment_attempts SET status='AUTHORIZING', point_of_no_return=true, customer_fields_masked=... WHERE ... RETURNING ...` as **one single CTE statement**, falling back to the read-only error-classification query only on the rare 0-row miss (404 / 409 / idempotent replay).
   - **Drop the 3 post-R10 `HEAD` commits (`assert_live_route_not_pinned_to_sandbox` + 2× `attempt_provider_identity`, `REG-01`/`REG-06`).**

2. **Collapse internal round-trips inside Txn 1 & Txn 4:**
   - **Txn 1 (Guard Create, 4 RTs → 1 multi-CTE RT):** Combine `UPDATE payment_links` (only if `!infinite_use`!) + `INSERT attempt_groups ON CONFLICT DO UPDATE` + `INSERT payment_attempts` + `INSERT outbox_events` into **one single PostgreSQL `WITH` CTE statement** using Rust-generated `Uuid::now_v7()` IDs. Preserves exact lock order (`payment_links` → `attempt_groups` → `payment_attempts` → `outbox_events`) and atomicity.
   - **Txn 4 (Atomic Finalize):**
     - Replace the 5-table `LOAD_ATTEMPT_SQL FOR UPDATE OF pa` (`14.09s`) with a 1-table primary-key lock: `SELECT status::text, substatus, terminal_at, ledger_entry_id FROM payment_attempts WHERE id = $1::uuid FOR NO KEY UPDATE` (all static commerce/gateway fields are immutable and already in memory!).
     - Run the **1-RT `pg-ledger::post_entry` CTE** below (§4.2).
     - Combine `UPDATE payment_attempts (SUCCEEDED)` + `INSERT outbox_events` into **1 CTE statement**.

### 4.2 Breakthrough: Single-Round-Trip `pg-ledger::post_entry` (10 RTs `HEAD` / 4 RTs R10 → 1 RT!)

Currently (`crates/pg-ledger/src/poster.rs`), `post_entry` runs **10 sequential round-trips on `HEAD`** (`1` `journal_entries` + `1` uncached `gl_accounts` currency + `5` sequential `SELECT 1 ... FOR UPDATE` + `1` `gl_account_shards` UPDATE + `1` `journal_lines` INSERT + `1` `rm_ledger_daily_balances` UPSERT; plus `1` extra `load_shard_widths` in `pg-bench ledger` because `LookupPlan::Direct` bypasses `AccountCache`!).

**How to collapse all 10 round-trips into ONE single PostgreSQL statement while preserving 100% of D1–D5 and deadlock-free global lock ordering:**

1. **Cache `(currency, shard_count)` in `AccountCache` (`crates/pg-ledger/src/accounts.rs:64-68`)** — including a secondary `id -> (currency, shard_count)` map for `LookupPlan::Direct(Uuid)`. Both `gl_accounts.currency` and `shard_count` (or TTL-cached width) eliminate Steps 3 & 4 (0 DB round-trips on cache hit). Also remove the duplicate `validate_template` call at `poster.rs:325` and stream `canonical_template_hash` (`poster.rs:141-162`) directly into `Sha256` via a typed `Serialize` struct (eliminating 5+ `IndexMap` / `serde_json::Value` heap allocations per posting while keeping byte-identical SHA-256 digests).
2. **Execute Steps 1 + 5 + 6 + 7 + 8 in ONE single data-modifying CTE** (compute `entry_id`, `line_ids`, `shard_id`, and per-shard `ordinal` `1..=n` in Rust beforehand):

```sql
WITH entry_ins AS (
  INSERT INTO journal_entries (id, updated_at, ref_type, ref_id, description, payload_hash)
  VALUES ($1::uuid, now(), $2::"JournalRefType", $3, $4, $5)
  ON CONFLICT (ref_type, ref_id) DO NOTHING
  RETURNING id, created_at, description
),
-- Deadlock-free global lock ordering in 1 RT: PostgreSQL executes LockRows ABOVE Sort!
locked_shards AS MATERIALIZED (
  SELECT s.ctid, s.gl_account_id, s.shard_id
    FROM entry_ins,
         gl_account_shards s
    JOIN unnest($6::uuid[], $7::smallint[]) AS req(gl_account_id, shard_id)
      ON s.gl_account_id = req.gl_account_id AND s.shard_id = req.shard_id
   ORDER BY s.gl_account_id ASC, s.shard_id ASC
   FOR UPDATE OF s
),
bumped AS (
  UPDATE gl_account_shards AS s
     SET current_balance = s.current_balance + t.delta,
         line_seq = s.line_seq + t.n,
         updated_at = now()
    FROM locked_shards ls
    JOIN unnest($6::uuid[], $7::smallint[], $8::numeric[], $9::bigint[])
         AS t(gl_account_id, shard_id, delta, n)
      ON ls.gl_account_id = t.gl_account_id AND ls.shard_id = t.shard_id
   WHERE s.ctid = ls.ctid
  RETURNING s.gl_account_id, s.shard_id, s.line_seq, t.n
),
all_ok AS (
  SELECT e.id AS entry_id, e.created_at, e.description
    FROM entry_ins e
   WHERE (SELECT count(*) FROM bumped) = $10::bigint
),
lines_ins AS (
  INSERT INTO journal_lines
    (id, updated_at, entry_id, gl_account_id, direction, amount, shard_id, shard_seq)
  SELECT l.id, now(), a.entry_id, l.account_id, l.direction::"JournalDirection",
         l.amount, l.shard_id, (b.line_seq - b.n + l.ordinal)
    FROM all_ok a
    CROSS JOIN unnest($11::uuid[], $12::uuid[], $13::text[], $14::numeric[], $15::smallint[], $16::bigint[])
         AS l(id, account_id, direction, amount, shard_id, ordinal)
    JOIN bumped b ON b.gl_account_id = l.account_id AND b.shard_id = l.shard_id
  RETURNING id, shard_seq
),
daily_ins AS (
  INSERT INTO rm_ledger_daily_balances
    (balance_date, gl_account_id, currency, shard_id, debit_total, credit_total, net_balance, line_count)
  SELECT a.created_at::date, d.gl_account_id, $17::char(3), d.shard_id,
         d.debit_total, d.credit_total, d.net_balance, d.line_count
    FROM all_ok a
    CROSS JOIN unnest($18::uuid[], $19::smallint[], $20::numeric[], $21::numeric[], $22::numeric[], $23::bigint[])
         AS d(gl_account_id, shard_id, debit_total, credit_total, net_balance, line_count)
   ORDER BY d.gl_account_id, d.shard_id
  ON CONFLICT (balance_date, gl_account_id, currency, shard_id) DO UPDATE
    SET debit_total  = rm_ledger_daily_balances.debit_total  + EXCLUDED.debit_total,
        credit_total = rm_ledger_daily_balances.credit_total + EXCLUDED.credit_total,
        net_balance  = rm_ledger_daily_balances.net_balance  + EXCLUDED.net_balance,
        line_count   = rm_ledger_daily_balances.line_count   + EXCLUDED.line_count,
        updated_at   = now()
)
SELECT e.id, e.created_at, e.description,
       (SELECT count(*) FROM bumped) AS bumped_count,
       COALESCE((SELECT array_agg(shard_seq ORDER BY id) FROM lines_ins), ARRAY[]::bigint[]) AS seqs
  FROM entry_ins e;
```

- **Why every invariant holds:**
  - **Deadlock-free ordering:** `locked_shards` uses `ORDER BY s.gl_account_id ASC, s.shard_id ASC FOR UPDATE OF s` (`LockRows` runs strictly on top of `Sort`), and `bumped` updates via `s.ctid = ls.ctid` (zero redundant PK index re-lookup!).
  - **Idempotent replay (D2):** If `(ref_type, ref_id)` already exists, `entry_ins` returns 0 rows, so `locked_shards`/`bumped`/`lines_ins`/`daily_ins` touch **zero rows**, and Rust runs the existing `ENTRY_SELECT` + `payload_hash` check.
  - **Missing shard row fallback:** If `bumped_count < expected_folds` (only possible if a shard row was never pre-provisioned), `all_ok` is empty so no lines/daily rows are written, and Rust falls back to `SHARD_UPSERT` + `insert_lines` + `apply_entry_deltas` in the same transaction.
  - **D1–D5:** Balanced check runs in Rust + deferred `journal_entry_balanced` trigger at `COMMIT`; gapless `shard_seq = b.line_seq - b.n + l.ordinal`; atomic shard + line + daily projection in one statement!

---

## 5. Deep Rust Runtime, CPU, Networking, Crypto & Edge Audit

At `1,352.7 j/s` on a 10C/16T CPU, the host is **88% CPU-saturated (~14.1 logical cores busy)** across `core-rs`, `checkout-edge`, `fake-rails-rs`, `postgres`, `valkey`, and `pg-bench`. Every Rust CPU millisecond saved directly increases checkout throughput!

| # | Severity | Finding & Exact Location | Root Cause & Hot-Path Cost | Safe Fix |
|---:| :--- | :--- | :--- | :--- |
| **R1** | **CRITICAL** | **Per-request X.509 DER cert parsing on keep-alive mTLS sockets** (`bins/core-rs/src/auth.rs:2530-2545`, `crates/pg-mtls/src/lib.rs:117-156`) | `CachedPeerIdentity` lives in `request.extensions()` (per-request, not per-cert!). Every HTTP request parses `X509Certificate::from_der` + SANs + `Vec<String>` (~**4,058 DER parses/sec**). | Cache `Arc<PeerIdentity>` keyed by cert DER bytes (tiny bounded map — there are only ~4 internal client certs!) using a fast hash or `parking_lot::RwLock`/`DashMap`. **Est. -5–12% `core-rs` CPU.** |
| **R2** | **CRITICAL** | **`DistributedFixedWindow` Redis global `tokio::sync::Mutex` + per-req SHA-1** (`crates/pg-redis/src/fixed_window.rs:85, 144-160, 218`, `bins/checkout-edge/src/service.rs:329-349`) | Every `/api/v1/pay/*` call (4,058/sec) locks a single `tokio::sync::Mutex` across 16 workers to clone `ConnectionManager` AND calls `redis::Script::new()` recomputing SHA-1 on every single request! | Replace `tokio::sync::Mutex` with `parking_lot::RwLock` (or lock-free `ArcSwapOption`) on the read path; hoist `redis::Script::new(...)` to `static LazyLock<redis::Script>`. Optionally maintain per-worker `ConnectionManager` to avoid 16-worker single-socket multiplexing. |
| **R3** | **HIGH** | **`checkout-edge` synchronous stdout logging + unconditional URL redaction** (`bins/checkout-edge/src/logging.rs:285-355`, `server.rs:226`) | Every request allocates 6+ `String`s, runs `redact_url()`, and synchronously locks `stdout` via `tracing::info!` at default `RUST_LOG=info` (**4,058/sec**). | Gate behind `REQUEST_LOG_STDOUT` / `tracing::enabled!` and offload formatting/writing to a bounded background thread (matching `core-rs/src/logging.rs:167-215`). **Est. -10–20% `checkout-edge` CPU.** |
| **R4** | **HIGH** | **`PgEgressAdapter::load_call()` exclusive `RwLock::write()` on every cache hit + 1s TTL stampede** (`crates/pg-flow-engine/src/adapters/egress.rs:384-390`, `service.rs:251`) | Calls `self.credentials.cache.insert(...)` taking an exclusive `RwLock::write()` lock across all 16 threads on **every `engine()` call** (2,705/sec) even on cache hit; `cache_ttl = 1s` triggers 16-worker DB + Vault-decrypt stampedes every second! | Return cached `Arc<Map<String, Value>>` directly on read-lock hit (never re-insert on hit!); raise `cache_ttl` from `1s` to `15–30s` with write-path invalidation on credential/gateway update + singleflight/moka refresh. |
| **R5** | **HIGH** | **40 `ntex` worker threads on 10C/16T + shared `reqwest::Client` cross-worker wakeups + missing `TCP_NODELAY`** (`core-rs/src/main.rs:584`, `checkout-edge/src/main.rs:94`, `checkout-edge/src/core.rs:585-620`, `pg-egress/src/executor.rs:1302-1315`) | 16 `core-rs` + 16 `checkout-edge` + 8 `fake-rails-rs` = **40 single-threaded tokio event loops** fighting 10 cores. One `Arc<reqwest::Client>` shared across 16 single-threaded runtimes pins hyper I/O tasks to random workers (cross-thread wakeups + pool Mutex). `pg-egress` omits `.tcp_nodelay(true)`! | 1. Add `.tcp_nodelay(true)` + `.tcp_keepalive(...)` in `pg-egress/src/executor.rs:1302`.<br>2. Instantiate `ReqwestTransport` / `EgressClient` **per ntex worker thread** inside `HttpServer::new` closure.<br>3. Right-size co-located worker counts (e.g., `6` core / `4` edge / `2` fake-rails on 10C/16T) leaving cores for PostgreSQL.<br>4. **Tier 3:** Allow `ALPN = &[b"h2", b"http/1.1"]` (`crates/pg-mtls/src/lib.rs:41`) so edge→core multiplexes cleanly over fewer TLS connections. |
| **R6** | **HIGH** | **`StepExecutor` deep-clones `Map<String, Value>` 6–12× per step + compiles URL 2× + checks policy 3× + recompiles `JsRegex`** (`crates/pg-flow-engine/src/step.rs:111-155, 1009-1030, 1066-1097, 1126`, `selector.rs:367`) | `select_parameter` wraps `map.clone()` into `Value::Object` for every step parameter; `resolve_idempotency` clones all 11 maps in `template_roots()`; `compile_url` runs 2× and `resolve_outbound_target` runs 3×; `JsRegex::new` compiles AST per assertion. | Add `select_from_map(&Map<String, Value>, path)` (0 clones); reuse `select_from_roots` in `resolve_idempotency`; compute URL & outbound policy once per step; cache compiled `JsRegex` in a bounded `moka` cache. |
| **R7** | **MED-HIGH** | **Loopback DB TLS & short `idle_timeout` + `QueryBuilder` batch-size statement-cache churn** (`crates/pg-db/src/url.rs:163-196`, `pool.rs:30`, `uow.rs:332, 352`, `core-rs/src/logging.rs:410`) | `sslmode=prefer`/`no-verify` on loopback encrypts every query with `ring` TLS on both sides; `idle_timeout=30s` evicts connections and drops 256-entry server prepared-statement caches; `push_values` emits a distinct SQL string for every batch size `N`, churning `statement_cache_capacity=256`. | Use `sslmode=disable` (or Unix domain socket) on co-located loopback PG; raise `DEFAULT_IDLE_TIMEOUT_MS` to `300_000` (with `PING_AFTER_IDLE = 30s`); replace `push_values` batch inserts (`logging.rs:410`, `uow.rs:332, 352`, `audit.rs:220, 261`) with `INSERT ... SELECT * FROM UNNEST(...)` (1 prepared statement for all batch sizes!). |
| **R8** | **MED** | **Vault v2 bypasses `cipher_cache` + non-checkout routes recreate `Vault` per call** (`crates/pg-crypto/src/vault.rs:367-393, 514-548`, `vault_v2.rs:202, 241`) | When `VAULT_V2_WRITE_ENABLED=true`, every encrypt/decrypt rebuilds `VersionedVaultKeyRing` + `VaultV2` and re-expands AES-256-GCM key schedules + GHASH tables! Non-checkout routes create fresh `Vault` instances per request. | Cache `Arc<Aes256Gcm>` by `(key_id, version)` inside `Vault::cipher_cache` for v2 just like v1; share a single `Arc<Vault>` on `AppState`. |
| **R9** | **MED** | **Per-request heap allocations in PAN scanner, `http::finish`, and `routes::find`** (`core-rs/src/security/pan.rs:152-305`, `http.rs:463`, `routes/mod.rs:248-259`) | `pan::scan_value` allocates `format!("{path}.{key}")` + `normalise_field(key)` for every JSON key and scans strings twice with `String`+`Vec<u8>` allocs; `http::finish` runs `redact_text(&meta.path)` even when discarded; `routes::find` allocates 2–3 `String`s per request for `HashMap` lookup. | Make `pan::scan_value` zero-allocation on the happy path (stack/borrowed key normalization, single-pass Luhn scan without `Vec<u8>`, only materialize `path` string on actual PAN hit!); guard `redact_text(&meta.path)` behind log-enabled check; borrow `(&str, &str)` lookup keys in `DispatchIndex` (zero allocs/req). |
| **R10** | **LOW-MED** | **Double JSON parse/serialize in `checkout-edge` + `HeaderMap::clone()` + per-chunk `timeout`** (`bins/checkout-edge/src/service.rs:549-613`, `server.rs:249`, `core.rs:640-660`) | Edge parses JSON → validates → re-serializes → `core-rs` parses again + PAN-scans; clones full `HeaderMap`; wraps every response chunk in `tokio::time::timeout`. | Forward validated raw bytes directly when no mutation occurred; pass `&HeaderMap` instead of cloning; apply a single outer timeout for small JSON responses. |

---

## 6. Tier 3 — Moonshot Architectural Multipliers (For True 2×–3× Beyond R10)

Once Tiers 0–2 are landed and verified, these four clean, production-grade upgrades push past the remaining physical ceilings:

1. **Unlock True HOT Updates on `payment_attempts` (U1 & U2 → 66%+ HOT):**
   - Replace the two 24h AML covering indexes (`aml_application_cov_idx` 50 MB + `aml_merchant_cov_idx` 49 MB) with a tiny **1-minute rolling bucket summary table** (`rm_aml_minute_buckets`, keyed by `(merchant_id, application_id, currency, bucket_minute)` — already designed in `docs/reports/2026-12-06-checkout-path-optimization.md`!).
   - Serve route daily-cap checks from the existing `rm_route_daily_volumes` read-model (dropping `payment_attempts_succeeded_settled_at_idx`).
   - Drop `payment_attempts_status_created_at_idx` (serve admin dashboard counts from `rm_merchant_daily_stats` / `(created_at DESC, id DESC)`).
   - Combined with Tier 2's narrowing of `active_grace_expiry` and `active_poll` (removing `status`), **zero indexes on `payment_attempts` reference `status`**! Both U1 (`INITIATING → AWAITING_CUSTOMER`) and U2 (`AWAITING_CUSTOMER → AUTHORIZING`) become **100% PostgreSQL HOT updates** — zero index writes, zero GIN touches, minimal WAL, and `fillfactor=80` finally pays off!

2. **Async Outbox-Fed Trigram Search (`payment_attempts_trgm_search_idx` 148 MB + `journal_entries_trgm_search_idx`):**
   - Instead of maintaining two giant synchronous GIN trigram indexes on the checkout & ledger write paths (which cause `gin_pending_list` flush p99.9 spikes and ~150+ MB bloat per 150k rows), project searchable reference tuples asynchronously inside `OutboxRelayWorker` (already polling at <50ms lag!) into a dedicated `search_attempt_refs_trgm` table (and optional `search_journal_refs_trgm`).
   - Keep exact-match B-tree indexes (`reference`, `idempotency_key`, `provider_reference`, `gateway_reference`, `network_reference`, `journal_entries(ref_type, ref_id)`) synchronously on the main tables so exact lookups have **0 ms lag**, while fuzzy substring admin searches hit the async GIN table (~20–50ms freshness).

3. **Zero-Update `outbox_events` Relay (`DELETE ... RETURNING`):**
   - Because partial indexes on `processed_at IS NULL` force 100% of `UPDATE outbox_events SET processed_at = now()` acks to be non-HOT (`305,759` non-HOT updates in R10!), switching `OutboxRelayWorker` to `DELETE FROM outbox_events WHERE id = ANY($1)` (when `OUTBOX_ARCHIVE_PROCESSED=false`, matching current retention cleanup) eliminates 306k non-HOT updates + index rewrites + half the dead-tuple vacuum load.

4. **Profile-Guided Optimization (PGO) + `target-cpu=native`:**
   - Train `core-rs` and `checkout-edge` release binaries (`lto = "fat"`, `codegen-units = 1`) using `pg-bench checkout-e2e` + `mixed` + `ledger` as the PGO profile workload (`-Cprofile-generate` → `llvm-profdata merge` → `-Cprofile-use`). Typically delivers an extra **+8–15% Rust throughput** on parser/serde/HTTP/crypto-heavy binaries with zero code complexity.

---

## 7. Phased Agent Execution Plan (Safe, Measurable, One Commit per Task)

### Operating Rules
1. Follow repo-root `AGENTS.md` (FULL mode) and Invariants I1–I9 / D1–D5 at every step.
2. **Never lower durability** (`SHOW synchronous_commit;` = `on`, `SHOW fsync;` = `on` recorded in every benchmark).
3. **Never edit a released migration** — add new forward migrations, update `db/migrations.sha256`, schema snapshot, generated schema files, `db/sql-only-objects.allowlist.json`, `history.rs`/`migrate_pg.rs`, and `project-design/parts/**` + `project-design/TRACKER.md`.
4. **One commit per task.** Record before/after `pg-bench` (`W1 checkout-e2e`, `W4 ledger`, `W5 sql-profile`, WAL/payment via `pg_current_wal_lsn()`) for each phase; revert anything that fails invariants or shows no repeatable gain.
5. **Do not deploy to or touch any remote server.** Work and benchmark strictly locally.

### Task Sequence

| Phase / Task | Scope | Key Acceptance & Verification |
| :--- | :--- | :--- |
| **Task 0 — Clean `HEAD` Baseline** | Run `pg-bench` `W1 checkout-e2e` (3 runs @ C=8,16,32,64) + `W4 ledger` (1,8,16,32) + `W5` (`pg_stat_statements`, `pg_stat_user_indexes`, `pg_stat_user_tables`, WAL bytes/payment) on current `HEAD` (`3c3c6c47`). | Quantifies exact `HEAD` baseline vs R10 (`1,352.7 j/s`), proving the real cost of `REG-01`..`REG-08`. |
| **Phase A — Emergency `HEAD` Regression Recovery** | | |
| **Task A1** | Fix `REG-01` (`WHERE a.id = $1::uuid` + eliminate duplicate `attempt_provider_identity` query via `LOAD_ATTEMPT` + cached `VersionRow`) & `REG-06` (cached `CheckoutMetadata` for route checks). | `EXPLAIN` shows 0 seq scans on `payment_attempts`; -3 autocommit SELECTs/journey. |
| **Task A2** | Fix `REG-02` (`pg-ledger`: cache `(currency, shard_count)` in `AccountCache` incl. `Direct(Uuid)`, delete duplicate `validate_template`, collapse 5-RT `FOR UPDATE` loop into 1-RT `ORDER BY ... FOR UPDATE`). | `cargo test -p pg-ledger`, `pg-bench ledger` D1–D5 PASS, 0 deadlocks under 64 posters. |
| **Task A3** | Fix `REG-03` & `REG-04` (new migration restoring `enforce_execution_plane_env_fence()` UPDATE fast-path + session GUC cache; pass `provider_source`/`provider_environment` in `ATTEMPT_INSERT` & `gateway_wire_logs` batch INSERT). | `system_execution_plane` calls drop from 7×/journey to ~0 (1/connection); 0 per-row wire-log trigger JOINs; plane-fence isolation tests pass. |
| **Task A4** | Fix `REG-05` (`AttestationWatch` verify Ed25519 once at boot, compare `now <= expires_at`) & `REG-07` (single `UNNEST` outbox insert on finalize; audit `slots.rs:178` `success_count=0` on `infinite_use` links). | Testing-server attestation expiry & invalid-signature tests pass; 0 Ed25519 work on hot path. |
| **Phase B — Zero-Risk DB & Rust Quick Wins** | | |
| **Task B1** | **Fix F3 properly (`pool.rs`):** `.test_before_acquire(false)`, raise `DEFAULT_IDLE_TIMEOUT_MS` to `300_000`, add `.before_acquire` ping when `meta.idle_for > Duration::from_secs(30)`. Skip `flushed_lsn()` when 0 read replicas. | Test `pg_terminate_backend` under load: attempts remain recoverable, D1–D5 balanced, 0 double-posting; verify repeatable `pg-bench` gain. |
| **Task B2** | **Fix 36× `attempt_step_logs` lock stall:** change `FOR UPDATE OF pa` → `FOR NO KEY UPDATE OF pa` (`store.rs:560`), AND (new migration) drop 3 FKs on append-only `attempt_step_logs` + drop 2 unqueried provider indexes (`REG-08`). | `attempt_step_logs` batch latency drops from ~19.5 ms → ~0.5 ms; F4 drops -29%; retention & W8 double-confirm tests pass. |
| **Task B3** | **Rust `core-rs` & `checkout-edge` CPU wins (`R1`–`R6`, `R8`–`R9`):** cache mTLS `PeerIdentity` by cert DER; fix `DistributedFixedWindow` (`RwLock`/`ArcSwap` + `LazyLock<Script>`); non-blocking/gated `checkout-edge` logging; fix `PgEgressAdapter` `RwLock::write()` on hit + 15–30s TTL; `.tcp_nodelay(true)` in `pg-egress`; per-worker `ReqwestTransport`; tune worker counts; fix `StepExecutor` `Map` clones & `JsRegex` cache; Vault v2 `cipher_cache`; zero-alloc PAN scanner & router; `UNNEST` batch logs. | Full workspace clippy/tests + mTLS rotation tests + rate-limit tests + PAN golden vectors pass; measurable CPU/journey drop. |
| **Task B4** | **Hot-table `fillfactor` & `payment_links` cleanup (migration):** `fillfactor=70` on `payment_links` & `rm_ledger_daily_balances`, `fillfactor=80` on `payment_attempt_details` & `attempt_groups`; drop redundant `payment_links_application_id_idx` & `payment_links_state_idx`; guard `pgw_touch_updated_at` on `gl_account_shards` & `rm_ledger_daily_balances`. | `migrate lint`, `schema check-sql-objects --strict`, `pg_stat_user_tables` HOT% increases on `payment_links` / `attempt_groups` / `rm_ledger_daily_balances`. |
| **Phase C — Breakthrough Round-Trip & Commit Consolidation** | | |
| **Task C1** | **1-RT Single-CTE `pg-ledger::post_entry` + streaming `canonical_template_hash`:** implement §4.2 CTE with idempotent replay & missing-shard fallback. | `cargo test -p pg-ledger`, W4 `pg-bench ledger` D1–D5 + 64-way double-spend/deadlock hammer PASS; target **18k–24k+ posts/s**. |
| **Task C2** | **Checkout 11→4 Sync Commit Collapse (§4.1):** drop `find_attempt_by_idempotency` pre-check; merge `load_initiate_link`+`resolve_merchant`+cached `aml_cases`; multi-CTE Txn 1 returning in-memory `Attempt`; fold `payment_attempt_details` into Txn 2; merge `load_attempt_with_link_commerce`+`claim_authorizing` into Txn 3; 1-table `FOR NO KEY UPDATE` + combined terminal+outbox in Txn 4; skip `active_locked_count` churn on `infinite_use` links. | W8 64-way double-confirm / duplicate-idempotency / single-use (`{201:1, 409:63}`, 0×500) + `SIGKILL` recovery drill PASS; commits/journey drops to **~4.2**. |
| **Phase D — `payment_attempts` Index Pruning & Search Slimming** | | |
| **Task D1** | **F1 Search Index Slim (requires product approval for exact-match `idempotency_key`):** update `search/providers.rs` + `tests.rs` (including scoped merchant pushdown & tie fix), new `-- pgw:no-transaction` migration adding B-tree `(idempotency_key)` and rebuilding 4-col GIN. | All search tests (Arabic, short-term, merchant-scoped, parity) pass; `EXPLAIN` shows no seq scan on full key or rare ref. |
| **Task D2** | **F2+ Index Pruning, `INCLUDE` Strip & Partialization:** verify all 8 drop candidates + 2 `INCLUDE` strips (`-228 MB`) + 3 nullable partializations + 2 active-partial narrowings with `EXPLAIN (ANALYZE, BUFFERS)` on 500k rows; drop/replace approved ones concurrently. | W6 500k read matrix stays within SLO (`admin.tx p1 < 15ms`, `merchant.pay < 5ms`, `search < 95ms`); WAL/payment drops >50%. |
| **Phase E — Moonshots (Optional / High-Ceiling)** | | |
| **Task E1** | **True HOT on `payment_attempts` U1 & U2:** 1-min AML bucket table + `rm_route_daily_volumes` daily cap + drop final `status` indexes. | `payment_attempts` HOT% jumps from `0.00%` to `60–66%+`; WAL/payment drops >65%. |
| **Task E2** | **Async Outbox-Fed Trigram Search** (offload `payment_attempts_trgm_search_idx` & `journal_entries_trgm_search_idx`) + **`DELETE ... RETURNING` outbox relay**. | 0 synchronous GIN writes on checkout & ledger; 0 `gin_pending_list` p99.9 spikes. |
| **Task E3** | **HTTP/2 mTLS ALPN (`h2`) + PGO (`core-rs` / `checkout-edge`)** benchmarked locally. | Report CPU/payment before & after; do not alter deploy pipeline without approval. |

### Mandatory Final Verification Gate
```bash
cd backend-rs
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
REQUIRE_DB_TESTS=1 RUST_TEST_THREADS=1 cargo test --workspace --no-fail-fast
cargo run -p core-rs -- migrate lint
cargo run -p core-rs -- routes check
cargo run -p core-rs -- schema snapshot --check
cargo run -p core-rs -- schema codegen --check
cargo run -p core-rs -- schema check-sql-objects --strict
sha256sum -c tests/golden-vectors/MANIFEST.sha256
cd ..
bun scripts/project-design/build.ts --check
bun scripts/project-design/check.ts
git diff --check
```

---

## 8. Explicit Non-Goals & Non-Negotiable Safety Guardrails

- **Never weaken durability:** `synchronous_commit = on` and `fsync = on` at all times.
- **Never remove financial/ledger FKs** (`journal_lines`, `payment_attempts`, `gl_account_shards`) without explicit architectural sign-off; only append-only observability tables (`attempt_step_logs`, matching `gateway_wire_logs`) are in scope for FK removal.
- **Never move external HTTP rail calls inside a DB transaction** or weaken `point_of_no_return` / `AUTHORIZING` single-writer claim semantics.
- **Never break D1–D5 ledger invariants**, `Decimal` / `NUMERIC(18,4)` exact arithmetic, maker-checker (`maker != checker`), server-side authorities, mTLS CN/SAN rules, plane fencing, or PAN rejection.
- **Never hardcode benchmark-only Fake Rails flags** (`FAKE_RAILS_IN_MEMORY_TX`, etc.) into default `pgctl` code.
