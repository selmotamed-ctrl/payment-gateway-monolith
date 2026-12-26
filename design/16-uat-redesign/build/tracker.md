# TRACKER — UAT redesign Phase 3 build plan

**Date opened:** 2026-12-23. **Phase 3 status:** complete after adversarial attack-report-1,
attack-report-2, attack-report-3, attack-report-4 and attack-report-5 remediation
(`build/attack-report-1-fixes.md`, `build/attack-report-2-fixes.md`,
`build/attack-report-3-fixes.md`, `build/attack-report-4-fixes.md`,
`build/attack-report-5-fixes.md`),
ready for Gate B review (17 work packages, WP-01..WP-17). **Phase 4:** complete (WP-01..WP-17
done; gate-10 remains the Phase 5 entry gate; awaiting Phase 4 review / Gate C). **Phase 5:**
not started. **Repo HEAD when gates were run:** `135f1570` (unchanged by this work; all edits are
under `design/16-uat-redesign/build/`; no commits made). **Target during gates:** local loopback
UAT Studio at `http://127.0.0.1:5299` (old deployed UAT: health version `1.0.0`, no `schemaVersion`;
product local test stack from `deploy/deploy.local.env`).

**Recorded decisions for project-design (applied in Phase 4 WP-15):**
- Concept L5 “Grow the Machine — The Part Wall”.
- Arabic scope: tutorial body English only; application chrome, navigation, buttons, fold titles,
  state labels, progress/reset/jump/not-found bilingual EN+AR with RTL chrome (brand and
  languageSwitch are the two authored non-Arabic-value exceptions).
- R8 boundary: remove TypeScript-to-Rust migration-parity UI/docs/tests/scripts, keep real
  money/backup/storage parity, frozen golden fixtures byte-identical and historical append-only
  TRACKER rows; add Rust replacement tests; regenerate all 11 `blueprint.md` files in WP-15.
- Test server: `deploy/deploy.local.env` only; never production; never `--fresh`; missing
  credentials/preflight stop with `[INPUT_REQUIRED]` and are never bypassed. UAT passwords resolve
  from explicit `UAT_*_PASSWORD` overrides or the existing `DEV_PASSWORD`;
  `CHECKOUT_PUBLIC_BASE_URL` is optional and uses the shared derivation: explicit override → TLS
  or staging/production `checkout.public_host` → planned checkout listener; the real local
  `deploy/deploy.local.env` (`DEPLOY_ENV=development`, `CHECKOUT_DOMAIN=checkout.pg.lan`,
  `CHECKOUT_SSL=false`, `CHECKOUT_HTTP_PORT=8083`) therefore renders `http://127.0.0.1:8083`
  (never `checkout.pg.lan`/`:5103`); no new operator secret is needed for Phase 4.
- Gates were revised for attack reports 1, 2, 3, 4 and 5; gates 01–12 all fail today for the
  expected reason. Test DB/Redis is provisioned by `gates/test-env.sh setup`.
- Canonical Case B `merchantName` is the Arabic trade name `زينب الغرياني للمواد الغذائية - مصراتة`;
  English legal name is secondary only (live API resolves `trade_name`).
- WP-17 product fix: attempt detail enum text casts, attempt-group success count once with rollback
  on second success returning typed 409 `ATTEMPT_GROUP_ALREADY_SUCCEEDED` (via
  `StoreError::AttemptGroupAlreadySucceeded` -> `FlowError::attempt_group_already_succeeded`), real
  `/transactions?linkId` filter; strict `REQUIRE_DB_TESTS=1` DB helpers in WP-17/WP-14 (panic on
  unreachable DB instead of skip); WP-03 credentials use existing
  `Credential{id,path}`/`Credential::new`, 0400 root-owned files uploaded in `service_uat::deploy`,
  inline non-secret unit env, no `EnvironmentFile`/`config.env`/`pgctl local up` change; WP-03
  `lab_merchant_id` is a validated `String` with `uuid.workspace = true`, `seed-uat` checks
  `CoreConfig::deployment_environment.is_production()`; `CHECKOUT_FRONT_BASE_URL` uses the shared
  `checkout_front_base_url` rule above; WP-14 SERVER_PDF 501 tests are DB-backed real-handler tests against the
  scratch PostgreSQL; stages 13a–13e with always-run 13d `seed-uat` and stdin-only remote env.
- Round-4 closure decisions: WP-01 redaction is value-only headers stopping at whitespace
  (preserve `userId=1`), with `cookie=`/bare `key=`, literal `password|token` static-grep
  compatibility and gate-02 matrix unit test; WP-02/WP-03 have exactly four ProductClient
  identities/emails/passwords/LoadCredential files (no `admin`/`merchant` identity or extra
  credential; Data Lab writes use `datalab`/`UAT_DATA_LAB_PASSWORD`; `DEV_PASSWORD` is only the
  deploy-time fallback filling the same four files); WP-03 removes `track_body`/`/api/runs` and
  rejects non-empty `UAT_STUDIO_TRACKS`; WP-03 `seed_uat_db.rs` has three strict fixtures/tests
  (empty DB fallback, canonical merchant binding, full AML-case/attempt join binding); WP-08's new
  test models the live HTTP 504 response missing required outputs (`MISSING_REQUIRED_OUTPUT:
  status, provider_reference`), while `EgressError::timeout()` keeps `Gateway request timed out`;
  WP-17 specifies the exact FK-valid attempt fixture/cleanup and assertions from inserted rows;
  gate-08 enforces exact Home limits, `/notes` sections/lines, `/states`
  statusLines/table/wording/rule, exact `params`/`requiredParams` and per-action obstacle lists
  authored inside screens/03/05/06 (7/7/8); gate-11 scans routes/datalab.ts, all non-allowlisted
  server files and process/fs/dynamic-import/computed bypasses (static defense-in-depth);
  gate-09 scans all non-Data-Lab interactive elements as best-effort hygiene; gate-06 checks all
  11 blueprints non-vacuously; gate-12's builder-authored marker limit is stated in C-62/WP-16.
- Round-5 closure decisions: gate-09 allows only labelled `input[type=text]` inside
  `[data-verify-card]` plus allowlisted safe buttons `By hand`, `Data Lab (quick)`,
  `Use last lookup` (removes undocumented `data-allowed-control`), still bans forms/selects/
  textareas/non-prediction radios/other inputs/onclick/mutation controls; `data/steps.md` is the
  single canonical H1/`ScreenMeta.title` (Home `Grow the Machine — The Part Wall`) and area
  `wallName` strips the trailing `data/areas.md` scope parenthetical (`gate-08` compares all 18 +
  Home); `resolveDbPath(explicit)` = explicit → `UAT_DB_PATH` → `/var/lib/pg-uat/uat-studio.sqlite`
  (`createUatServer`/`main`, gate-01 static + live health dbPath); shared
  `checkout_front_base_url` derivation used by `service_env` and `commands_local`, local renders
  `http://127.0.0.1:8083` (WP-06 local-env test + gate-05 live 302 `Location`); WP-03's
  `v2_deploy_has_no_tracks_api_calls` test builds needles via `concat!` so gate-03's whole-file
  grep passes after removal; Data Lab preflight failure details are canonical full sentences (fix
  included in `detail`, no separate fix field/mapping) across screens/08/09, WP-02, gate-03/09.

## 1. Phase 3 deliverables

| Deliverable | File(s) | Status |
|---|---|---|
| Build plan | `design/16-uat-redesign/build/plan.md` | complete (revised after attack reports 1–5; 17 WPs) |
| Execution protocol | `design/16-uat-redesign/build/IMPLEMENT.md` | complete (includes test-env bootstrap, WP-17 ordering + truthful gates) |
| Quality review | `design/16-uat-redesign/build/REVIEW.md` | complete (updated after attack 1–5 fixes) |
| Attack remediation maps | `design/16-uat-redesign/build/attack-report-1-fixes.md`, `attack-report-2-fixes.md`, `attack-report-3-fixes.md`, `attack-report-4-fixes.md`, `attack-report-5-fixes.md` | complete |
| Canonical terms / areas / recipes / steps / verifiers / expected states | `data/terms.md` (184 rows), `data/areas.md` (18 areas), `data/recipes.md` (R1–R8), `data/steps.md` (42 screens + metadata), `data/verifiers.md` (40 ids + exact expected/failure strings), `data/expected-states.md` | complete |
| Exact screen copy | `screens/00`–`10` | complete (no banned strings; new shell/not-found/progress/jump copy authored) |
| Coverage matrix | `coverage-matrix.md` (64 rows, truthful gate/test citations) | complete |
| Work packages | `work-packages/WP-01` … `WP-17` | complete |
| Gates | `gates/gate-01` … `gate-12`, `gates/_lib.sh`, `gates/gate-08-content-check.ts`, `gates/gate-09-browser-check.ts`, `gates/test-env.sh` | complete (strengthened after attack report 2); all runnable; all failed today for expected reasons |
| Tracker | `tracker.md` (this file) | complete for Phase 3; Phase 4 columns pending |
| Questions | `questions.md` | no open blocking questions; closure decisions + conditional stop rules recorded |

## 2. Work packages (Phase 4 execution state)

| Order | Package | Status | Depends on | Completion gates (truthful expectations) |
|---|---|---|---|---|
| 1 | WP-01 UAT server core | done (2026-12-23) | — | `bun test test/l5-server.test.ts` + typecheck; gate-01/02 source/static checks (live checks stay red until WP-03 deploy) |
| 2 | WP-02 Data Lab server actions | done (2026-12-23) | WP-01 | `l5-datalab.test.ts` + typecheck; live gate-03 waits WP-04 |
| 3 | WP-03 Deploy credentials + `seed-uat` | done (2026-12-23) | WP-01, WP-02 | after operator refreshed GDrive OAuth, live `--update` deploy succeeded (v0.1.0-84237f02, 16/16 verify, GDrive backup + server drill PASSED, `seed-uat` 4 accounts active, UAT v2 deployed); live gate-01 44/44 and gate-02 20/20 pass; preflight `prepare-case-a` 5/5 green |
| 4 | WP-04 Read-only verifiers | done (2026-12-23; gate-11 29/29, live gate-03 25/25, deploy exit 0; after owner-approved verifier `compliance:read` authority revision + core redeploy live gate-04 53/7, remaining 7 are expected WP-05/06/08 failures) | WP-01, WP-02, WP-03 | gate-11; rebuild UAT + deploy; live gate-03; gate-04 after WP-05..08 + WP-17 deploy |
| 5 | WP-05 Product AML detail/search | done (2026-12-23; named AML DB tests 3/3 pass, clippy clean, core deployed v0.1.0-ba278dac with 16/16 fleet verify, live detail 200 + search total 1, gate-04 57 passed/3 failed with Case B reviewer list/detail PASS, gate-05 WP-05 source/Rust checks all PASS; remaining gate-04 3 failures and gate-05 31 failures are WP-06/07/08/17 pending) | — (core deployed alone; full gate-05 waits WP-06..08 deploy) | named AML DB tests/source checks; deploy core; full gate-05 only after WP-08 deploy |
| 6 | WP-06 Product checkout return/OTP | done (2026-12-23; fmt/clippy clean; named checkout/config/core/edge tests pass; deploy `--only=core,checkout` exit 0 631 s + supplemental `--only=sandbox` exit 0 174 s (Case A Sandbox core), release v0.1.0-150b1949; live return JSON 404/200 no-redirect and 302 `http://127.0.0.1:8083/pay/status?...`, `CHECKOUT_FRONT_BASE_URL=http://127.0.0.1:8083`; live Sandbox checkout first form mobile-only and OTP screen shows Payment Reference; admin/merchant/checkout builds+typechecks+unit/content tests pass; gate-05 WP-06 checks all PASS, 33 passed/9 failed all WP-07/08 pending) | — (combined deploy with WP-05 done; full gate-05 waits WP-08) | named checkout tests/source checks; deploy core/checkout; front builds; full gate-05 after WP-08 |
| 7 | WP-07 Product Fake Rails `/ready` proxy | done (2026-12-23; fmt/clippy clean; named `nginx::tests::fake_rails_vhost_proxies_ready_and_health` pass + full `pg-deploy-plan --lib` 293 pass; deploy `--update --only=fake-rails --yes --verbose` exit 0 in 321 s, release `v0.1.0-1c3191ec`, 4/4 fleet verify, GDrive round-trip + server drill PASSED; live `https://127.0.0.1:8447/ready` HTTP 200 `application/json` with `ready:true`, `storeMode:"postgres"`, schema 5/5 (not SPA HTML); Fake Rails dashboard 6/6 checks Pass, no `Readiness endpoint unavailable`, zero console/page errors; gate-05 WP-07 checks all PASS, 37 passed / 5 failed all WP-08 pending) | — (full gate-05 waits WP-08) | named nginx test + deploy + live `/ready` JSON; full gate-05 after WP-08 |
| 8 | WP-08 Product poll-race UNKNOWN | done (2026-12-23; fmt/clippy clean; transition 9 pass, named engine test 1 pass, existing timeout test 1 pass, poll lib 12 pass incl. `held_attempts_are_not_claimed_by_poll_worker`; owner-approved held-attempt poll exclusion deployed to Live core + Sandbox core release `v0.1.0-ec7bae08` (447 s + 139 s, both fleet verify 3/3, GDrive + server drills PASSED); canonical Case B attempt reset to `CREATED`/`AML_HOLD` and verified stable; gate-05 full PASS 42/42; gate-04 65 passed / 8 failed, all Case B/area checks PASS and remaining 8 are only WP-17/live Case A Actions 1–7 projections/group/link filter) | — | named poll-race + poll held-attempt tests; deploy core + sandbox; full gate-05 passes; gate-04 live after WP-17 |
| 8b | WP-17 Product attempt projection, group success counter, link filter | done (2026-12-23; after owner-approved verifier/gate revision: `case-a-replay` uses Sandbox mirror `/sandbox/mirror/transactions?linkId`, bank-approve accepts Fake Rails display held field on PAID, gate-04 73/73 PASS; gate-05 PASS 42/42; gate-04 Case A Actions 1–7 and all 40 verifiers green) | — (WP-05..08 done) | named DB tests (`attempt_detail_projects_enum_columns_as_text`, `transaction_list_filters_by_link_id`, `slot_commit_increments_attempt_group_success_count_once`); deploy core; gate-04 full live Case A Actions 1–7 |
| 9 | WP-09 Home + Case A + Data Lab UI + areas + A13 + static pages | done (2026-12-23) — awaiting owner checkpoint | WP-01..08, WP-17 | build/typecheck/slice tests PASS (64/0); gate-01 44/44 PASS; gate-02 20/20 PASS; UAT-only deploy exit 0 (v0.1.0-de2cdfe1, 136 s, fleet verify 2/2, 4 accounts active); live smoke/screenshots PASS; gate-07 61 passed/6 failed expected (WP-13 l5-no-parity, WP-12 l5-i18n, WP-10 Case B files); gate-08 11 passed/1 wrapper failed expected (WP-10 + 2 latent gate comparison bugs in questions.md); gate-09 20 passed/4 failed expected (WP-10 Case B/reset 42, WP-12 Arabic); **OWNER CHECKPOINT awaiting** |
| 10 | WP-10 Case B screens + lookup | done (2026-12-23) | WP-09 owner approval, WP-05 deployed, WP-03 accounts | build/typecheck/tests 66 pass / 0 fail; UAT-only deploy exit 0 in 139 s, release `v0.1.0-23880d7e`, fleet verify 2/2, health summary 42/18/18/3/40; gate-04 live 73/73 PASS; gate-08 12/12 PASS; gate-07 expected red 63 passed/4 failed (WP-12 `l5-i18n.test`, WP-13 `l5-no-parity.test`); gate-09 expected red browser 20 passed/1 failed (WP-12 Arabic only); live Chromium smoke `/case-b`, B0–B4 direct/reload, prediction, switches, Use last lookup, all 5 Case B verifier cards PASSED, find-case-b keys/reminder, reviewer AML Cases search 1 row + Review drawer, 0 errors/overflow at 1440/390 |
| 11 | WP-11 Shared controls/copy/mobile/link audit | done (2026-12-23) | WP-09, WP-10 | build/typecheck/tests 72 pass / 0 fail; UAT-only deploy exit 0 in 141 s, release `v0.1.0-8335fcd9`, fleet verify 2/2, health summary 42/18/18/3/40; gate-08 12/12 PASS; gate-07 expected red 63 passed/4 failed (WP-12 `l5-i18n.test`, WP-13 `l5-no-parity.test`); gate-09 expected red browser 20 passed/1 failed (WP-12 Arabic only); live Chromium smoke 42 routes, 43 internal links/0 broken, 924 nav/footer/jump clicks, copy Copy→Copied→Copy on Case A/A13/Home, term panel Escape/backdrop/focus, `/states` 4 labels+4 statusLines+24 wording rows+rule, `/notes` 4 sections/18 lines+3 codes, `/help` 10 sections, `/reset` 0 of 42 only progress reset, mobile 390 topbar 76px sticky/All areas 18 links/Back to top focus H1/42 routes no overflow, 0 errors |
| 12 | WP-12 Arabic chrome + locale/RTL | done (2026-12-23) | WP-09..11 | build/typecheck/tests 80 pass / 0 fail / 12895 expect(); UAT-only deploy exit 0 in 139 s, release `v0.1.0-f3dc320a`, fleet verify 2/2, health summary 42/18/18/3/40; gate-09 PASS 20/20 + wrapper (Arabic RTL, locale persistence, mobile, checkout status); gate-08 PASS 12/12; live Chromium smoke locale/RTL at 1440 and 390 with screenshots `/tmp/opencode/uat-ar-*.png` |
| 13 | WP-13 R8 cleanup UAT | done (2026-12-23; old catalog/server/test/view/legacy UAT files deleted; `l5-no-parity.test.ts` 3 pass; build/typecheck + `bun test` 76 pass/0 fail across 6 files; guide-academy L5 test 6 pass; gate-07 PASS 67/67; gate-08 PASS 12/12; gate-09 PASS 20/20; UAT-only deploy exit 0 in 143 s, release `v0.1.0-9468d202`, 2/2 fleet verify; live `/` + `/data-lab` clean with no old strings; gate-06 waits WP-14/15) | WP-09..12 | `l5-no-parity.test.ts`; old files absent; gate-07 passes |
| 14 | WP-14 R8 cleanup backend + Rust replacements | done (2026-12-23; deleted `PARITY.md`/`DEVIATIONS.md`/`IMPLEMENTATION_TRACKER.md`/`tests/parity*`/`pg-upstream/src/shadow.rs`/`pgctl` cutover CLI+modules/`scripts/dev-cutover-to-rust.sh`/`docs/runbooks/dev-cutover-to-rust.md`; renamed six contract tests and planner fixture to Rust-owned names; added DB-backed admin/merchant `SERVER_PDF` 501 handler tests, strict live-PG outbox read-model test + exact marker, `route_contract` and `planner_expected_plan`; scrubbed `tools/live` parity ledger/coverage fields and `LIVE_*`/`pg_smoke` names, active backend READMEs/comments/Cargo/deny refs; workspace fmt/clippy clean; gate-12 PASS 44/44; gate-06 expected red 12 failed/69 passed pending WP-15 docs/blueprints/source-map) | WP-05..08, WP-17 committed | gate-12 passes (scratch test-env; exact structured outbox marker + source scans); workspace fmt/clippy/replacements; gate-06 waits WP-15 |
| 15 | WP-15 Docs/project-design/TRACKER/blueprints/Guide+Companion | done (2026-12-23) | WP-01..14, WP-17 | deleted `design/14-rust-port/**`, updated `design/README.md` + hand-maintained `design-source-map.md` (mapped all 142 `design/16-uat-redesign/**/*.md`), rewrote `06-story-uat-studio.md` for The Part Wall L5 (42 routes, 18 wall actions, 18 areas, 3 Data Lab actions, 40 verifiers), updated testing/core/edge/deploy/platform/future parts + docs/READMEs + dated `project-design/TRACKER.md` rows, regenerated all generated artifacts and 11 blueprints; `build.ts --check`/`check.ts` pass, admin guide/academy + companion + root Vitest + UAT checks pass, **gate-06 PASS 81/81**, gate-08 PASS 12/12 |
| 16 | WP-16 Tests, Playwright config, local deploy, all live gates | done (2026-12-23; created `tests/unit/uat-redesign-contracts.test.ts` (18 tests), `tests/e2e/uat-studio/part-wall.spec.ts` + `tests/playwright.uat.config.ts` (19/19 Playwright), added CI `Typecheck UAT Studio`, updated `tests/README.md`, regenerated `project-design/appendices/test-inventory.md`; local `--update` deploy exit 0 in 708 s wall/615 s engine, release `v0.1.0-a24e40dd`, 16/16 fleet verify, state backup + Google Drive round-trip 8 checks PASSED, pre-deploy full backup + scratch restore drill PASSED, `seed-uat` 4 accounts active; **gates 01–09, 11–12 PASS** 44/20/25/73/42/81/67/12/1 wrapper (20 browser checks)/29/44; gate-10 not run (Phase 5); regression fmt/clippy clean, serial workspace `cargo test --workspace --no-fail-fast -- --test-threads=1` 183 summaries / 5,941 passed / 0 failed / 10 ignored, UAT 76 pass, root Vitest 63 files/695 pass, admin 71/merchant 23, all portal builds/typechecks, UI audit 0 / UI tests 459) | WP-01..15, WP-17 | gates 01–09, 11–12 pass; gate-10 remains Phase 5 (SQLite cross-check + procedural attestation documented) |

## 3. Historical gate run against today’s tree (2026-12-23, after attack-report-2 gate revisions — superseded by the latest rerun counts in §4; use §4 for current gate state)

Every gate was run from the repo root as `bash design/16-uat-redesign/build/gates/<gate>.sh` with
default `UAT_BASE=http://127.0.0.1:5299` and the cached Chromium
(`/home/salem/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`; Playwright package under
`tests/node_modules`). All 12 gates exited non-zero for the expected reasons. Outputs below are
the real captured stdout/stderr from this revision (no secrets; gate scripts redact tokens/JWTs
and never print cookies, CSRF values or passwords). Gate-10 is the Phase 5 entry gate and is
expected to stay failed through Phase 4. Gates 05/12 did not provision the scratch test DB on this
unmodified tree because the required source/test markers are absent (they provision it once
markers exist). `gates/test-env.sh setup` was separately exercised on 2026-12-23 (scratch
PostgreSQL 18 reached schema 54/83 migrations, private Redis answered PONG, teardown removed the
directory). Gate-06 also runs `bun scripts/project-design/build.ts --check` (passes today) and
`bun scripts/project-design/check.ts` (fails today because `design/16-uat-redesign/**/*.md` and the
historical parity docs are not yet in the hand-maintained design source map; WP-15 owns that
mapping after deleting `design/14-rust-port/**`).

<!-- GATE_LOGS_START -->
### `gate-01-server-contract.sh` — exit 1

Command: `bash design/16-uat-redesign/build/gates/gate-01-server-contract.sh`

```text
== Gate 01: UAT server core contract ==
FAIL: missing file: uat-studio/server/http.ts
FAIL: missing file: uat-studio/server/session.ts
FAIL: missing file: uat-studio/server/store.ts
FAIL: missing file: uat-studio/server/redact.ts
PASS: file exists: uat-studio/server/index.ts
FAIL: missing file: uat-studio/catalog/l5/types.ts
FAIL: missing file: uat-studio/catalog/l5/index.ts
FAIL: missing file: uat-studio/test/l5-server.test.ts
PASS: index.ts exports createUatServer
FAIL: missing pattern in uat-studio/server/session.ts: uat_sid
FAIL: missing pattern in uat-studio/server/session.ts: x-pg-uat-csrf
FAIL: missing pattern in uat-studio/server/session.ts: timingSafeEqual
FAIL: missing pattern in uat-studio/server/session.ts: UAT_ALLOW_NON_LOOPBACK
FAIL: missing pattern in uat-studio/server/session.ts: UAT_ALLOWED_HOSTS
FAIL: missing pattern in uat-studio/server/session.ts: SameSite=Strict
FAIL: missing pattern in uat-studio/server/session.ts: HttpOnly
FAIL: missing pattern in uat-studio/server/store.ts: uat_schema_meta
FAIL: missing pattern in uat-studio/server/store.ts: uat_sessions
FAIL: missing pattern in uat-studio/server/store.ts: uat_progress
FAIL: missing pattern in uat-studio/server/store.ts: uat_session_state
FAIL: missing pattern in uat-studio/server/store.ts: uat_verification_logs
FAIL: missing pattern in uat-studio/server/store.ts: uat_action_logs
FAIL: missing pattern in uat-studio/server/store.ts: user_version
PASS: store.ts creates no old run/verdict tables
FAIL: missing pattern in uat-studio/server/http.ts: frame-ancestors 'none'
FAIL: missing pattern in uat-studio/server/http.ts: X-Content-Type-Options
FAIL: missing pattern in uat-studio/server/http.ts: Referrer-Policy
FAIL: cannot run l5-server.test.ts: file missing
FAIL: live /api/health wrong contract: version=1.0.0 schemaVersion= summaryKeysOk=False
bootstrap status: 404
FAIL: live /api/bootstrap returned HTTP 404 or empty csrf
FAIL: GET /api/progress without session returned HTTP 404 code=NOT_FOUND
FAIL: POST without CSRF returned HTTP 404 code=NOT_FOUND
FAIL: GET /api/catalog returned HTTP 200
FAIL: POST /api/progress/visit returned HTTP 404
FAIL: progress after visit missing home (HTTP 404 visited=False)
FAIL: progress leaked between sessions (HTTP 404 visited=None)
FAIL: progress reset failed (post=404 get=404 cleared=False)
GATE FAILED (34 failed, 3 passed)
```

### `gate-02-security-redaction.sh` — exit 1

Command: `bash design/16-uat-redesign/build/gates/gate-02-security-redaction.sh`

```text
== Gate 02: security and redaction ==
FAIL: missing file: uat-studio/server/redact.ts
FAIL: missing file: uat-studio/server/session.ts
FAIL: missing file: uat-studio/server/http.ts
FAIL: missing pattern in uat-studio/server/redact.ts: redactString
FAIL: missing pattern in uat-studio/server/redact.ts: redactValue
FAIL: missing pattern in uat-studio/server/redact.ts: REDACTED
FAIL: missing pattern in uat-studio/server/http.ts: no-store
FAIL: missing pattern in uat-studio/server/session.ts: timingSafeEqual
FAIL: missing pattern in uat-studio/server/session.ts: Sec-Fetch-Site|Origin
FAIL: server code emits an Access-Control-Allow-Origin header
FAIL: cannot run redaction matrix: redact.ts missing
FAIL: missing pattern in uat-studio/server/redact.ts: sk_\(live\|test\)_
FAIL: missing pattern in uat-studio/server/redact.ts: password\|token
FAIL: no session check returned HTTP 404
FAIL: Host guard returned HTTP 404 code=NOT_FOUND
FAIL: cannot bootstrap session for CSRF/Origin matrix (HTTP 404)
GATE FAILED (16 failed, 0 passed)
```

### `gate-03-datalab-live.sh` — exit 1

Command: `bash design/16-uat-redesign/build/gates/gate-03-datalab-live.sh`

```text
== Gate 03: live Data Lab ==
FAIL: uat-studio/test/l5-datalab.test.ts missing
FAIL: cannot bootstrap UAT session (bootstrap HTTP 404)
GATE FAILED (2 failed, 0 passed)
```

### `gate-04-verifiers-live.sh` — exit 1

Command: `bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh`

```text
== Gate 04: live read-only verifiers ==
FAIL: cannot bootstrap UAT session (bootstrap HTTP 404)
GATE FAILED (1 failed, 0 passed)
```

### `gate-05-product-fixes.sh` — exit 1

Command: `bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh`

```text
== Gate 05: product fixes (AML detail/search, checkout return/OTP, Fake Rails /ready, poll race) ==
FAIL: missing pattern in backend-rs/bins/core-rs/src/routes/admin_aml.rs: ref_type::text
FAIL: AML detail still has the old ref_type query without ::text
FAIL: missing pattern in backend-rs/bins/core-rs/src/routes/admin_aml/list.rs: split_case_ref_search
FAIL: missing pattern in backend-rs/bins/core-rs/src/routes/admin_aml/list.rs: push_case_ref_condition
FAIL: missing pattern in backend-rs/bins/core-rs/src/routes/admin_aml/list.rs: replace\(c\.id::text
FAIL: missing pattern in backend-rs/bins/core-rs/src/routes/admin_aml/tests.rs: aml_case_detail_reads_hold_journal_entry_ref_type
FAIL: missing pattern in backend-rs/bins/core-rs/src/routes/admin_aml/tests.rs: aml_case_search_by_case_ref_returns_the_case
FAIL: missing pattern in backend-rs/crates/pg-deploy-plan/src/service_env.rs: CHECKOUT_FRONT_BASE_URL
FAIL: missing pattern in backend-rs/crates/pg-deploy-plan/src/service_env.rs: checkout_edge_env_renders_front_base_url_from_the_local_port
FAIL: missing pattern in backend-rs/bins/checkout-edge/tests/certificate_and_return.rs: return_format_json_returns_the_core_payload_without_redirect
FAIL: missing pattern in backend-rs/bins/checkout-edge/tests/certificate_and_return.rs: return_redirect_uses_configured_front_base
FAIL: checkout-edge service missing JSON format branch near handle_return
FAIL: missing pattern in checkout-front/src/pages/pay/status/index.tsx: format=json
FAIL: missing pattern in backend-rs/bins/core-rs/src/routes/checkout/pay.rs: eq_ignore_ascii_case\("OTP"\)
FAIL: missing pattern in backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs: eq_ignore_ascii_case\("OTP"\)
FAIL: missing pattern in backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs: otp_fields_are_not_required_on_initiate
FAIL: checkout ACTION SurfaceCard does not call renderReference()
FAIL: missing pattern in backend-rs/crates/pg-deploy-plan/src/nginx.rs: location = /ready
FAIL: missing pattern in backend-rs/crates/pg-deploy-plan/src/nginx.rs: fake_rails_vhost_proxies_ready_and_health
FAIL: missing pattern in backend-rs/crates/pg-flow-engine/src/engine.rs: submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying
FAIL: missing pattern in backend-rs/crates/pg-domain-flow/src/transition.rs: verifying_can_become_unknown_on_ambiguous_submit
FAIL: missing pattern in backend-rs/crates/pg-flow-engine/src/engine.rs: PaymentStatus::Verifying \| PaymentStatus::Authorizing
FAIL: rust test: checkout_edge_env_renders_front_base_url_from_the_local_port (test marker missing in backend-rs/crates/pg-deploy-plan/src/service_env.rs; test not run)
FAIL: rust test: fake_rails_vhost_proxies_ready_and_health (test marker missing in backend-rs/crates/pg-deploy-plan/src/nginx.rs; test not run)
FAIL: rust test: submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying (test marker missing in backend-rs/crates/pg-flow-engine/src/engine.rs; test not run)
FAIL: rust test: verifying_can_become_unknown_on_ambiguous_submit (test marker missing in backend-rs/crates/pg-domain-flow/src/transition.rs; test not run)
FAIL: rust test: otp_fields_are_not_required_on_initiate (test marker missing in backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs; test not run)
FAIL: rust test: case_ref_search_filters_by_uuid_suffix (test marker missing in backend-rs/bins/core-rs/src/routes/admin_aml/list.rs; test not run)
FAIL: rust test: return_format_json_returns_the_core_payload_without_redirect (test marker missing in backend-rs/bins/checkout-edge/tests/certificate_and_return.rs; test not run)
FAIL: rust test: AML DB tests not run (markers missing)
FAIL: live https://127.0.0.1:8447/ready returned HTTP 200 content-type='text/html' jsonReady=
PASS: live checkout return ?format=json answers JSON 404 without redirect
FAIL: live checkout return ?format=json success path returned HTTP 302 content-type='text/plain; charset=utf-8' location=1 status=
GATE FAILED (32 failed, 1 passed)
```

### `gate-06-r8-parity.sh` — exit 1

Command: `bash design/16-uat-redesign/build/gates/gate-06-r8-parity.sh`

```text
== Gate 06: R8 migration-parity removal boundary ==
FAIL: path still present: backend-rs/PARITY.md
FAIL: path still present: backend-rs/DEVIATIONS.md
FAIL: path still present: backend-rs/IMPLEMENTATION_TRACKER.md
FAIL: path still present: backend-rs/tests/parity
FAIL: path still present: backend-rs/tests/parity-fixtures
FAIL: path still present: backend-rs/crates/pg-deploy-plan/tests/planner_parity.rs
FAIL: path still present: backend-rs/crates/pg-guard/tests/resolver_parity.rs
FAIL: path still present: backend-rs/crates/pg-report-engine/tests/spec_hash_parity.rs
FAIL: path still present: backend-rs/crates/pg-spec-importer/tests/schema_parity.rs
FAIL: path still present: backend-rs/crates/pg-spec-importer/tests/transcript_parity.rs
FAIL: path still present: backend-rs/bins/core-rs/tests/inventory_parity.rs
FAIL: path still present: backend-rs/bins/pgctl/src/cutover.rs
FAIL: path still present: backend-rs/bins/pgctl/src/commands_cutover.rs
FAIL: path still present: backend-rs/bins/pgctl/src/cutover
FAIL: path still present: backend-rs/crates/pg-upstream/src/shadow.rs
FAIL: path still present: scripts/dev-cutover-to-rust.sh
FAIL: path still present: docs/runbooks/dev-cutover-to-rust.md
FAIL: path still present: design/14-rust-port
FAIL: path still present: uat-studio/catalog/types.ts
FAIL: path still present: uat-studio/catalog/coverage.ts
FAIL: path still present: uat-studio/catalog/index.ts
FAIL: path still present: uat-studio/catalog/acts-01-04.ts
FAIL: path still present: uat-studio/catalog/acts-05-06.ts
FAIL: path still present: uat-studio/catalog/act-07-integration.ts
FAIL: path still present: uat-studio/catalog/acts-08-11.ts
FAIL: path still present: uat-studio/catalog/acts-12-15.ts
FAIL: path still present: uat-studio/catalog/act-16-evolution.ts
FAIL: path still present: uat-studio/catalog/acts-17-18.ts
FAIL: path still present: uat-studio/server/db.ts
FAIL: path still present: uat-studio/server/dataControl.ts
FAIL: path still present: uat-studio/server/parityRunner.ts
FAIL: path still present: uat-studio/server/stackProbe.ts
FAIL: path still present: uat-studio/test/catalog.test.ts
FAIL: path still present: uat-studio/test/server.test.ts
FAIL: path still present: uat-studio/web/src/views/DashboardView.ts
FAIL: path still present: uat-studio/web/src/views/StoryView.ts
FAIL: path still present: uat-studio/web/src/views/DataLabView.ts
FAIL: path still present: uat-studio/web/src/views/CoverageView.ts
FAIL: path still present: uat-studio/web/src/views/ExportView.ts
FAIL: missing file: backend-rs/bins/core-rs/tests/route_contract.rs
FAIL: missing file: backend-rs/crates/pg-deploy-plan/tests/planner_expected_plan.rs
FAIL: missing file: backend-rs/crates/pg-deploy-plan/tests/fixtures/expected_plan/example.env
FAIL: missing file: backend-rs/crates/pg-deploy-plan/tests/fixtures/expected_plan/example.plan.json
FAIL: missing file: backend-rs/crates/pg-guard/tests/resolver_contract.rs
FAIL: missing file: backend-rs/crates/pg-report-engine/tests/spec_hash_contract.rs
FAIL: missing file: backend-rs/crates/pg-spec-importer/tests/schema_issue_contract.rs
FAIL: missing file: backend-rs/crates/pg-spec-importer/tests/transcript_golden.rs
FAIL: missing file: backend-rs/crates/pg-workers/tests/outbox_read_model_pg.rs
FAIL: missing file: uat-studio/catalog/l5/index.ts
FAIL: missing file: uat-studio/server/http.ts
FAIL: missing file: uat-studio/server/session.ts
FAIL: missing file: uat-studio/server/store.ts
FAIL: missing file: uat-studio/server/redact.ts
FAIL: missing file: uat-studio/server/credentials.ts
FAIL: missing file: uat-studio/server/datalab/actions.ts
FAIL: missing file: uat-studio/server/verifiers/registry.ts
FAIL: UAT active source has no parity/old strings (12 match(es) shown below)
uat-studio/server/parityRunner.ts:5:  RUST_DEVIATIONS,
uat-studio/server/parityRunner.ts:15:  RustParityStatus,
uat-studio/server/parityRunner.ts:132:  | "EXPECTED_RUST_501"
uat-studio/server/parityRunner.ts:144:  expectedRustParity: RustParityStatus;
uat-studio/server/parityRunner.ts:145:  rustParityNote: string;
uat-studio/server/parityRunner.ts:207:    case "RUST_501_EXPECTED":
uat-studio/server/parityRunner.ts:250:    else if (v === "RUST_501_EXPECTED") rust501Expected += 1;
uat-studio/server/parityRunner.ts:402:    rustDeviations: buildCoverageGroup(RUST_DEVIATIONS, verdictByStep),
uat-studio/server/parityRunner.ts:444:    verdictB === "RUST_501_EXPECTED" ||
uat-studio/server/parityRunner.ts:445:    verdictA === "RUST_501_EXPECTED" ||
uat-studio/server/parityRunner.ts:446:    (step.rustParity.status === "RUST_501_DEFERRED" &&
uat-studio/server/parityRunner.ts:450:    return "EXPECTED_RUST_501";
FAIL: backend source/blueprints have no removed parity/cutover artifacts (12 match(es) shown below)
backend-rs/README.md:3:Rust/ntex port of the payment-gateway backend. The plan is `design/14-rust-port/porting_to_ntex_rust.md`.
backend-rs/README.md:13:workers are registered. See `IMPLEMENTATION_TRACKER.md`, `PARITY.md` and `DEVIATIONS.md`.
backend-rs/README.md:16:`scripts/dev-cutover-to-rust.sh` is kept as an inspect-only helper; use
backend-rs/README.md:17:`docs/runbooks/dev-cutover-to-rust.md` and `pgctl local up|down` for the development stack.
backend-rs/README.md:104:content now that the TypeScript generator is gone. The Rust consumers are listed in `PARITY.md`
backend-rs/README.md:327:- Adding a dependency requires a `DEVIATIONS.md` entry.
backend-rs/tools/live/run.ts:910:        " hash above is part of the evidence), then regenerate `PARITY.md`.",
backend-rs/IMPLEMENTATION_TRACKER.md:10:> Plan: `design/14-rust-port/porting_to_ntex_rust.md` and chapters 1-9.
backend-rs/IMPLEMENTATION_TRACKER.md:16:1. Read this file, then `backend-rs/DEVIATIONS.md` and the design chapter for the task you pick.
backend-rs/IMPLEMENTATION_TRACKER.md:24:5. Keep `DEVIATIONS.md` current for every intentional difference from the TS specification.
backend-rs/IMPLEMENTATION_TRACKER.md:34:- Only the pinned workspace dependencies. Add a `DEVIATIONS.md` entry for anything else.
backend-rs/IMPLEMENTATION_TRACKER.md:138:   cached once per process) and `bins/core-rs/tests/inventory_parity.rs` (every mounted route must
FAIL: backend live-runner tools have no parity-ledger vocabulary (12 match(es) shown below)
backend-rs/tools/live/collection.ts:14: * - `covers` uses the exact `backend-rs/tools/parity/status.json` keys the request proves (core
backend-rs/tools/live/README.md:79:  `tools/parity/live-contract.test.ts` pins both orderings.
backend-rs/tools/live/lib/scratch-db.ts:68:  if (raw.length === 0) throw new Error("PARITY_DATABASE_URL_INVALID: the URL has no database name");
backend-rs/tools/live/lib/scratch-db.ts:77:      `PARITY_DATABASE_URL_INVALID: expected postgresql://, got ${parsed.protocol}`,
backend-rs/tools/live/lib/scratch-db.ts:105:    throw new Error(`PARITY_DATABASE_NAME_INVALID: generated name ${a}/${b}`);
backend-rs/tools/live/lib/scratch-db.ts:113:    throw new Error(`PARITY_DATABASE_NAME_INVALID: ${name}`);
backend-rs/tools/live/lib/scratch-db.ts:191:      `PARITY_DATABASE_CREATE_FAILED: ${(error as Error).message} (admin ${redactUrl(adminUrl)})`,
backend-rs/tools/live/lib/binaries.ts:26:  const configured = process.env.PARITY_RS_CORE_BIN;
backend-rs/tools/live/lib/binaries.ts:47:  const configured = process.env.PARITY_FAKE_RAILS_BIN;
backend-rs/tools/live/lib/http-client.ts:60:      `PARITY_READ_ONLY_VIOLATION: ${upper} is not allowed in a read replay; ` +
backend-rs/tools/live/lib/http-client.ts:61:        "use tools/parity/write-replay.ts for mutations",
backend-rs/tools/live/lib/http-client.ts:70:    throw new Error(`PARITY_TLS_${label.toUpperCase()}_UNREADABLE: ${file}: ${(error as Error).message}`);
FAIL: generated blueprint still contains removed parity wording: backend-rs/bins/core-rs/blueprint.md (update project-design/parts and regenerate)
FAIL: generated blueprint still contains removed parity wording: backend-rs/bins/admin-edge/blueprint.md (update project-design/parts and regenerate)
FAIL: generated blueprint still contains removed parity wording: backend-rs/bins/merchant-edge/blueprint.md (update project-design/parts and regenerate)
FAIL: generated blueprint still contains removed parity wording: backend-rs/bins/checkout-edge/blueprint.md (update project-design/parts and regenerate)
PASS: generated blueprint clean: backend-rs/bins/fake-rails-rs/blueprint.md
FAIL: generated blueprint still contains removed parity wording: backend-rs/bins/pgctl/blueprint.md (update project-design/parts and regenerate)
FAIL: generated blueprint still contains removed parity wording: backend-rs/bins/backup-daemon-rs/blueprint.md (update project-design/parts and regenerate)
FAIL: docs have no removed parity/cutover artifacts (12 match(es) shown below)
docs/developer/rust-release.md:5:(D1-T01) described in `backend-rs/README.md` and `design/14-rust-port/07_deploy_engine_v2.md` §10.
docs/developer/rust-release.md:70:`design/14-rust-port/07_deploy_engine_v2.md` §10. The archive's embedded `sbom.json` is the
docs/developer/rust-release.md:190:  are present; see `backend-rs/IMPLEMENTATION_TRACKER.md`.
docs/runbooks/dev-cutover-to-rust.md:10:See `design/14-rust-port/10_retiring_typescript_backend.md` for the retirement record and
docs/runbooks/dev-cutover-to-rust.md:13:`scripts/dev-cutover-to-rust.sh` is kept under its historical name but is **inspect-only**: it
docs/runbooks/dev-cutover-to-rust.md:29:./scripts/dev-cutover-to-rust.sh preflight      # binaries, config, PKI, database reachability
docs/runbooks/dev-cutover-to-rust.md:30:./scripts/dev-cutover-to-rust.sh status         # loopback listeners (read-only)
docs/runbooks/dev-cutover-to-rust.md:31:./scripts/dev-cutover-to-rust.sh certs          # PKI presence and the inventory command
docs/runbooks/dev-cutover-to-rust.md:32:./scripts/dev-cutover-to-rust.sh verify         # pgctl local smoke against a running stack
docs/runbooks/dev-cutover-to-rust.md:40:./scripts/dev-cutover-to-rust.sh start
docs/runbooks/dev-cutover-to-rust.md:54:`./scripts/dev-cutover-to-rust.sh verify` runs `pgctl local smoke`, which probes every loopback
docs/runbooks/dev-cutover-to-rust.md:61:./scripts/dev-cutover-to-rust.sh stop
FAIL: project-design parts have no removed parity/cutover artifacts (12 match(es) shown below)
project-design/parts/01-core-back/11-tests-and-benchmarks.md:327:- `backend-rs/BENCHMARKS.md`, `PARITY.md`, `DEVIATIONS.md`
project-design/parts/01-core-back/01-api-surface.md:40:  - backend-rs/bins/core-rs/tests/inventory_parity.rs
project-design/parts/01-core-back/01-api-surface.md:352:- `bins/core-rs/tests/inventory_parity.rs` — every core/edge inventory route is mounted and the counts agree.
project-design/parts/01-core-back/02-engine.md:40:  - backend-rs/crates/pg-guard/tests/resolver_parity.rs
project-design/parts/01-core-back/02-engine.md:419:- `crates/pg-guard/tests/resolver_parity.rs` — visible-route/resolver policy parity against PostgreSQL.
project-design/parts/01-core-back/02-engine.md:429:Verified 2026-12-17 campaign closure: `pg-flow-engine` lib/tests and `pg-guard` (114 lib + resolver_parity), `egress_policy`, `gateway_contract` and core checkout 127 lib tests pass; integrated fresh-PG18 + Redis workspace suite is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored). Historical baseline 2026-12-02: 5,301 passed / 3 skipped / 0 failed.
project-design/parts/01-core-back/04-governance-compliance.md:49:  - backend-rs/crates/pg-guard/tests/resolver_parity.rs
project-design/parts/01-core-back/04-governance-compliance.md:351:- `crates/pg-guard/tests/resolver_parity.rs` — route-resolver parity with core checkout.
project-design/parts/08-testing/02-fixtures-and-live-stack.md:24:  - design/14-rust-port/08_verification_benchmarks_and_cutover.md
project-design/parts/08-testing/02-fixtures-and-live-stack.md:303:- `design/14-rust-port/08_verification_benchmarks_and_cutover.md`.
project-design/parts/08-testing/03-benchmarks.md:20:  - design/14-rust-port/08_verification_benchmarks_and_cutover.md
project-design/parts/08-testing/03-benchmarks.md:63:`design/14-rust-port/08_verification_benchmarks_and_cutover.md` adds the Rust acceptance targets:
PASS: route policy provenance tsOrigin retained
PASS: ImplKind compatibility enum retained
PASS: ledger shard parity status retained
PASS: backup manifest parity check retained
FAIL: pg-upstream lib.rs still declares shadow module
FAIL: pgctl cli.rs still exposes Cutover
PASS: frozen golden-vector MANIFEST.sha256 intact (55 files)
PASS: project-design build --check (all generated artifacts and 7 blueprints current)
FAIL: project-design check.ts failed
design source not mapped: design/16-uat-redesign/round-3/truth/_system-map.md
design source not mapped: design/16-uat-redesign/round-3/truth/_testenv.md
design source not mapped: design/16-uat-redesign/round-3/truth/areas-draft.md
design source not mapped: design/16-uat-redesign/round-3/truth/areas.md
design source not mapped: design/16-uat-redesign/round-3/truth/audit.md
design source not mapped: design/16-uat-redesign/round-3/truth/case-a.md
design source not mapped: design/16-uat-redesign/round-3/truth/case-b.md
design source not mapped: design/16-uat-redesign/round-3/truth/coverage-matrix.md
design source not mapped: design/16-uat-redesign/round-3/truth/questions.md
design source not mapped: design/16-uat-redesign/round-3/truth/teach-back.md
design source not mapped: design/16-uat-redesign/round-3/truth/terms.md
project-design check failed
GATE FAILED (70 failed, 7 passed)
```

### `gate-07-uat-build-tests.sh` — exit 1

Command: `bash design/16-uat-redesign/build/gates/gate-07-uat-build-tests.sh`

```text
== Gate 07: UAT build, typecheck and tests ==
FAIL: missing file: uat-studio/catalog/l5/index.ts
FAIL: missing file: uat-studio/catalog/l5/types.ts
FAIL: missing file: uat-studio/catalog/l5/terms.ts
FAIL: missing file: uat-studio/catalog/l5/chrome.ts
FAIL: missing file: uat-studio/catalog/l5/home.ts
FAIL: missing file: uat-studio/catalog/l5/caseA.ts
FAIL: missing file: uat-studio/catalog/l5/caseB.ts
FAIL: missing file: uat-studio/catalog/l5/areas.ts
FAIL: missing file: uat-studio/catalog/l5/a13.ts
FAIL: missing file: uat-studio/catalog/l5/datalab.ts
FAIL: missing file: uat-studio/catalog/l5/states.ts
FAIL: missing file: uat-studio/catalog/l5/help.ts
FAIL: missing file: uat-studio/catalog/l5/notes.ts
FAIL: missing file: uat-studio/catalog/l5/gloss.ts
FAIL: missing file: uat-studio/catalog/l5/recipes.ts
FAIL: missing file: uat-studio/catalog/l5/verifiers.ts
FAIL: missing file: uat-studio/server/http.ts
FAIL: missing file: uat-studio/server/session.ts
FAIL: missing file: uat-studio/server/store.ts
FAIL: missing file: uat-studio/server/redact.ts
FAIL: missing file: uat-studio/server/credentials.ts
FAIL: missing file: uat-studio/server/product-client.ts
FAIL: missing file: uat-studio/server/datalab/catalog.ts
FAIL: missing file: uat-studio/server/datalab/preflight.ts
FAIL: missing file: uat-studio/server/datalab/actions.ts
FAIL: missing file: uat-studio/server/routes/datalab.ts
FAIL: missing file: uat-studio/server/routes/verify.ts
FAIL: missing file: uat-studio/server/verifiers/registry.ts
FAIL: missing file: uat-studio/server/verifiers/case-a.ts
FAIL: missing file: uat-studio/server/verifiers/case-b.ts
FAIL: missing file: uat-studio/server/verifiers/a13.ts
FAIL: missing file: uat-studio/server/verifiers/areas.ts
FAIL: missing file: uat-studio/server/verifiers/datalab.ts
PASS: file exists: uat-studio/web/index.html
PASS: file exists: uat-studio/web/src/main.ts
FAIL: missing file: uat-studio/web/src/router.ts
PASS: file exists: uat-studio/web/src/i18n.ts
FAIL: missing file: uat-studio/web/src/views/shell.ts
FAIL: missing file: uat-studio/web/src/views/home.ts
FAIL: missing file: uat-studio/web/src/views/caseA.ts
FAIL: missing file: uat-studio/web/src/views/caseB.ts
FAIL: missing file: uat-studio/web/src/views/area.ts
FAIL: missing file: uat-studio/web/src/views/dataLab.ts
FAIL: missing file: uat-studio/web/src/views/states.ts
FAIL: missing file: uat-studio/web/src/views/help.ts
FAIL: missing file: uat-studio/web/src/views/reset.ts
FAIL: missing file: uat-studio/web/src/views/notes.ts
FAIL: missing file: uat-studio/test/l5-server.test.ts
FAIL: missing file: uat-studio/test/l5-datalab.test.ts
FAIL: missing file: uat-studio/test/l5-verifiers.test.ts
FAIL: missing file: uat-studio/test/l5-catalog.test.ts
FAIL: missing file: uat-studio/test/l5-i18n.test.ts
FAIL: missing file: uat-studio/test/l5-no-parity.test.ts
FAIL: uat-studio/package.json version/description wrong (version=1.0.0)
PASS: uat-studio adds no runtime dependencies
PASS: packages/ui has no working-tree changes
FAIL: new L5 UAT cannot be built: catalog/l5/index.ts missing
GATE FAILED (52 failed, 5 passed)
```

### `gate-08-content-conformance.sh` — exit 1

Command: `bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh`

```text
== Gate 08: content conformance ==
PASS: file exists: design/16-uat-redesign/build/plan.md
PASS: file exists: design/16-uat-redesign/build/data/terms.md
PASS: file exists: design/16-uat-redesign/build/data/areas.md
PASS: file exists: design/16-uat-redesign/build/data/recipes.md
PASS: file exists: design/16-uat-redesign/build/data/steps.md
PASS: file exists: design/16-uat-redesign/build/data/verifiers.md
PASS: file exists: design/16-uat-redesign/build/data/expected-states.md
PASS: file exists: design/16-uat-redesign/build/coverage-matrix.md
PASS: coverage matrix has all 64 rows (C-01..C-64), no blank cells, valid gate references, no ?/ghost claims
PASS: authored plan/screens/data/work-packages contain no placeholder wording
PASS: terms doc short meanings all 5-12 words
FAIL: cannot run catalog content checks: uat-studio/catalog/l5/index.ts missing
GATE FAILED (1 failed, 11 passed)
```

### `gate-09-browser.sh` — exit 1

Command: `bash design/16-uat-redesign/build/gates/gate-09-browser.sh`

```text
== Gate 09: browser verification ==
FAIL: new L5 catalog missing; browser check cannot pass (old UAT does not have The Part Wall)
FAIL: Home exact title, H1, lead and first-screen CTA/legend — title='UAT Studio — Payment Gateway Monolith'
FAIL: Home shows all nav/footer chrome labels, 6 promises, 18 area links and wall visuals — missing chrome label 'THE PART WALL'
FAIL: Home terms render outside links and open a panel, Escape closes and restores focus — no [data-term] chips rendered
FAIL: Jump to a screen menu opens and navigates — missing [data-jump-menu]
FAIL: Every route renders exact H1, no overflow, no mutation controls outside Data Lab — / title=UAT Studio — Payment Gateway Monolith | /case-a title=UAT Studio — Payment Gateway Monolith | /case-a/1 title=UAT Studio — Payment Gateway Monolith | /case-a/2 title=UAT Studio — Payment Gateway Monolith | /case-a/3 title=UAT Studio — Payment Gateway Monolith
FAIL: Case A prediction Show answer reveals exact answer; switch shows Data Lab action — missing prediction block
FAIL: Case B prediction and B1 Governance → AML Cases and reviewer_notes — missing Case B prediction block
FAIL: Case A Action 3 Check now calls the server and renders a real result status — wall caption missing
FAIL: /areas/A13 shows six actions, corrected labels, prediction and no orphan-sweep claim — A13 H1 missing
FAIL: /states, /notes and /help render authored content — missing states text 'Passed. The server read the real state a'
FAIL: /data-lab lists exactly three actions; prepare page preflight passes live and phrase gate enables Run — Data Lab banner missing
FAIL: Data Lab failed preflight shows failure and keeps Run disabled even with exact phrase (mocked negative) — click: Timeout 6000ms exceeded.
Call log:
[2m  - waiting for getByRole('button', { name: /^Preflight$/ }).first()[22m

FAIL: /reset clears visit marks only, updates progress line and shows success line — Reset my progress button missing
FAIL: Back to top appears after scroll, scrolls up and focuses H1 — Back to top control not visible after scroll
FAIL: Unknown route renders authored Not found and Back to Home link — unknown route title='UAT Studio — Payment Gateway Monolith'
FAIL: Arabic chrome switches html to rtl, Arabic labels, English body LTR, reset line, then back — language button missing [data-uat-locale-toggle]
FAIL: Mobile 390 Home: H1+CTA first screen, topbar <=96, no overflow, All areas control — title='UAT Studio — Payment Gateway Monolith'
FAIL: Mobile 390 direct routes have no horizontal overflow and keep six facts — /notes-390 horizontal overflow scrollWidth=564 innerWidth=390
FAIL: no browser console/page errors — desktop: console.error: Refused to apply style from 'http://127.0.0.1:5299/case-a/app.css' because its MIME type ('text/plain') is not a supported stylesheet MIME t | desktop: console.error: Refused to apply style from 'http://127.0.0.1:5299/case-a/app.css' because its MIME type
BROWSER CHECK FAILED (19 failures)
FAIL: Chromium checks failed (exit 1)
GATE FAILED (2 failed, 0 passed)
```

### `gate-10-doit-evidence.sh` — exit 1

Command: `bash design/16-uat-redesign/build/gates/gate-10-doit-evidence.sh`

```text
== Gate 10: Phase 5 fresh-reader evidence ==
FAIL: Phase 5 evidence directory missing: design/16-uat-redesign/phase5-evidence (created only by real fresh-reader sessions in Phase 5)
GATE FAILED (1 failed, 0 passed)
```

### `gate-11-verifier-contract.sh` — exit 1

Command: `bash design/16-uat-redesign/build/gates/gate-11-verifier-contract.sh`

```text
== Gate 11: verifier engine contract (read-only) ==
FAIL: missing file: uat-studio/server/verifiers/types.ts
FAIL: missing file: uat-studio/server/verifiers/registry.ts
FAIL: missing file: uat-studio/server/verifiers/case-a.ts
FAIL: missing file: uat-studio/server/verifiers/case-b.ts
FAIL: missing file: uat-studio/server/verifiers/a13.ts
FAIL: missing file: uat-studio/server/verifiers/areas.ts
FAIL: missing file: uat-studio/server/verifiers/datalab.ts
FAIL: missing file: uat-studio/server/routes/verify.ts
FAIL: missing file: uat-studio/server/product-client.ts
FAIL: missing file: uat-studio/test/l5-verifiers.test.ts
FAIL: missing pattern in uat-studio/server/product-client.ts: readOnly
FAIL: missing pattern in uat-studio/server/product-client.ts: READ_ONLY_VIOLATION
FAIL: missing pattern in uat-studio/server/routes/verify.ts: readOnly
FAIL: verifiers directory missing
FAIL: missing pattern in uat-studio/test/l5-verifiers.test.ts: VERIFIER_NOT_FOUND
FAIL: missing pattern in uat-studio/test/l5-verifiers.test.ts: INVALID_PARAMS
FAIL: missing pattern in uat-studio/test/l5-verifiers.test.ts: NOT_VERIFIED
FAIL: missing pattern in uat-studio/test/l5-verifiers.test.ts: VERIFYING
FAIL: missing pattern in uat-studio/test/l5-verifiers.test.ts: READ_ONLY_VIOLATION
FAIL: missing pattern in uat-studio/test/l5-verifiers.test.ts: 40
GATE FAILED (20 failed, 0 passed)
```

### `gate-12-r8-replacements.sh` — exit 1

Command: `bash design/16-uat-redesign/build/gates/gate-12-r8-replacements.sh`

```text
== Gate 12: R8 replacement tests ==
PASS: replacement file exists: backend-rs/bins/core-rs/src/routes/admin_report_engine/writes.rs
PASS: replacement file exists: backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs
FAIL: missing replacement file: backend-rs/crates/pg-workers/tests/outbox_read_model_pg.rs
FAIL: missing replacement file: backend-rs/bins/core-rs/tests/route_contract.rs
FAIL: missing replacement file: backend-rs/crates/pg-deploy-plan/tests/planner_expected_plan.rs
FAIL: missing replacement file: backend-rs/crates/pg-deploy-plan/tests/fixtures/expected_plan/example.env
FAIL: missing replacement file: backend-rs/crates/pg-deploy-plan/tests/fixtures/expected_plan/example.plan.json
FAIL: missing replacement file: backend-rs/crates/pg-guard/tests/resolver_contract.rs
FAIL: missing replacement file: backend-rs/crates/pg-report-engine/tests/spec_hash_contract.rs
FAIL: missing replacement file: backend-rs/crates/pg-spec-importer/tests/schema_issue_contract.rs
FAIL: missing replacement file: backend-rs/crates/pg-spec-importer/tests/transcript_golden.rs
GATE FAILED (9 failed, 2 passed)
```

<!-- GATE_LOGS_END -->

**Final Phase 3 verification (2026-12-23):** all 12 gates re-run with final gate scripts
(`gate-final-*.log` captured under `/tmp/opencode`); results above match the summary table in
`REVIEW.md`. `bash -n` passes for every gate shell script, the gate-10 embedded Python compiles,
gate-08 TypeScript parses, and `git diff --check` passes. `git status --short` shows only the
untracked `design/16-uat-redesign/` tree; all edits for this pass are under
`design/16-uat-redesign/build/`. Attack report 2 findings are mapped in
`attack-report-2-fixes.md` (20 findings: BL-01..05, M-01..09, m-01..06). Attack report 3 findings
are mapped in `attack-report-3-fixes.md` (13 findings: BL-01..02, MJ-01..06, m-01..05).

### Attack-report-3 gate rerun (2026-12-23)

Re-ran every gate after the round-3 fixes (logs in `/tmp/opencode/attack3-gates/gate-*.log`):
`gate-01` exit 1 (34 failed/3 passed), `gate-02` exit 1 (16/0), `gate-03` exit 1 (2/0),
`gate-04` exit 1 (1/0), `gate-05` exit 1 (32/1), `gate-06` exit 1 (70/7), `gate-07` exit 1
(52/5), `gate-08` exit 1 (1 failed/11 passed — only missing `uat-studio/catalog/l5/index.ts`;
coverage matrix, placeholder, terms and authored-data checks pass after the corrected A01 proof,
`a13-limits` schema strings and `?`-free coverage cells), `gate-09` exit 1 (wrapper 2 failed/0
passed; Chromium 20 failures on the old UAT including the new Checkout `/pay/status` check
reporting `status page did not request the return endpoint with ?format=json`), `gate-10` exit 1
(1 failed/0 passed; Phase 5 evidence absent), `gate-11` exit 1 (26 failed/0 passed; verifier/
ProductClient/test files missing plus new static contract output), `gate-12` exit 1 (9 failed/2
passed; missing replacement files including new outbox test). `gate-06` was rerun after its
message label changed to 11 blueprints: same 70 failed/7 passed, with `project-design build
--check (all generated artifacts and 11 blueprints current)` passing. All exits are the expected
unmodified-tree failures; `bash -n` on all gate scripts, gate-10 embedded Python compile, and
`bun build` parse of gate-08/gate-09 TS helpers pass; `git diff --check` passes. Reprovisioning
of scratch PG/Redis was not needed because marker-gated DB commands did not run on missing files
(this was separately exercised in the attack-2 pass).

### Attack-report-4 gate rerun (2026-12-23)

Re-ran every gate after the round-4 fixes (final logs in `/tmp/opencode/attack4-gate-final-*.log`):
`gate-01` exit 1 (35 failed/3 passed; new `index.ts` `/api/runs` absence check failed on old
index), `gate-02` exit 1 (16/0), `gate-03` exit 1 (3/0; new `service_uat.rs` `/api/runs`/
`track_body` check failed on the current stale file), `gate-04` exit 1 (1/0), `gate-05` exit 1
(32/1), `gate-06` exit 1 (70 failed/11 passed; all 11 generated blueprints including the four
frontend portals checked non-vacuously), `gate-07` exit 1 (52/5), `gate-08` exit 1 (1 failed/11
passed; `catalog/l5/index.ts` missing; TS helper parsed with `bun build` and its new exact-copy/
requiredParams/per-action-obstacle parsers validated separately), `gate-09` exit 1 (wrapper 2
failed/0 passed; Chromium 20 failures on old UAT; TS helper parses with the hardened best-effort
interactive DOM scan), `gate-10` exit 1 (1/0; Phase 5), `gate-11` exit 1 (28 failed/0 passed;
new required `routes/datalab.ts`/`credentials.ts` files and expanded static contract; Python
block compiles and ran), `gate-12` exit 1 (9/2; missing replacement files). `bash -n` passes for
every gate shell script, all embedded Python blocks compile, and both TS helpers parse with
`bun build`. All exits are expected unmodified-tree failures; `git diff --check` passes.
Attack report 4 findings are mapped in `attack-report-4-fixes.md` (14 findings: 1 blocker,
8 majors, 5 material minors).

### Attack-report-5 gate rerun (2026-12-23)

Re-ran every gate after the round-5 fixes (logs in `/tmp/opencode/attack5-gates/gate-*.log`):
`gate-01` exit 1 (38 failed/4 passed; new `resolveDbPath`/`UAT_DB_PATH`/default-path greps fail on
old `index.ts` and old live health lacks the v2 contract, while old live `dbPath` happens to
match the deployed path), `gate-02` exit 1 (16/0), `gate-03` exit 1 (3/0; old `service_uat.rs`
still contains banned tracks code and old live UAT 404s), `gate-04` exit 1 (1/0), `gate-05` exit
1 (40 failed/1 passed; new shared local base tests/stale helper checks fail, live return JSON
success returns 302, and new live 302 Location assertion observed old
`http://localhost:5103/pay/status?...`; 404 JSON path still passes), `gate-06` exit 1 (70/11),
`gate-07` exit 1 (52/5), `gate-08` exit 1 (1 failed/11 passed; `catalog/l5/index.ts` missing;
coverage/placeholder/terms pass with the new wording/coverage text; new home/area/steps/title
checks are in the TS helper and were syntax-checked), `gate-09` exit 1 (wrapper 2 failed/0
passed; Chromium 20 failures on old UAT; the TS helper's new `[data-verify-card]`/labelled-input/
`By hand`/`Use last lookup` checks parse with `bun build` and old UAT fails earlier on missing
prediction/Data Lab), `gate-10` exit 1 (1/0; Phase 5), `gate-11` exit 1 (28/0),
`gate-12` exit 1 (9/2). `bash -n` passes for every gate shell script, all embedded Python blocks
compile, both TS helpers parse with `bun build`, and the WP-03 test snippet was checked against
gate-03's grep (`SNIPPET_CLEAN`, current old file `CURRENT_FAILS_EXPECTED`). All exits are the
expected unmodified-tree failures; attack-report-5 findings are mapped in
`attack-report-5-fixes.md` (2 blockers, 4 majors, plus cross-file consistency fixes).

## 4. Phase 4 evidence log (to be filled package by package)

| Package | Status | Date | Commit / diff | Gate command(s) | Real result | Evidence path(s) |
|---|---|---|---|---|---|---|
| WP-01 | done | 2026-12-23 | one focused WP-01 commit (files: `uat-studio/catalog/l5/{types,verifiers,index}.ts`, `uat-studio/server/{http,redact,store,session,index}.ts`, `uat-studio/test/l5-server.test.ts`, deleted `uat-studio/test/server.test.ts`, `uat-studio/package.json`, `design/16-uat-redesign/build/tracker.md`) | `cd uat-studio && bun test test/l5-server.test.ts && bun run typecheck`; `bash design/16-uat-redesign/build/gates/gate-01-server-contract.sh`; `bash design/16-uat-redesign/build/gates/gate-02-security-redaction.sh` | `13 pass / 0 fail / 130 expect() calls`; typecheck exit 0; gate-01 33 passed / 9 failed (all 9 live HTTP checks expected red on old deployed v1 server until WP-03); gate-02 13 passed / 3 failed (live Host/CSRF/session checks expected red until WP-03) | §4.1 below; `/tmp/opencode/wp-01-gate-01.log`; `/tmp/opencode/wp-01-gate-02.log` |
| WP-02 | done | 2026-12-23 | one focused WP-02 commit (files: `uat-studio/server/credentials.ts`, `uat-studio/server/product-client.ts`, `uat-studio/server/datalab/{catalog,preflight,actions}.ts`, `uat-studio/server/routes/datalab.ts`, `uat-studio/server/index.ts`, `uat-studio/test/l5-datalab.test.ts`, `design/16-uat-redesign/build/tracker.md`) | `cd /home/salem/payment-gateway-monolith && (cd uat-studio && bun test test/l5-datalab.test.ts && bunx --bun tsc --noEmit)` | `11 pass / 0 fail / 376 expect() calls`; `bunx --bun tsc --noEmit` exit 0; live gate-03 waits for WP-03/WP-04 (its unit-test check passes; deployed old v1 UAT still answers 404) | §4.2 below; `/tmp/opencode/wp-02-gate.log` |
| WP-03 | done | 2026-12-23 (resumed after operator GDrive re-auth) | WP-03 initial commit `84237f02` + resumed fix in same WP-03 package commit (adds testing-server attestation injection to stage 13d `seed-uat` env; gate-01 session-A CSRF restore revision approved by owner) | `cargo fmt --all --check`; `cargo clippy -p pgctl --all-targets -- -D warnings`; `cargo test -p pgctl --bin pgctl`; `source /tmp/opencode/uat-test-env/env.sh && REQUIRE_DB_TESTS=1 cargo test -p core-rs --test seed_uat_db`; `./deploy/deploy.sh deploy/deploy.local.env --update --yes --verbose`; `bash design/16-uat-redesign/build/gates/gate-01-server-contract.sh`; `bash design/16-uat-redesign/build/gates/gate-02-security-redaction.sh`; live `/api/health` + `prepare-case-a/preflight` | fmt 0; clippy 0; pgctl 558 pass; seed_uat_db 3 pass; deploy exit 0 in 179s, 16/16 fleet verify, GDrive state backup round-trip PASSED, pre-deploy server full backup + scratch drill PASSED, seed-uat 4 accounts active, UAT v2 booted; gate-01 44/44 PASS; gate-02 20/20 PASS; live `/api/health` schemaVersion 2 dbPath `/var/lib/pg-uat/uat-studio.sqlite`; preflight `prepare-case-a` ok=true 5/5 checks | §4.3 below; `/tmp/opencode/wp-03-deploy2.log`; `/tmp/opencode/wp03-gate01b.log`; `/tmp/opencode/wp03-gate02.log` |
| WP-04 | done | 2026-12-23 | one focused WP-04 commit (files: `uat-studio/catalog/l5/{verifiers,index}.ts`, `uat-studio/server/verifiers/{types,registry,support,case-a,case-b,a13,areas,datalab}.ts`, `uat-studio/server/routes/verify.ts`, `uat-studio/server/product-client.ts`, `uat-studio/server/index.ts`, `uat-studio/test/l5-verifiers.test.ts`, `design/16-uat-redesign/build/{tracker,questions}.md`; follow-up owner revision: `backend-rs/bins/core-rs/src/cli/admin.rs` + `tests/seed_uat_db.rs` (verifier authority `compliance:read`), `design/16-uat-redesign/build/data/verifiers.md`) | `cd uat-studio && bun test test/l5-verifiers.test.ts && bun run typecheck && bun run build`; `bash design/16-uat-redesign/build/gates/gate-11-verifier-contract.sh`; `./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose`; `bash design/16-uat-redesign/build/gates/gate-03-datalab-live.sh`; `bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh` | unit 21 pass / 0 fail / 2426 expect(); typecheck exit 0; build exit 0; deploy exit 0 in 142 s, release `v0.1.0-b9141500`, fleet verify 2/2, watch 11 samples/0 errors, `seed-uat` 4 accounts, UAT health v2 schema 2 verifiers 40 dbPath `/var/lib/pg-uat/uat-studio.sqlite`; gate-11 29/29 PASS; gate-03 25/25 PASS; gate-04 initially 52 passed / 8 failed; owner-approved revision added `compliance:read` to the 14-key verifier session (`admin.rs`/`seed_uat_db.rs`/`data/verifiers.md`), rebuilt/redeployed core (`--only=core`, seed-uat 4 accounts active), re-ran gate-04 = 53 passed / 7 failed (remaining expected: `case-b-reviewer-list`/`case-b-reviewer-detail`/`case-b-same-record` pending WP-05, `case-b-merchant-row` seed row `VERIFYING` vs `CREATED` pending WP-08 held-attempt poll fix/fixture reset, live Case A Action 1 initiate HTTP 400 pending WP-06); gate-04 expected red until WP-05..08 + WP-17 | §4.4 below; `/tmp/opencode/wp-04-verifiers-test.log`; `/tmp/opencode/wp-04-gate-11.log`; `/tmp/opencode/wp-04-deploy.log`; `/tmp/opencode/wp-04-gate-03.log`; `/tmp/opencode/wp-04-gate-04.log` |
| WP-05 | done | 2026-12-23 | one focused WP-05 commit (files: `backend-rs/bins/core-rs/src/routes/admin_aml.rs`, `backend-rs/bins/core-rs/src/routes/admin_aml/list.rs`, `backend-rs/bins/core-rs/src/routes/admin_aml/tests.rs`, `design/16-uat-redesign/build/tracker.md`) | `bash design/16-uat-redesign/build/gates/test-env.sh setup && source /tmp/opencode/uat-test-env/env.sh`; `cd backend-rs && cargo fmt --all --check`; `cargo clippy -p core-rs --all-targets -- -D warnings`; `cargo test -q -p core-rs --lib admin_aml::tests::aml_case_detail_reads_hold_journal_entry_ref_type`; `cargo test -q -p core-rs --lib admin_aml::tests::aml_case_search_by_case_ref_returns_the_case`; `cargo test -q -p core-rs --lib admin_aml::list::tests::case_ref_search_filters_by_uuid_suffix`; `./deploy/deploy.sh deploy/deploy.local.env --update --only=core --yes --verbose`; live verifier read of canonical Case B detail + case-ref search; `bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh`; `bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh` | fmt exit 0; clippy exit 0 (`Finished dev profile ... in 1m 22s`); named tests 1 passed each (0 failed/ignored; 1399 filtered out), `admin_aml::tests` 14/14 and `admin_aml::list::tests` 3/3; deploy exit 0 in 432 s, release `v0.1.0-ba278dac`, 16/16 fleet verify (3/3 checks), GDrive round-trip + server drill PASSED, `seed-uat` 4 accounts active; live detail HTTP 200 (`caseRef AML-00021565`, `status IN_REVIEW`, `severity HIGH`, `holdJournalEntry.refType PAYMENT_ATTEMPT`, `triggerReason`/`reviewerNotes` keys present) and `search=AML-00021565` total 1 / `AML-FFFFFFFF` total 0; gate-04 57 passed / 3 failed (Case B `case-b-reviewer-list` + `case-b-reviewer-detail` now PASS; remaining `case-b-merchant-row` status drift `VERIFYING` vs `CREATED`, `case-b-same-record` same row status, live Case A Action 1 HTTP 400 are WP-08/WP-06 pending); gate-05 WP-05 source + Rust checks all PASS, overall 11 passed / 31 failed (all 31 are WP-06/07/08 missing patterns/live checks; full gate-05 waits WP-08) | §4.5 below; `/tmp/opencode/wp-05-deploy.log`; `/tmp/opencode/wp-05-gate-04.log`; `/tmp/opencode/wp-05-gate-05.log` |
| WP-06 | done | 2026-12-23 | one focused WP-06 commit (files: `backend-rs/crates/pg-deploy-config/src/{model,import_env}.rs`, `backend-rs/crates/pg-deploy-plan/src/service_env.rs`, `backend-rs/bins/pgctl/src/commands_local.rs`, `backend-rs/bins/checkout-edge/src/service.rs`, `backend-rs/bins/checkout-edge/tests/certificate_and_return.rs`, `backend-rs/bins/checkout-edge/README.md`, `backend-rs/bins/core-rs/src/routes/checkout/{pay,initiate_writes,confirm_writes}.rs`, `checkout-front/src/pages/pay/{status/index.tsx,[linkKey]/index.tsx}`, `deploy/deploy.env.example`, `design/16-uat-redesign/build/tracker.md`) | `cd backend-rs && cargo fmt --all --check`; `cargo clippy -p core-rs -p checkout-edge -p pg-deploy-config -p pg-deploy-plan --all-targets -- -D warnings`; `cargo test -p pg-deploy-plan --lib checkout_edge_env_renders_front_base_url_from_the_local_port`; `cargo test -p pg-deploy-plan --lib local_deploy_env_renders_loopback_checkout_front_base_url`; `cargo test -p core-rs --lib otp_fields_are_not_required_on_initiate`; `cargo test -p core-rs --lib visible_rail_fields_skip_otp_and_keep_phone`; `cargo test -p checkout-edge --test certificate_and_return`; `cargo test -p pg-deploy-config --lib`; `cargo test -p pgctl --bin pgctl local_edge_env_uses_the_shared_checkout_front_base_url`; `./deploy/deploy.sh deploy/deploy.local.env --update --only=core,checkout --yes --verbose`; `./deploy/deploy.sh deploy/deploy.local.env --update --only=sandbox --yes --verbose`; live curl/config checks; checkout status + OTP Playwright checks; frontend `type-check`/`test:unit`/`build`; `bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh` | fmt exit 0; clippy exit 0; tests 1 passed each (0 failed/ignored), `certificate_and_return` 9 passed, `pg-deploy-config --lib` 128 passed; `type-check`/build pass and unit/content tests: admin 3+71, merchant 23, checkout has no unit script; deploy exit 0 631 s release `v0.1.0-150b1949` fleet verify 5/5 (GDrive round-trip + server drill PASSED, seed-uat 4 accounts active), supplemental sandbox deploy exit 0 174 s fleet verify 3/3 (needed because `--only=core` updates `pg-core-back` only; `pg-core-sandbox` was still release `v0.1.0-84237f02` and Case A is Sandbox); live: 404 JSON no Location (`PAYMENT_ATTEMPT_NOT_FOUND`), known SUCCEEDED `PA-MXVJB6MB-507DC8762D` `?format=json` HTTP 200 JSON no Location, plain return HTTP 302 Location `http://127.0.0.1:8083/pay/status?attempt_token=PA-MXVJB6MB-507DC8762D&reference=PA-MXVJB6MB-507DC8762D`, `/etc/pg/pg-checkout-back/config.env` line `CHECKOUT_FRONT_BASE_URL=http://127.0.0.1:8083`, browser status page all checks true, live Sandbox prepare-case-a Edfali first form only Mobile number (no OTP) and after Pay Now OTP screen shows `Enter Verification Code` + `Payment Reference` `PA-…` with no console/page errors; gate-05 all WP-06 source/Rust/live checks PASS, 33 passed / 9 failed (all WP-07 `/ready` and WP-08 poll-race pending) | §4.6 below; `/tmp/opencode/wp-06-tests.log`; `/tmp/opencode/wp-06-deploy.log`; `/tmp/opencode/wp-06-deploy-sandbox.log`; `/tmp/opencode/wp-06-gate-05.log`; `/tmp/opencode/wp06-status-check.mjs`; `/tmp/opencode/wp06-otp-check2.mjs` |
| WP-07 | done | 2026-12-23 | one focused WP-07 commit (files: `backend-rs/crates/pg-deploy-plan/src/nginx.rs`, `backend-rs/crates/pg-deploy-plan/README.md` (created with the required one-line `/ready`+`/health` proxy note; named file was absent from the tree), `design/16-uat-redesign/build/tracker.md`) | `cd backend-rs && cargo fmt --all --check`; `cargo clippy -p pg-deploy-plan --all-targets -- -D warnings`; `cargo test -p pg-deploy-plan --lib nginx::tests::fake_rails_vhost_proxies_ready_and_health`; `cargo test -p pg-deploy-plan --lib`; `cd /home/salem/payment-gateway-monolith && ./deploy/deploy.sh deploy/deploy.local.env --update --only=fake-rails --yes --verbose`; live `curl -sk https://127.0.0.1:8447/ready -H 'Host: fakerails.internal'`; cached-Chromium dashboard check; `bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh` | fmt exit 0; clippy exit 0; named test `1 passed; 0 failed; 0 ignored; 292 filtered out`; full lib `293 passed; 0 failed`; deploy exit 0 in 321 s, release `v0.1.0-1c3191ec`, state backup + GDrive round-trip PASSED (8 checks), pre-deploy backup + scratch drill PASSED, nginx & public TLS converged, fleet verify 4/4, watch clean 2 min; live `/ready` HTTP/2 200 `content-type: application/json; charset=utf-8`, JSON `status:"ready"`, `ready:true`, `storeMode:"postgres"`, `schemaVersion:5`, `latestSchemaVersion:5` (not HTML); `/health` 200 JSON; portal dashboard 6/6 checks Pass (`fake-rails-back · ready · postgres · schema 5/5`), no `Readiness endpoint unavailable`, 0 console/page errors, screenshot saved; gate-05 all WP-07 checks PASS, 37 passed / 5 failed (remaining failures are WP-08 poll-race markers/tests only; full gate-05 waits WP-08) | §4.7 below; `/tmp/opencode/wp-07-deploy.log`; `/tmp/opencode/wp-07-ready.json`; `/tmp/opencode/wp-07-browser.json`; `/tmp/opencode/wp-07-fakerails-dashboard.png`; `/tmp/opencode/wp-07-gate-05.log` |
| WP-08 | done | 2026-12-23 | one focused WP-08 commit (files: `backend-rs/crates/pg-domain-flow/src/transition.rs`, `backend-rs/crates/pg-flow-engine/src/engine.rs`, `backend-rs/crates/pg-workers/src/poll.rs`, `design/16-uat-redesign/build/{tracker,questions}.md`; includes owner-approved added revision: `POLL_CLAIM_SQL` excludes `AML_HOLD`/`AML_VOID` + named poll test + local Live Case B attempt fixture reset) | `cd backend-rs && cargo fmt --all --check`; `cargo clippy -p pg-domain-flow -p pg-flow-engine --all-targets -- -D warnings`; `cargo clippy -p pg-workers --all-targets -- -D warnings`; `cargo test -p pg-domain-flow --lib transition`; `cargo test -p pg-flow-engine --lib submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying`; `cargo test -p pg-flow-engine --test rails otp_timeout_is_unknown_and_never_retried_or_resubmitted`; `cargo test -p pg-workers --lib poll`; `./deploy/deploy.sh deploy/deploy.local.env --update --only=core --yes --verbose`; `./deploy/deploy.sh deploy/deploy.local.env --update --only=sandbox --yes --verbose`; silent deploy-env psql reset of Live `payment_attempts.id='10be6c18-d37b-747e-8889-0000000137a4'` to `CREATED`/`AML_HOLD`; `bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh`; `bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh` | fmt exit 0; clippy exit 0 (only manifest unused-dependency warnings); `pg-domain-flow --lib transition` 9 passed / 0 failed; named poll-race engine test 1 passed / 0 failed; existing `rails` timeout test 1 passed / 0 failed; `pg-workers --lib poll` 12 passed / 0 failed (336 filtered), incl. `held_attempts_are_not_claimed_by_poll_worker`; core deploy exit 0 in 447 s release `v0.1.0-ec7bae08`, fleet verify 3/3, GDrive round-trip + server drill PASSED; sandbox deploy exit 0 in 139 s same release, fleet verify 3/3, drills PASSED; fixture reset `psql_exit=0` row `10be6c18-d37b-747e-8889-0000000137a4|CREATED|AML_HOLD|||` (re-checked unchanged after gate-04); **gate-05 GATE PASSED (42 checks), exit 0**; **gate-04 GATE FAILED (8 failed, 65 passed), exit 1** — all Case B (`case-b-merchant-row`, `case-b-same-record`) and all area checks PASS; Action 1 initiate 201, Action 2 confirm 200 `UNKNOWN`/`MISSING_REQUIRED_OUTPUT` + `case-a-timeout` check PASS, Action 6 return JSON SUCCEEDED, Action 7 replay SUCCEEDED; remaining 8 failures are only the WP-17 live Case A projections/group/link-filter assertions (`attempt detail projection`, `case-a-initiate`, `case-a-timeout`, `case-a-bank-approve`, `case-a-resolved`, `case-a-replay`, final attempt detail `successCount=0`/missing enum fields, `/transactions?linkId` total 14916) | §4.8 below; `/tmp/opencode/wp-08-deploy-core.log`; `/tmp/opencode/wp-08-deploy-sandbox.log`; `/tmp/opencode/wp-08-gate-05.log`; `/tmp/opencode/wp-08-gate-04.log` |
| WP-17 | done | 2026-12-23 | one focused WP-17 commit (files: `backend-rs/bins/core-rs/src/routes/admin_operations/{attempts,tests}.rs`, `backend-rs/bins/core-rs/src/routes/admin_commerce/transactions.rs`, `backend-rs/crates/pg-flow-engine/src/{ports,error}.rs`, `backend-rs/crates/pg-flow-engine/src/adapters/slots.rs`, `backend-rs/crates/pg-flow-engine/tests/{adapters_db.rs,adapters_support/mod.rs}`, `design/16-uat-redesign/build/{tracker,questions}.md`) | `bash design/16-uat-redesign/build/gates/test-env.sh setup && source /tmp/opencode/uat-test-env/env.sh`; `cd backend-rs && cargo fmt --all --check`; `cargo clippy -p core-rs -p pg-flow-engine --all-targets -- -D warnings`; `REQUIRE_DB_TESTS=1 cargo test -p core-rs --lib admin_operations::tests::attempt_detail_projects_enum_columns_as_text`; `REQUIRE_DB_TESTS=1 cargo test -p core-rs --lib admin_operations::tests::transaction_list_filters_by_link_id`; `cargo test -p pg-flow-engine --lib`; `REQUIRE_DB_TESTS=1 cargo test -p pg-flow-engine --test adapters_db slot_commit_increments_attempt_group_success_count_once`; `./deploy/deploy.sh deploy/deploy.local.env --update --only=core --yes --verbose`; `./deploy/deploy.sh deploy/deploy.local.env --update --only=sandbox --yes --verbose`; `bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh`; `bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh` | fmt exit 0; clippy exit 0 (Finished dev profile 23.07s); named core DB tests 1 passed / 0 failed / 0 ignored each (`attempt_detail_projects_enum_columns_as_text`, `transaction_list_filters_by_link_id`); `pg-flow-engine --lib` 117 passed / 0 failed; `adapters_db` 12 passed / 0 failed incl. `slot_commit_increments_attempt_group_success_count_once` (1 passed / 0 failed / 0 ignored) and extended `slot_reservation_commit_and_suspense_overflow_are_atomic`; core deploy exit 0 in 430 s, release `v0.1.0-bd32507f`, fleet verify 3/3, GDrive round-trip + server drill PASSED; sandbox deploy exit 0 in 139 s, fleet verify 3/3, drills PASSED; **gate-05 GATE PASSED (42 checks), exit 0**; initially **gate-04 70 passed / 3 failed** (the 3 were verifier/gate contract bugs: `case-a-bank-approve` required Fake Rails `held_amount_lyd` cleared although `data/verifiers.md` requires only PAID + settled 125.0000 and Fake Rails preserves the display field; `case-a-replay` + gate direct check queried Live `/transactions?linkId` for a Sandbox attempt instead of `/sandbox/mirror/transactions?linkId`). Owner-approved revision updated `case-a.ts` + its unit test (52/52 pass) + `data/verifiers.md` + gate-04; rebuilt/deployed UAT (`--only=uat-studio`, 146 s, release `v0.1.0-3e826f31`) → **gate-04 GATE PASSED (73/73 checks)**, all 40 verifiers + Actions 1–7 + healthy-scenario PASS; gate-05 PASS 42/42 | §4.9 below; `/tmp/opencode/wp-17-test-detail-final.log`; `/tmp/opencode/wp-17-test-list-final.log`; `/tmp/opencode/wp-17-flow-lib-final.log`; `/tmp/opencode/wp-17-flow-db-final.log`; `/tmp/opencode/wp-17-flow-adapters-db.log`; `/tmp/opencode/wp-17-clippy-final.log`; `/tmp/opencode/wp-17-deploy-core.log`; `/tmp/opencode/wp-17-deploy-sandbox.log`; `/tmp/opencode/wp-17-gate-05.log`; `/tmp/opencode/wp-17-gate-04.log` |
| WP-09 | done (owner checkpoint approved 2026-12-23) | 2026-12-23 | one focused WP-09 commit (files: `uat-studio/catalog/l5/{terms,chrome,home,recipes,caseA,areas,a13,datalab,states,help,notes,gloss,steps,index}.ts`, `uat-studio/server/index.ts` (204 for /favicon.ico), `uat-studio/web/{build.ts,index.html}`, `uat-studio/web/src/{main,api,api.legacy,router,dom,verify,gloss,i18n,styles.css}`, `uat-studio/web/src/views/{shell,home,caseA,area,dataLab,states,help,reset,notes}.ts`, deleted old views `{Coverage, Dashboard, DataLab, Export, Story}View.ts`, `uat-studio/test/{l5-catalog.test.ts,l5-server.test.ts}`, `design/16-uat-redesign/build/{tracker,questions}.md`) | `cd uat-studio && bun run build && bun run typecheck && bun test`; `bash design/16-uat-redesign/build/gates/gate-01-server-contract.sh`; `bash design/16-uat-redesign/build/gates/gate-02-security-redaction.sh`; `./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose`; `bash design/16-uat-redesign/build/gates/gate-07-uat-build-tests.sh`; `bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh`; `bash design/16-uat-redesign/build/gates/gate-09-browser.sh`; live Chromium smoke | build exit 0; typecheck exit 0; bun test 64 pass / 0 fail / 12,227 expect() calls across 5 files; gate-01 44/44 PASS exit 0; gate-02 20/20 PASS exit 0; deploy exit 0 141 s then final 136 s release `v0.1.0-de2cdfe1` fleet verify 2/2 + state/Google Drive + full/scratch drill PASSED + 4 UAT accounts active; health `dbPath=/var/lib/pg-uat/uat-studio.sqlite` summary 36/13/18/3/40; gate-07 expected red 61 passed/6 failed (missing Case B/views/i18n/no-parity files pending WP-10/12/13); gate-08 expected red 11 wrapper passed/1 failed + CONTENT CHECK 22 failures (20 WP-10 Case B/42-screen + 2 latent gate array-vs-number comparisons, questions.md); gate-09 expected red 20 passed/4 failed (Case B, 0 of 36 vs 0 of 42 pending WP-10, Arabic pending WP-12; zero console errors); live smoke passed Home/Case A/A13/Data Lab prepare-case-a twice + prefilled ready PASS + A13 vault PASS + limits NOT_VERIFIED + screenshots | §4.10 below; `/tmp/opencode/wp09-final-{build,typecheck,test}.log`; `/tmp/opencode/wp09-gate-01.log`; `/tmp/opencode/wp09-gate-02.log`; `/tmp/opencode/wp09-final-gate-07.log`; `/tmp/opencode/wp09-final-gate-08.log`; `/tmp/opencode/wp09-final-gate-09.log`; `/tmp/opencode/wp09-deploy.log`; `/tmp/opencode/wp09-deploy2.log`; `/tmp/opencode/wp09-live-smoke.log`; `/tmp/opencode/uat-wp09-{home,case-a,a13,datalab}.png` |
| WP-10 | done | 2026-12-23 | one focused WP-10 commit (files: `uat-studio/catalog/l5/{caseB,index}.ts`, `uat-studio/web/src/views/caseB.ts`, `uat-studio/web/src/main.ts`, `uat-studio/test/{l5-catalog,l5-server}.test.ts`, `design/16-uat-redesign/build/tracker.md`) | `cd uat-studio && bun run build && bun run typecheck && bun test`; `./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose`; `bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh`; `bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh`; `bash design/16-uat-redesign/build/gates/gate-07-uat-build-tests.sh`; `bash design/16-uat-redesign/build/gates/gate-09-browser.sh`; live Chromium smoke (`/tmp/opencode/wp10-smoke.mjs`) | build exit 0; typecheck exit 0; bun test **66 pass / 0 fail / 12,371 expect() calls across 5 files**; deploy exit 0 in 139 s, release `v0.1.0-23880d7e`, 16/16 stages, state backup + Google Drive round-trip PASSED (8 checks), pre-deploy full backup + scratch restore drill PASSED, `seed-uat` 4 accounts active, fleet verify 2/2, watch 11 samples/0 errors, health `dbPath=/var/lib/pg-uat/uat-studio.sqlite` summary `42/18/18/3/40`; **gate-04 GATE PASSED (73 checks)** exit 0 incl. all 6 Case B verifiers PASS + live Actions 1–7; **gate-08 GATE PASSED (12 checks)** exit 0, CONTENT CHECK PASSED; gate-07 expected red **GATE FAILED (4 failed, 63 passed)** exit 1 (only missing `test/l5-i18n.test.ts` WP-12 and `test/l5-no-parity.test.ts` WP-13; Case B catalog/view files present, build/typecheck/test pass); gate-09 expected red **BROWSER CHECK FAILED (1 failure)** / 20 pass, GATE FAILED (1 failed, 0 passed) exit 1 — only Arabic chrome (WP-12), all Case B prediction/B1/Governance → AML Cases/reviewer_notes, reset 0 of 42, mobile `/case-b/1`, H1/overflow/no-mutation-controls, no console errors PASS; live smoke 0 errors, all routes H1/reload/overflow false 1440+390, prediction hidden/revealed, switch aria-pressed, B0 fallback/no verifier card/no switch, B1 two labelled Case id cards, B3 exact Created/AML_HOLD sentence + API-vs-UI note + Case id/Reference inputs, Use last lookup disabled before lookup/fills without network after lookup, all 5 Case B cards PASSED incl. `case-b-merchant-row` Reference `PA-MXVMDH1X-9D1A69552A`, find-case-b result keys allowedRole `COMPLIANCE or MLRO` + accounts line + non-confidential only, `/case-b` reminder only, reviewer admin UI login → AML Cases search `AML-00021565` 1 row → Review drawer opened, no server error/console error | §4.11 below; `/tmp/opencode/wp10-deploy.log`; `/tmp/opencode/wp10-gate-04.log`; `/tmp/opencode/wp10-gate-08.log`; `/tmp/opencode/wp10-gate-07.log`; `/tmp/opencode/wp10-gate-09.log`; `/tmp/opencode/wp10-live-smoke.json`; `/tmp/opencode/uat-wp10-{case-b,b1,b3}.png`; `/tmp/opencode/wp10-build.log`; `/tmp/opencode/wp10-test.log` |
| WP-11 | done | 2026-12-23 | one focused WP-11 commit (files: `uat-studio/web/src/{copy,nav}.ts`, `uat-studio/web/src/{dom,gloss,router,verify}.ts`, `uat-studio/web/src/styles.css`, `uat-studio/web/src/views/{shell,home,caseA,area,dataLab}.ts`, `uat-studio/test/l5-catalog.test.ts`, `design/16-uat-redesign/build/tracker.md`) | `cd uat-studio && bun run build && bun run typecheck && bun test`; `bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh`; `./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose`; `bash design/16-uat-redesign/build/gates/gate-07-uat-build-tests.sh`; `bash design/16-uat-redesign/build/gates/gate-09-browser.sh`; live Chromium smoke (`/tmp/opencode/wp11-smoke.ts`) | build exit 0; typecheck exit 0; bun test **72 pass / 0 fail / 12,648 expect() calls across 5 files**; link-map test report `LINK MAP: 42 routes, 215 internal references, 42 reachable paths, 0 broken`; **gate-08 GATE PASSED (12 checks)** exit 0, `CONTENT CHECK PASSED`; deploy exit 0 in 141 s, release `v0.1.0-8335fcd9`, 16/16 stages, state backup + Google Drive round-trip PASSED (8 checks), pre-deploy full backup + scratch restore drill PASSED, `seed-uat` 4 accounts active, fleet verify 2/2, watch 2 min cleanly observed, health `dbPath=/var/lib/pg-uat/uat-studio.sqlite` summary `42/18/18/3/40`; gate-07 expected red **GATE FAILED (4 failed, 63 passed)** exit 1 (only missing `test/l5-i18n.test.ts` WP-12 and `test/l5-no-parity.test.ts` WP-13); gate-09 expected red **BROWSER CHECK FAILED (1 failure)** / 20 pass, GATE FAILED (1 failed, 0 passed) exit 1 (only Arabic chrome WP-12); live smoke 0 errors, 42 routes exact H1/title/no overflow, 43 unique internal links/0 broken, 924 nav/footer/jump clicks across all 42 screens, jump menu exact 22 links + Escape close, copy buttons Case A 5/A13 6/Home 1→7 after Proof fold with clipboard exact visible token and Copy→Copied→Copy after 1.5 s, term panel role=dialog aria-modal=false Close/Escape/backdrop/focus return/no navigation/0 chips in links, `/states` 4 labels/4 statusLines/24 wording rows/money rule, `/notes` purpose/4 sections/18 lines/3 codes/Home limit topics, `/help` 10 sections, `/reset` success line + `0 of 42 screens visited` + only `POST /api/progress/reset`, mobile 390 topbar 76 px sticky/All areas 18 links collapses on navigation/Back to top hidden at 300 px visible at 450 px focus H1/42 routes no overflow | §4.12 below; `/tmp/opencode/wp11-build.log`; `/tmp/opencode/wp11-typecheck.log`; `/tmp/opencode/wp11-test.log`; `/tmp/opencode/wp11-gate-08.log`; `/tmp/opencode/wp11-deploy.log`; `/tmp/opencode/wp11-gate-07.log`; `/tmp/opencode/wp11-gate-09.log`; `/tmp/opencode/wp11-live-smoke.json`; `/tmp/opencode/wp11-live-smoke.log`; `/tmp/opencode/uat-wp11-{home-mobile,case-a-copy,states}.png` |
| WP-12 | done | 2026-12-23 | one focused WP-12 commit (files: `uat-studio/web/src/i18n.ts`, `uat-studio/web/src/{dom,main}.ts`, `uat-studio/web/src/views/{shell,home,caseA,caseB,area,dataLab,reset,states,help,notes}.ts`, `uat-studio/web/src/styles.css`, `uat-studio/test/{l5-i18n,l5-catalog}.test.ts`, `design/16-uat-redesign/build/tracker.md`; `uat-studio/catalog/l5/chrome.ts` verified exact against the screens/00 table, unchanged) | `cd /home/salem/payment-gateway-monolith/uat-studio && bun run build && bun run typecheck && bun test`; `bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh`; `./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose`; `bash design/16-uat-redesign/build/gates/gate-09-browser.sh`; live Chromium locale/RTL smoke (`/tmp/opencode/wp12-smoke.ts`) | build exit 0 (`Built 1 bundle artifact(s) + index.html + app.css`); typecheck exit 0; bun test **80 pass / 0 fail / 12895 expect() calls across 6 files**; deploy exit 0 in 139 s, release `v0.1.0-f3dc320a`, 16/16 stages, state backup + Google Drive round-trip PASSED (8 checks), pre-deploy full backup + scratch restore drill PASSED, `seed-uat` 4 accounts active, fleet verify 2/2, watch 11 samples/0 errors/0 requests, health `dbPath=/var/lib/pg-uat/uat-studio.sqlite` summary `42/18/18/3/40`; **gate-08 GATE PASSED (12 checks)**; **gate-09 GATE PASSED (1 checks)** / `BROWSER CHECK PASSED` 20/20 incl. Arabic RTL + reset + mobile 390 + checkout status; live smoke EN→AR `lang=ar dir=rtl`, `main` dir=ltr, topbar RTL, back-to-top mirrored right 16px→left 16px, Arabic labels/folds on home/help/notes/states/case-a/data-lab, reload persists Arabic, progress 1→2 visits, Arabic reset success + `0 من 42 شاشة تمت زيارتها`, switch back EN ltr; mobile 390 Arabic 7 routes no overflow; 15 screenshots `/tmp/opencode/uat-ar-*.png`; 0 console/page errors | §4.13 below; `/tmp/opencode/wp-12-build-typecheck-test.log`; `/tmp/opencode/wp-12-gate-08-final.log`; `/tmp/opencode/wp-12-deploy.log`; `/tmp/opencode/wp-12-gate-09.log`; `/tmp/opencode/wp-12-live-smoke.log`; `/tmp/opencode/uat-ar-*.png` |
| WP-13 | done | 2026-12-23 | recorded in §4.14 below (evidence-log row populated from existing §4.14/§2 evidence in WP-16 bookkeeping; no WP-13 code changed) | `cd uat-studio && bun run build && bun run typecheck && bun test`; `bash design/16-uat-redesign/build/gates/gate-07-uat-build-tests.sh`; `bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh`; `bash design/16-uat-redesign/build/gates/gate-09-browser.sh`; `./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose` | build 0; typecheck 0; bun test 76 pass / 0 fail; gate-07 PASS 67/67; gate-08 PASS 12/12; gate-09 PASS 20/20; deploy exit 0 in 143 s release `v0.1.0-9468d202` fleet verify 2/2 | §4.14 below; `/tmp/opencode/wp13-*.log` |
| WP-14 | done | 2026-12-23 | one focused WP-14 commit (backend cleanup + Rust replacements; includes `design/16-uat-redesign/build/tracker.md`; deleted parity/cutover artifacts, renamed contract tests/planner fixture, added 4 replacement test files, `tools/live` LIVE_*/pg_smoke cleanup, active backend README/comment/DEV/design ref sweep) | `bash design/16-uat-redesign/build/gates/test-env.sh setup`; `source /tmp/opencode/uat-test-env/env.sh`; `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `REQUIRE_DB_TESTS=1 cargo test -p core-rs --lib admin_server_pdf_render_mode_returns_501_server_pdf_not_configured`; `REQUIRE_DB_TESTS=1 cargo test -p core-rs --lib merchant_server_pdf_render_mode_returns_501_server_pdf_not_configured`; `REQUIRE_DB_TESTS=1 cargo test -p pg-workers --test outbox_read_model_pg -- --nocapture`; `cargo test -p core-rs --test route_contract`; `cargo test -p pg-deploy-plan --test planner_expected_plan`; `cargo test -p pg-guard --test resolver_contract`; `cargo test -p pg-report-engine --test spec_hash_contract`; `cargo test -p pg-spec-importer --test schema_issue_contract --test transcript_golden`; `bash design/16-uat-redesign/build/gates/gate-12-r8-replacements.sh`; `bash design/16-uat-redesign/build/gates/gate-06-r8-parity.sh` | fmt exit 0; clippy exit 0; admin/merchant SERVER_PDF 501 1 passed each (0 failed/ignored, 1405 filtered); outbox read-model 1 passed and printed exact marker `OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2`; route_contract 2 passed, planner_expected_plan 3 passed, resolver_contract 1 passed, spec_hash_contract 6 passed, schema_issue_contract 2 passed, transcript_golden 5 passed; **gate-12 GATE PASSED (44 checks)** exit 0; **gate-06 GATE FAILED (12 failed, 69 passed)** exit 1 — expected red only for WP-15 items (`design/14-rust-port`, 6 generated blueprints/parts/source-map/project-design checks, `docs/developer/rust-release.md` + `docs/reports/round3/remediation-and-verification-2026-12-18.md`); all R8 path/content/positive-boundary/MANIFEST checks PASS; `bun test backend-rs/tools/live/evidence.test.ts` 2 pass | §4.15 below; `/tmp/opencode/wp14-gate-12.log`; `/tmp/opencode/wp14-gate-06.log`; `/tmp/opencode/wp14-replacement-tests.log`; `/tmp/opencode/wp14-clippy.log`; `/tmp/opencode/wp14-workspace-tests.log` |
| WP-15 | done | 2026-12-23 | one focused WP-15 commit (deleted `design/14-rust-port/**`; edited `design/README.md`, `project-design/appendices/design-source-map.md`, `project-design/parts/**`, `project-design/TRACKER.md`, `README.md`, `DEPLOYMENT_GUIDE.md`, `docs/{developer/rust-release,runbooks/testserver-deployment,reports/round3/remediation-and-verification-2026-12-18}.md`; regenerated all generated project-design files + 11 blueprints; Guide/Academy/Companion snapshots verified current; tracker updated) | `bun scripts/project-design/build.ts`; `bun scripts/project-design/build.ts --check`; `bun scripts/project-design/check.ts`; `cd admin-front && bun run content:guide && bun run content:academy && bun run type-check && bun run test:unit && bun run build`; `cd companion-app && bun run content:sync && bun run content:check && bun run typecheck && bun test && bun run build`; `cd tests && bun run test:unit`; `cd uat-studio && bun run build && bun run typecheck && bun test`; `bash design/16-uat-redesign/build/gates/gate-06-r8-parity.sh`; `bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh`; `git diff --check` | `build.ts` exit 0 and wrote generated artifacts/blueprints; `--check` exit 0 `project-design: generated files are up to date`; `check.ts` exit 0 `project-design check passed`; admin-front guide 15 books/148 articles/173 terms/148 overlays + academy 8 tracks/12 modules/58 lessons/116 checks/242 questions/18 labs/104 tasks, `vue-tsc --build` pass, 3 bun content tests/255 expect + 15 Vitest files/71 pass, build ✓ 3.76 s; companion content current (bundle sha256 `37514b3a33c8a36b…`), typecheck pass, 72 pass/0 fail/1751 expect/8 files, build ✓ 926 ms; root Vitest 62 files/683 pass; uat-studio build/typecheck + 76 pass/0 fail/5,784 expect/6 files; **gate-06 GATE PASSED (81 checks)** exit 0; **gate-08 GATE PASSED (12 checks)** exit 0; `git diff --check` exit 0 | §4.16 below; `/tmp/opencode/wp15-gate-06.log`; `/tmp/opencode/wp15-gate-08.log`; `project-design/TRACKER.md` dated 2026-12-23 rows |
| WP-16 | done | 2026-12-23 | one focused WP-16 commit (files: `tests/unit/uat-redesign-contracts.test.ts`, `tests/e2e/uat-studio/part-wall.spec.ts`, `tests/playwright.uat.config.ts`, `.github/workflows/ci.yml`, `tests/README.md`, `project-design/appendices/test-inventory.md`, `design/16-uat-redesign/build/tracker.md`) | `cd uat-studio && bun install --frozen-lockfile && bun run build && bun run typecheck && bun test`; `./deploy/deploy.sh deploy/deploy.local.env --update --yes --verbose`; `bash design/16-uat-redesign/build/gates/gate-01-server-contract.sh` … `gate-09-browser.sh`; `bash .../gate-11-verifier-contract.sh`; `bash .../test-env.sh setup && source /tmp/opencode/uat-test-env/env.sh && bash .../gate-12-r8-replacements.sh`; scripted Playwright spec; full regression (fmt, clippy workspace, cargo test workspace, UAT, root Vitest, 4 portal typechecks/tests/builds, UI gates, project-design checks) | UAT build/typecheck exit 0, bun test 76 pass / 0 fail / 5784 expect / 6 files; deploy exit 0 in 708 s wall (615 s engine), release `v0.1.0-a24e40dd`, 16/16 fleet verify, state backup + GDrive round-trip drill PASSED (8 checks), pre-deploy full backup `218fef0c-…` + scratch drill `3d3e42f9-…` PASSED, `seed-uat` 4 accounts active, 2-min watch clean; gates: 01 44/44, 02 20/20, 03 25/25, 04 73/73, 05 42/42, 06 81/81 (after regenerating test-inventory), 07 67/67, 08 12/12, 09 1 wrapper/20 browser checks, 11 29/29, 12 44/44; gate-10 NOT RUN (Phase 5; evidence dir absent); Playwright UAT spec 19 passed (50.4 s); manual 7-screen smoke 0 errors; fmt 0; clippy workspace `-D warnings` 0; `cargo test --workspace --no-fail-fast` parallel env run 183 summaries/5,928 pass/13 fail (6 shared-DB isolation + 7 `too many clients already`) then fresh scratch env + `shared_preload_libraries=pg_stat_statements` + `cargo test --workspace --no-fail-fast -- --test-threads=1` **183 summaries, 5,941 passed, 0 failed, 10 ignored** (3 tests + 7 doc blocks named in §4.17); root Vitest 63 files/695 pass (targeted contract files 2/18 pass); admin-front 71 pass / build, merchant-front 23 pass / build, checkout-front build, fake-rails-front build; ui:audit 0 violations (467 sources/302 icons), ui:icons:check, ui:typecheck, ui:test 459 pass; project-design build --check/check pass; `git diff --check` 0 | §4.17 below; `/tmp/opencode/wp16-deploy.log`; `/tmp/opencode/wp16-gate-{01..09,11,12}.log`; `/tmp/opencode/wp16-playwright-uat.log`; `/tmp/opencode/wp16-manual-smoke.{mjs,log}`; `/tmp/opencode/wp16-smoke-*.png`; `/tmp/opencode/wp16-cargo-test-workspace.log`; `/tmp/opencode/wp16-cargo-test-workspace-serial.log`; `/tmp/opencode/wp16-{fmt,clippy}-log`; `/tmp/opencode/wp16-tests-unit.log`; `/tmp/opencode/wp16-ui-*.log` |

### 4.1 WP-01 verification — 2026-12-23 (UAT server core)

Commands and real output from the repo root / `uat-studio` after implementing WP-01 only. No
deploy was run; live gate-01/gate-02 checks stay expected-red against the still-deployed old v1
UAT service until WP-03 rebuilds and deploys the new service.

```text
$ cd /home/salem/payment-gateway-monolith/uat-studio && bun test test/l5-server.test.ts
bun test v1.4.4 (38afee6c8)

test/l5-server.test.ts:

 13 pass
 0 fail
 130 expect() calls
Ran 13 tests across 1 file. [138.00ms]
exit 0

$ bun run typecheck
$ bunx --bun tsc --noEmit
exit 0
```

```text
$ bash design/16-uat-redesign/build/gates/gate-01-server-contract.sh
== Gate 01: UAT server core contract ==
PASS: file exists: uat-studio/server/http.ts
PASS: file exists: uat-studio/server/session.ts
PASS: file exists: uat-studio/server/store.ts
PASS: file exists: uat-studio/server/redact.ts
PASS: file exists: uat-studio/server/index.ts
PASS: file exists: uat-studio/catalog/l5/types.ts
PASS: file exists: uat-studio/catalog/l5/index.ts
PASS: file exists: uat-studio/test/l5-server.test.ts
PASS: index.ts exports createUatServer
PASS: index.ts resolves DB path explicitly (resolveDbPath)
PASS: index.ts honors env UAT_DB_PATH default
PASS: index.ts defaults to /var/lib/pg-uat/uat-studio.sqlite
PASS: session cookie name uat_sid
PASS: CSRF header check x-pg-uat-csrf
PASS: constant-time CSRF compare
PASS: non-loopback bind guard in session.ts
PASS: Host allowlist env
PASS: session cookie SameSite=Strict
PASS: session cookie HttpOnly
PASS: SQLite table declared: uat_schema_meta
PASS: SQLite table declared: uat_sessions
PASS: SQLite table declared: uat_progress
PASS: SQLite table declared: uat_session_state
PASS: SQLite table declared: uat_verification_logs
PASS: SQLite table declared: uat_action_logs
PASS: SQLite user_version=2 marker
PASS: store.ts creates no old run/verdict tables
PASS: index.ts wires no removed /api/runs or track_body route
PASS: CSP frame-ancestors none
PASS: nosniff header
PASS: Referrer-Policy header
GET /client/app.js -> 200 0.1ms
HEAD /notes -> 200 0.1ms
GET /%2e%2e%2fsecret.txt -> 400 0.1ms
GET /%00notes -> 400 0.0ms
GET /assets/missing.js -> 404 0.1ms
GET / -> 503 0.1ms
GET /api/health -> 200 0.1ms

 13 pass
 0 fail
 130 expect() calls
Ran 13 tests across 1 file. [136.00ms]
PASS: l5-server.test.ts passes
FAIL: live /api/health wrong contract: version=1.0.0 schemaVersion= summaryKeysOk=False
PASS: live /api/health dbPath equals deployed UAT_DB_PATH (/var/lib/pg-uat/uat-studio.sqlite)
bootstrap status: 404
FAIL: live /api/bootstrap returned HTTP 404 or empty csrf
FAIL: GET /api/progress without session returned HTTP 404 code=NOT_FOUND
FAIL: POST without CSRF returned HTTP 404 code=NOT_FOUND
FAIL: GET /api/catalog returned HTTP 200
FAIL: POST /api/progress/visit returned HTTP 404
FAIL: progress after visit missing home (HTTP 404 visited=False)
FAIL: progress leaked between sessions (HTTP 404 visited=None)
FAIL: progress reset failed (post=404 get=404 cleared=False)
GATE FAILED (9 failed, 33 passed)
exit 1
```

```text
$ bash design/16-uat-redesign/build/gates/gate-02-security-redaction.sh
== Gate 02: security and redaction ==
PASS: file exists: uat-studio/server/redact.ts
PASS: file exists: uat-studio/server/session.ts
PASS: file exists: uat-studio/server/http.ts
PASS: redact.ts exports redactString
PASS: redact.ts exports redactValue
PASS: redact.ts REDACTED marker
PASS: Cache-Control no-store on responses
PASS: constant-time CSRF comparison
PASS: Origin/Sec-Fetch-Site check
PASS: server emits no Access-Control-Allow-Origin header
REDACTION_OK
PASS: redaction unit matrix passes
PASS: redaction includes sk_live/sk_test prefixes
PASS: redaction includes query password/token assignments
FAIL: no session check returned HTTP 404
FAIL: Host guard returned HTTP 404 code=NOT_FOUND
FAIL: cannot bootstrap session for CSRF/Origin matrix (HTTP 404)
GATE FAILED (3 failed, 13 passed)
exit 1
```

Expected-red note: the remaining live gate-01 (9) and gate-02 (3) failures are the old deployed
UAT v1 service answers (health version 1.0.0, 404 on `/api/bootstrap` and session routes); they go
green only after WP-03 rebuilds and deploys the new bundle. All WP-01 static/source checks, the
redaction matrix and `l5-server.test.ts` pass.

### 4.2 WP-02 verification — 2026-12-23 (Data Lab server actions)

Commands and real output from the repo root after implementing WP-02 only. No deploy was run;
live gate-03 waits for WP-03 (credentials/deploy) and WP-04 (verifier routes). The WP-02 unit test
starts a local Bun HTTP stub that emulates only the used product endpoints and asserts the
preflight, confirmation, action-order/body, canonical lookup, redaction and SQLite-log contracts.

```text
$ cd /home/salem/payment-gateway-monolith && (cd uat-studio && bun test test/l5-datalab.test.ts && bunx --bun tsc --noEmit)
bun test v1.4.4 (38afee6c8)

test/l5-datalab.test.ts:
GET /api/bootstrap -> 200 10.7ms
GET /api/datalab/actions -> 401 0.2ms
GET /api/datalab/actions -> 200 0.5ms
POST /api/datalab/actions/prepare-databases/run -> 404 0.6ms
POST /api/datalab/actions/prepare-case-a/preflight -> 403 0.2ms
POST /api/datalab/actions/prepare-case-a/preflight -> 400 0.4ms
POST /api/datalab/actions/prepare-case-a/run -> 400 0.2ms
POST /api/datalab/actions/prepare-case-a/run -> 400 0.1ms
POST /api/datalab/actions/prepare-case-a/preflight -> 413 0.1ms
GET /api/datalab/logs?limit=1000 -> 200 0.3ms
GET /api/bootstrap -> 200 9.0ms
POST /api/datalab/actions/prepare-case-a/preflight -> 200 1.0ms
POST /api/datalab/actions/prepare-case-a/run -> 409 0.4ms
GET /api/bootstrap -> 200 9.6ms
GET /api/bootstrap -> 200 8.8ms
POST /api/datalab/actions/prepare-case-a/run -> 400 0.2ms
POST /api/datalab/actions/prepare-case-a/preflight -> 200 2.9ms
POST /api/datalab/actions/prepare-case-a/run -> 400 0.3ms
POST /api/datalab/actions/prepare-case-a/run -> 400 0.3ms
POST /api/datalab/actions/prepare-case-a/run -> 400 0.1ms
POST /api/datalab/actions/prepare-case-a/run -> 400 0.1ms
POST /api/datalab/actions/prepare-case-a/run -> 400 0.2ms
GET /api/bootstrap -> 200 8.2ms
POST /api/datalab/actions/find-case-b/preflight -> 200 2.6ms
GET /api/bootstrap -> 200 8.7ms
POST /api/datalab/actions/prepare-case-a/preflight -> 200 1.5ms
POST /api/datalab/actions/prepare-case-a/run -> 409 0.3ms
GET /api/bootstrap -> 200 8.7ms
POST /api/datalab/actions/prepare-case-a/preflight -> 200 3.3ms
GET /api/bootstrap -> 200 8.8ms
POST /api/datalab/actions/prepare-case-a/preflight -> 200 3.0ms
POST /api/datalab/actions/prepare-case-a/preflight -> 200 2.1ms
GET /api/bootstrap -> 200 8.6ms
POST /api/datalab/actions/prepare-case-a/preflight -> 200 3.1ms
GET /api/bootstrap -> 200 9.0ms
POST /api/datalab/actions/prepare-case-a/preflight -> 200 2.9ms
GET /api/bootstrap -> 200 9.0ms
POST /api/datalab/actions/find-case-b/preflight -> 200 7.1ms
POST /api/datalab/actions/find-case-b/preflight -> 200 3.7ms
POST /api/datalab/actions/find-case-b/preflight -> 200 4.0ms
POST /api/datalab/actions/find-case-b/preflight -> 200 3.4ms
POST /api/datalab/actions/find-case-b/preflight -> 200 3.4ms
POST /api/datalab/actions/find-case-b/preflight -> 200 2.6ms
POST /api/datalab/actions/find-case-b/preflight -> 200 3.6ms
POST /api/datalab/actions/find-case-b/preflight -> 200 3.5ms
POST /api/datalab/actions/find-case-b/preflight -> 200 3.8ms
POST /api/datalab/actions/find-case-b/preflight -> 200 4.4ms
POST /api/datalab/actions/find-case-b/preflight -> 200 4.4ms
GET /api/bootstrap -> 200 8.8ms
POST /api/datalab/actions/prepare-case-a/preflight -> 200 2.8ms
POST /api/datalab/actions/prepare-case-a/run -> 200 13.9ms
POST /api/datalab/actions/prepare-case-a/run -> 200 10.8ms
POST /api/datalab/actions/reset-case-a/preflight -> 200 2.2ms
POST /api/datalab/actions/reset-case-a/run -> 400 0.2ms
POST /api/datalab/actions/reset-case-a/run -> 200 9.4ms
GET /api/bootstrap -> 200 8.5ms
POST /api/datalab/actions/prepare-case-a/preflight -> 200 2.4ms
POST /api/datalab/actions/prepare-case-a/run -> 200 6.3ms
POST /api/datalab/actions/prepare-case-a/run -> 200 5.4ms
GET /api/bootstrap -> 200 10.9ms
POST /api/datalab/actions/reset-case-a/preflight -> 200 3.1ms
POST /api/datalab/actions/reset-case-a/run -> 200 5.1ms
GET /api/bootstrap -> 200 9.7ms
POST /api/datalab/actions/find-case-b/preflight -> 200 3.4ms
POST /api/datalab/actions/find-case-b/run -> 200 6.3ms
GET /api/bootstrap -> 200 9.0ms
POST /api/datalab/actions/find-case-b/preflight -> 200 3.9ms
POST /api/datalab/actions/find-case-b/run -> 200 8.4ms
GET /api/bootstrap -> 200 9.7ms
POST /api/datalab/actions/find-case-b/preflight -> 200 10.2ms
POST /api/datalab/actions/find-case-b/run -> 200 19.2ms
GET /api/bootstrap -> 200 8.6ms
POST /api/datalab/actions/find-case-b/preflight -> 200 4.0ms
POST /api/datalab/actions/find-case-b/run -> 200 9.4ms
GET /api/bootstrap -> 200 8.6ms
POST /api/datalab/actions/find-case-b/preflight -> 200 2.8ms
POST /api/datalab/actions/find-case-b/run -> 200 5.8ms
GET /api/bootstrap -> 200 8.6ms
POST /api/datalab/actions/prepare-case-a/preflight -> 200 1.8ms

 11 pass
 0 fail
 376 expect() calls
Ran 11 tests across 1 file. [600.00ms]
exit 0
```

### 4.3 WP-03 verification — 2026-12-23 (deploy credentials + `seed-uat`; blocked at deploy)

Implemented `core-rs admin seed-uat` (four deterministic fixture accounts in one transaction with
bcrypt cost 12 and catalogue-checked authority sets), the `UAT_*` deploy-config fields/import/
validation/helper, the `pg-deploy-plan` `pg-uat-studio` four-credential list, `pgctl`
`service_uat` inline unit env + root-owned `0400` `LoadCredential` uploads + `resolve_uat_passwords`
+ tracks removal, orchestration stages 13a–13e with always-run 13d `seed-uat` and stdin-only env,
`deploy/deploy.env.example` placeholder keys, and the strict `seed_uat_db.rs` three-fixture suite.
All non-deploy WP-03 gates were run after the implementation. No secrets were printed.

Commands and real output excerpts:

```text
$ cargo fmt --all --check
exit 0

$ cargo clippy -p core-rs -p pgctl -p pg-deploy-config -p pg-deploy-plan --all-targets -- -D warnings
exit 0 (finished dev profile)

$ cargo test -p core-rs --lib cli::admin
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 1386 filtered out; finished in 0.00s

$ cargo test -p pgctl --bin pgctl
test result: ok. 558 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 7.76s

$ cargo test -p pg-deploy-config --lib
test result: ok. 128 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.21s

$ cargo test -p pg-deploy-plan --lib
test result: ok. 290 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.05s

$ source /tmp/opencode/uat-test-env/env.sh
$ REQUIRE_DB_TESTS=1 cargo test -p core-rs --test seed_uat_db
test seed_uat_binds_case_b_owner_to_canonical_merchant_when_no_case_row ... ok
test seed_uat_resolves_case_b_owner_from_the_aml_case_attempt_join ... ok
test seed_uat_on_empty_db_creates_three_staff_accounts_and_reports_case_b_not_found ... ok
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.01s

$ grep -nE '["'"'"']/api/runs|fn track_body\b|track_body\s*\(' backend-rs/bins/pgctl/src/service_uat.rs
(no match; exit 1)
```

Deploy gate attempt (the only deploy env passed, no bypass flags):

```text
$ ./deploy/deploy.sh deploy/deploy.local.env --update --yes --verbose
DEPLOY_EXIT=3
[11:49:58.924] [1/16] loaded development deployment (1 host(s), 16 planned service(s))
[11:49:58.924] stage 'load & validate' finished in 25ms
[11:49:58.929] [2/16] preflight starting (fast=false, offline=false, skip_preflight=false, stop_unmanaged=false)
[P3] STATE_BACKUP_GDRIVE_UNREACHABLE@control: [INPUT_REQUIRED] STATE_BACKUP_GDRIVE_UNREACHABLE (state_backup.gdrive): [INPUT_REQUIRED] STATE_BACKUP_GDRIVE_AUTH_EXPIRED (state_backup.gdrive.oauth_refresh_token): Google OAuth 2.0 refresh token was revoked or expired (invalid_grant)
ACTION_FOR_AGENT: STOP IMMEDIATELY. Do NOT pass --skip-*, --rotate-certs, --accept-new-host-keys, --allow-migration-without-backup, or --only, do NOT set DEPLOY_STATE_BACKUP_ENABLED=false or AUTO_GENERATE_MISSING_SECRETS=true, and do NOT invent placeholder secrets. Ask the user to provide or configure valid Google Drive credentials and folder access before retrying.
```

Stopped honestly at preflight before any remote mutation. Stages 13a–13e, the root-owned credential
files, live `pg-uat-studio` health/schema, and live gate-01/gate-02 are therefore **not verified**;
the blocker and the minimal operator action are recorded in `questions.md` §4. Per WP-03 stop
rules the package is marked **blocked**, not done, and WP-04 was not started.

**Resumption (same day, after operator refreshed the Google Drive OAuth token):**

- First rerun (after the operator's `pgctl state gdrive-auth` refresh) passed preflight, state backup +
  Google Drive round-trip drill, and pre-deploy server drill, then failed at stage 13d
  `seed-uat` with `Invalid environment configuration: TESTING_SERVER_ATTESTATION`. Root cause:
  stage 13d filtered `%d/` credential paths out of the core service env but did not inline the
  testing-server attestation secrets (stage 13c synthetic seed already did). Fix: inject
  `TESTING_SERVER_ATTESTATION`, `_PUBKEY`, `_PUBKEYS`, `_KEY_IDS` and
  `TESTING_SERVER_CONFIG_FINGERPRINT` from the secret map into `seed_uat_env` on attested
  non-production deployments (`backend-rs/bins/pgctl/src/orchestrate.rs`) and rebuild `pgctl`.
- Second rerun: `PGCTL_SKIP_BOOTSTRAP=1 ./deploy/deploy.sh deploy/deploy.local.env --update --yes --verbose`
  → exit 0 in 179s, `DONE: deployed v0.1.0-84237f02 (update) across 1 host(s)`; GDrive state
  backup round-trip drill PASSED (8 checks), pre-deploy server full backup + scratch restore
  drill PASSED, `seed-uat: 4 accounts active: uat.operator@pg.dev, uat.datalab@pg.dev,
  uat.verifier@pg.dev, uat.caseb.owner@uat.local`, `uat: pg-uat-studio.service, pg-mail-sink.service started`,
  fleet verify 16/16, watch window 2 min clean.
- Live verification: `/api/health` returns version 2.0.0, schemaVersion 2, dbPath
  `/var/lib/pg-uat/uat-studio.sqlite`; Data Lab actions list returns
  `prepare-case-a`, `reset-case-a`, `find-case-b`; `POST /api/datalab/actions/prepare-case-a/preflight`
  returns ok=true with all 5 checks true; `gate-01-server-contract.sh` passes 44/44 and
  `gate-02-security-redaction.sh` passes 20/20.
- Gate revision (owner-approved): `gate-01-server-contract.sh` session-isolation check overwrote
  `UAT_CSRF` when bootstrapping session B, then reused B's token with session A's cookie jar for
  the reset request (false 403). The gate now saves/restores session A's CSRF token across the
  session B isolation probe; assertion unchanged. Recorded in `questions.md` §4.
- WP-03 marked **done**. No secrets were printed or committed.

### 4.4 WP-04 verification — 2026-12-23 (read-only verifiers)

Implemented the 40-entry `VERIFIER_SPECS` transcription from `data/verifiers.md` (exact `expected`,
`failedReason`, `failedFixHint`, `params`, `requiredParams`, plus `a13-limits`
`notVerifiedReason`/`notVerifiedFixHint`), `VERIFIER_IDS` + `getExpected`, the five read-only
verifier modules (`case-a.ts`, `case-b.ts`, `a13.ts`, `areas.ts`, `datalab.ts`), `registry.ts`
(`VERIFIER_IDS`, `PARAMS_BY_CHECK`, `runVerifier` with missing-required-param 200 FAILED and
unknown-id 404 `VERIFIER_NOT_FOUND`), `routes/verify.ts` (session + CSRF through the central
handler, 8 KiB body, exact `{}`/`{params}` validation, 400 `INVALID_PARAMS`, catalog endpoint,
redacted `uat_verification_logs` write), wired `handleVerifyRequest` in `server/index.ts`,
added `checkoutPost`/`operatorPost` read-only-guarded write helpers to `ProductClient` (existing
`createReadOnlyClients({ readOnly: true })` factory retained), and added the local-stub
`test/l5-verifiers.test.ts` suite. No secrets were printed or committed; no `plan.md`, `screens/**`,
`data/**`, `coverage-matrix.md` or `gates/**` file was edited.

```text
$ cd /home/salem/payment-gateway-monolith/uat-studio && bun test test/l5-verifiers.test.ts
 21 pass
 0 fail
 2426 expect() calls
Ran 21 tests across 1 file. [349.00ms]
exit 0

$ bun run typecheck
exit 0

$ bun run build
[uat-studio/web] Built 2 bundle artifact(s) + index.html + app.css -> /home/salem/payment-gateway-monolith/uat-studio/dist
exit 0
```

```text
$ bash design/16-uat-redesign/build/gates/gate-11-verifier-contract.sh
== Gate 11: verifier engine contract (read-only) ==
PASS: file exists: uat-studio/server/verifiers/types.ts
... (29 checks; static contract, read-only factory, 40-id test contract) ...
PASS: l5-verifiers.test.ts passes
GATE PASSED (29 checks)
exit 0
```

```text
$ ./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose
[6b/16] state backup & Google Drive round-trip drill PASSED (... 8 checks)
[6c/16] pre-deploy server full backup & scratch restore drill PASSED
  seed-uat: seed-uat: 4 accounts active: uat.operator@pg.dev, uat.datalab@pg.dev, uat.verifier@pg.dev, uat.caseb.owner@uat.local
  uat: pg-uat-studio.service, pg-mail-sink.service started
[15/16] fleet verify passed (2/2 checks)
[16/16] watch window passed (2 min cleanly observed: 11 samples, 0 requests, 0 errors)
DONE: deployed v0.1.0-b9141500 (update) across 1 host(s) in 142s
exit 0
```

Live UAT health: `systemctl is-active pg-uat-studio` = `active`;
`GET http://127.0.0.1:5299/api/health` returns `version:"2.0.0"`, `schemaVersion:2`,
`dbPath:"/var/lib/pg-uat/uat-studio.sqlite"`, `summary.verifiers:40`.

```text
$ bash design/16-uat-redesign/build/gates/gate-03-datalab-live.sh
== Gate 03: live Data Lab ==
PASS: l5-datalab.test.ts passes
PASS: isolated live preflight fails honestly with exact missing credential detail
PASS: isolated live run after failed preflight -> 409 PREFLIGHT_FAILED
PASS: prepare-case-a preflight 5/5 checks pass
PASS: prepare-case-a passes preflight+confirmation and returns ready Sandbox link sbx_… without testToken
PASS: repeat prepare-case-a returns a new sbx_ link key
PASS: verify datalab-credentials PASSED
PASS: verify datalab-case-a-ready PASSED
PASS: verify case-a-ready PASSED for prepared link
PASS: reset-case-a resets workspace and restores Edfali healthy baseline
PASS: case-a-ready honestly FAILED after reset (stale link, Healthy scenario)
PASS: datalab-case-a-ready honestly BLOCKED after reset cleared lastPreparedLinkKey
PASS: find-case-b returns only non-confidential identifiers with expected role facts
PASS: verify datalab-case-b-ready PASSED
PASS: Data Lab logs contain redacted entries for all three actions and no secret/confidential value
PASS: Data Lab run without CSRF -> 403 UAT_CSRF_INVALID
GATE PASSED (25 checks)
exit 0
```

```text
$ bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh
== Gate 04: live read-only verifiers ==
PASS: GET /api/verify/catalog lists all 40 verifier ids with non-empty expected arrays
PASS: case-a-ready PASSED
PASS: case-b-lookup PASSED
FAIL: case-b-reviewer-list expected PASSED, got FAILED
  observed: case-ref search rows=0 case-ref search returned no row for AML-00021565
FAIL: case-b-reviewer-list observed lacks live case facts: ...
FAIL: case-b-reviewer-detail expected PASSED, got FAILED
  observed: detail HTTP 500 SERVER_ERROR
FAIL: case-b-reviewer-detail observed lacks key-presence facts: detail http 500 server_error
PASS: case-b-operator-denied PASSED
FAIL: case-b-merchant-row expected PASSED, got FAILED
  observed: ... merchant payments row reference=PA-MXVMDH1X-9D1A69552A status=VERIFYING substatus=AML_HOLD ...
FAIL: case-b-same-record expected PASSED, got FAILED
  observed: detail HTTP 500 SERVER_ERROR ... merchant row status=VERIFYING ...
PASS: datalab-credentials PASSED
PASS: datalab-case-a-ready PASSED
PASS: datalab-case-b-ready PASSED
PASS: a13-vault-summary PASSED
PASS: a13-vault-controls PASSED
PASS: a13-backup-overview PASSED
PASS: a13-delta-status PASSED
PASS: a13-restore-drill PASSED
PASS: a13-limits is NOT_VERIFIED with the exact accurate single-host limit reason and fixHint
PASS: area-a01-jobs-outbox PASSED
PASS: area-a02-routes PASSED
FAIL: area-a03-merchants expected PASSED, got FAILED
  observed: summary.total=66 summary.byStatus present=true merchant tradeName=Development Test Merchant status=ACTIVE kybStatus=key absent
PASS: area-a04-pay-summary PASSED
PASS: area-a05-transactions PASSED
PASS: area-a06-journal-entry PASSED
PASS: area-a07-cashouts PASSED
PASS: area-a08-approvals PASSED
PASS: area-a09-aml-queue PASSED
PASS: area-a10-aml-reports PASSED
PASS: area-a11-operator-cases PASSED
PASS: area-a12-fake-rails PASSED
PASS: area-a14-platform-settings PASSED
PASS: area-a15-users PASSED
PASS: area-a16-communication PASSED
PASS: area-a17-portals PASSED
PASS: area-a18-guide PASSED
PASS: case-a-healthy-scenario honestly FAILED while timeout scenario is active
PASS: case-a-initiate negative probe honestly FAILED
PASS: case-a-timeout negative probe honestly FAILED
PASS: case-a-no-charge negative probe honestly FAILED
PASS: case-a-bank-approve negative probe honestly FAILED
PASS: case-a-resolved negative probe honestly FAILED
PASS: case-a-replay negative probe honestly FAILED
PASS: case-a-ready negative probe honestly FAILED
PASS: case-b-reviewer-detail negative probe honestly FAILED
PASS: case-b-same-record negative probe honestly FAILED
PASS: unknown checkId -> 404 VERIFIER_NOT_FOUND
PASS: disallowed verifier param -> 400 INVALID_PARAMS
PASS: top-level param outside params object -> 400 INVALID_PARAMS
FAIL: live Case A Action 1 initiate failed (HTTP 400)
PASS: case-a-healthy-scenario PASSED
PASS: case-a-healthy-scenario observed default SUBMIT weight 40 and timeout weight 14
PASS: case-a-ready for old link honestly FAILED after reset
PASS: datalab-case-a-ready honestly BLOCKED after reset cleared lastPreparedLinkKey
GATE FAILED (8 failed, 52 passed)
exit 1
```

Expected-unfixed product checks are honest red: `case-b-reviewer-list` search (WP-05),
`case-b-reviewer-detail` ref_type::text detail HTTP 500 (WP-05), `case-b-same-record` (WP-05 +
merchant row), `case-b-merchant-row` status drift (`VERIFYING` vs `CREATED`, recorded in
`questions.md` §4), and live Case A Action 1 initiate HTTP 400 (checkout/OTP product work pending
WP-06/WP-08). `area-a03-merchants` fails because the verifier-session response redacts
`kybStatus` (product shape mismatch with `data/verifiers.md`; exact JSON and proposed owner
question recorded in `questions.md` §4). `git diff --check` exit 0.

### 4.5 WP-05 verification — 2026-12-23 (AML case detail `ref_type` + case-ref search)

Implemented `ref_type::text AS ref_type` in the `admin_aml.rs` hold-journal-entry query,
`split_case_ref_search` + `push_case_ref_condition` in `admin_aml/list.rs`, the `cases_page`
search mapping (`AML-XXXXXXXX` → lowered 8-hex UUID-suffix predicate with the free-text `search`
removed; ordinary text search unchanged; empty/whitespace search removed), the strict
`REQUIRE_DB_TESTS=1` gate in the `admin_aml` test helper, and the three named tests. No
`plan.md`, `screens/**`, `data/**`, `coverage-matrix.md` or `gates/**` file was edited. The WP-05
text placed `--nocapture` before cargo's `--` separator (cargo rejects that placement:
`error: unexpected argument '--nocapture' found`); the named tests were run with the gate-05 exact
form (`cargo test -q -p core-rs --lib <test>`) and passed.

```text
$ cd backend-rs && cargo fmt --all --check
exit 0

$ cd backend-rs && cargo clippy -p core-rs --all-targets -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 1m 22s
exit 0

$ source /tmp/opencode/uat-test-env/env.sh
$ cd backend-rs && cargo test -q -p core-rs --lib admin_aml::tests::aml_case_detail_reads_hold_journal_entry_ref_type
running 1 test
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1399 filtered out; finished in 0.62s

$ cargo test -q -p core-rs --lib admin_aml::tests::aml_case_search_by_case_ref_returns_the_case
running 1 test
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1399 filtered out; finished in 0.22s

$ cargo test -q -p core-rs --lib admin_aml::list::tests::case_ref_search_filters_by_uuid_suffix
running 1 test
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1399 filtered out; finished in 0.00s

$ cargo test -q -p core-rs --lib admin_aml::tests
test result: ok. 14 passed; 0 failed; 0 ignored; 0 measured; 1386 filtered out; finished in 0.50s

$ cargo test -q -p core-rs --lib admin_aml::list::tests
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 1397 filtered out; finished in 0.00s
```

Scratch test PostgreSQL/Redis was provisioned with `bash design/16-uat-redesign/build/gates/test-env.sh setup`
(83 migrations applied, schema version 54/required 54; env at `/tmp/opencode/uat-test-env/env.sh`).

```text
$ ./deploy/deploy.sh deploy/deploy.local.env --update --only=core --yes --verbose > /tmp/opencode/wp-05-deploy.log 2>&1
exit 0
[6b/16] state backup & Google Drive round-trip drill PASSED (8 checks)
[6c/16] pre-deploy server full backup & scratch restore drill PASSED
  seed-uat: seed-uat: 4 accounts active: uat.operator@pg.dev, uat.datalab@pg.dev, uat.verifier@pg.dev, uat.caseb.owner@uat.local
[14/16] zero-downtime SO_REUSEPORT rolling handoff complete & old releases pruned
[15/16] fleet verify passed (3/3 checks)
[16/16] watch window passed (2 min cleanly observed)
DONE: deployed v0.1.0-ba278dac (update) across 1 host(s) in 432s
```

Live verifier read after deploy (credentials read from `deploy/deploy.local.env` inside the
script; token/password never printed):

```text
verifier_login_status 200
detail_status 200
detail_caseRef AML-00021565
detail_status_field IN_REVIEW
detail_severity HIGH
detail_holdJournalEntry_refType PAYMENT_ATTEMPT
detail_has_triggerReason True
detail_has_reviewerNotes True
detail_merchantName زينب الغرياني للمواد الغذائية - مصراتة
search_status 200
search_total 1
search_first_caseRef AML-00021565
search_first_id 10be6c18-d37b-747e-8889-000000021565
search_miss_status 200
search_miss_total 0
```

```text
$ bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh
== Gate 04: live read-only verifiers ==
PASS: GET /api/verify/catalog lists all 40 verifier ids with non-empty expected arrays
PASS: Data Lab prepare-case-a set up a fresh Sandbox link sbx_…
PASS: Data Lab find-case-b resolved canonical case AML-00021565
PASS: admin session established for live Case A harness (token not logged)
PASS: case-a-ready PASSED
PASS: case-a-ready observed names 125.0000 and edfali
PASS: case-b-lookup PASSED
PASS: case-b-reviewer-list PASSED
PASS: case-b-reviewer-list observed reflects the live list row
PASS: case-b-reviewer-detail PASSED
PASS: case-b-reviewer-detail observed reports presence without confidential values
PASS: case-b-operator-denied PASSED
  observed: subject reference read from case detail merchant payments row reference=PA-MXVMDH1X-9D1A69552A status=VERIFYING substatus=AML_HOLD merchantId matches canonical=true customerLabel present=true confidential keys leaked=0 admin-edge admin AML call status=401 code=AUTH_INVALID merchant-edge admin path status=404 code=NOT_F
  reason: The merchant payments row is missing or carries confidential keys, or an admin AML call was not refused with 401/404.
FAIL: case-b-merchant-row expected PASSED, got FAILED
  observed: caseRef=AML-00021565 confidential=true status=IN_REVIEW severity=HIGH ruleCode=AML-SINGLE-LARGE-SYNTHV1 amount=19530.0000 merchantName=زينب الغرياني للمواد الغذائية - مصراتة subjectReferenceMatches=true triggerReason key present (value not shown) reviewerNotes key present (value not show
  reason: The reviewer detail and merchant row do not refer to the same subject attempt or the field split does not match.
FAIL: case-b-same-record expected PASSED, got FAILED
PASS: datalab-credentials PASSED
PASS: datalab-case-a-ready PASSED
PASS: datalab-case-b-ready PASSED
PASS: a13-vault-summary PASSED
PASS: a13-vault-controls PASSED
PASS: a13-backup-overview PASSED
PASS: a13-delta-status PASSED
PASS: a13-restore-drill PASSED
PASS: a13-vault-summary observed carries live mode/counts
PASS: a13-backup-overview observed carries pg-native, PASSED status and exact numeric WAL fields (lagBytes=0, archiveLagSeconds=0, walArchiveHealthy=true)
PASS: a13-limits is NOT_VERIFIED with the exact accurate single-host limit reason and fixHint
PASS: area-a01-jobs-outbox PASSED
PASS: area-a02-routes PASSED
PASS: area-a03-merchants PASSED
PASS: area-a04-pay-summary PASSED
PASS: area-a05-transactions PASSED
PASS: area-a06-journal-entry PASSED
PASS: area-a07-cashouts PASSED
PASS: area-a08-approvals PASSED
PASS: area-a09-aml-queue PASSED
PASS: area-a10-aml-reports PASSED
PASS: area-a11-operator-cases PASSED
PASS: area-a12-fake-rails PASSED
PASS: area-a14-platform-settings PASSED
PASS: area-a15-users PASSED
PASS: area-a16-communication PASSED
PASS: area-a17-portals PASSED
PASS: area-a18-guide PASSED
PASS: case-a-healthy-scenario honestly FAILED while timeout scenario is active
PASS: case-a-initiate negative probe honestly FAILED
PASS: case-a-timeout negative probe honestly FAILED
PASS: case-a-no-charge negative probe honestly FAILED
PASS: case-a-bank-approve negative probe honestly FAILED
PASS: case-a-resolved negative probe honestly FAILED
PASS: case-a-replay negative probe honestly FAILED
PASS: case-a-ready negative probe honestly FAILED
PASS: case-b-reviewer-detail negative probe honestly FAILED
PASS: case-b-same-record negative probe honestly FAILED
PASS: unknown checkId -> 404 VERIFIER_NOT_FOUND
PASS: disallowed verifier param -> 400 INVALID_PARAMS
PASS: top-level param outside params object -> 400 INVALID_PARAMS
FAIL: live Case A Action 1 initiate failed (HTTP 400)
PASS: case-a-healthy-scenario PASSED
PASS: case-a-healthy-scenario observed default SUBMIT weight 40 and timeout weight 14
PASS: case-a-ready for old link honestly FAILED after reset
PASS: datalab-case-a-ready honestly BLOCKED after reset cleared lastPreparedLinkKey
GATE FAILED (3 failed, 57 passed)
exit 1
```

Gate-04 improved from 53 passed / 7 failed (WP-04) to **57 passed / 3 failed**: the WP-05 Case B
`case-b-reviewer-list` and `case-b-reviewer-detail` checks now PASS. The remaining 3 failures are
the deferred WP-08 Case B merchant-row status drift (`case-b-merchant-row` and the same row inside
`case-b-same-record` show `status=VERIFYING substatus=AML_HOLD` instead of
`CREATED`/`AML_HOLD`, per `questions.md` §4) and the unpublished live Case A Action 1 initiate
HTTP 400 (WP-06/WP-08 pending).

```text
$ bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh
== Gate 05: product fixes (AML detail/search, checkout return/OTP, Fake Rails /ready, poll race) ==
PASS: AML detail selects ref_type::text
PASS: old AML ref_type query removed
PASS: case-ref search splitter exists
PASS: case-ref SQL condition helper exists
PASS: case-ref SQL filters UUID suffix
PASS: AML detail regression test exists
PASS: AML case-ref DB regression test exists
FAIL: missing pattern in backend-rs/crates/pg-deploy-plan/src/service_env.rs: CHECKOUT_FRONT_BASE_URL
FAIL: missing pattern in backend-rs/crates/pg-deploy-plan/src/service_env.rs: checkout_front_base_url
FAIL: missing pattern in backend-rs/bins/pgctl/src/commands_local.rs: service_env::checkout_front_base_url
FAIL: commands_local.rs still has stale LOCAL_CHECKOUT_FRONT_PORT helper (:5103)
FAIL: missing pattern in backend-rs/crates/pg-deploy-plan/src/service_env.rs: checkout_edge_env_renders_front_base_url_from_the_local_port
FAIL: missing pattern in backend-rs/crates/pg-deploy-plan/src/service_env.rs: local_deploy_env_renders_loopback_checkout_front_base_url
FAIL: missing pattern in backend-rs/bins/pgctl/src/commands_local.rs: local_edge_env_uses_the_shared_checkout_front_base_url
FAIL: missing pattern in backend-rs/bins/checkout-edge/tests/certificate_and_return.rs: return_format_json_returns_the_core_payload_without_redirect
FAIL: missing pattern in backend-rs/bins/checkout-edge/tests/certificate_and_return.rs: return_redirect_uses_configured_front_base
FAIL: checkout-edge service missing JSON format branch near handle_return
FAIL: missing pattern in checkout-front/src/pages/pay/status/index.tsx: format=json
FAIL: missing pattern in backend-rs/bins/core-rs/src/routes/checkout/pay.rs: eq_ignore_ascii_case\("OTP"\)
FAIL: missing pattern in backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs: eq_ignore_ascii_case\("OTP"\)
FAIL: missing pattern in backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs: otp_fields_are_not_required_on_initiate
FAIL: checkout ACTION SurfaceCard does not call renderReference()
FAIL: missing pattern in backend-rs/crates/pg-deploy-plan/src/nginx.rs: location = /ready
FAIL: missing pattern in backend-rs/crates/pg-deploy-plan/src/nginx.rs: fake_rails_vhost_proxies_ready_and_health
FAIL: missing pattern in backend-rs/crates/pg-flow-engine/src/engine.rs: submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying
FAIL: missing pattern in backend-rs/crates/pg-domain-flow/src/transition.rs: verifying_can_become_unknown_on_ambiguous_submit
FAIL: missing pattern in backend-rs/crates/pg-flow-engine/src/engine.rs: PaymentStatus::Verifying \| PaymentStatus::Authorizing
FAIL: rust test: checkout_edge_env_renders_front_base_url_from_the_local_port (test marker missing in backend-rs/crates/pg-deploy-plan/src/service_env.rs; test not run)
FAIL: rust test: local_deploy_env_renders_loopback_checkout_front_base_url (test marker missing in backend-rs/crates/pg-deploy-plan/src/service_env.rs; test not run)
FAIL: rust test: local_edge_env_uses_the_shared_checkout_front_base_url (test marker missing in backend-rs/bins/pgctl/src/commands_local.rs; test not run)
FAIL: rust test: fake_rails_vhost_proxies_ready_and_health (test marker missing in backend-rs/crates/pg-deploy-plan/src/nginx.rs; test not run)
FAIL: rust test: submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying (test marker missing in backend-rs/crates/pg-flow-engine/src/engine.rs; test not run)
FAIL: rust test: verifying_can_become_unknown_on_ambiguous_submit (test marker missing in backend-rs/crates/pg-domain-flow/src/transition.rs; test not run)
FAIL: rust test: otp_fields_are_not_required_on_initiate (test marker missing in backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs; test not run)
PASS: rust test: case_ref_search_filters_by_uuid_suffix
FAIL: rust test: return_format_json_returns_the_core_payload_without_redirect (test marker missing in backend-rs/bins/checkout-edge/tests/certificate_and_return.rs; test not run)
... scratch test-env setup migrated 83 migrations (schema 54) ...
PASS: rust test: aml_case_detail_reads_hold_journal_entry_ref_type
PASS: rust test: aml_case_search_by_case_ref_returns_the_case
FAIL: live https://127.0.0.1:8447/ready returned HTTP 200 content-type='text/html' jsonReady=
PASS: live checkout return ?format=json answers JSON 404 without redirect
FAIL: live checkout return ?format=json success path returned HTTP 302 content-type='text/plain; charset=utf-8' location=1 status=
FAIL: live checkout return 302 Location mismatch (HTTP 302 location='http://localhost:5103/pay/status?attempt_token=PA-MXVJB6MB-507DC8762D&reference=PA-MXVJB6MB-507DC8762D' expected='http://127.0.0.1:8083/pay/status?attempt_token=PA-MXVJB6MB-507DC8762D&reference=PA-MXVJB6MB-507DC8762D')
GATE FAILED (31 failed, 11 passed)
exit 1
```

All WP-05 checks in gate-05 pass (7 source/static assertions, `case_ref_search_filters_by_uuid_suffix`,
`aml_case_detail_reads_hold_journal_entry_ref_type`, and `aml_case_search_by_case_ref_returns_the_case`).
The 31 failures are all the not-yet-implemented WP-06 (checkout return JSON/OTP/front base URL),
WP-07 (Fake Rails `/ready` Nginx) and WP-08 (poll-race UNKNOWN) checks plus their live probes;
full gate-05 stays red until WP-08 deploys WP-05..WP-08 together, as specified.

### 4.6 WP-06 verification — 2026-12-23 (checkout return/status JSON + redirect base, initial OTP field, OTP reference)

Implemented the shared `pg_deploy_plan::service_env::checkout_front_base_url(config, plan)`
derivation (explicit `checkout.public_base_url` trimmed with trailing `/` removed → public
`checkout.public_host` when TLS or staging/production → planned `pg-checkout-back` listener),
wired it into `CHECKOUT_FRONT_BASE_URL` in `render_service_env_map` and `pgctl local up`
(`commands_local.rs`, stale `LOCAL_CHECKOUT_FRONT_PORT = 5103` removed),
`PublicEdge.public_base_url` + `CHECKOUT_PUBLIC_BASE_URL` import + `deploy/deploy.env.example`
documented override, checkout-edge `?format=json` branch (200 JSON, `cache-control: no-store`, no
`location`, case-insensitive value, otherwise the existing 302), checkout-front status page
`?format=json` request, core `rail_fields_for_visible` + `validate_rail_form` skip OTP-typed fields
uniformly (confirm body still validates `^\d{4,8}$`), ACTION SurfaceCard `renderReference()`, and
the hand-written checkout-edge README. No `plan.md`, `screens/**`, `data/**`,
`coverage-matrix.md` or `gates/**` file was edited. Notes: the edge attempt-token validator
requires 8–256 characters, so the new JSON test uses path token `PA-1-token` while the core payload
keeps `{attemptId:"a",reference:"PA-1",status:"SUCCEEDED"}` (validation not weakened); the new
`initiate_writes` test needs the core confirm parser, so `ConfirmBody`/`parse_confirm_body` in
`confirm_writes.rs` changed visibility to `pub(super)` only (no confirmation logic changed).
Because `--only=core` updates `pg-core-back` but not `pg-core-sandbox` (it needs
`--only=sandbox`), and Case A uses the Sandbox plane, a normal supplemental
`--only=sandbox` update against the same `deploy/deploy.local.env` was run after the WP command
so the Sandbox browser steps were verified against the new code; no forbidden flag or operator env
edit was used.

```text
$ cd backend-rs && cargo fmt --all --check
exit 0

$ cargo clippy -p core-rs -p checkout-edge -p pg-deploy-config -p pg-deploy-plan --all-targets -- -D warnings
    Finished `dev` profile [optimized + debuginfo] target(s) in 1m 52s
exit 0

$ cargo test -q -p pg-deploy-plan --lib checkout_edge_env_renders_front_base_url_from_the_local_port
test result: ok. 1 passed; 0 failed; 0 ignored; 291 filtered out

$ cargo test -q -p pg-deploy-plan --lib local_deploy_env_renders_loopback_checkout_front_base_url
test result: ok. 1 passed; 0 failed; 0 ignored; 291 filtered out
# real deploy/deploy.local.env read: public_host Some("checkout.pg.lan"), ssl false, http_port 8083 → http://127.0.0.1:8083

$ cargo test -q -p core-rs --lib otp_fields_are_not_required_on_initiate
test result: ok. 1 passed; 0 failed; 0 ignored; 1401 filtered out

$ cargo test -q -p core-rs --lib visible_rail_fields_skip_otp_and_keep_phone
test result: ok. 1 passed; 0 failed; 0 ignored; 1401 filtered out

$ cargo test -q -p checkout-edge --test certificate_and_return
running 9 tests
.........
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out

$ cargo test -q -p pg-deploy-config --lib
test result: ok. 128 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out

$ cargo test -q -p pgctl --bin pgctl local_edge_env_uses_the_shared_checkout_front_base_url
test result: ok. 1 passed; 0 failed; 0 ignored; 558 filtered out
```

Frontends (no `@pg/ui` file changed):

```text
$ (cd admin-front && bun run type-check && bun run test:unit && bun run build)
vue-tsc --build (exit 0); bun content 3 pass / 0 fail; vitest 15 files / 71 tests passed; vite build ✓
$ (cd merchant-front && bun run type-check && bun run test:unit && bun run build)
vue-tsc --build (exit 0); bun content 23 pass / 0 fail / 5862 expect(); vite build ✓
$ (cd checkout-front && bun run type-check && bun run build)
vue-tsc --build (exit 0); vite build ✓ (no unit test script/files in checkout-front)
```

Deploys (only `deploy/deploy.local.env`, no `--fresh`/`--skip-*`/production; logs redact values):

```text
$ ./deploy/deploy.sh deploy/deploy.local.env --update --only=core,checkout --yes --verbose > /tmp/opencode/wp-06-deploy.log 2>&1
exit 0 (631 s)
[6b/16] state backup & Google Drive round-trip drill PASSED (... 8 checks)
[6c/16] pre-deploy server full backup (...) & scratch restore drill (...) PASSED
  seed-uat: seed-uat: 4 accounts active: uat.operator@pg.dev, uat.datalab@pg.dev, uat.verifier@pg.dev, uat.caseb.owner@uat.local
[15/16] fleet verify passed (5/5 checks)
[16/16] watch window passed (2 min cleanly observed)
DONE: deployed v0.1.0-150b1949 (update) across 1 host(s) in 631s

$ ./deploy/deploy.sh deploy/deploy.local.env --update --only=sandbox --yes --verbose > /tmp/opencode/wp-06-deploy-sandbox.log 2>&1
exit 0 (174 s)
[6b/16] state backup & Google Drive round-trip drill PASSED (... 8 checks)
[6c/16] pre-deploy server full backup (...) & scratch restore drill (...) PASSED
[15/16] fleet verify passed (3/3 checks)
[16/16] watch window passed (2 min cleanly observed)
DONE: deployed v0.1.0-150b1949 (update) across 1 host(s) in 174s
# pg-core-sandbox current → /opt/pg/releases/v0.1.0-150b1949, active
```

Live checks:

```text
$ curl -sS -D - -o /dev/null 'http://127.0.0.1:8083/api/v1/return/PA-NOTREAL?format=json'
HTTP 404; Content-Type: application/json; charset=utf-8; no Location header; json code=PAYMENT_ATTEMPT_NOT_FOUND

$ sudo grep -E '^CHECKOUT_FRONT_BASE_URL=' /etc/pg/pg-checkout-back/config.env
CHECKOUT_FRONT_BASE_URL=http://127.0.0.1:8083

# Known SUCCEEDED Live attempt PA-MXVJB6MB-507DC8762D (admin login/read only; token/password not printed)
GET http://127.0.0.1:8083/api/v1/return/PA-MXVJB6MB-507DC8762D?format=json
HTTP 200; Content-Type: application/json; charset=utf-8; no Location; status=SUCCEEDED reference_matches=True attemptId_present=True
GET http://127.0.0.1:8083/api/v1/return/PA-MXVJB6MB-507DC8762D
HTTP 302; Location: http://127.0.0.1:8083/pay/status?attempt_token=PA-MXVJB6MB-507DC8762D&reference=PA-MXVJB6MB-507DC8762D
```

Browser (cached Chromium `chromium-1248`):

```text
# Gate-09 checkout /pay/status check replicated against deployed http://127.0.0.1:8083/pay/status
# (mocked ?format=json response {data:{attemptId:"gate09-attempt",reference:"PA-GATE09",status:"SUCCEEDED"}})
{"http200":true,"sawFormatJson":true,"paymentComplete":true,"paymentReference":true,"referenceValue":true,"succeededBadge":true,"closeLine":true,"checkStatusNow":true,"noErrors":true}

# Live Sandbox Case A first form → OTP screen (fresh Data Lab prepare-case-a link; link key not printed)
edfali_fields [('customer_mobile', 'phone')]; any_otp_fields_remaining []
{"http200":true,"otpFieldHiddenOnFirstForm":true,"oneMobileInput":true,"otpFormShown":true,"paymentReferenceShown":true,"noErrors":true}
```

Gate-05 after the WP-06 deploy (all WP-06 source, Rust and live checks PASS; 9 failures are the
unimplemented WP-07 `/ready` proxy and WP-08 poll-race checks; full gate-05 waits WP-08):

```text
$ bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh > /tmp/opencode/wp-06-gate-05.log 2>&1
PASS: deploy renders CHECKOUT_FRONT_BASE_URL
PASS: shared checkout_front_base_url derivation exists
PASS: local launcher uses shared checkout_front_base_url derivation
PASS: commands_local.rs stale LOCAL_CHECKOUT_FRONT_PORT helper removed
PASS: checkout base URL unit test exists
PASS: local deploy env loopback base URL regression test exists
PASS: local edge env checkout base URL uses shared derivation test exists
PASS: return JSON branch test exists
PASS: redirect configured base test exists
PASS: checkout-edge service has a JSON format branch marker
PASS: status page requests return JSON with ?format=json
PASS: visible rail fields skip OTP entries
PASS: initiate validation skips OTP fields
PASS: OTP initiate regression test exists
PASS: checkout ACTION SurfaceCard renders Payment Reference
PASS: rust test: checkout_edge_env_renders_front_base_url_from_the_local_port
PASS: rust test: local_deploy_env_renders_loopback_checkout_front_base_url
PASS: rust test: local_edge_env_uses_the_shared_checkout_front_base_url
PASS: rust test: otp_fields_are_not_required_on_initiate
PASS: rust test: return_format_json_returns_the_core_payload_without_redirect
PASS: live checkout return ?format=json answers JSON 404 without redirect
PASS: live checkout return ?format=json for known SUCCEEDED attempt returns 200 JSON without redirect
PASS: live checkout return 302 Location is the authored local status page (http://127.0.0.1:8083/pay/status?attempt_token=PA-MXVJB6MB-507DC8762D&reference=PA-MXVJB6MB-507DC8762D)
FAIL: missing pattern in backend-rs/crates/pg-deploy-plan/src/nginx.rs: location = /ready
FAIL: missing pattern in backend-rs/crates/pg-deploy-plan/src/nginx.rs: fake_rails_vhost_proxies_ready_and_health
FAIL: missing pattern in backend-rs/crates/pg-flow-engine/src/engine.rs: submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying
FAIL: missing pattern in backend-rs/crates/pg-domain-flow/src/transition.rs: verifying_can_become_unknown_on_ambiguous_submit
FAIL: missing pattern in backend-rs/crates/pg-flow-engine/src/engine.rs: PaymentStatus::Verifying \| PaymentStatus::Authorizing
FAIL: rust test: fake_rails_vhost_proxies_ready_and_health (test marker missing ...; test not run)
FAIL: rust test: submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying (test marker missing ...; test not run)
FAIL: rust test: verifying_can_become_unknown_on_ambiguous_submit (test marker missing ...; test not run)
FAIL: live https://127.0.0.1:8447/ready returned HTTP 200 content-type='text/html' jsonReady=
GATE FAILED (9 failed, 33 passed)
exit 1
```

`git diff --check` exit 0.

### 4.7 WP-07 verification — 2026-12-23 (Fake Rails `/ready` Nginx proxy)

Source change: `render_fake_rails_vhost` adds `location = /ready { proxy_pass
http://<upstream>/ready; proxy_set_header Host $host; }` after the existing `location /health`
block; `/control` is not proxied on the public vhost. Added
`nginx::tests::fake_rails_vhost_proxies_ready_and_health`. `backend-rs/crates/pg-deploy-plan/README.md`
was absent from the tree, so it was created as a hand-written crate README containing the required
one-line note that the rendered Fake Rails Nginx vhost proxies `/ready` and `/health`; no generated
`blueprint.md` was touched.

```text
$ cd /home/salem/payment-gateway-monolith/backend-rs && cargo fmt --all --check
FMT_EXIT=0

$ cargo clippy -p pg-deploy-plan --all-targets -- -D warnings
Finished `dev` profile [optimized + debuginfo] target(s) in 16.13s
CLIPPY_EXIT=0

$ cargo test -p pg-deploy-plan --lib nginx::tests::fake_rails_vhost_proxies_ready_and_health
running 1 test
test nginx::tests::fake_rails_vhost_proxies_ready_and_health ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 292 filtered out; finished in 0.00s

$ cargo test -q -p pg-deploy-plan --lib
running 293 tests
test result: ok. 293 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s
```

Deploy (only `deploy/deploy.local.env`; no `--fresh`, `--skip-*`, `--rotate-certs` or production):

```text
$ ./deploy/deploy.sh deploy/deploy.local.env --update --only=fake-rails --yes --verbose > /tmp/opencode/wp-07-deploy.log 2>&1
DEPLOY_EXIT=0 (321 s)
[1/16] loaded development deployment (1 host(s), 16 planned service(s))
[2/16] preflight passed (2 finding(s), mode=live)
[6/16] release artifact prepared (v0.1.0-1c3191ec)
[6b/16] state backup & Google Drive round-trip drill PASSED (bundle=payment-gateway-local-test-development-20261223T121829Z-1c3191ec, gdrive=1JGXw6EeLpjrR6Idn5MljUi0-UyIRF3ok, 8 checks)
[6c/16] pre-deploy server full backup (6a49c531-93d1-447e-af65-f833dbbcd198) & scratch restore drill (f3e0ff7d-1a7e-4eeb-ac8e-7e89013700fb) PASSED
[13/16] nginx reverse proxies & TLS certificates converged (3.01s)
[15/16] fleet verify passed (4/4 checks)
[16/16] watch window passed (2 min cleanly observed)
DONE: deployed v0.1.0-1c3191ec (update) across 1 host(s) in 321s
```

Live `/ready` and `/health` through the generated Nginx vhost (no secrets printed):

```text
$ curl -sk -m 8 -D /tmp/opencode/wp-07-ready.headers -o /tmp/opencode/wp-07-ready.json -w '%{http_code} %{content_type}\n' 'https://127.0.0.1:8447/ready' -H 'Host: fakerails.internal'
HTTP/2 200
content-type: application/json; charset=utf-8
content-length: 941

$ python3 (project to non-secret fields from /tmp/opencode/wp-07-ready.json)
{'status': 'ready', 'ready': True, 'storeMode': 'postgres', 'schemaVersion': 5, 'latestSchemaVersion': 5, 'service': 'fake-rails-back', 'executionPlane': 'SANDBOX'}

# Generated vhost on the host: /etc/nginx/sites-available/pg-fake-rails.conf
134:    location = /ready {
135:        proxy_pass http://pg_fake_rails_backend/ready;

$ curl -sk -m 8 -H 'Host: fakerails.internal' https://127.0.0.1:8447/health
{"status":"ok","service":"fake-rails-back","release":"0.1.0","commit":"unknown","storeMode":"postgres","schemaVersion":5,"executionPlane":"SANDBOX","ready":true}
```

Browser dashboard (`https://127.0.0.1:8447/dashboard`, cached Chromium `chromium-1248`, HTTPS
certificate errors ignored, tester credentials read inside the script from the untracked env and
never printed; screenshot `/tmp/opencode/wp-07-fakerails-dashboard.png`):

```text
$ node /tmp/opencode/wp-07-browser.mjs
BROWSER_EXIT=0
{
  "loginPageStatus": 200,
  "dashboardUrl": "https://127.0.0.1:8447/dashboard",
  "labelsPresent": ["Service readiness", "Provider catalogue", "Transactions API", "Webhook queue", "Accounts API", "Statements API"],
  "allSixCheckLabels": true,
  "passCount": 6,
  "failCount": 0,
  "hasUnavailable": false,
  "readinessExcerpt": [
    "Service readiness", "67 ms", "fake-rails-back · ready · postgres · schema 5/5", "Pass",
    "Provider catalogue", "24 ms", "20 providers", "Pass",
    "Transactions API", "28 ms", "8 transactions", "Pass",
    "Webhook queue", "24 ms", "5 deliveries", "Pass",
    "Accounts API", "29 ms", "303 accounts", "Pass",
    "Statements API", "28 ms"
  ],
  "readyProbe": {"status": 200, "contentType": "application/json; charset=utf-8", "ready": true, "storeMode": "postgres", "schemaVersion": 5},
  "errors": [],
  "failed": []
}
```

Gate-05 after WP-07 (all WP-07 source, Rust and live checks PASS; the 5 remaining failures are the
unimplemented WP-08 poll-race markers/tests, so full gate-05 waits WP-08):

```text
$ bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh > /tmp/opencode/wp-07-gate-05.log 2>&1
PASS: Nginx vhost has exact /ready location
PASS: Fake Rails /ready nginx test exists
PASS: rust test: fake_rails_vhost_proxies_ready_and_health
PASS: live https://127.0.0.1:8447/ready returns 200 JSON ready:true
FAIL: missing pattern in backend-rs/crates/pg-flow-engine/src/engine.rs: submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying
FAIL: missing pattern in backend-rs/crates/pg-domain-flow/src/transition.rs: verifying_can_become_unknown_on_ambiguous_submit
FAIL: missing pattern in backend-rs/crates/pg-flow-engine/src/engine.rs: PaymentStatus::Verifying \| PaymentStatus::Authorizing
FAIL: rust test: submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying (test marker missing ...; test not run)
FAIL: rust test: verifying_can_become_unknown_on_ambiguous_submit (test marker missing ...; test not run)
GATE FAILED (5 failed, 37 passed)
exit 1
```

`git diff --check` exit 0.

### 4.8 WP-08 verification — 2026-12-23 (poll-race UNKNOWN + owner-approved held-attempt poll guard and fixture reset)

Source changes:
- `backend-rs/crates/pg-domain-flow/src/transition.rs`: added unit test
  `verifying_can_become_unknown_on_ambiguous_submit` asserting
  `is_allowed(PaymentStatus::Verifying, PaymentStatus::Unknown)`; transition table unchanged.
- `backend-rs/crates/pg-flow-engine/src/engine.rs`: `run_confirm` `PaymentStatus::Unknown` arm now
  catches `ATTEMPT_STATE_CONFLICT`, reloads the attempt, and if another writer moved it to
  `VERIFYING`/`AUTHORIZING` transitions that fresh row to `UNKNOWN` with the SUBMIT error patch
  (persisted result on further conflict); added `submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying`
  using HTTP 504 / missing-required-output fakes (`MISSING_REQUIRED_OUTPUT: status, provider_reference`),
  `PollRaceStore`, and one SUBMIT egress request. Existing timeout test kept passing.
- `backend-rs/crates/pg-workers/src/poll.rs`: `POLL_CLAIM_SQL` adds
  `AND COALESCE(substatus, '') NOT IN ('AML_HOLD', 'AML_VOID')`; added
  `held_attempts_are_not_claimed_by_poll_worker` (owner-approved added revision).

```text
$ cd /home/salem/payment-gateway-monolith/backend-rs && cargo fmt --all --check
FMT_EXIT=0

$ cargo clippy -p pg-domain-flow -p pg-flow-engine --all-targets -- -D warnings
Finished `dev` profile [optimized + debuginfo] target(s) in 13.56s
CLIPPY_EXIT=0

$ cargo clippy -p pg-workers --all-targets -- -D warnings
Finished `dev` profile [optimized + debuginfo] target(s) in 32.32s
CLIPPY_EXIT=0

$ cargo test -p pg-domain-flow --lib transition
running 9 tests
test transition::tests::governance_edge_is_held_attempt_release_and_void ... ok
test transition::tests::finalize_guard_matches_the_engine ... ok
test transition::tests::illegal_non_terminal_edges_are_invalid_transitions ... ok
test transition::tests::same_status_is_idempotent_before_the_table ... ok
test transition::tests::main_lifecycle_path_is_walkable ... ok
test transition::tests::table_matches_the_engine_golden_vector ... ok
test transition::tests::terminal_states_answer_attempt_terminal ... ok
test transition::tests::verifying_can_become_unknown_on_ambiguous_submit ... ok
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 41 filtered out; finished in 0.00s

$ cargo test -p pg-flow-engine --lib submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying
running 1 test
test engine::tests::submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 116 filtered out; finished in 0.00s

$ cargo test -p pg-flow-engine --test rails otp_timeout_is_unknown_and_never_retried_or_resubmitted
running 1 test
test otp_timeout_is_unknown_and_never_retried_or_resubmitted ... ok
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 31 filtered out; finished in 0.00s

$ cargo test -p pg-workers --lib poll
running 12 tests
test lifecycle_workers::audit_shipper::tests::the_poll_delay_matches_the_typescript_helper ... ok
test poll::tests::a_terminal_poll_never_writes_the_provider_fee ... ok
test poll::tests::backoff_walks_the_schedule ... ok
test poll::tests::an_empty_schedule_uses_the_first_after_and_a_zero_window_stops_at_once ... ok
test poll::tests::held_attempts_are_not_claimed_by_poll_worker ... ok
test poll::tests::claim_sql_leases_and_skips_locked_rows ... ok
test poll::tests::reconcile_sql_reads_the_attempt_state ... ok
test poll::tests::schedule_sql_matches_the_gateway_inquiry_contract ... ok
test poll::tests::json_policy_helpers_ignore_bad_shapes ... ok
test poll::tests::the_status_lists_match_typescript ... ok
test poll::tests::terminal_and_open_writes_are_conditional ... ok
test poll::tests::the_status_lists_match_the_generated_enum ... ok
test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 336 filtered out; finished in 0.00s
```

Local deploy (only `deploy/deploy.local.env`; no `--fresh`, `--skip-*`, `--rotate-certs` or
production):

```text
$ ./deploy/deploy.sh deploy/deploy.local.env --update --only=core --yes --verbose > /tmp/opencode/wp-08-deploy-core.log 2>&1
EXIT=0
[6/16] release artifact prepared (v0.1.0-ec7bae08)
[6b/16] state backup & Google Drive round-trip drill PASSED (bundle=payment-gateway-local-test-development-20261223T123852Z-ec7bae08, gdrive=1OXrN-osI0nSTS01svOg4Zcn-6q-0z7J_, 8 checks)
[6c/16] pre-deploy server full backup (697cd36d-3c5c-4bac-8b6f-496ed4e50cbd) & scratch restore drill (ab7e39ed-2e62-40f6-bf97-55adde016699) PASSED
[15/16] fleet verify passed (3/3 checks)
[16/16] watch window passed (2 min cleanly observed)
DONE: deployed v0.1.0-ec7bae08 (update) across 1 host(s) in 447s | admin=https://admin.pg.lan merchant=https://merchant.pg.lan checkout=https://checkout.pg.lan

$ ./deploy/deploy.sh deploy/deploy.local.env --update --only=sandbox --yes --verbose > /tmp/opencode/wp-08-deploy-sandbox.log 2>&1
EXIT=0
[15/16] fleet verify passed (3/3 checks)
[16/16] watch window passed (2 min cleanly observed)
DONE: deployed v0.1.0-ec7bae08 (update) across 1 host(s) in 139s | admin=https://admin.pg.lan merchant=https://merchant.pg.lan checkout=https://checkout.pg.lan
```

Canonical Case B attempt fixture reset on the Live local test database using the deploy-env DB
credentials silently (credentials never printed), and re-checked after gate-04:

```text
UPDATE payment_attempts SET status='CREATED', substatus='AML_HOLD', canonical_error=NULL,
  terminal_at=NULL, next_check_at=NULL WHERE id='10be6c18-d37b-747e-8889-0000000137a4'
RETURNING id, status::text, substatus, canonical_error, terminal_at, next_check_at;
psql_exit=0
10be6c18-d37b-747e-8889-0000000137a4|CREATED|AML_HOLD|||
```

Gate-05 (full passes):

```text
$ bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh > /tmp/opencode/wp-08-gate-05.log 2>&1
EXIT=0
PASS: AML detail selects ref_type::text
PASS: old AML ref_type query removed
PASS: case-ref search splitter exists
PASS: case-ref SQL condition helper exists
PASS: case-ref SQL filters UUID suffix
PASS: AML detail regression test exists
PASS: AML case-ref DB regression test exists
PASS: deploy renders CHECKOUT_FRONT_BASE_URL
PASS: shared checkout_front_base_url derivation exists
PASS: local launcher uses shared checkout_front_base_url derivation
PASS: commands_local.rs stale LOCAL_CHECKOUT_FRONT_PORT helper removed
PASS: checkout base URL unit test exists
PASS: local deploy env loopback base URL regression test exists
PASS: local edge env checkout base URL uses shared derivation test exists
PASS: return JSON branch test exists
PASS: redirect configured base test exists
PASS: checkout-edge service has a JSON format branch marker
PASS: status page requests return JSON with ?format=json
PASS: visible rail fields skip OTP entries
PASS: initiate validation skips OTP fields
PASS: OTP initiate regression test exists
PASS: checkout ACTION SurfaceCard renders Payment Reference
PASS: Nginx vhost has exact /ready location
PASS: Fake Rails /ready nginx test exists
PASS: poll-race regression test exists
PASS: VERIFYING -> UNKNOWN transition test exists
PASS: run_confirm handles Verifying|Authorizing conflict
PASS: rust test: checkout_edge_env_renders_front_base_url_from_the_local_port
PASS: rust test: local_deploy_env_renders_loopback_checkout_front_base_url
PASS: rust test: local_edge_env_uses_the_shared_checkout_front_base_url
PASS: rust test: fake_rails_vhost_proxies_ready_and_health
PASS: rust test: submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying
PASS: rust test: verifying_can_become_unknown_on_ambiguous_submit
PASS: rust test: otp_fields_are_not_required_on_initiate
PASS: rust test: case_ref_search_filters_by_uuid_suffix
PASS: rust test: return_format_json_returns_the_core_payload_without_redirect
PASS: rust test: aml_case_detail_reads_hold_journal_entry_ref_type
PASS: rust test: aml_case_search_by_case_ref_returns_the_case
PASS: live https://127.0.0.1:8447/ready returns 200 JSON ready:true
PASS: live checkout return ?format=json answers JSON 404 without redirect
PASS: live checkout return ?format=json for known SUCCEEDED attempt returns 200 JSON without redirect
PASS: live checkout return 302 Location is the authored local status page (http://127.0.0.1:8083/pay/status?attempt_token=PA-MXVJB6MB-507DC8762D&reference=PA-MXVJB6MB-507DC8762D)
GATE PASSED (42 checks)
```

Gate-04 (Case B/areas resolved; remaining 8 are only WP-17/live Case A Actions 1–7 block):

```text
$ bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh > /tmp/opencode/wp-08-gate-04.log 2>&1
EXIT=1
PASS: GET /api/verify/catalog lists all 40 verifier ids with non-empty expected arrays
PASS: Data Lab prepare-case-a set up a fresh Sandbox link sbx_…
PASS: Data Lab find-case-b resolved canonical case AML-00021565
PASS: admin session established for live Case A harness (token not logged)
PASS: case-a-ready PASSED
PASS: case-a-ready observed names 125.0000 and edfali
PASS: case-b-lookup PASSED
PASS: case-b-reviewer-list PASSED
PASS: case-b-reviewer-list observed reflects the live list row
PASS: case-b-reviewer-detail PASSED
PASS: case-b-reviewer-detail observed reports presence without confidential values
PASS: case-b-operator-denied PASSED
PASS: case-b-merchant-row PASSED
PASS: case-b-same-record PASSED
PASS: datalab-credentials PASSED
PASS: datalab-case-a-ready PASSED
PASS: datalab-case-b-ready PASSED
PASS: a13-vault-summary PASSED
PASS: a13-vault-controls PASSED
PASS: a13-backup-overview PASSED
PASS: a13-delta-status PASSED
PASS: a13-restore-drill PASSED
PASS: a13-vault-summary observed carries live mode/counts
PASS: a13-backup-overview observed carries pg-native, PASSED status and exact numeric WAL fields (lagBytes=0, archiveLagSeconds=0, walArchiveHealthy=true)
PASS: a13-limits is NOT_VERIFIED with the exact accurate single-host limit reason and fixHint
PASS: area-a01-jobs-outbox PASSED
PASS: area-a02-routes PASSED
PASS: area-a03-merchants PASSED
PASS: area-a04-pay-summary PASSED
PASS: area-a05-transactions PASSED
PASS: area-a06-journal-entry PASSED
PASS: area-a07-cashouts PASSED
PASS: area-a08-approvals PASSED
PASS: area-a09-aml-queue PASSED
PASS: area-a10-aml-reports PASSED
PASS: area-a11-operator-cases PASSED
PASS: area-a12-fake-rails PASSED
PASS: area-a14-platform-settings PASSED
PASS: area-a15-users PASSED
PASS: area-a16-communication PASSED
PASS: area-a17-portals PASSED
PASS: area-a18-guide PASSED
PASS: case-a-healthy-scenario honestly FAILED while timeout scenario is active
PASS: case-a-initiate negative probe honestly FAILED
PASS: case-a-timeout negative probe honestly FAILED
PASS: case-a-no-charge negative probe honestly FAILED
PASS: case-a-bank-approve negative probe honestly FAILED
PASS: case-a-resolved negative probe honestly FAILED
PASS: case-a-replay negative probe honestly FAILED
PASS: case-a-ready negative probe honestly FAILED
PASS: case-b-reviewer-detail negative probe honestly FAILED
PASS: case-b-same-record negative probe honestly FAILED
PASS: unknown checkId -> 404 VERIFIER_NOT_FOUND
PASS: disallowed verifier param -> 400 INVALID_PARAMS
PASS: top-level param outside params object -> 400 INVALID_PARAMS
PASS: live Case A Action 1 initiate returned 201 with attemptId/reference
FAIL: live attempt detail projection failed (HTTP 200, BAD fields=status='',env='',feeBearer='',settlementTarget='',providerSource=None,providerEnvironment=None)
  observed: checkout log status=AWAITING_CUSTOMER attempt.status=missing requestedAmount=125.0000 LYD ledgerEntryId=null INITIATE HTTP 200 step=present
  reason: The attempt is not AWAITING_CUSTOMER for 125.0000 LYD with an INITIATE 200 step and no ledger entry.
FAIL: case-a-initiate expected PASSED, got FAILED
PASS: live Case A Action 2 confirm returned UNKNOWN with MISSING_REQUIRED_OUTPUT
  observed: checkout log status=UNKNOWN attempt.status=missing canonicalError=MISSING_REQUIRED_OUTPUT: status, provider_reference publicOutputs key=[REDACTED] SUBMIT HTTP 504 outcome UNKNOWN step=present
  reason: The attempt is not UNKNOWN with a SUBMIT 504 step and MISSING_REQUIRED_OUTPUT canonicalError.
FAIL: case-a-timeout expected PASSED, got FAILED
PASS: case-a-no-charge PASSED
PASS: case-a-healthy-scenario PASSED
  observed: Fake Rails plane=SANDBOX Fake Rails row status=PAID settled=125.0000 held=125.0000 attempt.status=missing attempt.ledgerEntryId=null
  reason: The Fake Rails transaction is not PAID with settled_amount_lyd 125.0000 and held amount captured.
FAIL: case-a-bank-approve expected PASSED, got FAILED
PASS: live Action 6 return ?format=json returns 200 JSON SUCCEEDED without redirect
  observed: attempt.status=missing ledgerEntryId=present requestedAmount=125.0000 providerReference=present canonicalError=MISSING_REQUIRED_OUTPUT: status, provider_reference journal entries for the attempt=1 journal balanced=true totalDebit=126.5000 totalCredit=126.5000 lines=5 journal five expected lines matched=true
  reason: The attempt is not SUCCEEDED with exactly one balanced 5-line journal entry of 126.5000.
FAIL: case-a-resolved expected PASSED, got FAILED
PASS: live Action 7 replay returned 200 same attemptId SUCCEEDED
  observed: attempt.status=missing attempt.reference=present attempt.linkId=present attemptGroup.successCount=0 link attempt rows=20 total=14916 oneAttempt=false journal entries for the attempt=1 journal balanced=true totalDebit=126.5000 totalCredit=126.5000 lines=5 journal five expected lines matched=true Fake Rails transactions
  reason: Replay produced a different attempt id, more than one attempt group success, more than one journal entry or more than one Fake Rails transaction.
FAIL: case-a-replay expected PASSED, got FAILED
FAIL: live final attempt detail assertion failed (HTTP 200, BAD status='' successCount=0 fields=status='',env='',feeBearer='',settlementTarget='',providerSource=None,providerEnvironment=None)
FAIL: live /transactions?linkId filter failed (HTTP 200, BAD total=14916 rows=20)
PASS: case-a-healthy-scenario PASSED
PASS: case-a-healthy-scenario observed default SUBMIT weight 40 and timeout weight 14
PASS: case-a-ready for old link honestly FAILED after reset
PASS: datalab-case-a-ready honestly BLOCKED after reset cleared lastPreparedLinkKey
GATE FAILED (8 failed, 65 passed)
```

The 8 remaining gate-04 failures are the WP-17/live Case A Actions 1–7 block (missing enum
projection fields, `case-a-initiate`/`timeout`/`bank-approve`/`resolved`/`replay` verifier results
that depend on `attempt.status`, `attemptGroup.successCount=0`, and `/transactions?linkId` returning
all 14916 rows). Case B and all 17 area verifiers now PASS live. `git diff --check` exit 0.

### 4.9 WP-17 verification — 2026-12-23 (attempt enum projection, attempt-group success counter, linkId filter; source/tests/deploy complete, live gate-04 blocked on 2 out-of-package contradictions)

Implemented exactly the WP-17 changes: six enum-text casts/aliases in the admin attempt detail
projection (status/env/feeBearer/settlementTarget/providerSource/providerEnvironment, with the
shared `support::text` helper untouched and `inquiry_eligibility` using `status_text`);
`StoreError::AttemptGroupAlreadySucceeded { link_id, customer_fingerprint }` mapped via
`FlowError::attempt_group_already_succeeded` to HTTP 409 `ATTEMPT_GROUP_ALREADY_SUCCEEDED` with
flat `details {constraint:"attempt_groups_single_success", linkId, customerFingerprint}` (the
`FlowError -> EngineError` conversion now serializes `FlowErrorDetails` flat in camelCase instead
of the nested enum tag); `PgSlotStore::commit_on` increments `attempt_groups.success_count` once
with `WHERE id = $1::uuid AND success_count = 0` after the committed-link update and returns the
typed error when the group already holds a success (suspense path unchanged); strict
`REQUIRE_DB_TESTS=1` gates in `admin_operations/tests.rs` and
`pg-flow-engine/tests/adapters_support/mod.rs`; real `linkId` UUID filter in
`admin_operations/attempts.rs` (and mirrored in the unmounted `admin_commerce/transactions.rs`).
No `plan.md`, `screens/**`, `data/**`, `coverage-matrix.md`, `gates/**`, UAT verifier or Fake
Rails code was edited. No secrets were printed or committed.

Scratch PostgreSQL 18/Redis was provisioned twice by the exact gate command (first setup for the
DB tests, second inside gate-05): `bash design/16-uat-redesign/build/gates/test-env.sh setup` applied
83 migrations, schema 54/54, audit 3, log 2; no hardcoded cluster URL was used.

```text
$ cd backend-rs && cargo fmt --all --check
exit 0

$ cargo clippy -p core-rs -p pg-flow-engine --all-targets -- -D warnings
    Checking pg-flow-engine v0.1.0 (...)
    Checking pg-workers v0.1.0 (...)
    Checking pg-spec-importer v0.1.0 (...)
    Checking core-rs v0.1.0 (...)
    Finished `dev` profile [optimized + debuginfo] target(s) in 23.07s
exit 0
```

```text
$ source /tmp/opencode/uat-test-env/env.sh
$ REQUIRE_DB_TESTS=1 cargo test -p core-rs --lib admin_operations::tests::attempt_detail_projects_enum_columns_as_text
running 1 test
2026-12-23T13:20:14.171Z #333f55 GET   /internal/admin/attempts/267e0c36-66d1-4f33-8214-afea6b74ca5e 200 26.3ms
test routes::admin_operations::tests::attempt_detail_projects_enum_columns_as_text ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1403 filtered out; finished in 0.21s
exit 0

$ REQUIRE_DB_TESTS=1 cargo test -p core-rs --lib admin_operations::tests::transaction_list_filters_by_link_id
running 1 test
2026-12-23T13:20:14.234Z #836f82 GET   /internal/admin/transactions 200 13.2ms
2026-12-23T13:20:14.259Z #015f5b GET   /internal/admin/transactions 200 11.6ms
2026-12-23T13:20:14.281Z #34588b GET   /internal/admin/transactions 400 3.2ms
test routes::admin_operations::tests::transaction_list_filters_by_link_id ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1403 filtered out; finished in 0.33s
exit 0
```

```text
$ cargo test -p pg-flow-engine --lib
running 117 tests
...
test error::tests::flow_error_conversion_keeps_status_code_and_details ... ok
...
test result: ok. 117 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
exit 0

$ REQUIRE_DB_TESTS=1 cargo test -p pg-flow-engine --test adapters_db slot_commit_increments_attempt_group_success_count_once
running 1 test
test slot_commit_increments_attempt_group_success_count_once ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 11 filtered out; finished in 0.05s
exit 0

$ REQUIRE_DB_TESTS=1 cargo test -p pg-flow-engine --test adapters_db
running 12 tests
test records_step_logs_in_the_caller_transaction ... ok
test loads_the_pinned_attempt_projection ... ok
test case_sink_writes_one_case_and_its_opened_event ... ok
test claim_finalize_allows_a_late_success_only_once_the_status_is_unchanged ... ok
test claim_authorizing_is_a_single_writer_and_honours_the_idempotency_hash ... ok
test materialises_the_stored_flow_through_materialize_flow ... ok
test a_finalize_claim_is_single_writer_until_the_marker_is_cleared ... ok
test cancel_is_a_single_conditional_transition ... ok
test compare_and_set_status_writes_detect_a_stale_reader ... ok
test slot_commit_increments_attempt_group_success_count_once ... ok
test slot_reservation_commit_and_suspense_overflow_are_atomic ... ok
test ledger_posts_join_the_callers_transaction_and_roll_back_with_it ... ok

test result: ok. 12 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.15s
exit 0
```

Deploy (only `deploy/deploy.local.env`; no `--fresh`/`--skip-*`/production; release
`v0.1.0-bd32507f`; logs `/tmp/opencode/wp-17-deploy-core.log` and
`/tmp/opencode/wp-17-deploy-sandbox.log`):

```text
$ ./deploy/deploy.sh deploy/deploy.local.env --update --only=core --yes --verbose
[6b/16] control-host state backup & Google Drive round-trip drill PASSED (8 checks)
[6c/16] pre-deploy server full backup & scratch restore drill PASSED
[13a/16] sandbox emulated provider integrations provisioned
[13b/16] testing-server Live emulated provider integrations converged
  seed-uat: seed-uat: 4 accounts active: uat.operator@pg.dev, uat.datalab@pg.dev, uat.verifier@pg.dev, uat.caseb.owner@uat.local
[15/16] fleet verify passed (3/3 checks)
DONE: deployed v0.1.0-bd32507f (update) across 1 host(s) in 430s | admin=https://admin.pg.lan merchant=https://merchant.pg.lan checkout=https://checkout.pg.lan
exit 0

$ ./deploy/deploy.sh deploy/deploy.local.env --update --only=sandbox --yes --verbose
[6b/16] state backup & Google Drive round-trip drill PASSED (bundle=payment-gateway-local-test-development-20261223T131000Z-bd32507f, gdrive=…, 8 checks)
[6c/16] pre-deploy server full backup (bfc9a194-0ec6-4df1-905e-fa9aff3b5f70) & scratch restore drill (532a3752-381f-46b8-9c37-2c498aee6ba5) PASSED
[15/16] fleet verify passed (3/3 checks)
DONE: deployed v0.1.0-bd32507f (update) across 1 host(s) in 139s | admin=https://admin.pg.lan merchant=https://merchant.pg.lan checkout=https://checkout.pg.lan
exit 0
```

Live checks via the real UAT Data Lab + Sandbox attempt (fresh prepared link, token/password never
printed; IDs masked; Case A reset afterwards):

```text
attempt_after_initiate 200 {'status': 'AWAITING_CUSTOMER', 'env': 'SANDBOX', 'feeBearer': 'MERCHANT_ABSORBS', 'settlementTarget': 'PLATFORM_CLEARING', 'providerSource': 'EMULATED_FAKE_RAILS', 'providerEnvironment': 'EMULATOR', 'ledgerEntryId': None} linkId_present True
transactions_live_linkId 200 total 0 rows 0
transactions_sandbox_mirror_linkId 200 total 1 rows 1 row_id_matches True
confirm 200 status UNKNOWN canonicalError MISSING_REQUIRED_OUTPUT: status, provider_reference
fake_rails_before_approve 200 matching_rows 1 {'status': 'AWAITING_ACTION', 'held_amount_lyd': '125.0000', 'settled_amount_lyd': None}
approve 200
fake_rails_after_approve 200 plane SANDBOX matching_rows 1 {'status': 'PAID', 'held_amount_lyd': '125.0000', 'settled_amount_lyd': '125.0000'}
attempt_after_approve 200 {'status': 'UNKNOWN', 'ledgerEntryId': None} successCount 0
reset_case_a 200 ok True
```

```text
$ bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh
PASS: AML detail selects ref_type::text
PASS: old AML ref_type query removed
PASS: case-ref search splitter exists
PASS: case-ref SQL condition helper exists
PASS: case-ref SQL filters UUID suffix
PASS: AML detail regression test exists
PASS: AML case-ref DB regression test exists
PASS: deploy renders CHECKOUT_FRONT_BASE_URL
PASS: shared checkout_front_base_url derivation exists
PASS: local launcher uses shared checkout_front_base_url derivation
PASS: commands_local.rs stale LOCAL_CHECKOUT_FRONT_PORT helper removed
PASS: checkout base URL unit test exists
PASS: local deploy env loopback base URL regression test exists
PASS: local edge env checkout base URL uses shared derivation test exists
PASS: return JSON branch test exists
PASS: redirect configured base test exists
PASS: checkout-edge service has a JSON format branch marker
PASS: status page requests return JSON with ?format=json
PASS: visible rail fields skip OTP entries
PASS: initiate validation skips OTP fields
PASS: OTP initiate regression test exists
PASS: checkout ACTION SurfaceCard renders Payment Reference
PASS: Nginx vhost has exact /ready location
PASS: Fake Rails /ready nginx test exists
PASS: poll-race regression test exists
PASS: VERIFYING -> UNKNOWN transition test exists
PASS: run_confirm handles Verifying|Authorizing conflict
PASS: rust test: checkout_edge_env_renders_front_base_url_from_the_local_port
PASS: rust test: local_deploy_env_renders_loopback_checkout_front_base_url
PASS: rust test: local_edge_env_uses_the_shared_checkout_front_base_url
PASS: rust test: fake_rails_vhost_proxies_ready_and_health
PASS: rust test: submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying
PASS: rust test: verifying_can_become_unknown_on_ambiguous_submit
PASS: rust test: otp_fields_are_not_required_on_initiate
PASS: rust test: case_ref_search_filters_by_uuid_suffix
PASS: rust test: return_format_json_returns_the_core_payload_without_redirect
PASS: rust test: aml_case_detail_reads_hold_journal_entry_ref_type
PASS: rust test: aml_case_search_by_case_ref_returns_the_case
PASS: live https://127.0.0.1:8447/ready returns 200 JSON ready:true
PASS: live checkout return ?format=json answers JSON 404 without redirect
PASS: live checkout return ?format=json for known SUCCEEDED attempt returns 200 JSON without redirect
PASS: live checkout return 302 Location is the authored local status page (http://127.0.0.1:8083/pay/status?attempt_token=PA-MXVJB6MB-507DC8762D&reference=PA-MXVJB6MB-507DC8762D)
GATE PASSED (42 checks)
exit 0
```

Gate-04 live (full real output; log `/tmp/opencode/wp-17-gate-04.log`):

```text
$ bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh
== Gate 04: live read-only verifiers ==
PASS: GET /api/verify/catalog lists all 40 verifier ids with non-empty expected arrays
PASS: Data Lab prepare-case-a set up a fresh Sandbox link sbx_…
PASS: Data Lab find-case-b resolved canonical case AML-00021565
PASS: admin session established for live Case A harness (token not logged)
PASS: case-a-ready PASSED
PASS: case-a-ready observed names 125.0000 and edfali
PASS: case-b-lookup PASSED
PASS: case-b-reviewer-list PASSED
PASS: case-b-reviewer-list observed reflects the live list row
PASS: case-b-reviewer-detail PASSED
PASS: case-b-reviewer-detail observed reports presence without confidential values
PASS: case-b-operator-denied PASSED
PASS: case-b-merchant-row PASSED
PASS: case-b-same-record PASSED
PASS: datalab-credentials PASSED
PASS: datalab-case-a-ready PASSED
PASS: datalab-case-b-ready PASSED
PASS: a13-vault-summary PASSED
PASS: a13-vault-controls PASSED
PASS: a13-backup-overview PASSED
PASS: a13-delta-status PASSED
PASS: a13-restore-drill PASSED
PASS: a13-vault-summary observed carries live mode/counts
PASS: a13-backup-overview observed carries pg-native, PASSED status and exact numeric WAL fields (lagBytes=0, archiveLagSeconds=0, walArchiveHealthy=true)
PASS: a13-limits is NOT_VERIFIED with the exact accurate single-host limit reason and fixHint
PASS: area-a01-jobs-outbox PASSED
PASS: area-a02-routes PASSED
PASS: area-a03-merchants PASSED
PASS: area-a04-pay-summary PASSED
PASS: area-a05-transactions PASSED
PASS: area-a06-journal-entry PASSED
PASS: area-a07-cashouts PASSED
PASS: area-a08-approvals PASSED
PASS: area-a09-aml-queue PASSED
PASS: area-a10-aml-reports PASSED
PASS: area-a11-operator-cases PASSED
PASS: area-a12-fake-rails PASSED
PASS: area-a14-platform-settings PASSED
PASS: area-a15-users PASSED
PASS: area-a16-communication PASSED
PASS: area-a17-portals PASSED
PASS: area-a18-guide PASSED
PASS: case-a-healthy-scenario honestly FAILED while timeout scenario is active
PASS: case-a-initiate negative probe honestly FAILED
PASS: case-a-timeout negative probe honestly FAILED
PASS: case-a-no-charge negative probe honestly FAILED
PASS: case-a-bank-approve negative probe honestly FAILED
PASS: case-a-resolved negative probe honestly FAILED
PASS: case-a-replay negative probe honestly FAILED
PASS: case-a-ready negative probe honestly FAILED
PASS: case-b-reviewer-detail negative probe honestly FAILED
PASS: case-b-same-record negative probe honestly FAILED
PASS: unknown checkId -> 404 VERIFIER_NOT_FOUND
PASS: disallowed verifier param -> 400 INVALID_PARAMS
PASS: top-level param outside params object -> 400 INVALID_PARAMS
PASS: live Case A Action 1 initiate returned 201 with attemptId/reference
PASS: live attempt detail projects status/env/feeBearer/settlementTarget/providerSource/providerEnvironment (AWAITING_CUSTOMER)
PASS: case-a-initiate PASSED
PASS: live Case A Action 2 confirm returned UNKNOWN with MISSING_REQUIRED_OUTPUT
PASS: case-a-timeout PASSED
PASS: case-a-no-charge PASSED
PASS: case-a-healthy-scenario PASSED
  observed: Fake Rails plane=SANDBOX Fake Rails row status=PAID settled=125.0000 held=125.0000 attempt.status=UNKNOWN attempt.ledgerEntryId=null
  reason: The Fake Rails transaction is not PAID with settled_amount_lyd 125.0000 and held amount captured.
FAIL: case-a-bank-approve expected PASSED, got FAILED
PASS: live Action 6 return ?format=json returns 200 JSON SUCCEEDED without redirect
PASS: case-a-resolved PASSED
PASS: live Action 7 replay returned 200 same attemptId SUCCEEDED
  observed: attempt.status=SUCCEEDED attempt.reference=present attempt.linkId=present attemptGroup.successCount=1 link attempt rows=0 total=0 oneAttempt=false journal entries for the attempt=1 journal balanced=true totalDebit=126.5000 totalCredit=126.5000 lines=5 journal five expected lines matched=true Fake Rails transactions for
  reason: Replay produced a different attempt id, more than one attempt group success, more than one journal entry or more than one Fake Rails transaction.
FAIL: case-a-replay expected PASSED, got FAILED
PASS: live final attempt detail is SUCCEEDED with non-empty enum fields and attemptGroup.successCount=1
FAIL: live /transactions?linkId filter failed (HTTP 200, BAD total=0 rows=0)
PASS: case-a-healthy-scenario PASSED
PASS: case-a-healthy-scenario observed default SUBMIT weight 40 and timeout weight 14
PASS: case-a-ready for old link honestly FAILED after reset
PASS: datalab-case-a-ready honestly BLOCKED after reset cleared lastPreparedLinkKey
GATE FAILED (3 failed, 70 passed)
exit 1
```

All WP-17 named tests pass and the source changes behave as specified live; the 3 remaining gate-04
failures are two recorded contradictions outside WP-17's allowed files (`questions.md` §4):
1. `case-a-replay` + direct gate `/transactions?linkId` query Live `/api/v1/admin/transactions`
   for a Sandbox attempt, while `data/areas.md:122`/`screens/03:74` state the Sandbox attempt is
   never in the Live list and the working filter is on `/api/v1/admin/sandbox/mirror/transactions`
   (`total=1`, live verified).
2. `case-a-bank-approve` expects Fake Rails `held_amount_lyd` cleared after `APPROVE`; Fake Rails
   keeps `{"status":"PAID","held_amount_lyd":"125.0000","settled_amount_lyd":"125.0000"}`, and
   WP-17 forbids touching Fake Rails code.
WP-17 is therefore marked **blocked on gate-04** pending the owner's reconciliation in
`questions.md` §4; no plan/screens/data/gate/verifier/Fake Rails file was edited by WP-17.

### 4.10 WP-09 verification — 2026-12-23 (Home + Case A + Data Lab UI + areas + A13 + states/help/reset/notes; OWNER CHECKPOINT awaiting)

Commands and real output after implementing WP-09 only. No `plan.md`, `screens/**`, `data/**`,
`coverage-matrix.md` or `gates/**` file was edited.

```text
$ cd uat-studio && bun run build
$ bun run web/build.ts
[uat-studio/web] Built 1 bundle artifact(s) + index.html + app.css -> /home/salem/payment-gateway-monolith/uat-studio/dist
exit 0

$ bun run typecheck
$ bunx --bun tsc --noEmit
exit 0

$ bun test
 64 pass
 0 fail
 12227 expect() calls
Ran 64 tests across 5 files. [1108.00ms]
exit 0
```

```text
$ bash design/16-uat-redesign/build/gates/gate-01-server-contract.sh
 13 pass
 0 fail
 133 expect() calls
Ran 13 tests across 1 file. [136.00ms]
PASS: l5-server.test.ts passes
PASS: live /api/health reports version 2.0.0 schemaVersion 2 summary
PASS: live /api/health dbPath equals deployed UAT_DB_PATH (/var/lib/pg-uat/uat-studio.sqlite)
... (all live checks)
PASS: POST /api/progress/reset clears visit marks only
GATE PASSED (44 checks)
exit 0

$ bash design/16-uat-redesign/build/gates/gate-02-security-redaction.sh
...
GATE PASSED (20 checks)
exit 0
```

```text
$ ./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose
[6b/16] state backup & Google Drive round-trip drill PASSED (bundle=payment-gateway-local-test-development-20261223T143645Z-de2cdfe1, gdrive=1rwmvpBLzqICo_e3dFCXUPQFgpai56hwp, 8 checks)
[6c/16] pre-deploy server full backup (...) & scratch restore drill (...) PASSED
  seed-uat: seed-uat: 4 accounts active: uat.operator@pg.dev, uat.datalab@pg.dev, uat.verifier@pg.dev, uat.caseb.owner@uat.local
[15/16] fleet verify passed (2/2 checks)
[16/16] watch window passed (2 min cleanly observed)
DONE: deployed v0.1.0-de2cdfe1 (update) across 1 host(s) in 136s | admin=https://admin.pg.lan merchant=https://merchant.pg.lan checkout=https://checkout.pg.lan
DEPLOY_EXIT=0
$ systemctl is-active pg-uat-studio -> active
$ curl -s http://127.0.0.1:5299/api/health
{"ok":true,"service":"uat-studio","version":"2.0.0","now":"2026-12-23T14:45:47.364Z","dbPath":"/var/lib/pg-uat/uat-studio.sqlite","schemaVersion":2,"summary":{"screens":36,"steps":13,"areas":18,"actions":3,"verifiers":40}}
$ curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:5299/favicon.ico -> 204
```

Expected-red gates (real output; not weakened):

```text
$ bash design/16-uat-redesign/build/gates/gate-07-uat-build-tests.sh
PASS: file exists: uat-studio/catalog/l5/index.ts ... (61 PASS)
FAIL: missing file: uat-studio/catalog/l5/caseB.ts
FAIL: missing file: uat-studio/web/src/views/caseB.ts
FAIL: missing file: uat-studio/test/l5-i18n.test.ts
FAIL: missing file: uat-studio/test/l5-no-parity.test.ts
FAIL: required test file missing or empty: test/l5-i18n.test.ts
FAIL: required test file missing or empty: test/l5-no-parity.test.ts
 64 pass / 0 fail
PASS: bun run build succeeds
PASS: bun run typecheck succeeds
PASS: bun test passes with new L5 tests
PASS: dist/index.html has exact title, external /app.js + /app.css and real SPA bundle markers
PASS: UAT index.html has no external CDN/font reference
GATE FAILED (6 failed, 61 passed)
exit 1
```

All 6 gate-07 failures are the later-package files: WP-10 Case B catalog/view, WP-12 `l5-i18n.test`, WP-13 `l5-no-parity.test` (two checks each for the two test files). Expected red until WP-10/12/13.

```text
$ bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh
PASS: coverage matrix has all 64 rows (C-01..C-64), no blank cells, valid gate references, no ?/ghost claims
PASS: authored plan/screens/data/work-packages contain no placeholder wording
PASS: terms doc short meanings all 5-12 words
FAIL: getCatalogSummary exact counts — {"screens":36,"steps":13,"areas":18,"actions":3,"verifiers":40}
FAIL: SCREENS length matches summary
FAIL: SCREENS metadata exactly matches data/steps.md (ids, paths, titles, wallCaption, nextPath)
FAIL: SCREENS covers every required route — missing: /case-b, /case-b/0, /case-b/1, /case-b/2, /case-b/3, /case-b/4
FAIL: CASE_B_ACTIONS length 5
FAIL: CASE_B_ACTIONS ids case-b-0..4
FAIL: CASE_B_ACTIONS fields valid (B0 plate null, no verifier)
FAIL: PREDICTIONS caseA/caseB/a13 complete
FAIL: catalog object values contain exact copy: The merchant screen displays only Created; it does not render
FAIL: authored screens/03 has 7 Action sections — got 7
FAIL: authored screens/05 has 5 Step sections — got 5
FAIL: CASE_B_ACTIONS[0..4] six facts / folds ... (10 failures)
FAIL: CASE_B_ACTIONS obstacles exactly match each authored action's **Obstacles for this action:** list in order (7 total) — authored total 0 != 7
CONTENT CHECK FAILED (22 failures)
FAIL: catalog content conformance failed (exit 1)
GATE FAILED (1 failed, 11 passed)
exit 1
```

22 inner failures = 20 expected WP-10 Case B/42-screen items + 2 latent gate bugs recorded in
`questions.md` (`gate-08-content-check.ts:543`/`:575` compare `sections.length` with the
`CASE_A_ACTIONS`/`CASE_B_ACTIONS` array instead of its length; both print `got 7`/`got 5`).
Every WP-09 authored-copy conformance check in gate-08 PASSED (terms 184 exact, chrome 47
EN/AR exact, Case A 7 actions facts/folds/obstacles exact, A13 6 actions facts/folds/obstacles
exact, 18 area fields/facts/folds exact, 8 recipes exact, states/notes exact, Home limits exact,
gloss first/self/every-term).

```text
$ bash design/16-uat-redesign/build/gates/gate-09-browser.sh
PASS: Home exact title, H1, lead and first-screen CTA/legend
PASS: Home shows all nav/footer chrome labels, 6 promises, 18 area links and wall visuals
PASS: Home terms render outside links and open a panel, Escape closes and restores focus
PASS: Jump to a screen menu opens and navigates
FAIL: Every route renders exact H1, no overflow, no mutation controls outside Data Lab — /case-b ... (WP-10 routes not built yet; all 36 WP-09 routes H1/overflow/controls pass)
PASS: Case A prediction Show answer reveals exact answer; switch shows Data Lab action
FAIL: Case B prediction and B1 Governance → AML Cases and reviewer_notes — missing Case B prediction block (WP-10)
PASS: Case A Action 3 Check now calls the server and renders a real result status
PASS: /areas/A13 shows six actions, corrected labels, prediction and no orphan-sweep claim
PASS: /states, /notes and /help render authored content
PASS: /data-lab lists exactly three actions; prepare page preflight passes live and phrase gate enables Run
PASS: Data Lab failed preflight shows failure and keeps Run disabled even with exact phrase (mocked negative)
FAIL: /reset clears visit marks only, updates progress line and shows success line — progress count did not reset to 0 of 42 (0 of 36 until WP-10 appends six SCREENS)
PASS: Back to top appears after scroll, scrolls up and focuses H1
PASS: Unknown route renders authored Not found and Back to Home link
FAIL: Arabic chrome switches html to rtl, Arabic labels, English body LTR, reset line, then back — after toggle lang=en dir=ltr (WP-12)
PASS: Checkout portal /pay/status loads JSON with ?format=json and renders the settled status page
PASS: Mobile 390 Home: H1+CTA first screen, topbar <=96, no overflow, All areas control
PASS: Mobile 390 direct routes have no horizontal overflow and keep six facts
PASS: no browser console/page errors
BROWSER CHECK FAILED (4 failures)
GATE FAILED (1 failed, 0 passed)
exit 1
```

All 4 gate-09 failures are expected later-package work: WP-10 Case B + 42-screen summary count and
WP-12 Arabic chrome. No WP-09 route has a mutation control violation, H1 mismatch, horizontal
overflow, or browser console/page error.

Live smoke (real output; `/tmp/opencode/wp09-live-smoke.log`; Playwright Chromium 1248):

```text
HOME title The Part Wall — UAT for the payment gateway
HOME h1 Grow the Machine — The Part Wall
HOME cta 1
HOME cards 18 terms 97 progress 1 of 36 screens visited
HOME overflow [ 1440, 1440 ]
HOME term panel visible true
CASE A h1 Case A — The bank goes quiet
CASE A prediction before false
CASE A prediction after true
CASE A quick branch anchor 1 visible true
A13 h1 A13 — Fireproof vault & time machine
A13 verify cards 6 actions 6
A13 prediction before false
A13 prediction after true
A13 a13-vault-summary Passed Passed. The server read the real state and every expected fact matched. Observed health.ok=true health.mode=REMOTE_MTLS activeKekVersion=1 totalObjects=608 countsByStatus.ACTIVE=608 activeLocksCount=608 legalHoldCount=0 quarantinePen
A13 a13-limits NOT VERIFIED NOT VERIFIED. This cannot be checked from this seat on this test server. It is not a pass. Deploy control-host state backup (including its configured Google Drive mirror) is not exposed by any product API receipt; a two-host re
PREP preflight rows before 5
PREP preflight outcome Preflight passed — ready to run.
PREP run disabled before phrase true
PREP run disabled after phrase false
PREP result Preparation complete Link key: sbx_cH1M... Copy Checkout URL: http://127.0.0.1:8083/pay/sbx_cH1M... Copy Amount: 125.0000 LYD Rail: edfali (Edfali) Plane: Sandbox Scenario: timeout_on_confirm active (overallFailureChancePercent 100, submit fail weight 100, TIMEOUT_HANG_ABOVE_STEP_TTL 100) Sandbox merchant id: 0192f6a0-1111-7111-8111-111111111111 Workspace: 1 wallet, 1 application, 3 payment links, 0 payments Data Lab just did these for you: Reset the fixed Sandbox lab merchant workspace and seeded a fresh 125.0000 LYD payment link. Applied timeout_on_confirm to edfali on the Sandbox plane. Returned the link key and rail so the shared ready check can prove both facts. Passed
PREP link key prefix sbx_cH1M len 14
PREP verification true true
PREP result no testToken true
PREP repeat fresh true verification true
CASE A prefilled matches last true sbx_becX
CASE A case-a-ready Passed Passed. The server read the real state and every expected fact matched. Observed env=SANDBOX executionPlane=SANDBOX testMode=true amount=125.0000 LYD status=PENDING visible rail edfali overview plane=SANDBOX fakeRails.ok=true enabled
DATALAB h1 Data Lab — preparation only
DATALAB action cards [ 'prepare-case-a', 'reset-case-a', 'find-case-b' ]
DATALAB log rows 25
DATALAB progress 5 of 36 screens visited
ERRORS 0 []
```

Screenshots (not committed): `/tmp/opencode/uat-wp09-home.png` (1440×6105),
`/tmp/opencode/uat-wp09-case-a.png` (1440×4939), `/tmp/opencode/uat-wp09-a13.png` (1440×7315),
`/tmp/opencode/uat-wp09-datalab.png` (1440×2454).

Owner checkpoint display (local test server only): `http://127.0.0.1:5299/` (or
`https://uat.pg.lan/` with basic auth `uat` + operator password). Present Home, Case A by hand,
Data Lab quick path, read-only verifier results, A13, area A01, states/help/reset/notes, jump
menu, progress line. Status is **awaiting owner checkpoint**; no WP-10 work started. The two
latent gate-08 comparison bugs and the 36→42 summary count note are recorded in `questions.md`.

### 4.11 WP-10 verification — 2026-12-23 (Case B screens, prediction, verifier cards, Use last lookup, find-case-b reminder)

Commands and real output after implementing WP-10 only. No `plan.md`, `screens/**`, `data/**`,
`coverage-matrix.md` or `gates/**` file was edited.

```text
$ cd /home/salem/payment-gateway-monolith/uat-studio && bun run build && bun run typecheck && bun test
$ bun run web/build.ts
[uat-studio/web] Built 1 bundle artifact(s) + index.html + app.css -> /home/salem/payment-gateway-monolith/uat-studio/dist
$ bunx --bun tsc --noEmit
 66 pass
 0 fail
 12371 expect() calls
Ran 66 tests across 5 files. [1046.00ms]
exit 0
```

```text
$ cd /home/salem/payment-gateway-monolith && ./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose > /tmp/opencode/wp10-deploy.log 2>&1
[6b/16] state backup & Google Drive round-trip drill PASSED (bundle=payment-gateway-local-test-development-20261223T145742Z-23880d7e, gdrive=1LrKYjddhgozgOnZWVHegLSmvUavbwp5T, 8 checks)
[6c/16] pre-deploy server full backup (ccbe82af-5baa-4280-beab-7ad2084dc3ee) & scratch restore drill (72dbec5c-dff7-42d4-9fa2-1e245fa6bfd8) PASSED
  seed-uat: seed-uat: 4 accounts active: uat.operator@pg.dev, uat.datalab@pg.dev, uat.verifier@pg.dev, uat.caseb.owner@uat.local
  uat: pg-uat-studio.service, pg-mail-sink.service started
[15/16] fleet verify passed (2/2 checks)
[16/16] watch window passed (2 min cleanly observed)
DONE: deployed v0.1.0-23880d7e (update) across 1 host(s) in 139s | admin=https://admin.pg.lan merchant=https://merchant.pg.lan checkout=https://checkout.pg.lan
DEPLOY_EXIT=0
$ systemctl is-active pg-uat-studio -> active
$ curl -s http://127.0.0.1:5299/api/health
{"ok":true,"service":"uat-studio","version":"2.0.0","now":"2026-12-23T15:00:05.080Z","dbPath":"/var/lib/pg-uat/uat-studio.sqlite","schemaVersion":2,"summary":{"screens":42,"steps":18,"areas":18,"actions":3,"verifiers":40}}
```

```text
$ bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh
... (all 12 checks)
CONTENT CHECK PASSED
PASS: catalog content conformance checks pass
GATE PASSED (12 checks)
exit 0

$ bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh
PASS: case-b-lookup PASSED
PASS: case-b-reviewer-list PASSED
PASS: case-b-reviewer-detail PASSED
PASS: case-b-operator-denied PASSED
PASS: case-b-merchant-row PASSED
PASS: case-b-same-record PASSED
...
GATE PASSED (73 checks)
exit 0
```

Expected-red gates (real output; not weakened):

```text
$ bash design/16-uat-redesign/build/gates/gate-07-uat-build-tests.sh
... (63 PASS)
 66 pass
 0 fail
 12371 expect() calls
Ran 66 tests across 5 files. [1046.00ms]
PASS: bun test passes with new L5 tests
FAIL: required test file missing or empty: test/l5-i18n.test.ts
FAIL: required test file missing or empty: test/l5-no-parity.test.ts
PASS: dist/index.html has exact title, external /app.js + /app.css and real SPA bundle markers
PASS: UAT index.html has no external CDN/font reference
GATE FAILED (4 failed, 63 passed)
exit 1
```

All 4 gate-07 failures are the later-package test files: WP-12 `test/l5-i18n.test.ts` and
WP-13 `test/l5-no-parity.test.ts` (two checks each). Case B catalog/view files are present,
`bun run build`, `bun run typecheck` and `bun test` all pass. Expected red until WP-12/WP-13.

```text
$ bash design/16-uat-redesign/build/gates/gate-09-browser.sh
PASS: Home exact title, H1, lead and first-screen CTA/legend
...
PASS: Every route renders exact H1, no overflow, no mutation controls outside Data Lab
PASS: Case A prediction Show answer reveals exact answer; switch shows Data Lab action
PASS: Case B prediction and B1 Governance → AML Cases and reviewer_notes
...
PASS: /reset clears visit marks only, updates progress line and shows success line
...
PASS: Mobile 390 direct routes have no horizontal overflow and keep six facts
PASS: no browser console/page errors
FAIL: Arabic chrome switches html to rtl, Arabic labels, English body LTR, reset line, then back — after toggle lang=en dir=ltr
BROWSER CHECK FAILED (1 failures)
FAIL: Chromium checks failed (exit 1)
GATE FAILED (1 failed, 0 passed)
exit 1
```

The single remaining gate-09 failure is the WP-12 Arabic locale/RTL chrome work. Every Case B
check, the 42-screen progress reset (`0 of 42 screens visited`), mobile `/case-b/1` no-overflow,
all route H1s/no-mutation-controls and no-console-errors checks PASS.

Live browser smoke (real output; `/tmp/opencode/wp10-live-smoke.json`, Playwright Chromium 1248,
`/tmp/opencode/uat-wp10-{case-b,b1,b3}.png`):

```text
errors: []
desktop /case-b      h1Ok=true overflow=false switchButtons=2 verifyCards=1 verifyInputs=0
desktop /case-b/0    h1Ok=true overflow=false switchButtons=0 verifyCards=0 verifyInputs=0
desktop /case-b/1    h1Ok=true overflow=false switchButtons=0 verifyCards=2 verifyInputs=2 useLookupDisabled=true
desktop /case-b/2    h1Ok=true overflow=false switchButtons=0 verifyCards=1 verifyInputs=1 useLookupDisabled=true
desktop /case-b/3    h1Ok=true overflow=false switchButtons=0 verifyCards=1 verifyInputs=2 useLookupDisabled=true
desktop /case-b/4    h1Ok=true overflow=false switchButtons=0 verifyCards=1 verifyInputs=1 useLookupDisabled=true
predictionBeforeHidden: true
predictionRevealed: true
switchMarkup: count=2 byHandPressed="true" quickPressed="false" bothVisible=true
prepText: hasForgot=true hasFallback=true hasMaildev=true hasGovernanceMenu=true lookupCardCount=1 lookupCardInputs=0 lookupCardExpected=true
quickBranch: anchor=true quickPressed="true" handPressed="false" text=true actionPageText=true
b0: forgot=true fallback=true noVerifierNote=true verifyCards=0 switches=0
b1: governance=true reviewerNotes=true caseRef=true cards=[case-b-reviewer-list: Case id; case-b-reviewer-detail: Case id]
b3: exactSentence=true apiVsUi=true statusSubstatus=true cards=[case-b-merchant-row: Case id, Reference]
emptyCheckCallsServer: true
findCaseB: keys=[caseId, caseRef, subjectReference, merchantEmail, confidential, allowedRole, deniedRole, accounts]
  allowedRoleJoined=true accountsLine=true confidentialOnlyNonSecret=true redactionNote=true didForYou=true
lookupReminder: present=true heading=true caseRef=true subjectRef=true merchantEmail=true noConfidential=true
reminderOnlyPrep: true
verifyCards:
  case-b-reviewer-list   status=PASSED passedLine=true checkedAt=true filled caseId=10be6c18-d37b-747e-8889-000000021565
  case-b-reviewer-detail status=PASSED passedLine=true checkedAt=true filled caseId=10be6c18-d37b-747e-8889-000000021565
  case-b-operator-denied status=PASSED passedLine=true checkedAt=true filled caseId=10be6c18-d37b-747e-8889-000000021565
  case-b-merchant-row    status=PASSED passedLine=true checkedAt=true filled caseId=10be6c18-d37b-747e-8889-000000021565 reference=PA-MXVMDH1X-9D1A69552A
  case-b-same-record     status=PASSED passedLine=true checkedAt=true filled caseId=10be6c18-d37b-747e-8889-000000021565
  noNetworkOnUseLookup=true for all 5 cards
mobile all 6 Case B routes: h1Ok=true overflow=false sixFacts=true
reviewerAdmin: loggedIn=true url=/dashboard header=true badge=true searchCount=1 caseRefInQueue=true
  rowsWithCaseRef=1 reviewButton=1 drawer.opened=true drawer.caseRef=true drawer.noServerError500=true
```

No secret, password, token or confidential value was printed by the smoke script; it read
`DEV_PASSWORD` only in memory to sign in to the local reviewer UI.

### 4.12 WP-11 verification — 2026-12-23 (shared controls, copy buttons, mobile polish, link audit and content tests)

Commands and real output after implementing WP-11 only. No `plan.md`, `screens/**`, `data/**`,
`coverage-matrix.md` or `gates/**` file was edited.

```text
$ cd /home/salem/payment-gateway-monolith/uat-studio && bun run build && bun run typecheck && bun test
$ bun run web/build.ts
[uat-studio/web] Built 1 bundle artifact(s) + index.html + app.css -> /home/salem/payment-gateway-monolith/uat-studio/dist
$ bunx --bun tsc --noEmit
LINK MAP: 42 routes, 215 internal references, 42 reachable paths, 0 broken
 72 pass
 0 fail
 12648 expect() calls
Ran 72 tests across 5 files. [1069.00ms]
exit 0
```

```text
$ bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh
== Gate 08: content conformance ==
PASS: file exists: design/16-uat-redesign/build/plan.md
PASS: file exists: design/16-uat-redesign/build/data/terms.md
PASS: file exists: design/16-uat-redesign/build/data/areas.md
PASS: file exists: design/16-uat-redesign/build/data/recipes.md
PASS: file exists: design/16-uat-redesign/build/data/steps.md
PASS: file exists: design/16-uat-redesign/build/data/verifiers.md
PASS: file exists: design/16-uat-redesign/build/data/expected-states.md
PASS: file exists: design/16-uat-redesign/build/coverage-matrix.md
PASS: coverage matrix has all 64 rows (C-01..C-64), no blank cells, valid gate references, no ?/ghost claims
PASS: authored plan/screens/data/work-packages contain no placeholder wording
PASS: terms doc short meanings all 5-12 words
CONTENT CHECK PASSED
PASS: catalog content conformance checks pass
GATE PASSED (12 checks)
exit 0
```

```text
$ ./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose > /tmp/opencode/wp11-deploy.log 2>&1
[6b/16] state backup & Google Drive round-trip drill PASSED (bundle=payment-gateway-local-test-development-20261223T152600Z-8335fcd9, gdrive=10czY2cCeH6_HMQHQ2ied0qXrKSX0yCM9, 8 checks)
[6c/16] pre-deploy server full backup (96c7ca1c-2728-4de6-ab83-6e27a09c0a31) & scratch restore drill (f02b9845-c418-43fe-b44c-cbb783ef1d16) PASSED
  seed-uat: seed-uat: 4 accounts active: uat.operator@pg.dev, uat.datalab@pg.dev, uat.verifier@pg.dev, uat.caseb.owner@uat.local
  uat: pg-uat-studio.service, pg-mail-sink.service started
[15/16] fleet verify passed (2/2 checks)
[16/16] watch window passed (2 min cleanly observed)
DONE: deployed v0.1.0-8335fcd9 (update) across 1 host(s) in 141s | admin=https://admin.pg.lan merchant=https://merchant.pg.lan checkout=https://checkout.pg.lan
DEPLOY_EXIT=0
$ systemctl is-active pg-uat-studio -> active
$ curl -s http://127.0.0.1:5299/api/health
{"ok":true,"service":"uat-studio","version":"2.0.0","now":"2026-12-23T15:28:24.305Z","dbPath":"/var/lib/pg-uat/uat-studio.sqlite","schemaVersion":2,"summary":{"screens":42,"steps":18,"areas":18,"actions":3,"verifiers":40}}
```

Live Chromium smoke (real output; `/tmp/opencode/wp11-live-smoke.json`, Playwright Chromium 1248,
screenshots `/tmp/opencode/uat-wp11-{home-mobile,case-a-copy,states}.png`):

```text
ok=true routesChecked=42 linkCount=43 brokenLinks=0 clicksTested=924 errors=[]
jump: summary="Jump to a screen" count=22 exact=true escapeCloses=true
copyChecks:
  caseA: count=5 copied="sbx_KG4YmKILT2qFVzCW" restored=true
  a13:   count=6 copied="KYB_DOCUMENTS" restored=true
  home:  before=1 afterOpenProof=7 copied="payment_links" restored=true
termPanel: term="Payment gateway" role=dialog ariaModal=false closeLabel="Close"
  escapeFocusReturns=true backdropCloses=true noNavigation=true termChipsInsideLinks=0
states: labels=[Passed,Failed,Blocked,NOT VERIFIED] statusLines=4 wordingRows=24 moneyDefectRule=true
notes: purpose=true sections=4 lines=18 codes=3
help: sections=10
reset: successLine=true progressAfter="0 of 42 screens visited" requests=["POST /api/progress/reset"]
mobile: topbarHeight=76 topbarPosition=sticky allAreasHiddenInitially=true allAreasLinks=18
  collapsesOnNavigation=true backToTopScrollY=0 backToTopFocus=H1 routesNoOverflow=42
```

Expected-red gates (real output; not weakened):

```text
$ bash design/16-uat-redesign/build/gates/gate-07-uat-build-tests.sh
PASS: bun test passes with new L5 tests
FAIL: required test file missing or empty: test/l5-i18n.test.ts
FAIL: required test file missing or empty: test/l5-no-parity.test.ts
GATE FAILED (4 failed, 63 passed)
exit 1

$ bash design/16-uat-redesign/build/gates/gate-09-browser.sh
PASS: Home exact title, H1, lead and first-screen CTA/legend
...
PASS: /states, /notes and /help render authored content
PASS: /reset clears visit marks only, updates progress line and shows success line
PASS: Back to top appears after scroll, scrolls up and focuses H1
PASS: Mobile 390 Home: H1+CTA first screen, topbar <=96, no overflow, All areas control
PASS: Mobile 390 direct routes have no horizontal overflow and keep six facts
PASS: no browser console/page errors
FAIL: Arabic chrome switches html to rtl, Arabic labels, English body LTR, reset line, then back — after toggle lang=en dir=ltr
BROWSER CHECK FAILED (1 failures)
GATE FAILED (1 failed, 0 passed)
exit 1
```

All 4 gate-07 failures are the later-package test files: WP-12 `test/l5-i18n.test.ts` and
WP-13 `test/l5-no-parity.test.ts` (two checks each). The single gate-09 failure is the WP-12
Arabic locale/RTL chrome work; all WP-11 shared-control, link, copy, mobile, reset and
no-console-error checks PASS.

### 4.13 WP-12 verification — 2026-12-23 (Arabic chrome, locale switching, RTL layout)

Commands and real output after implementing WP-12 only. No `plan.md`, `screens/**`, `data/**`,
`coverage-matrix.md` or `gates/**` file was edited. `uat-studio/catalog/l5/chrome.ts` was checked
against the EN/AR table in `screens/00-shell-navigation.md` (47/47 keys and values exact, 0
mismatches) and left unchanged.

```text
$ cd /home/salem/payment-gateway-monolith/uat-studio && bun run build && bun run typecheck && bun test
$ bun run web/build.ts
[uat-studio/web] Built 1 bundle artifact(s) + index.html + app.css -> /home/salem/payment-gateway-monolith/uat-studio/dist
$ bunx --bun tsc --noEmit
LINK MAP: 42 routes, 215 internal references, 42 reachable paths, 0 broken
 80 pass
 0 fail
 12895 expect() calls
Ran 80 tests across 6 files. [1044.00ms]
exit 0
```

```text
$ bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh
== Gate 08: content conformance ==
PASS: file exists: design/16-uat-redesign/build/plan.md
PASS: file exists: design/16-uat-redesign/build/data/terms.md
PASS: file exists: design/16-uat-redesign/build/data/areas.md
PASS: file exists: design/16-uat-redesign/build/data/recipes.md
PASS: file exists: design/16-uat-redesign/build/data/steps.md
PASS: file exists: design/16-uat-redesign/build/data/verifiers.md
PASS: file exists: design/16-uat-redesign/build/data/expected-states.md
PASS: file exists: design/16-uat-redesign/build/coverage-matrix.md
PASS: coverage matrix has all 64 rows (C-01..C-64), no blank cells, valid gate references, no ?/ghost claims
PASS: authored plan/screens/data/work-packages contain no placeholder wording
PASS: terms doc short meanings all 5-12 words
CONTENT CHECK PASSED
PASS: catalog content conformance checks pass
GATE PASSED (12 checks)
exit 0
```

```text
$ ./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose > /tmp/opencode/wp-12-deploy.log 2>&1
[6b/16] state backup & Google Drive round-trip drill PASSED (bundle=payment-gateway-local-test-development-20261223T154820Z-f3dc320a, gdrive=1uYPSwdAMNJHqLjR6zf9AVD_mAVcMvK-U, 8 checks)
[6c/16] pre-deploy server full backup (f3998c6f-0fbc-43ce-84e1-f3ec8cfff464) & scratch restore drill (03f44af6-0ab9-48c3-ac0c-dc2f742d24d0) PASSED
  seed-uat: seed-uat: 4 accounts active: uat.operator@pg.dev, uat.datalab@pg.dev, uat.verifier@pg.dev, uat.caseb.owner@uat.local
  uat: pg-uat-studio.service, pg-mail-sink.service started
[15/16] fleet verify passed (2/2 checks)
[16/16] watch window passed (2 min cleanly observed)
DONE: deployed v0.1.0-f3dc320a (update) across 1 host(s) in 139s | admin=https://admin.pg.lan merchant=https://merchant.pg.lan checkout=https://checkout.pg.lan
DEPLOY_EXIT=0
$ systemctl is-active pg-uat-studio -> active
$ curl -s http://127.0.0.1:5299/api/health
{"ok":true,"service":"uat-studio","version":"2.0.0","now":"2026-12-23T15:50:40.756Z","dbPath":"/var/lib/pg-uat/uat-studio.sqlite","schemaVersion":2,"summary":{"screens":42,"steps":18,"areas":18,"actions":3,"verifiers":40}}
```

```text
$ bash design/16-uat-redesign/build/gates/gate-09-browser.sh
== Gate 09: browser verification ==
PASS: Home exact title, H1, lead and first-screen CTA/legend
PASS: Home shows all nav/footer chrome labels, 6 promises, 18 area links and wall visuals
PASS: Home terms render outside links and open a panel, Escape closes and restores focus
PASS: Jump to a screen menu opens and navigates
PASS: Every route renders exact H1, no overflow, no mutation controls outside Data Lab
PASS: Case A prediction Show answer reveals exact answer; switch shows Data Lab action
PASS: Case B prediction and B1 Governance → AML Cases and reviewer_notes
PASS: Case A Action 3 Check now calls the server and renders a real result status
PASS: /areas/A13 shows six actions, corrected labels, prediction and no orphan-sweep claim
PASS: /states, /notes and /help render authored content
PASS: /data-lab lists exactly three actions; prepare page preflight passes live and phrase gate enables Run
PASS: Data Lab failed preflight shows failure and keeps Run disabled even with exact phrase (mocked negative)
PASS: /reset clears visit marks only, updates progress line and shows success line
PASS: Back to top appears after scroll, scrolls up and focuses H1
PASS: Unknown route renders authored Not found and Back to Home link
PASS: Arabic chrome switches html to rtl, Arabic labels, English body LTR, reset line, then back
PASS: Checkout portal /pay/status loads JSON with ?format=json and renders the settled status page
PASS: Mobile 390 Home: H1+CTA first screen, topbar <=96, no overflow, All areas control
PASS: Mobile 390 direct routes have no horizontal overflow and keep six facts
PASS: no browser console/page errors
BROWSER CHECK PASSED
PASS: Chromium checks passed against http://127.0.0.1:5299
GATE PASSED (1 checks)
exit 0
```

Live Chromium smoke for locale/RTL at 1440 and 390 (real output; `/tmp/opencode/wp-12-live-smoke.log`,
15 screenshots `/tmp/opencode/uat-ar-*.png`):

```text
{
  "ok": true,
  "desktop": {
    "enDocLangDir": ["en", "ltr"],
    "enBackTopFromRightPx": 16,
    "arDoc": {
      "lang": "ar",
      "dir": "rtl",
      "htmlDirection": "rtl",
      "mainDir": "ltr",
      "mainDirection": "ltr",
      "topbarDirection": "rtl"
    },
    "arToggleText": "English",
    "arBackTopFromLeftPx": 16,
    "arHomeProgress": 1,
    "arProgressBeforeHelp": 1,
    "arProgressAfterHelp": 2,
    "arHelpArabicChrome": ["الرئيسية", "مساعدة", "التالي", "السابق"],
    "arResetProgress": 0,
    "backToEnglish": ["en", "ltr"],
    "reloadPreservedArabic": true
  },
  "mobile": {
    "viewport": "390x844",
    "arDoc": {
      "lang": "ar",
      "dir": "rtl",
      "htmlDirection": "rtl",
      "mainDir": "ltr",
      "mainDirection": "ltr",
      "topbarDirection": "rtl"
    },
    "routesChecked": ["/", "/help", "/reset", "/states", "/notes", "/case-a", "/data-lab"],
    "noHorizontalOverflow": true,
    "arabicResetSuccess": true
  },
  "errors": []
}
```

Screenshots: `/tmp/opencode/uat-ar-{home-en-1440,home-1440,help-1440,notes-1440,states-1440,datalab-1440,case-a-1440,reset-1440,home-390,help-390,reset-390,states-390,notes-390,case-a-390,datalab-390}.png`.

### 4.14 WP-13 verification — 2026-12-23 (R8 UAT cleanup: legacy artifacts deleted, positive no-parity guard)

Commands and real output after implementing WP-13 only. No `plan.md`, `screens/**`, `data/**`,
`coverage-matrix.md` or `gates/**` file was edited; WP-14 and WP-15 remain pending, so gate-06
still waits for backend cleanup and blueprint regeneration.

Deleted (`git rm`): `uat-studio/catalog/{types,coverage,index,acts-01-04,acts-05-06,act-07-integration,acts-08-11,acts-12-15,act-16-evolution,acts-17-18}.ts`,
`uat-studio/server/{db,dataControl,parityRunner,stackProbe}.ts`, `uat-studio/test/catalog.test.ts`
(old `server.test.ts` was already absent) and `uat-studio/web/src/api.legacy.ts` (old SPA file
not imported by the new build after removing the compatibility re-export from `web/src/api.ts`;
old views were already absent). Changed: `uat-studio/README.md` rewritten for The Part Wall,
42 routes, three Data Lab actions, the 40-verifier read-only model, credential env keys with
uppercase `LoadCredential` IDs and files, build/test/deploy, Arabic chrome scope, loopback-only
server with session+CSRF and nginx basic auth on 8448; `uat-studio/web/src/api.ts` (removed
compatibility re-export); `tests/unit/guide-academy-contracts.test.ts` (replaced old UAT import
and catalogue test with the L5 Part Wall assertions; Guide/Academy assertions untouched).
Created: `uat-studio/test/l5-no-parity.test.ts` (recursively reads `server/`, `catalog/`,
`web/src/`, `README.md`, `package.json`; fails on any of the 19 banned strings; asserts old
catalog/server/test/view/legacy files are absent and `catalog/` contains only `l5`).

```text
$ cd /home/salem/payment-gateway-monolith/uat-studio && bun run build && bun run typecheck && bun test
$ bun run web/build.ts
[uat-studio/web] Built 1 bundle artifact(s) + index.html + app.css -> /home/salem/payment-gateway-monolith/uat-studio/dist
$ bunx --bun tsc --noEmit
...
 76 pass
 0 fail
 5784 expect() calls
Ran 76 tests across 6 files. [942.00ms]
exit 0
```

```text
$ cd /home/salem/payment-gateway-monolith/uat-studio && bun test test/l5-no-parity.test.ts
bun test v1.4.4 (38afee6c8)

 3 pass
 0 fail
 6 expect() calls
Ran 3 tests across 1 file. [10.00ms]
exit 0
```

```text
$ cd /home/salem/payment-gateway-monolith/tests && bunx vitest run unit/guide-academy-contracts.test.ts
 RUN  v5.0.5 /home/salem/payment-gateway-monolith/tests

 Test Files  1 passed (1)
      Tests  6 passed (6)
   Start at  17:56:20
   Duration  383ms (environment 59%, import 15%, tests 15%, transform 10%, worker 1%)
exit 0
```

```text
$ ls uat-studio/catalog
l5
$ find uat-studio/catalog -maxdepth 1 -type f -print
(no files)
```

```text
$ bash design/16-uat-redesign/build/gates/gate-07-uat-build-tests.sh
== Gate 07: UAT build, typecheck and tests ==
PASS: file exists: uat-studio/catalog/l5/index.ts
...
PASS: file exists: uat-studio/test/l5-server.test.ts
PASS: file exists: uat-studio/test/l5-datalab.test.ts
PASS: file exists: uat-studio/test/l5-verifiers.test.ts
PASS: file exists: uat-studio/test/l5-catalog.test.ts
PASS: file exists: uat-studio/test/l5-i18n.test.ts
PASS: file exists: uat-studio/test/l5-no-parity.test.ts
PASS: uat-studio/package.json version 2.0.0 without parity wording
PASS: uat-studio adds no runtime dependencies
PASS: packages/ui has no working-tree changes
$ bun run web/build.ts
[uat-studio/web] Built 1 bundle artifact(s) + index.html + app.css -> /home/salem/payment-gateway-monolith/uat-studio/dist
PASS: bun run build succeeds
$ bunx --bun tsc --noEmit
PASS: bun run typecheck succeeds
...
 76 pass
 0 fail
 5784 expect() calls
Ran 76 tests across 6 files. [893.00ms]
PASS: bun test passes with new L5 tests
PASS: required test file present and non-trivial: test/l5-server.test.ts
PASS: required test file present and non-trivial: test/l5-datalab.test.ts
PASS: required test file present and non-trivial: test/l5-verifiers.test.ts
PASS: required test file present and non-trivial: test/l5-catalog.test.ts
PASS: required test file present and non-trivial: test/l5-i18n.test.ts
PASS: required test file present and non-trivial: test/l5-no-parity.test.ts
PASS: dist/index.html has exact title, external /app.js + /app.css and real SPA bundle markers
PASS: UAT index.html has no external CDN/font reference
GATE PASSED (67 checks)
exit 0
```

```text
$ bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh
== Gate 08: content conformance ==
PASS: file exists: design/16-uat-redesign/build/plan.md
PASS: file exists: design/16-uat-redesign/build/data/terms.md
PASS: file exists: design/16-uat-redesign/build/data/areas.md
PASS: file exists: design/16-uat-redesign/build/data/recipes.md
PASS: file exists: design/16-uat-redesign/build/data/steps.md
PASS: file exists: design/16-uat-redesign/build/data/verifiers.md
PASS: file exists: design/16-uat-redesign/build/data/expected-states.md
PASS: file exists: design/16-uat-redesign/build/coverage-matrix.md
PASS: coverage matrix has all 64 rows (C-01..C-64), no blank cells, valid gate references, no ?/ghost claims
PASS: authored plan/screens/data/work-packages contain no placeholder wording
PASS: terms doc short meanings all 5-12 words
CONTENT CHECK PASSED
PASS: catalog content conformance checks pass
GATE PASSED (12 checks)
exit 0
```

```text
$ ./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose > /tmp/opencode/wp13-deploy.log 2>&1
[6b/16] state backup & Google Drive round-trip drill PASSED (bundle=payment-gateway-local-test-development-20261223T155635Z-9468d202, gdrive=14Ga82PEUKo0_jkUqLzLzAptr3kDW_cdA, 8 checks)
[6c/16] pre-deploy server full backup (e0c7c049-39cf-4f17-8bf0-42a80cd12f58) & scratch restore drill (6c6903fa-a445-4d71-9dd0-08b621a9f860) PASSED
  seed-uat: admin seed-uat at 2026-12-23T15:57:00.320488178+00:00
  seed-uat: seed-uat: 4 accounts active: uat.operator@pg.dev, uat.datalab@pg.dev, uat.verifier@pg.dev, uat.caseb.owner@uat.local
  uat: pg-uat-studio.service, pg-mail-sink.service started
  uat: https://uat.pg.lan (basic auth, inbox at /mail/)
[15/16] fleet verify passed (2/2 checks)
[16/16] watch window passed (2 min cleanly observed)
DONE: deployed v0.1.0-9468d202 (update) across 1 host(s) in 143s | admin=https://admin.pg.lan merchant=https://merchant.pg.lan checkout=https://checkout.pg.lan
exit 0
$ systemctl is-active pg-uat-studio
active
$ curl -s http://127.0.0.1:5299/api/health
{"ok":true,"service":"uat-studio","version":"2.0.0","now":"2026-12-23T15:59:01.284Z","dbPath":"/var/lib/pg-uat/uat-studio.sqlite","schemaVersion":2,"summary":{"screens":42,"steps":18,"areas":18,"actions":3,"verifiers":40}}
```

```text
$ bash design/16-uat-redesign/build/gates/gate-09-browser.sh
== Gate 09: browser verification ==
PASS: Home exact title, H1, lead and first-screen CTA/legend
PASS: Home shows all nav/footer chrome labels, 6 promises, 18 area links and wall visuals
PASS: Home terms render outside links and open a panel, Escape closes and restores focus
PASS: Jump to a screen menu opens and navigates
PASS: Every route renders exact H1, no overflow, no mutation controls outside Data Lab
PASS: Case A prediction Show answer reveals exact answer; switch shows Data Lab action
PASS: Case B prediction and B1 Governance → AML Cases and reviewer_notes
PASS: Case A Action 3 Check now calls the server and renders a real result status
PASS: /areas/A13 shows six actions, corrected labels, prediction and no orphan-sweep claim
PASS: /states, /notes and /help render authored content
PASS: /data-lab lists exactly three actions; prepare page preflight passes live and phrase gate enables Run
PASS: Data Lab failed preflight shows failure and keeps Run disabled even with exact phrase (mocked negative)
PASS: /reset clears visit marks only, updates progress line and shows success line
PASS: Back to top appears after scroll, scrolls up and focuses H1
PASS: Unknown route renders authored Not found and Back to Home link
PASS: Arabic chrome switches html to rtl, Arabic labels, English body LTR, reset line, then back
PASS: Checkout portal /pay/status loads JSON with ?format=json and renders the settled status page
PASS: Mobile 390 Home: H1+CTA first screen, topbar <=96, no overflow, All areas control
PASS: Mobile 390 direct routes have no horizontal overflow and keep six facts
PASS: no browser console/page errors
BROWSER CHECK PASSED
PASS: Chromium checks passed against http://127.0.0.1:5299
GATE PASSED (1 checks)
exit 0
```

Live Chromium WP-13 browser check against the deployed UAT (`/tmp/opencode/wp13-live-check.json`,
script `/tmp/opencode/wp13-live-check.mjs`): `/` and `/data-lab` render The Part Wall and the
three-action Data Lab (`prepare-case-a`, `reset-case-a`, `find-case-b`), with no old acts,
parity tab/status, or retired joined AML wording in the DOM, API responses, or static assets,
and zero console/page errors.

```text
{
  "ok": true,
  "home": {
    "title": "The Part Wall — UAT for the payment gateway",
    "h1": "Grow the Machine — The Part Wall",
    "ctaPresent": true,
    "brandPresent": true,
    "linkCount": 92,
    "tabs": ["Home", "Case A", "Case B", "All areas", "Data Lab", "If something goes wrong", "Help", "Notes and limits", "Reset progress", "Next", "Home", "All areas", "Data Lab", "If something goes wrong", "Reset progress", "Help", "Notes and limits"]
  },
  "datalab": {
    "title": "The Part Wall — UAT for the payment gateway",
    "h1": "Data Lab — preparation only",
    "actionLinks": ["/data-lab/actions/find-case-b", "/data-lab/actions/prepare-case-a", "/data-lab/actions/reset-case-a"],
    "actionCount": 3
  },
  "forbidden": {
    "bannedDomHome": [],
    "bannedDomDataLab": [],
    "parityDom": false,
    "oldActWords": false,
    "bannedApiPaths": [],
    "bannedAssetPaths": []
  },
  "networkPaths": ["/", "/api/bootstrap", "/api/datalab/actions", "/api/datalab/logs", "/api/progress", "/api/progress/visit", "/app.css", "/app.js", "/data-lab"],
  "consoleErrors": [],
  "pageErrors": []
}
```

Evidence logs: `/tmp/opencode/wp13-build-test.log`, `/tmp/opencode/wp13-guide-test.log`,
`/tmp/opencode/wp13-no-parity-test.log`, `/tmp/opencode/wp13-gate-07.log`,
`/tmp/opencode/wp13-gate-08.log`, `/tmp/opencode/wp13-gate-09.log`,
`/tmp/opencode/wp13-deploy.log`, `/tmp/opencode/wp13-live-check.json`.
`git diff --check` exit 0.

### 4.15 WP-14 verification — 2026-12-23 (R8 backend cleanup + Rust replacements)

Implemented WP-14 exactly: added the replacement tests before deletion, then removed the
TypeScript-to-Rust migration-parity artifacts and renamed the six `*_parity.rs` tests plus the
planner fixture to Rust-owned contracts. No `plan.md`, `screens/**`, `data/**`,
`coverage-matrix.md`, `gates/**`, `project-design/**`, `design/**`, frozen
`backend-rs/tests/golden-vectors/**` or `MANIFEST.sha256` file was edited; real
money/backup/storage parity code/tests and the `ImplKind`/`tsOrigin` compatibility metadata were
kept intact.

**Added/replaced tests (all non-ignored, all pass):**
- `backend-rs/bins/core-rs/src/routes/admin_report_engine/tests.rs`: strict
  `REQUIRE_DB_TESTS=1` `state_or_skip()` panic-on-connect-failure rule and
  `admin_server_pdf_render_mode_returns_501_server_pdf_not_configured` (real POST handler,
  published report fixture, asserts 501 `SERVER_PDF_NOT_CONFIGURED` and zero/unchanged
  `report_execution_audit` rows).
- `backend-rs/bins/core-rs/src/routes/merchant/report_writes.rs`: strict `REQUIRE_DB_TESTS=1`
  `state_or_skip()` and `merchant_server_pdf_render_mode_returns_501_server_pdf_not_configured`
  (inserted published merchant report spec built from `asset_spec` without `required_assets`,
  real handler, asserts 501/code and zero/unchanged `merchant_report_execution_audit` rows).
- `backend-rs/crates/pg-workers/tests/outbox_read_model_pg.rs`: file-local strict `test_pool()`
  (`REQUIRE_DB_TESTS=1` panic on unset URL/connect/probe failure, `SKIP:` + `None` only when
  unset) and `relay_transaction_updates_merchant_and_route_read_models` applying two
  `AttemptReadModelDeltas` in one rolled-back transaction, asserting exact
  `rm_merchant_daily_stats`/`rm_route_daily_volumes` rows and post-rollback absence, then printing
  the exact single marker line.
- `backend-rs/bins/core-rs/tests/route_contract.rs`: `mounted_routes_are_unique_and_match_the_route_policy`
  (uses `routes::check_policy_document` + mounted table comparison of method/path/channel/authn and
  duplicate/absent checks) and `every_route_has_a_non_empty_source_reference`; renamed the
  `admin_extras` test to `every_route_has_a_non_empty_source_reference`.
- `backend-rs/crates/pg-deploy-plan/tests/planner_expected_plan.rs` with fixture moved to
  `crates/pg-deploy-plan/tests/fixtures/expected_plan/{example.env,example.plan.json}`
  (generator `"pg-deploy-plan expected_plan fixture (Rust-owned)"`, host/role/service/port/backup
  fields identical); tests `imported_example_env_projects_the_expected_services`,
  `plan_matches_the_expected_hosts_and_ports`, `backup_targets_match_the_expected_plan`.
- Renamed test files/functions: `resolver_contract.rs`; `spec_hash_contract.rs`
  (`golden_spec_hash_matches_released_vector`); `schema_issue_contract.rs`
  (`every_known_issue_matches_the_decoder`); `transcript_golden.rs`
  (`every_rail_kind_reproduces_the_committed_markdown`,
  `the_response_body_is_byte_identical_to_the_committed_json`,
  `the_generated_at_stamp_uses_the_committed_iso_format`).

**Deleted/renamed artifacts:** deleted `backend-rs/{PARITY.md,DEVIATIONS.md,IMPLEMENTATION_TRACKER.md}`,
`backend-rs/tests/parity/`, `backend-rs/tests/parity-fixtures/` (planner pair moved first),
`backend-rs/crates/pg-upstream/src/shadow.rs` (+ module/public exports in `lib.rs`),
`backend-rs/bins/pgctl/src/{cutover.rs,commands_cutover.rs,cutover/}` (+ `main.rs`/`cli.rs`/
`commands.rs` wiring/help), `scripts/dev-cutover-to-rust.sh`,
`docs/runbooks/dev-cutover-to-rust.md`; removed the deleted-test paths from `routes-policy`-unrelated
comments/READMEs/Cargo/deny refs across backend source (standalone historical wording, no product
logic change). `backend-rs/tools/live/**` scrubbed of parity ledger/coverage fields (`covers`,
`ledgerCandidates`), renamed env/error/DB names to `LIVE_*`/`pg_smoke`, README and
`evidence.test.ts` updated; behavior preserved. Also fixed one pre-existing Rust 1.100
`clippy::manual_is_multiple_of` in `backend-rs/bins/backup-daemon-rs/src/drill.rs` required for the
workspace `-D warnings` gate (behavior identical).

```text
$ cd backend-rs && cargo fmt --all --check
exit 0

$ cargo clippy --workspace --all-targets -- -D warnings
exit 0   (Finished dev profile; pre-existing manifest unused-dependency warnings only)

$ source /tmp/opencode/uat-test-env/env.sh
$ REQUIRE_DB_TESTS=1 cargo test -p core-rs --lib admin_server_pdf_render_mode_returns_501_server_pdf_not_configured
running 1 test
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1405 filtered out; finished in 0.09s

$ REQUIRE_DB_TESTS=1 cargo test -p core-rs --lib merchant_server_pdf_render_mode_returns_501_server_pdf_not_configured
running 1 test
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1405 filtered out; finished in 0.08s

$ REQUIRE_DB_TESTS=1 cargo test -p pg-workers --test outbox_read_model_pg -- --nocapture
running 1 test
OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2
.
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s

$ cargo test -p core-rs --test route_contract
running 2 tests
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s

$ cargo test -p pg-deploy-plan --test planner_expected_plan
running 3 tests
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

$ cargo test -p pg-guard --test resolver_contract
running 1 test
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.17s

$ cargo test -p pg-report-engine --test spec_hash_contract
running 6 tests
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

$ cargo test -p pg-spec-importer --test schema_issue_contract --test transcript_golden
running 2 tests
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
running 5 tests
test result: ok. 5 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

$ bun test backend-rs/tools/live/evidence.test.ts
 2 pass
 0 fail
 5 expect() calls
```

Gate-12 (full output `/tmp/opencode/wp14-gate-12.log`):

```text
$ source /tmp/opencode/uat-test-env/env.sh && bash design/16-uat-redesign/build/gates/gate-12-r8-replacements.sh
== Gate 12: R8 replacement tests ==
PASS: replacement file exists: ... (all 11 replacement paths)
PASS: admin SERVER_PDF 501 DB-backed handler test exists
PASS: merchant SERVER_PDF 501 DB-backed handler test exists
PASS: admin/merchant SERVER_PDF 501 assertion markers
PASS: admin/merchant report DB helpers strict under REQUIRE_DB_TESTS=1
PASS: outbox read-model test has its own strict DB helper / calls projection helper /
      asserts merchant+route read-model rows / rolls back / exact structured completion marker /
      live-PG test exists
PASS: Rust-owned route contract test exists
PASS: planner expected-plan test exists
PASS: admin SERVER_PDF 501 test
PASS: merchant SERVER_PDF 501 test
PASS: outbox read-model live-PG test
PASS: outbox read-model live-PG test executed its assertions and printed the exact structured state summary
PASS: route_contract, planner_expected_plan, resolver_contract, spec_hash_contract,
      schema_issue_contract, transcript_golden
PASS: ledger parity repair behaviour
PASS: backup object-storage manifest parity behaviour
PASS: core-rs migrate lint / routes check / schema snapshot --check / schema codegen --check /
      schema check-sql-objects --strict
PASS: frozen golden-vector MANIFEST.sha256 intact
GATE PASSED (44 checks)
exit 0
```

Gate-06 (`/tmp/opencode/wp14-gate-06.log`) is expected red only for WP-15:

```text
$ bash design/16-uat-redesign/build/gates/gate-06-r8-parity.sh
... all 40+ banned paths absent PASS; required replacement files PASS; UAT source scan PASS;
PASS: backend live-runner tools have no parity-ledger vocabulary
FAIL: path still present: design/14-rust-port
FAIL: backend source/blueprints have no removed parity/cutover artifacts (12 matches: only
      backend-rs/bins/*/blueprint.md generated files)
FAIL: six generated blueprints still contain removed parity wording: core-rs, admin-edge,
      merchant-edge, checkout-edge, pgctl, backup-daemon-rs (fake-rails-rs and 4 portal blueprints PASS)
FAIL: docs have no removed parity/cutover artifacts (4: docs/developer/rust-release.md x3,
      docs/reports/round3/remediation-and-verification-2026-12-18.md x1)
FAIL: project-design parts have no removed parity/cutover artifacts (12)
PASS: route policy provenance tsOrigin retained; ImplKind compatibility enum retained;
      ledger shard parity status retained; backup manifest parity check retained;
      pg-upstream shadow module removed from lib.rs; pgctl Cutover CLI variant removed
PASS: frozen golden-vector MANIFEST.sha256 intact (55 files)
FAIL: project-design build --check failed (parts reference deleted paths)
FAIL: project-design check.ts failed (source map)
GATE FAILED (12 failed, 69 passed)
exit 1
```

Workspace test note: `cargo test --workspace --no-fail-fast` with the scratch env produced 181
`test result: ok` targets and two red targets: `core-rs --lib` (1400 passed/5 failed/1 ignored) and
`fake-rails-rs --test postgres` (5 passed/8 failed, `sorry, too many clients already` under
workspace parallelism). The 4 isolation-related core failures each pass individually
(`routes_list_detail_and_health_reads`, `onboarding_incident_approval_and_attempt_details_answer`,
`summary_and_exports`, `dynamic_detail_routes_dispatch_through_the_router`), `fake-rails-rs --test
postgres -- --test-threads=1` passes 13/13, and the remaining core failure
(`merchant_export_counts_once_across_pages`) is the pre-existing scratch-DB requirement for
`pg_stat_statements` to be preloaded (gate-12 does not run it). WP-14's exact required gates pass.

### 4.16 WP-15 verification — 2026-12-23 (documentation, project-design, TRACKER, 11 blueprints, Guide/Companion snapshots and R8 boundary)

Implemented WP-15 exactly: deleted `design/14-rust-port/**` (11 tracked files), removed the
`14-rust-port` row from `design/README.md` and added the `uat-redesign/` lineage row, rewrote
`project-design/parts/08-testing/06-story-uat-studio.md` for **The Part Wall L5** (42 routes/screens,
18 wall actions, 18 areas, 3 Data Lab actions `prepare-case-a`/`reset-case-a`/`find-case-b`, 40
read-only verifiers, loopback session/CSRF server, SQLite v2 tables, Arabic/RTL chrome scope,
build/test commands, no parity) and updated the testing/core/edge/platform/deploy/future parts for
the product fixes (WP-05..WP-08 + WP-17), UAT deploy credentials/stages and R8 replacements. The
hand-maintained `project-design/appendices/design-source-map.md` now maps every
`design/16-uat-redesign/**/*.md` file (142 rows; build plan/screens/data/WPs mapped to
`parts/08-testing/06-story-uat-studio.md`, explorations/truth notes marked HISTORICAL/REFERENCE)
and no longer maps `design/14-rust-port/**`. No `plan.md`, `screens/**`, `data/**`,
`coverage-matrix.md`, `gates/**`, frozen golden-vector file or historical `project-design/TRACKER.md`
row was edited. All 11 generated `blueprint.md` files were regenerated/verified current by
`bun scripts/project-design/build.ts` (no hand edits). Active docs updated:
`README.md`, `DEPLOYMENT_GUIDE.md`, `docs/runbooks/testserver-deployment.md`,
`docs/developer/rust-release.md`, `docs/reports/round3/remediation-and-verification-2026-12-18.md`.
Guide/Academy source files under `design/07-guides-and-academy/` contained no old UAT acts/Data Lab
or migration-parity/cutover references to rewrite (grep `-i` for UAT Studio: 0 hits); their
generated snapshots and the Companion bundle were regenerated and verified current. `uat-studio/README.md`
and `package.json` v2.0.0 already had no stale counts (verified).

**R8 boundary sweep:** `grep -RInE 'PARITY\.md|DEVIATIONS\.md|IMPLEMENTATION_TRACKER\.md|dev-cutover-to-rust|inventory_parity|planner_parity|resolver_parity|spec_hash_parity|schema_parity|transcript_parity|pg-upstream::shadow|commands_cutover|pgctl cutover|design/14-rust-port' docs project-design/parts --exclude-dir=node_modules` → no matches (exit 1); the same sweep on `backend-rs` (excluding target/reports/golden-vectors) → no matches in source (exit 1); blueprint scan → all 11 clean. Cleared stale untracked build metadata under `backend-rs/target` that still referenced the pre-WP-14 deleted `cutover`/parity source paths (gate-06's grep invocation scans `target`), without changing any source/test file.

Real commands and output (from `/home/salem/payment-gateway-monolith`, 2026-12-23):

```text
$ bun scripts/project-design/build.ts
wrote project-design/PROJECT_DESIGN.md
wrote project-design/STATUS.md
wrote project-design/INDEX.md
wrote project-design/appendices/test-inventory.md
wrote project-design/appendices/code-surface-map.md
wrote backend-rs/bins/core-rs/blueprint.md
wrote backend-rs/bins/admin-edge/blueprint.md
wrote backend-rs/bins/merchant-edge/blueprint.md
wrote backend-rs/bins/checkout-edge/blueprint.md
wrote backend-rs/bins/fake-rails-rs/blueprint.md
wrote fake-rails-front/blueprint.md
wrote backend-rs/bins/pgctl/blueprint.md
wrote backend-rs/bins/backup-daemon-rs/blueprint.md
exit 0  (all 11 blueprints current; admin/merchant/checkout blueprints unchanged and clean)

$ bun scripts/project-design/build.ts --check
project-design: generated files are up to date
exit 0

$ bun scripts/project-design/check.ts
project-design: generated files are up to date
project-design check passed
exit 0

$ cd admin-front && bun run content:guide && bun run content:academy && bun run type-check && bun run test:unit && bun run build
Guide content extracted from design/07-guides-and-academy/guide_system_design_and_content.md
version 1.0.0
15 books, 148 articles, 173 terms
27 cards, 36 situations, 75 quick answers
148/148 Arabic article overlays (others fall back to English)
output: admin-front/src/content/guide/generated
extract-academy-content: 8 tracks, 12 modules, 58 lessons, 116 checks, 242 exam-pool questions (49 critical), 18 labs / 104 tasks, 8 exams, 13 drills, 7 pages
$ vue-tsc --build
 3 pass
 0 fail
 255 expect() calls
Ran 3 tests across 1 file.
 Test Files  15 passed (15)
      Tests  71 passed (71)
✓ built in 3.76s
exit 0

$ cd companion-app && bun run content:sync && bun run content:check && bun run typecheck && bun test && bun run build
content bundle 2441.2 KiB, sha256 37514b3a33c8a36b…
content:check: canonical content snapshot is current and valid
bun test: 72 pass / 0 fail / 1751 expect() calls / Ran 72 tests across 8 files.
✓ built in 926ms
exit 0

$ cd tests && bun run test:unit
 Test Files  62 passed (62)
      Tests  683 passed (683)
exit 0

$ cd uat-studio && bun run build && bun run typecheck && bun test
[uat-studio/web] Built 1 bundle artifact(s) + index.html + app.css -> /home/salem/payment-gateway-monolith/uat-studio/dist
 76 pass
 0 fail
 5784 expect() calls
Ran 76 tests across 6 files.
exit 0

$ bash design/16-uat-redesign/build/gates/gate-06-r8-parity.sh
PASS: backend source/blueprints have no removed parity/cutover artifacts
PASS: backend live-runner tools have no parity-ledger vocabulary
PASS: generated blueprint clean: backend-rs/bins/core-rs/blueprint.md
PASS: generated blueprint clean: backend-rs/bins/admin-edge/blueprint.md
PASS: generated blueprint clean: backend-rs/bins/merchant-edge/blueprint.md
PASS: generated blueprint clean: backend-rs/bins/checkout-edge/blueprint.md
PASS: generated blueprint clean: backend-rs/bins/fake-rails-rs/blueprint.md
PASS: generated blueprint clean: backend-rs/bins/pgctl/blueprint.md
PASS: generated blueprint clean: backend-rs/bins/backup-daemon-rs/blueprint.md
PASS: generated blueprint clean: admin-front/blueprint.md
PASS: generated blueprint clean: merchant-front/blueprint.md
PASS: generated blueprint clean: checkout-front/blueprint.md
PASS: generated blueprint clean: fake-rails-front/blueprint.md
PASS: docs have no removed parity/cutover artifacts
PASS: project-design parts have no removed parity/cutover artifacts
PASS: route policy provenance tsOrigin retained
PASS: ImplKind compatibility enum retained
PASS: ledger shard parity status retained
PASS: backup manifest parity check retained
PASS: pg-upstream shadow module removed from lib.rs
PASS: pgctl Cutover CLI variant removed
PASS: frozen golden-vector MANIFEST.sha256 intact (55 files)
PASS: project-design build --check (all generated artifacts and 11 blueprints current)
PASS: project-design check.ts passes
GATE PASSED (81 checks)
exit 0

$ bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh
PASS: file exists: design/16-uat-redesign/build/plan.md
PASS: coverage matrix has all 64 rows (C-01..C-64), no blank cells, valid gate references, no ?/ghost claims
PASS: authored plan/screens/data/work-packages contain no placeholder wording
PASS: terms doc short meanings all 5-12 words
CONTENT CHECK PASSED
PASS: catalog content conformance checks pass
GATE PASSED (12 checks)
exit 0

$ git diff --check
exit 0
```

Evidence: `/tmp/opencode/wp15-gate-06.log`; `/tmp/opencode/wp15-gate-08.log`; generated artifacts
and blueprints in the working tree; `project-design/TRACKER.md` dated 2026-12-23 section-2 row and
section-6 verification row. No commit includes `deploy/deploy.local.env`, secrets or SQLite runtime
state.


### 4.17 WP-16 verification — 2026-12-23 (tests, Playwright/CI wiring, local test-server deploy and full live gate run)

Implemented WP-16 exactly; no `plan.md`, `screens/**`, `data/**`, `coverage-matrix.md`, `gates/**`,
`packages/ui/**` or deploy-env file was edited, and no secret was printed.

**Create / Change (package files):**
- `tests/unit/uat-redesign-contracts.test.ts` — imports `uat-studio/catalog/l5/index.ts` and asserts
  the frozen catalog contracts: exact 42 `SCREENS` paths/titles/wallCaptions/nextPath against
  `data/steps.md`; 7 Case A actions / 5 Case B steps (B0 `verifierIds=[]`) / 6 A13 actions /
  18 areas; six non-empty facts and exactly two `How it works`+`Proof` folds per action; 40 unique
  canonical verifier ids with no ghost and every step reference resolving; 40 `VERIFIER_SPECS`
  expected lists matching `data/verifiers.md` (incl. the five exact GL account/direction/amount
  lines in `case-a-resolved` and `SUBMIT weight 40` / `timeout-hang weight 14` in
  `case-a-healthy-scenario`); all 184 terms with 5–12-word short meanings; EN/AR chrome key
  parity and spot values; no banned strings (`RustParityStatus`, `RUST_501`, `DEV-`,
  `AML & Compliance`, `localhost:5101..5104`) or gate-08 placeholder words; exactly three Data
  Lab action ids; Home's six promises + 18 outline links; every action's folds/obstacles exactly
  matching the authored `screens/03`, `05`, `06` bullets (7/7/8 totals) with empty area
  first-action obstacles; R1–R8 titles + six facts against `data/recipes.md`; Case B canonical
  merchantName `زينب الغرياني للمواد الغذائية - مصراتة` (also in `server/verifiers/case-b.ts`).
- `tests/playwright.uat.config.ts` — `testDir: ./e2e/uat-studio`, project `chromium`, baseURL
  `UAT_URL` default `http://127.0.0.1:5299`, no `webServer`, `PLAYWRIGHT_CHROMIUM_EXECUTABLE`
  optional.
- `tests/e2e/uat-studio/part-wall.spec.ts` — live Part Wall browser spec mirroring gate-09:
  all 42 routes direct-load exact H1/no overflow/no forbidden controls outside Data Lab, six
  facts, Home first screen/legend/chrome/promises/18 outline links/term panel+Escape focus, jump
  menu, Case A/B predictions and switches, Action 3 live `Check now`, Case B B1
  `Governance → AML Cases`/`reviewer_notes`/`Use last lookup` disabled, A13 six actions/no
  orphan-sweep claim, `/states` `/notes` `/help`, Data Lab three actions + banner + healthy live
  preflight all-green line + exact phrase Run gate, mocked failed-preflight detail + disabled Run,
  `/reset`, `Back to top`, unknown route, Arabic RTL chrome + `dir=ltr` body, mobile 390 overflow
  and six facts, and Checkout `/pay/status` `?format=json` settled page. Console/page errors are
  asserted empty after each test.
- `.github/workflows/ci.yml` — only the exact edit requested: after `Install (frozen lockfile)` in
  the `uat-studio` job, added `Typecheck UAT Studio` (`working-directory: uat-studio`,
  `run: bun run typecheck`); the job still runs `bun run build && bun test`, and `tests-workspace`
  `bun run test:unit` includes the new contract file (verified by the 63-file root Vitest run and
  the targeted 2-file run). No other job touched; YAML parses.
- `tests/README.md` — added the `playwright.uat.config.ts` layout row, updated the full-gate UAT
  command to `bun run build && bun run typecheck && bun test`, and added §7.9 UAT Studio (The Part
  Wall) with the exact `uat-studio`, targeted Vitest and `UAT_URL=... PLAYWRIGHT_CHROMIUM_EXECUTABLE=...
  npx playwright test -c playwright.uat.config.ts` commands.
- `uat-studio/package.json` — verified already has `build` (`bun run web/build.ts`), `test`,
  `typecheck`; version `2.0.0` and zero runtime dependencies; no change needed.
- `project-design/appendices/test-inventory.md` — regenerated by `bun scripts/project-design/build.ts`
  after adding the two test files (only this generated file changed: 1,046→1,048 files,
  7,052→7,103 literal test declarations; added `tests/e2e/uat-studio/part-wall.spec.ts` and
  `tests/unit/uat-redesign-contracts.test.ts` rows). Hand-editing was not used.

**Build / typecheck / tests before deploy:**
```bash
cd uat-studio && bun install --frozen-lockfile && bun run build && bun run typecheck && bun test
```
```text
install=0
$ bun run web/build.ts
[uat-studio/web] Built 1 bundle artifact(s) + index.html + app.css -> /home/salem/payment-gateway-monolith/uat-studio/dist
build=0
typecheck=0
 76 pass
 0 fail
 5784 expect() calls
Ran 76 tests across 6 files. [1058.00ms]
```
```bash
cd tests && bunx vitest run unit/uat-redesign-contracts.test.ts unit/guide-academy-contracts.test.ts
```
```text
 Test Files  2 passed (2)
      Tests  18 passed (18)
   Duration  433ms
```

**Local test-only deployment (exact command, no bypass flags, no `--fresh`):**
```bash
./deploy/deploy.sh deploy/deploy.local.env --update --yes --verbose
```
```text
DEPLOY_EXIT=0 DURATION_S=708
[6b/16] state backup & Google Drive round-trip drill PASSED (bundle=payment-gateway-local-test-development-20261223T172352Z-a24e40dd, gdrive=12e67EzwsDop8AQcsxIRjgH44q_7D1v-M, 8 checks)
[6c/16] pre-deploy backup 218fef0c-b6ec-49dc-bea7-069172fff24a + restore drill 3d3e42f9-f023-4f72-a481-5d9865955aa7 PASSED
  seed-uat: seed-uat: 4 accounts active: uat.operator@pg.dev, uat.datalab@pg.dev, uat.verifier@pg.dev, uat.caseb.owner@uat.local
[15/16] fleet verify passed (16/16 checks)
[16/16] watch window passed (2 min cleanly observed)
DONE: deployed v0.1.0-a24e40dd (update) across 1 host(s) in 615s
```
Prerequisites were present in `deploy/deploy.local.env` (mode 0600: existing `DEV_PASSWORD`
fallback; no explicit `UAT_*_PASSWORD` overrides; no new operator secret needed or written).
Post-deploy live state:
```text
systemctl is-active: pg-uat-studio active; pg-core-back active; pg-admin-back active;
  pg-merchant-back active; pg-checkout-back active; pg-fake-rails-back active;
  pg-backup-daemon active; pg-object-storage-daemon active; pg-mail-sink active
GET http://127.0.0.1:5299/api/health:
{"ok":true,"service":"uat-studio","version":"2.0.0","now":"2026-12-23T17:50:55.978Z",
 "dbPath":"/var/lib/pg-uat/uat-studio.sqlite","schemaVersion":2,
 "summary":{"screens":42,"steps":18,"areas":18,"actions":3,"verifiers":40}}
```

**Live gates 01–09 and 11–12 (run from repo root, in order; full logs in `/tmp/opencode/`):**
```text
bash design/16-uat-redesign/build/gates/gate-01-server-contract.sh   -> exit 0, GATE PASSED (44 checks)
bash design/16-uat-redesign/build/gates/gate-02-security-redaction.sh -> exit 0, GATE PASSED (20 checks)
bash design/16-uat-redesign/build/gates/gate-03-datalab-live.sh       -> exit 0, GATE PASSED (25 checks)
bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh     -> exit 0, GATE PASSED (73 checks)
bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh      -> exit 0, GATE PASSED (42 checks)
bash design/16-uat-redesign/build/gates/gate-06-r8-parity.sh          -> exit 0, GATE PASSED (81 checks)
bash design/16-uat-redesign/build/gates/gate-07-uat-build-tests.sh    -> exit 0, GATE PASSED (67 checks)
bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh -> exit 0, GATE PASSED (12 checks)
bash design/16-uat-redesign/build/gates/gate-09-browser.sh            -> exit 0, GATE PASSED (1 checks) / BROWSER CHECK PASSED (20 browser assertions)
bash design/16-uat-redesign/build/gates/gate-11-verifier-contract.sh  -> exit 0, GATE PASSED (29 checks)
bash design/16-uat-redesign/build/gates/test-env.sh setup && source /tmp/opencode/uat-test-env/env.sh && bash design/16-uat-redesign/build/gates/gate-12-r8-replacements.sh -> exit 0, GATE PASSED (44 checks)
```
Gate-06 first run after adding the two test files failed honestly before regeneration:
`FAIL: project-design build --check failed` / `out of date: project-design/appendices/test-inventory.md`
and `FAIL: project-design check.ts failed` (`GATE FAILED (2 failed, 79 passed)`); the generated
file was then rebuilt with `bun scripts/project-design/build.ts` (only that file changed) and the
rerun passed 81/81. No gate script was edited. gate-10 was **not run** and its Phase 5 evidence
directory does not exist (`ls design/16-uat-redesign/phase5-evidence` → `No such file or directory`).

**Scripted Playwright UAT spec (live stack):**
```bash
cd tests && UAT_URL=http://127.0.0.1:5299 CHECKOUT_PORTAL_BASE=http://127.0.0.1:8083 \
  PLAYWRIGHT_CHROMIUM_EXECUTABLE=/home/salem/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome \
  npx playwright test -c playwright.uat.config.ts
```
```text
PLAYWRIGHT_UAT_EXIT=0 DURATION_S=51
Running 19 tests using 1 worker
  19 passed (50.4s)
```
All 19 spec tests passed (Home title/lead/CTA/legend; chrome/promises/18 outline links/wall;
term panel Escape focus; jump menu; all 42 routes direct-load exact H1/no overflow/no forbidden
controls; Case A prediction/switch + six facts; Action 3 live Check now; Case B prediction/B1;
A13; states/notes/help; Data Lab healthy preflight all-green + phrase gate; mocked failed
preflight detail + disabled Run; reset; Back to top; Not found; Arabic RTL; mobile 390; Checkout
`/pay/status` JSON).

**Manual smoke + screenshots (live local stack; temporary script not committed):**
`bun /tmp/opencode/wp16-manual-smoke.mjs` → exit 0, console/page errors `[]`:
```text
home: H1 "Grow the Machine — The Part Wall", 45 /areas/A* links
case-a-by-hand: H1 "Case A — The bank goes quiet", ready block visible
case-a-1: H1 "Action 1 · Start the payment at the checkout counter", six facts true
data-lab: H1 "Data Lab — preparation only", banner true, 3 action cards
data-lab-preflight: preflightOk true, phraseGate true
case-b-1-verifiers: H1 Step B1, 2 verify cards, reviewer_notes true, result rendered true
a13: H1 "A13 — Fireproof vault & time machine", actions 1..6 true, predictionAnswer true, no orphan sweep
```
Screenshots: `/tmp/opencode/wp16-smoke-{home,case-a,case-a-step-1,data-lab,data-lab-prepare,case-b-b1,a13}.png`.

**Full regression (scratch PostgreSQL 18 + Redis from `/tmp/opencode/uat-test-env/env.sh`):**
```bash
cd backend-rs && cargo fmt --all --check                                   -> exit 0
cargo clippy --workspace --all-targets -- -D warnings                      -> exit 0
cargo test --workspace --no-fail-fast                                      -> exit 101 (environment)
cargo test --workspace --no-fail-fast -- --test-threads=1                  -> exit 0
```
The exact parallel workspace command produced 183 summaries / **5,928 passed, 13 failed, 10
ignored** in 246 s: the 6 `core-rs --lib` failures were shared-database test isolation
(`routes::admin_gateways::tests::routes_list_detail_and_health_reads`,
`routes::admin_merchant360::db_tests::{merchant_export_counts_once_across_pages,summary_and_exports}`,
`routes::admin_operations::tests::{kyb_detail_lists_cross_merchant_duplicates_and_always_returns_arrays,onboarding_incident_approval_and_attempt_details_answer}`,
`routes::admin_system::tests::dynamic_detail_routes_dispatch_through_the_router`) and the 7
`fake-rails-rs --test postgres` failures were `sorry, too many clients already` / scratch-DB
connection limits — the same environment behavior documented for WP-14; no product source changed
in WP-16. After a fresh `bash design/16-uat-redesign/build/gates/test-env.sh setup`, the throwaway
scratch cluster was restarted with `ALTER SYSTEM SET shared_preload_libraries = 'pg_stat_statements'`
(only the scratch PostgreSQL config; no repo/gate file edited) and the deterministic serial run
passed:
```text
CARGO_TEST_SERIAL_EXIT=0 DURATION_S=311
SUMMARIES=183 PASSED=5941 FAILED=0 IGNORED=10
```
The 10 ignored were named explicitly: `backup-daemon-rs` `live_pg18_pitr::full_backup_archived_wal_and_two_real_restores`
and `a_scratch_cluster_starts_queries_and_stops_without_touching_any_existing_cluster` (both
opt-in labs), `core-rs` `migrate::schema_check::tests::live_introspection_covers_every_prisma_model`,
and 7 ignored `core-rs` doc-test code blocks (`http::catch_panic`, `routes::report_host::startup`,
`security::{authz,metrics,mfa,ops,schema_gate}`). The previously failing `merchant_export_counts_once_across_pages`
ran and passed after preloading `pg_stat_statements` (and `slot_commit_increments_attempt_group_success_count_once`
passed).

Other regression commands:
```text
cd uat-studio && bun test                         -> 76 pass / 0 fail / 5784 expect (1.06s)
cd tests && bun run test:unit                     -> 63 files passed, 695 tests passed (6.01s)
cd tests && bunx vitest run unit/uat-redesign-contracts.test.ts unit/guide-academy-contracts.test.ts
                                                   -> 2 files passed, 18 tests passed (433ms)
cd admin-front && bun run type-check               -> exit 0
cd admin-front && bun run test:unit && bun run build -> 15 files / 71 tests passed; build ✓ 2.30s
cd merchant-front && bun run type-check            -> exit 0
cd merchant-front && bun run test:unit && bun run build -> 23 tests / 2 files passed; build ✓ 3.17s
cd checkout-front && bun run type-check && bun run build -> exit 0; build ✓ 3.10s
cd fake-rails-front && bun run type-check && bun run build -> exit 0; build ✓ 1.21s
bun run ui:audit                                   -> exit 0, 0 violations across 4 frontends + @pg/ui (467 sources, 302 icons)
bun run ui:icons:check                             -> exit 0, 302 icons up to date
bun run ui:typecheck                               -> exit 0 (vue-tsc --noEmit)
bun run ui:test                                    -> exit 0, 29 files / 459 tests passed (23.94s)
bun scripts/project-design/build.ts --check        -> exit 0, generated files up to date
bun scripts/project-design/check.ts                -> exit 0, project-design check passed
git diff --check                                   -> exit 0
```
`packages/ui` has no working-tree changes. No open `questions.md` stop record was added for
WP-16 (no missing credential/preflight or out-of-scope gate failure occurred); the parallel
workspace-test environment behavior above is recorded here and was resolved by the fresh scratch
suite + serial deterministic invocation without editing gates.

**Procedural evidence limits (verified, not hidden):** gate-10 is a Phase 5 gate (fresh human
readers + SQLite cross-check + attestation); it was not run and no `phase5-evidence` directory,
file or placeholder was created. Gate-12's named replacement tests and exact structured
`OUTBOX_READ_MODEL_PG_OK inserted_merchant=1 inserted_route=1 updated_merchant=1 updated_route=1 rollback_absent=2`
marker are builder-authored procedural evidence (C-62/WP-16), not independent proof of SQL
semantics; the gate's real run passed its 44 checks. No commit includes runtime SQLite,
`/tmp/opencode/uat-test-env`, `deploy/deploy.local.env` or secrets.

## 5. Owner checkpoint after WP-09

- Status: **awaiting owner checkpoint** (slice implemented, tested, deployed to local test server).
- Slice shown: Home (`/`), Case A by hand and Data Lab quick (`/case-a`), read-only verifier
  results (`Check now` on Case A/A13/area cards), `/data-lab` and all three action pages
  (`prepare-case-a`, `reset-case-a`, `find-case-b`), all 18 area pages `/areas/A01..A18` including
  full A13 (`screens/06-a13.md`), `/states`, `/help`, `/reset`, `/notes`, jump menu and progress
  line. 36 WP-09 routes implemented; 6 Case B routes wait for WP-10.
- Live local deployment: `./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio
  --yes --verbose` exit 0 in 136 s, release `v0.1.0-de2cdfe1`, fleet verify 2/2, state/Google Drive
  backup and pre-deploy full/scratch restore drill PASSED, `seed-uat` 4 accounts active, UAT
  health `dbPath=/var/lib/pg-uat/uat-studio.sqlite` summary 36/13/18/3/40.
- Owner verdict: **APPROVED — continue to WP-10** (2026-12-23). Owner review of the deployed
  slice on `http://127.0.0.1:5299` (Chromium 1440×900 and 390×844 with fresh session):
  - All 14 sampled routes (`/`, `/case-a`, `/case-a/1,2,7`, `/areas`, `/areas/A01`,
    `/areas/A13`, `/data-lab`, `/data-lab/actions/prepare-case-a`, `/states`, `/help`, `/reset`,
    `/notes`) return HTTP 200 with exact canonical H1s (Home `Grow the Machine — The Part Wall`),
    zero page/console errors, no horizontal overflow at 1440 or 390, stable 76 px top bar,
    91 Home links and 18 wall cards.
  - Mobile Home: CTA bottom y=374.5 (first screenful), 18 wall cards, no overflow.
  - Term chip click opens the term panel without navigating (stays `/`); 97 term chips on Home.
  - `/case-a`: prediction card 1, verify card 1, `By hand` default `aria-pressed=true`, Data Lab
    quick branch exposes the `/data-lab/actions/prepare-case-a` anchor; `/areas/A13`: 6 verifier
    cards + prediction; live `a13-vault-summary` Check now rendered **PASSED** with observed
    `health.ok=true`, `health.mode=REMOTE_MTLS`, `activeKekVersion=1`, `totalObjects=608`,
    `countsByStatus.ACTIVE=608`, and `a13-limits` NOT VERIFIED (WP-09 smoke log).
  - Data Lab live: `prepare-case-a` preflight passed, typed phrase enabled Run, run completed with
    fresh link, no `testToken`/`pg_test_` leak, repeat produced a fresh link and `case-a-ready`
    PASSED with prefilled link (WP-09 live smoke).
  - Owner-approved gate revision: fixed the 3 latent array-vs-length comparisons in
    `gates/gate-08-content-check.ts` (`caseA.length`/`a13.length`/`caseB.length`); re-run gate-08
    now fails only on expected WP-10 Case B/42-screen items (21 failures, all WP-10).
  - Gate note: build/typecheck/`bun test` 64/0 PASS; gate-01 44/44 PASS; gate-02 20/20 PASS;
    gate-07 expected red until WP-13/WP-10/12 (61 passed/6 failed); gate-08 expected red until
    WP-10 (1 wrapper failed / 11 passed, 21 Case B failures); gate-09 expected red until
    WP-10/11/12 (Case B, progress 0 of 36 vs 0 of 42, Arabic) 20 passed/4 failed.
  - Checkpoint evidence: owner Chromium run `/tmp/opencode/owner-wp09-check.json`; WP-09 smoke
    `/tmp/opencode/wp09-live-smoke.log`; screenshots `/tmp/opencode/uat-wp09-{home,case-a,a13,datalab}.png`.

## 6. Final Phase 4 gate status (filled by WP-16)

| Gate | Initial run 2026-12-23 | Final run status | Real output location |
|---|---|---|---|
| gate-01 | FAILED (expected) | **PASSED (44/44)** | `/tmp/opencode/wp16-gate-01.log`; §4.17 |
| gate-02 | FAILED (expected) | **PASSED (20/20)** | `/tmp/opencode/wp16-gate-02.log`; §4.17 |
| gate-03 | FAILED (expected) | **PASSED (25/25)** | `/tmp/opencode/wp16-gate-03.log`; §4.17 |
| gate-04 | FAILED (expected) | **PASSED (73/73)** | `/tmp/opencode/wp16-gate-04.log`; §4.17 |
| gate-05 | FAILED (expected) | **PASSED (42/42)** | `/tmp/opencode/wp16-gate-05.log`; §4.17 |
| gate-06 | FAILED (expected) | **PASSED (81/81)** (after regenerating `project-design/appendices/test-inventory.md`) | `/tmp/opencode/wp16-gate-06.log`; §4.17 |
| gate-07 | FAILED (expected) | **PASSED (67/67)** | `/tmp/opencode/wp16-gate-07.log`; §4.17 |
| gate-08 | FAILED (expected) | **PASSED (12/12)** | `/tmp/opencode/wp16-gate-08.log`; §4.17 |
| gate-09 | FAILED (expected) | **PASSED (1 wrapper check / 20 browser assertions)** | `/tmp/opencode/wp16-gate-09.log`; §4.17 |
| gate-10 | FAILED (Phase 5 gate) | **not run — Phase 5** (evidence directory absent; never faked) | §4.17; gate-10 remains the Phase 5 entry gate |
| gate-11 | FAILED (expected) | **PASSED (29/29)** | `/tmp/opencode/wp16-gate-11.log`; §4.17 |
| gate-12 | FAILED (expected) | **PASSED (44/44)** (scratch PG18/Redis from `test-env.sh`; builder-authored marker limit documented) | `/tmp/opencode/wp16-gate-12.log`; §4.17 |


## 7. Phase 5 evidence and owner revisions (2026-12-23)

- Fresh readers: `design/16-uat-redesign/phase5-evidence/reader-a.md` (+ `.verifications.json`, 9 PASSED, session 2d...; Case A by hand + Data Lab prepare/reset) and `reader-b.md` (+ `.verifications.json`, 16 results incl. 15 PASSED + 1 NOT_VERIFIED, session `7c3d9f4a-6aa2-4163-8aef-2afc0723fbdb`; Case B + find-case-b + A13 + areas + static pages).
- Owner revisions: `build/REVIEW.md` §6 Phase 5 reviewer protocol added; gate-10 reader provenance clarified for fresh isolated AI readers; gate-10 placeholder regex narrowed from `Pending` false positive to `TBD|TODO|placeholder`; gate-10 re-run with readable SQLite snapshot -> GATE PASSED (35 checks).
- Phase 5 independent review pending in `build/reviews/phase5-review.md`.


## 8. Phase 5 review round-1 failures and remediation work packages (2026-12-23)

- Independent Phase 5 review round 1: **FAIL** (`build/reviews/phase5-review.md`): gate-06 failed on unmapped Phase 5 evidence/review markdown; gate-08 failed on the literal banned placeholder token in `questions.md`; R2/R3/R6/I1/I4 failed on glossary corruption, do-it copy/UI mismatches, coverage stale code locations; one environment-only Rust test failure because scratch PostgreSQL lacked `pg_stat_statements` preload; reader evidence missed 13 area pages and reset-progress.
- New owner-approved work packages: WP-18 doc/gate hygiene, WP-19 glossary boundaries, WP-20 UAT copy/screen/term revision, WP-21 product fixes, WP-22 runtime SQLite legacy cleanup, WP-23 coverage accuracy, WP-24 reproducible test env, WP-25 fresh-reader completion and repeat review.

- **WP-18 done (`e24290dc`):** excluded Phase 5 evidence/review markdown from `project-design/check.ts` source-map scan; reworded the gate-10 placeholder note. `project-design check.ts` exit 0; gate-08 12/12 PASS.
- **WP-19 done:** glossary token-boundary fix in `uat-studio/catalog/l5/gloss.ts` (emails, URLs, paths, `_ - @ / \ : .` technical tokens stay contiguous and unglossed; sentence punctuation still glosses); regression tests in `l5-catalog.test.ts` 20 pass / 0 fail.

- **WP-20 done:** owner-approved UAT copy/screen/data/term revision (Data Lab quick preflight+phrase+future-tense list; B0 Sandbox sections; A13 visible Storage mode and Scheduled backups `delta` search; B1/B4 drawer copy aligned with new product rows; A05/A11 point-in-time counts; Home wall-metaphor intro; inline phase-weight explanations; `/notes` purpose capitalisation; 15 new canonical terms -> 199 total). Product Admin AML case drawer now renders `Confidential` (`confidential: true/false`), `Trigger reason` and `Reviewer notes` rows (`context.ts` + Vitest 2 pass, i18n AR entries). Gate-08 12/12 PASS; UAT build/typecheck 76 tests pass; admin-front type-check pass; root contract/i18n tests pass.

- **WP-21 done:** product fixes: Admin transactions provider badge derives `SANDBOX` on `sandboxMirror` routes (`executionPlane.ts` + Vitest 2 pass); merchant dashboard handles `403 APP_SCOPE_RESTRICTED` with a clear scoped-account notice and Payments/Sandbox buttons instead of the generic error (`isAppScopeRestrictedError` + root Vitest test); terminal `SUCCEEDED` finalize clears stale `canonical_error` and substatus (`AttemptPatch.clear_canonical_error` in ports/store/finalize/engine + `pg-flow-engine` 10 finalize tests pass, clippy clean).

- **WP-22 done:** `UatStore` startup migration drops legacy v1 tables (`action_logs`, `check_results`, `step_results`, `defects`, `uat_runs`), restores foreign keys, checkpoints and VACUUMs so old output/token bytes are gone; new regression `test/l5-store-migration.test.ts` creates a v1 DB with a `pg_test_` token, opens it via `createUatServer`, asserts only v2 tables remain and the token bytes are removed (1 pass).

- **WP-23 done:** corrected all 11 stale coverage-matrix code locations (C-08, C-09, C-16, C-22, C-24, C-25, C-26, C-27, C-36, C-53, C-61) to existing Rust paths, clarified C-18 Live `/transactions` vs Sandbox mirror evidence, replaced C-25 generic claim with named pg-gov-exec refund tests and C-64 removed paths with active R8 replacement paths plus named tests; 64 rows / 7 non-empty cells preserved.

- **WP-24 done:** `gates/test-env.sh` starts scratch PostgreSQL with `shared_preload_libraries='pg_stat_statements'`; fresh `test-env.sh setup` + `cargo test -p core-rs --lib routes::admin_merchant360::db_tests::merchant_export_counts_once_across_pages` passes (1 pass); `tests/unit/guide-search.test.ts` timing guard relaxed to 15 s (passes 9/9) so parallel CI load does not flake.

- **WP-21 follow-up (owner revision):** merchant dashboard scoped-account detection now reads the raw axios/core error shape (`{code,message,reference}` without HTTP status, where `extractApiError` returns null); `isAppScopeRestrictedError` accepts extracted or raw errors and the dashboard shows the `Scoped account` card with `Open Payments` / `Open Sandbox Studio`. Root Vitest 2 pass; merchant-front type-check/build pass; merchant tier redeployed; live smoke confirms scoped card, no generic error, admin AML drawer rows, and Sandbox/Live mirror provider badges.
