# WP-14 — R8 cleanup: backend migration-parity artifacts removed; Rust replacements added

**Goal:** remove TypeScript-to-Rust migration-parity artifacts from `backend-rs`/scripts/design
per the owner R8 boundary, rename the six `*_parity.rs` tests and planner fixture to Rust-owned
contracts, and add the missing Rust replacement tests first. Keep real money/backup/storage
parity, frozen golden fixtures (`backend-rs/tests/golden-vectors/**` + `MANIFEST.sha256`), and
historical append-only TRACKER entries byte-identical.

**Requirements / coverage:** R8; C-64; owner Gate A “R8 boundary”. **Depends on:** nothing for
replacement tests; run deletions after replacements pass. **Do not start before WP-05..WP-08 and WP-17
product fixes are committed** (same crates). Test DB bootstrap is shared: run
`bash design/16-uat-redesign/build/gates/test-env.sh setup` and `source /tmp/opencode/uat-test-env/env.sh`
(see WP-05); never hardcode a cluster port or password.

**Read first:** `backend-rs/PARITY.md`; `backend-rs/DEVIATIONS.md` (skim operational facts before
delete); `backend-rs/crates/pg-http/src/policy.rs`;
`backend-rs/bins/core-rs/tests/inventory_parity.rs`;
`backend-rs/crates/pg-deploy-plan/tests/planner_parity.rs`;
`backend-rs/crates/pg-upstream/src/lib.rs`; `backend-rs/tools/live/README.md`;
`backend-rs/tools/live/{collection.ts,run.ts,lib/http-client.ts,lib/scratch-db.ts,lib/binaries.ts,lib/redact.ts}`;
`backend-rs/tests/parity-fixtures/planner/{example.env,example.plan.json}`.

**Step A — add/replace tests BEFORE deleting (each must pass on today’s product code):**
1. **DB-backed SERVER_PDF 501 handler tests (scratch PostgreSQL; no product-logic edit needed).**
   Both catalog execute handlers perform real database reads before their inline
   `renderMode == "SERVER_PDF"` check (`admin_report_engine/writes.rs` `catalog_execute`;
   `merchant/report_writes.rs` `catalog_execute_inner`), so these tests MUST be DB-backed and
   exercise the real handlers; there is no DB-free handler helper and no standalone render-mode
   guard (do not add a product-logic guard). `gates/test-env.sh setup` provisions the migrated
   scratch PostgreSQL and gate-12 exports `DATABASE_URL`/`PG_TEST_DATABASE_URL`/`REQUIRE_DB_TESTS=1`.
   - **Admin:** add `admin_server_pdf_render_mode_returns_501_server_pdf_not_configured` in
     `backend-rs/bins/core-rs/src/routes/admin_report_engine/tests.rs` (not the pure `writes.rs`
     test module). Update that file’s `state_or_skip()` so `REQUIRE_DB_TESTS=1` panics with the
     unavailable URL/error on any connect failure (only `REQUIRE_DB_TESTS` unset/unreachable prints
     `SKIP:` and returns `None`). In the test: insert a user with role `COMPLIANCE` and authority
     `report:review` (`insert_user`), insert a published/latest compatible report with
     `insert_report(&state, user, unique_code, 1, "PUBLISHED", true, "1.0.0", &["COMPLIANCE"], "BACKOFFICE_INTERNAL")`
     (existing fixture: `spec_schema_version` is `"1.0"`, descriptor is compatible), then build a
     REAL POST request: `test::TestRequest::default().method(Method::POST).uri(&format!("/internal/admin/report-engine/catalog/{code}/execute")).header("content-type", "application/json").payload(r#"{"renderMode":"SERVER_PDF"}"#).to_http_parts()`,
     call `writes::catalog_execute(&state, &request, Some(&principal), payload).await` directly, read
     the response with `test::read_body`, and assert HTTP `501`, JSON body `code ==
     "SERVER_PDF_NOT_CONFIGURED"`, and that no `report_execution_audit` row was inserted for that
     report/code (count 0 / unchanged before-vs-after). Clean up via `delete_report`/`delete_user`.
   - **Merchant:** add `merchant_server_pdf_render_mode_returns_501_server_pdf_not_configured` in
     the existing `#[cfg(test)] mod db_tests` of `backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs`.
     Update that module’s `state_or_skip()` with the same strict `REQUIRE_DB_TESTS=1` panic-on-failure
     rule. In the test: use `insert_user(&state)` and `insert_merchant(&state)`; insert a
     `merchant_report_specs` row for that merchant with random id, unique code, version 1,
     category `MERCHANT_SETTLEMENT`, status `PUBLISHED`, `is_latest_published=true`,
     `supported_locales ARRAY['en']`, `default_locale='en'`, `spec_sha256=repeat('a',64)`,
     `verification_report_json='{\"valid\":true}'::jsonb`, `created_by_user_id=user`,
     `published_by_user_id=user`, `published_at=now()`, `engine_version='1.0.0'`,
     `spec_schema_version='1.0'`, `authoring_transcript_version='1.1'`, and `spec_json` = a valid
     merchant-facing spec **without `required_assets`** (build it from the existing `asset_spec(code)`
     helper with the `required_assets` key removed; it must keep `MERCHANT_FACING`, the
     `merchantId` input, the `wallets` dataset with the merchant/date predicates, and a section).
     Build a POST request to `/internal/merchant/report-engine/catalog/{code}/execute` with JSON
     body `{"renderMode":"SERVER_PDF"}` using the existing `post_request` helper, and a
     `MERCHANT_ADMIN` principal bound to the merchant with authority `report_engine:run`
     (`principal(user, merchant, "MERCHANT_ADMIN", &["report_engine:run"])`). Call
     `catalog_execute_inner(&state, &request, Some(&principal), payload).await` and unwrap with
     `respond(...)`. Assert status `501`, JSON `code == "SERVER_PDF_NOT_CONFIGURED"`, and no
     `merchant_report_execution_audit` row for that merchant/code. Delete the inserted
     `merchant_report_specs` row/user/merchant and restore any env. Both tests are non-ignored and
     run with `REQUIRE_DB_TESTS=1` against the migrated scratch DB (gate-12 provisions it); neither
     may early-return/skip.
2. `backend-rs/crates/pg-workers/tests/outbox_read_model_pg.rs` (new; strict DB gate: define a
   **file-local** async `test_pool()` inside this new test file — there is no shared pg-workers
   test-pool module; read `PG_TEST_DATABASE_URL` then `DATABASE_URL`, connect with a 3 s timeout,
   panic when `REQUIRE_DB_TESTS=1` and either URL is unset or connect/probe fails, printing the
   URL/error; only when `REQUIRE_DB_TESTS` is unset and unreachable print `SKIP:` and return
   `None`; every test starts `let Some(pool) = test_pool().await else { return; };`):
   `relay_transaction_updates_merchant_and_route_read_models` — use that local pool helper;
   pick fresh random UUIDs for the fixture `merchant_id` and `route_id`, a
   fixed far-future date (e.g. `2099-01-15`) and currency `LYD`; begin one transaction
   (`let mut tx = pool.begin().await?`). Apply the first `AttemptReadModelDeltas` via
   `pg_workers::outbox::apply_attempt_read_model_deltas(&mut *tx, &deltas)` with one merchant
   delta (`attempt_count: 1`, `success_count: 0`, `failure_count: 0`, `gross_amount: 125.0000`,
   `net_amount: 121.2500`, `success_amount: 0`, `success_net_amount: 0`) and one route delta
   (`attempt_count: 1`, `success_count: 0`, `volume_amount: 125.0000`). Query the inserted rows
   with SQL and assert exact values: `SELECT attempt_count, success_count, failure_count,
   gross_amount::text, net_amount::text, success_amount::text, success_net_amount::text FROM
   rm_merchant_daily_stats WHERE merchant_id = $1 AND day = $2 AND currency = 'LYD'` →
   `1, 0, 0, "125.0000", "121.2500", "0.0000", "0.0000"`, and `SELECT attempt_count, success_count,
   volume_amount::text FROM rm_route_daily_volumes WHERE route_id = $1 AND day = $2 AND
   currency = 'LYD'` → `1, 0, "125.0000"`. Apply a second delta with `attempt_count: 0`,
   `success_count: 1`, `failure_count: 0`, `gross_amount: 0`, `net_amount: 0`,
   `success_amount: 125.0000`, `success_net_amount: 121.2500` for the merchant and
   `attempt_count: 0`, `success_count: 1`, `volume_amount: 0` for the route; re-query and assert
   accumulated values (merchant `attempt_count=1, success_count=1, failure_count=0,
   gross_amount="125.0000", net_amount="121.2500", success_amount="125.0000",
   success_net_amount="121.2500"`; route `attempt_count=1, success_count=1,
   volume_amount="125.0000"`) and assert both re-query row counts covering those exact values
   equal `1`. Then `tx.rollback().await?`; run two scoped `SELECT count(*)` queries for the
   fixture merchant/route ids + day + currency and assert both counts are `0` (the rollback left
   no rows). Use the file-local `test_pool()` helper defined above (there is no shared pg-workers
   test helper) and never touch append-only ledger tables. Print
   exactly this single line only AFTER every assertion above passed (never at test start, never
   on failure):
   `OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2`
3. `backend-rs/bins/core-rs/tests/route_contract.rs` (replaces `inventory_parity.rs`):
   - `mounted_routes_are_unique_and_match_the_route_policy`: load `routes-policy.json` (via the
     existing policy loader in `core_rs::routes`), assert every mounted route has exactly one
     policy entry with same method/path/channel/authn, no duplicate policy keys, no policy entry
     absent from mounted routes except documented non-HTTP control entries if `core-rs routes
     check` accepts them (use the same validation function as `core-rs routes check` /
     `pg_http::RoutePolicy`, not a reimplementation).
   - `every_route_has_a_non_empty_source_reference`: rename
     `every_route_has_a_ts_origin...` in `routes/admin_extras/tests.rs` keeping assertion
     `!ts_origin.trim().is_empty()` (field stays internal provenance; do not churn entries).
4. Planner: move `backend-rs/tests/parity-fixtures/planner/example.env` and
   `example.plan.json` to `backend-rs/crates/pg-deploy-plan/tests/fixtures/expected_plan/{example.env,example.plan.json}`;
   in the JSON replace top-level `"generator": "deploy/lib/hostPlanner.ts planHosts"` with
   `"generator": "pg-deploy-plan expected_plan fixture (Rust-owned)"` and keep every host/role/
   service/port/backup assertion field identical; rewrite `planner_parity.rs` as
   `planner_expected_plan.rs` with tests
   `imported_example_env_projects_the_expected_services`,
   `plan_matches_the_expected_hosts_and_ports`, `backup_targets_match_the_expected_plan`
   (same assertions; strip TS/parity wording from doc comments; update fixture paths).
5. Rename the other five files + offending test fn names (keep all assertions):
   - `crates/pg-guard/tests/resolver_parity.rs` → `resolver_contract.rs` (test fn already has no
     `parity`; keep).
   - `crates/pg-report-engine/tests/spec_hash_parity.rs` → `spec_hash_contract.rs`; rename
     `ts_golden_spec_hash_matches_released_vector` → `golden_spec_hash_matches_released_vector`.
   - `crates/pg-spec-importer/tests/schema_parity.rs` → `schema_issue_contract.rs`; rename
     `every_zod_issue_matches_the_rust_decoder` → `every_known_issue_matches_the_decoder`.
   - `crates/pg-spec-importer/tests/transcript_parity.rs` → `transcript_golden.rs`; rename
     `every_rail_kind_reproduces_the_typescript_markdown` →
     `every_rail_kind_reproduces_the_committed_markdown`,
     `the_response_body_is_byte_identical_to_the_typescript_json` →
     `the_response_body_is_byte_identical_to_the_committed_json`,
     `the_generated_at_stamp_is_the_typescript_iso_format` →
     `the_generated_at_stamp_uses_the_committed_iso_format`; update fixture path references only if
     a filename changes (keep fixtures).
**Step B — delete/remove parity artifacts:**
- Delete `backend-rs/PARITY.md`, `backend-rs/DEVIATIONS.md`, `backend-rs/IMPLEMENTATION_TRACKER.md`,
  `backend-rs/tests/parity/`, `backend-rs/tests/parity-fixtures/` (all non-planner fixtures too),
  `backend-rs/crates/pg-upstream/src/shadow.rs` plus `pub mod shadow;` and `pub use shadow::{...}`
  in `crates/pg-upstream/src/lib.rs` (update any tests in shadow.rs are deleted with it; no edge
  imports).
- Delete `backend-rs/bins/pgctl/src/cutover.rs`, `commands_cutover.rs`, `cutover/`; remove
  `mod commands_cutover; mod cutover;` in `main.rs`, `Cutover` variant in `cli.rs`, dispatch arm in
  `commands.rs`, and any CLI help text; remove `scripts/dev-cutover-to-rust.sh`,
  `docs/runbooks/dev-cutover-to-rust.md`. Do **not** delete `design/14-rust-port/**` here — WP-15
  deletes it together with the README/source-map/parts update (deleting it at WP-14 would make
  `project-design/check.ts` fail while parts still list the paths). Do not delete
  `design/16-uat-redesign/**`.
- `backend-rs/tools/live/**`: complete rename of parity ledger/coverage fields and env/error/DB
  names to `LIVE_*`/`smoke_*` across all files (do not rely on external notes): rename every
  `PARITY_*` identifier/string in `collection.ts`, `run.ts`, `lib/http-client.ts`,
  `lib/scratch-db.ts`, `lib/binaries.ts`, `lib/redact.ts`; remove the parity ledger/coverage fields
  from `collection.ts`/`run.ts`; remove references to `tests/parity-fixtures` (if `run.ts` reads
  fixtures from there, point at the relocated planner fixture or delete that path); update
  `tools/live/README.md` (remove the missing `tools/parity` line) and `tools/live/evidence.test.ts`
  env names. Keep runner behavior.
- Active source comments/READMEs referencing `DEVIATIONS.md`/`PARITY.md`/`DEV-###`: run
  `grep -RInE 'DEVIATIONS\.md|backend-rs/PARITY\.md|PARITY\.md|DEV-[0-9]{3}|design/14-rust-port|IMPLEMENTATION_TRACKER\.md' backend-rs --exclude-dir=target --exclude-dir=reports --exclude-dir=golden-vectors --exclude-dir=parity-fixtures --exclude-dir=cutover --exclude=blueprint.md --exclude=inventory_parity.rs --exclude=planner_parity.rs --exclude=resolver_parity.rs --exclude=spec_hash_parity.rs --exclude=schema_parity.rs --exclude=transcript_parity.rs --exclude=shadow.rs --exclude=commands_cutover.rs --exclude=cutover.rs`
  and replace each with standalone wording (`historical design note retained in code comment` or
  remove the ID) without changing product behavior; update crate READMEs/Cargo.toml/deny.toml
  references. This includes `backend-rs/crates/pg-upstream/src/shadow.rs` (deleted),
  `backend-rs/crates/pg-compliance/src/baseline.rs:11` and `backend-rs/README.md`. Generated
  `backend-rs/bins/*/blueprint.md` files are produced by `scripts/project-design/build.ts` from
  `project-design/parts/**`; do **not** hand-edit them — WP-15 updates the parts and regenerates
  all 11 generated `blueprint.md` files (`scripts/project-design/build.ts` `blueprintGroups`:
  the 7 `backend-rs/bins/{core-rs,admin-edge,merchant-edge,checkout-edge,fake-rails-rs,pgctl,backup-daemon-rs}/blueprint.md`
  plus `admin-front/blueprint.md`, `merchant-front/blueprint.md`, `checkout-front/blueprint.md`,
  `fake-rails-front/blueprint.md`).
  Do NOT edit `project-design/**`, `design/**`, frozen golden files or TRACKER history in this
  package (WP-15).
- Keep `ImplKind::{Ts,Both}` config parsing and `ts_origin`/`tsOrigin` route provenance metadata
  (active compatibility/provenance; frozen route-inventory fixtures and MANIFEST stay byte-identical
  — documented boundary in `build/plan.md` §7). Do not touch `backend-rs/tests/golden-vectors/**`.
**Must NOT touch:** money/backup/storage parity code/tests (ledger shard `Parity`, backup
`balance_parity`/`verify_manifest_parity`, object-storage manifest, Companion simulator parity),
golden vectors/MANIFEST, migrations, product logic beyond comments (the SERVER_PDF tests exercise
the existing handlers without changing them), `build/**`.
**Gate commands / expected:**
```bash
cd /home/salem/payment-gateway-monolith
bash design/16-uat-redesign/build/gates/test-env.sh setup
source /tmp/opencode/uat-test-env/env.sh
cd backend-rs
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
REQUIRE_DB_TESTS=1 cargo test -p core-rs --lib admin_server_pdf_render_mode_returns_501_server_pdf_not_configured
REQUIRE_DB_TESTS=1 cargo test -p core-rs --lib merchant_server_pdf_render_mode_returns_501_server_pdf_not_configured
REQUIRE_DB_TESTS=1 cargo test -p pg-workers --test outbox_read_model_pg -- --nocapture   # prints OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2
cargo test -p core-rs --test route_contract
cargo test -p pg-deploy-plan --test planner_expected_plan
cargo test -p pg-guard --test resolver_contract
cargo test -p pg-report-engine --test spec_hash_contract
cargo test -p pg-spec-importer --test schema_issue_contract --test transcript_golden
cd /home/salem/payment-gateway-monolith
bash design/16-uat-redesign/build/gates/gate-12-r8-replacements.sh   # PASS (uses sourced test env; provisions scratch PG if needed)
```
Expected: all renamed/replacement tests pass (non-ignored where gate-12 runs them; SERVER_PDF and
outbox tests are real DB-backed handler/projection tests against the scratch PostgreSQL, and
`REQUIRE_DB_TESTS=1` makes an unreachable DB fail the helper instead of skipping), no parity
paths remain in code; gate-06 final pass is in WP-15 after `design/14-rust-port/**` is deleted,
project-design parts and generated blueprints are updated, and the generator checks pass.
**Browser steps:** none. **Evidence:** gate-12 output, all test outputs, `git diff --stat` summary,
list of deleted paths.
**Stop and ask:** any product test fails after rename (restore assertion, not file); a frozen
MANIFEST check fails (you touched a frozen file — revert it); a comment sweep reveals an
operational fact only in `DEVIATIONS.md` (copy the fact into the code comment/product doc before
deleting, record in tracker), otherwise record questions in `questions.md`.
