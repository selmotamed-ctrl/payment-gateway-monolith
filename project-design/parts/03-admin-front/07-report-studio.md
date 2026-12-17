---
id: admin-ui.report-studio
title: Report Catalog, Studio and Chrome
status: implemented
confidence: high
last_verified: 2026-12-17
verified_against: provider-identity-and-plane-policy-2026-12-17
code:
  - admin-front/src/pages/reports/**
  - admin-front/src/lib/reportEngineSdk/**
  - admin-front/src/constants/i18n/reports.ts
  - admin-front/src/router/index.ts
  - admin-front/src/utils/routeAuthorities.ts
  - admin-front/src/layouts/sections.tsx
  - admin-front/src/constants/urlsMap/index.ts
  - admin-front/src/components/reports/**
  - admin-front/src/utils/reports/**
  - backend-rs/bins/admin-edge/src/routes.rs
  - backend-rs/bins/core-rs/src/routes/admin_report_engine.rs
  - backend-rs/bins/core-rs/src/routes/report_host.rs
  - backend-rs/bins/core-rs/src/routes/report_host/assets.rs
  - backend-rs/crates/pg-report-engine/**
design_sources:
  - design/12-reporting/dynamic_ai_transcript_report_engine_sdk_plan.md
  - design/12-reporting/report_engine_remediation_plan.md
tests:
  - admin-front/src/lib/reportEngineSdk/__tests__/**
  - tests/e2e/admin/report-studio-render.spec.ts
  - tests/e2e/admin/report-a4-layout.spec.ts
  - tests/e2e/admin/chrome-layout.spec.ts
  - tests/e2e/admin/chrome-preview.spec.ts
  - tests/unit/report-ui-styles.test.ts
  - backend-rs/crates/pg-report-engine/tests/**
  - backend-rs/bins/core-rs/tests/report_transcripts.rs
gaps:
  - "`SERVER_PDF` is deliberately not configured (`501 SERVER_PDF_NOT_CONFIGURED`); print uses Paged.js in the browser and ECharts SVG."
  - "Chrome list/detail `assetDataUrls` is `{}` in the read slice until the shared object-storage asset read port is wired; execution binds chrome and report assets into data URLs, and the bundle id is returned."
  - The Studio has no drag-and-drop section builder; sections are edited as structured JSON with mock/live preview.
  - The catalog has no archive/restore action for report versions; Chrome headers/footers can be archived.
---

# Report Catalog, Studio and Chrome

## 1. Routes

| Path | Route name | Authority | Purpose |
| :--- | :--- | :--- | :--- |
| `/reports/catalog` | `ReportsCatalog` | `reports.draft`, `report_engine:run`, `report_engine:author`, `report:review`, `report:approve`, `security:write` | Published reports, language prompt, typed inputs, preview and print. |
| `/reports/studio` | `ReportsStudio` | `reports.studio`, `reports.draft`, `report_engine:author`, `report:review`, `report:approve`, `security:write` | AI transcript, spec/assets editor, five verification layers, publish and AML bypass. |
| `/reports/chrome` | `ReportsChrome` | `reports.studio`, `report:approve`, `security:write` | Reusable platform header/footer registry, A4 preview, publish, archive and one default per type. |
| `/reports/needs-migration` | `ReportsNeedsMigration` | reporting/security authorities | Staff and merchant report specs needing migration. |
| `/reports/chrome/needs-migration` | `ReportsChromeNeedsMigration` | chrome migration authorities | Platform chrome needing migration, default revocation and impacted reports. |
| `/reports/merchant-reports` | `ReportsMerchantReports` | `report:review`, `report:approve`, `security:read`, `security:write` | Merchant-authored registry, execution history and Studio suspend/resume. |

The routes are registered in `admin-front/src/router/index.ts`, projected from `report_engine:author`/`report_engine:run`, and shown in the Reporting section of the shell. The Rust admin edge mounts the matching `/internal/admin/report-engine/*` routes with the same OR-semantics authorities.

## 2. Catalog

- Loads the authority-filtered published catalog from the edge with server-side page, page size, search and sort through `PgApiTable`.
- Keeps the audience tabs server-filtered (`ALL`, `BACKOFFICE_INTERNAL`, `MERCHANT_FACING`).
- Prompts for a locale when the report supports more than one (`ReportLanguagePromptDialog`).
- Renders the typed input form (`ReportInputForm`) with entity autocomplete and date-range validation; the drawer groups inputs into Report scope, Reporting period, Filters and options, and Output options, with one field per row and a label/description for every field.
- Executes the report, renders KPI/table/chart/vector sections, shows the verification hash and the resolved header/footer, and exposes CSV/XLSX exports with a `dataset` column that cover every dataset.
- Prints through the isolated Paged.js surface. Report switches that use assets resolve their bundle into data URLs at execution time.
- Chrome selectors are hidden when the report sets `allow_runtime_chrome_selection=false`.

## 3. Studio

- Downloads the report authoring transcript from the API.
- Accepts a `ReportDescriptorSpec` JSON and an optional `.zip` asset bundle; the bundle is validated (entry count, flat unique names, traversal/symlink rejection, compression ratio, MIME magic, SVG sanitization) and staged in the shared encrypted vault with a `REPORT_ASSET_ENTRY` lock.
- Runs the five verification layers and renders every diagnostic with a human-readable title, path, code, severity and `aiFixHint` through `ReportDiagnosticsPanel`; API failures also show extracted diagnostics and a friendly message.
- Shows the AI repair prompt for a rejected spec, saves a draft and publishes a verified version.
- Shows the inferred roles/authorities and, for a Security Admin, the override form with a mandatory justification.
- Reports the domain filter using catalog domains (`LEDGER`, `PAYMENTS`, …), can download the Chrome transcript, clear an override and request a confidential AML bypass. An MLRO or Security Admin sees the pending bypass list and can approve/reject it; maker and checker must differ.
- Renders a read-only draft preview through `POST /report-engine/specs/preview` (sample inputs, no persistence). **Mock** is the default and reads no stored data; **Live sample** runs the real read-only query line, applies the access policy inferred from the models and writes `REPORT_SPEC_PREVIEW_EXECUTED`. The preview obeys the route authority and is shown in the same sandboxed Paged.js surface as the Catalog.
- Loads version history for a saved report code and can archive a version.

### 3.1 Authoring page composition

Step 1 stacks the full-width Domains autocomplete above its two transcript download buttons. Step 2 keeps the two `PgFileUpload` dropzones, the `JsonSpecEditor` and the Verify/Save/Publish actions in the card body. The Chrome upload card has the same anatomy (spec JSON, optional logo/seal bundle, editor and Verify & Save).

Both cards pass `headerActions` through a **static** slot object whose value is a function:
`v-slots={{ headerActions: () => (condition ? <X/> : null) }}`. A conditional slot object (`v-slots={condition ? {...} : undefined}`) compiles in Vapor without the `default` slot and renders an empty card. Governance rule UI-20 rejects the broken form, and `tests/e2e/admin/report-studio-render.spec.ts` asserts both upload bodies render.

## 4. Chrome registry

The Chrome page lists header/footer specs with server-side pagination, search and sort through `PgApiTable`, shows type/status/supported locales and the single global default per type, and archives a header/footer instead of hard-deleting it. It creates a new version from an edited spec and sets the global default through the publish checklist.

Save/publish failures map duplicate, reference and storage/database errors to explicit API codes, render `ReportDiagnosticsPanel` when the server returns diagnostics, and invalid JSON/schema input returns 400 rather than 500. The default seed creates `cbl-institutional-header-v1` and `cbl-institutional-footer-v1`.

The A4 preview composes the selected chrome with the global counterpart on a real A4 page with sample body content: header slot top 2 mm/22 mm, footer bottom 4 mm/16 mm, realistic report title/subtitle, period, currency, actor and generated-at values. The renderer fills the chrome slot with the template root, supports the structured `accent_band` (multi-color hard-stop gradient) and suppresses the legacy single-color border when a band is present. The transcript documents the band, `defaultCurrency`, locale-formatted period/generated timestamps and the slot-fill rule.

Chrome list/detail responses currently return `assetDataUrls: {}` and the bundle id; the A4 preview degrades to the spec without inlined assets until the shared asset read port is wired. Execution resolves chrome assets into data URLs, so a printed report does render them.

## 5. Client rendering SDK

`admin-front/src/lib/reportEngineSdk/**` is independent of the pages:

- `render/reportHtmlRenderer.ts` renders KPI, table, chart, vector, HTML and image sections and binds chrome variables.
- `print/ClientVectorPdfExporter.ts` builds the `@page` CSS Paged.js document with running header/footer, repeated table headers and vector charts.
- `components/ReportVectorDrawRenderer.tsx` mirrors nodes for RTL; `components/ReportChartRenderer.ts` renders ECharts SVG.
- `sanitizer/ClientDomSanitizer.ts` strips active content before preview/print.
- `utils/inputDefaults.ts` and `utils/localeMeta.ts` resolve presets and language options.

The merchant portal carries a mirror of the SDK, checked by `tests/unit/report-engine-sdk-mirror.test.ts`.

### 5.1 Preview and print

The sandboxed Paged.js preview follows the active light/dark theme without re-paginating: the generated document carries `data-report-preview-theme` on `<html>` and a theme watcher updates it. The canvas is `#F1F5F9` light / `#18181C` dark; paper pages stay white for print accuracy with a theme-specific border/shadow, a 24 px page gap, 32 px vertical padding and centering. The iframe background matches `--pg-bg-surface-subtle`. Paged.js unwraps author `@media print` rules during pagination, so the bridge injects a print-only reset; the printed document is white and borderless.

Print layout hardening: KPI grids max 3 columns with bottom-anchored, length-aware values; chart rows centered with wrapping HTML legends and pie labels suppressed; compact table typography and chips; repeated headers across Paged.js fragments; mixed page orientation through page-level named pages and post-Paged.js `@page` rules; and padded/wrapped vector node text. `tests/e2e/admin/report-a4-layout.spec.ts` measures the A4 sheet, header, KPI limits, chart centering, orphan titles, vertical overflow and orientation in EN/AR and portrait/landscape.

When a running header and/or footer is rendered, `buildPagedMediaHtmlDocument` adds a 4 mm comfort pad to the page content by increasing the top/bottom `@page` margins (top for a header, bottom for a footer). A first page that hides the chrome through `show_on_first_page=false` restores the original margin with `@page :first`; no chrome keeps the spec's exact margins.

## 6. Versioning and migration rules

The engine has an explicit contract-version boundary (core part §18). This page must keep these rules:

1. **Version axes.** `REPORT_ENGINE_VERSION` gates runtime compatibility; `REPORT_SPEC_VERSION` changes only when a stored report schema becomes incompatible; `REPORT_TRANSCRIPT_VERSION` identifies the AI authoring contract; `REPORT_CHROME_SPEC_VERSION`/`REPORT_CHROME_TRANSCRIPT_VERSION` are the chrome counterparts. `report.version` is the per-document version, not a contract version.
2. **Compatibility states.** `COMPATIBLE`, `NEEDS_MIGRATION` (engine/spec mismatch or missing metadata) and `INVALID` (current versions but malformed JSON/schema) are derived at read time and never stored as a lifecycle status. Incompatible rows are excluded from catalogs and cannot run; direct calls return `409 REPORT_NEEDS_MIGRATION`, `422 REPORT_SPEC_INVALID` or the chrome equivalent.
3. **Migration pages.** `/reports/needs-migration` and `/reports/chrome/needs-migration` list affected rows, the stored vs current versions, default revocation and impacted reports, and offer copy/download prompt and Studio prefill. Chrome migration is admin-only for platform chrome. No automatic migration exists: the migrated JSON is verified and saved as a new version in the Studio.
4. **Never overwrite a released transcript snapshot.** A change to the engine/spec/transcript contract regenerates or adds snapshots under a new version label, updates `report-spec-generator` manifests/migration prompts and the eval corpus, and records the transcript version/hash.
5. **Default lifecycle.** Archiving a default or detecting an incompatible default clears the flag transactionally (`defaultRevokedAt`/`defaultRevokedReason`). A merchant default is resolved before the platform default for merchant-owned reports; platform templates always use platform chrome; a revoked merchant default falls back to platform chrome, and no compatible platform default blocks the report. Migrating a previously-default chrome with "Make default" restores it.
6. **Audit and verification.** The saved engine/spec/transcript versions are stamped on report and chrome rows, execution audits record the engine/spec versions, and the verification hash is shown in the Catalog.

## 7. Object storage

Report Studio asset bundles and generated outputs are stored in the shared encrypted vault (`REPORT_STUDIO_ASSETS`/`REGULATORY_REPORTS`), locked by `REPORT_ASSET_ENTRY`/`REG_REPORT_OUTPUT`; the portal never receives asset bytes from local disk. Pre-v36 local-directory bundles are unreadable; a bundle larger than the namespace cap answers `413 REPORT_ASSET_ZIP_TOO_LARGE` before staging. See `parts/01-core-back/13-object-storage.md`.

Merchant report bundle assets and downloads use HMAC-signed, plane-aware URLs (`/api/v1/merchant/reports/assets/download`, `/bundles/:bundleId/assets/:assetKey/signed-url` and the external equivalents); the signed route is unauthenticated by design but rate-limited per address. See `04-merchant-front/02-reports.md`.

## 8. Layout and actions

All pages use `PgPage`/`PgPageHeader` and the shared card/table system, so they inherit the desktop/mobile padding and 18 px section rhythm. Catalog and Studio tables use the shared table surface; Catalog row actions use `PgTableRowActions` (Run primary; Copy code/Download spec/Open Studio overflow).

Actions: Catalog Refresh/Open Studio/Headers & Footers, row copy/download/open, Reset inputs, Clear selection, Regenerate; Studio Open Catalog/Headers, Refresh pending, Format/Copy/Download/Clear editor, verification badge and disabled Save/Publish until verification passes; Chrome Refresh/Open Catalog/Studio, Format/Copy/Download/Clear editor, publish/make-default switches, empty/loading states and per-row Edit/Copy code/Download spec/Preview/default actions. The preview toolbar uses theme tokens, wraps on small screens and uses a responsive height.

## 9. Tests

`admin-front/src/lib/reportEngineSdk/__tests__/**` covers value formatting, preset defaults, Arabic KPI/table/vector rendering, RTL mirroring, chrome binding, the paged-media document, language options and the sanitizer. The Rust `pg-report-engine` tests and `backend-rs/bins/core-rs/tests/report_transcripts.rs` cover the compiler, transforms, verifier layers, signed assets and the frozen transcripts. Playwright covers the authoring render, the A4 layout and the chrome layout/preview.

## 10. Change history

- 2026-12-02 — Current: Rust engine/edge paths, six routes, mock/live preview, vault-backed assets, HMAC merchant asset URLs, explicit version/migration rules, `SERVER_PDF` and chrome asset read-slice residuals.
- 2026-11-16 — Page-content print padding and chrome layout gates.
- 2026-11-11 — Compatibility versioning and migration pages.
- 2026-11-09 — Initial report engine and Studio.
