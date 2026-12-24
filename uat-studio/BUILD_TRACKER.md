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
