# REVIEW — Phase 3 build plan quality review

**Status:** Phase 3 deliverable, revised after adversarial attack reports 1, 2, 3, 4 and 5; ready
for Gate B approval. Every work package is executable from the files in this folder, every gate is
runnable and was re-run on 2026-12-23 against the unmodified tree; all 12 gates fail today for the
expected missing-implementation reasons (real output in `tracker.md`). Every finding in
`attack-report-1.md`, `attack-report-2.md`, `attack-report-3.md`, `attack-report-4.md` and
`attack-report-5.md` was verified against the repo, fixed in `build/**` and mapped in
`attack-report-1-fixes.md` / `attack-report-2-fixes.md` / `attack-report-3-fixes.md` /
`attack-report-4-fixes.md` / `attack-report-5-fixes.md`. No open
design choice blocks Phase 4. 17 work packages (WP-01..WP-16 plus WP-17).

**Scope reviewed:** `plan.md`, `IMPLEMENT.md`, `REVIEW.md`, `tracker.md`, `questions.md`,
`coverage-matrix.md`, `attack-report-1.md`, `attack-report-1-fixes.md`, `attack-report-2.md`,
`attack-report-2-fixes.md`, `attack-report-3.md`, `attack-report-3-fixes.md`,
`attack-report-4.md`, `attack-report-4-fixes.md`, `attack-report-5.md`,
`attack-report-5-fixes.md`, `screens/00`–`10`,
`data/{terms,areas,recipes,steps,verifiers,expected-states}.md`,
`work-packages/WP-01`–`17`, `gates/**` (12 scripts + `_lib.sh` + `test-env.sh` + 2 TS helpers).

## 1. Owner / design decisions carried without ambiguity

| Decision | Recorded in | Implementation / proof |
|---|---|---|
| Concept L5 “Grow the Machine — The Part Wall” with definitions-on-demand, prediction and the 125.0000 LYD thread only | `plan.md`; `screens/00`/`01`; WP-09 | Home wall, wall band, brass pin, single carried 125 LYD example; prediction cards on Case A/Case B/A13 only (not Home); gate-08 typed content + exact copy; gate-09 wall/prediction checks |
| Arabic scope: tutorial body English only; chrome/nav/buttons/folds/state labels/progress/reset/jump/not-found bilingual EN+AR with RTL | `plan.md`; `screens/00` table; WP-12 | Complete `CHROME_EN`/`CHROME_AR` keys incl. `brand`/`languageSwitch` exceptions; gate-08 key parity/exact values/AR-character rule; gate-09 `lang=ar dir=rtl`, multiple Arabic labels, English H1/LTR body, Arabic reset success |
| R8 boundary: remove TS-to-Rust migration-parity UI/docs/tests, keep money/backup/storage parity, frozen golden vectors and historical TRACKER rows; add named Rust replacements | `plan.md` §7; WP-13/14/15; gate-06/12 | Banned paths/content scans (backend + generated blueprints + docs + parts + UAT), replacement files, positive boundaries, frozen MANIFEST, gate-12 behavioural parity tests + exact structured outbox marker/source scans and schema/routes/migrate gates; gate-06 runs project-design build --check/check.ts after WP-15 regenerates all 11 blueprints |
| Local test server only via `deploy/deploy.local.env`; never production; never `--fresh`; missing inputs stop | `plan.md`; WP-03/16; `IMPLEMENT.md` | Deploy commands use `--update` only; `[INPUT_REQUIRED]` wording; each UAT password resolves per-key explicit ref or existing `DEV_PASSWORD`; explicit unresolved ref errors without fallback; `CHECKOUT_PUBLIC_BASE_URL` optional/derived; no secret values in plan/tests |
| Product/Data Lab fixes in scope (server credentials, real per-session preflight, redaction, AML detail/search, checkout return/status/OTP, Fake Rails `/ready`, poll race, attempt projection/group success/link filter) | WP-02..WP-08, WP-17; gates 03/04/05/12 | Exact code changes, exact tests, live checks and gates; WP-17 ordered before live gate-04; full Case A Actions 1–7 live |
| Canonical Case B `merchantName` = Arabic trade name `زينب الغرياني للمواد الغذائية - مصراتة`; English legal name secondary only | `data/verifiers.md`; `data/expected-states.md`; `screens/04/05/10`; WP-02/04/10 | Live API resolves `m.trade_name`; WP-02 lookup requires the Arabic string; gate-03/04 assert it |
| Read-only verification; Data Lab preparation-only; two preparation ways per case | `plan.md` §5/§6; WP-02/04/09; gate-03/04/11 | Three fixed Data Lab actions; canonical Item 3 selection; preflight per session; ProductClient readOnly guard; exact `[data-verify-card]` labelled-input + allowlisted safe-control DOM hygiene policy on non-Data-Lab routes (gate-09; not a security boundary) |

## 2. Attack-report-1..5 fixes (full maps in the five fix files)

| ID | Correction | Where fixed | Gate that holds it |
|---|---|---|---|
| BL-01 | Canonical Arabic merchant trade name everywhere; English legal name secondary only | `data/verifiers.md`, `data/expected-states.md`, `screens/04/05/10`, WP-02/04/10 | gate-03 find-case-b; gate-08 exact copy/strings; gate-04 reviewer/list/same-record |
| BL-02 | Attempt detail enum casts, attempt-group success counter increment/rollback, real `/transactions?linkId` filter | WP-17; `data/verifiers.md`; `screens/03`; `expected-states`; gate-04 live assertions | gate-04 Actions 1–7 (non-empty six enum fields, status transitions, `attemptGroup.successCount==1`, linkId total 1); WP-17 named DB tests |
| BL-03 | WP-03 credential/model instructions use existing `Credential{id,path}`/`Credential::new(id,"pg-uat-studio",file)` and `RemoteRunner::upload(path,0o400,bytes)`; no nonexistent fields/actuator owner change; exact secret refs and upload location | WP-03; `plan.md` §4; `questions.md`; `IMPLEMENT.md` §4 | `pgctl`/`service_uat`/`systemd` unit tests in WP-03; deploy 13d/13e; gate-01/02 live |
| BL-04 | No UAT `Role`/planner/service_env/`pgctl local up`/`EnvironmentFile`/`config.env`; inline non-secret env + `LoadCredential`; stage 13d always-run `seed-uat` with own marker and stdin-only env; 13a–13e order | WP-03; `plan.md` §4; `IMPLEMENT.md` §4; `questions.md` | WP-03 crate tests; deploy check; gate-01/02 |
| BL-05 | `area-a03` reads `summary.total`; `area-a08` `byDomain` is array of `{domain,count}` objects; exact area fields listed | `data/verifiers.md`; `screens/07`; WP-04; gate-04 | gate-04 area verifiers; gate-08 exact expected/failure copy |
| M-01 | `a13-backup-overview` reads real `wal.archiveLagSeconds`, `wal.lagBytes`, `walArchiveHealthy`; no `?? 0`; gate-04 checks observed WAL fields | `data/verifiers.md`; `screens/06`; WP-04; gate-04 | gate-04 concrete observed check + exact specs; gate-08 |
| M-02 | Accurate single-host limit reason: deploy control-host state backup receipt (with configured Google Drive mirror) not exposed by product API; two-host/cross-host/Sandbox-plane drill unavailable | `data/verifiers.md`; `screens/06/10`; `data/areas.md`; WP-04; gate-04 | gate-04 exact `a13-limits` reason; gate-08 exact copy |
| M-03 | Gate-03 boots isolated live UAT process with credentials/`CREDENTIALS_DIRECTORY` unset, asserts exact failed preflight detail and cached `409 PREFLIGHT_FAILED`; no marker greps | `gates/gate-03-datalab-live.sh` | gate-03 live isolated negative checks + unit tests |
| M-04 | Gate-04 runs full live Case A Actions 1–7 (initiate, timeout confirm, no-charge, healthy, approve, JSON return inquiry, resolved, replay, projection/group/link assertions); fake-id probes are negative-only | `gates/gate-04-verifiers-live.sh`; WP-04/09/17; `coverage-matrix.md` | gate-04 full live path; WP-17 tests |
| M-05 | Gate-05 live checkout return JSON verifies real known-SUCCEEDED attempt returns 200 JSON without redirect, plus separate 404 JSON error path; report-5 adds live 302 `Location` assertion on local `http://127.0.0.1:8083/pay/status` | `gates/gate-05-product-fixes.sh`; WP-06 | gate-05 live success + error paths + 302 Location; named checkout-edge + base derivation tests |
| M-06 | Gate-09 positive live preflight asserts all-green line and Run enabled after exact phrase; separate mocked failed-preflight context asserts error line + disabled Run | `gates/gate-09-browser-check.ts`; WP-16 | gate-09 both tests |
| M-07 | Gate-10 cross-checks session-id and ≥5 verification rows against UAT SQLite `uat_sessions`/`uat_verification_logs` within 2s; procedural named-attestation limit documented | `gates/gate-10-doit-evidence.sh`; `plan.md` §8; `questions.md`; `IMPLEMENT.md` §5 | gate-10 (Phase 5 only) |
| M-08 | Gate-08 exact normalized copy conformance for all facts/folds/obstacles/recipes/areas/verifiers/terms/chrome against authored screens/data; B0 and A13 folds authored consistently; R1/R5 recipes merged to six facts | `gates/gate-08-content-check.ts`, `gates/gate-08-content-conformance.sh`; `screens/05/06`; `data/recipes.md`; WP-09/10 | gate-08 content check |
| M-09 | Deterministic `AML-00021565` lookup: search first, full-page `pageSize=200` pagination fallback, exact canonical id/ref/merchant match; never rely on first 50 unfiltered | `data/verifiers.md`; WP-02/04; gate-03 | gate-03 prepared/lookup; gate-04 Case B |
| m-01 | `area-a02` exact live fields `effectiveHealthState`, `gatewayHealthState`, `byHealth`, `status` | `data/verifiers.md`; WP-04 | gate-04/gate-08 |
| m-02 | WP-02 preflight wording says `prepare-case-a` and `reset-case-a` have five checks, `find-case-b` has four | WP-02 | gate-03 exact check sets |
| m-03 | Per-key password resolution `explicit_ref || dev_password`; explicit present-but-missing ref errors (no fallback); validation in WP-03/plan | WP-03; `plan.md` §4; `questions.md` | WP-03 unit tests; deploy validation |
| m-04 | `a13-limits` observed targets are dynamic; snapshot example includes `local-repo`, `postgres-primary`, `wal-stream-postgres_core` | `data/verifiers.md`; WP-04 | gate-08 exact spec |
| m-05 | Gate-12 requires exact structured `OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2` after SQL assertions/rollback, plus source scans for both tables/rollback; residual documented | WP-14; `gates/gate-12-r8-replacements.sh`; `plan.md` §9; `questions.md` | gate-12 |
| m-06 | Snapshot counts/timestamps marked illustrative; gates assert structural/zero invariants and report observed live numbers, not current counts | `screens/06/10`; `plan.md` §9; gate-04/09 | gate-08/09; gate-04 observed checks |

Additional coherence fixes from the attack-2 review: `screens/05` B0 and all six `screens/06`
A13 actions gained authored folds (all actions now six facts + two folds); `data/recipes.md` R1
and R5 each merged into one six-fact procedure; `data/verifiers.md` Case B merchant bullet
duplication removed; `WP-03` `lab_merchant_id` field corrected in attack-3 to a validated `String`
with `uuid.workspace = true` and `Uuid::parse_str` validation (schemars has no UUID feature), and
`seed-uat` uses `CoreConfig::deployment_environment.is_production()`; `coverage-matrix`
C-13/C-14/
C-15/C-17/C-18/C-21/C-23/C-57/C-62 updated with WP-17 and real live Case A coverage; plan/
IMPLEMENT/questions updated to 17 packages and the new gate semantics.

**Attack-report-4 closure (full map in `attack-report-4-fixes.md`):**
- R4-BLK-01: WP-01 redaction rules are value-only headers stopping at whitespace, cover
  `cookie=`/bare `key=`, keep literal `password|token` for gate-02's static grep and include the
  exact gate-02 matrix unit test (preserving `userId=1`).
- R4-MJ-01: WP-17 defines the exact FK-valid `insert_attempt_fixture`/cleanup SQL and derives
  every assertion from inserted/selected row values (no assumed seeded/test-server row).
- R4-MJ-02: WP-03 `seed_uat_db.rs` has three strict DB tests with exact fixtures: empty-DB
  fallback (`CASE_B_MERCHANT_NOT_FOUND`, staff assertions), canonical merchant row binding, and
  full AML-case/attempt join graph binding.
- R4-MJ-03: WP-02/WP-03 define exactly four fixed identities/emails/passwords/LoadCredential
  files; no `admin`/`merchant` identity or extra credential; Data Lab admin writes use
  `datalab`/`UAT_DATA_LAB_PASSWORD`, `operatorGet` exists on every client, and `DEV_PASSWORD` is
  only the deploy-time fallback filling the same four files; gate-11 enforces the mapping.
- R4-MJ-04: WP-08 models the live HTTP 504 response missing required outputs (producing
  `MISSING_REQUIRED_OUTPUT: status, provider_reference`), with exact `PollRaceStore`, SUBMIT flow
  and egress fakes; `EgressError::timeout()` keeps `Gateway request timed out`.
- R4-MJ-05: WP-03 removes `track_body` and the `/api/runs` tracks loop/test, rejects non-empty
  `UAT_STUDIO_TRACKS` in validation, and asserts no `/api/runs` in source; WP-01 route list and
  gate-01/gate-03 enforce it.
- R4-MJ-06: gate-11 scans `routes/datalab.ts`, `server/datalab/**`, verifier files and any new
  server file outside the reviewed allowlist for raw fetch/SQL/fs/process/dynamic-import/eval and
  suspicious computed access; verify route must import/call registry `runVerifier`; static scan is
  stated as defense-in-depth, runtime ProductClient guard primary.
- R4-MJ-07: gate-08 now performs normalized exact-copy assertions for Home limits (6), `/notes`
  sections/titles/lines/purpose, and `/states` statusLines/table/wording/moneyDefectRule; C-63
  states the real enforcement.
- R4-MJ-08: Case A/B/A13 obstacle bullets are authored inside each action's own
  `**Obstacles for this action:**` block in screens/03/05/06 (no flat list) and gate-08 asserts
  per-action exact membership/order and totals (7/7/8).
- R4-m-01..m-05: Home controls copy removes prediction/switches/verifier; `VerifierSpec` adds
  `requiredParams` and `PARAMS_BY_CHECK` carries allowed/required derived from the `?` table with
  gate-08 exact validation; gate-09 scans every non-Data-Lab interactive element/link/form/input/
  select as best-effort hygiene (not a security boundary); gate-06 checks all 11 blueprints
  non-vacuously; gate-12's builder-authored marker limit is recorded in C-62 and WP-16.

**Attack-report-5 closure (full map in `attack-report-5-fixes.md`):**
- R5-BLK-01: gate-09's DOM policy allows exactly labelled `input[type=text]` inside
  `[data-verify-card]` and allowlists the authored safe buttons `By hand`, `Data Lab (quick)`,
  `Use last lookup`; the undocumented `data-allowed-control` escape is removed; forms, selects,
  textareas, non-prediction radios/checkboxes, other input types, inline `onclick` and mutation
  controls remain forbidden. Screens/00 authors the shared verification-card markup/labels and
  button switches; WP-09/WP-10 require them; gate-09 tests `/case-a` labelled input/`By hand` and
  `/case-b/1` labelled `Case id` inputs/disabled `Use last lookup`.
- R5-BLK-02: `data/steps.md` is the single canonical title/H1 (Home
  `Grow the Machine — The Part Wall`) and defines area `wallName` as the `A01 — ...` heading text
  with the trailing parenthetical scope descriptor removed; `data/areas.md`, screens/00/01/02/04/
  06/07, WP-01/09 and gate-08 agree; gate-08 compares all 18 area `wallName`/`title` to
  `data/steps.md` and `data/areas.md` headings and Home H1 to screens/01.
- R5-MJ-01: WP-01 defines `resolveDbPath(explicit)` = explicit → `UAT_DB_PATH` →
  `/var/lib/pg-uat/uat-studio.sqlite`, used by `createUatServer`/`main` with unit tests; gate-01
  asserts source greps and live `/api/health.dbPath`.
- R5-MJ-02: one shared `checkout_front_base_url(config, plan)` derivation (explicit
  `CHECKOUT_PUBLIC_BASE_URL` → public TLS/staging/production `checkout.public_host` → planned
  checkout listener; local `deploy.local.env` renders `http://127.0.0.1:8083`) is used by
  `service_env.rs` and `commands_local.rs`; WP-06/plan/tests/gate-05 align, and gate-05 asserts
  the live 302 `Location` is the loopback status URL (not `checkout.pg.lan`/`:5103`).
- R5-MJ-03: WP-03's `v2_deploy_has_no_tracks_api_calls` test builds the forbidden needles with
  `concat!` so gate-03's whole-file grep passes after the tracks removal.
- R5-MJ-04: Data Lab preflight failure details are one set of canonical full sentences (fix
  included in `detail`, no separate `fix` field/client mapping) across screens/08/09, WP-02,
  gate-03 exact isolated-live assertion and gate-09 exact mocks/assertions.

**Attack-report-1 fixes retained:** journal split five exact lines totals 126.5000; seven Case A
plates; corrected menu labels; fresh Sandbox reset/seed; checkout first form hides OTP and OTP
screen shows Payment Reference; poll-race UNKNOWN; configured checkout front base; Fake Rails
per-rail presets; merchant UI Created vs API AML_HOLD; reviewer_notes/triggerReason presence-only;
A13 truthful limits/no orphan sweep; no `[object Object]`; terms never inside links; mobile/AR
scope; 184 terms; R8 boundary; gate-10 Phase 5; and all prior ambiguities listed in
`attack-report-1-fixes.md`.

## 3. Anti-ambiguity / anti-cheating checks

**“Where would a builder have to guess?”** Closed by exact copy in `screens/**` (including all
shell/progress/jump/not-found copy, A13/B0 folds, combined R1/R5 recipes), exact facts/strings in
`data/**` (40 verifier specs with expected/failed/notVerified strings and JSON paths), exact
TypeScript catalog contract in WP-01, exact file/function/test changes in WP-02..WP-08 and WP-17,
exact R8 paths/occurrences and blueprint regeneration in WP-13..15, exact WP-03 credential model/
unit/inline env/0400 upload/stage 13d/13e design, exact test-env bootstrap and per-package gate
expectations. No truth-pack references remain in work packages.

**“How could a gate pass without doing the work?”**
- gate-01: live health/session/CSRF/progress + second-session isolation, cookie security
  headers, plus `resolveDbPath`/`UAT_DB_PATH` source checks and live health `dbPath` equality.
- gate-02: executes redaction module with leak/over-redaction matrix + live Host/Origin/CSRF.
- gate-03: unit tests + isolated live no-credential process negative preflight/cached 409
  (exact full canonical missing-credential detail) + live
  actions, second-session `PREFLIGHT_REQUIRED`, old action 404, repeated fresh prepare, reset
  clears session link, healthy verification, deterministic find-case-b canonical keys/no values,
  logs scan + SQLite unit test, service_uat whole-file tracks grep after WP-03's dynamic-token test.
- gate-04: all 40 live verifiers with exact expected vs catalog, non-empty observed/expected/
  evidence, concrete live facts (incl. WAL numeric fields and accurate limits reason), negative
  probes, full live Case A Actions 1–7 with projection/group/link assertions, healthy FAILED then
  PASSED after reset.
- gate-05: old buggy patterns removed, exact source markers and named passing Rust tests including
  live-PG AML tests, shared/local checkout base derivation tests and live `/ready` JSON, live
  return `?format=json` real known-SUCCEEDED 200 JSON no-redirect plus 404 JSON error path, and
  live 302 `Location` on the authored loopback status base; uses scratch test-env.
- gate-06: banned paths + content scans over backend (incl. generated blueprints), docs,
  project-design parts and UAT source; positive boundaries and MANIFEST; project-design build
  --check and check.ts; gate-12 runs money/backup behaviour tests and schema/routes/migrate checks.
- gate-07: required non-trivial files/tests, real build/typecheck/test, bundle markers/size.
- gate-08: typed catalog object values (not comments), exact normalized copy conformance against
  authored screens/data for every action fact/fold/per-action obstacle list and order (7/7/8),
  every recipe title/fact, every area field/first action, 40 verifier `params`/`requiredParams`/
  expected/failure strings, terms and EN/AR chrome table, Home limits (6), `/notes` 4 sections/
  lines/purpose and `/states` statusLines/table/wording/moneyDefectRule; 42 metadata rows, Home
  H1 vs screens/01 + steps title, and all 18 area `wallName`/`title` vs data/steps.md and
  data/areas.md headings; banned strings in screens/source; coverage matrix validity.
- gate-09: real Chromium all 42 routes exact H1/no overflow; DOM hygiene scan (not a security
  boundary) permits only labelled `text` inputs inside `[data-verify-card]` and allowlisted safe
  controls `By hand`, `Data Lab (quick)`, `Use last lookup`, and rejects forms/selects/textareas/
  non-prediction radios/other inputs/inline onclick/mutation controls/unlabeled controls; term
  panel/focus, jump menu, prediction
  reveals, Check now real result, positive live preflight all green + Run enabled with exact
  phrase, separate mocked canonical failed-preflight disabled check, reset progress line, Back to top,
  not-found, Arabic RTL/labels/reset line, mobile checks, console errors, plus real Checkout
  portal `/pay/status` browser check (mock `?format=json` succeeds only when the query flag is
  present; asserts `Payment Complete`, `Payment Reference`, reference, `Succeeded`, close line and
  `Check status now`).
- gate-10: Phase 5 reader identity/attestation/session/captured-at, raw `verifications.json`
  freshness/content/redaction, and SQLite cross-check of session + ≥5 log rows; documented
  procedural limit for a root-level forger.
- gate-11: scans verifier modules + verify route + `routes/datalab.ts` + `server/datalab/**` and
  any new server file outside the reviewed infrastructure allowlist (defense-in-depth, not a
  proof); forbids raw request/write/login/fetch, `.request(`, bracket/computed suspicious access,
  process/fs/http/net spawn/exec/writeFile/eval/new Function/dynamic import and SQL; verifies
  `createReadOnlyClients` constructs the four fixed identities with literal `readOnly: true`,
  verify route imports/calls registry `runVerifier`, registry uses `requiredParams`, four fixed
  credential/email mappings exist and no `/api/runs`; requires `edgeGet` cross-edge calls in
  `case-b.ts`, and runs verifier tests covering write rejection through the verifier context
  (`READ_ONLY_VIOLATION`) and all 40 ids.
- gate-12: replacement files/names, real filtered tests with `REQUIRE_DB_TESTS=1` and scratch PG
  (DB-backed SERVER_PDF 501 handler tests assert real 501/code/no mutation), outbox live-PG test
  with local strict pool + exact structured marker after SQL/rollback assertions + source
  table/rollback scans, money/backup parity tests, schema/route/migrate gates, frozen MANIFEST;
  procedural limit (builder-authored test body/marker) documented in C-62 and WP-16.

**“Could Phase 4 skip the owner checkpoint?”** `IMPLEMENT.md` makes WP-09 the explicit stop point,
lists the exact slice (complete chrome + static pages) and forbids WP-10 without approval.

## 4. Gate run review (2026-12-23, revised gates, unmodified tree)

All 12 gates were executed from the repo root against today’s tree. All exited non-zero for the
expected missing-implementation reasons; full real outputs are in `tracker.md`:

| Gate | Result | Right reason today |
|---|---|---|
| gate-01 | exit 1 (38 failed/4 passed) | new server files missing; old `/api/health` version 1.0.0 without schema 2; `/api/bootstrap` 404; session isolation unprovable; new `/api/runs`, `resolveDbPath`/`UAT_DB_PATH` static checks fail on old index.ts (old health `dbPath` check passes) |
| gate-02 | exit 1 (16 failed) | `redact.ts`/`session.ts`/`http.ts` missing; old server emits CORS; live Host/CSRF/session 404 |
| gate-03 | exit 1 (3 failed/0 passed) | `test/l5-datalab.test.ts` missing; `service_uat.rs` still has `/api/runs`/`track_body`; live `/api/bootstrap` 404 (isolated negative preflight unreachable until server exists) |
| gate-04 | exit 1 (1 failed/0 passed) | live `/api/bootstrap` 404 (old UAT has no verifier catalog/endpoints) |
| gate-05 | exit 1 (40 failed/1 passed) | missing source fixes, old SQL still present, tests missing, ACTION SurfaceCard lacks renderReference, shared local checkout base tests missing and stale `LOCAL_CHECKOUT_FRONT_PORT` remains; live `/ready` returns HTML; live return `?format=json` success path returns 302; live 302 Location is `http://localhost:5103/...`; 404 JSON error path already passes |
| gate-06 | exit 1 (70 failed/11 passed) | banned UAT/parity paths and replacement files missing, parity/old strings in UAT/backend/blueprints/docs/parts, `design/14-rust-port/**` present; positive boundaries, MANIFEST, all 11 blueprints and `project-design build --check` pass; `project-design check.ts` fails because `design/16-uat-redesign/**` and parity docs are not mapped until WP-15 |
| gate-07 | exit 1 (52 failed/5 passed) | required L5/server/web/test files missing; old package version 1.0.0; new build blocked |
| gate-08 | exit 1 (1 failed/11 passed) | docs/coverage/placeholder/terms checks pass (64 rows, no blanks/ghosts, 184 terms); `catalog/l5/index.ts` missing so exact-copy content check cannot run (new home/area/title/limit/state/note/requiredParams/per-action obstacle checks are inside the TS helper after import) |
| gate-09 | exit 1 (2 failed/0 passed) | Chromium helper exits 1 with 20 failures on the old UAT (old title/H1, no hooks/AR/prediction/Data Lab, data-lab negative Preflight button timeout, and new Checkout `/pay/status` check failing because the old page does not request `format=json`); the TS helper also contains the new `[data-verify-card]`/labelled-input/`By hand`/`Use last lookup` checks (old UAT fails earlier); gate wrapper reports `GATE FAILED (2 failed, 0 passed)` |
| gate-10 | exit 1 (1 failed/0 passed) | Phase 5 evidence directory absent (correct — Phase 5 not started) |
| gate-11 | exit 1 (28 failed/0 passed) | verifier modules/route/ProductClient/credentials/test files missing; readOnly guard/factory/identity/credential mapping/cross-edge static contract and tests absent; static scan also reports missing routes/datalab.ts, legacy index import and computed/fetch checks |
| gate-12 | exit 1 (9 failed/2 passed) | 9 replacement files missing (including outbox test); frozen MANIFEST passes |

## 5. Deliverable completeness & compliance

- All planned files exist under `design/16-uat-redesign/build/`: `plan.md`, `IMPLEMENT.md`,
  `REVIEW.md`, `tracker.md`, `questions.md`, `coverage-matrix.md`, `attack-report-1.md`,
  `attack-report-1-fixes.md`, `attack-report-2.md`, `attack-report-2-fixes.md`,
  `attack-report-3.md`, `attack-report-3-fixes.md`, `attack-report-4.md`,
  `attack-report-4-fixes.md`, `attack-report-5.md`, `attack-report-5-fixes.md`, 11 `screens/`
  files, 6 `data/` files, 17 `work-packages/WP-*.md`, 12 gate scripts + `_lib.sh` + `test-env.sh`
  + 2 TypeScript gate helpers. No write occurred outside `design/16-uat-redesign/build/` except
  temporary gate/state files under `/tmp/opencode`. No git commit was made.
- `questions.md` contains no unresolved blocking design question; all credentials, URLs, Case B
  selection, verifier authorities/contracts, WP-17 product edits, test DB bootstrap, gate-10
  procedural limit and gate expectations are closed.
- No secret values from `deploy/deploy.local.env` appear in any build file or gate output; gates
  never print cookies/passwords/CSRF tokens; test-env uses loopback trust auth with a throwaway
  cluster and prints no secrets.

**Residual risks accepted for Phase 4 execution:**
1. Live dynamic counts/timestamps (A13 object/backup counts, seed row times) can move; screens mark
   them illustrative and verifiers assert structural zero/exact invariants and report observed
   numbers, never hard-coded stale counts.
2. Live product labels/response fields are documented from source in `data/verifiers.md`; if live
   differs from source, Phase 4 stops with a question instead of weakening a check.
3. `gates/test-env.sh` needs PostgreSQL 18 binaries and Redis available locally; if unavailable
   the builder stops with `[INPUT_REQUIRED]` and must not skip DB tests.
4. gate-10 remains a Phase 5 gate, must stay red in Phase 4, and is procedural beyond its SQLite
   row cross-check (a root-level actor controlling files and database can forge both; named
   reader/facilitator attestation outside the builder's control is required).
5. m-05 residual: the outbox live-PG test body is builder-authored; gate-12's exact structured
   marker after SQL assertions/rollback and source scans raise the bar but cannot prove the test
   body was not faked by a malicious test author. This procedural limit is also stated in
   coverage C-62 and WP-16 (it is not unique to gate-10).
6. WP-17 requires a core redeploy before gate-04's full live Case A Actions 1–7 can pass; gate-05's
   live return success check needs at least one seeded SUCCEEDED attempt (the local test stack
   seed provides this; a fresh empty database fails the check with a clear message).

---

## 6. Phase 5 reviewer instructions (owner revision, 2026-12-23)

**Why this section exists:** the file above was used during Phase 3 as the plan-quality review; final-plan §Phase 5 requires the Phase 5 reviewer instructions in `build/REVIEW.md`. This section is the binding Phase 5 review protocol and does not change the approved plan/gates or the Phase 3 record above.

**Who:** a fresh, strong reviewer who did not build the UAT. **Writes only:** `design/16-uat-redesign/build/reviews/`.

**Protocol — trust nothing in `tracker.md` or any builder claim:**
1. Diff `plan.md`, `screens/**`, `data/**`, `coverage-matrix.md` and `gates/**` against the approved Gate B commit `b296e959`; list every change and check it was an owner-approved revision recorded in `tracker.md`/`questions.md` (expected: gate-01 CSRF restore, gate-08 `.length`, gate-04 Sandbox mirror link list, data/verifiers `compliance:read` + bank-approve display held field, Phase 4 evidence notes). Any unauthorized plan/gate change is a failure.
2. Compare every git commit from `b296e959` onward (Phase 4 WP commits + WP-17 + WP-16 + owner revisions) with its package file list; flag commits touching files outside the package/plan scope or missing required files.
3. Rerun every gate `gate-01` … `gate-12` against the currently deployed local test server (`deploy/deploy.local.env`, loopback); record exact command/output. Gate-10 runs after fresh Phase 5 readers write `design/16-uat-redesign/phase5-evidence/reader-*.md` + `.verifications.json`; cross-check SQLite rows. Gates 01–12 must pass (gate-10 is Phase 5 entry evidence); a gate that cannot run is a failure.
4. Run the full regression commands from WP-16 (fmt, clippy, workspace tests on scratch PG18+Redis, UAT tests/typecheck/build, root Vitest, frontends typecheck/unit/build, UI audit gates, project-design build --check/check.ts, git diff --check) and record real counts/failures. Report environment-only skipped suites explicitly.
5. Do-it test: review the Phase 5 fresh-reader evidence (`phase5-evidence/reader-*.md` + raw `.verifications.json`) and compare against the UAT screens; verify the readers were isolated, used real browser/UAT flows, covered Home/Case A (by hand + Data Lab)/Case B/A13/all 18 areas/states-help-reset-notes, answered teach-back, reported every guess/failure, and that any reported failure is fixed or honestly recorded. The deleted-step method validity was proven in `round-3/reviews/review-2.md`; Phase 5 readers record their observation without hiding new gaps.
6. Check every row of `coverage-matrix.md` against real code/tests/verifiers; no blank cells, no false claims, no ghost verifier ids, all 64 rows evidenced.
7. Exercise every Data Lab capability live (prepare-case-a, reset-case-a, find-case-b): real preflight, typed confirmation, mutation effect, repeat/second run, read-only verifier result, redaction/log check, second-session behavior, CSRF/origin refusal. No browser secrets, no pasted tokens/DB URLs, no hardcoded success.
8. Search for mocks, hardcoded verifier results, weak/skipped tests, fake evidence, banned controls (final-plan 4.5), old UAT/parity leftovers (R8), secrets in tracked files/logs, and authored-text drift; report exact file/line and why.
9. Write `design/16-uat-redesign/build/reviews/phase5-review.md` with evidence for every check, including a requirement-by-requirement verdict for **R1–R9** and **I1–I8** (PASS/FAIL + evidence), gate table, commit/file-list audit, coverage audit, Data Lab live evidence, do-it summary (with reader file paths), residual risks, and any failures as new work packages with exact owner decision. Stop if any requirement fails; failures become new packages and repeat review until all pass.

**Gate-10 reader provenance (owner clarification, same revision):** final-plan §4.8 defines the reader as a fresh agent, preferably a weaker model, isolated from the repo/plan/history; gate-10's label text says "named human reader". Because this workspace is agent-run, owner accepts two fresh, isolated AI reader sessions as the Phase 5 readers provided their evidence files truthfully identify them as fresh agent readers (not disguised as human), include facilitator attestation and distinct real UAT session ids, and the raw captured VerificationResult rows cross-check the UAT SQLite session/log rows as gate-10 enforces. No fabricated human identity is permitted. Full `reader-*.md` evidence must be produced only by those isolated readers/facilitators after the Phase 4 build.
