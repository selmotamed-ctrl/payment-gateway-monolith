# WP-05 — Product fix: AML case detail (`ref_type`) and case-ref search

**Goal:** fix the Case B detail 500 and the 0-row case-reference search with Rust tests, so Case B
B1/B4 and the reviewer verifiers can show/compare the confidential detail fields honestly.

**Requirements / coverage:** R3, R6; C-33, C-52, C-58; owner Gate A mandatory correction “AML case
detail returns 500 (`ref_type` missing `::text`); case-ref search returns 0 for `AML-00021565`”.
**Depends on:** nothing for source; deploy together with WP-06, WP-07 and WP-08 in the local update.

**Read first:** `backend-rs/bins/core-rs/src/routes/admin_aml.rs:1180-1230,893-960`;
`admin_aml/list.rs`; `admin_aml/view.rs:61-74,575-620`; `admin_aml/tests.rs`;
`backend-rs/crates/pg-db/src/list_query.rs:607-690,1120-1170`.

**Test database bootstrap (shared by WP-05/WP-14/WP-16; no hardcoded cluster assumption):**
Run `bash design/16-uat-redesign/build/gates/test-env.sh setup` once; it starts a throwaway PostgreSQL
18 cluster under `/tmp/opencode/uat-test-env/pg` on a free loopback port with `initdb -A trust`
(no password on argv), creates databases `uat_test`, `uat_audit_test`, `uat_log_test`, starts a
private Redis on a free loopback port, applies `migrate deploy`, `migrate audit deploy`, `migrate log deploy`, and writes
`/tmp/opencode/uat-test-env/env.sh` exporting:
`DATABASE_URL=postgresql://postgres@127.0.0.1:<port>/uat_test`,
`PG_TEST_DATABASE_URL=$DATABASE_URL`,
`AUDIT_DATABASE_URL=postgresql://postgres@127.0.0.1:<port>/uat_audit_test`,
`LOG_DATABASE_URL=postgresql://postgres@127.0.0.1:<port>/uat_log_test`,
`STORAGE_TEST_REDIS_URL=redis://127.0.0.1:<redis_port>`,
`REQUIRE_DB_TESTS=1`, `SCHEMA_GATE_DB_TESTS=1`, `EXECUTION_PLANE=LIVE`.
If PostgreSQL 18 binaries (`/usr/lib/postgresql/18/bin/{initdb,pg_ctl,createdb,psql}`) or
`redis-server` are missing, the helper exits non-zero with `[INPUT_REQUIRED] test PostgreSQL 18 /
Redis unavailable`, and the package stops and records that in `questions.md`; it never silently
skips the DB tests. Run `source /tmp/opencode/uat-test-env/env.sh` before DB-gated commands.

**Change:**
1. `backend-rs/bins/core-rs/src/routes/admin_aml.rs:1204`: change the SQL to
   `SELECT id, ref_type::text AS ref_type, ref_id, description FROM journal_entries WHERE id = $1`
   and keep decoding `get::<String>(&row, "ref_type")`. Add test
   `aml_case_detail_reads_hold_journal_entry_ref_type` in `admin_aml/tests.rs`: insert a case
   whose `hold_journal_entry_id` points to a real `journal_entries` row with a `JournalRefType`
   enum value (for example `ADJUSTMENT`), call the detail handler, assert HTTP 200 and
   `case.holdJournalEntry.refType` equals that enum as text. Add a strict DB gate in the test
   helper: when `REQUIRE_DB_TESTS=1`, missing/unreachable DB is a test failure, not an early
   return; when `REQUIRE_DB_TESTS` is unset, the test returns early as before.
2. Case-reference search: `view::case_ref(id)` = `AML-` + last 8 uppercase hex chars of the UUID
   simple form (`AML-00021565` for `10be6c18-d37b-747e-8889-000000021565`).
   In `backend-rs/bins/core-rs/src/routes/admin_aml/list.rs` add:
   ```rust
   /// Splits a raw `search` value for the AML cases list.
   /// - `None` when trimmed input is empty.
   /// - `Some((None, Some(suffix)))` when trimmed input matches `^AML-[0-9A-Fa-f]{8}$`;
   ///   `suffix` is the 8 hex chars lowercased.
   /// - `Some((Some(raw.to_owned()), None))` otherwise (the residual search is passed through unchanged).
   pub(super) fn split_case_ref_search(raw: &str) -> Option<(Option<String>, Option<String>)> { ... }

   /// Append `AND right(replace(c.id::text, '-', ''), 8) = lower($n::text)` and push the suffix bind.
   pub(super) fn push_case_ref_condition(built: &mut BuiltListQuery, suffix: &str) {
       built.binds.push(pg_db::list_query::SqlBind::Text(suffix.to_owned()));
       let placeholder = built.binds.len();
       let clause = format!("right(replace(c.id::text, '-', ''), 8) = lower(${placeholder}::text)");
       if built.where_sql.is_empty() {
           built.where_sql = format!("WHERE {clause}");
       } else {
           built.where_sql = format!("{} AND ({clause})", built.where_sql);
       }
   }
   ```
   In `admin_aml.rs` `cases_page` (the function at `admin_aml.rs:893-960`) clone the query map
   (`let mut query = query.clone();`), inspect `query.get("search")`:
   - `Some((None, Some(suffix)))`: remove `search` from the cloned map (so `build_list_query` does
     not add an `ILIKE %AML-…%` that matches no column) and call `push_case_ref_condition(&mut built, &suffix)` after `list::build`.
   - `Some((Some(residual), None))`: leave `search` unchanged (normal text search behavior).
   - `None`: remove `search`.
   Because `BuiltListQuery.binds` is appended before `select_sql`/`count_sql`/`bind_rows` and those
   methods place `LIMIT/OFFSET` at `binds.len()+1/+2`, the suffix consumes the next placeholder
   number and LIMIT/OFFSET stay correct. No change to `pg-db` is needed or allowed.
   Add unit test `case_ref_search_filters_by_uuid_suffix` in `admin_aml/list.rs`: build with
   `search=AML-00021565` → `split_case_ref_search` returns `Some((None, Some("00021565")))`, built
   `where_sql` contains `replace(c.id::text`, last bind is `SqlBind::Text("00021565")`, no
   `ILIKE` search clause remains, `select_sql` LIMIT placeholder is `binds.len()+1`; mixed case
   `AML-0002ABcd` lowers to `0002abcd`; `search=ordinary` keeps the `ILIKE` search and adds no
   suffix bind; `search=AML-FFFFFFFF` yields suffix `ffffffff`; empty search gives `None`.
   Add a DB-gated test in `admin_aml/tests.rs` `aml_case_search_by_case_ref_returns_the_case`
   (with the same strict `REQUIRE_DB_TESTS=1` gate): seed a case with known UUID ending
   `00021565`, call `GET /internal/admin/aml/cases?search=AML-00021565&page=1&pageSize=10`, expect
   200, `total == 1`, `cases[0].caseRef == "AML-00021565"`; `search=AML-FFFFFFFF` → total 0;
   unfiltered list still contains it.
3. No frontend change is required: the existing AML Cases search box already sends `search`; the
   Review button error disappears once the detail route works. Do not change the page labels or
   the confidential gate.

**Must NOT touch:** confirmation logic in `admin_aml.rs:334-363`, `admin-edge` AML guard,
`operator_cases` hiding, schema/migrations, merchant payment queries, any response fields other
than fixing the decode, `build/**`.

**Gate commands / expected output:**
```bash
cd /home/salem/payment-gateway-monolith
bash design/16-uat-redesign/build/gates/test-env.sh setup
source /tmp/opencode/uat-test-env/env.sh
cd backend-rs
cargo fmt --all --check
cargo clippy -p core-rs --all-targets -- -D warnings
cargo test -p core-rs --lib admin_aml::tests::aml_case_detail_reads_hold_journal_entry_ref_type --nocapture   # 1 passed
cargo test -p core-rs --lib admin_aml::tests::aml_case_search_by_case_ref_returns_the_case --nocapture        # 1 passed
cargo test -p core-rs --lib admin_aml::list::tests::case_ref_search_filters_by_uuid_suffix --nocapture        # 1 passed
# Run the named tests above now; live check after deploy: curl with a reviewer session returns 200 / search total 1.
# Full gate-05-product-fixes.sh passes only after WP-08 deploys WP-05..WP-08 together (the script also checks WP-06/07/08).
```
Live after deploy (by operator): `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565`
with a valid reviewer session returns 200; `GET ...?search=AML-00021565` total 1;
`gates/gate-04` `case-b-reviewer-list`/`case-b-reviewer-detail` PASS.
**Browser steps:** Admin portal → Governance → AML Cases → search `AML-00021565` → one row →
Review opens drawer with Case context, Investigation context, Confidential evidence, Propose
resolution; no 500.
**Evidence:** test outputs + live curl status (redact token) + browser screenshot/DOM note in tracker.
**Stop and ask:** if the hold journal entry column is nullable or different enum name; if the test
PostgreSQL 18/Redis bootstrap is unavailable. Never weaken the test gate or paste credentials.
