# Adversarial review — round 2

- **Date:** 2026-12-22
- **Reviewer:** fresh `explore` subagent (session `ses_d62418b3affeMH607PuMRhhl50`) with only the repository and `design/16-uat-redesign/1214/`, after round-1 fixes.
- **Scope:** remaining blockers/contradictions between `plan.md`, `screens/**`, `action-registry.md`, `work-packages/**`, `gates/**` and the Rust/portal code.

## Findings and resolutions

| # | Finding | Resolution in the planner tree |
| :--- | :--- | :--- |
| 1 | S-22/plan/WP-10/coverage claimed `rewrap`/`av-scan` return 500 unavailable, but `routes/admin_extras/writes.rs` implements `run_rewrap_batch`/`run_av_scan_batch` returning real `{rewrappedCount}`/`{scannedCount}` with `STORAGE_MAINTENANCE_RUN` audit rows. | S-22 copy, P-22 proof contract, WP-10 gate/do-not-touch, `plan.md`, CAP-039, `audit.md`, `questions.md` U-009 and summary now teach/require real counts and audit rows for all six maintenance jobs. |
| 2 | S-13/P-13/fx-pricing used nonexistent `name`/`code` columns on `velocity_rules`/`commission_profiles`; UI Code/Name fields are required by admin-edge schema but dropped by the mapper. | Defined the deterministic **fixture velocity rule signature** and **S-13 commission signature** in `screens/README.md` §4; fixtures/proofs identify rows by attributes + creation audit rows + `since`; station copy keeps the UI-required Code/Name inputs and tells the tester to confirm rows by visible attributes (no stored name/code). |
| 3 | WP-03 admin route count said 451 while WP-05/gate-07 require 456. | WP-03 updated to 456 (450 table + 5 multipart uploads + exchange route). |
| 4 | S-11 named a non-existent **Auto-post settlement** switch; actual label is **Automatic**. | Station copy changed to **Automatic**. |
| 5 | S-24 named **Mark read** on a section check and **My certificates**; actual Guide control is per-article **Mark as read** and Academy card is **Certificates**. | S-24 copy changed to **Mark as read** on the article, **Certificates** → **View certificate**, and the certificate ID/public link shown on the page. |
| 6 | S-02 named **Sign out**; admin menu item is **Logout**. | S-02 copy/prose changed to **Logout**. |
| 7 | S-23 used unsupported `?source=PLATFORM_MONITOR` filter and passed a source id param to zero-param `fx-monitor-resolve`. | S-23 now opens `/operator-cases`, filters **Case type** `STATEMENT_MISSING`, runs `fx-monitor-resolve` with default inputs; fold endpoint uses `?caseType=STATEMENT_MISSING`; WP-10 text aligned. |
| 8 | S-22 tab/button/status labels were inaccurate (`Health`, `Not held`, request-lift labels). | S-22 copy now uses **Cluster & daemon health**, row **Legal hold** / detail **Place legal hold**, detail drawer **Request legal hold lift**, and `Legal hold` shows `No` after lift. |
| 9 | S-07 fold used impossible version states `PENDING_REVIEW → APPROVED/ACTIVE`; real enum is `DRAFT, SANDBOX_VERIFIED, PENDING_APPROVAL, LIVE, SUPERSEDED, ROLLED_BACK`. | S-07 fold now states `DRAFT → SANDBOX_VERIFIED → PENDING_APPROVAL → LIVE` with approval row `PENDING_REVIEW → APPROVED → EXECUTED`. |
| 10 | Gate-04 could pass with zero `passed` stations, skipped S-09 checks if Prepare disabled, swallowed its wait timeout, and skipped global checks on filtered runs. | Gate-04 now requires every checked station proof state `passed` with non-empty evidence (walk before running), Prepare present and enabled on fixture stations, S-09 prepare fails closed (no disabled/timeout bypass, requires non-passed after Prepare), and runs coverage/Test Bench/settings/AR shell checks even with route/station filters (reset-progress remains the final step of the full run). |
| 11 | Gate-07 required `DATABASE_URL` but did not set `REQUIRE_DB_TESTS=1`/`SCHEMA_GATE_DB_TESTS=1`, allowing DB-backed Rust tests to skip. | Gate-07 now exports `REQUIRE_DB_TESTS=1`, `SCHEMA_GATE_DB_TESTS=1`, `EXECUTION_PLANE=LIVE` before cargo tests; gates/IMPLEMENT/README updated. Also fixed a real gate-07 bug: the project-design filter did not drop benign `project-design: generated files are up to date`/`passed` lines, which would have failed every implementation run; it now filters only the allowed helium-unmapped lines plus those benign success lines. |
| 12 | `screens/README.md` §3 DOM hook said Test Bench rows carry `data-action-id="<legacyId>"` while fixture rows/gates require all 52 action ids; WP-06 allowed `stations/index.ts` while gate-01 requires `stations.ts`. | README hook changed to `<action id>` for all 52 including `fx-*`; WP-06 now requires `uat-studio/catalog/stations.ts` exactly. |

## Gate hardening applied in round 2 (beyond finding fixes)

- **gate-03:** added exact `/api/test-bench/actions` uniqueness/registry comparison (labels, descriptions, scope, plane, risk, confirmPhrase, fixture flag, defaultParams, timeoutMs, stationId, strict paramsSchema property names/additionalProperties:false); log secret scan now rejects actual secret patterns/keys (`postgresql://`, `frs_`/`frk_`, `oneTimeSecrets`, `testApiKey:`/`=`) while allowing the documented phrase `testApiKey issued once (not logged)`.
- **gate-04:** added per-row Test Bench technology check for exact registry labels and exactly one Preview/Run control.
- **gate-05:** added per-row author/implementer consistency, cold-reader directory + station-id filename binding for answers/attestation/screenshots, PNG IHDR minimum 300×300 dimension check, and ISO `reviewedAt` parsing.
- **gate-07:** fixed project-design output filtering (above) and DB-test env export.

## Residual risks after round 2

1. No third fresh adversarial round was run before handoff (user requested rapid completion); the round-2 fixes were applied directly and syntax/baseline re-verified. The independent reviewer in `REVIEW.md` must still verify claims against the live test server.
2. Environment/product preconditions remain as recorded in `questions.md` (test-server prerequisites U-001..U-007, external certification U-008, taught limitations U-009, reuse list U-010, project-design mapping U-011).
3. Single-tester test-server UAT remains an explicit scope limit (`screens/README.md` §4).
