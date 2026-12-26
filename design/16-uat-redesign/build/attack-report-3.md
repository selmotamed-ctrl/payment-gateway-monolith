# Attack report 3 — Phase 3 UAT redesign build plan

**Reviewer role:** fresh adversarial reviewer (round 3). **Date:** 2026-12-23. **Scope:** read only
`design/16-uat-redesign/build/**` and repository source; did not read any other `design/16-uat-redesign/**` file.
No files were modified except this report. No secret, password, token or key value is reproduced below.

**Verdict: NOT ready for Gate B.** Round-2 fixes are largely present and verified, but **2 blockers and 6 majors remain**, plus 5 material minors.

---

## 1. Round-2 fixes verified (not re-reported)

I re-checked the attack-report-2 remediation map against the plan and source. The following are real and closed:

- **BL-01 fixed:** canonical Case B `merchantName` is the live Arabic `trade_name` `زينب الغرياني للمواد الغذائية - مصراتة` across `data/verifiers.md`, `data/expected-states.md`, `screens/04`, `screens/05`, `screens/10`, WP-02/WP-04/WP-10; source `admin_aml/view.rs:238-263` resolves `merchant.trade_name` (`AttemptSubject.merchant_trade_name` fallback) and exposes it as `merchantName`. The English legal name is secondary only.
- **BL-02 fixed in plan (residual majors below):** `WP-17` now directs (1) explicit `status::text`/`env::text`/`fee_bearer::text`/`settlement_target::text`/`provider_source::text`/`provider_environment::text` casts in `admin_operations/attempts.rs` detail plus alias reads, (2) `attempt_groups.success_count` increment-once in `PgSlotStore::commit_on` with an `ATTEMPT_GROUP_ALREADY_SUCCEEDED` failure on a second success, and (3) a real `linkId` filter in the mounted `/transactions` list. The target source still has blank enum projections, zero success counter updates, and no `linkId` filter, so the plan addresses the right code.
- **BL-03/BL-04 fixed (residual compile detail below):** `WP-03` now uses existing `Credential{id,path}`/`Credential::new(id,"pg-uat-studio",file)` (`systemd.rs:55-70`), `credentials_for_config` delegation (`pg-deploy-plan/src/lib.rs:123-133` -> `systemd::credentials_for` at `systemd.rs:78+`), `RemoteRunner::upload(path, 0o400, bytes)` (`ssh/mod.rs:460-482`, installs root-owned via sudo and verifies SHA-256), inline non-secret unit env (no `EnvironmentFile`/`config.env`/`pgctl local up`), and stage 13d/13e ordering. The supporting primitives exist: `stdin_env_block`/`STDIN_ENV_PRELUDE` (`db_urls.rs:531-546`), `migration_env` (`db_urls.rs:411-416`), `run_privileged_with_stdin`, `sync_user_access_roles`/`upsert_user` (`cli/admin.rs:735,813`). `deploy/deploy.local.env` has `DEV_PASSWORD` so the per-key fallback rule works without a new operator secret; no explicit `UAT_*_PASSWORD` values are present.
- **BL-05 fixed:** `merchant_exports.rs:235-237` returns `{ "summary": build_summary(...) }`; `approvals.rs:682-690` returns `byDomain` as `[{domain,count}]`; `data/verifiers.md:244,249`, `screens/07`, and WP-04 now use `summary.total` and array `byDomain`.
- **M-01 fixed:** `a13-backup-overview` reads the real fields `wal.archiveLagSeconds`, `wal.lagBytes`, `walArchiveHealthy` (source `admin_extras/backups.rs:356-408`); no `?? 0` fallback; gate-04 checks numeric WAL values and the exact two-line expected copy.
- **M-02 fixed:** accurate single-host limits copy is in `data/verifiers.md:203,222`, `screens/06`, `screens/10`, `data/areas.md`; gate-04 enforces the exact `NOT_VERIFIED` reason/fixHint.
- **M-03 fixed:** `gate-03-datalab-live.sh` boots an isolated live UAT process with credential env and `CREDENTIALS_DIRECTORY` unset, asserts `ok:false` with exact `UAT_DATA_LAB_PASSWORD` detail, and asserts a cached `409 PREFLIGHT_FAILED` run (lines 124–220).
- **M-04 fixed:** `gate-04-verifiers-live.sh` now runs live Case A Actions 1–7 (initiate, confirm timeout `UNKNOWN`, no-charge, Healthy baseline, Fake Rails approve via checklist, `format=json` return to `SUCCEEDED`, replay) and asserts attempt projection, `attemptGroup.successCount == 1`, and `/transactions?linkId` total 1 (lines ~350–536); fake-id probes remain negative probes.
- **M-05 fixed:** `gate-05-product-fixes.sh` checks both the 404 JSON error path and a real known-SUCCEEDED attempt via `?format=json` expecting HTTP 200 JSON without `Location`, plus named checkout-edge tests.
- **M-06 fixed:** `gate-09-browser-check.ts` asserts positive healthy live preflight (`Preflight passed — ready to run.`, exact phrase enables Run) and has a separate mocked failed-preflight test for the disabled presentation (lines 347–455).
- **M-07 fixed:** `gate-10-doit-evidence.sh` cross-checks `session-id` and ≥5 `uat_verification_logs` rows (`checkId`/`status`/`createdAt` within 2 s) against `UAT_STUDIO_SQLITE`, and documents the procedural attestation limit.
- **M-08 fixed:** `gate-08-content-check.ts` now performs normalized exact-copy conformance against authored screens/data for every action fact/fold/obstacle, recipe, area field/first action, verifier expected/failure table, terms and chrome table. I confirmed the authored files parse structurally: 7 Case A / 6 A13 / 5 Case B actions with 6 facts and 2 folds each; 18 area blocks; 8 recipe blocks; 47 EN/AR chrome rows with only `brand` and `languageSwitch` non-Arabic in AR; 184 terms; 8 A13 obstacle bullets; all 48 required serialized strings present in catalog-relevant sources.
- **M-09 fixed:** deterministic canonical lookup (`search=AML-00021565` with `pageSize=200` pagination fallback) is in WP-02, WP-04, and `data/verifiers.md`.
- **m-01..m-06 verified:** `area-a02` fields `effectiveHealthState`/`gatewayHealthState`/`byHealth`; `area-a03` wrapper; `find-case-b` four checks vs prepare/reset five; per-key explicit/fallback resolution with unresolved explicit ref erroring; dynamic `a13-limits` targets; outbox marker wording and gate-12 source scans; snapshot counts marked illustrative.

---

## 2. BLOCKERS

### BL-01 [A/C] `case-b-merchant-row` cannot perform its required cross-edge calls through the specified `ProductClient` / verifier API

- `data/verifiers.md:191` requires `case-b-merchant-row` to read merchant payments, then make:
  1. a `GET {admin}/api/v1/admin/aml/cases/<caseId>` **with the merchant token** (`401 AUTH_INVALID`), and
  2. a `GET {merchant}/api/v1/admin/aml/cases/<caseId>` **with the merchant token** (`404`).
- `WP-04:24-27` says verifier code calls full edge routes only through helpers that prepend fixed prefixes: `adminGet("/aml/cases")` -> `{admin}/api/v1/admin/aml/cases`, `merchantGet("/payments")` -> `{merchant}/api/v1/merchant/payments`, `checkoutGet("/pay/<key>")` -> `{checkout}/api/v1/pay/<key>`. `WP-04:59-68` defines `ctx` as read-only `ProductClient`s `(verifier, datalab, operator, caseBOwner)` and says verifier modules "only call the GET helpers on `ctx` (gate-11 enforces this)".
- `WP-02:34-52` defines `ProductClient` with `adminGet(path)`, `merchantGet(path, token?)`, `checkoutGet(path)`, `operatorGet(path)`, `publicGet(url, opts?)`, and raw `request(plane, method, path, {body, token, headers})`. It specifies no method returning the cached session token, no `adminGet(path, token?)` token override, no helper that sends a full `/api/v1/admin/...` path on the merchant base, and no rule for which identity token `request` uses by default or whether `request` re-prefixes `path`. `gate-04-verifiers-live.sh:249-251` live-requires `case-b-merchant-row` to report PASSED.
- Related API inconsistency: `WP-04:141` tells verifiers to fetch portal HTML through `ctx.clients.publicGet(url, opts)`, but `ctx.clients` is the client container `(verifier, datalab, operator, caseBOwner)`, while `publicGet` is defined as a `ProductClient` method (`WP-02:41-44`); no client or container method name is fixed for that call.

**Impact:** A literal Phase-4 implementation cannot express either cross-edge negative assertion for `case-b-merchant-row`; it must invent an unlisted helper/token accessor or fail gate-04. This also breaks the plan's claim (`questions.md` "no open design questions"; `plan.md` §9 "one prescribed path") and `plan.md` §5's promise that every verifier contract is exact.

**Question / fix required:** Define the exact read-only cross-edge client API (for example `adminGetWithToken(path, token)` / `merchantBaseGet(fullPath, token)` or a documented `request(plane, method, fullPath, {token})` with explicit prefix/token/identity semantics), state how the verifier obtains the merchant client's token (or let the helper take an identity), and fix the `ctx.clients.publicGet` call surface. Update WP-02, WP-04, and gate-11/gate-04 accordingly.

### BL-02 [A/C] WP-14's mandatory DB-free `SERVER_PDF` 501 tests cannot exercise the existing handler path without an unplanned product-code change, and its gate premise is false

- `WP-14:24-32` requires adding DB-free tests `admin_server_pdf_render_mode_returns_501_server_pdf_not_configured` and `merchant_server_pdf_render_mode_returns_501_server_pdf_not_configured` that call "the catalog execute handler/guard path with `renderMode: "SERVER_PDF"` (existing handler-test helper; if no DB-free helper exists, exercise the render-mode guard function directly)" and asserts HTTP 501 / `SERVER_PDF_NOT_CONFIGURED`; it says both "run without PostgreSQL (gate-12 has no DB for these filters)".
- Actual admin handler `catalog_execute` (`core-rs/src/routes/admin_report_engine/writes.rs:2639-2729`) parses the body, performs `sqlx::query(... report_definition_specs ... state.pools.main ...)` and decodes/authorizes/parses the report, and only then reaches the inline `if body.render_mode.as_deref() == Some("SERVER_PDF")` at `:2724`. The merchant handler (`merchant/report_writes.rs:4698-4925`) similarly performs `merchant_report_specs`/template/chrome DB reads before the inline `SERVER_PDF` check at `:4917`. There is no DB-free handler helper and no standalone render-mode guard function in either file; the admin test module (`writes.rs:3704+`) contains only pure helper tests, and merchant has pure tests (`report_writes.rs:5135+`) plus a `db_tests` module (`:5594+`) that requires PostgreSQL.
- `WP-14:132` explicitly forbids touching product logic beyond comments. `gate-12-r8-replacements.sh:61-75` actually provisions a scratch PostgreSQL instance with `gates/test-env.sh setup` when `DATABASE_URL` is unset and exports `DATABASE_URL`/`PG_TEST_DATABASE_URL`, then `:105-110` only runs the two named tests and checks `1 passed`; it does not verify a DB-free execution. Moving the check or extracting a guard would be a product-logic change not authorized by WP-14.

**Impact:** A truthful builder cannot satisfy WP-14 as written: either stop (contradiction) or write a test that asserts a string/nearby helper without exercising the real 501 handler path, which passes gate-12 without proof. The `gate-12 has no DB` premise is also contradicted by gate-12 itself.

**Question / fix required:** Either (a) authorize and specify a pure `reject_server_pdf(render_mode)` guard call (and its test) as an explicit WP-14 product edit, or (b) make both tests DB-backed against the scratch PostgreSQL gate-12 provides and update the WP-14 text/expected command accordingly (and then assert the real handler status 501/code, not just a marker). Also correct the "gate-12 has no DB" statement.

---

## 3. MAJORS

### MJ-01 [A/B] WP-17's "strict DB gate" tests are not strict and can pass with zero assertions when PostgreSQL is unreachable

- `WP-17:48-50` calls `attempt_detail_projects_enum_columns_as_text` "(strict DB gate as other admin DB tests)", and `WP-17:98-99` calls `transaction_list_filters_by_link_id` "(strict DB gate)"; the `adapters_db.rs` slot test at `WP-17:79-89` uses the existing `adapters_support::test_pool`.
- Actual admin helper `admin_operations/tests.rs:33-47` `state_or_skip()` returns `None` whenever `AppState::connect` fails, printing `SKIP`; tests such as `:168-172` return immediately (`let Some(state) = state_or_skip().await else { return; };`). No `REQUIRE_DB_TESTS` check exists. Actual flow adapter helper `pg-flow-engine/tests/adapters_support/mod.rs:23-46` `test_pool()` returns `None` on timeout/connect/probe failure without checking `REQUIRE_DB_TESTS`; tests such as `adapters_db.rs:35-39` return early. In contrast, WP-05 explicitly requires `REQUIRE_DB_TESTS=1` to fail rather than early-return (`WP-05:39-40`).
- `cargo test` prints `1 passed` for a test that returns early at its first `let Some(...) else { return; }`; the WP-17 gate commands (`WP-17:112-118`) only require that output. No step in WP-17 instructs changing those shared helpers to a strict gate.

**Impact:** The three WP-17 named DB tests can pass with no database, no migration and no SQL assertion, producing false Phase-4 evidence and leaving regressions in the production fixes undetected.

**Fix:** Specify a strict helper (or update `state_or_skip`/`test_pool` to honor `REQUIRE_DB_TESTS=1` with an explicit panic/Err on connect failure) for all three WP-17 tests, and make the test commands run with `REQUIRE_DB_TESTS=1` so early return is a failure.

### MJ-02 [A/C] WP-17's attempt-group failure returns HTTP 500 `STORE_FAILURE`, not the documented 409 `ATTEMPT_GROUP_ALREADY_SUCCEEDED` contract

- `WP-17:73-76` directs `commit_on` to return `Err(StoreError::Backend("ATTEMPT_GROUP_ALREADY_SUCCEEDED".to_owned()))` when the group success update affects zero rows, and tests only check `Err` contains the string (`WP-17:84-86`).
- `pg-flow-engine/src/error.rs:240-252` converts `StoreError::Backend(message)` to `EngineError::with_code(500, "STORE_FAILURE", message)` (line 252). `checkout/confirm_writes.rs:1153-1166` exposes `engine_api_error` by copying `status`/`code` through, and the confirm handler uses it at `:1365-1372` (and other call sites). The domain layer already defines a typed 409 flow error: `pg-domain-flow/src/error.rs:186-194` (`FlowError::attempt_group_already_succeeded`) documented as `409 ATTEMPT_GROUP_ALREADY_SUCCEEDED` in `pg-domain-flow/src/lib.rs:29`.
- A second-success attempt therefore rolls back (good) but returns HTTP 500 `STORE_FAILURE` instead of a clean non-retryable 409; this contradicts the existing domain error contract and gives clients/monitoring an internal-server-error signal for a business rule refusal.

**Fix:** Return an `EngineError` carrying 409 `ATTEMPT_GROUP_ALREADY_SUCCEEDED` (for example convert the existing `FlowError::attempt_group_already_succeeded` with link/fingerprint details, or add an explicit typed mapping for this condition in `commit_on`/the confirm route) and assert status/code in the WP-17 tests.

### MJ-03 [A/C] WP-03's `lab_merchant_id: Uuid` model field and `CoreConfig::environment` check do not match the compile-time APIs/dependencies

- `WP-03:102-107` requires adding `lab_merchant_id: Uuid` to `UatStudioConfig` (`pg-deploy-config/src/storage_model.rs:518-539`, which derives `JsonSchema` at `:519`) and `WP-03:134` requires validating it as a UUID. `pg-deploy-config/Cargo.toml:10-22` has no `uuid` dependency at all; workspace `uuid` is enabled only with `["v4","v7","serde"]` (`backend-rs/Cargo.toml:88`) and `schemars = "1.2.3"` has no UUID schema feature configured (`pg-deploy-config/Cargo.toml:12`). No import/parse step for the raw `UAT_LAB_MERCHANT_ID` string is specified.
- `WP-03:46` says to refuse `seed-uat` when "`CoreConfig::environment` is production". `CoreConfig` has `deployment_environment: pg_provider_policy::DeploymentEnvironment` (`core-rs/src/config.rs:78-80`, struct at `:66-107`), not an `environment` field; `DeploymentEnvironment::is_production()` handles the check.

**Impact:** WP-03 does not compile as written in `pg-deploy-config` unless the builder guesses an unlisted `Cargo.toml` dependency/feature and schema annotation, and the `seed-uat` guard references a non-existent field name. (In contrast to the already-fixed `Credential`/upload model, this is a new compile-level gap in the repaired WP-03.)

**Fix:** Add the exact dependency/schema change (`uuid.workspace = true` plus a schemars `with = "String"`/feature or use a validated `String` field), specify parsing/validation for `UAT_LAB_MERCHANT_ID`, and change the guard to the real `CoreConfig::deployment_environment`/`is_production()` API.

### MJ-04 [C] WP-06's `CHECKOUT_FRONT_BASE_URL` fallback uses the checkout service host's internal address/port instead of the configured public checkout host

- `WP-06:31-36` instructs deriving the absent override with `host` = "the first checkout service host's address" and `port = if checkout.ssl { checkout.nginx_port } else { checkout.http_port }`, building `{scheme}://{host}:{port}`.
- In `pg-deploy-plan/src/service_env.rs:97-107`, that `host_addr` is the planned service host's `private_ip` (fallback `address`), not `services.edges.checkout.public_host`. `PublicEdge` has `public_host`, `nginx_port`, `http_port` and `ssl` (`pg-deploy-config/src/model.rs:799-817`). For a certbot/domain or distributed deployment (`deploy/deploy.env.example:72` includes `CHECKOUT_SSL_MODE=certbot`) with no `CHECKOUT_PUBLIC_BASE_URL`, this renders a URL such as `https://10.0.0.x:443` or the edge private address instead of the public payer hostname; return redirects land on an internal/untrusted host. The local env happens to set `CHECKOUT_SSL="false"` and a loopback host (`http://127.0.0.1:8083`), so the local gate path hides the defect.

**Impact:** A distributed/SSL deployment following the default derivation redirects payers to an internal IP. The test at `WP-06:37-41` covers only the local host and the explicit override, not this case.

**Fix:** Prefer `checkout.public_host` (with the public scheme/port semantics, or `https://<public_host>` on 443) when configured, use public IP/host only when truly public, otherwise fall back to the local loopback derivation; add a unit test with `checkout.public_host = Some("pay.example.ly")` + `ssl=true`.

### MJ-05 [B] Gate-11's static read-only scan does not detect generic `request(...)` calls or verify all read-only clients are actually constructed with `readOnly`

- `WP-04:65-68` claims verifier modules/`routes/verify.ts` "only call the GET helpers on `ctx` (gate-11 enforces this)" and `WP-04:61-64` requires `createReadOnlyClients` to construct every client with `new ProductClient({ readOnly: true, ... })`.
- `gate-11-verifier-contract.sh:25-27` only greps the strings `readOnly`/`READ_ONLY_VIOLATION` in `product-client.ts` and `readOnly` in `routes/verify.ts`. `:29-36` scans verifier modules and verify route for a fixed list of names and `\.(post|put|patch|delete)\(`/`fetch(`/`new ProductClient`, but **not** `ProductClient.request(...)`, `\.request\(`, a method variable, or method values passed via object/array. It does not assert `createReadOnlyClients` sets `readOnly: true` on each of the four clients, does not inspect `product-client.ts` write-capable methods, and does not inspect `server/datalab/**`. `:49-55` only checks marker strings in and runs the builder-authored `test/l5-verifiers.test.ts`.
- A verifier could call `ctx.clients.caseBOwner.request("admin", "POST", ...)` or use a dynamic method and pass this static gate; runtime protection depends entirely on the builder-authored `ProductClient` guard being correctly wired for every client.

**Impact:** Gate-11 can pass while a verifier performs a write or reaches a raw/incorrect endpoint, violating the central read-only verifier invariant; the gate's claimed guarantee is stronger than its checks.

**Fix:** Add a runtime read-only assertion wrapper around all verifier `ctx.clients` (or inspect every `request` call and require an exported/tokenized `get` method), scan for `.request(` in verifier modules, verify `createReadOnlyClients` constructs all four clients with `readOnly: true` and that `routes/verify.ts` only passes that factory result, and make gate-11 test an actual read-only rejection through the verifier context.

### MJ-06 [D] Coverage matrix and WP-06 claim a gate-09 status-page browser test that does not exist

- `coverage-matrix.md:28` (C-17) says "`gate-09 status page text`" covers the resolved-status path; `coverage-matrix.md:30` (C-19) says "`gate-09 status page text and browser route`" covers the checkout status page/return redirect; `WP-06:61-62` says "Keep verification via gate-05 source assertion and gate-09 browser check."
- `gate-09-browser-check.ts:37-80` defines exactly the 42 UAT Studio routes (Home through `/notes`); `/pay/status` (and the checkout portal) is not in `ROUTES` and appears nowhere in the gate-09 script. Gate-09's route checks only visit UAT Studio screens; gate-05 checks the checkout edge's HTTP JSON/redirect contract and its unit tests, not the status page UI (`Payment Complete`, `Payment Reference`, `Check your payment...` rendering).

**Impact:** A key Case A UI screen (`checkout-front/src/pages/pay/status/index.tsx`) is recorded as automated browser-covered when it is not exercised by any gate; a broken status page would still pass all gates and the coverage matrix overstates verification.

**Fix:** Add a real checkout status-page route/browser assertion to the owning gate (or downgrade C-17/C-19 and WP-06 to `UI manual`/unit-only and add a manual browser step), and remove the false gate-09 citations.

---

## 4. MINORS (material, non-blocking)

### m-01 [A/C] A01 Proof fold teaches wrong Jobs & Outbox API field names

`data/areas.md:35` states the summary returns `outbox.unpublished`, `jobs.last24h`, `notifications.failed`, `ledger.shards`, `ledger.shardsBehind`; the actual handler `core-rs/src/routes/admin_system/system.rs:85-99,154-161` returns top-level `unpublishedOutbox`, `auditOutboxQueued`, `jobs24h` (object with `queued/running/succeeded/failed`), `failedNotifications`, and `ledger` (`shards`, `shardsBehind`, etc.). `data/verifiers.md:242` already uses the correct top-level names; gate-08 copies the wrong authored sentence verbatim into the catalog and gate-04 cannot catch it because the verifier reads the correct fields. Correct `data/areas.md:35` (and regenerate the companion snapshot in Phase 4).

### m-02 [A] `a13-limits` has no authored `failedReason`/`failedFixHint`, but gate-08 requires both non-empty

`gate-08-content-check.ts:119` requires every `VERIFIER_SPEC` (all 40, including `a13-limits`) to have non-empty `failedReason` and `failedFixHint`. `data/verifiers.md:203,222` only authors expected/notVerified reason/fixHint for `a13-limits`; the FAILED table at `data/verifiers.md:264-310` has 39 rows and no `a13-limits`, and gate-08 explicitly excludes `a13-limits` from exact failure-table matching (`gate-08-content-check.ts:658-663`). WP-04:50-53 says fill fields "exactly as authored". The builder must invent two unused strings to satisfy line 119 (without contradicting authored copy). Add explicit authored strings for `a13-limits` or special-case its required schema in gate-08.

### m-03 [A] Case B `case-b-reviewer-list` verifier-card placement is contradictory across authored screens, steps and WP-10

`screens/04-case-b-prep.md:104` labels the `/case-b` prep card `case-b-lookup`, `case-b-reviewer-list`; `screens/05-case-b-walk.md:36` labels B1 with `case-b-reviewer-list`, `case-b-reviewer-detail`; `data/steps.md:81,83` assigns prep only `case-b-lookup` and B1 both list/detail; `WP-10-case-b-screens.md:20-21` assigns `case-b-reviewer-list` to prep and only `case-b-reviewer-detail` to B1. Gates only check that ids exist, so the builder must guess whether reviewer-list renders on prep, B1, or both. Reconcile the three authored sources (likely prep card is lookup-only and B1 has both).

### m-04 [A] WP-15 document changes contain a test-name typo and wrong blueprint count

`WP-15-docs-tracker.md:32` names `slot_commit_increments_attempt_group_success_count_one`, while WP-17 defines/runs `slot_commit_increments_attempt_group_success_count_once` (`WP-17:80,118`). `WP-15:4-5,76-80,95` refers to "seven" per-workspace `blueprint.md` files, but `scripts/project-design/build.ts:270-282` has 11 `blueprintGroups` (the 7 backend-rs plus `admin-front`, `merchant-front`, `checkout-front`, `fake-rails-front`). Regeneration writes all 11, so this is doc drift, but the test name and emitted docs would be wrong.

### m-05 [A] WP-14 says to use "the existing pg-workers test pool", but no shared pg-workers test pool exists

`WP-14:36-37` tells the new `outbox_read_model_pg.rs` to "connect with the existing pg-workers test pool". `pg-workers/tests` has no shared helper module; `tests/remaining_workers.rs:35` defines a file-local `test_pool()` and other test files define their own or inline pools. The builder must write a new pool helper (and the strict DB gate required at WP-14:33-35) in the new file; state that explicitly rather than implying a reusable API.

---

## 5. Summary of remaining changes before Gate B

1. Fix BL-01 by defining the verifier cross-edge GET/token API (and the `ctx.clients` publicGet surface) in WP-02/WP-04; or remove the cross-edge assertions from `case-b-merchant-row` and gate-04.
2. Fix BL-02 by specifying a pure `SERVER_PDF` guard (and authorized WP-14 source edit) or making the two 501 tests DB-backed with the real handler and scratch PostgreSQL; correct the gate-12 premise.
3. Fix MJ-01 (strict `REQUIRE_DB_TESTS` behavior for WP-17 helpers), MJ-02 (409 `ATTEMPT_GROUP_ALREADY_SUCCEEDED` mapping), MJ-03 (`Uuid` dependency/schema and `CoreConfig` field), MJ-04 (public checkout host derivation), MJ-05 (gate-11 read-only static/runtime enforcement), and MJ-06 (coverage/WP-06 status-page claims).
4. Clean up m-01..m-05 (A01 proof keys, `a13-limits` failure fields, Case B card placement, WP-15 counts/name, WP-14 pool wording).

No other contradictions, missing Phase 3 deliverables, broken authored-copy conformance, or unverified gate claims were found in this round. The plan's `getCatalogSummary` counts, 42 screen metadata rows, 40 verifier ids, 18 areas/A13 six-action structure, 184 terms, EN/AR chrome table and R1–R8 recipes are internally consistent and match the authored sources. No live stack, migrations, builds or gates were run in this review; findings are source/plan-level.
