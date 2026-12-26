# Attack report 2 — Phase 3 UAT redesign build plan

**Reviewer role:** fresh adversarial reviewer (round 2). **Date:** 2026-12-23. **Scope read:** `design/16-uat-redesign/build/**` only, plus repository source under `backend-rs/`, `admin-front/`, `merchant-front/`, `checkout-front/`, `tests/`, and read-only inspection of the running local stack (`127.0.0.1` admin edge / checkout / portals / local deployment key names). I did **not** read any other `design/16-uat-redesign/**` path, and I modified nothing except this report. No secret, password, token or keyring value is reproduced below.

**Verdict:** **NOT ready for Gate B.** Most attack-report-1 fixes are real and verified, but Phase 4 still cannot complete as written: the canonical Case B merchant value contradicts the seeded row and live API, the Case A attempt verifier contract contradicts both the current API response and the runtime data model, WP-03 contains type/topology instructions that do not compile or exist, and two gate-04 summary contracts do not match the live JSON.

---

## 0. Prior attack-report-1 fixes verified (not re-reported)

- Gate-05's checkout ACTION `SurfaceCard` slice now locates the actual ACTION branch (the `phase.value === "ACTION" && (` occurrence before `CONFIRMING`), not the degraded-alert expression.
- Banned historical literals (`localhost:5103`, `AML & Compliance`) are removed from the authored screens; gate-08 now allows exactly `brand` and `languageSwitch` as non-Arabic `CHROME_AR` values (gate-08-content-check.ts:237-239).
- The verifier authority set in `data/verifiers.md:100-108` and WP-03:43-57 contains only keys that exist in `pg-domain-auth/src/admin_authorities.rs`; `uat.operator@pg.dev` exists live with the exact 8-key `OPERATOR` set, and live `case-b-operator-denied` responses match (`403 EDGE_AUTHORITY_DENIED`, `details.required` contains `COMPLIANCE`, `MLRO`, `aml:read`, `aml:write`; operator-cases returns `404 OPERATOR_CASE_NOT_FOUND`).
- Case B canonical ids/reference/amount/rule/status/severity match live (`AML-00021565`, `PA-MXVMDH1X-9D1A69552A`, `19530.0000`, `AML-SINGLE-LARGE-SYNTHV1`, `IN_REVIEW`, `HIGH`), and the live AML detail is still HTTP 500, confirming the WP-05 bug and its edit target (`admin_aml.rs:1204` `ref_type` query).
- Case A's five-line journal expectation matches live: a Sandbox mirror journal entry has 5 balanced lines, `GATEWAY_CLEARING` debit `125.0000`, `GATEWAY_FEE_EXPENSE` debit `1.5000`, `MERCHANT_WALLET` credit `121.2500`, `PLATFORM_INCOME` credit `3.7500`, `GATEWAY_FEE_ACCRUAL` credit `1.5000`, total `126.5000`; journal search returns one entry.
- LoadCredential uppercase IDs are consistent between WP-02 `readSecret` lookup (`$CREDENTIALS_DIRECTORY/<UPPERCASE_NAME>`) and WP-03's systemd IDs (`UAT_DATA_LAB_PASSWORD`, etc.).
- `test-env.sh`, WP-04 dependency wording, and the `gate-04` healthy FAILED→PASSED reset sequence are present and self-consistent.
- Live shapes verified against source for the plan verifiers: `a13-vault-summary` (`health.mode=REMOTE_MTLS`, `totalObjects=608`, `ACTIVE=608`, `legalHoldCount=0`, `quarantinePendingCount=0`, `scrubErrorsCount=0`), `a13-restore-drill` (`latestDrill.status=PASSED`, `checks.*.ok=true`), `a13-delta-status` (newest delta `FAILED` with the exact `summarize_wal` message), `area-a01`, `a05`, `a07`, `a09`, `a10`, `a11`, `a12`, `a15`, `a16`, `a18` shapes and positive counts; `area-a04` default `PLSYNTHV0000519` is a live `PENDING` `LIVE` link with 20 visible rails and `LYD`.

---

## 1. BLOCKERS

### BL-01 [A/D] Canonical Case B `merchantName` is the English legal name, but the live `merchantName` field is the Arabic `trade_name`

- `data/verifiers.md:118-119`, `:133-134`, and `:172` fix the canonical trade name as `Zainab Al-Ghariani Foodstuffs - Misrata`; `:172` requires the list row to satisfy `merchantName == "Zainab Al-Ghariani Foodstuffs - Misrata"`.
- `WP-02:140-150` repeats this exact predicate in `find-case-b` and returns `NO_CONFIDENTIAL_CASE` when it does not match; `data/expected-states.md:26`, `screens/04-case-b-prep.md:29`, and `screens/10-reset-help-notes.md:75` repeat the English string.
- `data/expected-states.md:32` and `screens/05-case-b-walk.md:28` already show the real Arabic subject `زينب الغرياني للمواد الغذائية - مصراتة`, so the build docs contradict each other.
- Source: `backend-rs/bins/core-rs/src/routes/admin_aml/view.rs:240-258` resolves the subject merchant name from `m.trade_name` (falling back through the attempt/owner `trade_name`), and `:416,605` emits it as `"merchantName"`. The synthetic seed writes Arabic `tradeName` at `backend-rs/bins/core-rs/src/synthetic_seed/generators/g02_merchants.rs:455` (and the English string is `legal_name`).
- Live read-only list (`GET /api/v1/admin/aml/cases?page=1&pageSize=200`) returns the canonical row with `"merchantName": "زينب الغرياني للمواد الغذائية - مصراتة"`; `GET /api/v1/admin/merchants/10be6c18-d37b-747e-8889-0000000000e2` returns `tradeName` = that Arabic string and `legalName` = `Zainab Al-Ghariani Foodstuffs - Misrata`.

**Impact:** a literal Phase-4 implementation of `find-case-b` returns `ok:false` `NO_CONFIDENTIAL_CASE`; `case-b-lookup` and `datalab-case-b-ready` fail; gate-03 and gate-04 cannot pass. (`case-b-reviewer-list` does not itself name `merchantName`, but it shares the canonical-case lookup code path and any shared selection predicate would fail the same way.)

**Question:** Should `merchantName` in the canonical constants and verifier predicates be the actual `trade_name` (`زينب الغرياني للمواد الغذائية - مصراتة`), with the English legal name shown only as secondary/legal text (and screens/10:75 / screens/04:29 corrected)? Or is a product/WP change intended to make the API return the English legal name? If the latter, which WP owns it — no current WP does.

### BL-02 [A/C] Case A attempt verifier contract cannot pass: `attempt.status` is empty, `attemptGroup.successCount` is 0, and `/transactions?linkId=` is ignored

- `data/verifiers.md:143-149` and `WP-04:27,99-104` tell the verifier to read `{admin}/api/v1/admin/sandbox/mirror/attempts/<attemptId>` → `attempt.status` (`AWAITING_CUSTOMER` in `case-a-initiate`, `UNKNOWN` in `case-a-timeout`, `SUCCEEDED` in `case-a-resolved`/`case-a-replay`), plus `attemptGroup.successCount` in `case-a-replay`; `data/expected-states.md:16` and `screens/03-case-a-walk.md:137,148` also expect `attempt_groups.successCount == 1`. `case-a-no-charge` and `case-a-bank-approve` list `attempt.status` in their source calls too (`verifiers.md:145,147`).
- Source defect: `backend-rs/bins/core-rs/src/routes/admin_operations/attempts.rs:489` selects `a.*`; `:655-657` inserts `("status", "status")` and then calls `super::support::text(&row, column)`; `backend-rs/bins/core-rs/src/routes/admin_operations/support.rs:457-461` does `row.try_get::<Option<String>, _>(column).ok().flatten().unwrap_or_default()`, which silently returns `""` when the column is a PostgreSQL enum (`AttemptStatus`, `GatewayEnvironmentType`, `FeeBearer`, etc.) instead of `text`. The same helper is used for `env`, `feeBearer`, and `settlementTarget`.
- Live read-only evidence: `GET /api/v1/admin/attempts/10be6c18-d37b-747e-8889-0000000137a4` (Live) and `GET /api/v1/admin/sandbox/mirror/attempts/<a SUCCEEDED Sandbox attempt>` both return `attempt.status: ""`, `attempt.env: ""`, `attempt.feeBearer: ""`, and `attempt.settlementTarget: ""`.
- `attemptGroup.successCount`: live returns `successCount: 0` for a group whose only attempt is `SUCCEEDED` (both the canonical seeded attempt and the Sandbox mirror attempt). The runtime has no writer for `attempt_groups.success_count` outside the synthetic seeder and sandbox-history inserts: `backend-rs/crates/pg-flow-engine/src/adapters/slots.rs:143-181` `commit_on` updates only `payment_links`; `backend-rs/crates/pg-flow-engine/src/finalize.rs:168-175` calls `commit_slot`; a repository-wide search finds no `UPDATE attempt_groups ... success_count` in runtime code.
- `linkId` filter: `data/verifiers.md:149` says `{admin}/api/v1/admin/transactions?linkId=<attempt.linkId>&page=1&pageSize=20` verifies one row on the link. The attempts list spec/columns in `backend-rs/bins/core-rs/src/routes/admin_operations/attempts.rs:244-278` have no `linkId` filter or column (only `merchantId`, `applicationId`, `railId`, `gatewayId`, status/amount/createdAt/search). Live read-only: `GET /api/v1/admin/transactions?linkId=<uuid>&page=1&pageSize=5` returns the same `total: 14916` as with no filter; the parameter is silently ignored. (The verifier in WP-04:35 relies on this nonexistent filter.)

**Impact:** `case-a-resolved`, `case-a-replay`, and any verifier asserting `attempt.status` fail after a successful real Case A run; `case-a-replay` cannot assert "one row on the link" at all. `gate-04` does not positive-test these completed-state checks (see M-04), so the broken contract escapes the gates. No WP-05..WP-08 fix owns these defects.

**Question:** Will a new/expanded product-fix WP cast enum columns to text in the attempt detail projection (`status::text`, `env::text`, `fee_bearer::text`, `settlement_target::text`), update `attempt_groups.success_count` on finalize success (and decide whether the single-success rule should actually be enforced), and add a real `linkId` filter to `/transactions`? Or should the verifier avoid `attempt.status`/`attemptGroup.successCount`, and how should it assert one row on the link with supported APIs? Which WP owns this?

### BL-03 [A] WP-03's credential/model instructions do not compile and conflict with the existing credential-upload API

- `WP-03:102-111` requires `systemd::credentials_for("pg-uat-studio")` to return entries shaped `Credential{id:"UAT_DATA_LAB_PASSWORD", file:"uat_data_lab_password"}`. The actual type is `pub struct Credential { pub id: String, pub path: String }` at `backend-rs/crates/pg-deploy-plan/src/systemd.rs:55-60`; construction uses `Credential::new(id, service, file)` (`:62-70`), which sets `path = /etc/pg/credentials/<service>/<file>`. `credentials_for` (`:78-133`) has no `pg-uat-studio` branch, and `service_uat::uat_unit` (`backend-rs/bins/pgctl/src/service_uat.rs:94-130`) renders its own unit and never calls `systemd::credentials_for` or `systemd::render_*`.
- `WP-03:109-110,119-121` requires credential files with mode `0440` owned by `root:pguat`, uploaded by `pgctl credential_upload.rs` for service `pg-uat-studio`. The shared upload path hard-codes `mode: 0o400` in `service_specs` (`backend-rs/bins/pgctl/src/credential_upload.rs:302`), and `Actuator::write_file` has signature `fn write_file(&mut self, path: &str, mode: u32, data: &[u8])` (`provision_exec.rs:237`) with no owner/group parameter. `credential_upload.rs:514-575` uploads credentials only for bindings matching `host.steps`; `composed_target` (used for `Composed` credentials) requires the service to exist in `pg_deploy_plan::plan`, and `secret_name_for_file` (`credential_upload.rs:129-157`) has no mapping for `uat_data_lab_password`, `uat_operator_password`, `uat_verifier_password`, or `uat_case_b_owner_password` — `service_specs` therefore fails closed with `has no known source`.

**Impact:** implementing WP-03 literally fails to compile (`Credential` has no `file` field), cannot place the four files with the demanded ownership/mode through the existing actuator, and cannot resolve the four secret names through `service_specs` without additional changes WP-03 does not specify.

**Question:** Should the plan use the existing `Credential{id, path}`/`Credential::new` form, or extend the model/actuator with explicit owner/group? Specify the exact secret-map names, the owner/group/mode actually required (systemd `LoadCredential` reads as root, so 0400 root may suffice), and which module/plan step creates `/etc/pg/credentials/pg-uat-studio` and uploads the files.

### BL-04 [A/C] WP-03's `pgctl local up`/UAT profile, `EnvironmentFile`, and stage-13d seed-uat instructions do not match the deploy engine

- `WP-03:122-123` requires `pgctl local up` (`commands_local.rs`) to render the UAT env and upload credentials "when the profile includes UAT". There is no UAT profile and no UAT service: `LocalProfile` (`backend-rs/bins/pgctl/src/commands_local.rs:165-215`) has only `Core`, `MerchantDemo`, and `Full`, and `includes()` (`:199-213`) matches only core/sandbox/rails/edges/object-store/backup. `Role` (`backend-rs/crates/pg-deploy-config/src/model.rs:132-161`) has no UAT role; `pg-deploy-plan/src/plan.rs` plans no `pg-uat-studio` service; `service_env::render_service_env_map` (`backend-rs/crates/pg-deploy-plan/src/service_env.rs:71+`) takes a `&PlannedService` and has no `pg-uat-studio` branch (repository search finds no `pg-uat-studio` in `service_env.rs` or `credential_upload.rs`). UAT is deployed only by `orchestrate.rs` stage 13d calling `service_uat::deploy` (`orchestrate.rs:4520-4598`).
- `WP-03:124-126` says `service_uat.rs` `uat_unit` will add `EnvironmentFile=/etc/pg/pg-uat-studio/config.env` (or inline values "matching service_env rendered values"). No stage currently uploads `/etc/pg/pg-uat-studio/config.env`: `service_uat::deploy` (`service_uat.rs:330-385,470-471`) uploads the bundle, units, vhost, and htpasswd only; and `service_env::render_service_env_map` is never called for UAT because no `PlannedService` exists.
- `WP-03:131-134` says "Orchestrate stage 13d before starting UAT runs `core-rs admin seed-uat`". Existing stage 13d (`orchestrate.rs:4520-4598`) is the UAT Studio + mail sink deployment/track-creation stage, guarded by `(!args.fast || want_uat || args.skip_build)` and `!should_skip(&cp, effective_resume, "uat")` (`:4522-4525`), with the completion marker written as `"uat"` at `:4596`. Putting `seed-uat` inside that stage means it is skipped on resumed/fast runs and after a DB reseed while the `uat` marker remains; there is no dedicated seed stage/marker, and the plan does not specify which database URL/auth the remote `core-rs admin seed-uat` subprocess receives. The requirement that the four passwords be in the child process environment only ("never argv/logs", `WP-03:131-132`) also has no named secure transport: current orchestration executes remote shell commands through the SSH runner, where inline environment assignments are visible in the command script/trace.

**Impact:** WP-03 cannot satisfy its own required `pgctl local up` test or its stated `EnvironmentFile` behavior without a larger new planner/profile/upload design; seed-uat placement is fragile exactly when accounts are missing (fresh/reseeded DB, resumed or fast deploy), and the secret-passing channel is undefined.

**Question:** Confirm whether `pgctl local up` support is actually required for Phase 4 (the live path is `deploy.sh`/`pgctl up` stage 13d). If yes, which new profile/service plan and config.env upload are in scope? If no, remove `WP-03:122-123`. Should `seed-uat` be its own idempotent stage/marker (always run after seed 13c) with an explicit remote DB URL/env-file mechanism, rather than folded inside the `uat` marker?

### BL-05 [A/C] `area-a03-merchants` and `area-a08-approvals` verifier contracts do not match the live JSON envelopes/types

- `data/verifiers.md:230` says `{admin}/api/v1/admin/merchants/summary` → `total`, and `screens/07-areas.md:37` / `data/verifiers.md:281` repeat "merchants total". Source: `backend-rs/bins/core-rs/src/routes/admin_merchant360/merchant_exports.rs:234-236` returns `Ok(json!({ "summary": build_summary(pool).await? }))`. Live read-only `GET /api/v1/admin/merchants/summary` returns `{ "summary": { "total": 66, ... } }`, not top-level `total`. `WP-04:121-127` lists exact area fields for other areas but does not mention `area-a03` at all.
- `data/verifiers.md:235` says `/api/v1/admin/approvals/summary` → `totalPending`, `byState`, `byDomain`, and requires "byState and byDomain objects"; `screens/07-areas.md:42` repeats "byDomain objects". Source: `backend-rs/bins/core-rs/src/routes/admin_operations/approvals.rs:686` returns `byDomain: domains.into_iter().map(...).collect::<Vec<_>>()`, an array of `{domain, count}` objects. Live read-only returns `byDomain` as `[{"domain":"FINANCE","count":125}, ...]`.

**Impact:** a verifier implemented literally per `data/verifiers.md` fails `area-a03`/`area-a08` in gate-04 (and WP-04's own stop-and-ask rule at `WP-04:181-183` says to stop when a response field differs from `data/verifiers.md` rather than silently adapt). This blocks a clean Gate B/Phase 4 completion.

**Question:** Update `data/verifiers.md` (and the screens/WP-04 exact-field list) to `summary.total` for merchants and `byDomain` as an array of `{domain,count}` (or change the product endpoints under a new WP); add `area-a03` to WP-04's exact fields list.

---

## 2. MAJOR FINDINGS

### M-01 [A/C] `a13-backup-overview` reads non-existent WAL fields with a `?? 0` fallback, making the WAL-lag check tautologically true

- `data/verifiers.md:185` names `wal.archiveLagBytes`; `:196-200` defines the exact predicate `wal.archiveLagBytes ?? walArchiveLagBytes ?? 0 === 0`. `screens/06-a13.md:92-93` repeats "WAL archive lag 0".
- Live/source: `backend-rs/bins/core-rs/src/routes/admin_extras/backups.rs:27-36` defines the `wal` object as `{ archiveLagSeconds, currentLsn, lastArchivedLsn, lagBytes }`; live `GET /api/v1/admin/system/backups/overview` returns exactly `wal: {archiveLagSeconds: 0, currentLsn: "...", lastArchivedLsn: "...", lagBytes: 0}`. Neither `wal.archiveLagBytes` nor top-level `walArchiveLagBytes` exists. The `?? 0` expression therefore always yields `0` and can never fail even if WAL lag is large. `gate-04:202-204` only requires observed to contain `pg-native` and `PASSED`; it does not require any WAL number.
- **Question:** Change the predicate to `wal.lagBytes === 0` and/or `wal.archiveLagSeconds === 0` (with an explicit threshold) and require gate-04 to assert those live fields are present and numeric; also update WP-04's exact field list (`WP-04:111-112` currently omits the WAL paths).

### M-02 [C] `a13-limits` and `/notes` falsely claim remote Google Drive state backup is unavailable on this host

- `data/verifiers.md:188,207-208` fixes the `NOT VERIFIED` reason as "Remote S3/Google Drive state backup, two-host restore drill, cross-host recovery and a separate Sandbox-plane backup/drill are not available on this single test host."; `screens/06-a13.md:149` and `screens/10-reset-help-notes.md:69` repeat the claim; `gate-04:207-218` requires that exact reason.
- Key-name inspection (values not reproduced) of `deploy/deploy.local.env:246-253` shows `DEPLOY_STATE_BACKUP_ENABLED`, `DEPLOY_STATE_GDRIVE_AUTH_MODE`, `DEPLOY_STATE_GDRIVE_FOLDER_ID`, and OAuth client/refresh-token keys are configured. `project-design/TRACKER.md` (2026-12-14 D-22 entries) records control-host state backup + Google Drive mirror implemented and a live round-trip drill passing. The local stack therefore has the feature available; what is unverifiable from the UAT seat is a product-API view/two-host/cross-host recovery, not availability of the state backup itself.
- **Question:** Replace the reason/copy with a factually accurate limit (for example, "The product API does not expose deploy control-host state backup receipts; two-host restore drill, cross-host recovery and a separate Sandbox-plane backup/drill are not available on this single host.") and update screens/06, screens/10, `data/verifiers.md`, and `gate-04` together. Also confirm whether the state-backup receipt is intentionally out of UAT scope.

### M-03 [A/D] Gate-03 never exercises a failed preflight live; its negative-preflight evidence is marker-grepped builder-authored test text

- `gate-03-datalab-live.sh:10-29` only greps `uat-studio/test/l5-datalab.test.ts` for the strings `PREFLIGHT_REQUIRED`, `PREFLIGHT_FAILED`, `Missing server credential`, `testToken`, and `NO_CONFIDENTIAL_CASE`, then runs that file. A test with those strings in comments or trivial assertions passes. The live `preflight_ok` helper (`:54-82`) only accepts `ok:true` with all checks green; every live preflight invocation expects success. `:114-129` tests only a second session with **no** preflight (`PREFLIGHT_REQUIRED`), never a cached failing preflight → `409 PREFLIGHT_FAILED` or a missing credential/wrong plane/stopped Fake Rails.
- **Impact:** a Data Lab server whose preflight always returns `ok:true` (without actually authenticating or checking Fake Rails/plane) passes all of gate-03 and gate-09's positive browser flow; the principal security requirement "real preflight that fails when a prerequisite is missing" is not gate-enforced.
- **Question:** Add a deterministic live negative-preflight case (e.g., a gate-managed environment/credential override or a deliberate unreachable prerequisite) that asserts `ok:false`, exact detail text, and a subsequent run returning HTTP `409 PREFLIGHT_FAILED`; remove reliance on marker strings for negative behavior.

### M-04 [A/D] Gate-04 only positive-tests a subset of Case A; completed-state verifiers are tested only with fake negative probes

- `gate-04-verifiers-live.sh:275-327` runs live Case A Actions 1–2 (initiate + timeout confirm) and verifies `case-a-timeout`, `case-a-no-charge`, `case-a-ready`, then reset + healthy FAILED→PASSED. It never runs a positive `case-a-initiate`, `case-a-bank-approve`, `case-a-resolved`, or `case-a-replay`.
- Those four ids appear only in `expect_not_passed` fake probes (`gate-04:241-249`); `coverage-matrix.md:28-29,68` explicitly says `case-a-resolved`/`case-a-replay` use gate-04 fake-id probes and the real resolved flow is manual. That is why the broken live `attempt.status`/`attemptGroup.successCount`/`linkId` contract in BL-02 would not fail gate-04.
- **Question:** Add live positive Actions 3–7 (or at least one real SUCCEEDED attempt with bank-approve/resolved/replay checks and a real linkId assertion) to gate-04, or explicitly downgrade those verifiers/coverage rows from gate-enforced PASS to manual/Phase-5 checks; do not count fake-id negative probes as positive coverage.

### M-05 [B] Gate-05's live checkout return JSON check is vacuous — it passes on the pre-WP-06 error path

- `gate-05-product-fixes.sh:134-141` curls `http://127.0.0.1:8083/api/v1/return/PA-NOTREAL?format=json` and accepts `HTTP 404` with `application/json` and no `Location` header as proof of the new JSON branch. I verified on the unmodified live stack that this exact request already returns `404 application/json; charset=utf-8` with no `Location` (core/edge error envelope is JSON), so the check passes without `format=json` branch handling or a successful return.
- **Question:** Exercise the real success branch (`format=json` on a known attempt/reference after inquiry, or a controlled core response through the edge) and assert HTTP 200, JSON body `status`, `content-type: application/json`, and no `Location`; keep the 404 error-path assertion as a separate check.

### M-06 [B] Gate-09 accepts a permanently disabled Run button as a pass when preflight fails

- `gate-09-browser-check.ts:350-370` clicks Preflight, fills the exact `PREPARE CASE A` phrase, then only branches `if (await run.isDisabled())` and asserts the page contains `Preflight failed`. It never asserts that a successful live preflight enables Run. A UI that always fails preflight (or a broken preflight call in the browser) leaves Run disabled and displays "Preflight failed", satisfying this check.
- **Question:** On the healthy local deployment, assert preflight result is all green and Run becomes enabled after the exact phrase; add a separate browser check (with a deliberately failed state) for the disabled/error presentation instead of treating disabled as a valid outcome for the passing environment.

### M-07 [A/D] Gate-10's Phase-5 evidence gate cannot detect fabricated reader evidence

- `gate-10-doit-evidence.sh:17-52` accepts two `reader-*.md` files; `:38-47` rejects only literal `none|anonymous|bot|agent|builder` and requires a `^[A-Za-z0-9_-]{12,64}$` session id; `:59-107` validates a sibling JSON array of arbitrary `VerificationResult` objects by schema/freshness/status only. Nothing checks that the session id existed in UAT's SQLite (`uat_sessions`/`uat_progress`) or verification logs, that `checkedAt` matches server logs, that a named human/facilitator attested in any verifiable system, or that results came from the running UAT API.
- **Impact:** an agent or builder can author two markdown files and two JSON files satisfying every check, contradicting `plan.md` §8's "must never be satisfied with fake output".
- **Question:** Require evidence cross-checked against the UAT server's own persisted session/verification logs (matching session id, timestamps, result hashes, or exported log rows) and/or an operator-witnessed signature/attestation outside the builder's control; otherwise explicitly state in the plan that gate-10 is procedural only and cannot enforce authenticity.

### M-08 [A/D] Gate-08 validates catalog structure and a small substring set, not the authored screen text it claims to enforce

- `gate-08-content-check.ts:105-239` checks metadata/counts, non-empty facts/folds, IDs, and exact values for a limited subset (for example `CHROME` labels and `a13-limits` reason). `:272-317` checks about 35 required strings via `serialized.includes(required)` across one concatenated JSON blob, so a string can live in any unrelated field and pass. `gate-09-browser-check.ts` checks labels such as `Where/Do/Enter/See/Meaning/If not` and H1s, not the authored body/fact prose.
- **Impact:** the plan's requirement that the builder transcribe `screens/**` and `data/**` verbatim and write "no user-facing prose" (plan §4/§9; `screens/00:3-5`) is not enforced; a catalog with arbitrary non-empty prose in the six facts/folds (including wrong amounts, wrong labels, or missing safety instructions) can pass gate-08/09.
- **Question:** Add exact per-screen/per-action copy checks (or a deterministic snapshot/hash from authored `screens/**` tables) for at least every fact/fold/obstacle/verifier expected line and all R1–R8/area/A13 screens, or explicitly relax the "verbatim" requirement and say the builder authors prose.

### M-09 [A] `find-case-b`/`case-b-lookup` use an unfiltered first-50 list lookup; the canonical case can fall out of the page

- `WP-02:77-78` (`AML_READ` preflight), `WP-02:140-141` (`find-case-b` run), and `data/verifiers.md:172-173` (`case-b-lookup`/`case-b-reviewer-list` initial row scan) all fetch `/api/v1/admin/aml/cases?page=1&pageSize=50` and look for the canonical row in `cases[]` without a search/filter or pagination. The Live database currently has 133 AML cases (confirmed read-only) and defaults to `createdAt DESC` (`admin_aml/list.rs:186-194`); the canonical 2026-12-20 case happens to be in the first 50 today, but any newer seeded/runtime cases can push it to page 2, causing `AML_READ`/`find-case-b` to fail prep without any product change. WP-05 introduces exact case-ref search (`search=AML-00021565`), but WP-02's preflight/run spec does not use it.
- **Question:** After WP-05, use `search=AML-00021565` (or fetch by canonical case id / paginate deterministically) in both preflight and `find-case-b`/`case-b-lookup`; state the ordering guarantee so the fixture never depends on page 1 of 50.

---

## 3. MINORS

### m-01 [A] `area-a02-routes` leaves "health fields" vague while the live row uses `effectiveHealthState`
- `data/verifiers.md:229` names only `status`/health fields; live route rows carry `status` plus `effectiveHealthState`, `gatewayHealthState`, etc., and `/routes/summary` carries `byHealth`. `WP-04:121-127` lists other area fields but not the exact `area-a02` JSON path.
- **Question:** Name the exact live fields (`effectiveHealthState`/`byHealth`) in `data/verifiers.md` and WP-04 so the implementation does not stop-and-ask.

### m-02 [A] WP-02 preflight says "all three actions" get five checks, then gives `find-case-b` four
- `WP-02:63-73` begins "all three actions: `CREDENTIALS_PRESENT` ... `API_CONTRACT`" (5 checks), while `:74-80` says `find-case-b` checks exactly four codes (no `ADMIN_LOGIN`/`SANDBOX_PLANE`/`FAKE_RAILS_REACHABLE`/`API_CONTRACT`). `screens/08:122-126` confirms four for find-case-b.
- **Question:** Reword the first bullet as "`prepare-case-a` and `reset-case-a`" to avoid an implementer giving find-case-b five checks (gate-03's exact 4-check expectation is at `gate-03-datalab-live.sh:298`, via `preflight_ok` at `:54-82`).

### m-03 [A] WP-03's password validation wording is ambiguous about partial overrides
- `WP-03:92-96` says validation requires "`admin_bootstrap.dev_password` or all four explicit `uat_studio.*_password` refs resolve" while `:98-101` `resolve_uat_password` falls back **per key** to `admin_bootstrap.dev_password`. If one explicit key is set and `DEV_PASSWORD` is absent, "or all four explicit" fails but the per-key helper semantics need clarification; if `DEV_PASSWORD` is present and one explicit ref is missing/unresolvable, does validation accept fallback or require the explicit ref?
- **Question:** Define validation as "each of the four effective passwords resolves as explicit_ref || dev_password" and state whether an explicitly supplied but unresolvable secret ref is an error (recommended) rather than silently falling back.

### m-04 [A] `a13-limits` observed example omits the live third target
- `data/verifiers.md:207-208` gives the example observed `Single host targets: local-repo, postgres-primary.`; live `/system/backups/overview` targets are `local-repo`, `postgres-primary`, and `wal-stream-postgres_core`. If the verifier must emit exact single-host facts, this example is stale; if observed is free-form, say so.
- **Question:** Update the example or state observed target list is dynamic.

### m-05 [B] Gate-12's `OUTBOX_READ_MODEL_PG_OK` check only greps stdout from a builder-authored test
- `gate-12-r8-replacements.sh:71-83` runs `cargo test -q -p pg-workers --test outbox_read_model_pg -- --nocapture` and accepts the test if the output contains `OUTBOX_READ_MODEL_PG_OK`; WP-14:42-54 tells the builder to print that marker before returning. A test that prints the marker at the start and then returns early/skips assertions (while cargo still reports a passed test) satisfies the marker check; there is no gate-side database assertion of the written/rolled-back read-model rows.
- **Question:** Have the gate itself verify a pre/post DB state (or require the test to print the marker only after an explicit assertion summary that the gate parses), or accept this as an accepted test-quality residual.

### m-06 [C] `screens/06` / `data/verifiers.md` exact live snapshots will drift
- `screens/06-a13.md:13,147-148` and `screens/10-reset-help-notes.md:74-75` embed point-in-time counts/timestamps (`608`, `448`, `160`, `2026-12-20 12:47Z`, etc.); gate-04 only checks a few observed substrings. This is acknowledged as "live data drift" in plan §9, but the authored copy says "See" the values as if fixed; the builder reading live values cannot edit copied screens (plan says builder writes no prose).
- **Question:** Confirm that these snapshot numbers are intended illustrative copy and that gate-04/09 will not require exact current counts; add a note to screens/06 that counts are examples if so.

---

## 4. Gate/coverage bypass summary

| Gate | Main residual gap found in round 2 |
|---|---|
| gate-03 | No live failed-preflight path; negative preflight/cache behavior only via marker-grepped builder test (`gate-03:10-29,54-82,114-129`) |
| gate-04 | Positive live coverage stops at Case A Actions 1–2; `case-a-initiate`, `bank-approve`, `resolved`, `replay` appear only as fake negative probes (`gate-04:241-249,275-327`); WAL observed check is just `pg-native`/`PASSED` (`:202-204`) |
| gate-05 | Live return JSON check accepts the pre-existing 404 JSON error path as proof of the new JSON branch (`gate-05:134-141`) |
| gate-08 | Structure + a small `serialized.includes(...)` literal set; not verbatim authored copy (`gate-08-content-check.ts:105-239,272-317`) |
| gate-09 | Disabled Run + "Preflight failed" is accepted as a successful Data Lab browser pass (`gate-09-browser-check.ts:350-370`) |
| gate-10 | Self-authored reader markdown/JSON; no link to UAT session/verification logs or human attestation (`gate-10-doit-evidence.sh:17-52,59-107`) |
| gate-12 | `OUTBOX_READ_MODEL_PG_OK` marker is stdout-only, builder-authored (`gate-12:71-83`; WP-14:42-54) |

**Bottom line for Gate B:** BL-01 through BL-05 must be resolved in the build plan (constants, verifier contracts, and WP-03 deployment design) before Phase 4 can be expected to reach honest green gates. M-01/M-02/M-03/M-04/M-05/M-06/M-07/M-08 are either truthfulness defects in the UAT payload or gate holes that let a wrong implementation pass; they should be fixed or explicitly accepted as documented residuals before approval.
