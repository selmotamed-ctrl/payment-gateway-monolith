---
id: admin-ui.tables
title: Tables Filters and Exports
status: partial
confidence: high
last_verified: 2026-12-28
verified_against: admin-detail-pages-remediation-2026-12-28
code:
  - packages/ui/src/data/table/**
  - packages/ui/src/data/PgSummaryExportCard.tsx
  - packages/ui/src/data/PgFormChecklist.tsx
  - admin-front/src/tables/**
  - admin-front/src/tables/registry/**
  - admin-front/src/utils/xlsx/**
  - admin-front/src/constants/env/index.ts
  - admin-front/src/constants/urlsMap/index.ts
  - admin-front/src/pages/**
design_sources:
  - design/90-archive/superseded-ui/portal_ui_abstraction_and_modern_fintech_redesign.md
  - design/06-ui/portal_ui_abstraction_and_modern_fintech_redesign_2.md
  - design/06-ui/portal_ui_implementation_plan.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - packages/ui/test/table.test.tsx
  - tests/e2e/admin/sandbox-merchants.spec.ts
  - packages/ui/test/governanceAudit.test.ts
  - packages/ui/test/table-page-swap.test.tsx
  - tests/e2e/admin/table-and-padding-geometry.spec.ts
  - tests/e2e/admin/table-row-context-menu.spec.ts
  - tests/e2e/admin/ui-polish.spec.ts
  - tests/e2e/admin/jobs-outbox.spec.ts
  - tests/unit/report-ui-styles.test.ts
  - tests/unit/system-finalization.test.ts
gaps:
  - DataTable "server" mode fetches the first 200 rows (page=1, pageSize=200) and paginates locally; it is not true server-side pagination for larger sets.
  - ApiTable and DataTable XLSX export only the currently rendered page, not the full filtered result set.
  - ApiTable does not persist search/filter/sort across navigation; only DataTable server mode persists session state.
  - Filter state is split between page-owned values and registry definitions, so custom filter surfaces can drift.
---

# Tables Filters and Exports

## 1. Purpose and scope

The table primitives (`PgTable`, `PgApiTable`, `PgTableFilters`, `PgTableRowActions`, `PgTableHeader`, `PgTableFooter`, filter types, status tone and table CSS) live in `packages/ui/src/data/table/**` and are shared by every portal. This part owns the admin layer built on them: `DataTable`, `tableRegistry`, `referenceOptions`, the XLSX pipeline, summary-export cards and the runtime checklist flags.

It does not own column business meaning or the backend list endpoints. Merchant and Fake Rails reuse the shared primitives on their own pages; checkout uses only a minimal subset.

## 2. Design intent

1. **Compact single-line rows.** 48 px rows with 16 px cell padding and truncation; no wrapped action stacks.
2. **No semantic row paint.** Status is a `PgStatusBadge` pill or dot, never a full-row tint.
3. **One action hierarchy.** One primary action plus an overflow menu, with the same menu on right-click and `Shift+F10`.
4. **Collapsible filters.** A padded surface under the toolbar with an active-filter count and removable chips.
5. **Stable chrome.** Toolbar, filters, table card and footer share the layout tokens; the table card is flat.
6. **Predictable exports.** Every spreadsheet export uses the shared XLSX pipeline with translated headers, a styled frozen header row and stable widths.
7. **Human checklist before risky exports.** Summary/export cards can require checklist items; a deploy flag can hide the checklist without changing behavior.
8. **Actions are always reachable.** The action column is sticky to the inline end; the visible overflow trigger is the touch/accessible baseline.

## 3. As-built architecture

### 3.1 Components

| Component | File | Responsibility |
| :--- | :--- | :--- |
| `PgApiTable` (`ApiTable` alias) | `packages/ui/src/data/table/PgApiTable.tsx` | Page-driven server fetch with parent data/total extractors, optional filters, refresh and page-only XLSX export. |
| `DataTable` | `admin-front/src/tables/DataTable.tsx` | Local data or "server" mode from a `server` prop or `tableRegistry[route.name]`; persists state; paginates the fetched page locally. |
| `PgTable` (`Table` alias) | `packages/ui/src/data/table/Table.tsx` | Renders rows, selection, column filters, tone and cell content. |
| `PgTableFilters` | `packages/ui/src/data/table/TableFilters.tsx` | Filter controls by type, active chips, mobile/desktop surface and toolbar toggle injection. |
| `PgTableRowActions` | `packages/ui/src/data/table/TableRowActions.tsx` | One primary action plus overflow; row context menu (`contextmenu`, `Shift+F10`), one-open-menu coordinator, focus return. |
| `PgTableHeader`/`PgTableFooter` | `packages/ui/src/data/table/HeaderFooter.tsx` | Toolbar, search, refresh, filter trigger, record count, XLSX button and pagination. |
| `tableRegistry` | `admin-front/src/tables/tableRegistry.ts` | Route name → URL, list key, filters, default sort, optional storage key, params and row mapper; spreads `registry/{commerce,ledgerOps,forms}.ts`. |
| `filters` | `packages/ui/src/data/table/filters.ts` | Filter union, active detection, query mapping and server config types. |
| `referenceOptions` | `admin-front/src/tables/referenceOptions.ts` | Cached `/options/:kind` loaders for merchant/rail/gateway/user/wallet filters. |
| `statusTone` | `packages/ui/src/data/table/statusTone.ts` | Status-to-tone mapping. |

### 3.2 Row context menu and sticky action column

- The action cell (`.pg-col-actions`) is `position: sticky; inset-inline-end: 0` with an opaque surface, a header above the body cells and the hover surface on `tr:hover`. `PgTable` does not hide overflow on the table itself, so the sticky cell resolves against the real scroll container.
- `PgTableRowActions` finds its row on mount, marks it, and binds `contextmenu` and `keydown`. The first action cell in a row owns the binding; `MiniTable` rows using the component are covered.
- Right-click opens the shared menu at the pointer through a hidden fixed activator; the panel is adopted into a body-level `.pg-floating-layer` so a sticky cell's stacking context cannot trap it. It flips at viewport edges and works in RTL.
- Native context menus are preserved on links, inputs, text areas, selects, contenteditable, `@pg/ui` field/checkbox/switch/choice controls and `[data-no-row-context-menu]`. Right-clicking a button (including row actions) opens the row menu.
- The panel lists the primary action first, then a divider and visible overflow items; `hidden`, `disabled` and `dividerBefore` behave as in the overflow menu. Opening via keyboard focuses the first item; capture-phase `Escape` closes even when another overlay owns the global-top flag and returns focus.
- A module-level coordinator keeps one row menu open across the table.

### 3.3 Filter types

| Type | UI | Query behavior |
| :--- | :--- | :--- |
| `text` | Text input | `[query ?? key]=value` |
| `data-autocomplete` | Local options, optional multi-select | Comma-joined values under `query ?? key` |
| `api-autocomplete` | Debounced loader, optional multi-select | Comma-joined values under `query ?? key` |
| `boolean` | True/false options | String `true`/`false` |
| `number-range` | Min/max | `<key>Min`/`<key>Max` unless `queryMin`/`queryMax` override |
| `date` | Date range | `from`/`to` unless `queryFrom`/`queryTo` override |

`filterToQuery` ignores inactive values. `activeFilterCount` powers the toolbar badge. Arrays are active only when non-empty; nested objects only when a value is set. Narrow columns show one full chip plus `+N`.

### 3.4 Registry coverage (19 configurations)

| Registry key | List key | Notes |
| :--- | :--- | :--- |
| `Gateways` | `gateways` | Status, kind, dates, provider source/environment/family/provenance; provider identity column + EN/AR filters. |
| `AuditLogs` | `auditLogs` | Actor, action, entity, date. |
| `Users` | `users` | Role, status, search. |
| `Rails` | `rails` | Gateway, collection mode, status. |
| `GatewayRoutes` | `routes` | Gateway, rail, credential policy, health, status, minimum amount, provider source/environment (the legacy gateway `environment` filter is retired; execution plane comes from the row). |
| `Merchants` | `merchants` | Widest filter set (status, risk, KYB, dates, text). |
| `JoinRequests` | `joinRequests` | Status, channel, SLA, dates. |
| `KybReview` | `kybDocuments` | Document type/status/AV/subject, expiry. |
| `Approvals` | `approvals` | State, domain, subject type incl. `BACKUP_POLICY`, `STORAGE_LEGAL_HOLD`, `GL_SHARD_REPAIR`, maker, dates. |
| `AmlCases` | `cases` | Status, priority, type, dates. |
| `AmlScreenings` | `screenings` | Outcome, source, dates. |
| `AmlRules` | `rules` | Type, status, version. |
| `AmlReports` | `reports` | Type (incl. `INCIDENT`), status, period. |
| `Adjustments` | `adjustments` | Status, type, currency, dates. |
| `CashOuts` | `cashouts` | Status, wallet, currency, dates. |
| `Disputes` | `disputes` | Status, source, reason, evidence state, `attemptId` (`Attempt ID`, placeholder `Attempt UUID`), `merchantId`. |
| `OperatorCases` | `cases` | Status, priority, type, assignee, SLA, dates. |
| `GatewayInquiries` | `schedules` | Gateway, route, state, next run. |
| `Reconciliation` | `sources` | Storage key `pg.admin.reconciliation.sources`. |
| `ApplicationPaymentLinks` | `paymentLinks` | Dedicated list with exact payment reference or partial key lookup, wallet scope, state, merchant, application, amount, currency and date. |
| `InboundWebhooks` | `inboundEvents` | Independent event list with the existing provider diagnostic filters. |
| `Transactions` | `transactions` | Status, rail, gateway, merchant, application, provider source/environment, currency, amount, date (shared `ledgerOps` filter list). |
| `CredentialSets` | `credentialSets` | Gateway code, environment, owner, provider source/environment, status, created date (registry and `ledgerOps.credentialSetFilters` share the extended list). |

Attempts, transactions, route-health, credential-set and token tables also expose provider source/environment fields and filters; the global transaction search can deep-link into the provider-aware Transactions and Disputes filters. The attempt page deep-links `/disputes?attemptId=…&merchantId=…`; the page starts on All, keeps that scope across Open/Resolved/All, and clears the route scope when filters are cleared.

### 3.4a Detail-page table contract (2026-12-28)

Detail pages and the Cash-Outs, Adjustments and Disputes lists use the modern self-contained `PgApiTable` contract (`endpoint` or `fetcher` + `params`, `defaultSort`, `defaultPageSize`, `pageSizeOptions`, `rowKey`, `exportFilename`, `emptyTitle`/`emptyDescription`) with URL-synchronized `page`, `pageSize`, `search`, `sortKey`, `sortDirection` and filter params. It aborts stale requests, keeps rows visible during refetch with a 3px progress bar, shows skeletons only on first load, exposes real loading/empty/error/retry/refresh states, and supports `searchable={false}` for endpoints without server search (application audit logs, inbound webhook lists). Related-record tables on detail pages pass fixed scope params (`applicationId`, `linkId`, `walletId`, `sourceAttemptId`, `attemptId`, `caseRef`, `search`) and hide scope filters that are already fixed. Filtered totals come from the server (`total`) and are shown in the filter/table toolbar. XLSX exports use the shared `useTableXlsx`/`xlsxUIPipeline` pipeline; audited list exports keep the server export endpoint with checklists.

### 3.5 Session persistence and server mode

Only `DataTable` server mode persists state: `pg.table.<route.name>` (or `server.storageKey`), storing search, filter values, sort key and direction in `sessionStorage`. Restoration is best-effort; storage errors are swallowed. `ApiTable` and local `DataTable` mode do not persist.

Server-mode flow:

1. Restore state.
2. Call the URL with `page=1`, `pageSize=200`, optional `search`, `sortKey`, `sortDirection`, `buildFilterQuery(...)` and configured params.
3. Unwrap `payload.data ?? payload`, then read `payload[listKey] ?? payload.rows ?? payload.items ?? []`.
4. Read `payload.total`, apply the optional mapper and paginate the fetched rows locally.
5. Debounce fetches by 300 ms after search/filter/sort changes.

`ApiTable` delegates paging to the parent's `onRefresh` and uses the parent's extractors; it may filter the fetched page locally unless `localSearch={false}`.

When a refresh returns new row objects with the same IDs, `PgTable` rebinds the affected cells and row actions to the new objects. Stable IDs still identify rows for selection. Unchanged row objects and the table toolbar remain mounted. This applies to both `PgApiTable` fetch modes and to parent-supplied data. The Sandbox Merchants browser test exercises the table and page refresh controls with an active search and ID filter.

### 3.6 XLSX pipeline

`admin-front/src/utils/xlsx/templateDownload.ts` is the shared engine: `exceljs` for styled workbooks and `xlsx` (SheetJS 0.20.3 from `cdn.sheetjs.com`) for reading/uploads and CSV conversion. `xlsxUIPipeline` exposes `downloadXlsxFromHeadersAndData`, `downloadXlsxFromCsvText`, `downloadXlsxFromCsvLines` and `uploadXlsxFromHeadersAndData` (header mapping, validation and valid/invalid rows).

Table exports use `useTableXlsx`: headers with a `value` accessor are translated and exported, headers without one are skipped, values come from the accessor or an empty string, the title is the translated table title normalized to `.xlsx`, and the export covers the rendered page only.

Summary exports run through `PgSummaryExportCard` on about 20 pages (adjustments, AML cases/reports/rules/screenings, approvals, audit logs, cash outs, disputes, gateways, join requests, KYB, merchants, operator cases, rails, reconciliation, routes, checkout help, platform settings, users, transactions, journal entries, gateway inquiries, incidents, academy team) plus direct `downloadXlsxFromCsvLines` calls on academy, dashboard and finance pages. Server endpoints return summary JSON or metric rows; the client converts them to the same workbook.

### 3.7 Checklists

`PgSummaryExportCard` renders a title, optional export button, optional `PgFormChecklist`, a `PgMetricStrip` and a default slot. The export button is usually disabled until the checklist is complete; audited endpoints also receive the checked keys as a comma-separated `checklist` query and filter/record them server-side.

`admin-front/src/constants/env/index.ts` resolves visibility:

- `areChecklistsVisible()`: `window.__PG_RUNTIME_CONFIG__.showChecklists` (boolean) → legacy `showSnapshotExportChecklist` → `VITE_SHOW_CHECKLISTS` → legacy alias → `true`.
- `areHelpPanelsVisible()`: `showHelpPanels` → `VITE_SHOW_HELP_PANELS` → `true`.

When checklists are hidden, pages treat completeness as true and send no keys; the underlying action/export path is unchanged. Visibility is never authorization.

### 3.8 Currency and format-aware tables

Disputes/adjustments/cash-outs summaries and finance profitability/liquidity accept `?currency=`. Reconciliation uploads send `currency` and `autoPost` and show the statement currency. Statement sources now carry a format (`CSV`, MT940, camt.053) and metadata; the page previews `:61:` MT940 lines and ISO 20022 `camt.053` `<Ntry>` records before upload. These are page-level features, not table filters.

## 4. Contracts and invariants

1. **Money is never formatted with floating point.** Money cells use `PgMoneyText` or decimal-backed utilities.
2. **Server responses are envelope-shaped.** The shared code unwraps `data` then the configured list key; pages keep the list key current.
3. **Filters map to explicit query names.** Custom names are declared in the filter definition, never hard-coded in pages.
4. **Header exports use rendered column accessors.** A column without `value` is not exported.
5. **All spreadsheet exports use the shared XLSX pipeline.**
6. **Export checklists are advisory UI gates.** The backend may audit the submitted keys.
7. **Action columns use `PgTableRowActions`.** The compliance test fails stacked action buttons.
8. **Full-row semantic tints are not allowed.**

## 5. Surface

| Surface | Location |
| :--- | :--- |
| Shared table primitives | `packages/ui/src/data/table/**` |
| App table registry and `DataTable` | `admin-front/src/tables/**` |
| Filter types and query mapping | `packages/ui/src/data/table/filters.ts` |
| XLSX engine | `admin-front/src/utils/xlsx/**` |
| Summary export card / checklist | `packages/ui/src/data/{PgSummaryExportCard,PgFormChecklist}.tsx` |
| Visibility flags | `admin-front/src/constants/env/index.ts` |
| URL map | `admin-front/src/constants/urlsMap/index.ts` |

Common export endpoints are `*/export` and `*/summary/export` in `urlsMap` (users, merchants, approvals, operator cases, settings, transactions, journal entries, gateway inquiries, incidents). The Academy team export is server-side (`/academy/team/export`); the in-table CSV remains client-side and formula-injection guarded.

## 6. Operational usage

- **Add a server table:** add a `tableRegistry` entry keyed by route name; use `DataTable` for registry-driven server mode or `ApiTable` for parent-driven fetch.
- **Add a filter:** prefer a registry definition; use `query`/`queryFrom`/`queryTo` when the API name differs.
- **Add a row action:** one primary action plus `PgTableRowActions`; never stacked buttons.
- **Add a summary export:** `PgSummaryExportCard` + `PgFormChecklist`, routed through `xlsxUIPipeline`.
- **Change checklist visibility:** set `ADMIN_SHOW_CHECKLISTS`/`ADMIN_SHOW_HELP_PANELS`; do not remove the controls.
- **Debug a missing export:** confirm the header has `value`, rows exist and the title is non-empty.

## 7. Status and deviations

Implemented: shared table family, 19 registry configurations, row context menu and sticky actions, six filter types, server-mode persistence, styled XLSX/CSV export and upload, summary cards, audited checklist keys and runtime flags.

Partial: DataTable server mode is limited to the first 200 rows; table XLSX exports the current page; only DataTable persists state; custom filter surfaces can duplicate registry definitions; no generic column visibility or saved views.

Known risks: large result sets page only within the first 200 rows in DataTable mode; users may expect a full-result export; ApiTable and DataTable behave differently; older design prose implies fully server-side pagination and replica reads that are not implemented here.

## 8. Verification and tests

- `packages/ui/test/governanceAudit.test.ts` checks row-action discipline, no rainbow tints, no gradients and the unified table components.
- `packages/ui/test/table-page-swap.test.tsx` pins stable row keys across pagination.
- `tests/e2e/admin/table-and-padding-geometry.spec.ts` checks compact rows, action discipline, filter padding and expanded filters.
- `tests/e2e/admin/table-row-context-menu.spec.ts` checks right-click, sticky geometry, one menu at a time, keyboard, native exclusions, RTL and phone viewport.
- `tests/e2e/admin/{ui-polish,jobs-outbox}.spec.ts` cover the flat chrome, checklist geometry, expanded filter toolbar and the `MonitorTable` prop contract.
- `tests/unit/{report-ui-styles,system-finalization}.test.ts` pin styling and contract strings.

The geometry Playwright suites require the preview stack; the package/unit checks do not.

## 9. Source references

### Design

- `design/06-ui/portal_ui_abstraction_and_modern_fintech_redesign_2.md` — table, filter and export intent.
- `design/06-ui/portal_ui_implementation_plan.md` — as-built table and CSV-to-XLSX rollout.

### Code

- `packages/ui/src/data/table/**`, `packages/ui/src/data/{PgSummaryExportCard,PgFormChecklist}.tsx`
- `admin-front/src/tables/{DataTable.tsx,tableRegistry.ts,referenceOptions.ts,registry/**}`
- `admin-front/src/utils/xlsx/**`
- `admin-front/src/constants/env/index.ts`, `admin-front/src/constants/urlsMap/index.ts`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-12-02 — Current document: shared package paths, 19 registries, row menu/sticky actions, checklist flags, currency/format notes and the F1–F3 fixes.
- 2026-11-27 — Flat table chrome, checklist geometry and filter stability fixes.
- 2026-11-07 — Row context menu and sticky action column.
- 2026-11-03 — Initial canonical table/export part.

- 2026-12-17: Provider identity columns and filters added to gateways, routes, credential sets, transactions, attempts and route-health table registries; Arabic filter/column labels added; filter toolbar collapses by default and expands on the Filters trigger; option titles are localized; credential-set filter list consolidated in `ledgerOps.credentialSetFilters`; legacy route `environment` filter removed in favour of explicit provider classification.

## 2026-12-28 — Detail-page tables

- Added `PgApiTable` `searchable?: boolean` (documented in `packages/ui/CATALOG.md`) and migrated `AccountLinesTable`, `GlAccountPanel` shards, all Application/Payment link/Attempt/Wallet/Journal related tables and the Cash-Outs/Adjustments/Disputes queues to the URL-synced modern contract.
- Removed the inspect/process/evidence drawers from Cash-Outs, Adjustments and Disputes lists; row actions now navigate to standalone detail pages.
- Related-record tables use server-scoped params and never slice/filter client-side. Application audit logs and inbound webhook tables disable search when the endpoint has no search contract.
