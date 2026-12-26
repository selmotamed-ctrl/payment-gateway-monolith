# QUESTIONS — Phase 3 build plan

**Status:** no open design questions. Phase 3 closed every choice below, including all findings from
`attack-report-1.md`, `attack-report-2.md`, `attack-report-3.md`, `attack-report-4.md` and
`attack-report-5.md` (see `attack-report-1-fixes.md`, `attack-report-2-fixes.md`,
`attack-report-3-fixes.md`, `attack-report-4-fixes.md`, `attack-report-5-fixes.md`). A Phase 4
builder must not guess: if one of the conditional stop conditions occurs, append an entry here and
stop that package.

## 1. Decisions already made (do not reopen in Phase 4)

| Topic | Decision | Source |
|---|---|---|
| Concept | L5 “Grow the Machine — The Part Wall” with definitions on demand, prediction-before-check and the one carried 125.0000 LYD payment; no layout merge | Gate A owner decision; `plan.md`; `screens/01`–`07` |
| Arabic | Tutorial body English only; chrome, nav, buttons, fold titles, state labels, progress/reset/jump/not-found bilingual EN+AR with RTL; `brand` = `THE PART WALL` and `languageSwitch` = `English` in AR are the two authored exceptions to Arabic-character checking | Gate A owner decision; `plan.md`; `screens/00`; `gate-08` |
| R8 cleanup | Remove TS-to-Rust migration-parity UI/docs/tests/scripts; keep money/backup/storage parity, frozen golden fixtures and historical TRACKER rows; replace six parity tests + planner fixture + add SERVER_PDF/outbox/route-contract tests; generated `blueprint.md` files regenerated in WP-15; gate-06 final pass at WP-15 | Gate A owner decision; `plan.md` §7; WP-13/14/15; gate-06/12 |
| Target | Local test server only via `deploy/deploy.local.env`; never production; never `--fresh`; missing inputs stop with `[INPUT_REQUIRED]` | `plan.md`; WP-03/16; `IMPLEMENT.md` |
| UAT credentials | Each of the four `uat.*` passwords resolves per key from an explicit `UAT_*_PASSWORD` override when present, else the existing `DEV_PASSWORD` in `deploy/deploy.local.env` (non-production only); a present explicit ref that cannot be resolved is an error naming only key/ref (never falls back); LoadCredential ids are uppercase `UAT_DATA_LAB_PASSWORD` etc with lowercase files installed root-owned 0400 under `/etc/pg/credentials/pg-uat-studio/`; the UAT process reads only these four keys and there are **exactly four** ProductClient identities (`verifier`, `datalab`, `operator`, `caseBOwner`) mapped to the four emails/passwords — no `admin`/`merchant` identity, no `UAT_ADMIN_PASSWORD`/`UAT_MERCHANT_PASSWORD` credential key or fifth account; Data Lab admin writes use `datalab`/`UAT_DATA_LAB_PASSWORD`; `DEV_PASSWORD` is only WP-03's deploy-time fallback filling the same four files; no new operator secret is required for Phase 4; never printed | `plan.md`; WP-02/03; `IMPLEMENT.md` |
| WP-03 deployment | Use the existing `Credential{id,path}`/`Credential::new(id,"pg-uat-studio",file)` model and `systemd::credentials_for`/`credentials_for_config`; unit has inline non-secret `Environment=` values plus `LoadCredential=` (no `EnvironmentFile`, no `config.env`); `service_uat::deploy` uploads the four password files with `RemoteRunner::upload(path, 0o400, bytes)` (root-owned 0400; PID 1 reads as root); no UAT `Role`/planner/`service_env`/`pgctl local up` change; `UatStudioConfig.lab_merchant_id` is a validated `String` (default `0192f6a0-1111-7111-8111-111111111111`, `uuid.workspace = true` in `pg-deploy-config`, no `schemars` UUID feature needed; imported as raw trimmed string via `UAT_LAB_MERCHANT_ID`, validated with `Uuid::parse_str`), `seed-uat` refuses production via `CoreConfig::deployment_environment.is_production()`; orchestration stages 13a sandbox providers, 13b testing-live providers, 13c synthetic seed, 13d always-run `seed-uat` (own marker `"seed-uat"`, remote env only on stdin via `stdin_env_block`/`STDIN_ENV_PRELUDE` + `run_privileged_with_stdin`), 13e UAT Studio + mail sink (**no tracks**: `track_body` and the `/api/runs` loop are removed; non-empty `uat_studio.tracks` is rejected by validation with the v2-unsupported error); `seed_uat_db.rs` has three strict `REQUIRE_DB_TESTS=1` tests with exact fixtures (empty DB fallback `CASE_B_MERCHANT_NOT_FOUND`, canonical merchant row binding, full case/attempt join graph binding) | `plan.md` §4; WP-03; `IMPLEMENT.md` §4 |
| Attack-report-4 decisions | Redaction: value-only header rule stopping at whitespace, `cookie=`/bare `key=` assignments, literal `password|token` static grep compatibility, gate-02 exact matrix unit test; WP-08 new test uses HTTP 504 response missing required outputs (`MISSING_REQUIRED_OUTPUT: status, provider_reference`) while `EgressError::timeout()` keeps `Gateway request timed out`; WP-17 exact attempt fixture graph/cleanup and assertions from inserted rows; gate-11 scans `routes/datalab.ts`, all non-allowlisted server files and process/fs/dynamic-import/computed bypasses; gate-08 exact Home limits, `/notes` sections/lines, `/states` statusLines/table/wording/rule, exact `params`/`requiredParams`, per-action obstacle lists authored inside screens/03/05/06; gate-09 best-effort interactive-element DOM scan; gate-06 checks all 11 blueprints non-vacuously; gate-12 procedural limit documented in C-62/WP-16 | WP-01/02/03/08/09/10/11/16/17; screens/01/03/05/06; `data/steps.md`; `data/verifiers.md`; `coverage-matrix.md`; gates 06/08/09/11/12 |
| Attack-report-5 decisions | **DOM policy:** gate-09 permits only labelled `input[type=text]` inside `[data-verify-card]` (never inside `<form>`) and allowlisted safe buttons `By hand`, `Data Lab (quick)`, `Use last lookup`; removes the undocumented `data-allowed-control` escape; still bans form/select/textarea/non-prediction radios/other inputs/inline onclick/mutation controls. **Canonical names:** `data/steps.md` `Title (exact)` is the single H1 + `ScreenMeta.title` (Home `Grow the Machine — The Part Wall`; area `wallName` = heading text after the trailing parenthetical scope descriptor removed, `title = AXX — wallName`); gate-08 compares all 18 areas + Home. **UAT DB path:** `resolveDbPath(explicit)` = trimmed explicit → `UAT_DB_PATH` → `/var/lib/pg-uat/uat-studio.sqlite`; createUatServer/main use it; gate-01 static + live health dbPath. **Checkout base:** canonical shared `checkout_front_base_url` rule (explicit override → TLS/staging/production public host → planned checkout listener; local yields `http://127.0.0.1:8083`); gate-05 local env test + live 302 `Location`. **Tracks test:** WP-03 negative source test builds needles with `concat!` so gate-03 whole-file grep passes after removal. **Data Lab failure copy:** canonical full `detail` sentences including fix in screens/08/09 + WP-02 + gate-03/09 (no separate fix field/mapping). | WP-01/02/03/06/09/10/11/15/16; screens/00/02/03/04/05/06/07/08/09; `data/areas.md`; `data/steps.md`; gates 01/03/05/08/09 |
| Checkout base URL | Shared derivation `checkout_front_base_url(config, plan)` in `service_env` (used by systemd env and `commands_local`): explicit `CHECKOUT_PUBLIC_BASE_URL`/`checkout.public_base_url` (trimmed, trailing `/` removed) wins; else `checkout.public_host` with public scheme/port (443/80 omitted) when `checkout.ssl=true` OR environment is staging/production; else planned checkout service listener (`http://127.0.0.1:8083` with the real local `deploy/deploy.local.env`: `DEPLOY_ENV=development`, `CHECKOUT_DOMAIN=checkout.pg.lan`, `CHECKOUT_SSL=false`, `CHECKOUT_HTTP_PORT=8083`). Never `checkout.pg.lan` or `:5103` locally; builder never edits `deploy/deploy.local.env` | WP-06; gate-05 live 302 `Location` + local env regression test |
| Data Lab | Exactly three server-side actions (`prepare-case-a`, `reset-case-a`, `find-case-b`) with real per-session preflight, typed confirmations, redaction and systemd credentials; old 27 actions removed (old route 404); no reset 404 branch; deterministic canonical Case B selection via search `AML-00021565` with full-pagination `pageSize=200` fallback; gate-03 also boots an isolated live UAT process without credential env/`CREDENTIALS_DIRECTORY` and asserts the exact failed preflight + cached `409 PREFLIGHT_FAILED` | `screens/08`; WP-02/03; `data/verifiers.md`; gate-03 |
| Verification | Read-only server verifiers; step screens never act for the tester; Data Lab is preparation only; verifier session authority list is the exact 13-key read set in `data/verifiers.md`; all verifier paths are edge `/api/v1/...`; verify body is `{}` or `{params}` only; `ctx.clients = { verifier, datalab, operator, caseBOwner }` from `createReadOnlyClients({readOnly:true})` with per-client fixed identity sessions, cross-edge GET only via `edgeGet(plane, fullPath)` (no token accessor), portal HTML via `ctx.clients.verifier.publicGet(url, opts)`; Case B canonical `merchantName` is the live Arabic trade name `زينب الغرياني للمواد الغذائية - مصراتة` (English legal name is secondary only) | `plan.md` §5/§6; `data/verifiers.md`; WP-03/04 |
| Product fixes | AML `ref_type::text` + case-ref search (`split_case_ref_search`/`push_case_ref_condition`); checkout return JSON/302 + shared `checkout_front_base_url` derivation (explicit override → TLS/staging/production public host → planned checkout listener; local `http://127.0.0.1:8083`) + status page + initial OTP field skip + OTP reference; Fake Rails Nginx `/ready`; poll-race UNKNOWN (`VERIFYING→UNKNOWN` already allowed; only conflict arm fix); WP-17 attempt detail enum casts (`status`, `env`, `feeBearer`, `settlementTarget`, `providerSource`, `providerEnvironment`), `attemptGroup.successCount` increment once/rollback on second success with typed `StoreError::AttemptGroupAlreadySucceeded` -> 409 `ATTEMPT_GROUP_ALREADY_SUCCEEDED` (never 500 `STORE_FAILURE`), and real `/transactions?linkId` filter; replacement tests: DB-backed SERVER_PDF 501 handlers and strict `REQUIRE_DB_TESTS=1` helpers | WP-05..WP-08, WP-17; gate-05/04/12 |
| Area & WAL verifier contracts | `area-a03` reads `summary.total`; `area-a08` reads `byDomain` as array of `{domain,count}` objects; `area-a02` reads `effectiveHealthState`/`byHealth`; `a13-backup-overview` reads `wal.archiveLagSeconds`, `wal.lagBytes`, `walArchiveHealthy` (no `?? 0` fallback); `a13-limits` uses the accurate reason: deploy control-host state backup receipt (including configured Google Drive mirror) is not exposed by any product API; two-host drill, cross-host recovery and separate Sandbox-plane drill are not available on this single test host; observed targets are dynamic (`local-repo`, `postgres-primary`, `wal-stream-postgres_core` in the snapshot) | `data/verifiers.md`; WP-04; gate-04; gate-08 |
| Exact copy conformance | `screens/06` authors folds for all six A13 actions; `screens/05` authors folds for B0 as well; `data/recipes.md` R1/R5 each combine into one six-fact procedure; `data/areas.md` authors no obstacle bullets (`firstAction.obstacles` is empty); `screens/03/05/06` author each action's obstacles verbatim in its own `**Obstacles for this action:**` list (no flat case-level list; 7/7/8 bullets distributed across actions; `none.` → `[]`); `a13-limits` carries authored fixed `failedReason`/`failedFixHint` schema strings; gate-08 compares normalized catalog copy exactly against authored screens/data for every fact, fold, per-action obstacle list and order, Home limits (6), `/states` statusLines/table/wording/moneyDefectRule, `/notes` sections/titles/lines/purpose, recipe, area field/first action, verifier params/requiredParams/expected and all 40 FAILED/fixHint rows, terms and chrome table; Case B prep card is `case-b-lookup` only and B1 has `case-b-reviewer-list`+`case-b-reviewer-detail` | `screens/03/04/05/06/09/10`, `screens/01`, `data/recipes.md`, `data/verifiers.md`, WP-01/09/10/11; gate-08 |
| Phase 5 | gate-10 is a Phase 5 fresh-reader evidence gate with cross-checked `reader-*.verifications.json` plus SQLite cross-check of session-id and ≥5 matching `uat_verification_logs` rows (`checkId`/`status`/`checkedAt` within 2 s) against `UAT_STUDIO_SQLITE` (default `/var/lib/pg-uat/uat-studio.sqlite`); named reader/facilitator attestation; procedural beyond SQLite cross-check because a builder controlling files and DB could forge both, operator owns outside attestation; never synthesised in Phase 4 | `plan.md` §8; gate-10 |
| Test DB | Scratch PostgreSQL 18 + Redis is provisioned by `gates/test-env.sh setup`; source `/tmp/opencode/uat-test-env/env.sh`; no hardcoded cluster URL/port; `REQUIRE_DB_TESTS=1` makes `state_or_skip`/`test_pool` helpers panic instead of skipping (WP-03 `seed_uat_db`, WP-14 admin/merchant SERVER_PDF + local `outbox_read_model_pg` pool, WP-17 admin_operations and pg-flow-engine adapters helpers) | `plan.md` §8; `IMPLEMENT.md` §0.1; WP-03/05/14/17 |
| Outbox replacement marker residual | WP-14's live-PG test is builder-authored; gate-12 requires the exact structured marker `OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2` only after SQL assertions and rollback, plus source scans for both read-model tables and rollback; accepted residual: a malicious test author could still fake the body. This procedural limit is stated explicitly in `coverage-matrix.md` C-62 and WP-16 | `plan.md` §9; WP-14; `coverage-matrix.md`; WP-16; gate-12; `REVIEW.md` |

## 2. Conditional stop rules (not open questions today)

If any of these occurs in Phase 4, write the exact file, line, command, observed text and question
here, mark the package blocked in `tracker.md`, and stop that package. Do not change authored
screens, data, plan or gates to work around it.

1. A live verifier endpoint returns 404 or its response field names/shape do not match the exact
   paths and keys in `data/verifiers.md` (for example AML detail `{case:{...}}`, attempt detail
   `{attempt:{...}, stepLogs:[...], attemptGroup:{successCount}}`, object-storage
   `health.mode`/`activeKekVersion`/`scrubErrorsCount`, backup `engineMode`/`wal.archiveLagSeconds`/
   `wal.lagBytes`/`latestDrill`, journal `lines[].glAccount.accountType`, approvals `byDomain`
   array, merchants `summary.total`). Record the exact JSON shape observed, the file and line, and
   stop. Do not guess, rename, map or rewrite verifier fields/copy to fit the observed payload,
   and do not update `data/verifiers.md` or authored screen copy to match it; only the owner may
   reconcile the contract.
2. `deploy/deploy.local.env` has neither an explicit `UAT_*_PASSWORD` nor `DEV_PASSWORD` for a
   required UAT key (source absent for that key), or an explicit `UAT_*_PASSWORD` ref does not
   resolve in the secret store. The operator must add/fix it; the builder must not generate,
   guess or write a secret or silently fall back. Record `[INPUT_REQUIRED]` or the naming error
   and stop.
3. `gates/test-env.sh setup` reports `[INPUT_REQUIRED] test PostgreSQL 18 / Redis unavailable` or
   fails to migrate the scratch databases. Record the exact error and stop; never skip DB tests.
4. A live product label differs from the exact text in `screens/**` (for example a menu path, page
   header, button label or stored status string). Record the live text; do not paraphrase or
   silently update the screen.
5. An existing product test asserts behaviour that contradicts an exact WP-05..WP-08 or WP-17
   change (for example a test expecting OTP on initiate, `(VERIFYING, UNKNOWN)` forbidden, or
   `attempt_groups.success_count` staying 0 after a committed success). Record the test and stop;
   only the owner may approve changing the contract.
6. A frozen golden-vector file or `MANIFEST.sha256` would need to change to pass a replacement
   test. Stop; frozen fixtures are byte-identical.
7. The deploy engine emits `[INPUT_REQUIRED]` or `AGENT_BYPASS_FORBIDDEN`, or a preflight/sudo/
   credential check fails. Never bypass.
8. The owner requests a change to the approved slice at the WP-09 checkpoint. Record the request
   here; Phase 3 plan/screens/data must be revised by the owner before WP-10 starts.

## 3. Phase 3 consistency notes (closed in this revision)

- Verifier catalog count is **40** ids (Case A 8 + Case B 6 + A13 6 + Data Lab 3 + areas 17).
  Area A13 uses its six `a13-*` verifiers; there is no `area-a13-*` or ghost
  `case-b-owner-ready` id. `data/steps.md`, WP-01/04/10, gate-04 and gate-08 all use 40; step B0
  has no verifier card.
- Work-package count is **17**: WP-01..WP-16 plus WP-17 (attempt projection, group success
  counter, real link filter); WP-17 is deployed with WP-05..WP-08 before gate-04 can pass live
  Case A Actions 1–7.
- Sandbox reset uses the product’s exact `RESET_CHECKLIST` codes
  (`MERCHANT_SCOPE_VERIFIED`, `LIVE_ISOLATION_CONFIRMED`, `RESET_IMPACT_ACKNOWLEDGED`,
  `AUTHORITY_CONFIRMED`) and `confirm: "RESET"`; admin-edge forwards `confirm`/`checklist` and
  moves `merchantId` to the query. No 404 missing-envelope branch.
- `case-a-healthy-scenario` expects the real baseline: failure 0%, latency 20–120 ms, SUBMIT
  weight 40, timeout-hang weight 14. `datalab-case-a-ready` checks link `status == "PENDING"` and
  the timeout scenario, not a use counter.
- Created screens: 42 routes exactly (Home, 7 Case A steps + prep, Case B + 5 steps, 18 areas incl.
  A13, areas index, Data Lab + 3 actions, states, help, reset, notes). All shell labels including
  progress/reset/jump/not-found are in `screens/00-shell-navigation.md`; no builder-written prose.
  Screens/06 and screens/10 state that snapshot counts/timestamps are point-in-time illustrations
  and gates do not require exact current counts (zero invariants such as WAL lag 0 are explicit).
- `case-b-reviewer-list` verifier card is on B1 (with `case-b-reviewer-detail`); the prep `/case-b`
  card is `case-b-lookup` only, matching `data/steps.md`, `screens/04` and `WP-10`.
- External file `data/verifiers.md` fixes `a13-limits`'s two required `failedReason`/`failedFixHint`
  schema strings and the `A01` proof uses the real top-level Jobs & Outbox field names
  (`unpublishedOutbox`, `auditOutboxQueued`, `jobs24h`, `failedNotifications`, `ledger`).
- Every Case A action, every Case B step (including B0), every A13 action and every area first
  action has exactly six authored facts and two authored folds; obstacles live ONLY inside each
  action's authored `**Obstacles for this action:**` block (per-action counts in `screens/03`,
  `05`, `06`; total Case A 7, Case B 7, A13 8; actions with `none.` have `[]`; areas none).
  R1 and R5 recipes each carry one six-fact procedure; gate-08 checks exact per-action normalized
  equality and flattened counts. Home has no prediction card/switches/verifier controls;
  `/states` exact copy includes the four `statusLines` and all 24 wording rows; `/notes` includes
  all four authored sections/lines; `VerifierSpec` carries `params` and `requiredParams`.
- Attack-report-4 closure notes: WP-01 redaction rules/unit test; WP-02 four fixed identities only
  (`verifier`/`datalab`/`operator`/`caseBOwner`) with `operatorGet` on every client and writable
  `datalab` client for Data Lab admin writes; WP-03 three strict `seed_uat_db` fixture tests and
  removal of `track_body`/`/api/runs`/tracks loop (non-empty tracks rejected); WP-08 HTTP-504
  missing-output fake for `MISSING_REQUIRED_OUTPUT`; WP-17 exact attempt fixture/cleanup; gate-11
  expanded scans; gate-08 exact limits/requiredParams/per-action obstacles; gate-09 best-effort
  interactive DOM scan; gate-06 11 blueprints; C-62/WP-16 gate-12 procedural limit.
- Test secrets: never print passwords, cookies, tokens or env values. Gate-10 evidence is Phase 5
  only, cross-checked against raw captured verifications JSON and UAT SQLite session/log rows.

## 4. Phase 4 stop records

### 2026-12-23 — WP-03 deploy blocked by expired Google Drive OAuth credential (`[INPUT_REQUIRED]`)

- **Package:** WP-03 Deploy credentials + `seed-uat` (depends WP-01/WP-02).
- **File / line:** `deploy/deploy.local.env` (git-ignored operator env; values not printed) enables
  mandatory control-host state backup with Google Drive OAuth 2.0; the refresh token is rejected
  for `state_backup.gdrive.oauth_refresh_token` during `pgctl up` preflight.
- **Command:** `./deploy/deploy.sh deploy/deploy.local.env --update --yes --verbose` (from the
  repo root; no other deploy env, no `--skip-*`/`--fresh`/`--force-fresh`/`--rotate-certs`).
- **Exit code:** `3` (stopped at `[2/16] preflight`, before remote mutation/upload).
- **Observed text:**
  ```text
  [P3] STATE_BACKUP_GDRIVE_UNREACHABLE@control: [INPUT_REQUIRED] STATE_BACKUP_GDRIVE_UNREACHABLE (state_backup.gdrive): [INPUT_REQUIRED] STATE_BACKUP_GDRIVE_AUTH_EXPIRED (state_backup.gdrive.oauth_refresh_token): Google OAuth 2.0 refresh token was revoked or expired (invalid_grant)
  ACTION_FOR_AGENT: STOP IMMEDIATELY. Do NOT pass --skip-*, --rotate-certs, --accept-new-host-keys, --allow-migration-without-backup, or --only, do NOT set DEPLOY_STATE_BACKUP_ENABLED=false or AUTO_GENERATE_MISSING_SECRETS=true, and do NOT invent placeholder secrets. Ask the user to provide or configure valid Google Drive credentials and folder access before retrying.
  ```
- **Stop rule:** §2 conditional stop 7 (deploy engine `[INPUT_REQUIRED]`/preflight credential
  failure) and `AGENTS.md` Deployment Safety (zero bypasses). The builder did not modify
  `deploy/deploy.local.env`, did not disable state backup, and did not pass any bypass flag.
- **Work completed before the stop:** WP-03 code, config/import/validation, unit env/credential
  upload/tracks removal, stages 13a–13e wiring, `deploy/deploy.env.example` placeholders, and all
  WP-03 crate/DB tests pass (`tracker.md` §4.3). Live deploy, stages 13a–13e, health/preflight and
  live gate-01/gate-02 remain pending the credential fix.
- **Minimal operator action/questions:** Can the operator refresh the Google Drive OAuth refresh
  token in the operator environment (e.g. `pgctl state gdrive-auth --env deploy/deploy.local.env`)
  or configure valid Google Drive credentials/folder access, then resume WP-03 by rerunning the
  exact `./deploy/deploy.sh deploy/deploy.local.env --update --yes --verbose` update deploy and
  the live gate-01/gate-02/health checks? WP-04 must not start until WP-03 is unblocked.
- **Resolved (2026-12-23):** the operator refreshed the Google Drive OAuth token with
  `pgctl state gdrive-auth --env deploy/deploy.local.env`; WP-03 resumed. A second defect surfaced
  and was fixed inside WP-03 (stage 13d `seed-uat` env needed inline testing-server attestation
  values); the update deploy then succeeded (exit 0, 16/16 verify, GDrive + server drills PASSED,
  `seed-uat` 4 accounts, UAT v2). Live gate-01 (after an owner-approved gate-01 CSRF-restore fix)
  and gate-02 pass; preflight 5/5. No open blocker remains for WP-03.

### 2026-12-23 — WP-04 live `area-a03-merchants` product shape vs `data/verifiers.md` (redacted `kybStatus`)

- **Package:** WP-04 Read-only verifiers (gate-04 live run after gate-11 29/29 and gate-03 25/25
  passed; implementation and deploy completed; this is a stop-and-record for this verifier, not
  weakened in code).
- **File / line:** `design/16-uat-redesign/build/data/verifiers.md:250` (`area-a03-merchants` source
  row: `{admin}/api/v1/admin/merchants?page=1&pageSize=100&search=Development` → `merchants[]` row
  `tradeName == "Development Test Merchant"`, `status`, `kybStatus`; expected “ACTIVE with KYB
  VERIFIED”); verifier session authorities fixed at `data/verifiers.md:107-113` (13 keys; no
  `compliance:read`/`merchant:write`/`*`); product redaction at
  `backend-rs/bins/core-rs/src/routes/admin_commerce/merchants.rs:280-320` and
  `common.rs:43-64` (`can_sensitive` requires `*`, `merchant:write`, `compliance:read` or
  `compliance:write`).
- **Command:** `bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh`
  (log `/tmp/opencode/wp-04-gate-04.log`).
- **Observed text:**
  ```text
  FAIL: area-a03-merchants expected PASSED, got FAILED
    observed: summary.total=66 summary.byStatus present=true merchant tradeName=Development Test Merchant status=ACTIVE kybStatus=key absent
    reason: Merchants summary did not return summary.total greater than 0, or Development Test Merchant was not found as ACTIVE with KYB VERIFIED.
  ```
  Exact live response for the verifier session (`uat.verifier@pg.dev`) against the Admin edge:
  ```json
  {
    "merchants": [
      {
        "id": "01a292ae-bb99-7724-b78d-facfd7e4f509",
        "tradeName": "Development Test Merchant",
        "status": "ACTIVE",
        "redactedFields": [
          "taxId", "registrationNo", "businessCategory", "riskTier", "kybStatus",
          "nextKybReviewAt", "suspensionNotes", "closedReasonCode", "closedNotes"
        ]
      }
    ],
    "total": 1,
    "page": 1,
    "pageSize": 100
  }
  ```
  `GET /api/v1/admin/merchants/01a292ae-bb99-7724-b78d-facfd7e4f509` with the same verifier
  session also returns HTTP 200 with `redactedFields` containing `kybStatus` and no `kybStatus`
  key. With `dev-admin@payment-gateway.local` the same list row includes
  `"kybStatus":"VERIFIED"` and `redactedFields: []`, confirming this is authority redaction, not a
  missing DB column.
- **Stop rule:** §2 conditional stop rule 1 (product response field shape does not match
  `data/verifiers.md`). `area-a03-merchants` was implemented strictly requiring `kybStatus ===
  "VERIFIED"` per the authored contract and now honestly returns FAILED live; no verifier field was
  weakened, mapped or renamed.
- **Minimal question:** Which side should the owner reconcile — should the verifier session gain
  the sensitive-merchant authority (e.g. `compliance:read` or `merchant:write`, requiring an
  explicit change to `data/verifiers.md:107-113` and WP-03 `seed-uat`), should admin commerce treat
  `kyb:read` as `can_sensitive`, or should `area-a03-merchants` expect the redacted shape? Until
  owner reconciliation this one gate-04 verifier cannot pass.
- **Owner reconciliation (2026-12-23):** added read-only `compliance:read` as the 14th effective
  authority of the dedicated verifier session `uat.verifier@pg.dev` (still no write/maker/checker
  authority; operator refusal verifier unaffected). Updated `data/verifiers.md`, `admin.rs`,
  `seed_uat_db.rs` tests; rebuilt/redeployed core and reran `seed-uat` (4 accounts active).
  `area-a03-merchants` now passes live gate-04; no product redaction change was made.

### 2026-12-23 — WP-04 observed seed drift: Case B merchant payment row is `VERIFYING`, not `CREATED`

- **Package:** WP-04 (gate-04 live observation; verifier kept strict per `data/verifiers.md:197-198`
  and `data/expected-states.md:34`).
- **Command:** `bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh`.
- **Observed text:**
  ```text
  FAIL: case-b-merchant-row expected PASSED, got FAILED
    observed: ... merchant payments row reference=PA-MXVMDH1X-9D1A69552A status=VERIFYING substatus=AML_HOLD ...
  ```
  `GET /api/v1/merchant/payments?page=1&pageSize=200` (owning merchant session) returns the
  canonical Reference row with `"status":"VERIFYING"`, `"substatus":"AML_HOLD"`,
  `"customerLabel":"094****863"`, `"merchantId":"10be6c18-d37b-747e-8889-0000000000e2"` and no
  confidential keys; data drift is outside WP-04 (no product data was mutated by WP-04).
  Gate-04 `case-b-same-record` also fails on the same status plus the WP-05 pending AML detail
  HTTP 500. Proposed question: re-check whether the seeded Case B attempt should be reset to
  `CREATED`/`AML_HOLD` or the expected-states snapshot updated before gate-04 sign-off.
- **Owner reconciliation (2026-12-23):** keep the authored `CREATED`/`AML_HOLD` fixture stable;
  WP-08 will exclude `AML_HOLD`/`AML_VOID` held attempts from `PollWorker` polling (and reset the
  canonical Case B attempt fixture to `CREATED` on the local test server) instead of weakening the
  verifier. Re-run gate-04 after WP-05 and WP-08 deploy.
- **Fixture reset recorded (2026-12-23, WP-08):** implemented the owner-approved held-attempt guard
  in `pg-workers/src/poll.rs` (`POLL_CLAIM_SQL` adds
  `AND COALESCE(substatus, '') NOT IN ('AML_HOLD', 'AML_VOID')`; named unit test
  `held_attempts_are_not_claimed_by_poll_worker`), deployed Live core and Sandbox core
  (`--update --only=core`, then `--update --only=sandbox`, release `v0.1.0-ec7bae08`), and reset the
  canonical Case B attempt on the local test server Live database using the deploy-env DB
  credentials silently (values never printed): `payment_attempts.id =
  '10be6c18-d37b-747e-8889-0000000137a4'` to `status='CREATED'`, `substatus='AML_HOLD'`,
  `canonical_error=NULL`, `terminal_at=NULL`, `next_check_at=NULL`. Verified row:
  `10be6c18-d37b-747e-8889-0000000137a4|CREATED|AML_HOLD|||` (re-verified unchanged after
  gate-04). Gate-04 now passes `case-b-merchant-row` and `case-b-same-record`; remaining gate-04
  failures are only the WP-17/live Case A Actions 1–7 block (65 passed / 8 failed).

### 2026-12-23 — WP-17 live gate-04 blocked by 3 failures from two out-of-package contradictions

- **Package:** WP-17 Product attempt projection, group success counter, link filter (source,
  strict DB tests, deploy and gate-05 completed; live gate-04 stops at 70 passed / 3 failed).
- **What is verified working:** named DB tests pass under `REQUIRE_DB_TESTS=1`
  (`attempt_detail_projects_enum_columns_as_text`, `transaction_list_filters_by_link_id`,
  `slot_commit_increments_attempt_group_success_count_once`); `cargo fmt --all --check`,
  `cargo clippy -p core-rs -p pg-flow-engine --all-targets -- -D warnings`,
  `cargo test -p pg-flow-engine --lib` (117 passed) and `adapters_db` (12 passed) pass; core and
  sandbox deployed with `deploy/deploy.local.env` only (release `v0.1.0-bd32507f`, 430 s + 139 s,
  3/3 fleet verify each); gate-05 PASS 42 checks; gate-04 70 passed / 3 failed. The six enum
  projections, `attemptGroup.successCount=1`, and the real `linkId` filter work live:
  `GET /api/v1/admin/sandbox/mirror/attempts/<id>` after initiate returns
  `status=AWAITING_CUSTOMER, env=SANDBOX, feeBearer=MERCHANT_ABSORBS, settlementTarget=PLATFORM_CLEARING,
  providerSource=EMULATED_FAKE_RAILS, providerEnvironment=EMULATOR`, after success `SUCCEEDED`
  with `attemptGroup.successCount=1`, and `GET /api/v1/admin/sandbox/mirror/transactions?linkId=<id>`
  returns exactly the one attempt (`total=1`).
- **Stop rule:** §2 conditional stop rule 1 (product response/gate contract mismatch) plus WP-17
  `Must NOT touch` (no Fake Rails code, no UAT verifier code/specs, no gates/plan/screens/data).
- **Command:** `bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh`
  (log `/tmp/opencode/wp-17-gate-04.log`), exit `1`, `GATE FAILED (3 failed, 70 passed)`.
- **Observed gate-04 failures (exact):**
  ```text
  PASS: live attempt detail projects status/env/feeBearer/settlementTarget/providerSource/providerEnvironment (AWAITING_CUSTOMER)
  PASS: case-a-initiate PASSED
  PASS: case-a-timeout PASSED
  PASS: case-a-no-charge PASSED
  PASS: case-a-healthy-scenario PASSED
  observed: Fake Rails plane=SANDBOX Fake Rails row status=PAID settled=125.0000 held=125.0000 attempt.status=UNKNOWN attempt.ledgerEntryId=null
  reason: The Fake Rails transaction is not PAID with settled_amount_lyd 125.0000 and held amount captured.
  FAIL: case-a-bank-approve expected PASSED, got FAILED
  PASS: live Action 6 return ?format=json returns 200 JSON SUCCEEDED without redirect
  PASS: case-a-resolved PASSED
  PASS: live Action 7 replay returned 200 same attemptId SUCCEEDED
  observed: attempt.status=SUCCEEDED attempt.reference=present attempt.linkId=present attemptGroup.successCount=1 link attempt rows=0 total=0 oneAttempt=false journal entries for the attempt=1 journal balanced=true totalDebit=126.5000 totalCredit=126.5000 lines=5 journal five expected lines matched=true Fake Rails transactions
  reason: Replay produced a different attempt id, more than one attempt group success, more than one journal entry or more than one Fake Rails transaction.
  FAIL: case-a-replay expected PASSED, got FAILED
  PASS: live final attempt detail is SUCCEEDED with non-empty enum fields and attemptGroup.successCount=1
  FAIL: live /transactions?linkId filter failed (HTTP 200, BAD total=0 rows=0)
  ```
- **Contradiction 1 — Live `/transactions?linkId` cannot see a Sandbox attempt (2 failures:
  `case-a-replay` link-list check and gate-04 direct check).**
  `data/areas.md:122` states `A Sandbox attempt is never in this Live list — open Admin → Sandbox
  Live Mirror → Sandbox Transactions (/sandbox/mirror/transactions)` and
  `screens/03-case-a-walk.md:74` states the Live Operations → Transactions list **must not**
  contain the Sandbox attempt. Yet `data/verifiers.md:161` directs `case-a-replay` to call
  `{admin}/api/v1/admin/transactions?linkId=<attempt.linkId>&page=1&pageSize=20` (Live admin
  client; `uat-studio/server/verifiers/case-a.ts:835-860`), and
  `gates/gate-04-verifiers-live.sh:470-483` asserts the same Live endpoint returns `total=1` for
  the Sandbox attempt. Live reproduction on the deployed stack (fresh prepared Sandbox Edfali
  attempt; IDs masked):
  ```text
  GET /api/v1/admin/transactions?linkId=<attempt.linkId>&page=1&pageSize=20  (HTTP 200)
  {"transactions": [], "total": 0, "page": 1, "pageSize": 20}
  GET /api/v1/admin/sandbox/mirror/transactions?linkId=<attempt.linkId>&page=1&pageSize=20  (HTTP 200)
  {"transactions": [{"id": "<uuid>", "status": "AWAITING_CUSTOMER", "requestedAmount": "125.0000",
    "currency": "LYD", "reference": "PA-…", "providerSource": "EMULATED_FAKE_RAILS",
    "providerEnvironment": "EMULATOR", "ledgerEntryId": null, ...}], "total": 1, "page": 1, "pageSize": 20}
  ```
  WP-17's real filter works (see mirror total 1 above and the DB test); the Live plane has no row
  for a Sandbox link by design, so no allowed WP-17 change can make the Live endpoint return the
  Sandbox attempt. Fix requires an owner decision to point the verifier and gate at
  `/api/v1/admin/sandbox/mirror/transactions?linkId=...` (and correct `data/verifiers.md:161`/gate
  text), or an owner directive for a different product contract. Builder did not edit
  `data/**`, `plan.md`, `screens/**`, `gates/**` or the UAT verifier.
- **Contradiction 2 — Fake Rails `APPROVE` leaves `held_amount_lyd` at `125.0000` while verifier
  requires it cleared (`case-a-bank-approve`).** `uat-studio/server/verifiers/case-a.ts:69-72`
  (`heldAmountCleared`) accepts only `null`/empty/`0.0000`/`0`; line 682-688 requires
  `heldCleared`. Fake Rails admin action path
  `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs:7313+` forwards to
  `backend-rs/bins/fake-rails-rs/src/portal.rs:2489-2512` `transaction_action("APPROVE")`, which
  calls `capture_hold_conn` and patches only `status=PAID` + `settled_amount_lyd=125.0000`; it
  never clears `fake_transactions.held_amount_lyd`. Live exact state:
  ```text
  before approve: {"status": "AWAITING_ACTION", "held_amount_lyd": "125.0000", "settled_amount_lyd": null}
  after APPROVE 200: {"status": "PAID", "held_amount_lyd": "125.0000", "settled_amount_lyd": "125.0000"}
  attempt after approve: {"status": "UNKNOWN", "ledgerEntryId": null, "attemptGroup.successCount": 0}
  ```
  The verifier's residual attempt check (`attempt.status` non-empty) passes with `UNKNOWN`; the
  observed FAIL reason is the uncleared held display. WP-17 `Must NOT touch` includes Fake Rails
  code, so fixing `held_amount_lyd` clearing in Fake Rails requires owner approval/an explicit
  work-package scope (or the owner must revise the verifier expectation); builder did not edit
  Fake Rails or weaken the verifier.
- **Minimal owner questions:** (1) May WP-04's `case-a-replay` and gate-04 query the Sandbox
  mirror endpoint `/api/v1/admin/sandbox/mirror/transactions?linkId=...` (matching
  `data/areas.md:122` and `screens/03:74`) instead of Live `/transactions?linkId=...`, updating
  `data/verifiers.md:161` and gate-04 accordingly? (2) Should Fake Rails clear
  `held_amount_lyd` to null/0 when capturing an approved transaction (owner-approved product fix
  in a package that may touch Fake Rails), or should the verifier accept held=settled on `PAID`?
  Until these are reconciled, WP-17 code is complete and committed but live gate-04 cannot reach
  40/40 (remaining failures are exactly these 3 checks).
- **Owner reconciliation (2026-12-23):** (1) point `case-a-replay` and gate-04 at the Sandbox mirror
  `/api/v1/admin/sandbox/mirror/transactions?linkId=...` (matching `areas.md`/`screens/03`); update
  `data/verifiers.md` wording accordingly. (2) `held_amount_lyd` on a PAID Fake Rails transaction is
  an informational display field and may remain 125.0000 or be cleared; the verifier requires
  `status=PAID` and `settled_amount_lyd=125.0000` (account hold capture is covered by Fake Rails
  account flow), no Fake Rails code change. Applied to `uat-studio/server/verifiers/case-a.ts`,
  its unit test, `data/verifiers.md` and `gates/gate-04-verifiers-live.sh`; rebuilt/deployed UAT
  (`--only=uat-studio`, release `v0.1.0-3e826f31`) and gate-04 passed **73/73** (all 40 verifiers
  + live Case A Actions 1–7 + healthy scenario). WP-17 marked done.

### 2026-12-23 — WP-09 owner checkpoint: gate-08 has two latent array-vs-number comparisons that will block WP-10

- **Package:** WP-09 (expected-red gate-08 run recorded in `tracker.md` §4.10).
- **Files/lines:** `design/16-uat-redesign/build/gates/gate-08-content-check.ts:543` and
  `design/16-uat-redesign/build/gates/gate-08-content-check.ts:575`.
- **Defect:** line 543 checks `sections.length === caseA && sections.length === 7` where
  `caseA` is `mod.CASE_A_ACTIONS` (an array), and line 575 checks
  `sections.length === caseB && sections.length === 5` where `caseB` is `mod.CASE_B_ACTIONS`
  (an array). A number is never strictly equal to an array, so both checks fail even when the
  section count is exactly right.
- **Observed real gate-08 output after WP-09 content is exact (only WP-10/Case B failures + these):**
  ```text
  FAIL: authored screens/03 has 7 Action sections — got 7
  FAIL: authored screens/05 has 5 Step sections — got 5
  ```
  All other WP-09 content-conformance checks pass (11/12 wrapper checks pass; the single wrapper
  fail is the Case B/CONTENT CHECK exit 1 with 22 inner failures: 2 latent comparison defects and
  20 expected WP-10 Case B / 42-screen items).
- **Minimal question:** May the owner approve correcting those two gate expressions to
  `sections.length === caseA.length && sections.length === 7` (and `caseB.length`) before WP-10, or
  is a different gate revision intended? No gate, plan, screens, data or coverage file was edited
  by the builder.
- **Non-blocking note (resolves in WP-10):** WP-09 `getCatalogSummary()` returns
  `{screens:36, steps:13, areas:18, actions:3, verifiers:40}` because WP-09 implements 36 routes and
  WP-10 appends the six Case B routes. Consequently the footer/reset line is `0 of 36 screens
  visited` in this package while gate-09 `/reset` expects `0 of 42 screens visited`; WP-10's six
  appended screens make `summary.screens` 42 and resolve the count without changing the UI rule
  (`total = summary.screens`).

- **Owner resolution (2026-12-23):** fixed the three gate-08 comparisons to use `.length`; gate-08 rerun now shows only the expected WP-10 Case B/42-screen failures (21). WP-10 proceeds.

### 2026-12-23 — Phase 5 gate-10 reader provenance clarification (owner)

- **Context:** final-plan §4.8 specifies fresh isolated agents (preferably weaker models) with only UAT screens/browser/accounts; gate-10's label is "named human reader". This workspace is agent-run and cannot supply a human reader.
- **Owner decision:** accept two fresh, isolated AI reader sessions as Phase 5 readers when their `reader-*.md` files truthfully identify them as fresh agent readers (no human disguise), carry facilitator attestation, distinct real UAT session ids and raw captured `VerificationResult` JSON that gate-10 cross-checks against UAT SQLite `uat_sessions`/`uat_verification_logs` (≥5 identical rows). This is a procedural-evidence limit, recorded, not a security proof. Gate-10 script regex/behavior unchanged.
- **Also recorded:** `build/REVIEW.md` §6 is the owner-approved Phase 5 reviewer protocol (the earlier sections were the Phase 3 plan-quality review); no plan/gate contract changed.

### 2026-12-23 — Phase 5 gate-10 placeholder regex false positive (owner revision)

- **Observed:** gate-10 rejected both real reader evidence files as `contains placeholder wording` because its grep matched the normal product status word `Pending` inside reader transcripts (e.g. pending payment links / pending approvals).
- **Owner decision:** narrowed the placeholder check to the three placeholder words without the pipe notation, instead of matching ordinary product status `Pending`; reader evidence files unchanged. Re-ran gate-10 with a read-only SQLite snapshot (`UAT_STUDIO_SQLITE=/tmp/opencode/uat-sqlite-snapshot/uat-studio.sqlite`; file created by pguat/root snapshot because `/var/lib/pg-uat` is 0750 pguat) -> **GATE PASSED (35 checks)**, both sessions' JSON rows match SQLite within 2 s.


### 2026-12-23 — Phase 5 review failures accepted as owner-approved work packages WP-18..WP-25

- **Context:** the first independent Phase 5 review (`build/reviews/phase5-review.md`) returned FAIL and required WP-18..WP-25 before a repeat review.
- **Owner decision (WP-18):** exclude `design/16-uat-redesign/phase5-evidence/**` and `design/16-uat-redesign/build/reviews/**` from the `design/**/*.md` source-map scan in `scripts/project-design/check.ts` (they are procedural verification records, not design authority). Reworded the prior gate-10 placeholder note above without the literal banned substring.
- **Owner decision (WP-19):** glossary matching must skip terms embedded inside emails, URLs, paths and technical identifiers (`- . / @ _ : ://` token contexts); add regression tests.
- **Owner decision (WP-20):** approved UAT screen/data/catalog/web edits: Data Lab quick instructions and future-tense preview list; Case B B0 Sandbox sections; A13 storage-mode label and delta-row search instruction; B1/B4 drawer/copy (product drawer renders Confidential, Trigger reason and Reviewer notes rows); A05/A11 point-in-time snapshot wording; missing canonical terms/codes and wall metaphors; `/notes` purpose capitalisation. Any required gate-08 expectation update is also owner-approved for these exact copy changes.
- **Owner decision (WP-21):** product fixes: Sandbox mirror transaction provider badge plane; merchant dashboard graceful `APP_SCOPE_RESTRICTED` state; clear stale `canonical_error` on final terminal SUCCEEDED.
- **Owner decision (WP-22):** UAT SQLite startup migration drops legacy old-UAT tables (`uat_runs`, `step_results`, `check_results`, `defects`, `action_logs`) so old test tokens are purged.
- **Owner decision (WP-23):** coverage-matrix code-location and evidence corrections (11 stale paths, C-18 Live-vs-mirror wording, named-test evidence).
- **Owner decision (WP-24):** `gates/test-env.sh` starts scratch PostgreSQL with `shared_preload_libraries=pg_stat_statements`; harden the load-sensitive guide-search timing test.
- **Owner decision (WP-25):** after deploy, run fresh isolated AI readers over the full required scope (all 18 areas, reset progress, Home, both cases by hand and Data Lab, A13, states/help/notes), refresh readable SQLite snapshot, rerun gate-10 and repeat Phase 5 review.
