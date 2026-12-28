# `@pg/ui` — 2026 Fintech Vapor component catalog

Single source of truth for every portal (`admin-front`, `merchant-front`, `checkout-front`, `fake-rails-front`).
Import everything from `@pg/ui`; import the tokens once in each portal entry:

```ts
import "@pg/ui/tokens/index.css";
```

The package is consumed through the `@pg/ui` Vite/TypeScript alias (`../packages/ui/src`) so the same source is
compiled by every portal with `vueJsx({ vapor: true })`. No portal has its own copy of a primitive.

## Conventions

- Vue 3.6 Vapor only: `dc`/`defineComponent` from `@pg/ui`, reactive getters inside the returned render closure. Use `createIf` for a reactive loading/error/content branch instead of a top-level early return.
- All props are optional unless marked required; `modelValue` + `update:modelValue` is the standard model contract.
- Vuetify-compatible spellings are accepted where pages already use them (`items`, `itemTitle`, `itemValue`,
  `variant="flat"`, `color="primary"`, `prependIcon`, `to`, `density="compact"`, `hideDetails`, `rules`).
- Every visual decision uses a `--pg-*` token. No page owns a colour or a container padding.
- Components are RTL-aware and follow `data-theme="dark"` (or `.v-theme--dark`).
- Action hierarchy: only `primary`/`danger` are filled. `tonal`, `outlined` and `secondary` are quiet outlined
  actions for Refresh/Export/Copy and page utilities; never use a filled block for a utility action. Press feedback is
  a 1 px settle (`translateY(1px)`), never a scale transform that visually shrinks the label.
- Inputs: one 1 px control border and, on focus, one 2 px monochrome outline (`--pg-border-focus`: black in light,
  white in dark, danger for errors). No blue glow, no second inner outline and no soft grey halo.
- Menus/popovers that belong to an input (autocomplete, date picker) use a flat 1 px outline with square inner rows:
  no inner padding and selected/hover rows fill the full width.
- Tables: the surrounding card is flat (no nested border/radius); the sticky action column ends with a 2 px rule and
  never casts a shadow over the rows. A table-only section uses zero body padding so the table is the surface.
- Overlay stack: the newest dialog/drawer is the topmost interactive surface. Clicking inside it must never close the
  drawer below it; dialogs assign a stack z-index and outside-click handlers use `isTopOverlay`.

## Tokens

`packages/ui/src/tokens/fintech-2026.css` — surfaces, ink, hairline borders, neutral focus ring, semantic status,
radii, shadows, spacing, control heights, typography and z-index. `layout-policy.css` owns the page/section/card/
dialog/drawer spacing and the seamless metric grid. `components.css` holds the primitive styles and the legacy
layout classes that existed before the migration.

## Provider and services

| Export | Purpose |
| :--- | :--- |
| `PgProvider` | Root host: supplies `PgUiConfig` (API client, error extractor, XLSX exporter, confirm dialog, router, copy, help button) and mounts `PgToaster`. |
| `usePgUiConfig` | Read the host services inside a component. |
| `useLocale`, `useDisplay`, `useRtl`, `useTheme` | Compatible composables used by the portals. |
| `themeMode`, `resolvedTheme`, `setThemeMode`, `toggleTheme`, `initTheme` | Shared system/light/dark theme state. |
| `showToast`, `dismissToast`, `pauseToast`, `resumeToast`, `useToasts` | Toast store. |
| `formatMoney`, `toDecimal`, `currencyPrecision` | Decimal-only money helpers (LYD = 3 decimals). |

## Layout

| Export | Notes |
| :--- | :--- |
| `PgPage` / `ScreenContainer` | Page canvas: max 1480 px, 28/36 px desktop and 20/16 px mobile padding, 28 px section rhythm. |
| `PgSection` | Title/description/actions with an optional collapsible body. |
| `PgPageHeader` / `PageHeader` | Breadcrumbs, title, badge, subtitle, action slot, an optional `meta` slot for copyable identifiers/plane badges and an optional `help` slot. The admin portal injects its contextual-help button through `PgUiConfig.helpButton`. |
| `PgCard` / `SurfaceCard` | 18/24 header, 24 body, 14/24 footer; `noPadding` for tables. |
| `PgStack`, `PgFormGrid`, `PgFormCol`, `PgCenter`, `PgDivider` | Stacks, 12-column form grid, centering, hairline divider. |
| `PgApp`, `PgAppBar`, `PgAppBarTitle`, `PgMain`, `PgNavigationDrawer` | Vapor app shell. |
| `PgList`, `PgListItem`, `PgListSubheader`, `PgExpansionPanels`, `PgTimeline` | Navigation and disclosure primitives. |
| `PgText` / `ThemedText`, `PgView` / `ThemedView` | Plain typography/layout surfaces used by existing pages. |

## Actions

| Export | Notes |
| :--- | :--- |
| `PgButton` / `VBtn` | `variant`: `primary`, `secondary`, `tonal`, `outlined`, `text`, `ghost`, `danger`, `outlined-danger`, `text-danger`; sizes `sm/md/lg`; `icon`, `prependIcon`, `appendIcon`, `loading`, `block`, `rounded`, `to`, `href`. `tonal` is a quiet outlined utility action (Refresh/Export/Copy), not a filled block; press is a 1 px settle with no label scaling. |
| `PgIcon` / `VIcon` / `AppIcon` | Inline SVG from the generated `@mdi/js` registry; `name`/`icon`, `size`, `color` token, `label`, `directional`. |
| `PgSegmentedTabs` | WAI-ARIA tablist pill track; arrow/Home/End keys. |
| `PgSpinner`, `PgProgressBar` | Accessible ring and rounded progress bar. |

## Inputs

| Export | Notes |
| :--- | :--- |
| `PgFieldShell` | Label, required mark, hint, error, counter. |
| `PgTextField` / `VTextField` | 40 px control (36 sm), single monochrome focus outline (black/light, white/dark), label/hint/error, prefix/suffix, leading/trailing icon, clear, password reveal, max length, counter, `rules`. |
| `PgTextarea` / `VTextarea` | Auto-grow textarea sharing the field shell. |
| `PgSearchInput` | Toolbar search with magnifier, clear, debounced `search`, ⌘K hint. |
| `PgAutocomplete` / `VSelect` / `VAutocomplete` / `VCombobox` | WAI-ARIA combobox: single/multi, chips, `creatable`, keyboard navigation, viewport-aware panel, no native `<select>`. |
| `PgApiAutocomplete` | Async/debounced server search using `PgUiConfig.api`. |
| `PgDateInput` / `PgDateRangeInput` / `VDateInput` | Typed `YYYY-MM-DD`, calendar grid, month jump, min/max, today, clear, range presets (`Today`, 7/30 days, this/last month, YTD). `sheet` (`"auto"` default, `true`/`"always"`, `false`/`"never"`): on phones (`PG_SHEET_MEDIA_QUERY`: ≤640 px, or a coarse pointer ≤520 px tall) the panel becomes a bottom sheet with a scrim, swipe-down grab handle, 44 px day cells, horizontal preset chips, Start/End endpoint selector (range) and full-width actions; the single input turns read-only with `inputmode="none"` so no virtual keyboard covers the calendar. Desktop popover unchanged. |
| `PgCheckbox` / `VCheckbox` | 2026 animated check, indeterminate, `variant="card"` safeguard row. |
| `PgAuthorityMatrix` | Grouped role/user authority picker. `mode="role"` grants authority bundles; `mode="user"` supports inherited-from-role provenance, direct grants and direct deny overrides. Search, level/state filters, expand/collapse, technical-key toggle, SoD warnings, optimistic `+ Added`/`− Removed` badges and escalation locks (`grantableKeys`). |
| `PgChoice` | Accessible radio/checkbox card used by exams, labs and safeguard lists. The native control lives inside the package. |
| `PgSwitch`, `PgRadioGroup`, `PgRadio` | Tactile switch and radio group. |
| `PgFileUpload` / `VFileInput` | Drag-and-drop, file pills, accept/max size validation. |
| `PgOtpInput` | Segmented one-time code boxes with paste/arrow navigation. |
| `PgCodeEditor` | Line-numbered code editor for the report/chrome JSON spec (the only sanctioned JSON textarea). |
| `PgFormField` / `FormField` | ARIA label/hint/error mirroring for composite controls. `fullWidth` makes the field span every column of a `SectionFields`/grid body (use it for tall composites such as the authority matrix). |
| `PgAuthorityMatrix` | Grouped RBAC authority matrix supporting `role` (multi-grant) and `user` (inherited role + direct + deny overrides) modes, baseline diff highlighting, search/level/state filters, SoD warnings, and `grantableKeys` anti-escalation locks. |

## Feedback

| Export | Notes |
| :--- | :--- |
| `PgAlert` / `AlertView` / `VAlert` | One alert system; `tone` maps 1:1 to `--pg-status-*`; title/message/messages/actions/closable. |
| `PgStatusBadge` / `StatusBadge` / `StatusChip` | Semantic pill with dot and the shared financial status vocabulary. |
| `PgEmptyState`, `PgStateView`, `PgLoadingScreen`, `PgSkeleton`, `PgSpinner` | Calm empty/loading/skeleton surfaces. |
| `PgToaster`, `PgToast` | Auto-dismiss (4.5 s success/info, 6.5 s warning/danger), pause on hover, stack cap 4, progress bar, action button. |

## Overlays

| Export | Notes |
| :--- | :--- |
| `PgDialog` / `VDialog` | Strict header/body/footer zones; the × lives in the header flex end and can never overlap content. Focus trap, scroll lock, Escape/overlay close. `bare` removes the dialog surface and body padding so the slot content is the only card (command palettes). |
| `PgDrawer` / `SlideOverDrawer` | Stacking slide-over with header/body/footer. Sizes are 420/560/760/960 px; record drawers may pass an explicit width (approvals 1000 px). Padding uses `--pg-space-drawer-*` (16/20 px header, 20 px body, 12/20 px footer). |
| `PgFormModal` / `FormModal` | Standard form modal with Cancel/Save and a real `<form>` submit. |
| `PgConfirmDialog` | `show(options)` service used by `showConfirm`. |
| `PgDetailsDialog` / `DetailsFieldsDialog` | Read-only detail sections with status/reference/money formatting. |
| `PgCommandPalette` | Bare 56 px search header, ESC badge and padded results list. |
| `PgMenu`, `PgTooltip` | Teleport-free fixed positioning (Vapor-safe) with viewport flip, Escape and outside close. |

## Data

| Export | Notes |
| :--- | :--- |
| `PgMetricStrip` / `MetricStrip` / `MiniStats` | One rounded KPI surface with 1 px internal separators, square child cells and no exposed gray cells. Pass `variant="supporting"` for a quiet one-line secondary-totals row (no frame, 16 px values) under the headline metrics. |
| `PgMoneyText` / `MoneyDisplay` | Tabular 3-decimal LYD / 2-decimal USD, sign colouring. |
| `PgMonoRef` / `MonoRef` | Monospace reference with one-click copy. |
| `PgDescriptionList`, `PgField`, `PgFieldsSection`, `PgSectionFields` | Key/value detail surfaces with copy and help tooltips. |
| `PgMetaPill`, `PgStatusBadge`, `PgChip` | Pills and removable chips. |
| `PgTable`, `PgApiTable`, `PgTableFilters`, `PgTableRowActions`, `PgTableHeader`, `PgTableFooter` | Shared 48 px data table, toolbar, filters, pagination, row context menu and XLSX hook. `PgApiTable` supports both the legacy `url`/`onRefresh` contract and the self-contained `endpoint`/`fetcher` contract (server search, sort, filters, page-size selection and URL state); pass `searchable={false}` for an endpoint without server-side search. |
| `PgFormChecklist`, `PgSummaryExportCard` | Maker-checker checklist and summary/export card. |
| `PgProviderBadge` / `ProviderBadge` | Unified provider identity capsule: source (`Emulated · Fake Rails` / `Official provider` / `Internal adapter` / `Unclassified provider`), environment (`Emulator` / `Provider test API` / `Provider live API`) and optional execution plane with a semantic status dot. Distinct icon and muted fintech tone per source/environment (amber for emulated, blue for official sandbox, green for official live). `variant` supports `"segmented"` (default unified hairline-divided capsule), `"subtle"` (quiet customer-facing checkout capsule) and `"pills"` (legacy separate pills). Accepts a `provider` object or flat `providerSource` / `providerEnvironment` / `executionPlane` / `family` / display-name props. |
| `PgProviderSummaryCard` / `ProviderSummaryCard` | Provider identity card with display name, badges, provenance, credential state and readiness. |
| `PgExecutionPlaneBanner` / `ExecutionPlaneBanner` | Persistent execution-plane banner. Sandbox uses the warning alert with localized text; Live uses the informational alert. Optional `onExit` renders an exit action; optional provider fields render identity badges beside the plane. |
| `normalizeProviderIdentity`, `providerLabels`, `providerDisplayName`, `providerIdentitySummary` | Tolerant provider identity normalizers and EN/AR label helpers. Missing fields stay explicitly unclassified; no inference from names, URLs, link prefixes or legacy env enums. `PROVIDER_GLOSSARY` is the canonical EN/AR vocabulary (Arabic: `محاكي · Fake Rails`, `مزوّد رسمي`, `المحاكي`, `واجهة الاختبار الرسمية للمزوّد`, `واجهة الإنتاج الرسمية للمزوّد`, `مستوى بيئة الاختبار`, `مستوى الإنتاج`). |
| `PgAuthorityDiff` | Human-readable access diff for role/user approvals: blast-radius banner, role before/after, grouped granted/revoked authorities, direct deny changes, governance fields and SoD warnings. |
| `JsonDiffViewer`, `JsonValueList`, `JsonValueCell` | Human-readable RFC-6902/compare/payload diffs. |
| `PgAuthorityDiff` | Visualizes authority and role changes between two RBAC snapshots (added, denied/removed, inherited via roles, and SoD flags) for approval drawers and pre-submit previews. |

## Patterns

| Export | Notes |
| :--- | :--- |
| `PgThemeMenu`, `PgThemeLanguageControls` | System/Light/Dark menu and language switcher. |

## Governance

```bash
bun run ui:audit          # zero raw controls / shim imports / page hex / container padding
bun run ui:test           # package unit tests
bun run ui:typecheck      # Vapor component typecheck
bun run ui:icons:check    # generated icon registry is current
```

`packages/ui/src/testing/governanceAudit.ts` holds the pure rules used by the CLI gate and the tests. See the root
`AGENTS.md` UI policy before adding a component.

### Vapor authoring note

`v-slots` must be an object literal with the children outside it. A conditional expression
(`v-slots={flag ? { headerActions: () => ... } : undefined}`) drops the default slot and renders an empty card.
Put the condition inside the slot value instead: `v-slots={{ headerActions: () => (flag ? <X /> : null) }}`.
The UI-20 governance rule rejects the broken form.

## 2026-12-27 Payment link options

PgTextField supports the native `type="datetime-local"` picker. For dependent PgApiAutocomplete fields, change `sourceKey` with the parent selection to cancel pending searches and clear cached options. Reset the bound selection in the parent.

### PgProvider locale changes

Use `<PgProvider preserveOnLocaleChange>` for hosts such as checkout that must preserve an in-progress form or embedded provider. Bind all labels reactively. The default remains a keyed locale remount for portals with cached navigation labels.
