# Phase 0 — UAT inventory & migration-parity (R8) truth pack

Status: factual inventory for the UAT redesign. No design proposal, no product edits.
Written only to this file. Repository: `/home/salem/payment-gateway-monolith` (git HEAD `135f1570`), working tree otherwise clean except `design/16-uat-redesign/` (untracked).

Evidence method:
- Read-only live checks: `GET http://127.0.0.1:5299/api/health`, `/api/catalog`, `/api/runs`, `GET /`, `/app.js`, `/app.css`.
- Local read-only test run: `cd uat-studio && bun test` → **11 pass, 0 fail, 7168 expect() calls, 2 files, 277 ms**.
- Static inspection of `uat-studio/**`, `backend-rs/**`, `project-design/**`, `design/**`, `docs/**`, `scripts/**`, `tests/**`, `.github/workflows/**`.
- Search exclusions per instruction/task: `.git`, `node_modules`, `target`, `dist`; old UAT round outputs `design/16-uat-redesign/concepts-round-{1,2}/`, `design/16-uat-redesign/prompt-planning-history/`, and other agents' live drafts under `design/16-uat-redesign/round-3/truth/` (also `human-thoughts-ignore-not-for-ai-agent/`).
- No browser UI session was opened in this pass (static view code + HTTP 200 assets checked); marked **NOT VERIFIED visually**.
- No live Data Lab POST/execute was sent (it writes action logs to SQLite); live execution is **NOT VERIFIED** here.

---

## 1. What UAT Studio is and shows today

### 1.1 Files and runtime

| File/dir | Lines | Role |
| :--- | ---: | :--- |
| `uat-studio/catalog/types.ts` | 235 | All catalog types (`UatStep`, `StoryAct`, `DataLabAction`, coverage items, `RustParityStatus`, `CheckKind`, `StepVerdict`). |
| `uat-studio/catalog/index.ts` | 103 | Assembles `STORY_ACTS`, `ALL_STEPS`, lookup maps, `getCatalogSummary()`, `UAT_CATALOG`. |
| `uat-studio/catalog/acts-*.ts`, `act-07-integration.ts`, `act-16-evolution.ts` | 7 files, ~12.6k | 18 acts / 80 steps / 550 checks. |
| `uat-studio/catalog/coverage.ts` | 1678 | Worker, transcript, safeguard, bug, Rust-deviation, route, Data Lab, Evolution arrays. |
| `uat-studio/server/index.ts` | 729 | `Bun.serve` API + SPA static serving. |
| `uat-studio/server/parityRunner.ts` | 809 | Run metrics, run comparison (called "parity"), Markdown/CSV exports. |
| `uat-studio/server/db.ts` | 1116 | `bun:sqlite` store (WAL), 5 tables, starter-run seeding, snapshot import/export. |
| `uat-studio/server/dataControl.ts` | 1459 | Data Lab allowlisted CLI/HTTP/SQL execution. |
| `uat-studio/server/stackProbe.ts` | 294 | 15-endpoint stack health probe. |
| `uat-studio/web/src/main.ts` | 1696 | SPA shell, state, command palette, modals, 5 views, event handlers. |
| `uat-studio/web/src/api.ts` | 1003 | Client API, run-text interpolation, stats, normalizers, compare mapping. |
| `uat-studio/web/src/i18n.ts` | 290 | EN/AR UI dictionary + verdict/parity badge helpers. |
| `uat-studio/web/src/views/*.ts` | 450+811+353+487+273 | Dashboard, Story, Data Lab, Coverage, Export. |
| `uat-studio/web/src/styles.css` | 1964 | Theme tokens, layout, pills (incl. `--rust501`). |
| `uat-studio/test/catalog.test.ts` | 335 | 7 tests: catalog integrity/chronology/cross-reference/commands. |
| `uat-studio/test/server.test.ts` | 233 | 4 tests: in-memory server, CRUD, compare, exports, Data Lab dry-run guards. |
| `uat-studio/dist/*` | untracked | Built `index.html`, `app.js` (172,608 B live), `app.css` (39,419 B live); server returns 503 if `dist/index.html` absent (`server/index.ts:191-198`). |

Live service: `pg-uat-studio.service` runs `/usr/local/bin/bun run server/index.ts` as `pguat`, `WorkingDirectory=/opt/pg-uat/current/uat-studio` → `/opt/pg-uat/releases/v0.1.0-e16019f1`, `UAT_DB_PATH=/var/lib/pg-uat/uat-studio.sqlite` (systemd unit inspected via `systemctl cat pg-uat-studio`). Live `types.ts`, `coverage.ts`, `server/parityRunner.ts`, `server/index.ts` are byte-identical to the repo copies (`diff -q` no output).

### 1.2 Catalog counts and structure

Live `GET /api/health` (`server/index.ts:241-249`) and `GET /api/catalog` (`/api/catalog`, `server/index.ts:252-269`) return the same summary as repo `getCatalogSummary()` (`catalog/index.ts:68-89`):

```
acts 18 | steps 80 | checks 550 | workers 33 | transcripts 26 | safeguards 27
routes 145 | knownBugs 9 | rustDeviations 10 | dataActions 27 | evolution 9 | minutes 1613
```

**Acts** (live `/api/catalog`; `catalog/acts-*.ts`):

| Act | Theme | Steps | Checks | Est. min |
| ---: | :--- | ---: | ---: | ---: |
| 1 | Cluster boot, mTLS, Admin MFA, staff governance | 4 | 30 | 55 |
| 2 | Platform settings, comms, templates, outbox | 4 | 27 | 50 |
| 3 | Parallel Sandbox plane & 20-protocol Fake Rails | 4 | 30 | 65 |
| 4 | Payment catalog (gateway, AI importer, wizard, credentials, rails, circuit breakers) | 4 | 30 | 75 |
| 5 | Merchant onboarding / KYB / quarantine / activation | 4 | 34 | 75 |
| 6 | Merchant workspace (wallets, apps, tokens, webhooks, Sandbox Studio, Admin 360) | 4 | 31 | 85 |
| 7 | Provider integration lab (Al-Noor) | 10 | 61 | 228 |
| 8 | Opening day / 9 collection modes / 5 checkout renderers | 4 | 31 | 95 |
| 9 | Chaos, UNKNOWN recovery, operator cases, workers | 4 | 30 | 90 |
| 10 | Pricing, append-only ledger, shards, reconciliation | 4 | 29 | 110 |
| 11 | Statements, cash-outs, refunds, disputes | 4 | 26 | 105 |
| 12 | Four-eyes governance & immutable audit | 4 | 24 | 115 |
| 13 | AML confidential zone, incidents, CBL filings | 4 | 25 | 120 |
| 14 | Dynamic report engine SDK | 4 | 28 | 55 |
| 15 | Backups, PITR drills, object vault, monitor, seeder | 4 | 26 | 55 |
| 16 | Evolution v2 (7 steps) | 7 | 43 | 140 |
| 17 | Guide v2, Academy, public certificates, Companion | 4 | 25 | 50 |
| 18 | "Rust/ntex Release Crucible" verification gates, live-shadow, sign-off | 3 | 20 | 45 |

Every act has `chapterTag` `Act N · ...`, sequential `id` `act-NN`, prologue/epilogue, `personas`, `estimatedMinutes`, and `sceneTitle` `Scene N.M · ...`; enforced in `test/catalog.test.ts:22-51`.

**Steps.** `UatStep` fields (`catalog/types.ts:90-118`): `id`, `actId`, `sceneTitle`, `title`, `narrative`, `portal`, `routePath`, `persona`, `requiredAuthorities`, `estimatedMinutes`, optional `beforeYouStart`, `glossary`, `learning { whyItExists, underTheHood, keyInvariants, guideRefs, academyRefs, watchOutFor }`, `checks`, `apis`, `workers`, `transcripts`, `safeguardCards`, `dataActionIds`, `rustParity { status, note, deviationIds? }`, `knownBugIds?`.
- 80 unique step IDs, 80 `rustParity` blocks: **54 `EXACT`, 22 `KNOWN_DEVIATION`, 4 `CLI_GATE`** (4 CLI_GATE = `act16-s04`, `act17-s04`, `act18-s01`, `act18-s02`).
- Steps referenced 34 unique DEV/501 IDs (33 `DEV-###` + `RUST-501-SERVER-PDF`) across notes/ids. Only 10 are in `RUST_DEVIATIONS`; **24 DEV IDs appear in step notes/`deviationIds` but are absent from the deviation coverage array**: `DEV-003, 014, 015, 016, 017, 018, 021, 025, 033, 036, 040, 041, 051, 055, 075, 077, 078, 079, 080, 082, 083, 084, 090, 092`.
- 44 steps reference `workers`, 9 `transcripts`, 21 `safeguardCards`, 68 `dataActionIds`, 10 `knownBugIds`.

**Checks.** 550 unique check IDs; `UatSubCheck` fields (`types.ts:42-57`): `id/kind/label/detail/howTo?/command?/expectedOutcome/help?`.
- Kinds (`types.ts:31-40`): `UI_BUTTON` 118, `INVARIANT` 101, `ROUTE` 79, `DIALOG` 73, `PARITY` 63, `API` 61, `WORKER` 42, `TRANSCRIPT` 8, `LINK` 5.
- All 550 have `howTo`, `detail`, `expectedOutcome`; **130 checks on 56 steps have a copyable `command`**; **only 1 check has `help`** (`act02-s04-c6`, asserted by `test/catalog.test.ts:136-151`). 11 checks mention `DEV-`/`501`/`TypeScript`/`TS` in their JSON.
- `PARITY` kind distribution: `acts-01-04.ts` 14, `acts-05-06.ts` 7, `act-07-integration.ts` 0, `acts-08-11.ts` 14, `acts-12-15.ts` 11, `act-16-evolution.ts` 1, `acts-17-18.ts` 16 (= 63). These are mostly ordinary product/API/UI verification checks carrying the legacy kind label, not tests of two implementations; only act 18 checks 1–3 are pure "review DEV notes" checks (`acts-17-18.ts:1011-1052`).

**Coverage arrays** (`catalog/coverage.ts`):
- `WORKER_COVERAGE` (`:16-355`): 33 workers/loops — layers `CORE_BASE` 20, `CORE_STORAGE` 8, `CORE_TIMER` 2, `FAKE_RAILS` 3; `rustStatus` `PORTED` 27, `PARTIAL_DEVIATION` 4 (lines 25, 267, 297, 351), `N/A` 2.
- `TRANSCRIPT_COVERAGE` (`:361-603`): 26 — `REPORT_ENGINE` 5, `MIGRATION_PROMPT` 6 (report/chrome schema migration prompts — product feature, not TS→Rust), `GATEWAY_AI_IMPORTER` 8, `REGULATORY_SCHEMA` 7; `rustParity` `EXACT` 20 / `KNOWN_DEVIATION` 6.
- `SAFEGUARD_COVERAGE` (`:609-637`): 27 cards; only `sg-release-reservation` has `wiredInUi: false`.
- `KNOWN_BUGS` (`:643-725`): 9 (`BUG-01`..`BUG-08`, `BUG-10`); 3 resolved, severity MEDIUM 4/HIGH 3/LOW 2, all `affectsStacks: "BOTH"`.
- `RUST_DEVIATIONS` (`:727-814`): 10 rows — 9 accepted behavioral notes (`DEV-019, 037, 046, 047, 049, 050, 053, 063, 076`) + `RUST-501-SERVER-PDF`; all linked to steps.
- `PORTAL_ROUTE_COVERAGE` (`:821-976`): 145 routes — `admin-front` 79, `merchant-front` 42, `fake-rails-front` 14, `companion-app` 6, `checkout-front` 4.
- `DATA_LAB_ACTIONS` (`:983-1590`): 27 actions — `VERIFICATION_GATE` 7, `CLI_SEEDER` 6, `PG_SCOPED_RESET` 6, `SANDBOX_API` 4, `FAKE_RAILS` 4; plane SANDBOX 14/LOCAL_CLI 7/FAKE_RAILS 4/BOTH 2; risk SAFE 16/MODERATE 9/DESTRUCTIVE 2; 17 have `params`; 9 require confirmation phrases.
- `EVOLUTION_COVERAGE` (`:1596-1678`): 9 features (`EVO-CONFIG-V1`, `EVO-FLAGS`, `EVO-POLICIES`, `EVO-WORKERS-OPS`, `EVO-SANDBOX-SYNC`, `EVO-V2-TOKENS`, `EVO-EVENT-FEED`, `EVO-STATEMENT-FORMATS`, `EVO-JWKS`), all mapped to `act16-s01..s07` and Data Lab actions.
- Every coverage item has ≥1 valid `stepIds` entry (verified by `test/catalog.test.ts:177-200`); that is the only cross-reference validation — coverage means "a manual step claims it", not that an automated test checks the item.

**Notable catalog/documentation drift:**
- `uat-studio/README.md:40-46` counts match live (18/80/550/145/26/27/9/10/27/9/1,613).
- `project-design/parts/08-testing/06-story-uat-studio.md:122` and `project-design/parts/08-testing/01-suite-catalog.md:201-202` / `00-strategy.md:93` / `01-core-back/11-tests-and-benchmarks.md:106` still say **10 tests / 6,418 assertions, 17 acts/70 steps/489 checks**; actual is 11 tests / 7,168 assertions, 18/80/550 (`bun test` output above). Generated `project-design/PROJECT_DESIGN.md` repeats these (e.g. lines 6251, 14652).
- `docs/runbooks/testserver-deployment.md:165-166` says 17 acts / 70 steps / 489 checks and release `v0.1.0-508e5b9e`; live release is `v0.1.0-e16019f1` and live health reports 18/80/550.
- `project-design/parts/08-testing/06-story-uat-studio.md:24` lists `tests/unit/ci-content-playwright-gates.test.ts` as a UAT test; that file contains no UAT reference (only CI workflow assertions).

### 1.3 UI views (all rendered as HTML strings in TS, no component framework)

`web/src/main.ts`: 5 views (`type ViewId = "dashboard" | "story" | "datalab" | "coverage" | "export"`, `:46`), topbar nav and view switch (`:807-875`), theme/locale persisted in localStorage (`:136-141`), command palette (`:260-378`), run create/edit modal, defect modal, data-action modal, toasts, action switch cases (`:1087-1531`).

1. **Dashboard** (`views/DashboardView.ts`, 450 lines): run selector/stats ring, `Continue Story`, New Run/Run Settings, `Start provider integration lab` jump to `act07-s01`, collapsible **5-Minute Orientation** (`:311-380`), **Live Stack Health & Portals** card with `Probe Live Stack` (`:383-421`, probe has 15 services in `server/stackProbe.ts:224-263`), **Story Roadmap** act cards (`:59-118`, `:410-421`), Active Run Defects + Known Codebase Bugs Watchlist (`:424-447`). Act cards show parity chips: `Has 501 Boundary` / `Accepted Note` / `Exact` (`:67-86`); verdict strip shows `501 Boundary: ${stats.rust501}` (`:274`).
2. **Story Walkthrough** (`views/StoryView.ts`, 811 lines): left act/step rail with expand/filter/search (`:150-320`), scene header with parity badge (`:339-346`) and **Platform Note (<RustParityStatus>)** + `deviationIds` pills (`:366-379`), narrative (`:400-407`), Before You Start (`:408-424`), 5 learning tabs (`why/glossary/invariants/watch/refs`, `:425-439`), interactive checklist with check-kind filter including `PARITY` (`:45-80`, `:441-607`), API/worker/transcript/safeguard reference strip (`:609-660`), inline Data Lab actions (`:662-693`), Verdict & Evidence controls including `501 Expected` (`:52-60`, `:695-793`), prev/next navigation and Finish→Export (`:795-808`).
3. **Data Lab** (`views/DataLabView.ts`, 353 lines): append-only safety banner listing 11 protected tables (`:26-38`, `:214-227`), category tabs (`:239-255`), 27 action cards with risk/plane/category chips, safety note, params inputs, Dry-Run Preview + Run Action buttons (`:83-185`), Evolution v2 two-action help cards (`:62-81`, `:262-298`), live output console (`:300-322`), persistent execution history table (`:324-350`).
4. **Coverage** (`views/CoverageView.ts`, 487 lines): search + 7 tabs — Workers, Portal Routes (portal filter chips), Transcripts (& Dev Status), Safeguards, Known Bugs, Evolution v2, **Deviations & 501 Boundaries** (`:80-87`); rows show aggregate step run status and step/data-action jump buttons; parity tab renders `catalog.rustDeviations` with `RUST_501` vs `DEVIATION` pills (`:397-445`).
5. **Compare & Export** (`views/ExportView.ts`, 273 lines): "Baseline vs Candidate Run Comparator" (Run A/B selects, Compare Runs button, KPI cards Matching Pass / Regressions in B / **501 Boundaries** / **Known Deviations** / Mismatches / Improvements in B, filter tabs incl. 501/Deviations, table with **Deviation Status** column) (`:74-209`); downloads: Markdown Sign-Off, JSON backup, Defects CSV, import snapshot (`:211-271`).

Client API (`web/src/api.ts`): `UatCatalog` + legacy aliases (`:81-93`); `resolveRunText` interplates 18 `{{token}}` placeholders (`:323-378`); `buildPortalUrl` (`:397-432`); `computeRunStats` includes `rust501` (`:434-502`); normalizers `normalizeStackProfile` treats legacy `TS/RUST/HYBRID` as `LOCAL` (`:559-567`), `normalizeDefectStack` maps legacy `TS/RUST` to `BACKEND` (`:564-567`); compare mapping maps server `MATCH_PASS`/`KNOWN_DEVIATION_DIFF`/`EXPECTED_RUST_501` to UI categories (`:650-670`, `:948-982`). `i18n.ts`: `tabRustParity` keys EN/AR (`:89`, `:181`), `parityComparator` (`:92`, `:183`), `RUST_501_EXPECTED` labels (`:207-208`, `:226`, `:243`), `rustParityBadge()` (`:250-258`). `styles.css`: `--rust501`, `--rust501-soft`, `.pill-rust`, `.dot-rust`, `.verdict-btn[data-verdict="RUST_501_EXPECTED"]` (`:30-31, 74-75, 464-466, 526-528, 549, 1083-1085, 1629`).

### 1.4 Backend HTTP routes (`server/index.ts`)

All under `/api/*`; localhost CORS (`:87-99`), no auth. Routes:
- `GET /api/health` `:241-249` (ok/service/version/now/dbPath/catalogSummary)
- `GET /api/catalog` `:253-269` (summary/acts/dataActions/evolution/coverage)
- `GET /api/compare?runA=&runB=` `:272-293` (calls `compareRunsParity`; 404 message says "parity comparison")
- `GET/POST /api/runs` `:296-311`; `POST /api/runs/import` `:314-342`
- `PATCH/DELETE /api/defects/:id` `:345-371`
- `GET/PATCH/DELETE /api/runs/:id` `:374-408`
- `GET /api/runs/:id/progress` `:411-425`
- `PUT /api/runs/:id/steps/:stepId` `:428-449`
- `POST /api/runs/:id/steps/:stepId/checks/bulk` `:452-487`
- `PUT /api/runs/:id/steps/:stepId/checks/:checkId` `:490-520`
- `GET/POST /api/runs/:id/defects` `:523-545`
- `POST /api/runs/:id/probe` `:548-565` (probes configured URLs, default 2500 ms)
- `GET /api/runs/:id/actions?limit=` `:568-578`
- `POST /api/runs/:id/actions/:actionId` `:581-623` (dryRun/confirmPhrase/params; Data Lab)
- `GET /api/runs/:id/export/markdown?compareWith=` `:626-642`
- `GET /api/runs/:id/export/json` `:645-656`
- `GET /api/runs/:id/export/defects.csv` `:659-674`
- Static SPA fallback `:689-693` + path-traversal guard `serveStaticAsset` `:151-215`.

### 1.5 SQLite

Schema in `server/db.ts:432-500`: WAL, `foreign_keys=ON`, `busy_timeout=5000`:
- `uat_runs(id PK, name, tester_name, stack_profile, notes, urls_json, created_at, updated_at)`
- `step_results(run_id, step_id, verdict, notes, evidence, observed_status, duration_minutes, updated_at, PK(run_id,step_id), FK→uat_runs CASCADE)`
- `check_results(run_id, step_id, check_id, checked, updated_at, PK(run_id,step_id,check_id), FK CASCADE)`
- `defects(id PK, run_id, step_id, title, severity, stack, status, repro_notes, expected_behavior, actual_behavior, created_at, updated_at, FK CASCADE)`
- `action_logs(id PK, run_id, action_id, dry_run, ok, summary, output_text, duration_ms, created_at, FK CASCADE)`
- Indexes `:496-499`.

Seeding: `seedStarterRunsIfEmpty` (`:503-540`) creates `run-local-default` (LOCAL, "Rust Stack — Local Full Story Walkthrough") and `run-staging-default` (STAGING, "Rust Stack — Staging Release Candidate") only when table is empty. Export/import snapshot `formatVersion:1` `:966-1019`.

Observed:
- Live `GET /api/runs` returns **2 runs**: `run-local-default`, `run-staging-default` (`testerName UAT Team`, localhost URLs). Runbook tracks (`run-ayoub`, `run-salem`, etc.) are **not present** on this live service.
- `/var/lib/pg-uat/uat-studio.sqlite` is mode `0750 pguat:pguat` — **unreadable by this user**; contents not verified directly.
- Repo `uat-studio/data/uat-studio.sqlite` (untracked, 61,440 B, read-only query) is a stale dev DB with 3 old runs: `run-ts-default` (TS Stack, profile TS), `run-rust-default` (Rust/ntex Stack — Parity Walkthrough, RUST), `run-01eb601a` (Test 1, RUST); all result/defect/action tables 0 rows. It is **not** the live service DB.
- `db.ts:235-285` accepts `RUST_501_EXPECTED` as a valid persisted verdict and maps legacy stack/defect values (`TS`, `RUST`, `HYBRID`) for old SQLite rows.

### 1.6 Data Lab — listed vs wired

Catalog: 27 actions (`coverage.ts:983-1590`). Server dispatch (`dataControl.ts`):
- 20 allowlisted CLI recipes (`ALLOWLISTED_CLI_RECIPES`, `dataControl.ts:119-323`), with env/key guards and 120 s timeout (`:13-15`, `:340-443`).
- Mapping check across the 13 CLI/verification actions: 12 resolve to an allowlisted recipe; **`cli-seed-sandbox-providers` has no matching `idAliases`/`matchSubstrings` in `ALLOWLISTED_CLI_RECIPES`** → execute returns `400 ACTION_NOT_ALLOWLISTED` (`dataControl.ts:1401-1407`); dry-run shows catalog `previewCommands` only. Underlying CLI exists (`core-rs seed sandbox-providers`, `bins/core-rs/src/main.rs:122`, `seed/sandbox_providers.rs`).
- 4 Sandbox API actions built by `buildSandboxHttpRequest` (`:457-619`; admin default `/api/v1/admin/sandbox/...`, merchant `/api/v1/merchant/sandbox/...`; requires pasted bearer token) and 4 Fake Rails actions by `buildFakeRailsHttpRequest` (`:623-755`; `/control/*` with control/seeder token or admin proxy).
- 6 PG scoped reset plans (`buildPgResetPlan` `:859-1072`): onboarding/KYB, links/POS, webhooks/notifications, jobs/inquiries, academy certificates, full-sandbox DB script. `assertNoAppendOnlyTables` protects 11 tables (`:17-29`, `:846-857`); PG execution checks `system_execution_plane` and blocks LIVE unless `allowLivePlane=true` (`:1149-1177`); full DB reset prints commands unless `runScript=true` (`:1088-1127`).
- Dry-run always returns preview and logs an action (`:1367-1390`); live execute enforces exact `confirmPhrase` (`:1349-1365`) and logs result (`:1437-1457`).

Not tested: only two dry-run interactions are covered by automated tests: `sbx-reset-global` dry-run + wrong confirmation phrase, and `pg-reset-onboarding` dry-run (`test/server.test.ts:189-232`). No test performs CLI execution, real HTTP action call, or PG reset; no live Data Lab action was executed in this pass. The test server's sandbox/Fake Rails availability is the separate Data Lab investigator's scope.

### 1.7 Genuinely tested vs just listed

Automated tests that exist (all pass locally):
- `test/catalog.test.ts` (7 tests): act sequencing/ids/chapter tags/prologues/epilogues/step titles (`:22-51`); unique step/check IDs, learning/beforeYouStart/glossary minimums, >=6 checks/step, no stale TS/dual-stack/localhost strings, valid template tokens, no `ssh`-prefixed commands, valid `dataActionIds` (`:53-134`); one plain-English help fixture (`:136-151`); coverage array counts and 1+ valid step link each, Evolution covers every Act 16 step, only `RUST-501-SERVER-PDF` is `RUST_501`, no step is `RUST_501_DEFERRED` (`:153-229`); 18 Run Settings placeholders resolve for a remote profile and **every command present (130) passes `bash -n`** (`:231-270`); Act 7 lab step/check/API/wizard-gap truth strings (`:273-299`); provider-policy/portal/mirror truth strings (`:301-334`).
- `test/server.test.ts` (4 tests, in-memory SQLite, serves repo `dist`): `/api/health` + SPA assets (`:25-46`); `/api/catalog` counts + starter runs (`:48-81`); step verdict/check persistence, bulk toggle, defect + CSV formula neutralisation, `/api/compare`, Markdown report, JSON export/import round-trip (`:83-187`); Data Lab dry-run + confirmation phrase + append-only PG dry-run (`:189-232`).
- `tests/unit/guide-academy-contracts.test.ts:201-258`: imports catalog module, asserts 18 acts / 80 steps / 550 checks / 145 routes / 27 actions / 9 Evolution features, Act 7/16 shape, provider/privacy truths; does not assert `RUST_DEVIATIONS`.
- `tests/unit/fresh-deploy-workflow.test.ts:37,50`: asserts Fresh workflow builds UAT and includes `uat-studio` in lockfile list.
- `.github/workflows/ci.yml:190-201` `uat-studio` job: `bun install --frozen-lockfile`, `bun run build && bun test`. No Playwright/browser test for the UAT SPA (documented gap `project-design/parts/08-testing/06-story-uat-studio.md:30,127`).

What is **just listed / manual**:
- The 550 sub-checks and 80 step verdicts are manual tick-boxes/verdicts persisted in SQLite; no test executes a product flow, probes a listed endpoint/worker, or verifies a transcript/safeguard/route against the running stack. `PARITY`/`INVARIANT`/`API`/`WORKER` kinds are labels only.
- `stackProbe` (15 endpoints) is not covered by tests; live probe not run in this pass.
- The 27 coverage arrays are only cross-reference-validated (valid step IDs); claims like "ported", "wiredInUi", "EXACT", "KNOWN_DEVIATION" are static data.
- Downloads Markdown/JSON/CSV are tested server-side; UI views/markdown rendering, modal flows, palette, compare view, and the actual SPA JS behavior are not tested.
- Data Lab live execution paths (CLI spawn, HTTP calls, SQL transactions) are not tested; one Catalog action has no allowlist binding (see 1.6).

---

## 2. R8 migration-parity inventory (entire repo, excluding `node_modules`/`target`/`dist`/`.git`)

R8 text (`design/16-uat-redesign/final-plan.md:77`): *"Remove TypeScript-to-Rust migration parity; no migration-parity UI, scripts, docs or tests remain. Behaviour they alone covered is re-covered in Rust. Money parity checks (ledger, backup, storage) are real product features and stay."* Note `design/15-system-finalization/00_full_system_finalization_plan.md:128` already said "Retire `TS` / `HYBRID` parity framing (`run-ts-default`, deleted `backend-rs/tools/parity/*`, `core-back`, `deploy/`)"; that retirement is only partial in UAT.

### 2.1 Search totals (repo scan; raw term matches include product money parity)

| Term / regex (case-insensitive where noted) | Files | Lines/hits | Notes |
| :--- | ---: | ---: | :--- |
| `parity` | 347 | 1713 | by top dir: `backend-rs` 814 (incl. reports/DEVIATIONS), `project-design` 298, `uat-studio` 257, `design` 233, `companion-app` 47, `admin-front` 40, `docs` 9, `tests` 5, etc. Includes real product money/state parity. |
| `rustParity`, `RustParityStatus`, `parityRunner`, `compareRunsParity` | 21 | 151 | 19 UAT files (149) + `project-design/PROJECT_DESIGN.md` 1 + `parts/08-testing/06-story-uat-studio.md` 1. |
| `/api/compare`, `compareRuns(`, `compareWith` | 7 | 17 | `server/index.ts`, `server/parityRunner.ts`, `test/server.test.ts`, `web/src/{api,main}.ts`, part 06 + generated PROJECT_DESIGN. |
| `TypeScript[-→ ]to[-→ ]Rust` / `TS→Rust` etc. | 11 | 12 | `backend-rs/{README,IMPLEMENTATION_TRACKER}`, `bins/pgctl/src/{cli,commands_cutover,cutover/plan,cutover/preflight}.rs`, `tests/unit/system-finalization.test.ts`, `design/14-rust-port/08...`, `design/15-system-finalization/01...`, `final-plan.md`, `TRACKER.md`. |
| `TypeScript parity` / `TS parity` / `parity with TypeScript` | 31 | 39 | 28 backend-rs files (incl. 2 DEVIATIONS, 2 PARITY), 7 project-design, 3 design, 1 docs. |
| `DEVIATIONS.md` | 54 | 80 | 52 backend-rs files, 10 UAT files, 5 project-design, 13 design (some overlap per category; counts are files with matches). |
| `DEV-###` | 62 | 434 | 310 backend-rs (DEVIATIONS 236), 95 UAT, 25 design, 4 project-design. |
| `RUST_501`/`RUST-501`/`KNOWN_DEVIATION`/`CLI_GATE`/`RustDeviation`/`rustDeviations` | 23 | 120 | 115 UAT lines, 4 project-design, 1 design. |
| word `501` | 87 | 181 | UAT 50, backend-rs 71 (many true HTTP/route contract tests), project-design 44, docs 3, design 6, others. |
| `ts_origin` / `tsOrigin` | 51 | 1945 | 672 in `routes-policy.json`, 612 in route-inventory `routes.json`, 545 in `edge-routes.json`; rest ~116 code/test lines. Provenance field for TS source file/line. |
| `tools/parity` path string | 24 files | 87 | **directory already deleted**; dangling references remain in docs, README, tests/parity, cutover, tools/live, project-design. |
| `PARITY.md` or `DEVIATIONS.md` | 54+ | 109 | 28 UAT/8 design/6 tracker/etc for `DEVIATIONS.md`; `PARITY.md` refs in README, project-design, etc. |
| Rust fn names containing `typescript`/`_ts_`/`parity` (test-attributed) | 313 `.rs` files | 450 fn names | Mostly tests named `*_match_the_typescript*` pinning historical contracts; 6 `*_parity.rs` test targets below. |

Raw `parity` counts by UAT file: `server/parityRunner.ts` 31, `catalog/acts-12-15.ts` 31, `acts-08-11.ts` 30, `acts-01-04.ts` 30, `acts-17-18.ts` 29, `catalog/coverage.ts` 28, `acts-05-06.ts` 15, `web/src/views/StoryView.ts` 12, `act-07-integration.ts` 10, `act-16-evolution.ts` 8, `web/src/i18n.ts` 6, `web/src/api.ts` 5, `catalog/types.ts` 5, `CoverageView.ts` 4, `server/index.ts` 4, `ExportView.ts` 3, `DashboardView.ts` 3, `test/catalog.test.ts` 2, `test/server.test.ts` 1 (sum 257). No `parity` match in `web/src/views/DataLabView.ts`.

`backend-rs/tools/parity/` is **absent** (`ls backend-rs/tools` = `allocator-bench`, `lab`, `live`; `git ls-files | grep parity` has no `tools/parity`), yet `backend-rs/tests/parity/run-ci.sh:7` and docs still invoke it.

### 2.2 UAT Studio touchpoints (exact files/lines and classification)

| File:lines | What is there | Class |
| :--- | :--- | :--- |
| `catalog/types.ts:16-20` | `RustParityStatus = EXACT / KNOWN_DEVIATION / RUST_501_DEFERRED / CLI_GATE` | **REMOVE** |
| `types.ts:28` | `StepVerdict` includes `RUST_501_EXPECTED` | **REMOVE + migrate stored rows** |
| `types.ts:40` | `CheckKind` includes `"PARITY"` | **REMOVE + reclassify 63 checks** |
| `types.ts:112-116` | `UatStep.rustParity { status, note, deviationIds? }` | **REMOVE** (preserve prose facts if unique) |
| `types.ts:167` | `WorkerCoverageItem.rustStatus: PORTED|PARTIAL_DEVIATION|N/A` | **REMOVE/RENAME** (port-era metadata; 33 entries) |
| `types.ts:176` | `TranscriptCoverageItem.rustParity` | **REMOVE** (26 entries) |
| `types.ts:196-202` | `RustDeviationItem` | **REMOVE** |
| `types.ts:231` | `UatCatalogSummary.totalRustDeviations` | **REMOVE** |
| `types.ts:9-14` | `StackProfile` doc comment says "TypeScript backend was retired, no TS or hybrid profile" | **REWORD** (not parity UI) |
| `catalog/coverage.ts:731-813` | `RUST_DEVIATIONS` (9 DEV + RUST-501-SERVER-PDF) | **REMOVE** |
| `coverage.ts:369-600` | 26 `rustParity: "EXACT"/"KNOWN_DEVIATION"` lines in `TRANSCRIPT_COVERAGE` | **REMOVE field/values**; keep transcripts (incl. product `MIGRATION_PROMPT` 6) |
| `coverage.ts:25,267,297,351` | 4 workers `rustStatus: "PARTIAL_DEVIATION"` (2 `N/A` at lines 331, 343) | **REMOVE/RENAME** with worker field |
| `coverage.ts:1078,1126` | "byte-for-byte parity" of report transcripts; "snapshot SHA-256 parity" of Companion | **KEEP/REWORD** (product regression/content freshness, not TS→Rust) |
| catalog acts: `act-07-integration.ts` (10), `act-16-evolution.ts` (7), `acts-01-04.ts` (16), `acts-05-06.ts` (8), `acts-08-11.ts` (16), `acts-12-15.ts` (16), `acts-17-18.ts` (7) | 80 `rustParity` blocks (every step) | **REMOVE** blocks; scrub `DEV-###`/`RUST-501` wording from notes/prose |
| catalog `"kind": "PARITY"` | `acts-01-04.ts` 14, `acts-05-06.ts` 7, `acts-08-11.ts` 14, `acts-12-15.ts` 11, `act-16-evolution.ts` 1, `acts-17-18.ts` 16 (=63) | **RECLASSIFY/REMOVE kind** |
| `acts-17-18.ts:955-1135` | Act 18 Scene 18.3 entirely about auditing `backend-rs/DEVIATIONS.md` / 9 notes / 501 boundary; `act18-s03-c1..c3` pure DEV reviews; c4/c5 product checks; c6 known bugs; c7 export; `rustParity` at `:1105-1120` | **REWRITE scene; DELETE c1–c3; KEEP/rewrite c4–c7; remove c5's migration framing** |
| `acts-12-15.ts:1565-1575` (`act14-s01-c8`) | Product check: `renderMode: SERVER_PDF` returns `501 SERVER_PDF_NOT_CONFIGURED` | **KEEP check**, reclassify from `API` is already API; remove RUST-501 ID/label references (`:1591-1596`) |
| `acts-12-15.ts:2168-2239` | Backup restore drill checks `balanceParity`/`objectStorage` parity | **KEEP** (real product money/backup/storage parity) |
| `server/parityRunner.ts:30-42, 177-232, 396-403` | Run metrics incl. `rust501Expected`, `rustDeviations` coverage group, `passRatePercent` adds 501 expected | **RENAME/REWORK** file to neutral run metrics/comparison; remove parity fields/group |
| `parityRunner.ts:127-170, 430-471, 473-564` | `ParityClassification`, `ParityDiffRow` (`expectedRustParity`, `rustParityNote`), `classifyStepParity`, `compareRunsParity`; `EXPECTED_RUST_501` / `KNOWN_DEVIATION_DIFF` | **RENAME to run-comparison**; remove 501/deviation classifications/fields; keep regression/fix/mismatch/both-pending |
| `parityRunner.ts:572-752, 769-809` | Markdown sign-off (501 Boundary rate/column, Run Comparison Summary with 501/Known Deviation rows, rustParityNote column) and defects CSV | **REWRITE Markdown** to remove 501/deviation columns; **KEEP CSV** |
| `server/index.ts:33-37, 259-293` | imports `compareRunsParity`; `/api/catalog` returns `coverage.rustDeviations`; `/api/compare` 404 text "parity comparison" | **RENAME imports/error text; remove `rustDeviations` payload; keep `/api/compare` path** |
| `web/src/api.ts:9-10, 29-30, 89, 214-217, 225, 240-241, 440-494, 650-670, 684, 948-982` | Rust types/exports, `UatCatalog.rustDeviations`, `rust501`, `EXPECTED_RUST_501`/`KNOWN_DEVIATION`, `RunComparisonRow.rustParityStatus`, summary `expectedRust501`/`knownDeviations`, stats/compare mapping | **REMOVE/RENAME**; client already uses neutral `MATCHING_PASS`/`REGRESSION_IN_B`/`IMPROVEMENT_IN_B` (align server) |
| `web/src/api.ts:559-567`; `server/db.ts:249-285` | legacy TS/RUST/HYBRID profile/defect normalization comments and branches | **KEEP data compatibility; REWORD** (no parity UI; old rows) |
| `web/src/i18n.ts:1, 89, 92, 181, 183, 207-208, 226, 243, 250-258` | `RustParityStatus` import, `tabRustParity`, `parityComparator`, verdict 501 labels, `rustParityBadge` | **REMOVE/RENAME** (EN+AR) |
| `web/src/views/DashboardView.ts:67-86, 274` | `has501`/`hasDev`/Exact/Accepted Note/501 chips and verdict strip | **REMOVE** parity chips; keep other metrics |
| `StoryView.ts:15, 50, 59, 77, 146, 167, 178-179, 198, 343, 367-379` | PARITY kind filter/color, 501 verdict option, rail/step parity badges, Platform Note callout & deviation ID pills | **REMOVE**; keep checks/verdicts |
| `CoverageView.ts:8, 17, 39-45, 80-87, 229, 241, 399-441, 450` | `parity` tab, `RUST_501` coverage pill/handling, Deviation Status column, RUST_DEVIATIONS table, subtitle | **REMOVE tab + badge/columns**; keep 6 product tabs |
| `ExportView.ts:10, 31-34, 77-78, 130-135, 154-155, 171, 184` | `parityComparator` title, 501/Deviation badges/KPIs/tabs/column | **RENAME/REDUCE**; keep run comparison & exports |
| `web/src/styles.css:30-31, 74-75, 464-466, 526-528, 549, 1083-1085, 1629` | `--rust501`, `.pill-rust`, `.dot-rust`, verdict button style | **REMOVE/rename** unused CSS vars/classes |
| `server/db.ts:236-244` | `RUST_501_EXPECTED` in `VALID_VERDICTS` | **REMOVE verdict**; normalize legacy rows to `PASSED` (or `SKIPPED`) when reading |
| `test/catalog.test.ts:11, 69-89, 119, 153-229` | imports RUST_DEVIATIONS, includes `step.rustParity.note` in prose scan, asserts count 10 & RUST_501 entry & no deferred 501 | **UPDATE** counts/assertions; add no-parity guard |
| `test/server.test.ts:83-187` (esp. `:87, 152-157`) | picks regression step by `rustParity.status === "EXACT"`; asserts `expectedRust501` field | **UPDATE** to neutral comparison fields/step selection |
| `uat-studio/README.md:44, 64` | "9 accepted Rust behavioral notes plus single SERVER_PDF 501 boundary"; Coverage Matrix deviations/501 | **UPDATE** |
| `uat-studio/package.json:6` | description counts 18/80/550 (no parity script; `typescript` devDependency line 16 is compiler, keep) | **UPDATE counts if changed** |

**Exact UAT catalog marker line index** (from grep on working tree):
- `acts-01-04.ts` (16 `rustParity`): `188,377,562,742,923,1079,1237,1443,1645,1828,1993,2167,2367,2549,2722,2908`; `kind: "PARITY"` (14): `158,535,713,896,1215,1603,1770,1782,1959,2126,2328,2517,2692,2878`.
- `acts-05-06.ts` (8): `222,413,628,812,1008,1208,1400,1606`; PARITY (7): `189,385,591,783,981,1174,1568`.
- `act-07-integration.ts` (10): `141,270,411,545,681,845,973,1105,1238,1369`; PARITY: none.
- `acts-08-11.ts` (16): `168,361,553,743,933,1108,1316,1504,1705,1879,2078,2265,2461,2639,2804,2973`; PARITY (14): `142,523,711,904,1080,1277,1426,1677,1852,2232,2436,2608,2775,2940`.
- `acts-12-15.ts` (16): `185,340,505,664,851,1021,1190,1387,1591,1775,1939,2109,2293,2473,2644,2798`; PARITY (11): `255,267,279,291,476,637,823,989,1342,2078,2267`.
- `act-16-evolution.ts` (7): `181,335,484,638,793,945,1087`; PARITY (1): `1055`.
- `acts-17-18.ts` (7): `171,320,466,610,778,945,1105`; PARITY (16): `591,691,703,715,727,739,846,858,870,894,907,1011,1024,1038,1050,1062`.
- `coverage.ts`: `TRANSCRIPT_COVERAGE.rustParity` 26 lines `369,378,387,396,405,416,425,434,443,452,461,472,481,490,499,508,517,526,535,546,555,564,573,582,591,600`; `RUST_DEVIATIONS` `731-813`; worker `PARTIAL_DEVIATION` `25,267,297,351`; `N/A` statuses `331,343`; `rustDeviations` export `index.ts:84,99`.
- `catalog/types.ts`: `RustParityStatus` `16-20`; `RUST_501_EXPECTED` `28`; `PARITY` `40`; `UatStep.rustParity` `112-116`; `WorkerCoverageItem.rustStatus` `161-169` (field `167`); `TranscriptCoverageItem.rustParity` `176`; `RustDeviationItem` `196-202`; `totalRustDeviations` `231`.

UAT test/script coupling (also see §3): `server/index.ts:32-38` imports `compareRunsParity`, `computeRunMetrics`, `renderDefectsCsv`, `renderMarkdownSignOffReport` from `server/parityRunner.ts`; `test/server.test.ts` does not import it directly (exercises `/api/compare` and exports over HTTP). Functions exported by `parityRunner.ts`: `computeRunMetrics`, `compareRunsParity`, `renderMarkdownSignOffReport`, `renderDefectsCsv`; keep/wrap these when renaming file.

### 2.3 backend-rs migration-parity artifacts (exact files/lines)

| Artifact | Evidence | Class / action |
| :--- | :--- | :--- |
| `backend-rs/PARITY.md` (113 lines) | Title "Parity tracker"; TS-source→Rust crate table (`:18-52`); status legend `live-rs/ported/...`; says `tools/parity/PARITY.md` source of truth (`:55`), 1,154 ported routes (`:13`), 501 TS-parity (`:58-59`), golden/route inventory tables (`:78-113`). Referenced by `backend-rs/README.md:13,104`, `project-design/.../11-tests-and-benchmarks.md:327`. | **DELETE** (replace current status in README/project-design if needed). |
| `backend-rs/DEVIATIONS.md` (1,228 lines, 111 sections/110 IDs; `DEV-001..DEV-114`; title `:1` "Deviations from the TypeScript specification"; audit table `:1108+`) | 236 lines with `DEV-`/deviation/501 terms; each entry compares "TS source / What Rust does"; referenced in 54 files/80 lines (code comments `DEV-xxx`, `DEVIATIONS.md` in READMEs/Cargo.toml/deny.toml/crates/tests, UAT Act 18, project-design). | **DELETE/REWRITE**; migrate live operational notes into product docs and comments into standalone Rust rationale. See §2.6 for behaviours. |
| `backend-rs/tests/parity/` | `README.md` (30 lines) describes TS/Rust dual-DB replay; `run-ci.sh` (66 lines) invokes `backend-rs/tools/parity/{db-fixture.sh,read-replay.ts,write-replay.ts,db-diff.ts,report.ts}` — **all absent**. | **DELETE** directory. |
| `backend-rs/tests/parity-fixtures/` | 12 files, 20,355 lines: `README.md` 149; `db-smoke/{README.md 84, compact.sql 19,576, compact.json 34}`; `reads/{admin,merchant,checkout}.json`; `core-reads/merchant.json`; `writes/checkout-otp.json`; `planner/{example.env 143, example.plan.json 114}`; `.gitignore`. (With `tests/parity/{README,run-ci.sh}` the whole parity dir tree is 20,451 lines.) Only code consumer found: `planner_parity.rs:18-19`. `db-smoke`/reads/writes referenced only by READMEs/docs. `planner/example.plan.json:2` generator = `deploy/lib/hostPlanner.ts planHosts`. | **DELETE** non-planner fixtures; **REWRITE/REHOME** planner fixture into Rust-owned expected-plan test (or fold assertions into `plan.rs`) before deleting; update `.gitignore`/docs. |
| 6 parity-named Rust test files | `crates/pg-deploy-plan/tests/planner_parity.rs` (181 lines, 3 tests: `:102,126,161`) TS planner output; `crates/pg-guard/tests/resolver_parity.rs` (536, 1 DB test `:25`) guard fallback resolver vs checkout visible-rails rules; `crates/pg-report-engine/tests/spec_hash_parity.rs` (242, 6 tests `:26-222`) spec_hash/canonical JSON vs TS; `crates/pg-spec-importer/tests/schema_parity.rs` (108, 2 tests) zod issue corpus; `crates/pg-spec-importer/tests/transcript_parity.rs` (163, 5 tests) AI transcript vs TS builder; `bins/core-rs/tests/inventory_parity.rs` (219, 2 tests) mounted routes vs TS route inventory | **REMOVE** migration-only: `planner_parity.rs` (rewrite native fixture), `inventory_parity.rs` (replace with `core-rs routes check`/policy tests; remove or regenerate route inventory). **RENAME + keep behaviour** (contract/golden tests): `resolver_parity.rs` → resolver/visible rails contract; `spec_hash_parity.rs` → spec_hash canonical contract; `schema_parity.rs` → schema issue fixture; `transcript_parity.rs` → transcript golden fixture; strip TS names/comments. |
| `pgctl cutover` (D6) | `bins/pgctl/src/cutover.rs` (339, module doc says historical TS→Rust cutover, parity ledger `:188`); `commands_cutover.rs` (1,199; parity path/summary/tests `:783,803,1042,1095,1191`, legacy `cutover apply/rollback` gated by `PGCTL_ALLOW_RETIRED_CUTOVER=1` `:149-172`); `cutover/preflight.rs` (1,598; `ParitySummary`, `load_parity`, `parse_parity_json/markdown`, `discover_parity_ledger` `:1168-1305`, parity warnings/tests `:569-622, 1509-1597`); `cutover/plan.rs` (1,167; parity blockers `:469-480`, tests `:990,1098-1133`); `cutover/state.rs` (567, `ParitySummary` `:460`); `cutover/exec.rs` (1,952, parity test helper `:1462`); CLI variant `cli.rs:166-172`, `main.rs:19,32`; `commands.rs` dispatch. | **DELETE** `pgctl cutover` module/CLI/tests and parity-ledger gate (R8 scripts/tests); use `pgctl deploy`/`rollback` (already product paths). Risk: historical cutover state files become unreadable; no current TS stack exists. Also remove/rename `scripts/dev-cutover-to-rust.sh` and `docs/runbooks/dev-cutover-to-rust.md` (inspect-only historical TS migration docs/scripts; referred from `design/14-rust-port/10...`). |
| `backend-rs/tools/live/**` | Product smoke runner (keep) but migration-parity residue: `collection.ts:14` `covers` keys from deleted `tools/parity/status.json`; `run.ts:909-910` tells operators to move `ported→live-rs` in `tools/parity/status.json` and regenerate `PARITY.md`; `lib/http-client.ts:2,60-61,70-220` errors/comments `PARITY_*`, references `tools/parity/write-replay.ts`; `lib/scratch-db.ts:68-191` `PARITY_*` errors and `pg_parity_*` DB names; `lib/redact.ts:2-4`, `lib/binaries.ts:6,26,47` parity wording/env `PARITY_RS_CORE_BIN`/`PARITY_FAKE_RAILS_BIN`; `README.md:1-7,79` references `tools/parity/live-contract.test.ts` (missing) and `ported→live-rs` ledger | **KEEP runner** (used by Act 18 `cli-live-shadow-smoke`); **REMOVE/RENAME** `covers`/`ledgerCandidates` and PARITY env/error/DB names/docs; keep `evidence.test.ts` (17 lines; no parity refs). |
| `ts_origin` / `tsOrigin` route policy & inventory | `crates/pg-http/src/policy.rs:95,100,195,242,282,297` requires non-empty ts_origin and exports `tsOrigin`; `bins/core-rs/src/routes/mod.rs:94` "so parity harness can diff behaviour", `:414-415,438-439,525,556`; `bins/core-rs/routes-policy.json` 672 entries all contain `tsOrigin`; `bins/checkout-edge/tests/routes_served.rs:228` asserts non-empty ts_origin; `bins/admin-edge/src/routes.rs:2659` reads edge inventory; `bins/merchant-edge/tests/inventory.rs`; `bins/core-rs/src/routes/admin_operations/tests.rs:1415`; `admin_extras/tests.rs:74-109` `every_route_has_a_ts_origin...`; many route modules filter/populate ts_origin (e.g. `merchant/commerce_writes.rs:230-235`, `admin_commerce.rs:167-171`, etc.). | **RENAME/REMOVE** migration-parity provenance (`ts_origin` → product route origin or drop); large mechanical change across ~672 route registrations + tests + `routes-policy.json`; must keep `routes check`/edge inventory consistency. Coordinate with frozen route-inventory fixtures. |
| Route-inventory golden fixtures | `backend-rs/tests/golden-vectors/route-inventory/{routes.json (612), edge-routes.json (545), env-schemas.json, error-codes.json}`; every route row has TS `file`, `line`, `tsOrigin`, `mountChain` (`routes.json[0]`); `MANIFEST.sha256:44-47` pins them; consumed by `core-rs`, admin/merchant/checkout edge route tests and `scripts/project-design/build.ts:380,393` to generate `project-design/appendices/api-route-matrix.md`. | **DECISION / RENAME-OR-REPLACE**: not a parity test by itself (product route catalog), but TS-generated. To remove migration parity without losing route coverage: generate a Rust-owned route catalog from `routes-policy.json`/mounted routes and drop `tsOrigin`; or keep frozen fixtures but remove TS-origin assertions/names and document as frozen route contract. Updating files changes `MANIFEST.sha256`; coordinate with golden gate. |
| Dormant port-era tables/code | `crates/pg-upstream/src/{shadow.rs (1,445; module doc TS/Rust coexistence, `RouteTarget::{Ts,Rs,Shadow}`, `Fallback::Ts`, `x-pg-shadow`), lib.rs:61-66}`; no edge uses `pg_upstream::shadow` (edges import other pg_upstream items); `crates/pg-deploy-config/src/model.rs:106-115` `ImplKind::{Ts,Both}` (default Rs; parsed for historical configs), `ports.rs:29-42,83-95` coexistence ports 4010/4015/51xx; `crates/pg-deploy-plan/src/{route.rs (340; `ts`/`rust` core pools, workers handover TS), plan.rs:65,652-681,1006-1011}`; `bins/pgctl/src/cli.rs:120-121,974` `route-table`; `commands_ops.rs:1119-1160`; release archive embeds `rendered/route-table.json`/`workers.json` (`project-design/parts/07-deploy/01-host-planner.md:156-157`, `04-pipeline.md:279-280`). `project-design/parts/02-edge-services/00-shared-core-upstream-client.md:27,218-220,294` says shadow mode is retained/dormant. | **CLASSIFY: REMOVE** `pg-upstream::shadow` + its in-file tests/docs (dead TS/Rust coexistence); **DECISION** for `ImplKind::{Ts,Both}` + `route-table`/`workers handover`: either remove TS pools/commands (and update release archive/project-design/tests) or keep only Rust-only deployment documents; they are migration-port legacy, not product money parity. |
| `backend-rs/README.md`, `IMPLEMENTATION_TRACKER.md`, crate READMEs, Cargo/deny configs | `README.md:13,15,33,96,104`; `IMPLEMENTATION_TRACKER.md` frozen historical (787 lines; `:3-6` says tools/parity etc are not current; 20 `tools/parity`/DEVIATIONS refs); crate READMEs reference `DEVIATIONS.md`/`DEV-` and TS-parity notes (e.g. `core-rs/README.md:10,26,121`, `merchant-edge/README.md:271`, `checkout-edge/README.md:163`, `pg-flow-engine/README.md:71`, `pg-ledger/README.md:72`, `pg-workers/README.md:190`, `bins/core-rs/blueprint.md:65,1037 etc.`); `Cargo.toml:95`, `deny.toml:12`; 56 backend-rs files (115 matching lines) reference `DEVIATIONS.md`/`PARITY.md`/`tools/parity`. | **UPDATE/DELETE refs**; decide whether frozen `IMPLEMENTATION_TRACKER.md` stays as historical archive (like design/14-rust-port) or is removed under R8 "no docs remain". |
| `backend-rs/tools/live/README.md:79` | references nonexistent `tools/parity/live-contract.test.ts` | **DELETE line** |
| `pgctl/tests/ci_workflows.rs:52,88,92` | asserts `ci.yml`/`release.yml` **do not** reference retired `tools/{route-inventory,codegen,golden,parity}` scripts | **KEEP** (already guards removal); extend with UAT parity guards if useful. |
| `backend-rs/tests/golden-vectors` other files | 27 golden JSON files + `MANIFEST.sha256`; many generated from TS (`session-jwt`, `api-token`, `mfa`, `bcrypt`, `audit-hash`, `transforms`, report transforms, cursor, screening, templates, spec importer, pgbkv2, redis, content-disposition, fake-rails-prng, `zod-transforms` reference-only, academy-exam, flow-transitions, outbox-payloads; `$comment`/descriptions mention TypeScript in several) | **KEEP as Rust regression fixtures** (product contracts; `sha256sum -c` gate; UAT Data Lab `cli-verify-golden` and Act 18 rely on them). Rename TS wording in docs where feasible; do not alter frozen JSON hashes without owner approval. |
| `bins/pgctl/src/lab/plan.rs:325-327,909,1944`; `crates/pg-deploy-plan/src/storage/settings.rs` etc. | comments "retained for parity with TypeScript harness"; product config behavior tests named `*_ts_*` | **KEEP behaviour, REWORD comments/optional test names**. |

### 2.4 project-design, docs, and design references

**project-design (edit parts; regenerate generated files):**
- UAT parity/coverage docs: `parts/08-testing/06-story-uat-studio.md:24,26-30` (frontmatter tests/gaps), `:44-49` (parityRunner + API `/api/compare`), `:53-66` (counts incl. deviations), `:95-97` (contract matrix statuses), `:108-110` (tests description), `:122` (stale 10/6,418), `:141` (`design/14-rust-port/10...` source), `:154-158` history. `PROJECT_DESIGN.md` generated copies contain the same text (e.g. `:14652-14653`).
- `parts/08-testing/01-suite-catalog.md:64` (`resolver_parity.rs` frontmatter), `:108,201-202` stale UAT counts, `:141,149` inventory/edge parity, `:182-185` "Live-shadow and parity fixtures" (cites deleted `tools/parity/run-ci.sh`), `:215` `resolver_parity.rs`, `:239` "no numbered directory parity" (prose), `:322` sources, `:333` history.
- `parts/08-testing/00-strategy.md:19,33,83,93,115` UAT paths/counts/CI; `:156` money shard parity (keep).
- `parts/01-core-back/11-tests-and-benchmarks.md:29` TypeScript generators retired; `:106` stale UAT counts; `:327` `PARITY.md`, `DEVIATIONS.md` source list.
- `parts/00-platform/00-overview.md:68` "TypeScript-parity 501 SERVER_PDF", `:276` inventory_parity; `parts/00-platform/06-rust-ntex-port.md:101` "TypeScript-parity 501", `:170` inventory_parity, `:258` "live-shadow parity run"; `parts/00-platform/01-service-topology.md:376` inventory_parity; `parts/00-platform/04-observability.md:166` `pg_ledger_shard_parity_mismatch` (keep).
- `parts/01-core-back/01-api-surface.md:40,320,352` inventory_parity; `parts/01-core-back/02-engine.md:40,419,429` `resolver_parity.rs`; `parts/01-core-back/04-governance-compliance.md:49,322,351` resolver parity; `parts/01-core-back/07-data-schema-and-migrations.md:50` "metadata/codegen is a parity bridge"; `parts/01-core-back/03-ledger.md:196-222,322,346` + `09-backup-control.md` + `13-object-storage.md` + `parts/07-deploy/06-backup-daemon.md` + `08-testing/04-multi-machine-matrix.md:64,110,129` are **product money/backup/storage parity — keep**.
- `parts/02-edge-services/00-shared-core-upstream-client.md:27,42,218-220,294,316,333` dormant `pg-upstream::shadow`; `01-admin-back.md:114,221` "Live-parity pages" (product mirror; keep or rename wording).
- `parts/07-deploy/04-pipeline.md:161,168` `pgctl cutover preflight` + parity ledger; `:279-280` route-table/workers; `parts/07-deploy/07-health-rollback-and-recovery.md:126,236` cutover preflight parity; `parts/07-deploy/01-host-planner.md:156-157` route-table/workers.
- `parts/09-future-and-unimplemented/03-deferred-features.md:48` `resolver_parity.rs`; `parts/10-companion/00-offline-companion.md:22-23` `transform-parity.test.ts`/`crypto-parity.test.ts` (product simulator parity — keep); `parts/06-fake-rails/*` statement parity (keep); `parts/04-*`, `05-*`, `03-admin-front/*` product parity claims mostly keep/reword.
- `project-design/TRACKER.md` is append-only; add dated entry, do not edit old rows (history contains many `parity` entries). `project-design/appendices/design-source-map.md` may need update if design files removed; generated files `PROJECT_DESIGN.md`, `STATUS.md`, `appendices/*` must be regenerated via `bun scripts/project-design/build.ts` (do not hand-edit).

**docs/scripts/root:**
- `docs/runbooks/dev-cutover-to-rust.md` (migration/TS-retirement runbook; mentions tags `ts-deploy-final`/`ts-backend-final` `:3-10`, historical `scripts/dev-cutover-to-rust.sh` `:13-15`, schema v53, skips progressive/shadow `:80`) and `scripts/dev-cutover-to-rust.sh` (inspect-only TS migration script; `:1-17, 40-100`) — R8 candidate delete/rename.
- `docs/runbooks/testserver-deployment.md:148-195` UAT deploy/basic auth/tracks/probe + stale counts `:165-166`; no parity refs except historical; update UAT counts/release and deployment changes.
- `docs/developer/rust-release.md:27` gates (`cargo test` etc; no parity); `docs/architecture/object-storage-engine.md:225`, `docs/runbooks/object-storage-operations-and-dr.md:198-199`, `docs/reports/round4/...:227,239`, `docs/reports/2026-12-05-...:149` product money/storage parity references — keep.
- `README.md:32,173,216`, `AGENTS.md:29,84`: UAT references only; keep, update counts/commands if UAT changes.
- `.github/workflows/ci.yml:190-201` UAT job; `fresh.yml:108-109,314-392` builds UAT alongside portals; no parity job remains. `scripts/run-exhaustive-suite.sh:49` runs UAT tests/build; `scripts/install-packages.sh:7,29`; `scripts/project-design/build.ts:467` includes `uat-studio/test`; `tests/README.md:179`. `package.json` has no parity script.

**design:**
- `design/16-uat-redesign/final-plan.md:77` R8 rule itself (must stay).
- `design/14-rust-port/**` (11 historical port docs): all contain `TypeScript` (24-190 occurrences/file) and `parity` references: `10_retiring_typescript_backend.md` 46 parity/190 TS (incl. `tools/parity/status.json`, §R8 `:543`), `09_task_catalog.md` 20, `02_contracts_reference.md` 18, `porting_to_ntex_rust.md` 15, `08_verification_benchmarks_and_cutover.md` 13, `03_target_architecture.md` 7, `04_database_v2.md` 4, `01_current_system_inventory.md` 1, `07_deploy_engine_v2.md` 1; `05_security_v2.md`/`06_features...` 0 parity but 33/24 TS. Per `AGENTS.md` design/** is historical/reference only, but R8 says no migration-parity docs remain — **owner decision**: archive outside repo/remove, or explicitly leave historical design; do not silently treat as current.
- `design/15-system-finalization/00_full_system_finalization_plan.md:16,128` F5 UAT parity retirement directive + `01_residual_execution_plan.md:4,111,203` historical; `design/13-sandbox/*` parity uses mostly product/verification parity (e.g. `fake_rails_engine...:1120 "inventory parity"` migration, `:1063` docs truth/parity gate; `implementation_closure.md:47,65,137,161,231` product/closed audits — keep/reword); `design/02-storage-and-performance/*` and `design/07-guides-and-academy/*` parity uses are product money/backup/restore parity — keep; `design/06-ui/*` Vuetify/UI parity plans — historical; `design/03-deployment/deployment_env_backup_and_restore_drill_plan.md:36,83,614` product restore drill parity — keep; `design/12-reporting/...:270,538` schema parity product? historical; `design/01-platform...` historical; `design/90-archive/...` TS-era archive.
- `design/16-uat-redesign/concepts-round-*` / `prompt-planning-history` excluded by instruction (not current truth; do not edit).

### 2.5 Real product parity that must stay (R8 money parity etc.)

Keep, and do not classify as migration parity:
- **Ledger shard parity**: `crates/pg-ledger/src/reads.rs:412-428,578,658-693` (`ShardVerifyStatus::Parity`), `repair.rs:505` tests; `crates/pg-workers/src/checkpoint.rs:51-67,189,539-562,1044-1193` (`ShardCaptureStatus::Parity`, auto-repair), `tests/db_workers.rs:461`; `platform_workers/ledger.rs:18-21`; `bins/core-rs/src/metrics_gauges.rs:31-288` `pg_ledger_shard_parity_mismatch`; `crates/pg-deploy-plan/src/observability.rs:47,1710-1820` metric/rule; `db/migrations/20261107090000_shard_sequenced_checkpoints/migration.sql:90` CHECK `OK/GAP/PARITY`; UAT Act 10 ledger checks (`acts-08-11.ts` ledger scenes) + Act 15 restore drill (`acts-12-15.ts:2168-2239`).
- **Backup / object-storage parity**: `bins/backup-daemon-rs/src/object_storage.rs:1,383,945-961,1547` (`verify_manifest_parity`, `OBJECT_STORAGE_BACKUP_PARITY_ERROR`, `OBJECT_STORAGE_VERIFY_PARITY` config `config.rs:162,831`), tests `object_storage.rs:1547,1590-1861`, `tests/object_storage_manifest_test.rs:141-148`; `drill.rs:1,43,93,1161-1189,1342,1539` `balance_parity` / `BALANCE_PARITY_QUERY`; `tests/restore_drill_test.rs:156,247-252,277,430`; `pg-deploy-plan/src/backup_daemon.rs:373`, `object_storage.rs`, `storage/redis.rs`, `lab/model.rs:128-165`, `lab/run.rs:556`, `bins/pgctl/src/state_backup/{drill,server_drill}.rs:5,45-167`; docs `docs/architecture/object-storage-engine.md:225`, `docs/runbooks/object-storage-operations-and-dr.md:198-199`, `project-design/parts/01-core-back/{09-backup-control,13-object-storage}.md`, `parts/07-deploy/06-backup-daemon.md`, `parts/08-testing/04-multi-machine-matrix.md:64,110,129`, `DEPLOYMENT_GUIDE.md:357`; UAT `acts-12-15.ts:2168-2239`.
- **Companion simulator parity**: `companion-app/tests/{transform-parity,crypto-parity}.test.ts`; product consistency with admin/Rust transforms/crypto (not TS backend migration).
- **Frozen golden vectors/transcripts/seed snapshots**: keep as Rust tests and release gates (`sha256sum -c tests/golden-vectors/MANIFEST.sha256`, `report_transcripts`, seed snapshots, UAT Data Lab `cli-verify-golden`/`cli-verify-transcripts`, Act 18 c3/c4). Some JSON descriptions name TS; treat as frozen fixtures, rename docs/tests rather than rewriting pinned bytes.
- **Report transcript/schema `MIGRATION_PROMPT` coverage**: 6 report/chrome migration prompts are product features; keep category/data.
- **Product `SERVER_PDF` 501 contract**: keep behavior `core-rs` admin/merchant catalog execute returns `501 SERVER_PDF_NOT_CONFIGURED` (`bins/core-rs/src/routes/admin_report_engine/writes.rs:2724-2729`, `merchant/report_writes.rs:4917-4922`; error codes golden `route-inventory/error-codes.json:8919-8931`; UAT `act14-s01-c8` lines 1565-1575); only remove "TS parity"/"RUST-501" framing.

### 2.6 Product behaviours/checks covered only by migration-parity material → Rust replacement

| Parity material / UAT check | Behaviour | Rust source / test replacement | Missing? |
| :--- | :--- | :--- | :--- |
| `RUST_DEVIATIONS` + Act 18 s03 c1: `DEV-019` | Checkout visible-rails ordering (`EFFECTIVE_COST`/`STRICT_PRIORITY`/`WEIGHTED`) | `bins/core-rs/src/routes/merchant/commerce_writes.rs:5379 visible_rails_follow_the_formula`; `crates/pg-domain-flow/src/lib.rs:138 guard_and_visible_rails_agree_on_the_refusal`; `crates/pg-guard/tests/resolver_parity.rs:26` (rename this test) | Covered (rename parity test). |
| Act 18 s03 c1: `DEV-037` | `OutboxRelayWorker` updates `rm_merchant_daily_stats`/`rm_route_daily_volumes` in relay transaction | Source `crates/pg-workers/src/outbox.rs:1158 apply_attempt_read_model_deltas`; folding test `tests/golden_outbox_payloads.rs:554 attempt_read_model_batch_matches_the_typescript_aggregator`; `pg-workers/src/outbox.rs` unit tests around relay registry (`:1451-1661`) | **Partial/missing**: no live-PG test found exercising the in-transaction upsert; add real-PG relay-projection test before deleting DEV note. |
| Act 18 s03 c2: `DEV-046` | Fake Rails TCP reset, IANA timezone, optional TLS/mTLS, HMAC control, webhook signing | `bins/fake-rails-rs/tests/http.rs:2122 socket_reset_aborts_the_tcp_connection_instead_of_writing_a_499`; `src/rails.rs:5332`; `src/webhook.rs:1574,1729`; `src/tls.rs:242-250`; `src/config.rs:952-978`; `routes_flow` / `src/state.rs:198` | Covered. |
| Act 18 s03 c2: `DEV-047` | Fake Rails statement XLSX numeric amount/fee cells | `bins/fake-rails-rs/src/statements.rs:1261 statement_amount_and_fee_are_numeric_cells`, `:1286`; `tests/http.rs:975` | Covered. |
| Act 18 s03 c2: `DEV-049` | Backup engines pg-native/WAL-G/Barman + S3/SigV4 + SSH/rclone | `bin/backup-daemon-rs/src/{engine/{wal_g,barman,alternate}.rs, s3_store.rs, ssh_vault.rs, object_storage.rs}`; tests `tests/artifacts_test.rs:230,249,295`; `tests/config_test.rs:172`; `src/engine/wal_g.rs`, `barman.rs`; `src/ssh_vault.rs:689-744`; `src/engine/alternate.rs:1158-1231` | Code/tests covered; **live external WAL-G/Barman host lab missing** (documented operational gap, not a Rust unit test). |
| Act 18 s03 c2: `DEV-050` | Continuous `pg_receivewal`, WAL push/fetch, partial WAL PITR, vault copy/KEK escrow/drill | `src/wal_streamer.rs:536-556`, `tests/pg_native_engine_test.rs:400-423`, `tests/pg_native_engine_test.rs` live PITR lab; `src/object_storage.rs:1590,1781,1813`; `tests/object_storage_manifest_test.rs` | Covered (live PG lab needs `PG_BIN_DIR`/`WAL_FETCH_BIN`). |
| Act 18 s03 c3: `DEV-053` | admin-edge byte relay, flat query parsing, multipart after limiters, HEAD/OPTIONS | `bins/admin-edge/src/http_tests.rs:1211 relay_status_is_preserved...`, `:1356 head_is_served_from_the_get_route`, `:1497/1591 options`, `:989 multipart...`, `src/dispatch.rs:3032 query_parsing_is_flat...`, `src/upload.rs:400`, `src/access_log.rs:570-592` | Covered. |
| Act 18 s03 c3: `DEV-076` | Malformed UUID path params return typed 400/404; replica-aware read pool | `bins/core-rs/src/routes/admin_ledger/support.rs:763-772`, `admin_commerce/db_tests.rs:228`, `admin_merchant360/support.rs:466`, `admin_report_engine/writes.rs` tests; `routes/common.rs:62`; `routes/common.rs` read_pool tests (`read_pool_is_a_passthrough_without_replicas` etc.); edge `bins/admin-edge/src/sandbox.rs:261 invalid_uuid_is_a_validation_failure` | Covered for multiple routes; audit route coverage if DEV note removed. |
| Act 18 s03 c1: `DEV-063` | Raw-SQL-only ledger, currency-scoped GL, UUIDv7, CAS shard repair | `crates/pg-ledger/src/template.rs:381 raw_sql_false_is_refused...`, `poster.rs:732`; `crates/pg-ledger/tests/live_pg.rs:670 explicit_account_of_another_currency..., :1104 repair_recomputes_parity_drift_with_cas_history_and_approval_gate`; `crates/pg-ledger/src/{repair,reads}.rs` tests | Covered. |
| UAT `RUST-501-SERVER-PDF` + Act 14 c8 + Act 18 c5 | Admin/merchant report execute `renderMode: SERVER_PDF` → 501 `SERVER_PDF_NOT_CONFIGURED` | Source `core-rs/src/routes/admin_report_engine/writes.rs:2724-2729`, `routes/merchant/report_writes.rs:4917-4922`; error code fixture `tests/golden-vectors/route-inventory/error-codes.json:8919-8931`; UAT manual check `acts-12-15.ts:1565-1575` | **MISSING**: no Rust test found asserting 501 on admin or merchant execute; add HTTP-level/unit route tests. |
| `DEVIATIONS.md` notes referenced in 22 steps (`DEV-003,014,015,016,017,018,021,025,033,036,040,041,051,055,075,077,078,079,080,082,083,084,090,092`) | Auth/cookie/token randomisation, Search providers, worker adaptive delay/singleton, Fake Rails/Edge details, flow retries/slots/cooldown, ledger, workers, seeding, etc. | Most have Rust unit/integration tests, e.g. `pg-edge/session_cookie.rs:578,630`, `pg-domain-auth/session.rs` expiry test, `pg-domain-auth/cookie.rs:258`, `pg-workers/outbox.rs` relay tests, `pg-workers/lifecycle_workers/audit_shipper.rs:394`, `pg-workers/src/runtime.rs:1024`, `pg-core-rs` route tests, `pg-flow-engine` tests, `pg-ledger` tests. Examples: `pg-domain-flow/tests/golden_flow_transitions.rs:114,176`; `pg-redis/src/auth_state.rs:829`; `pg-egress/tests/executor.rs` (`mutual_tls_presents_the_per_credential_client_certificate`); `fake-rails` tests. Actual route/auth/UUID coverage: `pg-edge/src/session_cookie.rs:578,630`, `pg-domain-auth/src/session.rs` expiry test, `pg-domain-auth/src/cookie.rs:258`, `pg-workers/src/outbox.rs:1451-1661`, `pg-workers/src/lifecycle_workers/audit_shipper.rs:394`, `pg-workers/src/runtime.rs:1024`, `core-rs` route UUID tests (`admin_ledger/support.rs:763-772`, `admin_merchant360/support.rs:466`, `admin_extras/tests.rs:74-109`), `pg-flow-engine` tests, `pg-ledger` tests. | **Scope/rename sweep needed**: 450 test-attributed Rust fn names still contain `typescript`/`_ts_`/`parity` (313 files); at minimum rename/delete parity-named files and remove `DEV-` doc references. |
| `tests/parity-fixtures/reads|writes|db-smoke` | TS-vs-Rust read/write replay + DB semantic diff (cross-implementation only) | No direct product replacement needed; live product smoke `backend-rs/tools/live` covers health/guards/admin/merchant/checkout/object storage (32/32 recorded), Rust integration tests cover routes/ledger. | **No exact replacement** for the old dual-DB replay matrix; verify route/edge coverage from Rust `core-rs`/edge tests and `tools/live` before deleting fixtures. |
| `planner_parity.rs` | Deploy host/service plan (ports, hosts, backup) matches committed TS plan | Other `pg-deploy-plan/src/plan.rs` tests (`default_services_use_the_verified_ports`, `host_service_ports_override_the_defaults`, `co_located_roles_keep_their_own_service_ports` at `plan.rs:~1189+`), model tests; `planner_parity.rs` 3 tests | **Rewrite** fixture as Rust-owned expected plan or fold assertions; do not lose the distributed example env coverage. |
| `inventory_parity.rs` + route-inventory | Mounted core routes not invented vs TS route inventory | `core-rs routes check` (`routes-policy.json`), `route policy` unit tests (`routes/mod.rs:525`), edge inventory tests (`merchant-edge/tests/inventory.rs`, `admin-edge/src/routes.rs:2659`, `checkout-edge/tests/routes_served.rs:228`) | **Partial**: `routes check` covers policy/mounted agreement, not "route exists in inventory"; if removing TS inventory, add Rust-owned route catalog/export assertion. |
| `verify_manifest_parity` / restore drill | Object-storage backup manifests and restored active set | `backup-daemon-rs/src/object_storage.rs:383,1547`, `tests/object_storage_manifest_test.rs`; `drill.rs` | **KEEP** real product parity. |
| `ShardVerifyStatus::Parity`, `pg_ledger_shard_parity_mismatch`, `ShardCaptureStatus::Parity` | Ledger/shard integrity | `pg-ledger/src/{reads,repair}.rs`, `pg-workers/src/checkpoint.rs`, `metrics_gauges.rs`, `pg-deploy-plan/src/observability.rs` | **KEEP** real product money parity. |

---

## 3. Existing UAT tests, CI, packaging and docs that reference UAT

### 3.1 UAT unit/integration tests (local `bun test`: 11 pass / 0 fail / 7,168 expect calls)

`uat-studio/test/catalog.test.ts` (335 lines; 7 tests):
- imports `RUST_DEVIATIONS` (`:11`), also `STORY_ACTS/ALL_STEPS/WORKER_COVERAGE/...` (`:2-18`).
- `:22-51` 18 sequential acts, ids, `chapterTag`, prologue/epilogue >40 chars, steps ≥3, `sceneTitle`, Act 16 identity, chronology (Sandbox Act 3, Payment Catalog Act 4, Act 7 integration, Act 18 Release Crucible), no stale cast phrases.
- `:53-134` unique step/check ids; learning lengths; `beforeYouStart ≥2`; `glossary ≥2`; checks ≥6; `step.rustParity.note` included in prose scan; forbidden regex `/both stacks|ts stack|typescript backend|ts vs rust/i`; no `/home/`, dev host leaks; missing API prefix regex; valid `{{tokens}}`; check label/howTo/expected/help length; commands not starting `ssh`; valid `dataActionIds`.
- `:136-151` `act02-s04-c6` plain-English help fixture.
- `:153-229` counts: 18/80/550/33/26/27/145/9/**10**/27/9; array lengths; every coverage item has valid steps; Evolution maps Act 16 and data actions; only `RUST-501-SERVER-PDF` is `RUST_501`; no step `RUST_501_DEFERRED`.
- `:231-270` resolves `resolveRunText` for remote URLs; **every present command must leave no `{{...}}` and pass `bash -n`**; asserts `checkedCommands >= 100` (actual 130).
- `:273-299` Act 7 integration lab: 10 steps, IDs, 61 checks, API strings, command snippets, no `x-pg-csrf: 1`, `GatewayHealthWorker`/transcript/safeguard/route links.
- `:301-334` provider policy/portal/mirror truths (`EMULATED_FAKE_RAILS`, `OFFICIAL_PROVIDER`, `TESTING_SERVER_ATTESTATION`, `provider-contracts`, 35 mirror routes, no `/portal/auth/`, `/portal/chaos`, `BUG-09`; `act16-s04` text; mirror route name).

`uat-studio/test/server.test.ts` (233 lines; 4 tests; `createUatServer({port:0, hostname:"127.0.0.1", dbPath:":memory:", distDir: repo/dist, repoRoot: repo})` `:11-17`):
- `:25-46` `/api/health` 200 ok/service + serves `/` HTML (`#app`, `./app.js`), `/app.js`, `/app.css`.
- `:48-81` `/api/catalog` 18 acts/550 checks/Evolution/dataActions/coverage; starter runs `run-local-default` LOCAL + `run-staging-default` STAGING.
- `:83-187` step PUT, bulk checks POST, defect POST with CSV formula payload, `GET /api/compare?runA=...&runB=...` (`:147`) asserting `matchPass >=1`, `regressionInB >=1`, `expectedRust501 ===0` (`:152-157`), Markdown export with `compareWith` (`:160-168`), defects CSV neutralizes `=CMD` (`:170-174`), JSON export→import round-trip (`:176-187`); chooses regression step via `rustParity.status === "EXACT"` (`:87`).
- `:189-232` Data Lab dry-run for `sbx-reset-global` (no phrase), execute with wrong phrase → 400 `CONFIRMATION_REQUIRED`, `pg-reset-onboarding` dry-run contains "append-only" in output/preview.

Cross-workspace tests:
- `tests/unit/guide-academy-contracts.test.ts:7-16,201-258` imports UAT catalog and asserts 18/80/550/145/27/9, Act 7 10 steps, Act 16 step count, Evolution mappings, provider truth. `test/unit/fresh-deploy-workflow.test.ts:37,50` asserts Fresh workflow builds UAT and includes `uat-studio` lockfile/workspace; `ci-content-playwright-gates.test.ts` has no UAT assertions.
- No Playwright spec exists for UAT SPA (`project-design/parts/08-testing/06-story-uat-studio.md:30`).

### 3.2 CI, scripts, deployment, docs referencing UAT

- `.github/workflows/ci.yml:190-201`: job `uat-studio`, `working-directory: uat-studio`, `bun install --frozen-lockfile`, `bun run build && bun test`. `tests-workspace` job runs `tests` Vitest including guide-academy contracts (`ci.yml` job listing around `:205+`).
- `.github/workflows/fresh.yml:108-109` caches `uat-studio/node_modules` keyed on `uat-studio/bun.lock`; `:314-392` builds `uat-studio` alongside portals, verifies `dist`, uploads packages/prebuilds.
- `scripts/run-exhaustive-suite.sh:49` `(cd uat-studio && bun test && bun run build)`; `scripts/install-packages.sh:7,29` includes `uat-studio`; `scripts/project-design/build.ts:467` includes `uat-studio/test` in generated inventory; `tests/README.md:179` lists UAT test command.
- `scripts/local-deploy/install-units.sh:9,19-23` installs `pg-local-uat-studio.service`; `scripts/local-deploy/uat.env.example:1-7` (`UAT_SANDBOX_DATABASE_URL`, `UAT_PORT=5299`, `UAT_DB_PATH`); `scripts/local-deploy/systemd/pg-local-uat-studio.service`.
- `backend-rs/bins/pgctl/src/service_uat.rs`: `enabled()` `:35-38`; `uat_host()` `:41-56`; **`package_bundle` `:58-90`** tars `uat-studio/{package.json,server,catalog,dist}` + `scripts/local-mail-sink.py` (requires `dist/index.html`; does not include `web/src`/tests); `uat_unit` `:94-127` (`UAT_DB_PATH=/var/lib/pg-uat/uat-studio.sqlite`, `WorkingDirectory=/opt/pg-uat/current/uat-studio`); `mail_unit` `:131-152`; `vhost` `:179-231`; `track_body` `:235-297` (creates STAGING track with public portal URLs); `deploy` `:330-530` (5 steps incl. health and idempotent tracks); 5 in-file tests `:556-606` (`vhost...`, `production_never_ships_uat`, `track_body_points_at_public_portals`, `units_are_hardened...`, `htpasswd_script...`).
- `pgctl` orchestration/build: `orchestrate.rs` UAT build flag `:1770-1992`, `want_uat` `:1900-1927`, Stage 10 upload comment `:2662-2670`, **Stage 13d UAT+mail/tracks `:4520-4598`**; `build.rs:95,587-712` builds `uat-studio` (plus `test` around `:825`); `deploy_remote.rs:264-286,350-351,396-430,559,592-611` copies UAT source/dist; `fast_scope.rs:36-37,418-439,473,657-660` fast scope includes UAT only when enabled; `cli.rs:649-651,854-856` `--with-uat`; `commands_local.rs` UAT/local config references.
- `pg-deploy-config`: `storage_model.rs:517-546` `UatStudioConfig` + port default 5299; `model.rs:2318-2361,2657-2658`; `import_env.rs:709-719,2988-3010` env keys `UAT_STUDIO_*`; `validate.rs:3512-3553,4126-4135` bans UAT in production, requires basic auth on public domain, validates tracks/ports/domain; `problem.rs:278` `UAT_STUDIO_IN_PRODUCTION`; `ports.rs:83-84,116`.
- `pg-deploy-plan`: `bootstrap.rs:418-448,572-580` alternate unit `pg-uat-studio.service` (legacy `/opt/pg/current/uat-studio`), refused in production; `portal.rs:67,104,120-137` `uatStudioEnabled` in generated runtime config; `firewall.rs:400-409` opens UAT port to LAN allowlist in non-production; `nginx.rs` UAT? (service_uat vhost separate).
- docs: `docs/runbooks/testserver-deployment.md:21-22,42,53,85-97,148-195` UAT deployment/tracks/probe; stale counts/release at `:165-166`. `DEPLOYMENT_GUIDE.md:13,21,121-142,320,395` UAT config/recipe; `README.md:32,173,216`, `AGENTS.md:29,84`, `tests/README.md:179`.
- `project-design/parts/08-testing/06-story-uat-studio.md` lines 1-158 (frontmatter `code`/`tests`/`gaps` `:8-30`; architecture `:41-49`; counts/acts `:53-89`; Evolution `:91-93`; contract matrix `:95-97`; verification `:99-110`; status/history `:112-158`); also `parts/08-testing/{00-strategy,01-suite-catalog}.md`, `parts/01-core-back/11-tests-and-benchmarks.md`, `parts/07-deploy/04-pipeline.md`, `parts/07-deploy/00-topology-and-config.md`, `parts/00-platform/00-overview.md:142` etc. Generated `project-design/PROJECT_DESIGN.md` copies these; `project-design/appendices/test-inventory.md` mentions UAT.

---

## 4. Precise R8 deletion/change checklist (with risk)

### 4.1 UAT Studio — remove migration-parity UI/data, reuse run comparison/exports

**Delete outright**
1. `uat-studio/catalog/types.ts`: delete `RustParityStatus` (`:16-20`); `"PARITY"` from `CheckKind` (`:40`); `UatStep.rustParity` (`:112-116`); `TranscriptCoverageItem.rustParity` (`:176`); `RustDeviationItem` (`:196-202`); `totalRustDeviations` (`:231`). Remove `"RUST_501_EXPECTED"` from `StepVerdict` (`:28`) after migration decision below.
2. `uat-studio/catalog/coverage.ts`: delete `RUST_DEVIATIONS` (`:731-813`) and its export (`catalog/index.ts:13,41,99`); delete `rustParity` lines in all 26 `TRANSCRIPT_COVERAGE` entries (`:369-600`); remove/replace `rustStatus` values on `WORKER_COVERAGE` (`:16-355`, esp. `:25,267,297,351`, and `N/A` at `:331,343`) if field removed.
3. All 80 `rustParity` blocks in 7 act files (`act-07-integration.ts` 10; `act-16-evolution.ts` 7; `acts-01-04.ts` 16; `acts-05-06.ts` 8; `acts-08-11.ts` 16; `acts-12-15.ts` 16; `acts-17-18.ts` 7). Scrub all `DEV-###`/`RUST-501-SERVER-PDF` prose (grep lines in `acts-01-04.ts:193-194,381-383,566,1083,1447-1448,2726-2727,2912`; `acts-05-06.ts:226-229,417,816,1012,1212,1404-1405`; `acts-08-11.ts:172,365-367,557-561,747,937,1112-1116,1508-1510,1773,1854,1881-1883,1950,2080-2082,2147,2234,2267-2269`; `acts-12-15.ts:551,570-571,638,645,666-669,1595,2646-2648`; `acts-17-18.ts:994,1012-1067,1107-1120`). Preserve any unique product facts in narrative/learning/check text; removing notes may drop details (risk).
4. Act 18 Scene 18.3 (`acts-17-18.ts:955-1135`): delete `act18-s03-c1`, `c2`, `c3` (pure DEV document reviews); rewrite scene title/narrative/routePath (`backend-rs/DEVIATIONS.md`)/beforeYouStart/glossary/learning/guideRefs (currently `:1000-1053` and `:1105-1120`); keep `c4` (governance execution `cargo test -p pg-gov-exec`), rewrite/keep `c5` as product report-engine 501 contract without "RUST-501-SERVER-PDF"/"TS parity", keep `c6` known-bugs review and `c7` export; remove `rustParity`/`deviationIds`. If c1–c3 deleted, Act 18 checks 20→17 and total checks 550→547 (update tests/counts/README/part 06/package description/Guide if it cites).
5. `uat-studio/server/parityRunner.ts`: **rename** to neutral file (e.g. `runReport.ts`); delete/rename `ParityClassification`/`ParityDiffRow`/`ParityComparisonReport`/`compareRunsParity`; remove `EXPECTED_RUST_501` / `KNOWN_DEVIATION_DIFF` classification and fields (`rustParityStatus`, `expectedRustParity`, `rustParityNote`), `rust501Expected` metrics, `rustDeviations` coverage group (`:396-403`), Markdown 501/Known Deviation rows/columns (`:631,635,651,657,700-736`). Keep `MATCH_PASS`, `BOTH_PENDING`, `REGRESSION_IN_B`, `FIXED_IN_B`, `MISMATCH` run comparison (rename to neutral labels if desired), metrics, defects CSV. Keep exports.
6. `uat-studio/server/index.ts`: update import/function refs (`:33-37`), remove `rustDeviations` from `/api/catalog` response (`:259-267`), neutralize `/api/compare` 404 wording (`:289`). Keep route path `/api/compare` and all other routes.
7. `uat-studio/server/db.ts`: remove `RUST_501_EXPECTED` from `VALID_VERDICTS` (`:236-244`); **data migration**: map existing `step_results.verdict='RUST_501_EXPECTED'` to `PASSED` (or `SKIPPED`) in `normalizeStepVerdict` / SQLite migration. Old SQLite rows may exist (repo dev file has no results; live DB unreadable — assume some may exist). Keep legacy stack/defect normalizers but reword TS comments (`:249-285`); consider dropping `TS/RUST/HYBRID` mapping only if old rows are migrated.
8. `uat-studio/catalog/index.ts`: remove `RUST_DEVIATIONS` import/export (`:13,41,99`) and `totalRustDeviations` from summary (`:84`).
9. `uat-studio/web/src/...`: all parity UI listed in §2.2: `api.ts` types/exports/stats/mapping, `i18n.ts` keys/badge, `DashboardView` chips, `StoryView` badge/Platform Note/filter/PARITY/501 option, `CoverageView` parity tab/deviation column/pills/subtitle, `ExportView` labels/KPIs/tabs/deviation column, `styles.css` `--rust501`/`.pill-rust`/`.dot-rust`/501 verdict style. Keep all other 5 views, run settings, comparison UI, exports.
10. `uat-studio/test/catalog.test.ts` / `server.test.ts`: update per §2.2; replace assertions with positive "no migration-parity UI/data" guards (e.g. no `rustParity`, `RUST_DEVIATIONS`, `DEV-###`, `kind: "PARITY"`, `RUST_501` in catalog/API/UI strings).
11. Docs/data: `uat-studio/README.md:44,64`; `uat-studio/package.json:6` counts; `uat-studio/catalog/coverage.ts` counts/comments.

**Rename/reclassify rather than delete**
- All 63 `"kind": "PARITY"` checks: reassign to real kinds (`API`, `INVARIANT`, `ROUTE`, `UI_BUTTON`, `WORKER`, `DIALOG`, etc.); keep the product checks. Act 18 c1–c3 are exception (delete migration-only).
- `WorkerCoverageItem.rustStatus` (`PORTED/PARTIAL_DEVIATION/N/A`): replace with product/runtime info (all implementation is Rust); update `CoverageView` column + `types.ts` + 33 entries. `PARTIAL_DEVIATION` wording is port residue.
- `TranscriptCoverageItem` status column: remove `Deviation Status` column; keep transcript list and categories (`MIGRATION_PROMPT` is product report-schema migration).
- `ExportView`/`parityRunner` run comparator: **reuse** as neutral baseline-vs-candidate comparison; rename labels (`parityComparator` → run comparator), remove only 501/deviation parts.
- `Server_PDF` product check `act14-s01-c8`: keep; reclassify if needed; remove `RUST-501-SERVER-PDF` reference and "TS parity" wording.
- Product parity text in `acts-12-15.ts:2168-2239` (restore drill `balanceParity`/`objectStorage`), `coverage.ts:1078,1126` (transcript/Companion byte/snapshot parity), `acts-17-18.ts:9,475-600` (Companion content parity) — **keep** (possibly reword "parity" → "integrity/freshness" only if owner wants zero term).
- `StackProfile`/`DefectStack` legacy normalizers (`api.ts:559-567`, `db.ts:249-284`): keep data compatibility; reword comments; no parity UI.

**Risks (UAT):**
- Removing `rustParity.note`/prose may drop product facts that exist nowhere else in a step (e.g. random UUID MFA, bcrypt cost, 21 search providers, pgos2 storage); move unique facts into `learning`/check text before deleting. Run prose scan (`test/catalog.test.ts:69-127`) after edits.
- Counts change if c1–c3 deleted (550→547; act 18 20→17); update `test/catalog.test.ts:153-229`, `tests/unit/guide-academy-contracts.test.ts:201-258`, `uat-studio/package.json:6`, `uat-studio/README.md:40-46`, all `project-design` docs via generator, and Guide if it quotes counts.
- Live SQLite may contain historical `RUST_501_EXPECTED` verdicts (`/var/lib/pg-uat` unreadable); add non-destructive normalization/backfill before removing the verdict value.
- `uat-studio/dist` is untracked and packaged by `pgctl`; rebuild `bun run build` before deploy; CI builds it (`ci.yml:199`).

### 4.2 backend-rs — remove migration-parity artifacts, keep product parity/tests

**Delete**
- `backend-rs/PARITY.md`.
- `backend-rs/DEVIATIONS.md` (or rewrite as non-parity Rust engineering decisions if owner wants; current title/format is explicitly TS deviations).
- `backend-rs/tests/parity/` (`README.md`, `run-ci.sh`) — references deleted tools.
- `backend-rs/tests/parity-fixtures/` — delete `db-smoke/`, `reads/`, `core-reads/`, `writes/`, `planner/` after rewriting/relocating planner expected-plan fixture (only consumer `planner_parity.rs`).
- `pgctl cutover` (`bins/pgctl/src/cutover*.rs`, `cutover/*.rs`, CLI variant `cli.rs:166-172`, `main.rs` mods, `commands.rs` dispatch, parity ledger tests), `scripts/dev-cutover-to-rust.sh`, `docs/runbooks/dev-cutover-to-rust.md` (if owner treats them as migration-parity scripts/docs; they are inspect-only TS-era tools).
- `crates/pg-upstream/src/shadow.rs` + exports `lib.rs:61-66` + tests (`project-design` says dormant; R8 likely wants gone). Check nothing else imports it (only lib re-export; edges use other symbols).
- Stale CI test assertions: `backend-rs/bins/pgctl/tests/ci_workflows.rs:52,88,92` assert `tools/{route-inventory,codegen,parity}` commands that no longer exist; verify and remove/update.
- `backend-rs/tools/live` parity bits: `collection.ts:14` (`covers`/status.json), `run.ts:909-910` ledger instructions, `lib/http-client.ts:2,60-61,70-220` `PARITY_*` errors/comments, `lib/scratch-db.ts:68-191` `PARITY_*` errors/`pg_parity` names, `lib/binaries.ts:6,26,47` `PARITY_*` env names, `lib/redact.ts:2-4` comment, `README.md:1-7,79`. Keep runner; update docs/tests after renaming env/DB names.

**Rewrite/rename (do not lose product coverage)**
- `crates/pg-deploy-plan/tests/planner_parity.rs`: rewrite as Rust-owned expected plan test (move `example.env`/expected plan fixture out of `parity-fixtures`, strip `generator: deploy/lib/hostPlanner.ts` metadata/TS names) or fold into `plan.rs` tests. Keep the distributed example env coverage.
- `crates/pg-guard/tests/resolver_parity.rs`: rename to a resolver/visible-rails contract test; keep 536-line DB test (it covers product fallback filtering/ranking).
- `crates/pg-report-engine/tests/spec_hash_parity.rs`: rename to `spec_hash_contract.rs`/similar; keep golden released hash vector and ECMAScript number/key order tests (product report spec hashing); remove TS-source attribution lines.
- `crates/pg-spec-importer/tests/schema_parity.rs` (+ `fixtures/schema-issues.json`): rename to schema-issue contract test; keep corpus/behaviour; remove "Zod/TypeScript generator" framing or regenerate corpus from Rust if owner requires.
- `crates/pg-spec-importer/tests/transcript_parity.rs` (+ transcript fixtures): rename to transcript golden test; keep frozen product transcripts.
- `bins/core-rs/tests/inventory_parity.rs`: replace with Rust-owned route-catalog/policy test or delete once `routes check`/edge inventory tests cover it; keep product assertion that mounted routes match policy.
- `crates/pg-http/src/policy.rs` + `bins/core-rs/src/routes/mod.rs` + `routes-policy.json` + ~route registration helpers + edge tests: `ts_origin`/`tsOrigin` provenance. **Choose**: (a) minimal: keep field but rename to neutral `route_origin`/`source` in code/docs; or (b) full: remove field/schema/enforcement, regenerate `routes-policy.json`; update `inventory_parity`, edge inventory tests, project-design API matrix generator. Both require touching `routes-policy.json` (672 entries) and tests asserting non-empty/prefix `ts_origin` (e.g. `admin_extras/tests.rs:74-109`, `admin_operations/tests.rs:1415`, `checkout/tests.rs:485`, `checkout-edge/tests/routes_served.rs:228`, `routes/mod.rs:525`). Risk: large mechanical diff; break `core-rs routes check` or edge inventory tests if missed.
- Route-inventory golden fixtures (`MANIFEST.sha256:44-47`): product tests consume `routes.json`/`edge-routes.json`; if removing TS origins, regenerate a Rust-owned route catalog and update manifest. Frozen-manifest change needs owner approval (golden vectors are a release gate; Act 18 c3). At minimum rename test functions/comments referencing TypeScript inventory and remove TS-origin assertions.
- `crates/pg-deploy-config/src/model.rs:106-115` (`ImplKind::{Ts,Both}`) / `ports.rs` coexistence ports / `crates/pg-deploy-plan/src/route.rs` route-table/workers handover: decide whether to strip TS pools/commands. If kept for historical config parsing, document as compatibility only and remove `ts` artifacts from current docs/release archive? Risk: release packaging embeds `rendered/route-table.json`/`workers.json` (`project-design/parts/07-deploy/01-host-planner.md:156-157`, `04-pipeline.md:279-280`); `pgctl` 544+ tests expect `route-table`/`workers`/`impl=both`. Flag as Phase 3 decision rather than blind delete.
- `backend-rs/README.md:13,15,33,96,104`, `Cargo.toml:95`, `deny.toml:12`, crate README/blueprints and 56 backend-rs files (115 lines) citing `DEVIATIONS.md`/`PARITY.md`/`tools/parity`/`DEV-xxx`: update comments to standalone Rust rationale (no removed-doc pointers).
- 450 test-attributed Rust fn names across 313 files include `typescript`/`_ts_`/`parity` (e.g. `golden_*` tests, `*_match_the_typescript*`). Strict R8 says no migration-parity tests remain: prioritize the 6 `*_parity.rs` files and 19 tests in them; then sweep test names/comments (mechanical rename, assertions stay product contracts). Do not delete assertions that test real behavior.

**Keep**
- `backend-rs/tools/live` runner itself (product release smoke) after removing parity ledger bits.
- `tests/golden-vectors/*` (27 files) + `MANIFEST.sha256` (frozen regression fixtures; product crypto/money/contracts; `cli-verify-golden` / Act 18 c3 rely on it).
- Real money/backup/storage parity code/tests (list in §2.5): `pg-ledger`/`pg-workers` shard `PARITY` state/repair/metric, backup-daemon `balance_parity`/`verify_manifest_parity`/`OBJECT_STORAGE_*_PARITY`, deploy plan observability alert, state-backup key parity, Companion simulator parity, docs/Guide/Academy restore drill and object-storage parity text.
- `pgctl sandbox sync`, `seed sandbox-providers`, `tools/live`, `tools/lab` product tooling (`tools/parity` separate and already deleted).

### 4.3 Docs/project-design/design cleanup

- Edit `project-design/parts/**` (do not hand-edit generated files): `08-testing/06-story-uat-studio.md` (lines above), `08-testing/01-suite-catalog.md` (`:64,108,141,149,182-185,201-202,215,322`), `08-testing/00-strategy.md` (`:93,115`; line `:156` keep money parity), `01-core-back/11-tests-and-benchmarks.md` (`:29,106,327`), `00-platform/00-overview.md:68,276`, `00-platform/06-rust-ntex-port.md:101,170,258`, `00-platform/01-service-topology.md:376`, `01-core-back/01-api-surface.md:40,320,352`, `01-core-back/02-engine.md:40,419,429`, `01-core-back/04-governance-compliance.md:49,322,351`, `01-core-back/07-data-schema-and-migrations.md:50`, `02-edge-services/00-shared-core-upstream-client.md:27,42,218-220,294,316,333`, `07-deploy/04-pipeline.md:161,168,279-280`, `07-deploy/07-health-rollback-and-recovery.md:126,236`, `07-deploy/01-host-planner.md:156-157`, `09-future-and-unimplemented/03-deferred-features.md:48`. Update history rows in affected parts as appropriate (new dated entry appended in `project-design/TRACKER.md`).
- Regenerate: `bun scripts/project-design/build.ts` then `--check`, `bun scripts/project-design/check.ts`; makes `PROJECT_DESIGN.md`, `STATUS.md`, appendices, blueprints current. `design-source-map.md` if design files deleted.
- Update `docs/runbooks/testserver-deployment.md` (stale UAT counts/release `:165-166`, UAT tracks/probe `:148-195`); `backend-rs/README.md` etc; `README.md`/`AGENTS.md` only if UAT commands/counts change.
- `design/14-rust-port/**` (11 docs, parity/TS counts listed in §2.4) and `design/15-system-finalization/*` historical migration docs: owner decision — R8 says no migration-parity docs remain; if design/** is retained as historical archive, annotate/archive explicitly; if strict deletion, remove/relocate those files and update `design/README.md`, `design-source-map.md`, project-design references. Do not touch `design/16-uat-redesign/final-plan.md` R8 rule itself.

### 4.4 Missing Rust replacements to add before deleting parity docs/tests

1. **`SERVER_PDF` 501 contract test**: add Rust route tests for admin `catalog_execute` and merchant report execute asserting HTTP 501 + `SERVER_PDF_NOT_CONFIGURED` and no state mutation (`bins/core-rs/src/routes/admin_report_engine/writes.rs:2724-2729`, `merchant/report_writes.rs:4917-4922` currently only source; no test found).
2. **Outbox read-model live-PG test** (`DEV-037`): test `apply_attempt_read_model_deltas`/relay transaction updates `rm_merchant_daily_stats`/`rm_route_daily_volumes` in a real PostgreSQL transaction (currently only folding golden test `golden_outbox_payloads.rs:554`).
3. **Route coverage replacement** for `inventory_parity.rs`/edge inventory: a Rust-owned mounted-route vs inventory/policy assertion (or accept `core-rs routes check` + edge tests after regenerating native inventory).
4. **`DEV-049` live WAL-G/Barman lab**: only runtime lab gap; document as operational gap (not unit test) if keeping DEV notes removal.
5. **Planner fixture**: fold `example.env` service/host/port/backup assertions into native `pg-deploy-plan` test (or Rust-owned expected JSON with no `ts` generator field).
6. **Data Lab / UAT product checks**: no current test covers UI or live Data Lab actions; if UAT redesign keeps Data Lab, tests for actions needed (separate Phase 0 Data Lab investigator will list root causes, e.g. missing `cli-seed-sandbox-providers` allowlist binding).

### 4.5 Risks / blockers / open decisions

- **Live DB unreadable**: `/var/lib/pg-uat/uat-studio.sqlite` is `0750 pguat:pguat`; cannot confirm stored runs/verdicts/action logs beyond `/api/runs` (2 defaults). Need owner/root access if preserving/migrating live UAT data matters.
- **No visual/browser verification in this pass**: HTTP 200 + source only; UI behavior and "what the newcomer sees" is the separate Newcomer pass. No live Data Lab action executed.
- **R8 breadth decision**: strict "no migration-parity docs/tests remain" extends beyond UAT to (a) `ts_origin`/route-inventory TS fixtures + `routes-policy.json` 672 entries, (b) 450 TS/parity-named Rust test functions across 313 files, (c) dormant `pg-upstream::shadow` / `ImplKind::{Ts,Both}` / `pgctl route-table`/`workers handover`, (d) historical `design/14-rust-port/**`, `backend-rs/IMPLEMENTATION_TRACKER.md`, `project-design/TRACKER.md` history. This is a much larger change than removing the UAT parity tab/`DEVIATIONS.md`/`PARITY.md`/cutover parity ledger. Phase 3 must choose the boundary; do not silently leave half.
- **Frozen manifest conflict**: `backend-rs/tests/golden-vectors/MANIFEST.sha256` pins route-inventory JSON and 27 golden vector files; changing them breaks `sha256sum -c`/Act 18 c3 and must be explicit owner-approved. Renaming tests/comments does not.
- **Data loss risk**: deleting `DEVIATIONS.md` removes the only prose catalog of 111 TS-vs-Rust decisions; migrate any operational facts not present in project-design/README/tests before deletion (e.g., `DEV-049` live lab gap, `DEV-051` residual open notes, `DEV-031`/`DEV-048`/`DEV-058` open items in audit table).
- **UAT count ripple**: deleting Act 18 c1–c3 changes 550 checks (→547) and every count assertion/doc (`uat-studio/test/catalog.test.ts`, `tests/unit/guide-academy-contracts.test.ts`, `README`, `package.json`, `project-design` parts/generated, possibly Guide/Academy/Companion refs). If instead reclassifying/keeping checks to preserve 550, they cannot remain migration-parity checks; rewrite them to product verification.
- **`test/catalog.test.ts` prose guard** (`:83,119`) already bans `typescript backend`/`ts stack`/`ts vs rust`; R8 needs analogous guard for `rustParity`, `RUST_DEVIATIONS`, `DEV-`, `RUST_501`, `kind: "PARITY"`; currently absent.
- **Stale docs to fix while in R8**: project-design 10/6,418/17-act claims, runbook 17/489/release; `06-story-uat-studio.md` lists nonexistent UAT test `ci-content-playwright-gates.test.ts`; `tools/live/README.md:79` references nonexistent `tools/parity/live-contract.test.ts`; `tests/parity/run-ci.sh` calls deleted tools.
- **No product code/config/tests/docs/database modified** in this pass; only this `_inventory.md` written.
