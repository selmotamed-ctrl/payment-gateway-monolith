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
