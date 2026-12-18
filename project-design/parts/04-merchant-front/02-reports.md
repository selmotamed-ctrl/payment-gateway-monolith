---
id: merchant-ui.reports
title: Merchant Reports
status: implemented
confidence: high
last_verified: 2026-12-17
verified_against: provider-identity-and-plane-policy-2026-12-17
code:
  - merchant-front/src/pages/reports/index.tsx
  - merchant-front/src/pages/reports/studio/index.tsx
  - merchant-front/src/pages/reports/chrome/index.tsx
  - merchant-front/src/pages/reports/chrome/needs-migration/index.tsx
  - merchant-front/src/pages/reports/needs-migration/index.tsx
  - merchant-front/src/lib/reportEngineSdk/**
  - merchant-front/src/router/index.ts
  - merchant-front/src/layouts/sections.tsx
  - merchant-front/src/constants/urlsMap/index.ts
  - merchant-front/src/constants/reportCatalogue.ts
  - backend-rs/bins/merchant-edge/src/**
  - backend-rs/bins/core-rs/src/routes/merchant/report_engine.rs
  - backend-rs/crates/pg-report-engine/**
design_sources:
  - design/12-reporting/dynamic_ai_transcript_report_engine_sdk_plan.md
  - design/12-reporting/report_engine_remediation_plan.md
tests:
  - backend-rs/bins/merchant-edge/tests/**
  - backend-rs/crates/pg-report-engine/tests/**
  - backend-rs/bins/core-rs/tests/report_transcripts.rs
  - tests/unit/report-engine-sdk-mirror.test.ts
  - tests/unit/system-finalization.test.ts
gaps:
  - A report scope violation only returns 403 MERCHANT_SCOPE_VIOLATION; the MERCHANT_REPORT_SCOPE_VIOLATION audit row and the P1 MANUAL_REVIEW case are not emitted (audit 2026-12-03).
  - Merchant reports have no delivery scheduling or emailing; exports are XLSX and browser print.
  - Merchant chrome migration prompts are generated in the merchant host; platform chrome lists remain hidden.
  - Per-merchant concurrency is enforced in-process per core node; a multi-node deployment needs a shared semaphore for a strict global cap.
  - Signed asset URLs are temporary; a link shared outside the portal expires.
---

# Merchant Reports

## 1. Routes and authorities

- `/portal/reports` (`MerchantReports`) lists platform templates plus the merchant's own published reports. Needs `reports.run` (merchant `report_engine:run`).
- `/portal/reports/studio` (`MerchantReportsStudio`) is the authoring line. Needs `reports.studio` (merchant `report_engine:author`, held by a `MERCHANT_ADMIN` with `merchant:write`).
- `/portal/reports/chrome` (`MerchantReportsChrome`) owns merchant branding: company header/footer list, AI transcript, JSON editor, logo `.zip`, preview, publish, archive and default. Needs `reports.studio`.
- `/portal/reports/chrome/needs-migration` and `/portal/reports/needs-migration` list the merchant's incompatible chrome/specs and migration prompts.

Merchant authoring is separate from staff tables (`report_definition_specs`, `report_assets`, `report_execution_audit` are never read or written by merchant routes). Merchant chrome lives in `merchant_report_chrome_specs`.

## 2. Runner behavior

The runner uses the shared `PgApiTable`, opens the run form in a `SlideOverDrawer`, hides the merchant-scope input, renders report-defined labels from the spec dictionary, validates inputs client-side, and shows the sandboxed Paged.js preview with XLSX export and print. Errors use the shared friendly mapping and toasts. The run form uses the admin filter-style form: sectioned, one field per row, labels/descriptions on every field, and a dedicated output-language section when multiple locales exist; Reset and Generate live in the drawer footer.

The runner also exposes **signed asset links**: when an execution returns a report bundle with assets, `GET /api/v1/merchant/reports/bundles/:bundleId/assets/:assetKey/signed-url` returns a short-lived `downloadUrl`/`signedPath`. The client rewrites a Live signed path to the Sandbox mirror path when running inside the mirror.

## 3. Merchant Studio

The Studio downloads the merchant-only AI transcript (merchant-safe catalog, no staff authority/override sections), accepts a JSON spec and an optional `.zip` (≤ 2 MB), runs the five verification layers plus merchant-tier limits, and supports save-as-verified, publish, archive, version history and a usage meter (codes, runs today, DB time, hourly verify/execute counts, suspension). Platform templates can be cloned into the merchant registry from the runner; templates that use assets must be re-authored with the merchant's own bundle.

The Studio reads `merchant_reports.policy`: `enabled` is the platform switch (also staff-suspendable per merchant) and `assetsEnabled` shows or hides the `.zip` input. When assets are disabled, `required_assets` must be empty and no archive can be uploaded; the transcript prints the current asset policy. A draft preview offers **Mock** (default, no database read) and **Live sample** (merchant-scoped, application-scope aware).

## 4. Server enforcement

The merchant host is built from an explicit allow-list of directly merchant-scoped models (`merchants`, `applications`, `wallets`, `payment_attempts`, `cashout_requests`, `rm_merchant_daily_stats`) and explicit column allow-lists. Ledger, credentials, audit, AML, users, webhooks, payment links, POS terminals, disputes and outbox tables are absent from the catalog, not merely blocked.

Every execution:

- resolves the merchant only from the authenticated principal;
- injects `<alias>.merchant_id = $merchant` as a top-level AND on the base model and every joined alias (spec-supplied merchant predicates are never trusted);
- verifies the compiled alias set and selects a hidden `__scope_merchant_id` column, asserting every returned row before stripping it; a mismatch aborts the run with `403 MERCHANT_SCOPE_VIOLATION` (`core-rs/src/routes/report_host.rs`). The designed audit row (`MERCHANT_REPORT_SCOPE_VIOLATION`) and P1 `MANUAL_REVIEW` case are **not emitted yet** — the case mapping exists (`pg-workers/src/cases.rs`, `REPORT_SCOPE_VIOLATION`) but nothing raises the `merchant_report_scope` subject (see gaps);
- enforces ≤ 6 datasets, ≤ 2 joins, ≤ 20 selects, ≤ 2 window fields, ≤ 24 sections, ≤ 10,000 rows, a bounded date range ≤ 92 days, spec ≤ 256 KB, zip ≤ 2 MB, 5 s statement timeout, a lower EXPLAIN cost cap and no large-table sequential scans;
- checks the platform policy, merchant Studio suspension, hourly verify (30)/execute (60) limits, the daily DB-time budget (10 minutes), code/version quotas (50 codes, 20 versions each), one running execution per merchant and a global merchant semaphore, and a 60 s result cache keyed by merchant + application scope + spec + inputs + chrome fingerprint.

## 5. Staff oversight

`admin-front` `/reports/merchant-reports` lists merchant-authored reports per merchant with execution history and a `SUSPEND`/`RESUME` Studio action (`security:write`, audited). The merchant registry, usage rows and execution audit are separate tables (introduced at schema version 33; current schema 53).

## 6. Merchant branding chrome and migration

Merchants own a separate chrome registry. The branding page exposes only the merchant's own chrome: AI transcript, JSON, optional logo bundle, A4 preview, verify/save/publish, archive and one default header/footer per merchant. Platform chrome lists and specs are never returned to merchant clients.

Merchant-owned reports using `GLOBAL_DEFAULT` resolve the merchant default first and the platform global default second; platform-provided templates continue to use platform chrome. If a merchant default is archived or becomes incompatible, the engine clears it and records the revocation. Own reports then fall back to platform chrome; if the platform default is also missing the report is blocked. The migration page explains the fallback, offers copy/download prompts and opens the branding editor with the raw JSON prefilled.

## 7. Shared print and preview behavior

The merchant SDK mirror receives the same client renderer and print stylesheet as the admin portal: theme-aware Paged.js preview (`#F1F5F9`/`#18181C` canvases, white paper, 24 px gaps), A4 containment, max 3 KPI columns, centered chart rows, repeated table headers, true landscape pages, the 4 mm page-content comfort pad when chrome is rendered, full chrome slot filling, `accent_band`, `defaultCurrency` and locale-formatted chrome variables. Execution resolves report and chrome assets into data URLs, so printed reports render their logos.

## 8. Object storage

Merchant report bundles and generated outputs are stored in the shared encrypted vault (`REPORT_STUDIO_ASSETS`/`REGULATORY_REPORTS`), locked by `REPORT_ASSET_ENTRY`/`REG_REPORT_OUTPUT`; the portal never receives asset bytes from local disk. A bundle over the namespace cap answers `413 REPORT_ASSET_ZIP_TOO_LARGE` before staging. The full engine is `parts/01-core-back/13-object-storage.md`.

## 9. Status and deviations

Implemented: six routes, runner with signed assets, merchant Studio with mock/live preview, platform policy (enabled/assetsEnabled), tiers and quotas, staff oversight, merchant chrome with default/fallback/revocation, migration pages, shared print/preview, vault-backed assets.

Partial: no scheduling/email delivery; migration prompts are merchant-host generated; per-node concurrency only; signed URLs expire.

## 10. Change history

- 2026-12-02 — Historical: Rust paths, signed asset links, schema 48, mock/live preview, merchant chrome lifecycle.
- 2026-11-16 — Shared preview canvas and print rules.
- 2026-11-11 — Merchant chrome branding and migration.
- 2026-11-09 — Merchant report runner.
