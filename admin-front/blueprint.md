<!-- GENERATED FILE. Edit project-design/parts/** instead. Do not hand-edit this file. -->

# admin-front blueprint

Generated from: `admin-ui.system`, `admin-ui.routes`, `admin-ui.tables`, `admin-ui.guide`, `admin-ui.help`, `admin-ui.operations`.

## Admin UI System

> Status: `implemented` · Last verified: 2026-12-28

## 1. Purpose and scope

This part owns the design system and shell used by all four web portals: the shared `@pg/ui` package (tokens, Vue 3.6 Vapor primitives, table family, provider), the admin 248/56 shell and split-screen authentication layout, theme handling, and the governance audit that keeps pages on the system.

It does not own page business logic, route authority decisions, table data contracts or learning content. Those are `01-route-and-page-catalog.md`, `02-tables-filters-exports.md` and `03-guide-and-academy.md`. The merchant and checkout parts describe their own composition rules.

| Workspace | Adoption |
| :--- | :--- |
| `admin-front` | Reference implementation: full primitive set, 248/56 shell, table surface, guide/academy surfaces, governance gate. |
| `merchant-front` | Same package and shell geometry with merchant navigation, onboarding, developer and sandbox pages. |
| `checkout-front` | Same package and tokens; a focused single-column payer layout, no admin shell. |
| `fake-rails-front` | Same package and tokens; its own portal/hosted layouts. |

## 2. Architecture

### 2.1 One package

`packages/ui` (`@pg/ui`) is a 100% Vue 3.6 Vapor TSX package. It is consumed through the `@pg/ui` Vite alias and matching `tsconfig` paths in all four portals, so every portal compiles the same source with `vueJsx({ vapor: true })`; there is no duplicate build artifact and no compatibility shim.

`PgProvider` supplies `PgUiConfig` (API client, error extractor, XLSX exporter, confirm dialog, router resolve/navigate, clipboard, admin contextual-help button) and mounts the single `PgToaster`. The XLSX exporter dynamically imports `@/utils/xlsx` inside `exportXlsx`, so `exceljs`/`xlsx`/`file-saver` stay out of the initial portal chunk and load only on an export click (2026-12-14; the same fix is in merchant-front). It wraps vael-ui's `ConfigProvider` only for the checkbox/switch/radio/file controls that remain vael-based; page code never imports vael-ui.

### 2.2 Tokens and layout policy

- `tokens/fintech-2026.css` carries the restored pre-2026-12-12 slate/zinc palette: neutral canvas/surface (`#f8fafc`/`#ffffff` and `#09090b`/`#121215`), obsidian focus ring, 40 px controls, 2026 radii, status tokens, dark theme, and the `--ui-*` bridge. The dark-first periwinkle palette in the D-21 comfort brief remains a design proposal, not the runtime palette.
- `tokens/layout-policy.css` carries page padding (32/36 px desktop, 16/16 px mobile), a 1480 px max width, 24 px section rhythm, 24 px card body, 18/24 header, 14/24 footer, comfortable 56 px table rows/44 px header and the explicit 48 px/40 px compact override. The page header has no bottom divider; page and section gaps carry the rhythm.
- `tokens/components.css` renders the primitives and the inherited layout classes.
- The four apps import `@pg/ui/tokens/index.css` once in `main.ts`. There is no per-portal token stylesheet, no runtime `<style>` injection and no second palette.

### 2.3 Primitives

`packages/ui/src/index.ts` is the barrel; `packages/ui/CATALOG.md` documents props and usage. The families are:

| Family | Components |
| :--- | :--- |
| Layout and page | `PgProvider`, `PgApp`, `PgPage` (`ScreenContainer`), `PgSection`, `PgCard`, `PgPageHeader`, `PgRow`/`PgCol`, `PgStack`, utilities (`d-flex`, `ga-*`, `mt/mb/pa/px/py`, `text-caption`). |
| Actions and status | `PgButton` (primary/danger filled; tonal/outlined quiet), `PgIcon`, `PgMenu`, `PgTooltip`, `PgStatusBadge`, `PgAlert`, `PgToast`/`showToast`, `PgEmptyState`, `PgStateView`, `PgSpinner`, `PgSegmentedTabs`, `PgThemeMenu`, `PgThemeLanguageControls`. |
| Inputs | `PgTextField`, `PgTextarea`, `PgSearchInput`, `PgAutocomplete`, `PgApiAutocomplete`, `PgDateInput`, `PgDateRangeInput`, `PgCheckbox`, `PgChoice`, `PgSwitch`, `PgRadioGroup`, `PgFileUpload`, `PgOtpInput`, `PgCodeEditor`, `PgField`, `PgFieldsSection`. |
| Overlays | Required `PgAutocomplete` fields in `PgFormModal` validate selected values independently of search text. `PgDialog` (strict header/body/footer, `bare` mode), `PgDrawer`, `PgFormModal`, `PgConfirmDialog`, `PgDetailsDialog`, `PgCommandPalette`. |
| Data and display | `PgTable`, `PgApiTable`, `PgTableFilters`, `PgTableRowActions`, `PgTableHeader`, `PgTableFooter`, `PgMetricStrip`, `PgMoneyText`, `PgMonoRef`, `PgDescriptionList`, `PgFormChecklist`, `PgSummaryExportCard`, `PgExpansionPanel`, JSON diff/viewer set, `EChart`. |
| Provider identity | `PgProviderBadge`, `PgProviderSummaryCard`, `PgExecutionPlaneBanner`, backed by `packages/ui/src/lib/providerIdentity.ts` (provider source/environment/plane normalisation, EN/AR glossary, `providerClassOptions`, tones, display names). Unknown/unclassified values render explicitly; nothing is inferred from names/URLs/legacy env. |

All primitives are keyboard reachable, RTL-ready (logical properties, directional icons), dark/light themed and token-driven. `PgDateInput`/`PgDateRangeInput` gain a mobile bottom sheet (`sheet="auto"`, 44 px day cells, scrim, body scroll lock, swipe-to-dismiss, Start/End retargeting) below the `PG_SHEET_MEDIA_QUERY` breakpoint; desktop rendering is unchanged.

### 2.4 Icons and charts

`scripts/generate-ui-icons.ts` scans the package and all four portals for `mdi-*` names and writes one `actions/icons.generated.ts`. `PgIcon` renders inline SVG, supports directional mirroring in RTL and no MDI webfont is loaded. The current registry is **302 icons**. Charts share one ECharts wrapper (`EChart`) mounted from a Vapor DOM ref with `ResizeObserver` and `dispose`; the heavy chunk stays lazy.

### 2.5 Shell

`admin-front/src/layouts/default.tsx`:

- 248 px `PgDrawer` navigation, permanent on desktop and temporary below the compact breakpoint; 56 px app bar.
- Brand lockup: 28 px mark, one-line 13.5 px wordmark with ellipsis, and a meta row carrying the "Admin Back Office" subtitle plus a small `LAN` badge. The badge sits on the meta row so the title never competes for width; the merchant portal mirrors the lockup with `LIVE`/`SANDBOX`.
- Skip link, focused page `<h1>`, route progress bar, breadcrumbs, ledger invariant pill, theme menu (System/Light/Dark), language controls, account menu and operator card with maker/checker dots.
- Search shortcuts: `Ctrl/Cmd+K` always opens the global "Search everything" palette (which also indexes guide entries); `Ctrl/Cmd+Shift+K` opens the guide-only palette on every route. `?` opens contextual help when focus is not in a field; `Escape` closes the topmost overlay.
- `layouts/sections.tsx` owns the visible sections (Overview, Reporting, Onboarding, Governance, Operations, Finance, Gateways, Sandbox & Fake Rails, Sandbox Live Mirror, Learning) and both `routesAuthorities` and `routesRoles`; a section whose every route is hidden is not rendered.
- The shell is the only scroll region: `.pg-app` clips the viewport and `.pg-main` is the scroll container, so the sticky drawer/app bar cannot be scrolled away by absolutely positioned visually-hidden text.

### 2.6 Authentication layout

`admin-front/src/layouts/auth.tsx` is a split-screen institutional surface: brand, security posture copy, three posture badges (mTLS, AES-256-GCM vault, four-eyes), a live status line and the form panel slot. It carries the three-mode theme menu. Authentication, MFA and session authority are enforced by the Rust edges/core, never by the layout.

### 2.7 Theme

Theme mode is `system | light | dark`. `utils/theme` resolves the persisted mode (default `system`) against `prefers-color-scheme`; the theme state applies it, listens for OS changes in System mode and syncs across tabs. `initialTheme()` is used for the provider default and `initTheme()` runs before mount, so login, landing and payer pages follow the OS theme on first paint. `PgThemeMenu` is the explicit three-option control; the old light/dark cycle remains only as a compatibility alias.

### 2.8 Vapor render rules

The rc evaluates a component render function once. Two runtime rules follow and are enforced:

- A page or component with a reactive early return (loading → loaded) must opt into the shared `dc` helper's `rerender: true`, which evaluates the render inside its own `renderEffect` while the owning instance is active. Without it, branch children mount detached from the provider tree and lose `provide`/`inject` (the merchant-detail tables once rendered "Could not load data" without sending a request). `safeguards: admin-front/src/pages/__tests__/vapor-render-reactivity.test.ts` parses every page and fails a snapshot read without `rerender: true`.
- Dynamic branches use the runtime `createIf` (not a computed snapshot) so loading/error/content switches mount children in the owning component. Overlays (`PgDialog`, `PgDrawer`, `PgCommandPalette`, `PgStateView`) follow the same rule.

A conditional Vapor slot object (`v-slots={condition ? {…} : undefined}`) compiles without a `default` slot and renders an empty card. Slots are written as a static object whose value is a function; governance rule **UI-20** rejects the broken form.

## 3. Governance gate

`scripts/ui-full-sweep-audit.ts` runs the pure rules in `packages/ui/src/testing/governanceAudit.ts` over the package and the four portals:

| Rule | Rejects |
| :--- | :--- |
| UI-01..UI-04 | Raw `<select>`, date input, checkbox, `input`/`textarea` in feature pages. |
| UI-05 | VuetifyShim/vael-ui/vuetify imports in app code. |
| UI-06..UI-07 | Hard-coded page hex and ad-hoc container padding on layout containers. |
| UI-08..UI-09 | Hand-styled `role="alert"` and transparent text. |
| UI-10..UI-11 | Duplicated primitive directories and legacy stylesheets. |
| UI-12..UI-19 | Stray `PageHeader` parentheses, VDOM Teleport in the package, undefined `.pg-*` classes, duplicated chart directories, raw controls in route pages, legacy `VAlert`, ad-hoc `pa-4`/`pa-6` and missing generated icons. |
| UI-20 | Broken conditional Vapor slot objects. |

Current result (2026-12-17 verification): **0 violations across 4 frontends + `@pg/ui` (467 sources, 302 icons)**; `bun run ui:icons:check` reports the 302-icon registry current. `bun run ui:audit`, `bun run ui:test`, `bun run ui:typecheck` and `bun run ui:icons:check` are the frontend gates; the policy is repeated in the root `AGENTS.md`.

### 2.9 Provider identity and execution plane

`pg-provider-policy` defines the four concepts (deployment environment, PG execution plane, provider source, provider environment). The UI renders explicit `PgProviderBadge`/`PgProviderSummaryCard` groups and `PgExecutionPlaneBanner`; the Sandbox/merchant banners now use the shared `PgExecutionPlaneBanner` with router-driven exit. Provider class options are plane-aware (`SANDBOX`: emulated + official sandbox; `LIVE`: official live; attested testing server additionally emulated, and official sandbox with policy). The provider glossary keys have Arabic catalogue entries in admin, merchant and checkout portals (`tests/unit/sandbox-provider-ui.test.ts`). `admin-front/src/state/providerPolicy` reads the server policy context (`GET /internal/admin/provider-policy`) for policy-aware wizard/importer state; the classification selector is explicit, immutable on edit and filters incompatible plane classes before submit. `TableFilters` translates option titles through the active i18n catalogue so Arabic filter options render translated rather than raw keys.

### 2.10a Detail-page primitives (2026-12-28)

`PgApiTable` accepts `searchable={false}` to hide the search control for non-search endpoints. `PageHeader` exposes a `meta` slot rendered in the header identity row for mono references, environment/plane badges and timestamps. `@pg/ui` `GlAccountPanel` is a native shared component composed from `SurfaceCard`, `MetricStrip`, `DescriptionList`, `PgApiTable` and `PgStack`; `AccountLinesTable` keeps the modern fetcher contract. Detail pages use `PageHeader` + `MetricStrip` + `SegmentedTabs` + `SurfaceCard`/`DescriptionList` + `PgApiTable`, with modals owned by `FormModal`/`FormChecklist`. `packages/ui/CATALOG.md` documents the new props.

### 2.10 Admin portal audit remediation (2026-12-17)

- Gateway create/wizard: explicit provider classification (source/environment/family), plane-filtered legal classes, immutable class on edit, lossless per-environment auth/crypto/flow/channel/step params/outputs/transforms/assert saves, real credential-check phase wiring (not an offline false-positive), phase-aware dry-run/simulator, and provider fields/filters on gateways, credential sets, routes and attempts.
- AI importer: requires/derives explicit classification, filters incompatible plane rows, maps policy/plane rejections to stable 400 messages, and surfaces validation/transcript traces.
- Credentials/attempts/routes: provider badges and source/environment filters, credential verify/rotate flows using the real provider verification path, route provider fields and classifications; Sandbox pages and mirror aliases gated by `sandbox.read`/`sandbox.write`/`sandbox.secrets` and `sandbox.globalReset` projections.
- Sandbox Studio links/copy fixed to `/portal/sandbox`/`/sandbox` path handling; the shell's mirror section hides entries the user cannot open (`canOpenRoute` with all/any authority checks); provider-identity tests and updated i18n catalogues pass (`admin-front` 71 Vitest + 3 content + build; root tests 678-680 including `sandbox-provider-ui`).
- Residuals: header/network live provider certification is BLOCKED_EXTERNAL; table filters client-side; browser-storage session default; no automated live-stack Fake Rails portal journey; edge limiters fall back locally when Redis is unavailable.

## 4. Contracts and invariants

1. **One source of truth.** Reusable primitives, layout containers, form controls, tables and overlays live only in `packages/ui`; a portal never copies a primitive or a token file.
2. **No raw controls.** Pages use `PgAutocomplete`, `PgDateInput`, `PgCheckbox`, `PgTextField`, `PgSearchInput`, `PgTextarea`, `PgAlert`, `PgDialog`, `PgMetricStrip` and `showToast`.
3. **No ad-hoc container padding.** `PgPage`, `PgCard`, `PgDialog`, `PgDrawer` and `PgSection` are styled by props and `--pg-space-*`; table cells and compact chips keep their own metric.
4. **Overlays own their positioning.** Do not wrap an autocomplete, date picker, menu, tooltip, dialog, drawer or command palette in a clipped container or re-implement its panel.
5. **One focus treatment.** Inputs share a 2 px monochrome outline (dark ink in light, light ink in dark); buttons are filled only for primary/danger, quiet utilities are outlined.
6. **Shell geometry is 248/56.** The drawer is 248 px wide, the app bar 56 px high, and the page main is the only scroll region.
7. **`PageHeader` on standard route pages.** Public/auth/not-found pages and `components/` subfolders are excluded.
8. **Action columns use `PgTableRowActions`.** One primary action plus overflow; no stacked buttons; right-click/`Shift+F10` opens the same menu.
9. **Checklist and help flags are runtime-config controlled.** `areChecklistsVisible()` and `areHelpPanelsVisible()` read `window.__PG_RUNTIME_CONFIG__` first, then the Vite values, defaulting to true.
10. **English and Arabic catalogues stay in sync.** Arabic is RTL; directional icons flip; authored English inside Arabic prose is bidi-isolated.
11. **No global scale transform.** The old `#app { transform: scale() }` must not be reintroduced.
12. **Governance gate stays green.** New components are added to `packages/ui`, exported from the barrel, unit-tested, documented in `CATALOG.md` and pass `ui:audit` before use.
13. **One stylesheet owner per component class.** `parts/*.css` own their component classes; `components.css` must not re-declare them. A legacy `.pg-json-diff__row { display: grid }` survived there and overrode the diff table rows, wrapping every value one character per line in Audit Log, Approvals, KYB, merchant, operator-case, pricing, platform-settings and user detail. The diff now declares an explicit `<colgroup>` (22 px bar / 30% field / flexible value columns / 44 px copy), `table-layout: fixed` and `display: table-row`, guarded by `packages/ui/test/json.test.tsx`.

## 5. Surface

| Surface | Location |
| :--- | :--- |
| Package and provider | `packages/ui/src/**` (`PgProvider`, `index.ts`) |
| Tokens | `packages/ui/src/tokens/{index.css,parts/**}` |
| Icons | `packages/ui/src/actions/icons.generated.ts`, `scripts/generate-ui-icons.ts` |
| Governance rules | `packages/ui/src/testing/governanceAudit.ts`, `scripts/ui-full-sweep-audit.ts` |
| Admin shell | `admin-front/src/layouts/{default,auth,sections}.tsx` |
| Merchant shell | `merchant-front/src/layouts/default.tsx` |
| Payer layout | `checkout-front/src/layouts/checkout.tsx` |
| Fake Rails layouts | `fake-rails-front/src/layouts/{portal,hosted}.tsx` |
| Host config | `*/src/uiConfig.tsx` |
| Deploy flags | `ADMIN_SHOW_CHECKLISTS`, `ADMIN_SHOW_HELP_PANELS`, `sandboxEnabled` (admin `runtime-config.js`) |

### Runtime feature flags and session bootstrap

`admin-front/index.html` loads `/runtime-config.js` before the module bundle. The deploy writes
`window.__PG_RUNTIME_CONFIG__` from `PgctlConfig`; the portal reads it through
`admin-front/src/constants/env/index.ts` (`areChecklistsVisible`, `areHelpPanelsVisible`,
`isSandboxEnabled`). `sandboxEnabled` is **fail-closed**: a deployment without the parallel
Sandbox core hides the Sandbox menu/sections and refuses direct `/sandbox/*` navigation rather
than issuing requests that can only answer `503 SANDBOX_NODE_UNAVAILABLE`. The same guard is
enforced defensively in `admin-front/src/api/sandbox.ts`.

The router validates the stored session once per token with `/v1/admin/auth/me` before mounting a
protected route (`validateLiveSession` in `state/user`, async `beforeEach`). A token left in the
browser by a previous deployment therefore produces one login redirect, not a burst of 401s from
every page component; the Axios 401 interceptor remains as the fallback and is idempotent.

## 6. Operational usage

- **Add a page:** compose `PgPage`, `PgPageHeader`, `PgCard`/`PgSection` and the primitives; add the route, navigation entry and authority entry separately.
- **Add a status:** use `PgStatusBadge`; keep tone mapping central.
- **Render money:** `PgMoneyText` or a decimal-backed formatter; never floating point.
- **Add an overlay:** `PgDialog`/`PgDrawer`/`PgFormModal`, so focus, stacking and padding stay consistent.
- **Add a table:** `PgApiTable`/`PgTable` with `PgTableFilters` and `PgTableRowActions`; see `02-tables-filters-exports.md`.
- **Change the theme:** edit package tokens and the theme service together; no page-local palettes.
- **Learning surfaces:** the Guide (`styles/guide.css`) and Academy (`styles/academy/*.css`) are built from the primitives; a feature area may add its own stylesheet imported from `main.ts`, but must not inject runtime style blocks, add a second palette or cap the page width (reading text may keep a 75 ch measure).
- **Deploy-time visibility:** set `ADMIN_SHOW_CHECKLISTS` and `ADMIN_SHOW_HELP_PANELS`; the deploy writes `runtime-config.js` and no SPA rebuild is required.

## 7. Status and deviations

Implemented: the shared package, provider, tokens, primitive families, icon registry, ECharts wrapper, four shells, three-mode theme, mobile date sheets, table family, governance gate and runtime visibility flags. The admin runtime also gates the Sandbox plane from `sandboxEnabled` and validates the stored Live session before the first protected render. All four portals type-check, build and pass `ui:audit`.

Deviations and residuals:

- **Teleport (GAP-084).** Vue `Teleport` does not mount inside the `dc` Vapor render path on this rc, so floating panels are `position: fixed` with viewport flip/clamping. They are not clipped by `overflow: hidden` because no ancestor establishes a containing block.
- **Feature composites (GAP-085).** `DataTable`, `DataPage`, `InputFields`, `FiltersContainer`, `AuthoritiesPicker`, `ApiImage`, `CordsInputMap` and `Printables` remain per-portal data-connected feature code; they are not duplicated primitives.
- **Workspace (GAP-086).** The package is consumed by alias so the four independent lockfiles and installs are untouched; single-source is guaranteed by the alias, the barrel and the gate, not by a root install.
- **No visual regression suite.** Token changes are covered by unit/CSS-contract tests and Playwright geometry checks, not screenshot diffing.
- **Provider/policy and i18n gates.** The 2026-12-17 campaign added provider identity/policy components, explicit classification flows and `TableFilters` option translation; Arabic/English catalogue parity is checked by `tests/unit/i18n-catalogue.test.ts` and the frontend security tests. No live external provider journey is recorded.

## 8. Verification and tests

```bash
bun run ui:audit
bun run ui:icons:check
bun run ui:typecheck
bun run ui:test
cd admin-front && bun run type-check && bun run build
cd merchant-front && bun run type-check && bun run build
cd checkout-front && bun run type-check && bun run build
cd fake-rails-front && bun run type-check && bun run build
```

Package tests plus campaign frontend verification (2026-12-17): `ui:audit` 0 (467 sources/302 icons), `ui:icons:check`, `ui:typecheck`, `ui:test` 459; admin-front type-check, 71 Vitest + build; merchant-front type-check, 23 content tests + build; checkout-front type-check/build; fake-rails-front type-check/26 unit tests/build; root Vitest 681 (targeted Playwright 34 pass incl. admin create/tokens/settings 14, transactions 1, checkout pay 6, merchant inspect+shell 12). Full fresh-DB workspace and automated live-stack browser journeys were not run.

## 9. Source references

### Design

- `design/06-ui/fintech_2026_vapor_ui_architecture_and_remediation_plan.md` — architecture and remediation plan implemented by §2.
- `design/06-ui/pg_ui_complete_component_blueprint_and_revision_plan.md` — component catalogue and revision prompts.
- `design/06-ui/portal_ui_abstraction_and_modern_fintech_redesign_2.md` and `design/06-ui/portal_ui_implementation_plan.md` — earlier token/shell/table intent retained as reference.

### Code

- `packages/ui/src/**`, `packages/ui/CATALOG.md`
- `scripts/{ui-full-sweep-audit,generate-ui-icons,migrate-to-pg-ui}.ts`
- `admin-front/src/{main.ts,App.tsx,uiConfig.tsx,layouts/**,utils/**,state/**}`
- `merchant-front/src/{main.ts,App.tsx,uiConfig.tsx,layouts/**}`
- `checkout-front/src/{main.ts,App.tsx,uiConfig.tsx,layouts/**}`
- `fake-rails-front/src/{main.ts,App.tsx,uiConfig.tsx,layouts/**}`

### Generated appendices

- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-12-10 — Documented `PgAuthorityMatrix` and `PgAuthorityDiff` in `packages/ui/CATALOG.md`, added anti-escalation lock guards on group selection/restore in `PgAuthorityMatrix`, added `packages/ui/test/authority.test.tsx`, and regenerated `icons.generated.ts` (301 icons, 0 audit violations).
- 2026-12-08 — Runtime Sandbox visibility and session bootstrap: `sandboxEnabled` from `runtime-config.js` gates the Sandbox menu/routes (`isSandboxEnabled`, fail-closed), a direct `/sandbox/*` load on a deployment without the Sandbox core redirects to the dashboard, `validateLiveSession` probes `/auth/me` once per stored token before a protected route mounts, and the 401 interceptor expires the session once instead of per request.
- 2026-12-05 — Removed the legacy grid block for `.pg-json-diff__*` from `components.css` that collapsed every audit/approval diff value to one character per line; the diff table now has explicit `<colgroup>` geometry and a regression guard.
- 2026-12-02 — Historical snapshot. All four portals are on `@pg/ui`; the Vuetify and vael-ui shim eras (per-portal primitive copies, `fintech-minimal.css`, `VuetifyShim.tsx`) are deleted and recorded only in `TRACKER.md` history. Gate: 449 sources, 294 icons, 0 violations.
- 2026-11-28 — Mobile bottom-sheet date pickers.
- 2026-11-27 — `@pg/ui` implementation, interaction audits, `dc` re-render and one-shot render fixes, drawer brand lockup, sidebar scroll/focus, row menus, checklists, KPI strip and dashboard cards.
- 2026-12-09 — side inspectors: 1000 px approvals drawer, 860-900 px record drawers, 16 px/20 px header and 20 px body padding, 14 px section gap, one content card per row; the approvals drawer adds the decision brief, current-to-proposed table and collapsed technical payload.
- 2026-11-26 — vael-ui Vapor intermediate migration (superseded 2026-11-27).
- 2026-11-09 — System/light/dark theme modes across the four portals.
- 2026-12-17 (audit remediation) — Provider identity/policy wiring in admin (policy state, explicit immutable classification, plane-filtered legal classes, real credential verification, lossless wizard saves, filters/fixes), shared `@pg/ui` `TableFilters` option-title translation; EN/AR catalogues, provider identity and sandbox UI tests updated. Residuals: no live official-provider browser E2E; admin/merchant portal sessions remain browser-storage JWTs with opt-in cookie mode checking the static `x-pg-csrf: 1` marker; edge limiters remain per-process; Fake Rails portal session pruning/row-level merchant filtering remain open.

## 2026-12-27 Payment link options

PgTextField supports the native `type="datetime-local"` picker. For dependent PgApiAutocomplete fields, change `sourceKey` with the parent selection to cancel pending searches and clear cached options. Reset the bound selection in the parent.

## 2026-12-27 Checkout locale preservation

PgProvider supports preserveOnLocaleChange for consumers with reactive labels and stateful payment interactions. Admin and merchant retain the default remount. Checkout theme aliases are scoped under .pg-checkout.

Checkout-only tokens include the branded summary gradient, text colors, soft canvas lighting, elevation and control radii. They are scoped under .pg-checkout so the admin and merchant themes remain unchanged.

## 2026-12-28 — Detail-page primitives

- `PgApiTable` gained the `searchable` prop; `PageHeader` gained the `meta` slot; `GlAccountPanel` was added as a native shared ledger component; `AccountLinesTable` moved to the modern URL-synced table contract.
- New admin detail pages use only `@pg/ui` primitives (`PgPage`, `PageHeader`, `PgStack`, `SurfaceCard`, `DescriptionList`, `MetricStrip`, `SegmentedTabs`, `PgApiTable`, `PgTimeline`, `PgAlert`, `PgMenu`, `FormModal`, `FormChecklist`).
- Mobile metric strip CSS: at ≤640 px tiles use 12/14 px padding, 19 px money text that can wrap onto the currency, zero currency indent and hidden overflow so large balances never clip or overlap at 390 px. Regression asserted in `packages/ui/test/data.test.tsx`.

## Admin Route and Page Catalog

> Status: `implemented` · Last verified: 2026-12-29

## Payment earnings

The Financials tab on Live and Sandbox payment details shows gross commission, processing cost, original and current net revenue, and posted adjustments at four decimal places. Confirmation rates use the charged amount and commission margin uses gross commission. Undefined ratios show a dash. Restricted and unposted payments expose no derived revenue. Profitability separates period revenue and contribution from all-time balances, shows a Sandbox warning for journal discrepancies, and carries earnings through copy and XLSX export.

## 1. Purpose and scope

This part records the protected admin routes, the merchant portal routes and the public checkout routes as defined in the router tables. It lists each route's purpose and UI authority gate, and records where the UI gate is absent even though the server still authorizes the request.

It does not duplicate the backend API surface. A UI gate is not a security boundary: `core-rs` and the Rust edges re-check every protected request.

## 2. Design intent

1. **One explicit router table per SPA.** Admin, merchant and checkout use `createRouter` with explicit records; no file-based routing.
2. **Navigation and route gates are separate.** `layouts/sections.tsx` decides visibility; `routesAuthorities` decides whether direct navigation is allowed. A hidden item is not automatically protected.
3. **Parent names drive active state and help.** Detail routes set `meta.parentName` so the parent navigation item is highlighted and the contextual-help drawer resolves the parent screen.
4. **Roles are layered on authorities.** Admin AML routes additionally require the `COMPLIANCE` or `MLRO` role; the Academy team page requires `SECURITY_ADMIN`. No other admin route has a role restriction.
5. **The backend is authoritative.** UI checks are advisory.

## 3. As-built architecture

### 3.1 Admin router composition

`admin-front/src/router/index.ts` defines:

- One protected parent at `/` using `layouts/default` with **109 child route records**: 74 live pages and 35 Sandbox Live Mirror aliases.
- Public routes `/login`, `/accept-invitation`, `/forgot-password`, `/reset-password` and the catch-all `NotFound`. `/` redirects to `Dashboard`.
- A global `beforeEach` guard that redirects unauthenticated users to `Login` with a `redirect` query, redirects authenticated visitors away from auth pages, checks `routesAuthorities[name]` and then `routesRoles[name]`.
- A global `afterEach` that clears route loading/error and dynamic-import retry state, plus a stale-chunk retry path.

`layouts/sections.tsx` groups navigation into Overview, Reporting, Onboarding, Governance, Operations, Finance, Gateways, Sandbox & Fake Rails, Sandbox Live Mirror and Learning. A section whose every route is hidden is removed.

### 3.2 Admin live routes (74)

Authority strings use OR semantics. "none" means the router guard treats the route as an authenticated learning/public surface; the server may still require an authority.

| Path | Name | UI authority / role | Purpose |
| :--- | :--- | :--- | :--- |
| `/dashboard` | `Dashboard` | none (authenticated) | Live platform health, attempts/volume bar charts, all-time queue cards, route health, recent activity, currency-aware snapshot export. |
| `/join-requests` | `JoinRequests` | `joinrequests.review` | Onboarding queue with SLA health and summary export. |
| `/join-requests/new` | `JoinRequestNew` | `joinrequests.review` | Admin-assisted onboarding package. |
| `/join-requests/:id` | `JoinRequestDetail` | `joinrequests.review` | Profile, owners, documents, checklist, decisions, audit. |
| `/kyb` | `KybReview` | `kyb.review` | KYB document queue, integrity, expiry and duplicates. |
| `/kyb/:id` | `KybReviewDetail` | `kyb.review` | Document inspection and per-document disposition. |
| `/merchants` | `Merchants` | `merchants.read` or `support.read_merchant` | Merchant portfolio and governed changes. |
| `/merchants/:id` | `MerchantDetail` | same | Merchant 360: transactions, wallets, applications, finance, access, compliance, audit and field history. |
| `/wallets` | `Wallets` | `merchants.read` or `support.read_merchant` | Cross-merchant balances, freeze and unfreeze requests, one wallet detail action. |
| `/wallets/:id` | `WalletDetail` | same | Wallet header/metric strip, URL tabs Overview, Statement (server-paged lines with filtered totals), GL account (native `GlAccountPanel` with paginated shards), Applications, Payment links (`?tab=payment-links`), Cash-Outs, Adjustments and Status history. Legacy `?tab=links` links to Applications. |
| `/applications` | `Applications` | `merchants.read` or `support.read_merchant` | Tabs Applications, API Tokens, POS Terminals; rail allowlists, token/IP posture, suspend/reactivate. |
| `/applications/:id` | `ApplicationDetail` | same as Applications | Investigation workspace: Overview with 30-day payment volume/success rate and active counts from `GET /applications/:id/summary`, plus URL tabs Payment attempts, Payment links, API tokens, POS terminals, Configuration & security and authority-gated Activity & audit. Every collection tab is a server-backed `PgApiTable`; `businessUseDescription` and governed lifecycle/policy actions are preserved. |
| `/payment-links` | `PaymentLinks` | same as Applications | Search by key or exact payment reference. Wallet scope comes from the overview count. |
| `/payment-links/:id` | `PaymentLinkDetail` | same | Dedicated endpoint-backed page: metrics (amount, confirmed/uses, active reservations, remaining uses), link identity, ownership/settlement, amount/usage, payment configuration and server-backed attempts with `linkId`; cancel action with checklist/reason. |
| `/transactions` | `Transactions` | `merchants.read`, `support.read_merchant` or `attempt:read` | Payment attempts and summary. The provider badge derives its execution plane from the route meta (`SANDBOX` on Sandbox Live Mirror routes, `LIVE` elsewhere). |
| `/transactions/:id` | `PaymentAttemptDetail` | same as Transactions | Investigation workspace with URL tabs Overview (outcome, parties/routing links, masked customer fields, next steps), Lifecycle (chronological timeline + retry group), Financials (breakdown, settlement/ledger/journal/provider references), Related records (server-backed adjustments, disputes, operator cases, inbound webhooks), Diagnostics (redacted step logs). Schedule inquiry checklist preserved. |
| `/inbound-webhooks` | `InboundWebhooks` | same as Transactions | Provider diagnostics and matched attempts. |
| `/inbound-webhooks/:id` | `InboundWebhookDetail` | same as Transactions | Operational summary (processing state, signature verification, provider/env, matched attempt link, failure reason), event identity/dedup card and collapsible redacted headers/body diagnostics. |
| `/approvals` | `Approvals` | `approvals.approve` or `approvals.reject` | Maker-checker queue. The table shows a human **Request** (action + subject + maker reason), the top three **What changes** rows, **Requested by** and **State & expiry**; a 1000 px single-column drawer shows the decision brief, the full current-to-proposed table, subject details, approval references, the checker decision and a collapsed technical payload (raw JSON and exact ids). Subject links, approve/reject, **withdraw by the maker**, bulk reject and export remain. The Users console shows **Activation already requested** with an **Open approval** link when a request is pending. Side inspectors use the shared 20 px body padding, one content card per row. |
| `/users` | `AdminUsers` | `security:read`, `user:read`, `user:write`, `security:write`, `users_admin.propose` | Operator list with filter-matching status cards, invitation sent/accepted/password-set state, per-user/bulk status, and an inspect drawer whose access/security controls follow the viewer's authorities. |
| `/users/:id` | `AdminUserDetail` | same | Operator identity and lifecycle, invitation acceptance/password state with activation action, authority/security management, approvals, audit events by and about the user, and recent MFA challenges (security history only with `security:read`). |
| `/audit-logs` | `AuditLog` | `security:read` | Immutable operator/system activity, detail drawer, export. |
| `/aml/cases` | `AmlCases` | `aml.read_confidential` (+ role) | AML case investigation and maker-checker proposal. The case detail drawer shows `Confidential` (`confidential: true/false`), `Trigger reason` and `Reviewer notes` rows alongside the existing context sections. |
| `/aml/screenings` | `AmlScreenings` | `aml.read_confidential` (+ role) | Screening queue and match disposition. |
| `/aml/rules` | `AmlRules` | `aml.read_confidential` (+ role) | Rule versions, thresholds, drafts. |
| `/aml/reports` | `AmlReports` | `aml.read_confidential` (+ role) | Regulatory report drafting, payload/output review, correction lineage, submission and acknowledgement. |
| `/aml/reporting-studio` | `AmlReportingStudio` | `aml.read_confidential` (+ role) | Declarative XML/XLSX/DOCX schema registry, compile/simulate, bindings and promotion. |
| `/incidents` | `Incidents` | `aml.read_confidential` (+ role) | Incident lifecycle, responders, actions, communications, postmortem and INC report. |
| `/filing-adapters` | `FilingAdapters` | `aml.read_confidential` (+ role) | Manual/HTTP filing adapters with encrypted secrets and maker-checker changes. |
| `/operator-cases` | `OperatorCases` | `case:read` or `operator:read` | Type-aware case queue: reference/title/type, subject, priority, state, SLA and assignee. |
| `/operator-cases/inquiries` | `GatewayInquirySchedules` | same | Inquiry schedule monitoring, run/retry/cancel. |
| `/operator-cases/:id` | `OperatorCaseDetail` | same | Case context, source link, timeline, type-aware resolution; payment cards only for attempt cases. |
| `/disputes` | `Disputes` | `dispute:read` | Chargeback queue on URL-synced `PgApiTable` (search/pagination/sort/filters/health summary/XLSX), scoped by `attemptId`/`merchantId`; row action opens `DisputeDetail`; legacy `?open=` redirects. |
| `/disputes/:id` | `DisputeDetail` | `dispute:read` | Dispute context, attempt/merchant links, adjustment/ledger linkage, submitted evidence, vault attachments (download/delete/upload), evidence submission modal with validation and checklist, copy summary. |
| `/adjustments` | `Adjustments` | `adjustments.propose` | URL-synced `PgApiTable` queue (Open/Executed/All), health summary and XLSX export; Propose modal preserves `?attemptId=`/`?merchantId=` prefill; row action opens `AdjustmentDetail`; legacy `?open=` redirects. |
| `/adjustments/:id` | `AdjustmentDetail` | `adjustments.propose` | Context (merchant/source attempt/dispute/target owner), approval and ledger linkage, copy summary and four-eyes Reverse executed adjustment modal with checklist/safeguard. |
| `/cashouts` | `CashOuts` | `cashout.process` | URL-synced `PgApiTable` queue (Open/History/All), health summary and XLSX export; row action opens `CashoutDetail`; legacy `?open=` redirects. |
| `/cashouts/:id` | `CashoutDetail` | `cashout.process` | Request context, wallet/merchant/destination, adjustment/journal linkage, age/overdue indicators, copy summary and finance decision modal (approve/reject with checklist and safeguards). |
| `/reconciliation` | `Reconciliation` | `reconciliation.run` or `reconciliation.resolve` | Statement sources (format, metadata, checklist), upload or MT940/camt.053 preview, runs and variance resolution. |
| `/finance/pricing` | `PricingControls` | `commission.propose`, `velocity.propose`, `profit.read` or `liquidity.read` | Commission and velocity controls under governance. |
| `/finance/profitability` | `Profitability` | `profit.read` | Gross commission, gateway cost and net contribution. |
| `/finance/liquidity` | `Liquidity` | `liquidity.read` | Treasury cover, clearing ageing, cash-out demand and holds. |
| `/finance/journal-entries` | `JournalEntries` | `profit.read` or `liquidity.read` | Double-entry explorer. |
| `/finance/journal-entries/:id` | `JournalEntryDetail` | same | Accounting investigation page: per-currency balance verification, entry details, related-record action, double-entry lines with GL account/wallet/merchant links, associated accounts/wallets and journal summary metrics. |
| `/finance/gl-accounts/:id` | `GlAccountDetail` | `profit.read`, `liquidity.read` or `finance:read` | Native GL account page: identity, natural/stored balance, checkpoint/pending postings, integrity, paginated shard table with account-wide totals, optional posting lines, rollup/scale/repair modals. |
| `/finance/invariant` | `Invariant` | `profit.read` or `liquidity.read` | Double-entry invariant, per-shard checkpoints and account actions. |
| `/credential-sets` | `CredentialSets` | `credentials.manage` or `gateways.edit` | Vault entries: create, rotate, verify, revoke; write-only secrets. |
| `/gateways` | `Gateways` | `gateways.edit` | Gateway portfolio, version state, rollback and route health. |
| `/gateways/ai-import` | `GatewayAiImport` | `gateways.edit` | External-AI integration spec import with verification traces. |
| `/gateways/wizard/:id` | `GatewayWizard` | `gateways.edit` | Version wizard with flow builder and customer catalog. |
| `/rails` | `Rails` | `gateways.edit` | Rail catalog, collection modes, customer fields and help guides. |
| `/routes` | `GatewayRoutes` | `gateways.edit` | Priority, limits, credential policy, maintenance windows and circuit-breaker health. |
| `/reports/catalog` | `ReportsCatalog` | `reports.draft`, `report_engine:run`, `report_engine:author`, `report:review`, `report:approve` or `security:write` | Published catalog, typed run form, mock/live preview and print. |
| `/reports/studio` | `ReportsStudio` | `reports.studio`, `reports.draft`, `report_engine:author`, `report:review`, `report:approve` or `security:write` | AI transcript, spec/assets editor, five verification layers, publish and AML bypass. |
| `/reports/chrome` | `ReportsChrome` | `reports.studio`, `report:approve` or `security:write` | Platform header/footer registry, A4 preview, publish, archive and one default per type. |
| `/reports/needs-migration` | `ReportsNeedsMigration` | reporting/security authorities above | Staff and merchant report specs needing migration. |
| `/reports/chrome/needs-migration` | `ReportsChromeNeedsMigration` | chrome migration authorities | Platform chrome needing migration, default revocation and impacted reports. |
| `/reports/merchant-reports` | `ReportsMerchantReports` | `report:review`, `report:approve`, `security:read` or `security:write` | Merchant-authored registry, execution history and Studio suspend/resume. |
| `/guide` + 7 readers | `AdminGuide*` | none (learning) | Home, book, article, glossary, tools, playbook, cards and edge cases. |
| `/academy` + 9 readers | `AdminAcademy*` | none; Team requires `SECURITY_ADMIN` | Learning home, tracks, module, lesson, lab, exam, certificate, help and team. |
| `/settings/platform` | `AdminPlatformSettings` | `settings:read`, `settings:write`, `security:read` or `security:write` | Tabs: Platform settings, Dynamic Configuration, Flags & Policies, Communication, Notification templates. |
| `/settings/checkout-help` | `AdminCheckoutHelp` | `settings:read`, `settings:write`, `gateways.edit` or `security:write` | Checkout support config, preview, history and diff. |
| `/system/backups` | `SystemBackups` | `security:read` or `gateway:read` | WAL/daemon/target health, history, drills and policy. |
| `/system/jobs-outbox` | `JobsOutbox` | `security:read` | Tabs Transactional outbox, Audit outbox, Background jobs, Notifications and **Workers & Ops Health**; Sandbox reference sync. |
| `/system/object-storage` | `SystemObjectStorage` | `system:storage:read`, `system:storage:admin` or `system:storage:legal-hold` | Vault health, maintenance, object explorer, quarantine/AV, legal holds and access audit. |

### 3.3 Sandbox routes (4 + 35 mirror aliases; provider-identity additions in 2026-12-17)

The "Sandbox & Fake Rails" section has `/sandbox/overview`, `/sandbox/merchants`, `/sandbox/merchants/:id` and `/sandbox/fake-rails`, gated by the dedicated `sandbox.read`/`sandbox.write` projections (and `sandbox.secrets` for Fake Rails accounts/secrets); the backend enforces `sandbox:read`, `sandbox:write`, `sandbox:secrets` and `sandbox:global_reset` per route. They show plane/Fake Rails health, portfolio summaries, reset/seed and Fake Rails accounts, clearing, chaos and transactions.

On `/sandbox/merchants`, the default search matches merchant names and full or partial merchant IDs. The **Merchant ID** text filter combines with search, status and creation dates. The merchant cell shows the full copyable ID.

The "Sandbox Live Mirror" section maps the same Live components under `/sandbox/mirror/*` using normal route-table resolution on the edge: dashboard, merchants (+detail), wallets (+detail), applications, transactions, approvals, audit logs, operator cases (+detail), disputes (+detail), adjustments (+detail), cash-outs (+detail), reconciliation, pricing/profitability/liquidity, journal entries (+detail), GL accounts (+detail), invariant, credential sets, gateways (+detail/wizard), rails, routes, report catalog/studio/chrome/migration/merchant reports, platform settings, jobs/outbox and object storage; the 2026-12-17 menu/section additions include gateway detail/wizard mirror entries and report migration routes (the generated mirror route count is pinned by `tests/unit/sandbox-provider-ui.test.ts`; 34 previously listed aliases are expanded by the new detail entries). The API interceptor rewrites to `/api/v1/admin/sandbox/...`, the amber banner is always shown, and "Exit sandbox" returns to the Live page. Mirror page routes are reachable by signed-in staff because the sandbox data is isolated, while API calls reuse normal Live route guards, schemas and authority checks on the Sandbox core; the shared transactions page renders the provider badge on the Sandbox plane for mirror rows.

### 3.4 Merchant portal routes (49)

`merchant-front/src/router/index.ts` defines public `/` (`Landing`), `/login`, `/register`, `/verify-email`, `/forgot-password`, `/reset-password`, `/auth/google/finish` and a catch-all, plus **49 protected children** under `/portal`.

| Group | Paths | UI authority |
| :--- | :--- | :--- |
| Overview | `/portal/dashboard` | `stats.read` |
| Onboarding | `/portal/onboarding` | none (every authenticated merchant must complete it) |
| Learning | `/portal/guide`, `/portal/guide/developers` | none (learning surface) |
| Money | `/portal/wallets`, `/portal/statements`, `/portal/cashouts` | `wallets.read`; `statements.read`/`statements.export`; `cashout.read`/`cashout.request` |
| Commerce | `/portal/applications`, `/portal/links`, `/portal/pos`, `/portal/pos/screen/:code`, `/portal/payments`, `/portal/disputes` | `applications.read`; `links.read`; `pos.manage`/`pos.operate`; `payments.read` |
| Developer | `/portal/developers/tokens`, `/portal/developers/webhooks`, `/portal/developers/events` | `tokens.read`; `applications.read`/`webhook:manage`; `applications.read`/`tokens.read` |
| Reports | `/portal/reports`, `/portal/reports/studio`, `/portal/reports/chrome`, `/portal/reports/needs-migration`, `/portal/reports/chrome/needs-migration` | `reports.run`; `reports.studio` |
| Account | `/portal/credentials`, `/portal/team` | `credentials.manage`; `users.manage` |
| Sandbox Studio | `/portal/sandbox/{overview,wallets,wallets/:id,applications,applications/:id,links,links/:id,payments,payments/:id,accounts,tokens}` | mirrors the Live page authorities |
| Sandbox Live Mirror | `/portal/sandbox/mirror/{cashouts,disputes,pos,pos/screen/:code,credentials,team,webhooks,tokens,developers/events,statements,reports,reports/studio,reports/chrome,reports/chrome/needs-migration,reports/needs-migration}` | mirrors the Live page authorities |

Every protected merchant route now has a `routesAuthorities` entry, including `Statements` (`statements.read`/`statements.export`). The router preserves no return-to: login lands on the dashboard.

### 3.5 Checkout routes

`checkout-front/src/router/index.ts` has no authentication guard:

| Path | Name | Behavior |
| :--- | :--- | :--- |
| `/` | `Home` | Redirects to `NotFound`. |
| `/pay/status` | `PayStatus` | Hosted-return landing (`CHECKOUT_FRONT_STATUS_PATH`, default `/pay/status`): reads `attempt_token`/`reference`, calls the cooldown-guarded `GET /api/v1/return/:token`, renders the settled/processing state and polls a bounded number of times. Declared **before** `/pay/:linkKey`. |
| `/pay/:linkKey` | `Pay` | Payer summary, rail form, client-action renderers, confirmation, receipt and resume. |
| `/verify/certificate/:publicId` | `VerifyCertificate` | Public Academy certificate verification (valid/expired/revoked); no payer session. |
| `/:pathMatch(.*)*` | `NotFound` | Token-styled 404 with a **Go Back** action. The former `Dashboard` link that looped to the catch-all is gone. |

## 4. Contracts and invariants

1. **Protected admin surface is 109 route records** (74 live pages + 35 Sandbox Live Mirror aliases); public auth routes and `NotFound` are excluded.
2. **Merchant protected surface is 49 routes**; public landing/auth routes are excluded.
3. **A UI gate exists only when the authority array is non-empty.** `[]`, `undefined` and a missing key all behave as "no UI gate"; the guard default-denies unknown authenticated route names unless the route is in `PUBLIC_FOR_AUTHENTICATED`.
4. **Authority checks use OR semantics**; role checks are additional (AML roles, Academy Team `SECURITY_ADMIN`).
5. **Unauthenticated protected navigation goes to `Login`** with a `redirect` query on admin; the merchant router does not preserve it.
6. **`meta.parentName` controls active navigation and help.** Detail routes use the parent's guide screen.
7. **The backend re-checks authorities.** No UI route table is a security authority.
8. **Adding a route is a four-file change:** router record, navigation item, authority entry and context-map screen (`03-guide-and-academy.md`, `04-contextual-help.md`).

## 5. Surface

| Surface | Location |
| :--- | :--- |
| Admin routes | `admin-front/src/router/index.ts` |
| Admin navigation/gates | `admin-front/src/layouts/sections.tsx`, `admin-front/src/utils/routeAuthorities.ts` |
| Merchant routes | `merchant-front/src/router/index.ts` |
| Merchant navigation/gates | `merchant-front/src/layouts/sections.tsx` |
| Checkout routes | `checkout-front/src/router/index.ts` |
| Admin help map | `admin-front/src/content/guide/generated/context-map.json` |
| Merchant help map | `merchant-front/src/components/guide/ContextualHelpDrawer.tsx` |

## 6. Operational usage

- **Add an admin page:** route record, `sections.tsx` entry, `routeAuthorities` entry, context-map screen, then the Guide article if it is operator-facing.
- **Add a detail page:** set `meta.parentName`; add the route name to the owning context screen or `General`.
- **Add a merchant page:** route, section item, `routesAuthorities` entry and merchant `ROUTE_HELP` entry.
- **Provider identity:** pages consuming gateways/credentials/routes/attempts render explicit provider fields via `PgProviderBadge`/`PgProviderSummaryCard`; do not infer source/environment from names or URLs.

**Provider content and audit remediation (2026-12-17):** Guide/Academy content and context-map summaries for the Gateway/Sandbox screens were updated for provider identity, the two Sandbox provider sources, mandatory Fake Rails/Sandbox and the policy matrix (`b06-18`). The admin gateway wizard/credential/route/transaction/Sandbox pages now use the provider-policy state (`admin-front/src/state/providerPolicy`), explicit plane-filtered classification, real credential verification, lossless per-environment auth/flow/channel saves and provider identity columns/filters; AI import maps classification failure to clear 400 messages. The shell's Sandbox Mirror section applies `canOpenRoute` with the route's all-of authorities, and Sandbox Studio/Router copy and links were corrected for `/portal/sandbox` routing. Contextual-help components reuse the updated map.
- **Add a checkout page:** keep the router minimal; declare `/pay/status`-style fixed paths before dynamic segments.
- **Test a route:** verify the hidden-navigation case and the direct-URL case; a hidden nav item is not a route gate.

## 7. Status and deviations

Implemented: 109 admin route records, 50 merchant routes, 5 checkout route records, authority/role guards, parent-aware navigation/help, dynamic-import retry, sandbox Studio and mirror, Platform Settings tabs, approvals withdraw, admin change password and the hosted-return status page.

Fixed residuals: merchant `Statements` is now route-gated; the checkout 404 recovery no longer targets a missing route; the admin Users and Platform Settings pages have explicit gates; help coverage is tracked in `04-contextual-help.md`.

Remaining: the authority table is hand-maintained and advisory; sandbox mirror API calls rely on the Sandbox core's normal route guards while page routes stay reachable to signed-in staff; no generated test proves every route has a gate and a context screen.

## 8. Verification and tests

- `tests/e2e/admin/shell.spec.ts` checks navigation destinations, hidden/denied routes, responsiveness and the one-line brand lockup.
- `tests/e2e/admin/{detail-pages,wallet-details,application-tokens,platform-settings}.spec.ts` cover the async detail, wallet, token and settings routes.
- `tests/e2e/exhaustive/exhaustive-{admin,merchant,checkout}-surface.spec.ts` enumerate the route/viewport/locale/theme matrix.
- `tests/unit/{guide-content,guide-screen-resolution,ui-authorities}.test.ts` cover route coverage and authority resolution.

Playwright needs a running preview stack with mocked APIs; the unit checks are pure.

## 9. Source references

### Design

- `design/06-ui/portal_ui_implementation_plan.md` — page and shell rollout.
- `design/07-guides-and-academy/guide_system_design_and_content.md` — guide routes and context map.
- `design/15-system-finalization/00_full_system_finalization_plan.md` — F1–F5 route/UI completion.

### Code

- `admin-front/src/router/index.ts`, `admin-front/src/layouts/sections.tsx`, `admin-front/src/utils/routeAuthorities.ts`
- `merchant-front/src/router/index.ts`, `merchant-front/src/layouts/sections.tsx`
- `checkout-front/src/router/index.ts`
- `admin-front/src/pages/**`, `merchant-front/src/pages/**`, `checkout-front/src/pages/**`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/code-surface-map.md`

## 10. Change history

- 2026-12-10 — Fixed Roles & Authorities admin UI (`admin-front/src/pages/roles/{index,components/RoleWorkspace}.tsx`, `UserAccessFields.tsx`, `users/{index,[id]}.tsx`, `approvals/{approvalPresentation,AuthorityApprovalDiff}.tsx`): replaced unsupported `header.actions` on the Roles table with `@pg/ui` `TableRowActions` (Inspect, Edit role, Duplicate as template, Assigned users, Open approval, Archive/Unarchive reason modal, Delete confirmation), wired `PgAuthorityMatrix` selection/deny bindings, added full role editing tabs (Authorities & Details, Assigned Users, Audit & Approvals), Archive/Unarchive/Delete/Duplicate controls with pending-approval locks, directory filters (`status`, `isSystem`, `governanceTrack`), `?roleId=` cross-filtering into `AdminUsers`, `PgCheckbox` comparison toggle, direct-override reset button, EN/AR i18n registration, and guide screen context entries (`AdminRoles`, `AdminRoleCreate`, `AdminRoleDetail`).
- 2026-12-17 — Provider identity columns/filters/badges in gateways/credentials/routes, provider-class create form and wizard per-environment auth/credential editing, Sandbox mirror gateway detail/wizard/migration aliases (35 mirror aliases, 109 admin route records); Guide/Academy content and context-map summaries updated.
- 2026-12-17 (audit remediation) — Admin frontend fixes for provider-policy state, explicit/immutable plane-aware classification, real credential verification, lossless wizard auth/flow/channel/step params-outputs-transforms-assert saves, phase-aware dry-run/simulator, AI-importer explicit classification/plane filtering/stable error mapping, provider fields/filters on transaction/route/credential/Sandbox tables, shared `TableFilters` option translation, Sandbox mirror `allAuthorities` navigation gates and link fixes; EN/AR strings updated; admin 71 Vitest + build, root Vitest 681, targeted Playwright 34 pass. External live certification BLOCKED_EXTERNAL.
- 2026-12-02 — Historical count: 108 admin route records (74 live + 34 mirror), 50 merchant routes, checkout `/pay/status` and certificate verification; Statements gated; 404 recovery fixed; Platform Settings tabs, Workers Ops, approvals withdraw and change password recorded.
- 2026-11-27 — Admin route count/tables refreshed after the `@pg/ui` and detail-page fixes.
- 2026-11-13 — Sandbox Studio and Live Mirror routes.
- 2026-11-03 — Initial canonical route catalog.

## 2026-12-28 — Admin detail pages remediation

- Replaced list-hosted inspect/process/evidence drawers with standalone `CashoutDetail` (`/cashouts/:id`), `AdjustmentDetail` (`/adjustments/:id`), `DisputeDetail` (`/disputes/:id`) and `GlAccountDetail` (`/finance/gl-accounts/:id`) pages; legacy `?open=<id>` links redirect to them.
- Rebuilt `ApplicationDetail`, `PaymentLinkDetail`, `PaymentAttemptDetail`, `InboundWebhookDetail`, `WalletDetail` and finance journal-entry detail as mirror-aware investigation pages with URL-persisted tabs and server-backed `PgApiTable` collections; added `GlAccountPanel` and migrated `AccountLinesTable` to the modern URL-synced table contract.
- Added mirror route aliases for the new detail pages, route authorities, `goBack`/`relatedRouteName` navigation helpers, 246 detail-page Arabic catalogue entries (`constants/i18n/details.ts`) and Guide context-map routes for the eight new Live/mirror detail routes.
- Cash-outs, adjustments and disputes lists now use URL-synced modern tables; Applications, Payment Links, Transactions/Inbound Webhooks, Wallets and Journal Entries lists keep their server-backed tables and row actions open the new detail pages.

## 2026-12-29 — Financial integrity UI surfaces (111 admin route records)

- Added `FinancialIntegrity` (`/finance/integrity`) and `SandboxMirrorFinancialIntegrity` (`/sandbox/mirror/finance/integrity`) built strictly with `@pg/ui` primitives: persisted audit summary, currency-separated exposure table, filters, pagination, XLSX export via `xlsxUIPipeline`, read-only audit trigger, and maker-checker **Propose correction** dialog (no direct "Fix balance" button).
- Attempt Detail (`pages/transactions/AttemptDetail.tsx`, Financials tab) displays **Wallet posting verification** (mismatch alert, intended vs actual wallet/GL, amounts, journal/correction links, `RESTRICTED`).
- Wallet Detail (`pages/wallets/[id].tsx`, Overview tab) displays the **Financial integrity** card.
- Journal Entry Detail (`pages/finance/journal-entries/detail.tsx`) separates mathematical balance from semantic integrity and shows per-line `verificationStatus`, wallet name/env/lifecycle, findings and corrections.
- Profitability (`pages/finance/profitability/index.tsx`) displays `auditRunId`, `auditCutoffAt`, `auditComplete`, `auditFresh` and `openEarningsFindings`, keeping warnings visible when audits are missing, incomplete or stale.
- Synced EN/AR catalogues (`constants/i18n/ledgerOps.ts`) and Guide context-map source (`FinancialIntegrity`, `SandboxMirrorFinancialIntegrity`).

## Tables Filters and Exports

> Status: `partial` · Last verified: 2026-12-28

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

## Admin Guide and Academy

> Status: `implemented` · Last verified: 2026-12-28

## 1. Purpose and scope

This part owns the two employee learning products in `admin-front`:

- The Admin Interactive Guide at `/guide/**`: 15 books, 148 articles (all 148 with an Arabic overlay), 173 glossary terms, 27 safeguard cards, 36 situations, 75 quick answers, 33 context screens, 140-case catalog, five simulators, reading paths, search palette, contextual help and read tracking.
- The Employee Academy under `/academy/**`: eight tracks, 12 modules (including Evolution `m11`), lessons with practice checks, browser-graded labs, server-graded certification exams, 12-month badges, certificates and a `SECURITY_ADMIN` team view.

It does not own the merchant guide or the checkout help center. The implementation history of guide v1/v2 is in `06-guide-v2.md`.

## 2. Guide content pipeline

The canonical content is `design/07-guides-and-academy/guide_system_design_and_content.md`; Arabic article overlays are one Markdown file per article under `admin-front/src/content/guide/ar/<articleId>.md`.

`admin-front/scripts/extract-guide-content.ts` (`bun run content:guide`) parses only the `<!-- CONTENT:BEGIN --> … <!-- CONTENT:END -->` regions, validates every cross-reference and every Arabic overlay's target/title/body, enforces the design counts, and emits committed JSON into `admin-front/src/content/guide/generated/`:

| Artifact | Count / notes |
| :--- | :--- |
| `books.json` | 15 books (Book 0 Start Here … Book 13 Reference, Book 14 Evolution). |
| `articles.en.json` | 148 articles with headings, plain text, roles, UI status and related ids (including provider identity `b06-18` and updated Gateway/Sandbox/guide content). |
| `articles.ar.json` | 148 Arabic article overlays (title, body, headings, plain text) with per-article fallback. |
| `glossary.en.json` | 173 terms with aliases, Arabic term and related slugs. |
| `cards.en.json` | 27 safeguard cards and 123 required checklist items. |
| `playbook.en.json` | 36 situations with screens, cases and articles. |
| `paths.json` | 8 reading paths (`ALL` plus seven staff roles). |
| `faq.en.json` | 75 quick answers. |
| `data.json` | `ledger-events`, `visible-rails`, `attempt-transitions`. |
| `context-map.json` | 33 screens, 33 = 32 named screens + `General` fallback; see `04-contextual-help.md`. |
| `error-codes.en.json` | 19 codes parsed from `b13-01`. |
| `edge-cases.en.json` | 140 rows parsed from the v4.1 design. |
| `meta.json` | `contentVersion`, deterministic `generatedAt`, counts, source SHA-256 and Arabic overlay count/hash. |

Book 14 is "Evolution: Configuration, Flags & Runtime" (`b14-01` … `b14-10`): configuration registry, feature flags, policies and the regional calendar, workers ops/metrics, sandbox reference sync, API tokens v2, event feed/webhooks/OpenAPI, MT940/camt.053, Ed25519/JWKS and Vault v2/row-level security.

The extractor output is deterministic and byte-stable. The content test re-runs it into a temporary directory and fails on drift, count changes, unresolved links, empty bodies, external URLs, missing context-map routes, missing widgets or a gzip total above the budget. An Arabic overlay for an unknown article id fails extraction; a missing overlay falls back to English.

`scripts/overhaul-guide-and-academy-clarity.ts` is the clarity gate: it labels bare inline `[[a:…]]`/`[[c:…]]`/`[[s:…]]`/`[[g:…]]` tokens outside tables, skips code fences/table rows/already-labelled links and supports `--check` (used by `guide-content.test.ts`). The readers also strip parenthetical reference dumps and render a per-section **Related** tray; the canonical prose keeps the links. The 2026-11-07 overhaul rewrote 101 articles and 40 lessons; later accuracy sweeps corrected facts without changing ids/counts.

## 3. Guide reader and navigation

Eight routes are registered with no authority gate:

| Route name | Path | Page |
| :--- | :--- | :--- |
| `AdminGuide` | `/guide` | Home: start here, role path, continue reading, books, tools, playbook. |
| `AdminGuideBook` | `/guide/book/:bookId` | Ordered article list with per-book progress. |
| `AdminGuideArticle` | `/guide/a/:articleId` | Reader with book outline, TOC, glossary, widgets, report and read toggle. |
| `AdminGuideGlossary` | `/guide/glossary/:slug?` | A–Z glossary and deep-linkable term detail. |
| `AdminGuideTools` | `/guide/tools/:tool?` | Five client-only simulators. |
| `AdminGuidePlaybook` | `/guide/playbook/:id?` | Situation cards and linked cases/articles. |
| `AdminGuideCards` | `/guide/cards/:id?` | Safeguard card catalog. |
| `AdminGuideEdgeCases` | `/guide/edge-cases` | Filterable 140-case catalog. |

`MarkdownView` uses `markdown-it` (`html:false`, `linkify:false`) and adds callouts, diagram fences, table scrolling, stable heading ids, article/card/situation/glossary links, first-occurrence glossary auto-linking and widget placeholders. Markdown and edge-case tables keep a `9.5em` minimum column width so a wide table scrolls inside its focusable wrapper instead of breaking words.

Language behaviour:

- The article page loads `loadGuideArticleSet(isArabic)`; when the locale is Arabic the reader swaps to `articles.ar.json`, switches the document to RTL and re-localizes book titles. Switching language reloads the article and scrolls to the top.
- Each Arabic entry is a full localized overlay rather than a machine translation; a missing overlay would fall back to English with a translation-pending state.
- Authored code identifiers and amounts inside Arabic prose stay LTR and are bidi-isolated; Arabic headings have no letter-spacing.

The clarity renderer adds automatic parenthetical reference extraction (typed pills, `data-ref-kind`/`data-ref-id`), short inline labels (12-word/short-title fallback), `:::summary` ("In plain words") and `:::refs` ("Where to go next") callouts, and a keyboard-accessible reference preview popover (type badge, title, reading time or risk, snippet, **Stay here** / **Read full page →**) in the full reader. Compact views (context help, safeguard dialog, academy help drills) keep direct navigation.

## 4. Search and contextual help

`GuideSearch.ts` builds a lazy MiniSearch index over articles (both languages as loaded), terms, cards, situations, edge cases, quick answers and error codes. Index and queries lowercase text, strip Arabic diacritics/tatweel, unify alef/ya/ta-marbuta and convert Arabic-Indic digits. Searches use prefix matching, fuzzy 0.2 and `AND` with an `OR` fallback; results are grouped with at most eight per type.

`GuideSearchPalette` is mounted in the default layout. `Ctrl/Cmd+Shift+K` opens the guide palette on every admin route; `Ctrl/Cmd+K` opens the global record palette (which also searches guide entries). The app-bar trigger and drawer "Search guide…" button open the guide palette. Recent documents are stored under `pg.guide.recent`.

`PageHeader` renders `ContextHelpButton`; the shared `ContextHelpDrawer` resolves the route through `resolveGuideScreenForPath` and shows the screen summary, safeguard cards, situations and articles. `SafeguardDialog` is mounted globally and `useSafeguard(cardId).confirm()` blocks 26 wired risky actions until every required box is ticked; Cancel resolves `false` without sending a request. See `04-contextual-help.md`.

## 5. Simulators

Five deterministic client-only tools live in `components/guide/widgets/`:

- `TransformSandbox` — closed operation library with `decimal.js` rounding.
- `CryptoLab` — HMAC-SHA256 with the exact canonical string, key byte length and output encoding.
- `LedgerExplorer` — the journal events with a tokenizer/`Decimal` expression engine (no `eval`).
- `VisibleRailsExplainer` — the nine predicates and route-level checks.
- `AttemptStateExplorer` — the teaching transition table, including `SAME` events and `UNKNOWN`.

Each has Reset, an explanation panel, bilingual labels and a "teaching tool, not the real system" statement. Unit tests cover the published vectors.

## 6. Progress record

One JSON record per user in `users.academy_progress_json` (the column pre-dates the rebuild; no migration). It is shared by the Guide and the Academy.

```ts
AcademyProgress { schema:1; rev; startedAt; updatedAt; contentVersion; activeTrack?; integrityAcceptedAt?;
  guideRead: Record<articleId,{v,at}>; lessons: Record<lessonId,{at,v,checkScore:0|1|2}>;
  labs: Record<labId,{bestScore,attempts,passedAt?,criticalErrors,v}>;
  exams: Record<examId,{attempts[],open?,passedAt?,v}>; badges: {id,track,earnedAt,expiresAt,v}[] }
```

- **Browser-writable keys** are only `guideRead`, `lessons`, `labs` and `activeTrack`, through `PUT /api/v1/admin/academy/progress` with `{ baseRev, patch }`. The server ignores `exams`, `badges`, `contentVersion`, `rev`, `schema`, `integrityAcceptedAt` and `_server` in a patch, and drops unknown lesson/lab ids.
- **Server-written keys** are `exams`, `badges`, `integrityAcceptedAt`, `rev`, `contentVersion`.
- **Merge rules** agree between `pg-domain-academy` and `components/academy/progressMerge.ts`: lessons keep the later `at`; labs keep the max `bestScore`/`attempts`, the earliest `passedAt` and the best entry's `criticalErrors`/`v`; `guideRead` keeps the later `at`. Keys are never deleted: un-reading writes a tombstone `{ v: "", at }`.
- **Concurrency:** a stale `baseRev` returns `409 ACADEMY_REV_CONFLICT` with `details:{progress,rev}`; the client refetches, merges and retries once. `rev` also bumps on exam start/submit. The store compare-and-swaps on the user row (retry, then `ACADEMY_BUSY`).
- **Server-only state** lives under the reserved `_server` key (open exam sessions, previous attempt question ids, counters, submitted session ids). `publicProgress()` strips it, including from `/users/:id`. The stored record is size-limited (`413 ACADEMY_PROGRESS_TOO_LARGE`).
- **Legacy rows** without `schema:1` are replaced by a fresh record carrying over only `guideRead`.
- **Client:** `useAcademyProgress` keeps the last record and unsent patches in `localStorage["pg.academy.progress"]`, stamped with the owner user id; another user's record or queued patches are dropped, never adopted. A failed save never blocks learning and shows a "not saved yet" indicator. `useGuideProgress` is a thin layer over it and migrates `pg.guide.read` once.

## 7. Academy

### 7.1 Content pipeline

`admin-front/scripts/extract-academy-content.ts` parses only the `<!-- CONTENT:BEGIN --> … <!-- CONTENT:END -->` whole-line markers, validates every block/reference, deep-validates lab JSON and writes deterministic output:

| Output | Content | Audience |
| :--- | :--- | :--- |
| `admin-front/src/content/academy/generated/` | `meta`, `tracks`, `modules`, `lessons.en` (markdown body, rendered html, plain text), `checks.en` (with keys), `labs.en` (with keys), `drills.en`, `pages.en`, `lab-vectors`, `exam-blueprints.public` (no question ids) | browser |
| `backend-rs/content/academy/exam-bank.json` | 242 exam-pool questions with keys + 8 blueprints | server only, never served |
| `backend-rs/content/academy/catalog.json` | tracks → lesson/lab/exam ids, titles and badge ids; no questions | server (eligibility, team view) |

Counts (asserted by `academy-content.test.ts`): **8 tracks, 12 modules, 58 lessons, 116 lesson checks, 242 exam-pool questions (227 single, 13 number, 2 order; 49 critical), 18 labs / 104 tasks, 8 exams, 13 drills, 7 pages** (+ `lab-vectors`). Generated output is ~75 KB gzipped (budget 600 KB). Exam-pool question ids never appear under `admin-front/src/content/academy/generated/`.

### 7.2 Tracks, badges, routes

`FOUNDATION` (everyone) plus one role track per back-office role (`OPERATOR`, `SUPPORT`, `FINANCE`, `COMPLIANCE`, `MLRO`, `GATEWAY_ADMIN`, `SECURITY_ADMIN`). Required tracks = Foundation + role track. Badges last 12 months and show **Recertification required** when expired or when `meta.recertifyFrom` is newer than the badge version. Certification is evidence, not permission: nothing switches authorities on a badge.

The Evolution module `m11` ("Evolution: Configuration, Flags & Runtime Operations", 285 minutes) has seven lessons (`l-m11-1` … `l-m11-7`), two labs (`lab-evolution-config`, `lab-evolution-ops`) and two drills (`drill-evolution-flag-rollout`, `drill-evolution-worker-pause`) plus exam items; it is part of the Security/Gateway learning path.

| Route name | Path | Notes |
| :--- | :--- | :--- |
| `AdminAcademy` | `/academy` | My learning: active track, Continue, rings, badges, Guide reading. |
| `AdminAcademyTracks` / `AdminAcademyTrack` | `/academy/tracks`, `/academy/track/:trackId` | Modules, lesson/lab state, exam Locked (missing prerequisites in words) / Ready. |
| `AdminAcademyModule` / `AdminAcademyLesson` | `/academy/module/:moduleId`, `/academy/lesson/:lessonId` | Lesson body, Read now list, two checks, **Mark lesson complete**. |
| `AdminAcademyLab` | `/academy/lab/:labId` | Lab runner. |
| `AdminAcademyExam` | `/academy/exam/:examId` | Briefing → runner → result. |
| `AdminAcademyCertificate` | `/academy/certificate/:badgeId` | Printable certificate and status/actions aside. |
| `AdminAcademyTeam` | `/academy/team` | `SECURITY_ADMIN` only (router role, admin-edge, core). |
| `AdminAcademyHelp` | `/academy/help` | Learner texts, trainer guide, optional live drills (staging only). |

All ten route names are in the guide context map's `Academy` screen. No route has an authority gate except Team.

### 7.3 Labs (browser)

`components/academy/labScoring.ts` is pure and unit-tested against the published vectors. Six task kinds: choice, multi, ledger, order, checklist, numeric. Rules: a hint costs 1 point (floor 0); multi `max(0,(right-wrong)/totalCorrect)`; ledger compares Decimal cells per expected line and penalises non-zero cells on unexpected accounts (live Balanced/NOT BALANCED badge); order partial credit rounds down to one decimal; any critical option or wrong id is a critical error. Lab score = round(100·earned/possible); pass = ≥ `passPercent` (80) with zero critical errors. Labs are deterministic, make no network calls except saving progress, and show a TRAINING ribbon and a `SANDBOX` badge. `progress.labs` keeps best score, attempts, first pass and the critical-error count of the best attempt.

### 7.4 Exams (server)

Endpoints under `/api/v1/admin/academy/` (admin-edge proxy → core): `GET progress`, `PUT progress`, `GET exams/:examId/eligibility`, `POST exams/:examId/start`, `POST exams/:examId/submit`, `GET team`, `GET team/export`, `GET certificates/:trackId/verification`, `POST certificates/:identifier/revoke`. admin-edge rate-limits (60 requests/minute per user, `429 ACADEMY_RATE_LIMITED`). Merchant principals get `403 ACADEMY_BACK_OFFICE_ONLY`.

- **Eligibility:** role exams need a valid Foundation badge, every lesson completed, every lab passed (`bestScore ≥ passPercent` and `criticalErrors == 0`, else `lab_critical`), and the cooldown after a failed attempt. After three consecutive failures each module below 70 % in the last attempt needs a lesson re-opened after that attempt. `missing[].text` names lessons/labs by title.
- **Start** requires `{ integrityAccepted: true }` and the three briefing checklist keys, records `integrityAcceptedAt`, and returns a live session again (`resumed:true`) with the same questions and option ids. The set is built deterministically from `sha256(userId:examId:attemptNumber)` → mulberry32, prefers questions not in the previous attempt, floors `criticalPick` critical questions, shuffles order and assigns opaque option ids. The start payload has no `correct`, `critical`, explanation, notes or refs.
- **Submit** grades one point per question (single/true-false exact, multi all-or-nothing, order exact, number `Decimal` within tolerance, unanswered wrong). `scorePercent` rounds half up; pass = `scorePercent ≥ passPercent` and `criticalMissed == 0`. One submission per session (`422 ACADEMY_SESSION_USED`); a submit after expiry + 2 minutes is a failed attempt scored 0 (`expired:true`). A pass issues the track badge (`expiresAt` = +12 calendar months, replacing an older badge). Result items carry the answer, correct answer, `why`, option notes, refs and the critical flag.
- **Audit:** `ACADEMY_PROGRESS`, `ACADEMY_EXAM_STARTED` (with checklist), `ACADEMY_EXAM_SUBMITTED` (score/pass/critical/attempt only), `ACADEMY_BADGE_ISSUED`, `ACADEMY_TEAM_VIEWED`, `ACADEMY_TEAM_EXPORTED`, certificate link/revoke events. Answers and question ids are never logged.
- **Error codes:** 403 `ACADEMY_TEAM_FORBIDDEN`/`ACADEMY_BACK_OFFICE_ONLY`, 404 `ACADEMY_EXAM_NOT_FOUND`, 409 `ACADEMY_REV_CONFLICT`/`ACADEMY_BUSY`, 413 `ACADEMY_PROGRESS_TOO_LARGE`, 422 `ACADEMY_NOT_ELIGIBLE`/`ACADEMY_INTEGRITY_REQUIRED`/`ACADEMY_SESSION_EXPIRED`/`ACADEMY_SESSION_USED`.

### 7.5 Team view

`GET team` (role `SECURITY_ADMIN`, audited) returns one row per back-office user (merchant id null, status not `DISABLED`): name, role, maker/checker flags, required tracks, lessons/labs done vs required, badges with expiry, last activity and a status with precedence `RECERTIFICATION_REQUIRED` > `EXPIRING_SOON` (within 30 days) > `CERTIFIED` > `EXAM_READY` > `IN_PROGRESS` > `NOT_STARTED`. No question text, answers or per-question results. The page filters by role/status/search and exports via the server XLSX endpoint; the in-table CSV remains client-side and formula-injection guarded.

### 7.6 Certificates

Each passed track issues a durable `academy_certificates` row with an opaque `publicId`, a short `displayId`, unique per user/track/earnedAt. `GET /academy/certificates/:trackId/verification` returns the issuance ids; the public URL is built from `academyCertificateVerifyUrl` and rendered by checkout-front `/verify/certificate/:publicId` (checkout-edge → core). Verification returns `valid`, `expired` or `revoked` plus holder/track/badge/dates and content version; it never returns email, role or employment status. A new badge supersedes the previous issuance; `SECURITY_ADMIN` can revoke by `publicId` or `displayId` from Team progress. Disabled/deleted users do not expose a valid credential. No HMAC token or user UUID appears in the URL.

## 8. Contracts and invariants

1. The design file content is the single source of truth; prose is never retyped into TSX.
2. Generated JSON is committed and byte-stable; a count change updates the design table and meta counts.
3. Guide content contains no live data, external links or secrets.
4. Guide routes have no authority gate; every admin may read the guide.
5. Money math in simulators uses `decimal.js`; no `eval`, `new Function` or `vm`.
6. Safeguards never replace existing confirmations or maker-checker rules.
7. Opening contextual help must not reset the current form.
8. The guide and Academy share one progress record; a save from either preserves the other's fields.
9. Exam keys, `critical` flags and explanations never reach the browser before submit; the browser cannot write `exams` or `badges`.
10. The Academy never changes `is_maker`, `is_checker`, a role or an authority.
11. The Academy composes shared `@pg/ui` primitives and `src/styles/academy/*.css`; no parallel button/chip/card kit, no page-width cap (only `.ac-prose` has a measure) and `PageHeader` literally present in every academy page entry.
12. Strings with `{placeholders}` are translated with their values (`t("Continue: lesson {title}", { title })`); authored English interpolated into a translated sentence is wrapped with `isolate()`.
13. Arabic overlays live beside the English content (`src/content/guide/ar/<id>.md`); an overlay for an unknown id fails extraction, and a missing overlay falls back to English. The repository set is complete today (148/148) and `meta.translations.ar` records the count/hash.

## 9. Verification

```bash
cd admin-front && bun run content:guide && bun run content:academy && bun run type-check && bun run test:unit && bun run build
bun scripts/overhaul-guide-and-academy-clarity.ts --check
cd tests && bunx vitest run unit/guide- unit/academy-
cd backend-rs && cargo test -p pg-domain-academy
cd tests && bunx playwright test --project=admin e2e/admin/guide-*.spec.ts e2e/admin/academy-*.spec.ts   # needs a deployed stack
```

## 10. Authoring standard

Every new or edited Guide article and Academy lesson follows this standard: readers range from an intern to the CEO and most read English as a second language, so articles are layered.

**Article anatomy.** (1) `:::summary Big picture in 20 seconds` — at most two sentences, 45 words. (2) An opening in everyday terms, with at most one analogy and where it stops being true. (3) Short `###` sections whose headings say what they answer. (4) A worked example with the shared cast wherever numbers or a sequence matter. (5) Reference tables only for lookup, at most five columns, no explanations hidden in cells. (6) Operator articles end with what you do and never do. (7) At most three callouts and an optional `:::refs` of at most three links, each with a reason to click.

**Sentences.** Average at most 18 words, none over 28; one idea per sentence; four sentences per paragraph at most; active voice. Introduce a term in its own short sentence before using it; at most one parenthesis per paragraph. One name per concept; no idioms, no "simply/just/obviously". Code identifiers stay exact in backticks but are explained in words first. LYD amounts use three decimals (25.500 LYD) and every example sum is recomputed.

**Links.** Inline links use a natural two-to-six word anchor that reads as part of the sentence; never a parenthetical link or an article id in prose. Inside a table use a bare `[[a:id]]`. Every existing link target is kept.

**Shared cast.** Layla (payer), Noon Mart (merchant), Sadad/MobiCash/Edfali (partner wallets), Ali (operator), Huda (finance), Omar (compliance). Default example: Layla pays 25.500 LYD for a phone case at Noon Mart with Sadad. Example roles follow the approval matrix.

**Facts are sacred.** Rewriting changes readability only. Never add, drop, soften or strengthen a claim, state name, number, limit, role, screen name or safeguard. A claim the code contradicts is corrected only with evidence recorded in `*_content_fixes.md`; a product decision goes to `*_content_questions.md`.

**Lessons.** Six headings in order (`You will be able to`, `Key ideas`, `A worked example`, `Common mistakes`, `Read now`, `Check yourself`); 350–600 words that a learner can pass without opening the Guide; every correct answer and the reason each wrong option is wrong is taught in the lesson; check ids and Read-now links unchanged.

**Review before merging.** A mechanical diff is not enough: the 2026-11-07 rewrite found 21 high-severity and about 67 medium problems only when a second reader compared old text, new text and the code.

## 11. Change history

- 2026-12-02 — Historical counts and scope (superseded 2026-12-17): 15 books / 147 articles with 147 Arabic overlays, 166 terms, 27 cards (123 checks), 36 situations, 73 quick answers, 33 context screens; Academy 8/12/58/116/242/18/104/8/13; Evolution Book 14 and module m11; localized reader; 26 safeguard integrations.
- 2026-11-25 — Two full accuracy sweeps (also recorded in `TRACKER.md`).
- 2026-11-23 — Opaque certificates, lab drafts and exam briefing checklists.
- 2026-11-07 — Clarity overhaul and 101-article/40-lesson rewrite.
- 2026-11-04 — Academy rebuild and Guide v1.

- 2026-12-17: Provider redesign content update — Guide 15 books / 148 articles (148 Arabic overlays), 173 terms, 27 cards (123 checks), 36 situations, 75 quick answers, 33 context screens; new provider-identity article `b06-18` and updated `b01-08`/`b03-03`/`b03-10`/`b03-11`/`b05-01`/`b05-07`/`b06-01`/`b06-10`/`b06-13`/`b07-05`/`b12-01`/`b12-03`/`b12-06`/`b13-05`/`b14-05`/`b14-06` + Arabic overlays; Academy 12 modules / 58 lessons / 116 checks / 242 exam-pool questions / 18 labs / 104 tasks / 8 exams / 13 drills / 7 pages with updated exam bank/lessons; Companion bundle regenerated; extractor/content tests updated.
- 2026-12-17 (audit closure): Guide/Academy/Companion content re-aligned with the final implementation (20-family Sandbox provider seed with Vault-sealed credentials, dedicated Fake Rails PostgreSQL store, manifest runtime contracts, semantic sandbox sync excluding immutable gateways, per-plane object-vault/backup isolation schema 52, strict verification, `BLOCKED_EXTERNAL` external certification and remaining residuals); `content:guide`, `content:academy`, clarity check and Companion content tests pass; provider docs remain English (OD-11) with Arabic portal chrome/learning overlays.


The 2026-12-28 guide revision covers payment reference and key lookup, independent provider diagnostics, application profiles, wallet tabs and routed journal entries. English and Arabic instructions are bundled into the offline companion. Payment link, attempt and webhook routes share the Transactions help screen.

## 2026-12-28 — Detail routes in the Guide context map

The context map now maps the new Live and Sandbox detail routes: `DisputeDetail`/`SandboxMirrorDisputeDetail`, `AdjustmentDetail`/`SandboxMirrorAdjustmentDetail`, `CashoutDetail`/`SandboxMirrorCashoutDetail` and `GlAccountDetail`/`SandboxMirrorGlAccountDetail` (in addition to the existing application/link/attempt/webhook/wallet/journal detail mappings). The guide corpus counts are unchanged (15 books, 148 articles, 173 terms); `content:guide` and Companion `content:sync` were rerun.

## Contextual Help

> Status: `implemented` · Last verified: 2026-12-17

## 1. Purpose and scope

This part owns the admin contextual-help button and drawer, the 33-screen context map, and the safeguard dialog that appears before risky actions. The merchant portal drawer and payer checkout help are separate products; this part only records the boundary.

## 2. As-built architecture

### 2.1 Button

`packages/ui/src/layout/PgPageHeader.tsx` renders `ContextHelpButton` automatically. The button uses the current route name, preferring `route.meta.parentName`, and opens a shared drawer through `useContextHelp()`. Pages never wire the button by hand. The app-bar "Help & SOP" button and the `?` shortcut open the same drawer. The drawer resolves the current path through `resolveGuideScreenForPath`, so path specificity decides the screen even when a route name is ambiguous. The accessible name is "How this page works".

### 2.2 Context map

`context-map.json` is generated from the guide design's context-map block. It contains `fallbackScreenId` (`General`) plus 33 screens (32 named screens and `General`) with `screenId`, `routeNames`, `pageDir`, `summary`, `articles`, `cards` and `situations`. The named screens are Dashboard, JoinRequests, Merchants, Wallets, Approvals, AmlCases, AmlScreenings, AmlRules, AmlReports, AmlReportingStudio, Incidents, FilingAdapters, Transactions, OperatorCases, Disputes, Adjustments, Cashouts, Reconciliation, Finance, Gateways, GatewayWizard, GatewayAiImport, Rails, Routes, CheckoutHelp, Guide, Academy, SystemObjectStorage, Sandbox, SystemBackups, Reports, SettingsPlatform and General.

Resolution rules (`resolveGuideScreenForPath`):

1. Normalize the path (`?query`/`#hash`, duplicate and trailing slashes removed, lower-cased).
2. Match an exact path from the router records or a screen's `pageDir`.
3. Match an exact dynamic route (`/wallets/:id`, `/wallets/abc`).
4. Match an exact route name (`route.meta.parentName ?? route.name`).
5. Match the longest segment-aligned path prefix (`/finance/pricing` → `/finance`). A broad `/operator-cases` entry cannot capture `/transactions`.
6. Use the screen whose `screenId` equals `fallbackScreenId` (`General`).
7. `pageDir` is also the `admin-front/src` folder used by the label-verification procedure.

`tests/unit/guide-content.test.ts` parses every named route in `router/index.ts` except `Login`, `AcceptInvitation` and `NotFound` and fails if a name has no context-map entry; the generated count is pinned at 33. `tests/unit/guide-screen-resolution.test.ts` pins `/transactions`, `/merchants`, `/reports/catalog`, `/operator-cases` and `/wallets/:id`.

### 2.3 Drawer

`ContextHelpDrawer` is a non-modal navigation drawer, 420 px wide, on the inline-end side (right in LTR, left in RTL). It is full viewport height (top 0, `100dvh`, above the app bar) so long screens are readable. The header is a flex row (title block `min-width: 0`, 32 px close button `flex-shrink: 0`) and never overlays the content. It shows:

1. **What this screen is for** — the screen summary.
2. **Before you act** — collapsible safeguard cards. The risk pill is `PgStatusBadge` (`HIGH` is sent as `HIGH_RISK`; `CRITICAL` as `CRITICAL`), so both use the shared danger tokens; an irreversible action uses a compact `PgAlert`.
3. **Common problems** — situation links.
4. **Learn more** — article links.
5. **Open the whole guide** — route to `AdminGuide`.

The drawer does not unmount or reset the page; a test types into the merchant filter, opens the drawer, closes it and asserts the value remains. `ContextualHelpDrawer` is a compatibility shell that delegates to `ContextHelpDrawer`, so the two cannot drift.

### 2.4 Safeguard dialog

`SafeguardDialog` is mounted once in the default layout. `useSafeguard(cardId).confirm()` returns `Promise<boolean>`:

- Every `- [ ]` item in the card's "Check first" section is a required checkbox.
- **Continue** is disabled until every box is ticked.
- **Cancel** resolves `false`.
- Ticks reset on every open and are never stored or sent.

The content has 27 cards; **26 are wired** to action points across approvals, adjustments (propose and reverse), cash-outs (process and reject), operator cases (resolve and bulk inquiry), join requests, merchants (suspend, reinstate, sensitive edit), AML cases/screenings/rules/reports, the gateway wizard, routes, AI import, reconciliation (run and statement source), backups (trigger, drill, policy) and object storage (legal hold). `sg-release-reservation` remains content only. Existing confirmation and maker-checker mechanisms remain in place after the safeguard. Most actions also submit the checked keys for audit; the rest are UI-only gates (`02-tables-filters-exports.md` §3.7).

## 3. Contracts and invariants

1. Help is always one button away in `PageHeader`; no page wires it manually.
2. The current path resolves to the most specific screen (exact path, dynamic route, route name, longest segment-aligned prefix).
3. Unknown paths and route names always fall back to `General`.
4. Opening help never navigates or resets form state.
5. The drawer never substitutes for an approval; safeguards are additional, not a replacement.
6. The guide and drawer contain no live data, secrets or external links.
7. Merchant and checkout help remain separate content domains.

## 4. Surface

| Surface | Location |
| :--- | :--- |
| Button | `admin-front/src/components/guide/ContextHelpButton.tsx` |
| Drawer | `admin-front/src/components/guide/ContextHelpDrawer.tsx` |
| Drawer compatibility shell | `admin-front/src/components/guide/ContextualHelpDrawer.tsx` |
| Screen resolver | `admin-front/src/components/guide/resolveGuideScreen.ts` |
| Shared state | `admin-front/src/components/guide/useContextHelp.ts` |
| Safeguard dialog/composable | `admin-front/src/components/guide/{SafeguardDialog,useSafeguard}.ts*` |
| PageHeader mount | `packages/ui/src/layout/PgPageHeader.tsx` |
| Global mount | `admin-front/src/layouts/default.tsx` |
| Context map / cards | `admin-front/src/content/guide/generated/{context-map,cards.en}.json` |
| Merchant drawer | `merchant-front/src/components/guide/ContextualHelpDrawer.tsx` |
| Checkout help | `checkout-front/src/components/help/**` |

## 5. Verification

`tests/unit/guide-content.test.ts` checks route coverage and the 33-screen count; `tests/unit/guide-screen-resolution.test.ts` checks the path resolver. `tests/e2e/admin/guide-context.spec.ts` checks representative routes (including `/transactions` → Transactions, not OperatorCases) and form-state preservation. `tests/e2e/admin/guide-safeguard.spec.ts` checks the disabled Continue button, required checks and that Cancel sends no request.

## 6. Change history

- 2026-12-17 — Context-map Gateways/Sandbox summaries and Guide articles updated for provider identity/mandatory Fake Rails/Sandbox; 33 screens unchanged, components unchanged.
- 2026-12-02 — Current: 33 screens (Transactions and the Operations/Evolution screens included), 26 wired safeguard cards of 27, full-height drawer, control-keyboard shortcuts.
- 2026-11-27 — Screen resolver and Transactions screen; drawer rebuilt on `@pg/ui`.
- 2026-11-04 — Initial canonical contextual-help part.

## Backups Settings and Operations

> Status: `partial` · Last verified: 2026-12-18

## 1. Purpose and scope

This part owns the admin operational pages that are neither the primary merchant/payment queues nor the guide:

- Backups at `/system/backups`, and object-storage operations at `/system/object-storage`.
- Platform settings at `/settings/platform` (five tabs), checkout support at `/settings/checkout-help`.
- Jobs & Outbox at `/system/jobs-outbox`, including Workers & Ops Health and Sandbox reference sync.
- Reconciliation statement sources and MT940/camt.053 preview at `/reconciliation`.
- Operator self-service (change password) and the Academy team view.
- Their shared export/checklist behavior and authority gating.

It does not own the backup daemon, object-storage daemon, PostgreSQL WAL configuration or restore-drill engine; those are in the deploy/core parts. It documents the admin UI and the contracts it calls.

## 2. Design intent

1. **Read is separate from write.** Read authority can inspect health, versions and history; writes require a stronger authority and are hidden from read-only users.
2. **Versioned configuration, not in-place edits.** Settings and checkout support create a new immutable version; the effective version is the highest version whose effective date has passed.
3. **Restore is preview-first.** A backup file is parsed and summarized before anything is written; invalid entries and version conflicts block apply.
4. **Reason and checklist are part of the audit.** Restore and settings edits record operator, reason and checklist keys.
5. **Backup policy is maker-checker.** A policy save creates a pending approval; a different checker executes it through the approvals queue.
6. **Exports are audited where the server supports it.** Summary and certification exports write audit entries and use the shared XLSX pipeline.
7. **Visibility flags are runtime-config controlled.** Checklist panels can be hidden by deploy configuration without changing the action path.
8. **Runtime operations are governed.** Worker controls that affect money paths require a maker-checker approval; reference sync copies configuration, never transactions or PII.

## 3. As-built architecture

### 3.1 Backups (`/system/backups`)

Page: `admin-front/src/pages/system/backups/index.tsx`.

| Operation | Endpoint | Authority |
| :--- | :--- | :--- |
| Overview | `GET v1/admin/system/backups/overview` | `security:read` or `gateway:read` |
| Trigger backup | `POST v1/admin/system/backups/trigger` | `security:write` |
| Run restore drill | `POST v1/admin/system/backups/drill` | `security:write` |
| Update policy | `PUT v1/admin/system/backups/policy` | `security:write` |

The page renders:

- Metric strip: WAL archive lag vs alert threshold, daemon reachability, healthy storage targets, latest backup status/time, latest drill status.
- Alerts when backups are not configured or the daemon is unreachable.
- WAL archive lag card: lag, current LSN, last archived LSN, lag bytes, alert threshold.
- Daemon status card: engine mode, configured, overall health, generated time.
- Storage target cards: name, kind, health and detail.
- Backup history table (latest 30 from the daemon or local catalog): id, target, kind, engine, status, start/completion, duration, size, error.
- Latest drill card: status, target time, replayed LSN, double-entry drift, balance mismatches, audit broken links, journal line count and the invariant checks (double-entry zero drift, sharded balance parity, audit hash chain, and object storage when the daemon reports it). The UI reads the camelCase `ok` flags before falling back to counters, so a failed check cannot render as Passed.
- Trigger modal: target `all`/`postgres_core`/`audit_db`/`redis`; kind `full`/`delta`.
- Restore drill checklist modal explaining the isolated scratch restore and invariant verification.
- Policy modal: full cron, delta cron, drill cron, full retention days, WAL retention days, alert lag seconds.

Write buttons are hidden without `security:write`; the backend re-checks. A policy update without an `approvalRequestId` returns `202 PENDING_REVIEW`; the page shows the approval id. The checker executes through the general approvals flow (`BACKUP_POLICY` has a dedicated handler) and must differ from the maker. The overview is `no-store`, syncs daemon catalog rows into the local catalog and falls back to the local catalog when the daemon returns nothing.

### 3.2 Platform settings (`/settings/platform`)

Page: `admin-front/src/pages/settings/platform/index.tsx`.
Catalog: `admin-front/src/components/builders/model/settingsCatalog.ts`.
Search/version model: `settingsSearch.ts`. Typed definitions: `settingsSchemas.ts`.
Seed: `backend-rs/bins/core-rs/src/seed/platform_settings.rs`.

| Operation | Endpoint | Authority |
| :--- | :--- | :--- |
| List settings | `GET v1/admin/settings` | `settings:read` |
| Summary / export | `GET v1/admin/settings/summary`, `/summary/export` | `settings:read` |
| Backup export | `GET v1/admin/settings/export` | `settings:read` |
| Restore preview / apply | `POST v1/admin/settings/restore-preview`, `/restore-apply` | `settings:read` / `settings:write` |
| Save setting | `PUT v1/admin/settings` | `settings:write` |

The page has **five tabs**:

| Tab | Content |
| :--- | :--- |
| **Platform settings** | The searchable settings workspace (below). |
| **Dynamic Configuration** | Schema-driven configuration registry: definitions with business hours and reload mode (`live`/`restart`), a scope preview resolving APPLICATION → MERCHANT → RAIL → GATEWAY → JURISDICTION → PLATFORM, typed/JSON overrides with effective windows, history and version rollback, plus SLA policies, jurisdictions and regulator profiles. Overrides that require approval are submitted as `CONFIG_DEFINITION_OVERRIDE`. |
| **Flags & Policies** | Feature flags (allow/deny lists, time window, deterministic merchant rollout simulator), retry policies, and regional calendar holiday/override entries. Flags that require approval are submitted as `FEATURE_FLAG`; saves create a new version and audit row. |
| **Communication** | Email/SMS/Google readiness, missing fields, last test/delivery, maintenance banner and test-send actions; each card opens the typed setting in the shared detail drawer. |
| **Notification templates** | Versioned merchant/staff notification templates (subject/body, channel eligibility, edit with checklist). |

The **Platform settings** tab is a searchable workspace, not a flat key list:

- **Sections:** All settings, Payments & routing, Merchants & onboarding, Risk & screening, Reporting & compliance, Governance & approvals, Operations & data, Checkout & support, Advanced & unregistered.
- **Search** matches title, key, section, summary, description, reader, effect, field labels, field hints, option hints, keywords, current value and Arabic text. Multi-word search is AND; the result count is announced.
- **Status filters:** All, Live policies, Decision records, Using defaults, Needs attention.
- **Rows** show the human title, technical key, lifecycle/status badge, risk, effective version, scheduled marker, summary, a one-line value preview and the effect. A content note may add a short paragraph (for example the merchant-report policy).
- **Detail drawer** tabs: Overview (description, reader, effect, risk reason, default, related settings, Guide link, governance warning), Value (typed editor grouped by field with hints, units, option hints and a field filter) and History (current/scheduled/superseded versions, diff, load into editor).
- **Deep links:** `?section=risk&open=screening.fail_closed`; the tab itself is `?tab=config-v1|flags-policies|communication|templates`.
- **New setting** lists known runtime settings with no stored row plus an advanced custom-key path; a custom key is stored but not read until a core reader and catalog entry exist.

Lifecycle semantics:

| Status | Meaning |
| :--- | :--- |
| **Live policy** (`RUNTIME`) | Core reads the key at runtime. |
| **Legacy fallback** (`FALLBACK`) | Read only when the canonical key is absent. |
| **Recorded decision** (`DECISION`) | Decision-register record; no runtime effect. |
| **Retired** (`DEPRECATED`) | No longer read; read-only. |
| **Managed elsewhere** (`MANAGED`) | Another screen owns it; the drawer links there. |
| **System-managed** (`SYSTEM`) | Seeder/deploy owns it; read-only. |
| **Gateway evidence** (`DYNAMIC`) | `gateway.go_live.*` family created by the wizard. |
| **Using default** (`UNCONFIGURED`) | Known runtime key with no stored row; defaults are shown. |
| **Unregistered** (`UNREGISTERED`) | Key is not in the catalog; the screen warns instead of guessing. |

The UI distinguishes **latest** (highest version), **effective** (highest version whose `effectiveFrom` has passed) and **scheduled** (future-effective) versions. The row shows the effective value; a scheduled version is flagged and the drawer warns that saving now supersedes it. The editor is prefilled from the latest version so a scheduled value is not silently replaced.

A save validates the key (`^[A-Za-z0-9._:-]{2,120}$`), requires a JSON object and typed field checks, requires the setting checklist when visible and a change note of at least three characters, then calls `PUT v1/admin/settings` with `{ settings: { [key]: value }, checklist, reason }`. Core writes the next immutable version, audits `PLATFORM_SETTINGS_UPDATED` with settings/checklist/reason, and invalidates the merchant-report and route-health policy caches.

Platform settings are **not maker-checker**: the page does not show a false "Four-Eyes Required" badge; it states that the change is immediate and audited and recommends a second reviewer for high-risk settings. `checkout.support_config` is **Managed elsewhere** and links to `/settings/checkout-help`.

### 3.3 Checkout support (`/settings/checkout-help`)

Page: `admin-front/src/pages/settings/checkout-help/index.tsx`.

| Operation | Endpoint | Authority |
| :--- | :--- | :--- |
| Current config | `GET v1/admin/settings/checkout-support` | `settings:read` |
| Version history | `GET v1/admin/settings/checkout-support/history` | `settings:read` |
| Summary / export | `GET v1/admin/settings/checkout-support/{summary,summary/export}` | `settings:read` |
| Save config | `PUT v1/admin/settings/checkout-support` | `settings:write` |

The form edits the `checkout.support_config` platform setting: `enabled`, `show_platform_contact`, `show_merchant_contact`, support phone/WhatsApp/email, working hours in Arabic and English, and a bilingual FAQ list.

Validation: email shape when present; 6–15 digits for phone/WhatsApp; at least one Arabic/English question and answer per FAQ. The checklist keys are `SUPPORT_CHANNELS_VERIFIED`, `FAQ_CONTENT_REVIEWED`, `WORKING_HOURS_VERIFIED`, `PAYER_VISIBILITY_REVIEWED`. The page warns on unsaved changes and registers `beforeunload`. A save creates the next immutable version, writes `CHECKOUT_SUPPORT_UPDATED` (before/after) and `CHECKOUT_SUPPORT_EDIT_CHECKLIST`. Version history compares flattened JSON and can load a version into the editor (saving creates a new version).

The live preview shows working hours, the platform contact block, the merchant-contact explanation and FAQ entries; it does not simulate the payer drawer. See `05-checkout-front/01-help-center.md` for the actual payer behavior.

### 3.4 Jobs & Outbox (`/system/jobs-outbox`)

The page has tabs for **Transactional outbox**, **Audit outbox**, **Background jobs**, **Notifications** and **Workers & Ops Health**. Outbox/audit rows are monitor-only (no retry exists); background jobs can be requeued; failed notifications can be retried. The metric strip shows ledger automation state: shards behind their checkpoint (with the most pending lines), shards failing the checkpoint proof, and the last shard scaling.

**Workers & Ops Health** (`RuntimeWorkersOpsTab.tsx`):

- KPI strip across active/failing workers, outbox pending, jobs queued/failed, inbound pending and replica/certificate health.
- Runtime worker table: name, enabled/paused, **money critical** badge, interval, batch size, concurrency, dry-run and `pausedUntil`. The control drawer edits those values; disabling or pausing a money-critical worker must be submitted as a maker-checker approval (`proposeApproval: true`, otherwise `WORKER_APPROVAL_REQUIRED`). The approval subject is `WORKER_CONTROL`.
- **Sandbox reference sync**: dry-run or execute a copy of allow-listed reference tables from Live to the Sandbox plane (catalog, policies, definitions; never transactional or PII tables), with the allow-list shown and the sync audit list below.

### 3.5 Reconciliation (`/reconciliation`)

In addition to run monitoring and variance resolution, the page creates and edits **statement sources** with format (`CSV`, `JSON`, `MT940`, `camt.053`; XLSX is rejected with `XLSX_PARSER_UNAVAILABLE` and is not offered in the parser builder/wizard), parser metadata and the source checklist (`PARSER_CONFIG_REVIEWED`, `SCHEDULE_LAG_VERIFIED`, `DEDUPE_TEMPLATE_REVIEWED`, `SOURCE_IMPACT_REVIEWED`; the source `type` is required by the strict edge schema). For MT940 and camt.053 it renders a client-side parser preview of `:61:` lines and ISO 20022 `<Ntry>` records before upload. Uploads use the upload checklist (`SOURCE_VERIFIED`, `FILE_REVIEWED`, `PERIOD_VERIFIED`, `DUPLICATE_CHECK_ACKNOWLEDGED`), send the statement currency and `autoPost`, and show the detected statement currency. See `01-route-and-page-catalog.md` and the core storage/reconciliation parts for the server pipeline.

### 3.6 Object & Asset Storage (`/system/object-storage`)

The vault console uses the shared page, metric strip, segmented tabs, table and drawer primitives. It has four tabs: cluster/daemon health with maintenance jobs (GC, scrub, AV scan, KEK rewrap) and the JSON result in the shared code block; the object explorer with active locks; the quarantine/AV queue; and the access audit trail. The page-header end slot carries object, quarantine and legal-hold summary badges.

Authority-gated actions: `system:storage:read` (view), `system:storage:admin` (maintenance/rewrap/GC/scrub/AV scan) and `system:storage:legal-hold` (place/lift a hold with a written reason; lifting needs a second checker). Object, quarantine and access tables are server-paged and filtered. The storage engine itself is `parts/01-core-back/13-object-storage.md`.

### 3.7 Operator self-service: change password

The account menu exposes **Change password** on every authenticated admin page. The dialog asks for the current password and a new one (minimum 12 characters, confirmation must match) and calls `POST v1/admin/auth/change-password` (`urlsMap.authChangePassword`). Success signs out the operator's other sessions and asks them to sign in again. The control is available to every signed-in operator; the server enforces the current password and policy. Password reset for a forgotten password remains the public email/SMS flow (`/forgot-password` and `/reset-password`).

### 3.8 Academy team view

The Academy is specified in `03-guide-and-academy.md` §7. Its operational surface is the `SECURITY_ADMIN` team view and the per-user progress calls: `GET/PUT v1/admin/academy/progress`, exam eligibility/start/submit, `GET v1/admin/academy/team`, `GET v1/admin/academy/team/export`, certificate verification and revoke. The page filters by role/status/search; the server XLSX export is audited (`ACADEMY_TEAM_EXPORTED`), and the in-table CSV remains client-side and formula-injection guarded.

### 3.9 Exports and checklist behavior

- Summary metric rows are converted with `downloadXlsxFromCsvLines`; table exports use `useTableXlsx` and cover the rendered page.
- The summary export card disables its button until the checklist is complete.
- `ADMIN_SHOW_CHECKLISTS=false` hides the checklist and treats completeness as true; the action path is unchanged.
- Export endpoints generally audit the checklist keys.
- Deploy writes both build-time Vite values and `runtime-config.js`; runtime wins. `ADMIN_SHOW_HELP_PANELS` controls inline KYB/approvals/merchants help panels, not these exports.

### 3.10 Authority summary

| Surface | UI route gate | Backend read | Backend write |
| :--- | :--- | :--- | :--- |
| Backups | `security:read` or `gateway:read` | `security:read`/`gateway:read` | `security:write` |
| Object & Asset Storage | `system:storage:read`/`admin`/`legal-hold` | same | same |
| Platform settings | `settings:read`/`settings:write`/`security:*` | `settings:read` | `settings:write` |
| Checkout help | `settings:read`/`settings:write`/`gateways.edit`/`security:write` | `settings:read` | `settings:write` |
| Jobs & Outbox | `security:read` | `security:read` | `security:write` |
| Reconciliation | `reconciliation.run`/`resolve` | same | same |
| Academy pages | none (Team: role `SECURITY_ADMIN`) | self: authenticated; team: `SECURITY_ADMIN` | self: authenticated |
| Approvals | `approvals.approve`/`reject` | approval authority | `approval:check` and checker separation |

The UI hides write controls where it knows the authority; the backend remains authoritative.

## 4. Contracts and invariants

1. **Platform settings are append-only versions.** A save never mutates a row; the next version is latest + 1.
2. **The effective version is the highest version whose effective date has passed.** Scheduled versions are never displayed as current.
3. **The catalog is the explanation.** Every seeded/runtime key has a section, summary, description, reader, effect, risk, defaults and field hints; unknown keys are Unregistered.
4. **Restore previews first.** Apply needs explicit confirmation, a reason, the checklist and matching `expectedCurrentVersion`.
5. **Invalid restore entries block apply.**
6. **Backup policy is maker-checker; trigger and drill are immediate writes.**
7. **Platform settings and checkout support are immediate and audited, not maker-checker.**
8. **Money-critical worker changes are maker-checker; reference sync copies configuration only.**
9. **The Academy team view requires `SECURITY_ADMIN` and is audited.**
10. **All spreadsheet exports use the shared XLSX pipeline.**
11. **Runtime visibility flags override build-time flags.**

## 5. Surface

| Surface | Location |
| :--- | :--- |
| Backup page | `admin-front/src/pages/system/backups/index.tsx` |
| Platform settings page | `admin-front/src/pages/settings/platform/**` |
| Jobs & Outbox page | `admin-front/src/pages/system/jobs-outbox/**` |
| Reconciliation page | `admin-front/src/pages/reconciliation/index.tsx` |
| Checkout help page | `admin-front/src/pages/settings/checkout-help/index.tsx` |
| Settings seed/handlers | `backend-rs/bins/core-rs/src/seed/platform_settings.rs`, `.../routes/admin_extras/platform.rs` |
| Backup/object endpoints | `backend-rs/bins/core-rs/src/routes/admin_system/**`, `backend-rs/bins/admin-edge/src/routes.rs` |
| URL map | `admin-front/src/constants/urlsMap/index.ts` |
| XLSX pipeline | `admin-front/src/utils/xlsx/**` |
| Deploy flags | `ADMIN_SHOW_CHECKLISTS`, `ADMIN_SHOW_HELP_PANELS` |

## 6. Operational usage

- **Review backups:** start with WAL lag, daemon reachability, target health and the latest drill. A failed/absent drill is not a healthy backup posture.
- **Trigger a backup:** choose a target and kind; `delta` is not a substitute for a full restore point.
- **Change backup policy:** submit, then have a different checker execute the pending approval from Approvals.
- **Change a platform setting:** search, open the row, read reader/effect/risk and hints, complete the checklist, write a change note and save. Verify current vs scheduled. The change is immediate and audited; ask a second person to review high-risk settings.
- **Change dynamic configuration or a flag:** use the dedicated tab, resolve the scope/rollout first, then save; a value that needs approval returns an approval id.
- **Pause a worker:** propose the change with a reason; a money-critical worker needs a checker.
- **Restore settings:** preview, inspect invalid/missing/version conflicts, then apply with a real reason. Re-preview after a version conflict.
- **Change checkout support:** validate contact channels and bilingual FAQ content, preview, save; payer-visible help changes on the next link fetch.
- **Change your password:** account menu → Change password; other sessions are signed out.

## 7. Status and deviations

Implemented: backup health/lag/targets/history/drill/trigger/drill/policy, backup-policy maker-checker, platform settings search/version/diff/restore/export, five settings tabs including Evolution config/flags/communication/templates, checkout support versioning/preview/diff, Jobs & Outbox monitors, Workers & Ops Health, sandbox reference sync, reconciliation source metadata and MT940/camt.053 preview, change password, Academy team view and shared XLSX/checklist behavior.

Partial: the backup page does not deep-link the pending policy approval; platform settings/checkout support are audited but not maker-checker; the catalog is frontend metadata; checkout support is read-only in the settings workspace; Academy labs are browser-graded; table exports are page-only.

Missing/deferred: no immutable certificate registry beyond the durable issuance rows and 12-month cycle; no backup catalog browser beyond the latest 30; no restore-from-backup UI (drills only); no cron-syntax preview beyond the five-field check.

## 8. Verification and tests

- `tests/e2e/admin/platform-settings.spec.ts` proves sections, search, status badges, the drawer, current vs scheduled versions, unconfigured/managed settings, the typed save body with change note, the communication tab and the phone layout.
- `tests/unit/platform-settings.test.ts` proves seeded-key catalog coverage, field hints, section/status translation, defaults, effective/scheduled versions, unregistered keys, search (including Arabic) and go-live aspect editors.
- `tests/e2e/admin/backups.spec.ts` mocks the overview and verifies health/schedule/drill state and the trigger payload.
- `tests/e2e/admin/jobs-outbox.spec.ts` covers the `MonitorTable` props contract and the workers/sync panels.
- `backend-rs` backup and admin-system tests cover route authority, trigger/drill/policy behavior and audit entries; the backup-daemon tests cover the engines and drills.
- `tests/unit/system-finalization.test.ts` pins the worker-control, approval-subject and sandbox-sync contracts.

The backup Playwright and backend suites need the live stack or PostgreSQL/Redis; the unit checks do not.

## 9. Source references

### Design

- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` — backup/restore/drill intent.
- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` — admin operations placement.
- `design/15-system-finalization/00_full_system_finalization_plan.md` — Evolution settings, workers and reconciliation completion.

### Code

- `admin-front/src/pages/system/backups/index.tsx`
- `admin-front/src/pages/settings/platform/**`
- `admin-front/src/pages/system/jobs-outbox/**`
- `admin-front/src/pages/reconciliation/index.tsx`
- `admin-front/src/pages/settings/checkout-help/index.tsx`
- `admin-front/src/components/builders/**`
- `admin-front/src/layouts/default.tsx` (change password)
- `backend-rs/bins/core-rs/src/seed/platform_settings.rs`, `.../routes/admin_extras/platform.rs`, `.../routes/admin_system/**`
- `docs/developer/platform-settings.md`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-12-02 — Current: five settings tabs (platform/config/flags/communication/templates), Workers & Ops Health and sandbox sync, MT940/camt.053 reconciliation, change password, object-storage check on drills.
- 2026-12-01 — Evolution configuration and flags/policies tabs, runtime workers ops.
- 2026-11-26 — Communication tab and encrypted settings secrets.
- 2026-11-03 — Initial canonical operations part.

- 2026-12-17: Documentation audit; backup/reset copy remains imprecise for shared-cluster physical backups. Provider identity changes in Platform Settings/gateway pages are covered in the UI/route parts.
