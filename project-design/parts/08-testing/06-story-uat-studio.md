---
id: testing.uat-studio
title: Standalone Part Wall UAT Studio
status: implemented
confidence: high
last_verified: 2026-12-24
verified_against: uat-studio-v3-2-wp-02
code:
  - uat-studio/package.json
  - uat-studio/README.md
  - uat-studio/server
  - uat-studio/catalog/l5
  - uat-studio/catalog/ui-surface-manifest.json
  - uat-studio/catalog/types.ts
  - uat-studio/catalog/path.ts
  - uat-studio/catalog/coverage.ts
  - uat-studio/catalog/terms.ts
  - uat-studio/catalog/recipes.ts
  - uat-studio/catalog/datalab.ts
  - uat-studio/catalog/runners.ts
  - uat-studio/AUDIT.md
  - uat-studio/BUILD_TRACKER.md
  - uat-studio/web
  - uat-studio/test
  - uat-studio/server/datalab/v3-actions.ts
  - uat-studio/server/datalab/sql-actions.ts
  - uat-studio/server/datalab/cli-runner.ts
  - uat-studio/server/runners/v3-runners.ts
  - uat-studio/server/routes/v3-datalab.ts
  - uat-studio/server/routes/v3-runners.ts
  - uat-studio/server/routes/v3-state.ts
  - uat-studio/catalog/content/index.ts
  - uat-studio/web/src/v3
  - uat-studio/web/build.ts
  - uat-studio/web/headless-check.ts
  - backend-rs/bins/pgctl/src/service_uat.rs
  - backend-rs/bins/pgctl/src/db_urls.rs
  - backend-rs/bins/pgctl/src/orchestrate.rs
  - backend-rs/bins/core-rs/src/cli/cases.rs
  - backend-rs/crates/pg-deploy-config/src/uat.rs
  - backend-rs/crates/pg-deploy-config/src/storage_model.rs
  - backend-rs/crates/pg-deploy-config/src/import_env.rs
design_sources:
  - design/uat-redesign/UAT_STUDIO_V3_2_PLAN.md
  - design/uat-redesign/build/plan.md
  - design/uat-redesign/build/data/steps.md
  - design/uat-redesign/build/data/verifiers.md
  - design/13-sandbox/fake_rails_engine_and_sandbox_execution_plane_redesign_plan.md
  - project-design/parts/08-testing/00-strategy.md
  - project-design/parts/08-testing/01-suite-catalog.md
tests:
  - uat-studio/test/l5-server.test.ts
  - uat-studio/test/l5-datalab.test.ts
  - uat-studio/test/l5-verifiers.test.ts
  - uat-studio/test/l5-catalog.test.ts
  - uat-studio/test/l5-i18n.test.ts
  - uat-studio/test/l5-no-parity.test.ts
  - uat-studio/test/l5-store-migration.test.ts
  - uat-studio/test/gate-coverage-100.test.ts
  - uat-studio/test/v3-catalog.test.ts
  - uat-studio/test/v3-store.test.ts
  - uat-studio/test/v3-datalab-runners.test.ts
  - uat-studio/test/v3-state.test.ts
  - uat-studio/test/v3-environment-mtls.test.ts
  - tests/unit/guide-academy-contracts.test.ts
gaps:
  - The legacy Part Wall modules and API are pinned in-process by seven `l5-*.test.ts` suites plus the L5 contract test in `tests/unit/guide-academy-contracts.test.ts` and remain in source until L5 deletion (WP-10); the served UI is now the v3.2 6-view SPA (WP-03). v3.2 tests (`test/v3-*.test.ts`) cover catalog/coverage/store, the Data Lab/Runner action engine and state/run/export APIs, while live Data Lab/runner execution is proved on the test server in `uat-studio/BUILD_TRACKER.md`.
  - WP-03 adds `uat-studio/web/headless-check.ts`, which boots the built v3.2 SPA on a temporary server and drives all 6 views plus Arabic RTL in headless Chromium (14 checks, zero console/page/HTTP errors); there is no separate Playwright spec under `tests/e2e` targeting UAT Studio yet, and the legacy gate-09 script still targets the retired Part Wall DOM.
  - External official-provider sandbox and attested testing-server live certification remain `BLOCKED_EXTERNAL`; UAT verifiers report BLOCKED/NOT_VERIFIED honestly where that evidence is absent.
  - Gate-10 (fresh-reader Phase 5 evidence) is deliberately not produced by Phase 4 or the automated suite; it requires two real fresh-reader sessions plus SQLite verification-log cross-checks.
  - UAT Studio is non-production only: loopback bind by default, session cookie + CSRF, Nginx basic auth for the public vhost, and no multi-user account administration beyond the four fixture identities.
---

# Standalone Part Wall UAT Studio

## 1. Purpose

`uat-studio/` (version `2.0.0`) is a standalone, zero-external-runtime-dependency Bun 1.4 application (SPA + server on port `5299`) presenting **L5 "Grow the Machine — The Part Wall"**: one screen-by-screen tutorial wall plus a small Data Lab for **read-only verification and preparation** of the Payment Gateway Monolith.

It is a non-production walkthrough and evidence tool. It is not a payment service, replaces no automated suite, and performs no behaviour under test: every check outside the three Data Lab actions is read-only, the four verifiers/data-lab identities never write payment state, and the tutorial body stays unchanged English while the application chrome switches between English and Arabic with right-to-left layout.

The former 18-act story, run/track management, migration-parity comparison, pasted-log/pasted-token surfaces and old UAT views were deleted in the 2026-12-23 redesign (R8 boundary). No parity UI, parity docs, parity runner or old run/verdict tables remain.

## 2. Architecture

### 2.1 Server (`uat-studio/server/`)

Bun native primitives only (`Bun.serve`, `bun:sqlite`, `node:crypto`), no external runtime dependencies.

- **Entry and DB path (`index.ts`).** `createUatServer(options)` exports the server; `main()` runs it. `resolveDbPath(explicit)` resolves, in order: the trimmed explicit argument → trimmed `UAT_DB_PATH` → `/var/lib/pg-uat/uat-studio.sqlite`. `/api/health` returns `version: "2.0.0"`, `schemaVersion: 2`, the resolved `dbPath` and `summary: { screens: 42, steps: 18, areas: 18, actions: 3, verifiers: 40 }`. `/favicon.ico` answers `204`.
- **Loopback and Host guard (`session.ts`).** `UAT_HOST` defaults to `127.0.0.1`; `bindGuard` refuses any non-loopback bind unless `UAT_ALLOW_NON_LOOPBACK=true` and the host appears in `UAT_ALLOWED_HOSTS`. Every API request must present an allowlisted `Host` (otherwise `421 UAT_HOST_NOT_ALLOWED`), and non-safe methods must pass the same-origin `Origin`/`Sec-Fetch-Site` check (`403 UAT_ORIGIN_FORBIDDEN`).
- **Session and CSRF (`session.ts`).** `/api/health` and `/api/bootstrap` are public; `/api/bootstrap` creates or returns the per-browser `uat_sid` session and exposes its CSRF token. Cookie flags: `HttpOnly; SameSite=Strict; Path=/; Max-Age=2592000` (optional `Secure`). Every other API route requires the session (`401 UAT_SESSION_REQUIRED`) and mutations require the `x-pg-uat-csrf` header compared with `timingSafeEqual` against the session's 32-byte random CSRF token (`403 UAT_CSRF_INVALID`).
- **HTTP hardening (`http.ts`).** Responses always carry CSP `default-src 'self'; ... frame-ancestors 'none'; base-uri 'self'; form-action 'self'`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, `Cache-Control: no-store`; no `Access-Control-Allow-Origin` header is emitted. JSON bodies require `application/json` (`415`), are byte-capped (64 KiB default, 8 KiB verify, 1 KiB preflight, 4 KiB action run; `413 PAYLOAD_TOO_LARGE`) and reject invalid JSON (`400 INVALID_JSON`). Static serving rejects NUL/backslash/`..` traversal (`400`) and unknown assets (`404`) while falling back to `index.html` for SPA routes.
- **SQLite v2 store (`store.ts`).** WAL mode with `PRAGMA user_version = 2` and `uat_schema_meta(schema_version=2)`. Tables: `uat_sessions`, `uat_progress` (per-session visited screens), `uat_session_state`, `uat_verification_logs` (redacted observed JSON per check) and `uat_action_logs` (action id, ok, redacted result, summary, duration). On startup the store drops legacy v1 tables (`action_logs`, `check_results`, `step_results`, `defects`, `uat_runs`), checkpoints and VACUUMs so old action output and test tokens do not linger; there is no `/api/runs` route (`l5-store-migration.test.ts`).
- **Redaction (`redact.ts`).** `redactString`/`redactValue` redact header values up to whitespace (`Authorization`, `Cookie`, `x-api-key`, `x-pg-csrf`), `Bearer` tokens, `sk_live_`/`sk_test_`, `pg_live_`/`pg_test_`/`pg_sbx_` tokens, JWTs, `password|token|secret|key|csrfToken|databaseUrl|...=` assignments and URL `key=` parameters. Request log lines print only the redacted path and query.
- **Credentials and product client (`credentials.ts`, `product-client.ts`).** Exactly four fixed identities: `verifier` (`uat.verifier@pg.dev`), `datalab` (`uat.datalab@pg.dev`), `operator` (`uat.operator@pg.dev`) and `caseBOwner` (`uat.caseb.owner@uat.local`). Passwords are read from `$CREDENTIALS_DIRECTORY/<UPPERCASE_KEY>` (systemd `LoadCredential`) first, then the matching `UAT_*_EMAIL`/`UAT_*_PASSWORD` env key (an absolute existing file path or the raw value), trimming one trailing newline; values are never logged or returned. `createReadOnlyClients({ readOnly: true })` builds fixed-identity sessions per edge and enforces GET-only calls, raising `READ_ONLY_VIOLATION` on writes; Data Lab admin writes use the dedicated `datalab` client. `edgeGet(plane, fullPath)` is the only cross-edge accessor; portal HTML is fetched via `publicGet`.
- **API routes.** `GET /api/health`, `GET /api/bootstrap`, `GET /api/catalog`, `GET /api/progress`, `POST /api/progress/visit`, `POST /api/progress/reset`, `GET /api/datalab/actions`, `GET /api/datalab/logs`, `POST /api/datalab/actions/:id/preflight`, `POST /api/datalab/actions/:id/run`, `GET /api/verify/catalog`, `POST /api/verify/:checkId`. Unknown `/api/*` answers `404 NOT_FOUND`; other non-GET/HEAD static methods answer `405 METHOD_NOT_ALLOWED`.

### 2.2 Data Lab (`server/datalab/` and `server/routes/datalab.ts`)

Exactly **three** server-side actions (the old 27-action lab is deleted):

| Action | Mutates | Confirmation | Purpose |
| :--- | :--- | :--- | :--- |
| `prepare-case-a` | yes | `PREPARE CASE A` | Preflight + scoped preparation of the Sandbox Case A baseline (link/route/velocity/Fake Rails scenario) |
| `reset-case-a` | yes | `RESET CASE A` | Preflight + scoped reset of the Case A baseline |
| `find-case-b` | no | none | Deterministic canonical Case B lookup (`AML-00021565`) to locate the merchant payment row and confidential case |

- Each action has a live per-session **preflight** that checks credentials, plane targets, canonical records and failure sentences; the preflight result is cached per session and a run without a passing preflight answers `409 PREFLIGHT_FAILED`. `prepare-case-a`/`reset-case-a` require the exact confirmation phrase (`400 CONFIRMATION_REQUIRED` otherwise); `find-case-b` requires none.
- Actions use `systemd` credentials through the four identities, redact all evidence before SQLite logging, refuse the wrong execution plane, and never perform the behaviour under test (the tester still performs the actions by hand). Preflight failures return canonical full sentences (including the fix) in `detail`; the UI keeps Run disabled until preflight passes and the exact phrase is entered. The Case A/Case B preparation screens describe the real action flow (`Preflight` required, exact `PREPARE CASE A` / `RESET CASE A` phrase where applicable, `find-case-b` phrase-free) and list the future-tense `What Run will do:` steps before Run, switching to `Data Lab just did these for you:` only after the result arrives.
- Data Lab logs are served from `uat_action_logs` via `GET /api/datalab/logs?limit=N` and expose only redacted summaries.

### 2.3 Verifiers (`catalog/l5/verifiers.ts`, `server/verifiers/**`, `server/routes/verify.ts`)

- **40 read-only verifier ids**: Case A 8 (`case-a-ready`, `case-a-initiate`, `case-a-timeout`, `case-a-no-charge`, `case-a-healthy-scenario`, `case-a-bank-approve`, `case-a-resolved`, `case-a-replay`), Case B 6 (`case-b-lookup`, `case-b-merchant-row`, `case-b-same-record`, `case-b-reviewer-list`, `case-b-reviewer-detail`, `case-b-operator-denied`), A13 6 (`a13-backup-overview`, `a13-delta-status`, `a13-restore-drill`, `a13-vault-summary`, `a13-limits`, `a13-vault-controls`), Data Lab 3 (`datalab-credentials`, `datalab-case-a-ready`, `datalab-case-b-ready`) and 17 area verifiers (`area-a01-...`..`area-a18-...`, excluding A13 which uses its six `a13-*` ids).
- Each `VerifierSpec` carries its allowed `params`, `requiredParams`, exact `expected` facts and failure/not-verified reason and fix hint. `POST /api/verify/:checkId` accepts only `{}` or `{params}` with allowlisted string params (≤256 chars; `400 INVALID_PARAMS`), answers `404 VERIFIER_NOT_FOUND` for unknown ids, executes read-only edge/portal checks through the fixed identities, and returns `{checkId, status, observed, expected, reason, fixHint, checkedAt, evidence}` where `status` is one of `PASSED`, `FAILED`, `BLOCKED` or `NOT_VERIFIED` (never a guessed pass). Every run is recorded in `uat_verification_logs` under the session.
- The verifier session (`uat.verifier@pg.dev`) holds a fixed 14-authority read-only set: `aml:read`, `approval:read`, `attempt:read`, `case:read`, `cashout:read`, `compliance:read`, `finance:read`, `gateway:read`, `kyb:read`, `merchant:read`, `sandbox:read`, `security:read`, `settings:read`, `system:storage:read`.

### 2.4 Frontend SPA (`uat-studio/web/` → `uat-studio/dist/`)

- Bundled offline by `bun run web/build.ts` (`bun run build`) into `dist/index.html`, `dist/app.js` and `dist/app.css`; no runtime dependencies were added to `package.json`.
- **42 routes** (`catalog/l5/steps.ts`, `server` summary `screens: 42`): Home, Case A prep (`/case-a`) + 7 action screens (`/case-a/1`..`/case-a/7`), Case B prep (`/case-b`) + B0–B4 (`/case-b/0`..`/case-b/4`), `/areas` index + A01–A18 (`/areas/A01`..`/areas/A18` including the A13 vault page), `/data-lab` + 3 action pages (`/data-lab/prepare-case-a`, `/data-lab/reset-case-a`, `/data-lab/find-case-b`), `/states`, `/help`, `/reset` and `/notes` — exactly 42 authored screens.
- **UI behaviour.** Every screen shows its authored exact title/H1/facts/folds; predictions hide the answer until Show answer; Copy buttons copy the visible token and flip Copy→Copied→Copy; terms render as chips opening a dismissible panel that restores focus and are never matched inside emails, URLs, paths or technical identifiers (`- . / @ _ :` token boundaries); `By hand`, `Data Lab (quick)` and `Use last lookup` are the only allowed verification helpers; `[data-verify-card]` labels are the only text inputs outside Data Lab. No form, select, textarea, other input, inline `onclick` or mutation control exists outside Data Lab.
- **Chrome and Arabic scope.** `CHROME_EN`/`CHROME_AR` contain 47 keys each; the header, navigation, buttons, fold titles, state labels, jump menu, progress line, reset line and not-found copy switch EN↔AR with `html[dir=rtl]` chrome and RTL layout, while the tutorial body stays left-to-right English. The two authored non-Arabic-value exceptions are the brand `THE PART WALL` and the AR language-switch label `English`. Locale persists across reload; `/reset` clears visit marks only and reports `0 of 42 screens visited`.
- **Content data.** 199 terms, 8 recipes, 18 Case A/B/A13 wall actions (Case A 7, Case B 5, A13 6), 18 area pages with one first action each, predictions for Case A/Case B/A13, states (4 status lines, 24 wording rows and the money-defect rule), 4 `/notes` sections (18 lines, 3 codes) and 10 `/help` sections. The mobile layout at 390 px keeps a 76 px sticky topbar, an 18-link All areas panel, Back to top focusing the H1 and zero horizontal overflow across all 42 routes.

### 2.5 Deployment (`backend-rs/bins/pgctl/src/service_uat.rs`, `orchestrate.rs`)

- UAT Studio is non-production only (`uat_studio.enabled` and not `Environment::Production`). `pgctl up` stages: **13a** `seed sandbox-providers`, **13b** opt-in `seed testing-live-providers`, **13c** `seed synthetic`, **13d** always-run `core-rs admin seed-uat` (idempotent, own `"seed-uat"` marker, remote env only on stdin, four fixture accounts), **13e** UAT Studio + test mail sink bundle/units/Nginx.
- `pg-uat-studio.service` runs as `pguat`, `StateDirectory=pg-uat`, with inline non-secret `Environment=` values and four `LoadCredential` entries: `UAT_DATA_LAB_PASSWORD`, `UAT_OPERATOR_PASSWORD`, `UAT_VERIFIER_PASSWORD`, `UAT_CASE_B_OWNER_PASSWORD` from root-owned `0400` files `uat_data_lab_password`, `uat_operator_password`, `uat_verifier_password`, `uat_case_b_owner_password` under `/etc/pg/credentials/pg-uat-studio/`. There is no UAT `config.env`/`EnvironmentFile`. `UAT_DB_PATH` is `/var/lib/pg-uat/uat-studio.sqlite`. Each password resolves from its explicit `UAT_*_PASSWORD` reference else `DEV_PASSWORD` in non-production (a present unresolved explicit reference is an error; absent both prints `[INPUT_REQUIRED]` and stops).
- A non-empty `UAT_STUDIO_TRACKS`/`[uat_studio].tracks` is rejected by v2 validation (`UAT_STUDIO_TRACKS is not supported by the UAT v2 server; remove it from the env file`); the deploy makes no `/api/runs` or track calls. The public vhost is behind Nginx HTTP basic auth (`:8448` public, loopback `:5299`); the loopback server itself is guarded by `UAT_ALLOWED_HOSTS`/`UAT_ALLOW_NON_LOOPBACK` and `UAT_PUBLIC_ORIGIN`.

## 3. Curriculum and coverage

| Dimension | Count | Notes |
| :--- | ---: | :--- |
| Routes / screens | **42** | Home, Case A prep + 7 actions, Case B prep + B0–B4, 18 areas (incl. A13), areas index, Data Lab + 3 action pages, states, help, reset, notes |
| Wall actions | **18** | Case A 7 + Case B 5 + A13 6, each with six authored facts, two folds and per-action obstacles |
| Areas | **18** | A01–A18; A13 is the vault page with its six `a13-*` verifiers |
| Data Lab actions | **3** | `prepare-case-a`, `reset-case-a`, `find-case-b` |
| Read-only verifiers | **40** | Case A 8, Case B 6, A13 6, Data Lab 3, areas 17 |
| Terms | **199** | Plain-English terms with short meaning, full explanation and reference |
| Recipes | **8** | R1–R8 six-fact procedures |
| Bilingual chrome labels | **47 EN / 47 AR** | RTL chrome; tutorial body LTR English |
| Browser routes in gates | **42** | gate-08 content conformance compares exact authored copy for all screens/areas/actions/terms/verifiers |

### 3.1 The Part Wall groups

| Section | What the learner does |
| :--- | :--- |
| Home / The Part Wall | Reads the six promises, the wall legend and 18 area links; opens the one carried payment (125.0000 LYD) and the start paths |
| Case A — the bank goes quiet | Prepares the Sandbox baseline in Data Lab, then runs Actions 1–7 by hand (initiate, OTP timeout → UNKNOWN, no-charge proof, restore bank, approve held payment, inquiry, idempotent replay) |
| Case B — the confidential file | Prepares the owning merchant seat (B0), then B1–B4: reviewer list/detail, same record, owning-merchant row, operator denial and the Arabic canonical merchant name |
| Areas A01–A18 | One screen per system area with the first action, six facts, two folds, strain, related links and its read-only verifiers; A13 adds the six-action vault page |
| Data Lab | Three action pages with live preflight, exact confirmation phrase, Run, redacted logs and the saved `last lookup` |
| States / Help / Reset / Notes | Authored status and failure wording, help sections, progress-only reset and developer notes |

### 3.2 Data Lab and verifier status vocabulary

Data Lab preflight returns `{ok, actionId, checks[], failedReason?, failedFixHint?, detail?}`; failed preflight keeps Run disabled even after the phrase is typed. Verifier results use exactly `PASSED`, `FAILED`, `BLOCKED` and `NOT_VERIFIED`: `BLOCKED`/`NOT_VERIFIED` are honest outcomes when a required capability or host is absent (for example the two-host restore or external provider certification) and are not failures of the reader.

## 4. Verification

```bash
cd uat-studio
bun install --frozen-lockfile
bun run build
bun run typecheck
bun test
```

Current unit evidence (2026-12-23, WP-15 tree): **76 tests pass / 0 fail / 5,784 expect() calls across 6 files**:

- `test/l5-server.test.ts` — server contract, loopback/host guard, session/CSRF, headers/limits, redaction matrix, SQLite v2 schema, no old runs routes.
- `test/l5-store-migration.test.ts` — opening a legacy v1 SQLite database drops old tables and removes stale token bytes by VACUUM.
- `test/l5-datalab.test.ts` — 3-action preflight/confirmation/body/order/redaction/SQLite log contracts against a local product stub.
- `test/l5-verifiers.test.ts` — 40 verifier ids, `VERIFIER_NOT_FOUND`/`INVALID_PARAMS`/`NOT_VERIFIED`/`VERIFYING`, read-only ProductClient, params and result shape.
- `test/l5-catalog.test.ts` — 42 routes, exact authored content vs `screens/**`/`data/**`, link map, terms, recipes, predictions, states/notes/help and bilingual chrome.
- `test/l5-i18n.test.ts` — EN/AR locale toggle, persistence, RTL attributes, body-LTR scope and label completeness.
- `test/l5-no-parity.test.ts` — banned old parity/18-act strings absent from active UAT source/README/package.json and old catalogue/server/view/test files absent.

Root contract: `tests/unit/guide-academy-contracts.test.ts` pins `{screens:42, steps:18, areas:18, actions:3, verifiers:40}`, 18 areas, 3 Data Lab actions, ≥184 terms and absence of the banned old L5 strings.

Gate scripts live in `design/uat-redesign/build/gates/` (`gate-01` server contract, `gate-02` security/redaction, `gate-03` live Data Lab, `gate-04` live verifiers, `gate-05` product fixes, `gate-06` R8 boundary, `gate-07` UAT build/typecheck/tests, `gate-08` content conformance, `gate-09` Chromium browser checks, `gate-10` Phase 5 fresh-reader evidence — intentionally not produced in Phase 4, `gate-11` verifier contract, `gate-12` R8 replacement tests). `gate-01`, `gate-02`, `gate-03`, `gate-04`, `gate-07`, `gate-08`, `gate-09`, `gate-11` are the UAT-side gates; `gate-06` and `gate-12` guard the R8 boundary.

The CI `uat-studio` job installs the frozen lockfile and runs `bun test` and `bun run build`.

## 5. Status and gaps

### Implemented

- L5 Part Wall catalogue: 42 routes, 18 wall actions, 18 areas, 3 Data Lab actions, 40 read-only verifiers, 199 terms, 8 recipes, 47 EN/47 AR chrome keys, exact authored content conformance and EN/AR RTL chrome.
- Loopback-only server with Host/Origin guards, `uat_sid` HttpOnly SameSite=Strict session cookie, per-session `x-pg-uat-csrf` constant-time check, strict security headers, JSON limits, redaction and WAL SQLite v2 (`uat_sessions`, `uat_progress`, `uat_session_state`, `uat_verification_logs`, `uat_action_logs`).
- Read-only ProductClient (`READ_ONLY_VIOLATION`), four fixed systemd-credentialed identities, verifier read-only 14-authority set, Data Lab live preflight/confirmation/redaction/logging.
- Deploy integration: Stage 13d always-run `admin seed-uat` with stdin-only env and own marker, Stage 13e root-owned `0400` `LoadCredential` files + inline non-secret unit env, no tracks API, default `/var/lib/pg-uat/uat-studio.sqlite`.
- Old UAT parity artefacts, old views, old catalogue, run comparison and old tests removed; `l5-no-parity.test.ts` guards the boundary.

### Partial

- Live Data Lab resets and live verifier checks need the local test stack; the unit suites use in-process SQLite and a local product stub. The live gates (`gate-03`, `gate-04`) cover the deployed-run evidence.
- Arabic content covers the chrome/navigation/buttons/fold titles/state labels/progress/reset/jump/not-found; the authored tutorial body stays English by owner decision.

### Deferred

- Multi-user authentication and server-side account management beyond loopback binding + Nginx basic auth (non-production test tool).
- A committed Playwright spec under `tests/e2e` for UAT Studio (Chromium checks live in `gate-09`).
- Real fresh-reader Phase 5 evidence (gate-10) is a Phase 5 activity and must not be synthesised in Phase 4.

## 6. Source references

### Design and parts

- `design/uat-redesign/build/plan.md`, `design/uat-redesign/build/data/steps.md`, `design/uat-redesign/build/data/verifiers.md` (build plan and canonical authored facts).
- `design/uat-redesign/build/gates/` (gate scripts).
- `project-design/parts/08-testing/00-strategy.md`, `project-design/parts/08-testing/01-suite-catalog.md`.
- `project-design/parts/00-platform/02-security-and-mtls.md`, `project-design/parts/00-platform/03-runtime-and-config.md`, `project-design/parts/07-deploy/{00-topology-and-config,04-pipeline}.md`.
- `design/13-sandbox/fake_rails_engine_and_sandbox_execution_plane_redesign_plan.md` (provider/Fake Rails context used by the verifiers).

### Code paths

- `uat-studio/catalog/l5/**`
- `uat-studio/server/**` (`index.ts`, `http.ts`, `session.ts`, `store.ts`, `redact.ts`, `credentials.ts`, `product-client.ts`, `datalab/**`, `verifiers/**`, `routes/**`)
- `uat-studio/web/**` → `uat-studio/dist/**`
- `uat-studio/test/**`


## 8. v3.2 rebuild status (WP-00 and WP-01 foundation, 2026-12-24)

`design/uat-redesign/UAT_STUDIO_V3_2_PLAN.md` defines a chaptered rebuild on top of `edb5bbaf`/HEAD without reverting product fixes, R8 removals or hardened server/deploy pieces. During WP-00 and WP-01 the **Legacy L5 UI and API remain served** (all existing `l5-*` tests and root contracts stay green) while the v3.2 catalog and store foundation are added alongside:

- **WP-00 audit:** `uat-studio/catalog/ui-surface-manifest.json` records every verified route, label, metric and name behind each count; `uat-studio/AUDIT.md` records current-UAT knowledge assumptions, Data Lab 27→23+9 diagnosis, first-day sign-ins, plane ownership, case production incl. idempotent replay, §4 corrections and owner decisions. `uat-studio/BUILD_TRACKER.md` logs real gate output per WP.
- **WP-01 catalog foundation:** `catalog/types.ts` defines the chapter/step/glossary/recipe/Data Lab/runner/coverage contracts; `catalog/path.ts` defines the canonical 15 chapters and 86 starting steps; `catalog/coverage.ts` generates the 12-tab matrix from the manifest and maps all items to canonical steps (with `test/gate-coverage-100.test.ts` enforcing 100% mapping); `catalog/terms.ts` holds fresh glossary definitions; `catalog/recipes.ts` holds reusable setup recipes.
- **SQLite store v3:** `UatStore` keeps the legacy v2 tables/methods for compatibility and adds `uat_v3_runs`, `uat_v3_step_state`, `uat_v3_check_results`, `uat_v3_confirmations`, `uat_v3_defects`, `uat_v3_action_logs` and `uat_v3_runner_logs` with redaction and per-session run ownership; `uat_schema_meta.schema_version` and `/api/health` now report `3` (the health API version remains `2.0.0` until the v3 shell deploy in WP-03/WP-04).
- **Verification (WP-01):** `cd uat-studio && bun test` -> 90 pass / 0 fail / 11,136 expect() calls across 10 files; `bunx --bun tsc --noEmit` exit 0. The v3 frontend shell, Data Lab/Runner backends and Chapter 1/act09-s02 content follow in WP-02..WP-04 and then stop for owner approval; L5 code remains until WP-10 deletes it.

### 8.1 WP-02 Data Lab and Verification Runner backends

- **Catalogs (`catalog/datalab.ts`, `catalog/runners.ts`):** 23 Data Lab actions (3 kept Sandbox preparation/read-only actions, 8 Sandbox/Fake Rails admin API actions, 5 allowlisted CLI seeder/sync actions, 5 scoped Sandbox PostgreSQL resets, 2 Sandbox time-shift helpers) and 9 Verification Runner actions with manifest-matching titles, confirmation phrases, parameters, cleanup notes and step mappings.
- **v3 Data Lab API (`/api/v3/datalab/actions`, `/api/v3/datalab/actions/:id/{preflight,preview,run}`, `/api/v3/datalab/logs`):** every mutation requires a live passing per-session preflight and the exact confirmation phrase; preview returns a dry-run plan (SQL/row counts/allowlisted command/HTTP steps) and is logged with `dry_run=1`; runs are redacted and recorded in `uat_v3_action_logs`. Legacy `/api/datalab/*` three-action endpoints remain green until WP-10.
- **Execution backends:** the 3 kept actions delegate to the existing verifier/preparation code; the 8 Sandbox/Fake Rails actions use the `uat.datalab@pg.dev` admin session; the 5 CLI seeders/sync use an allowlisted server-side spawn of the packaged release `core-rs`/`pgctl` with server-held credentials (never browser secrets, never argv secrets); the 5 scoped resets and 2 time shifts run fixed parameterized SQL inside one transaction against the Sandbox database via `UAT_SANDBOX_DATABASE_URL`, verifying `system_execution_plane.plane = 'SANDBOX'` and using UTC timestamps for naive columns. The sync action reads Live only through the least-privilege `pgw_uat_live_ro` role and writes only safe reference tables into Sandbox via `pgw_uat_lab`.
- **v3 Verification Runner API (`/api/v3/runners`, `/api/v3/runners/:id/{preflight,run}`, `/api/v3/runners/logs`):** executes allowlisted read-only packaged checks: golden 55-file SHA-256 manifest, transcript fixture/committed snapshot parity, companion content snapshot + zero exam-pool leak, release `core-rs routes check` + exported route-policy comparison, release `core-rs schema codegen --check` over the server-held read-only database, and the release-binary live-shadow smoke (scratch DBs/Redis, 32/32 matrix). The three heavier runners (evolution E2E, ledger shard-repair test, controlled mutating `vr-bench-smoke`) are preflight-gated on server-held packaged test binaries/target documents and never report a skipped database test as green.
- **Additive deploy (`pgctl`):** `UAT_SANDBOX_DATABASE_URL`, `UAT_LIVE_READONLY_DATABASE_URL`, `UAT_LIVE_SHADOW_ADMIN_URL` are uploaded as root-owned `0400` LoadCredential files; needed Sandbox core credentials (KMS/Fake Rails/attestation/object storage keys) are linked as root-read LoadCredentials; the UAT bundle also carries read-only golden/transcript/companion/tools-live assets and optional release `core-rs`/`pgctl`/`pg-bench` binaries. Deploy provisions `pgw_uat_lab` (Sandbox-only DML + `BYPASSRLS`, non-inherited owner membership for the sync revision bump), `pgw_uat_live_ro` (SELECT on the 12 sync-safe tables plus `system_execution_plane`), and `pgw_uat_shadow` (CREATEDB + role-admin options for scratch live-shadow migrations). `admin_bootstrap.dev_merchant_unscoped` (`DEV_MERCHANT_UNSCOPED`) records the owner-approved unscoped practice-merchant fallback for custom Sandbox 25.000 LYD links instead of a product scope-semantics change. `core-rs cases backfill` no longer updates append-only `operator_case_events`, and the sandbox sync revision bump works with the non-inherited owner membership grant.
- **Live WP-02 evidence (MoHANED test server):** verified deployment update (state/server backup + restore drills and watch window passed), all Data Lab actions executed with real Sandbox state and cleanup/durability notes recorded in `uat-studio/BUILD_TRACKER.md`; golden/transcript/companion/route/codegen/live-shadow runners executed green (32/32 live-shadow). The three heavier runners (`vr-evolution-e2e`, `vr-ledger-shard-repair`, `vr-bench-smoke`) report honest preflight failure until packaged test binaries and `UAT_BENCH_TARGET_ENV` are supplied. `DEV_MERCHANT_UNSCOPED` is implemented in config/deploy code and will be enabled on the test server for WP-04's custom 25.000 LYD link.

### 8.2 WP-03 Frontend shell, state API and Arabic RTL

- **v3.2 SPA (`web/src/v3/**`, entry `web/src/v3/main.ts`, bundled by `web/build.ts` to `dist/app.js`; `web/src/v3/styles.css` -> `dist/app.css`):** replaces the served Part Wall with six views: Journey Home `/` (run selector/activate/delete, live probes/10-binary health strip, one-screen orientation, 15-chapter progress rail with Resume, Go-Live Gate banner), Story Walkthrough `/chapters/:chapter/:stepId` (collapsible outline, dynamic authored layout with What this is / Why it matters / dual-path setup / Walkthrough / hidden behind-the-scenes / Check Now verifiers / tester confirmations / failure hints / collapsed Engineering Reference / Log Defect / previous-next), Live Coverage Matrix `/coverage` (12 searchable tabs over 713 mapped items), Data Lab `/data-lab` (23 actions with parameters, preflight, dry-run preview, exact confirmation phrase, LIVE fence badge, result output and SQLite audit log), Verification Runners & Go-Live Sign-Off `/signoff` (9 runners with preflight/run/confirmation phrase, side-by-side run comparator, defects log with Copy OpenCode Bug Prompt and Markdown/JSON/CSV exports) and Glossary & Environment `/glossary` (114 searchable terms, 12 recipes, active-run reset and live environment diagnostics). English chrome plus Arabic RTL chrome toggle (`lang=ar`, `dir=rtl`, logical CSS properties); step body remains authored English.
- **State/export API (`server/routes/v3-state.ts`):** `GET /api/v3/state` (active run state + recent action/runner logs), `GET /api/v3/environment` (probe results + safe env flags), `GET/POST /api/v3/runs`, `GET/DELETE /api/v3/runs/:id`, `POST /api/v3/runs/:id/{activate,reset}`, `GET/PUT .../steps/:stepId/status`, `PUT .../steps/:stepId/confirmations/:id`, `POST .../steps/:stepId/checks/:checkId/run` (invokes the read-only verifier engine and records `uat_v3_check_results`), `GET/POST /api/v3/runs/:id/defects`, and `GET /api/v3/signoff/export?format=markdown|json|csv`.
- **Environment diagnostics mTLS vault probe:** the object-storage daemon on `https://127.0.0.1:4095` is mTLS-only and pins each client certificate to one execution plane; a bare HTTPS probe without the Live client leaf fails the TLS handshake (`EPROTO`). `GET /api/v3/environment` now presents the Live vault identity (`obj-live-client-cert`/`obj-live-client-key`) with the internal CA (`tls-ca`) from `$CREDENTIALS_DIRECTORY` to `GET /v1/health`, accepts the probe only on HTTP 200 with `{"ok":true}` and reports `health ok (<mode>)`. `pg-uat-studio.service` loads the two Live credential files root-read from `/etc/pg/credentials/pg-core-back/object-storage-live-client.{crt,key}` beside the existing Sandbox leaf used by the Data Lab CLI runner. All probes run concurrently, so a down service is bounded by one 2.5 s timeout instead of stalling past Bun's idle timeout. `uat-studio/test/v3-environment-mtls.test.ts` starts a real client-certificate-requiring TLS server, proves the Live probe succeeds with the credentials directory populated and fails (`EPROTO`/TLS handshake) without it, and the Glossary table no longer duplicates the HTTP status suffix.
- **Content registry:** `catalog/content/index.ts` is the authored step-content lookup (`STEP_CONTENT`, `getStepContent`); unauthored steps render an honest scheduled-later notice with their mapped covered surface items and are filled in WP-04..WP-09.
- **Verification (WP-03):** `cd uat-studio && bun test` -> 99 pass / 0 fail / 11,474 expect() calls across 12 files; `bunx --bun tsc --noEmit` exit 0; `bun run build` built the v3.2 bundle; `bun web/headless-check.ts` -> 14 checks passed, 0 failed, 0 console errors, 0 page errors, 0 HTTP error responses (6 views, 15 chapters, 12 coverage tabs/231 initial items, 23 Data Lab actions, 9 runners, 114 terms/12 recipes, Arabic RTL toggle).

## 7. Change history

- 2026-11-29: initial Story UAT Studio (Acts 1–16 baseline).
- 2026-12-02: Act 17 / Evolution v2 added; counts corrected to 17 acts / 70 steps / 485 checks / 138 routes / 27 actions / 9 Evolution features; LOCAL/STAGING/RELEASE profiles.
- 2026-12-08: Rewrote all 17 acts for deployed environments with Run Settings interpolation, `beforeYouStart`, `glossary`, `howTo`, copyable `systemd` commands and zero-hardcoding tests.
- 2026-12-17: Updated acts/checks for provider identity/policy, mandatory Fake Rails/Sandbox, testing-server attestation, `seed sandbox-providers`, provider contracts/docs, semantic `pgctl sandbox sync` and Sandbox mirror route validation.
- 2026-12-19: Round 4 remediation content alignment.
- 2026-12-20: Added the Al-Noor provider-integration lab and reordered all 18 acts into one chronological story (18 acts / 80 steps / 550 checks / 145 portal routes / 27 safeguard cards).
- 2026-12-23 (UAT redesign Phase 5 round-2 remediation WP-18..WP-24): added glossary token-boundary protection for emails/URLs/paths/identifiers; owner-approved copy fixes for Data Lab quick flow (required preflight + exact phrase + future-tense `What Run will do:` list), Case B B0 Sandbox navigation, A13 visible Storage mode and Scheduled backups `delta` search, B1/B4 drawer rows, A05/A11 point-in-time counts, wall-metaphor intro and phase explanations; 15 new canonical terms (199 total); UAT SQLite startup migration purges legacy v1 tables and stale test tokens with VACUUM; Phase 5 review findings recorded in `design/uat-redesign/build/reviews/phase5-review.md`. The Admin AML case drawer now renders `Confidential` (`confidential: true/false`), `Trigger reason` and `Reviewer notes` rows; Admin transactions mirror rows show the Sandbox plane; the merchant dashboard shows a scoped-account notice for `403 APP_SCOPE_RESTRICTED`; terminal `SUCCEEDED` finalize clears stale `canonical_error`.
- 2026-12-24 (UAT redesign Phase 6 WP-02): added the v3 Data Lab and Verification Runner backends (23 Data Lab actions, 9 runner gates) with live preflight, dry-run preview, exact-phrase guard, LIVE plane fence, server-held credentials and SQLite audit logs; extended `pgctl` UAT deploy with runner credentials/roles/bundle assets, added `admin_bootstrap.dev_merchant_unscoped` (`DEV_MERCHANT_UNSCOPED`), fixed append-only `operator_case_events` in `core-rs cases backfill` and UTC timestamps in Sandbox time-shift SQL. Verified all actions live on MoHANED with cleanup/durability evidence in `uat-studio/BUILD_TRACKER.md`.
- 2026-12-24 (UAT redesign Phase 6 WP-03): replaced the served L5 frontend with the six-view v3.2 SPA (Journey Home, Story Walkthrough, Coverage Matrix, Data Lab, Runners & Sign-Off, Glossary & Environment), Arabic RTL chrome, run/step/check/confirmation/defect state APIs and Markdown/JSON/CSV sign-off exports; added state API tests and the headless Chromium render gate (14 checks, zero console/page/HTTP errors). L5 modules remain until WP-10.
- 2026-12-24 (UAT Studio v3.2 WP-03 fix): fixed the Live environment diagnostics object-storage probe (`EPROTO: The TLS handshake failed`) by presenting the Live mTLS client certificate/CA from systemd credentials to the daemon's `/v1/health`, validating HTTP 200 + `ok:true`, delivering `obj-live-client-cert`/`obj-live-client-key` to `pg-uat-studio.service` from `pg-core-back`, and adding the real mTLS regression test `v3-environment-mtls.test.ts`.
- 2026-12-23 (UAT redesign, Phase 4 WP-01..WP-15): replaced the 18-act story with **L5 "Grow the Machine — The Part Wall"** — 42 routes/screens (Home, Case A, Case B, 18 areas incl. A13, Data Lab + 3 action pages, states/help/reset/notes), 18 wall actions, 3 Data Lab actions (`prepare-case-a`, `reset-case-a`, `find-case-b`) with live preflight/confirmation/redaction, 40 read-only verifiers (`PASSED`/`FAILED`/`BLOCKED`/`NOT_VERIFIED`), 184 terms, 8 recipes and EN/AR RTL chrome (tutorial body English). Added loopback/host/origin guards, `uat_sid` session cookie + `x-pg-uat-csrf` CSRF, CSP/nosniff/no-store headers, SQLite v2 store (`uat_sessions`, `uat_progress`, `uat_session_state`, `uat_verification_logs`, `uat_action_logs`), four fixed LoadCredential identities, read-only ProductClient, deploy Stage 13d `admin seed-uat`/13e UAT credentials and no-tracks validation, and the `l5-*` test suites. Removed all migration-parity UI/docs/tests/runner and old UAT artefacts (R8).
- 2026-12-24 (UAT Studio v3.2 WP-00..WP-01): committed WP-00 audit/manifest and WP-01 v3 catalog types/path/coverage/terms/recipes plus SQLite v3 tables alongside legacy L5; 90 tests / 11,136 expect() pass, typecheck clean, project-design regenerated.
