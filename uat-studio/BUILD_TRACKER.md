# UAT Studio v3.2 — BUILD_TRACKER

One entry per WP, with real gate output. Baseline: `86205220` (do not revert `edb5bbaf`).

---

## WP-00 — Parallel audit (`AUDIT.md` + `ui-surface-manifest.json`)

- **Date:** 2026-12-24 UTC
- **Commit message:** `docs(uat): WP-00 surface audit, UI manifest and Data Lab/case diagnosis`
- **Deliverables:**
  - `uat-studio/catalog/ui-surface-manifest.json` — machine-readable inventory: all frontend routes/sources/labels, curated key-page metrics/labels, dialogs/renderers/simulators, 10 bin packages + `fake-rails-load` target, 30 `pgctl` + 11 `core-rs` top-level commands, 31 crates, 29 workers + 5 loops + 14 PlatformMonitor checks, 20 providers, 9 collection modes, 9 Evolution v2 tags, 7 honest boundaries, 67 operator-case definitions, 33 approval subjects, 14 attempt states, 672 core route items, 83 migrations, 55 golden-vector files, 26 historical transcript/CBL entries, 23 Data Lab actions, 9 verification runners, worked-example corrections and discrepancy register.
  - `uat-studio/AUDIT.md` — answers every WP-00 question: current UAT knowledge assumptions, Data Lab root causes and complete 27→23+9 accounting with per-action feasibility, first-day sign-ins, plane ownership, case production incl. idempotent replay and hard states, verified §4 corrections, decisions/blockers, evidence index.
  - `uat-studio/test/l5-no-parity.test.ts` — updated the legacy catalog-entry assertion so the new manifest asset is allowed in `catalog/` while L5 remains until WP-10 (all legacy tests stay green).
  - `design/uat-redesign/UAT_STUDIO_V3_2_PLAN.md` — plan file committed with WP-00 (was untracked).
- **Gate (plan: `AUDIT.md` answers all of these):** satisfied in `AUDIT.md` §1–§7 (audit of current UAT assumptions, Data Lab root cause/action list, first-day sign-ins, plane ownership, case production incl. idempotent replay, §4 value verification/corrections).
- **Real validation output:**
  ```text
  $ python3 - <<'PY' ... manifest assertions/source counts ...
  manifest assertions: {'binaries': True, 'crates': True, 'providers': True, 'collectionModes': True, 'evolution': True, 'boundaries': True, 'operatorCases': True, 'approvalSubjects': True, 'attemptStates': True, 'platformMonitor': True, 'coreRoutes': True, 'dataLab': True, 'runners': True, 'golden': True, 'transcripts': True, 'migrations': True, 'workers': True, 'loops': True}
  source core routes: 672 {'DELETE': 14, 'GET': 352, 'PATCH': 30, 'POST': 248, 'PUT': 28} {'admin': 456, 'checkout': 20, 'internal': 3, 'merchant': 126, 'sandbox': 67}
  source providers: 20
  source crates: 31
  source migrations: 83
  frontend routes: {'admin-front': 118, 'merchant-front': 57, 'checkout-front': 4, 'fake-rails-front': 14}

  $ cd uat-studio && bun test
  77 pass
  0 fail
  5904 expect() calls
  Ran 77 tests across 7 files. [173.00ms]

  $ cd uat-studio && bunx --bun tsc --noEmit
  (exit 0)

  $ bun scripts/project-design/build.ts --check
  project-design: generated files are up to date

  $ git diff --check
  (exit 0; no trailing-whitespace/conflict errors)
  ```
- **Environment limitation recorded:** test server `pg4-mohaned` (`192.168.1.166:2222`, Tailscale `100.108.14.92`) was offline during WP-00 (SSH timeout; Tailscale last seen 15m offline). No live runtime call/mutation was made in WP-00; source facts at HEAD + prior round-3 live evidence were used and labelled. Live re-verification of Data Lab/worked examples is required in WP-02/WP-04.
- **Decisions surfaced in `AUDIT.md` §7:** custom 25.000 LYD Sandbox link blocked by `APP_SCOPE_VIOLATION` for scoped `dev-merchant` (options listed); join/KYB expiry is Live-only (recommend Sandbox payment-link/approval time-shift + automated tests for join/KYB; no Live write); additive WP-02 server-side credentials/runner requirements; Verification Runner command asset requirements.

---

## WP-01 — Catalog types, SQLite store v3, coverage matrix, terms and recipes

- **Date:** 2026-12-24 UTC
- **Commit message:** `feat(uat): WP-01 v3 catalog foundation, store v3 and 100% coverage matrix`
- **Deliverables:**
  - `uat-studio/catalog/types.ts` — v3 contracts for runs/modes, 15 chapters/86 steps, step blocks, checks/confirmations, glossary, recipes, 23 Data Lab actions, 9 verification runners, 12 coverage tabs/items, defects and results.
  - `uat-studio/catalog/path.ts` — canonical path generated from plan §5: 15 chapter metas/questions, 86 starting steps with stable IDs/order/titles and internal coverage notes (never UI text).
  - `uat-studio/catalog/coverage.ts` — 12-tab matrix built from `ui-surface-manifest.json`: 713 items, **all 713 mapped** to valid steps (231 pages/routes incl. 193 routed rows + 35 companion views + 3 extra catch-all/redirect items, 110 dialogs/forms, 11 binaries, 41 CLI groups, 31 crates, 48 workers/loops incl. 29 workers + 5 loops + 14 PlatformMonitor checks, 20 providers + 9 modes, 149 transcripts/CBL/operator-case/enum/golden/route-policy items, 9 Evolution tags, 23 Data Lab actions, 9 runners, 22 failure paths). Exports `coverageSummary`, `coverageForStep`, `coverageForChapter`.
  - `uat-studio/catalog/terms.ts` — 113 fresh glossary terms with unique terms/aliases, short/full explanations, categories and optional `introducedIn`; `findTermsInText` helper for content gates. Covers Chapter 1 and `act09-s02` vocabulary (UNKNOWN, idempotency key, inquiry, Fake Rails, Held amount, etc.) plus the wider 15-chapter vocabulary.
  - `uat-studio/catalog/recipes.ts` — 12 fresh setup recipes (`R1`–`R12`): first-day Admin/Merchant/Fake Rails sign-ins, Sandbox demo workspace/links, Edfali timeout/healthy presets, approve held transaction, API confirm/replay with chosen idempotency key, mail sink code reading, Edfali Sandbox pay, four-way investigation, status-page inquiry.
  - `uat-studio/server/store.ts` — v3 SQLite store: keeps legacy v2 tables/methods; adds `uat_v3_runs`, `uat_v3_step_state`, `uat_v3_check_results`, `uat_v3_confirmations`, `uat_v3_defects`, `uat_v3_action_logs`, `uat_v3_runner_logs`; per-session run ownership, active-run switching, per-run reset, redaction; `schemaVersion` getter = 3, `PRAGMA user_version = 3`, `uat_schema_meta.schema_version = 3`. `server/index.ts` health now reports `store.schemaVersion` (3). `credentials.ts`, `session.ts`, `redact.ts` kept untouched.
  - Tests: `test/gate-coverage-100.test.ts` (5 tests), `test/v3-catalog.test.ts` (4 tests), `test/v3-store.test.ts` (4 tests); adjusted legacy `l5-no-parity`/`l5-server`/`l5-store-migration` expectations for additive v3 files/tables/schemaVersion. Root contracts still pass (18/18).
  - Docs: `project-design/parts/08-testing/06-story-uat-studio.md` (v3.2 rebuild status + frontmatter code/tests), `project-design/parts/00-platform/03-runtime-and-config.md` (schemaVersion 3 note), `project-design/TRACKER.md` dated entry, `design-source-map.md` mappings; generated `PROJECT_DESIGN.md`, `STATUS.md`, appendices updated by generator.
- **Gate (plan: `bun test`, `tsc --noEmit`):**
  ```text
  $ cd uat-studio && bun test
  90 pass
  0 fail
  11147 expect() calls
  Ran 90 tests across 10 files. [213.00ms]

  $ cd uat-studio && bunx --bun tsc --noEmit
  TSC_EXIT_0

  $ cd tests && bunx vitest run unit/guide-academy-contracts.test.ts unit/uat-redesign-contracts.test.ts
  Test Files  2 passed (2)
       Tests  18 passed (18)

  $ bun scripts/project-design/build.ts --check
  project-design: generated files are up to date

  $ bun scripts/project-design/check.ts
  project-design check passed

  $ git diff --check
  (exit 0)
  ```
- **Notes:** Legacy L5 catalog/server/web remain intact and green for compatibility until WP-03/10; no l5 files deleted in WP-01. Test server still offline during WP-01; no live product calls.

---

## WP-02 — Data Lab and Verification Runner backends

- **Date:** 2026-12-24 UTC
- **Commit message:** `feat(uat): WP-02 Data Lab and Verification Runner backends`
- **Deliverables:**
  - `uat-studio/catalog/datalab.ts` — 23 Data Lab action metadata entries (manifest-matching titles, parameters, confirmation phrases, cleanup notes, step mappings): 3 kept actions, 8 Sandbox/Fake Rails admin API actions, 5 allowlisted CLI seeders/sync, 5 scoped Sandbox PostgreSQL resets, 2 Sandbox time-shift helpers.
  - `uat-studio/catalog/runners.ts` — 9 Verification Runner metadata entries (read-only gates + one controlled smoke).
  - `uat-studio/server/datalab/sql-actions.ts` — Sandbox-plane-fenced parameterized SQL resets (5) and UTC time-shift helpers (`dl-pg-backdate-expiry`, `dl-pg-backdate-emergency-ratification`) using `(now() AT TIME ZONE 'UTC')` for naive timestamp columns, each in one checked transaction; `uat-studio/server/datalab/cli-runner.ts` — allowlisted server-side `core-rs`/`pgctl` spawn with server-held credentials and redacted stdout/stderr; `uat-studio/server/datalab/v3-actions.ts` — preflight/preview/run engine with per-session preflight cache, exact confirmation phrase, dry-run preview, LIVE fence, Sandbox API action steps, and SQLite `uat_v3_action_logs`; `uat-studio/server/runners/v3-runners.ts` — golden/transcripts/companion/route-contract/codegen/live-shadow runners plus preflight-gated evolution/ledger/bench runners (fixed `routes export --out` and bundled asset-root path resolution).
  - `uat-studio/server/routes/v3-datalab.ts`, `uat-studio/server/routes/v3-runners.ts`, `uat-studio/server/index.ts` wiring.
  - `backend-rs/bins/pgctl/src/{db_urls.rs,service_uat.rs,orchestrate.rs}` — `UatRunnerUrls`, UAT runner DB URL credentials (`UAT_SANDBOX_DATABASE_URL`, `UAT_LIVE_READONLY_DATABASE_URL`, `UAT_LIVE_SHADOW_ADMIN_URL`), linked Sandbox core LoadCredentials, inline `UAT_CORE_BIN`/`UAT_PGCTL_BIN`/`UAT_RUNNER_*`/`UAT_LIVE_SHADOW_*` env, `MemoryMax=1024M`, bundle assets for golden/transcript/companion/`tools/live` and optional release `core-rs`/`pgctl`/`pg-bench`, root-provisioned `pgw_uat_lab`/`pgw_uat_live_ro`/`pgw_uat_shadow` roles (non-inherited owner membership for the sync revision update; role-admin options for scratch shadow migrations).
  - `backend-rs/bins/core-rs/src/cli/cases.rs` — append-only fix: `cases backfill` no longer executes the forbidden `UPDATE operator_case_events`; skips existing OPENED events so backfill is idempotent.
  - `backend-rs/crates/pg-deploy-config/src/{storage_model.rs,import_env.rs}` — `admin_bootstrap.dev_merchant_unscoped` / `DEV_MERCHANT_UNSCOPED` (default false; non-production fallback for the approved custom Sandbox 25.000 LYD link scope mismatch), with unit test.
  - `uat-studio/test/v3-datalab-runners.test.ts` (plus `l5-no-parity.test.ts` allowlist for the new catalog files); `uat-studio/BUILD_TRACKER.md`; `project-design/parts/{00-platform/03-runtime-and-config.md,07-deploy/00-topology-and-config.md,07-deploy/04-pipeline.md,08-testing/06-story-uat-studio.md}` and `project-design/TRACKER.md`.
- **Gate (plan: every Data Lab action executed and cleaned up on the test server; preflight alone is not proof):** satisfied with live execution evidence below; WP-02 deploy `./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose` exited 0 at `2026-12-24T01:30:08Z` (release `v0.1.0-1fee1bf2`, state backup + Google Drive round-trip drill 8 checks, pre-deploy full backup + scratch restore drill, zero-downtime handoff, 2-minute watch clean). UAT unit mounts `/opt/pg-uat/current/backend-rs/target/release/{core-rs,pgctl}` with `UAT_CORE_BIN`, `UAT_PGCTL_BIN`, `UAT_RUNNER_ROOT=/opt/pg-uat/current`, `UAT_RUNNER_DEPLOYMENT_NAME=payment-gateway-local-test`.
- **Local real gate output:**
  ```text
  $ cd uat-studio && bun test
  95 pass
  0 fail
  11411 expect() calls
  Ran 95 tests across 11 files.

  $ cd uat-studio && bunx --bun tsc --noEmit
  TSC_OK (exit 0)

  $ cd backend-rs && cargo test -p pgctl
  (all pgctl unit tests ok; see tail below)
  $ cd backend-rs && cargo test -p pg-deploy-config --lib
  test result: ok. 129 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out

  $ cd backend-rs && cargo fmt --all --check
  FMT_OK

  $ cd tests && bunx vitest run unit/guide-academy-contracts.test.ts unit/uat-redesign-contracts.test.ts
  Test Files  2 passed (2)
       Tests  18 passed (18)
  ```
- **Live Data Lab execution + cleanup evidence on MoHANED (`pg4-mohaned`, Sandbox plane unless noted):**
  - `dl-find-kyb-aml-merchant` — passed (Live read-only lookup; no writes).
  - `dl-prep-edfali-timeout` / `dl-reset-edfali-timeout` — passed; fresh 125.000 LYD link + timeout preset prepared, then workspace reset and healthy preset restored.
  - `dl-sbx-seed-demo` — passed (wallet, application, 3 fixed links `sbx_…`, POS terminal; one-time token retained server-side/redacted).
  - `dl-sbx-seed-history` — passed; created 2 synthetic Sandbox payments; cleared by the follow-up reset.
  - `dl-sbx-reset-merchant` — passed; removed 3 links / 1 application from the practice workspace; journal/GL history retained by append-only design. Final cleanup re-run confirmed `sbx_xI55pXpkTy6OVI94` gone.
  - `dl-sbx-reset-global` — passed; 2 merchants reset; storage and Fake Rails defaults restored.
  - `dl-fr-reset-accounts` — passed; removed 101 Fake Rails test accounts.
  - `dl-fr-chaos-preset` — passed for timeout then healthy presets (`edfali`); released by reset.
  - `dl-fr-generate-statement` — passed; 16-row statement summary generated in Sandbox Fake Rails.
  - `dl-fr-settle-clearing` — passed; settled 16 rows in Sandbox Fake Rails.
  - `dl-pg-reset-onboarding`, `dl-pg-reset-links-pos`, `dl-pg-reset-webhooks-notifs`, `dl-pg-reset-jobs-inquiries`, `dl-pg-reset-academy-progress` — all passed with fixture counts > 0 (`beneficial_owner` 1, notifications 9, `deadline_stages` 3, academy progress/certificate 1/1) and scoped deletion verified; `system_execution_plane` SANDBOX check active.
  - `dl-cli-db-seed` — exit 0; `dl-cli-seed-sandbox-providers` — exit 0 (20 provider families verified unchanged); `dl-cli-pgctl-sandbox-sync` — exit 0 (sync revision 0 → 1, currencies 8 merged, `business_calendar` 0; Live read through `pgw_uat_live_ro`, Sandbox write through `pgw_uat_lab`). Required non-inherited `gw_core_user` membership on `pgw_uat_lab` (provisioned in service_uat).
  - `dl-cli-seed-case-showcase` — exit 0 after deploy3 bundled `core-rs`; stdout `Backfilled 420 operator case(s).` — confirms the append-only `operator_case_events` fix works live and is idempotent.
  - `dl-pg-backdate-expiry` (`payment_link`, record `sbx_xI55pXpkTy6OVI94`) — passed; `expires_at = 2026-12-24T01:31:52.124Z` against UTC now `2026-12-24T01:32:56Z` (one minute past in UTC, fixing the +02 session-timezone bug).
  - `dl-pg-backdate-emergency-ratification` (`approvalId 01a2a59f-58e5-7028-9a0d-4002bfc08db7`) — passed; set `ratify_due_at = 2026-12-22T00:32:56.329Z` and `expires_at = 2026-12-24T00:32:56.329Z`; real Sandbox `DeadlineWorker` then lifted the emergency suspension: approval `EXPIRED` (`EMERGENCY_NOT_RATIFIED: lifted`), merchant `0192f6a0-1111-7111-8111-111111111111` restored `ACTIVE`, `deadline_stages` `LIFT` fired. Expired approval remains as audit history by design.
  - `dl-cli-seed-synthetic-compact` (`seedKey=uat-wp02-compact`, `namespace=uatwp02`, `yearsSpan=1`) — exit 0 in 117.3s: 180,594 rows across 46 tables, 14,916 attempts, 60,069 journal lines, 14,278 journal entries, 65 merchants, 8,500 links, 14,275 Fake Rails transactions, `drift=0.0000`, `unbalancedEntries=0`, `invariantViolations=0`, `databaseViolations=0`, `plaintext=false`. Cleanup note: synthetic history is durable Sandbox setup data keyed by `seedKey` with a completion marker that prevents duplicate runs; destructive rollback is blocked by the append-only ledger and a Sandbox global reset would leave inconsistent partial history, so it is left as durable Sandbox-only setup data (no Live impact) and recorded honestly here.
  - **Cleanup outcome:** practice demo workspace reset via `dl-sbx-reset-merchant`; test link removed; emergency suspension lifted by the real worker so the merchant is `ACTIVE`; sandbox journal/audit history retained by design; synthetic durable Sandbox seed documented above. All runs are in SQLite `uat_v3_action_logs`.
- **Live Verification Runner evidence on deploy3:**
  - `vr-verify-golden` — PASSED (55 golden vector files verified).
  - `vr-verify-transcripts` — PASSED (frozen report/chrome/merchant transcripts match committed snapshots).
  - `vr-verify-companion` — PASSED (content snapshot current, zero exam leak).
  - `vr-verify-codegen` — PASSED (162 tables / 133 enums match PostgreSQL metadata).
  - `vr-verify-route-contract` — PASSED after deploy3 `--out` fix: `routes-policy OK (672 routes)`, 672 shipped vs 672 compared, 0 failures.
  - `vr-live-shadow-smoke` — PASSED (32/32 live-shadow matrix, scratch databases/Redis).
  - `vr-evolution-e2e`, `vr-ledger-shard-repair`, `vr-bench-smoke` — honest preflight failure because packaged test binaries (`evolution-e2e`, ledger shard-repair test) and `UAT_BENCH_TARGET_ENV` are not configured on this test server; never reported as green or skipped-pass.
- **Notes:** The test server was online throughout WP-02. Client-side LIVE writes are additionally preflight-gated and SQL actions assert `system_execution_plane = 'SANDBOX'` before any mutation. `DEV_MERCHANT_UNSCOPED` config is committed but not yet enabled on MoHANED; the role-admin grant for `pgw_uat_shadow` exists in local `service_uat.rs` and must be synced/rebuilt before the WP-04 deploy. Legacy L5 UI/API remains served until WP-03/WP-10.

---

## WP-03 — Frontend shell, 6 views, state API and Arabic RTL

- **Date:** 2026-12-24 UTC
- **Commit message:** `feat(uat): WP-03 v3.2 six-view SPA, state API and headless render gate`
- **Deliverables:**
  - `uat-studio/web/src/v3/**` — v3.2 SPA (no framework): `main.ts` bootstrap/router mount, `router.ts` (6 view routes plus not-found), `shell.ts` (top nav, active run/mode chip, locale toggle, skip link, footer), `api.ts` (bootstrap + CSRF client for state/runs/steps/checks/confirmations/defects/Data Lab/runners/environment/export), `dom.ts`, `i18n.ts` (English + Arabic chrome keys, RTL document locale), `styles.css` (logical-property light/dark/RTL/print styles), and views: `views/home.ts`, `views/walkthrough.ts`, `views/coverage.ts`, `views/datalab.ts`, `views/signoff.ts`, `views/glossary.ts`.
  - `uat-studio/server/routes/v3-state.ts` + wiring in `server/index.ts` — state/environment/run/step/check/confirmation/defect/export APIs backed by the v3 SQLite store and read-only verifier engine (`/api/v3/state`, `/api/v3/environment`, `/api/v3/runs*`, `/api/v3/signoff/export`).
  - `uat-studio/catalog/content/index.ts` — authored content registry placeholder (`STEP_CONTENT`/`getStepContent`); unauthored steps show an honest scheduled-later notice, not plan §5 notes.
  - `uat-studio/web/build.ts` — builds `web/src/v3/main.ts` to `dist/app.js` and copies `web/src/v3/styles.css` -> `dist/app.css`; `web/index.html` retitled `UAT Studio v3.2 — Payment Gateway Monolith`.
  - `uat-studio/web/headless-check.ts` — headless Chromium render gate (boots built SPA on a temporary server, drives all 6 views + Arabic RTL, fails on console/page/HTTP errors).
  - `uat-studio/test/v3-state.test.ts` — run lifecycle/isolation/reset, validation/CSRF/unknown-run guards, parameterized check gate (honest FAILED on missing required params without product API calls), and Markdown/JSON/CSV export tests.
  - Docs: `project-design/parts/08-testing/06-story-uat-studio.md` (§8.2 + frontmatter code/tests/gaps/history), `project-design/TRACKER.md`, generated `project-design` artifacts.
- **Gate (plan: build, typecheck, headless render with no console errors; 6 views; Arabic RTL kept):**
  ```text
  $ cd uat-studio && bun test
  99 pass
  0 fail
  11474 expect() calls
  Ran 99 tests across 12 files. [259.00ms]

  $ cd uat-studio && bunx --bun tsc --noEmit
  TSC_OK (exit 0)

  $ cd uat-studio && bun run build
  $ bun run web/build.ts
  [uat-studio/web] Built 1 bundle output(s) into /home/salem/payment-gateway-monolith/uat-studio/dist (v3.2 shell)

  $ cd uat-studio && bun web/headless-check.ts
  [headless] PASS home: {"h1":"One real payment, then the whole system","healthTiles":11,"chapters":15,"navLinks":5,"runChip":true,"gate":true}
  [headless] PASS client-navigation: http://127.0.0.1:38771/coverage
  [headless] PASS coverage: {"tabs":12,"items":231,"summary":"713 of 713 surface items mapped"}
  [headless] PASS coverage-search: 66 items match "sandbox"
  [headless] PASS walkthrough: {"h1":"Startup Safety Gates, Schema/Plane Fence, mTLS & 10-Binary Health","outlineChapters":15,"statusControls":4,"placeholder":true}
  [headless] PASS datalab: {"items":23,"title":"Seed Sandbox demo workspace (funded wallet, application, links, POS, token)","safety":true,"phraseInput":true,"logs":true}
  [headless] PASS datalab-confirmation: disabled before=true after=false
  [headless] PASS signoff: {"runners":9,"comparator":true,"defects":true,"exports":3}
  [headless] PASS glossary: {"terms":114,"recipes":12,"reset":true,"environment":true}
  [headless] PASS glossary-search: 3 terms match "idempotency"
  [headless] PASS arabic-rtl: {"lang":"ar","dir":"rtl","navHome":"الرئيسية","mainDir":"ltr"}
  [headless] PASS console-errors: 0 console error(s)
  [headless] PASS page-errors: 0 page error(s)
  [headless] PASS http-errors: 0 HTTP error response(s)
  [headless] Summary: 14 checks passed, 0 failed

  $ cd tests && bunx vitest run unit/guide-academy-contracts.test.ts unit/uat-redesign-contracts.test.ts
  Test Files  2 passed (2)
       Tests  18 passed (18)
  ```
- **Notes:** The served frontend is now v3.2; legacy L5 modules/tests remain in source for compatibility and root contracts until WP-10. The `bun run build` output is local; WP-04 will deploy the shell and authored content together on MoHANED. Step 1 still shows the honest unauthored placeholder until WP-04 writes Chapter 1 and `act09-s02`.

---

## WP-03 fix — Environment diagnostics object-storage mTLS probe (`EPROTO`)

- **Date:** 2026-12-24 UTC
- **Symptom:** `/glossary` → **Live environment diagnostics** showed **Object storage daemon** as **Unreachable** with `EPROTO: The TLS handshake failed. Does the server speak TLS on this port?`.
- **Root cause:** The object-storage daemon on `https://127.0.0.1:4095` requires a client certificate on every route (including `/v1/health`) and pins each client CN to its execution plane. UAT Studio's probe sent no client certificate, and the unit only loaded the Sandbox leaf (`obj-client-*`), which is rejected on the default Live plane (`403 forbidden`). This was a WP-03 probe defect, not missing WP-04 content.
- **Fix:**
  - `backend-rs/bins/pgctl/src/service_uat.rs` — `pg-uat-studio.service` now loads `obj-live-client-cert`/`obj-live-client-key` from `/etc/pg/credentials/pg-core-back/object-storage-live-client.{crt,key}` beside the existing Sandbox leaf; updated the unit test and added the missing `#[allow(clippy::too_many_arguments)]` on the WP-02 `deploy()` helper so `clippy -D warnings` passes.
  - `uat-studio/server/routes/v3-state.ts` — `probeObjectStorage()` presents the Live client certificate and internal CA from `$CREDENTIALS_DIRECTORY` over TLS, requires HTTP 200 with `{"ok":true}` and reports `health ok (<mode>)`; missing credentials still fail closed rather than faking success. All environment probes now run concurrently, so an unreachable service is bounded by one 2.5 s timeout instead of stalling the request past Bun's 10 s idle timeout.
  - `uat-studio/web/src/v3/views/glossary.ts` — diagnostics detail cell no longer prints a duplicated `· HTTP 200`.
  - `uat-studio/test/v3-environment-mtls.test.ts` — real client-certificate-requiring TLS server proving the probe succeeds with the credentials directory and fails with `EPROTO`/TLS handshake without it.
- **Live verification (payment-gateway-local-test):**
  - `cd uat-studio && bun test` — 113 pass / 0 fail / 11,666 expect() calls / 15 files; `bunx --bun tsc --noEmit` exit 0; `bun run build` built the v3.2 bundle; `bun web/headless-check.ts` — 16 checks passed / 0 failed / 0 console errors / 0 page errors / 0 HTTP error responses.
  - `cd backend-rs && cargo fmt --all --check`; `cargo test -p pgctl --bin pgctl` — 519 pass / 0 fail; `cargo clippy -p pgctl --all-targets -- -D warnings` clean; `cargo build --release --locked -p pgctl` finished.
  - `./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose` — exit 0 in 152 s (final deploy with concurrent probes); state backup + Google Drive round-trip drill PASSED (8 checks), pre-deploy server backup `76a27005-5095-47ab-81f7-560677f24174` + scratch restore drill `b555d809-d210-4ccc-a3e8-0f0aa44901a0` PASSED, watch window 2 min clean, `pg-uat-studio.service` active with the new credentials.
  - Live `GET http://127.0.0.1:5299/api/v3/environment` — 8/8 probes ok; object storage: `{ok:true, status:200, detail:"health ok (FS_LOCAL)", url:"https://127.0.0.1:4095"}`.
  - Cached-Chromium check of `http://localhost:8448/glossary` — **Object storage daemon** row is **Reachable** / `health ok (FS_LOCAL) · HTTP 200`; Journey Home health strip tile is green for `object-storage-daemon-rs`; 0 console errors and 0 page errors.
- **Deployment:** To pick up future unit/credential changes, rebuild release `pgctl` (so the rendered unit includes `obj-live-client-*`) and run `./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes`.

---
