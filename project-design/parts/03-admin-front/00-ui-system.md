---
id: admin-ui.system
title: Admin UI System
status: implemented
confidence: high
last_verified: 2026-12-28
verified_against: admin-detail-pages-remediation-2026-12-28
code:
  - packages/ui/src/**
  - packages/ui/src/tokens/**
  - packages/ui/src/inputs/PgAuthorityMatrix.tsx
  - packages/ui/src/data/PgAuthorityDiff.tsx
  - packages/ui/src/tokens/parts/authority.css
  - packages/ui/test/**
  - packages/ui/CATALOG.md
  - package.json
  - AGENTS.md
  - scripts/ui-full-sweep-audit.ts
  - scripts/generate-ui-icons.ts
  - scripts/migrate-to-pg-ui.ts
  - admin-front/vite.config.ts
  - admin-front/tsconfig.app.json
  - admin-front/src/main.ts
  - admin-front/src/App.tsx
  - admin-front/src/uiConfig.tsx
  - admin-front/src/layouts/**
  - admin-front/src/features/**
  - admin-front/src/forms/**
  - admin-front/src/tables/**
  - admin-front/src/printables/**
  - admin-front/src/components/**
  - admin-front/src/utils/**
  - admin-front/src/state/providerPolicy/index.ts
  - admin-front/src/pages/__tests__/providerIdentity.test.ts
  - packages/ui/src/data/table/TableFilters.tsx
  - admin-front/src/state/**
  - merchant-front/src/main.ts
  - merchant-front/src/App.tsx
  - merchant-front/src/uiConfig.tsx
  - merchant-front/src/layouts/**
  - merchant-front/src/features/**
  - merchant-front/src/forms/**
  - merchant-front/src/tables/**
  - merchant-front/src/components/**
  - checkout-front/src/main.ts
  - checkout-front/src/App.tsx
  - checkout-front/src/uiConfig.tsx
  - checkout-front/src/layouts/**
  - checkout-front/src/features/**
  - checkout-front/src/tables/**
  - checkout-front/src/components/**
  - fake-rails-front/src/main.ts
  - fake-rails-front/src/App.tsx
  - fake-rails-front/src/uiConfig.tsx
  - fake-rails-front/src/layouts/**
  - fake-rails-front/src/components/**
design_sources:
  - design/06-ui/portal_ui_abstraction_and_modern_fintech_redesign_2.md
  - design/06-ui/portal_ui_implementation_plan.md
  - design/06-ui/fintech_2026_vapor_ui_architecture_and_remediation_plan.md
  - design/06-ui/pg_ui_complete_component_blueprint_and_revision_plan.md
  - design/06-ui/role_and_authority_management_redesign_plan.md
tests:
  - packages/ui/test/overlays.test.tsx
  - packages/ui/test/core.test.ts
  - packages/ui/test/governanceAudit.test.ts
  - packages/ui/test/inputs-advanced.test.tsx
  - packages/ui/test/dc.test.tsx
  - packages/ui/test/table-page-swap.test.tsx
  - scripts/ui-full-sweep-audit.ts
  - tests/unit/ui-2026-polish.test.ts
  - tests/unit/frontend-security-admin.test.ts
  - tests/e2e/admin/shell.spec.ts
  - tests/e2e/admin/ui-polish.spec.ts
  - tests/e2e/admin/table-and-padding-geometry.spec.ts
  - tests/e2e/admin/table-row-context-menu.spec.ts
  - tests/e2e/admin/a11y.spec.ts
  - tests/e2e/merchant/shell.spec.ts
  - tests/e2e/checkout/pay.spec.ts
  - tests/e2e/admin/guide-reader.spec.ts
  - tests/unit/sandbox-provider-ui.test.ts
gaps:
  - GAP-084: PgAutocomplete/PgDateInput/PgMenu/PgTooltip/PgDialog/PgDrawer/PgCommandPalette use fixed-position inline panels instead of Vue Teleport because Teleport does not mount inside the Vapor `dc` render path on this rc; revisit when the runtime supports it.
  - GAP-085: DataTable/DataPage/InputFields/FiltersContainer/AuthoritiesPicker/ApiImage/CordsInputMap/Printables remain per-portal feature composites under src/{tables,forms,features,printables}; they are data-connected feature code, not UI primitives, but some logic is still copied.
  - "GAP-086: @pg/ui is consumed through the Vite/TS alias and each portal keeps its own Bun lockfile, not a hoisted root workspace."
  - Admin provider policy state (`state/providerPolicy`) is read-only reflection of `/internal/admin/provider-policy`; per-rail/test-mode UI is server-driven and no live browser journey against a real official-provider sandbox is recorded (BLOCKED_EXTERNAL).
  - Shared TableFilters translates option titles via the portal i18n catalogue (fixes Arabic option labels); admin/merchant portal sessions remain browser-storage JWTs with opt-in cookie mode checking the session-bound `x-pg-csrf` token delivered in `pg_csrf`; edge limiters use shared Redis windows when configured with bounded local fallback.
  - Fake Rails tester portal uses revocable persisted cookie/CSRF sessions, multi-user admin/tester roles with plane/merchant-scope checks, logout and durable lockout (26 unit tests, 28 mocked Playwright pass, local live-backend smoke); automated live-stack browser journeys, session pruning and full row-level merchant filtering remain open.
---

# Admin UI System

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
