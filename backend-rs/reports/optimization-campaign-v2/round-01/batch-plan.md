# Round 1 — Batch Plan

**Theme:** 500k-row Admin, Merchant, Search & Report surgery.
**Build:** thin LTO (`CARGO_PROFILE_RELEASE_LTO=thin`, `CODEGEN_UNITS=16`, `RUSTFLAGS=-C target-cpu=native`), scoped to `core-rs` (the only changed crate/binary; `pg-db` is embedded in it).

## Objective-to-change map

| Target | Change | Files |
| :--- | :--- | :--- |
| `admin.transactions` page 1,863 → ≤25 ms | `(created_at DESC, id DESC)` btree; join-free + concurrent COUNT on the **live** handler | migration `20261207120000_v2_r1_created_keyset_index`; `admin_operations/attempts.rs` |
| `admin.transactions` deep page 298 ms | same index removes the 521k-row fetch; OFFSET still walks entries | same |
| `admin.search.global` 473 → ≤90 ms (branch split; index-only 20k window for 2-char terms; 3+ trigram) | recent-5k fast path with exact full fallback for terms < 3 chars | `routes/search/providers.rs` |
| `merchant.payments` 104 → ≤12 ms | uuid scope columns (no `::text`) + validated uuid binds | `merchant/commerce.rs`, `pg-db/list_query.rs` |
| `admin.stats.overview` 40.6 → ≤30 ms | derive `grossVolume`/`grossVolumeAttempts` from the existing per-status/currency aggregate; delete the second period scan | `admin_system/dashboard.rs` |
| filtered transactions/approvals/merchant payments | enum bind casts (`$n::"AttemptStatus"`) with textual sort keys preserved | `pg-db/list_query.rs`, `admin_operations/{attempts,approvals}.rs`, `admin_merchant360/lists.rs`, `merchant/commerce.rs` |
| cursor `total` correctness | `base_where_sql`/`base_bind_count` exclude the keyset predicate | `pg-db/list_query.rs` |
| `/merchant/options/rails` full history scan | `rails` EXISTS probe + `(merchant_id, rail_id)` index | `merchant/commerce.rs`, migration `20261207121000_v2_r1_merchant_read_indexes` |
| merchant360 transactions count | join-free count | `admin_merchant360/lists.rs` |
| merchant-360 adjustments scope | `adjustments(source_attempt_id)` index | migration `20261207121000` |
| AML merchant filter | enum literal instead of `::text` | `admin_commerce/merchants.rs`, `admin_merchant360/merchant_exports.rs` |
| uuid filter robustness | malformed uuid → `400 INVALID_FILTER` rather than `22P02` → 500 | `pg-db/list_query.rs` |

## Migrations

Two `-- pgw:no-transaction` migrations, all indexes `CONCURRENTLY`, `lock_timeout=5s`, `DROP … IF EXISTS` before `CREATE` to repair an INVALID build:

1. `20261207120000_v2_r1_created_keyset_index` — `payment_attempts_search_recency_cov_idx (created_at DESC, id DESC) INCLUDE (5 search columns, merchant_id)`; a single covering index replaces the earlier plain build (RADV-03).
2. `20261207121000_v2_r1_merchant_read_indexes` — `payment_attempts (merchant_id, rail_id)`; `adjustments (source_attempt_id)`.
3. `20261207122000_v2_r1_search_recency_indexes` — ordered-scan indexes for approvals, adjustments, operator cases and AML cases.

All key sets are immutable; the covering index INCLUDE columns are patched once on finalize (status/amount updates do not touch it), so no HOT blocker is added. RESET lock_timeout at the end keeps the migration session clean (RADV-08). `db/migrations.sha256` is updated; `db/schema-snapshot.sql` was refreshed in UTC (it also picked up pre-existing Campaign-1 drift: `outbox_events_pending_active_idx`, `regulatory_reports_attempt_subject_idx`, the dropped `payment_attempts_merchant_id_created_at_idx`, AML index reordering and the trigram `WITH (gin_pending_list_limit=16384)`). `migrate_pg.rs` 68 → 70 and the root migrations contract pins the new last migration.

## Tests / gates planned

- `cargo test -p pg-db --lib list_query` (uuid cast/validation, enum cast, cursor base total).
- `cargo test -p core-rs --lib routes::merchant::db_tests` (scope / keyset / CSV / wallet).
- `cargo test -p core-rs --lib routes::admin_merchant360::db_tests` (transactions filters + redaction).
- `cargo test -p core-rs --lib routes::admin_operations` (approvals/transactions handlers).
- `cargo test -p core-rs --test migrate_pg` (70 migrations, fresh install).
- `core-rs migrate lint` (70/0 failing), `schema snapshot --check`, `schema codegen --check`, `schema check-sql-objects --strict`.
- W1/W3, W2, W4, W5, W6-v2 and W8 reruns against the thin build; W9 deferred to R5/R10 (R1 changes no schema semantics beyond indexes).
- Adversarial diff review (R-ADV) before compiling; every P0/P1 fixed.

## Out of scope (documented, later rounds)

- `payment_attempts` index pruning / HOT restoration — R4 (needs the guard/link changes and a full index scan audit).
- Worker idle tax — R2.
- Report engine / XLSX 500k runs — R6 (the R1 W6 script now seeds a `scale-payments-kpi` report fixture so R6/R10 can measure it).
- Wallet/GL statement totals window and streaming CSV — R8.
- Deleting the unmounted `admin_commerce/transactions.rs` duplicate — R8.
