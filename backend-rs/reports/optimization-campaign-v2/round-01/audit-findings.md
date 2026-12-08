# Round 1 — Audit Findings (500k-row Admin / Merchant / Search surgery)

**Scope:** the W6 500k-row matrix from Round 0 (`payment_gateway_monolith_scale`: 521,406 `payment_attempts`, 1,447,848 `journal_lines`, 150,000 `payment_links`, 301 merchants) plus the R0 W5 SQL profile.

**Audit waves (read-only subagents, no DB/commands):**
- Wave 1: A1 admin list/transactions/finance SQL; A2 global search; A3 merchant 360 + merchant portal.
- Wave 2: A4 workers/outbox/egress (carried into R2). A5/A6 report engine + dashboard (folded into the R1 batch below).
- Wave 3: mechanical scans and wiring (index inventory, `unwrap`, contract).

## Baseline (R0 `fat`-LTO, W6)

| Endpoint | p50 | Root cause |
| :--- | ---: | :--- |
| `admin.transactions.p1` | 1,863 ms | Page query 984 ms: no plain btree on `payment_attempts(created_at)`, planner drives from `rail_routes` and fetches all 521k attempts to top-N sort. Count 83.7 ms: five INNER joins + a non-unique `gateway_settings` LEFT JOIN. |
| `admin.transactions.p500` | 298 ms | Same plan + `OFFSET 12475`. |
| `admin.search.global` ("PL") | 473 ms | The attempt OR mixes 5 `payment_attempts` columns with 2 `merchants` columns; pg_trgm cannot extract a trigram from a 2-char pattern, so the GIN index matches every row; parallel seq scan of 1.6 GB. |
| `merchant.payments.p1` | 104 ms | `pa.merchant_id::text = $1::text` defeats all 30 attempt indexes, including the 96 MB merchant keyset index (`idx_scan=0`). Count 33.5 ms. |
| `admin.stats.overview` | 40.6 ms | Two scans of the same period aggregate (attempt distribution + gross volume) plus 8 small sequential queries. |
| `admin.ledger.journal_entries.p1` | 14.6 ms | 13.2 ms is an exact `count(*)` over 1.44M entries; the page itself is ~0.5 ms. Accepted. |
| `merchant.wallets.p1` | 23 ms | Per-row correlated `MAX(terminal_at)` over the wallet's links; `::text` merchant scope. |
| `merchant.options.rails` | not in W6 | `DISTINCT` over the merchant's whole attempt history on every payments page. |

## Findings and disposition

### [R1-A1-01] Admin transactions count still joins 6 tables in the LIVE handler
- **Category:** Perf · **Severity:** P0 · **Location:** `bins/core-rs/src/routes/admin_operations/attempts.rs:294-361`
- **Evidence:** the mounted `/internal/admin/transactions` handler is `admin_operations::attempts::list`; `admin_commerce/transactions.rs` (where the first count fix landed) is compiled for its DB tests but not mounted. The count `FROM` re-runs the full join chain and is awaited sequentially after the page.
- **Fix:** join-free `count_from = "payment_attempts a"` unless `gatewayId` is present (only `rr.gateway_id` references a join); `tokio::try_join!` page+count. **Applied.**
- **Invariant:** no wire/schema change; all INNER FKs are NOT NULL.

### [R1-A1-02] Missing plain `(created_at DESC, id DESC)` index — 984 ms page query
- **Category:** Perf · **Severity:** P0 · **Location:** `db/schema-snapshot.sql` (only `created_at_tz`, BRIN and merchant-led composites)
- **Fix:** new concurrent migration `20261207120000_v2_r1_created_keyset_index`; `DROP INDEX CONCURRENTLY IF EXISTS` + `CREATE` (not `IF NOT EXISTS`) so an INVALID index from an aborted build is repaired. `created_at`/`id` are immutable: no HOT impact (verified: INCLUDE columns on mutable status/amount do block HOT). **Applied.**
- **Evidence:** page query 984 ms → 1.6 ms; OFFSET 12475 298 ms → 1.2 ms on the bare ordered scan (endpoint measured after the build).

### [R1-A1-03] Enum filters cast the column (`status::text IN …`) and never use enum indexes
- **Category:** Perf · **Severity:** P1 · **Location:** `admin_operations/attempts.rs`, `admin_operations/approvals.rs`, `merchant/commerce.rs`, `admin_merchant360/lists.rs`, `pg-db/list_query.rs`
- **Fix:** `ColumnKind::Enum("Type")` binds `$n::"AttemptStatus"` / `"ApprovalState"` / `"ApprovalMode"`; filter keys (`statusFilter`/`stateFilter`/`modeFilter`) are split from the textual sort keys so ordering is unchanged. Values stay validated against the closed catalogues before rendering. **Applied.**

### [R1-A1-07] Cursor pagination shrank `total` per page
- **Category:** Bug · **Severity:** P2 · **Location:** `pg-db/list_query.rs:count_sql/bind_count`
- **Disposition: deferred to R8.** A first implementation (`base_where_sql`) was rejected by the
  adversarial reviewer because it also dropped every filter appended AFTER `build_list_query`
  (merchant tenant scopes, admin extra predicates), making merchant-360 totals cross-tenant. The
  correct fix must keep post-build filters and bind numbering intact while excluding only the keyset
  suffix; that is a dedicated contract change with its own regression tests, not a silent one. The
  pre-R1 TS-parity behaviour (`total` shrinks on cursor pages) is retained, so all totals are correct
  for the filters this round ships.

### [R1-A1-12] `admin_commerce/transactions.rs` is unmounted dead code that already drifted
- **Category:** Wiring · **Severity:** P2 · **Location:** `admin_commerce/transactions.rs:1-5`
- **Disposition:** the live fix is in `admin_operations/attempts.rs`; the dead module is kept for its DB tests with an explicit header note. Deletion + test repointing is scheduled for R8 (cross-system wiring closure) to avoid a large test-harness refactor mid-round.

### [R1-A1-04/05/06/09/10/11/13] Secondary list tails
- Audit summary 5 scans; profitability materialises every attempt; journal `glAccountId` correlated EXISTS; audit export double count; wallet/GL line totals across all partitions; per-row count subqueries in merchant/applications/wallets lists; `sortKey=status|amount` sorts 500k rows.
- **Disposition:** recorded for R6/R8. Not part of the measured W6 matrix; each is bounded today (≤17k audit rows, 301 merchants) except wallet/GL totals, which R8 will bound to the page window. `sortKey=status` is documented as an accepted limitation (an expression index would add write cost to every state transition).

### [R1-A2-01] Global search cross-table OR prevents every index (attempt + secondary providers)
- **Category:** Perf · **Severity:** P1 · **Location:** `bins/core-rs/src/routes/search/providers.rs:456-560`
- **Fix:** split each provider's attempt-column arms from its joined-table arms so each branch can use its own index. The payment-attempt provider now runs an attempt branch (`a.id`/5 `ILIKE` arms) and a merchant-name branch (`m.trade_name`/`m.legal_name`, inner join) independently, merges by `created_at DESC, id DESC`, de-duplicates before truncating to `take`, and returns `take` from each branch. For 1-2 character terms both branches are bounded to the newest 5,000 attempts through `payment_attempts_created_id_keyset_idx`; when a bounded branch yields fewer than `take` rows the provider re-runs the unbounded branches, so the result is exact. The four largest secondary providers (approvals 15.6k rows, adjustments 10.9k, operator cases 3.8k, AML cases 4.3k) get `(created_at DESC, id DESC)` ordered-scan indexes. Scoped merchant/status filters and the enum bind are preserved in both branches. **Applied.**
- **Note on the earlier 0.150 ms "PAY" measurement:** it was taken on an attempt-columns-only query (no merchant arms); the shipped pre-split query was still a ~389 ms scan for 3+ char terms because the cross-table OR blocked the GIN index. The split is what makes the trigram path reachable; the R1 W6 re-probe records the shipped numbers.

### [R1-A3-01/02] Merchant portal scopes used `::text` on uuid columns
- **Category:** Perf · **Severity:** P0 · **Location:** `merchant/commerce.rs:703,704,904,905,1252,1253,1370,1371,896,897,1233,1234`, `merchant/account.rs:796,951,952,1137,1405,1638,1639`, `merchant/wallets.rs:348`
- **Fix:** map server-set `__merchant`/`__applications`/`__owner` and client uuid filters to `ColumnKind::Uuid`; `text_placeholder` emits `$n::uuid`. **Applied.**
- **Evidence:** `/merchant/payments` count 33.5 ms → 3.5 ms and the page list 65 ms → 0.04 ms (index-only merchant keyset scan) on the scale DB.

### [R1-A3-03] Malformed UUID filters could become 500 (`22P02`)
- **Category:** Bug · **Severity:** P1 · **Location:** `crates/pg-db/src/list_query.rs`
- **Fix:** `ColumnKind::Uuid` Equals/In values are parsed before binding; a malformed value returns `DbError::InvalidFilter`, which every list handler already maps to `400 INVALID_FILTER`. Seeded with `uuid_equality_and_in_are_cast_and_validated`. **Applied.**

### [R1-A3-05] `/merchant/options/rails` scanned the merchant's whole history
- **Category:** Perf · **Severity:** P1 · **Location:** `merchant/commerce.rs:506-525`
- **Fix:** drive from the 13-row `rails` table with an `EXISTS` probe; new `payment_attempts (merchant_id, rail_id)` index (immutable keys). **Applied**; 0.196 ms with 13 index probes.

### [R1-A3-07] Merchant360 transactions count joins a non-unique `gateway_settings`
- **Category:** Perf · **Severity:** P1 · **Location:** `admin_merchant360/lists.rs:331`
- **Fix:** count on `payment_attempts pa` (every filter is on `pa`). **Applied.**

### [R1-A3-11] AML `subject_type::text = 'MERCHANT'` defeats `(subject_type, subject_id)`
- **Category:** Perf · **Severity:** P2 · **Location:** `admin_commerce/merchants.rs:580`, `admin_merchant360/merchant_exports.rs:356`
- **Fix:** compare to the enum literal. **Applied.**

### Deferred to later rounds (with owners)
- **R2:** worker idle tax (A4); platform-settings/template caches; operator-case churn.
- **R4:** `payment_attempts` index pruning / HOT restoration; `LOAD_ATTEMPT` RETURNING; single-use-link 23505 → 4xx.
- **R6:** report engine + XLSX execution at scale; portal response JSON allocation.
- **R8:** dead transactions module; wallet/GL totals window; batched projection counts; synthetic seeder `wallet_id` gap (the scale DB has `wallet_id IS NULL` for all 521k attempts).

## Round 0 discovery retained for later rounds
- Single-use link 64-way race: 36 × HTTP 500 (`payment_attempts_link_id_idempotency_key_key`, sqlstate 23505) while slot integrity holds (1 allowed, 27 blocked, 1 slot). Owner: R4 (guard/link surgery).
- `pgctl plan` on this 16T/31GiB host selects `(4096 MiB, 4 CPU, Compact)` → `core_workers=4`, `edge_workers=2`, `core_db_pool_max=40`. Owner: R7.
- `synthetic_seed` 500k OOM and namespacing/collision defects. Owner: R8.
- `pg-bench --route-health override` is invisible to `CHECKOUT_METADATA_CACHE` for up to 2 s. Owner: R2/R7.
