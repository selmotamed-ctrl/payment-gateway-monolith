<!-- GENERATED FILE. Edit project-design/parts/** instead. Do not hand-edit this file. -->

# admin-front blueprint

Generated from: `admin-ui.system`, `admin-ui.routes`, `admin-ui.tables`, `admin-ui.guide`, `admin-ui.help`, `admin-ui.operations`.

## Admin UI System

> Status: `partial` · Last verified: 2026-11-28

> **Historical note.** Sections 1-18 below describe the pre-2026-11-27 vael-ui compatibility shim and the
> components that used it. They are retained for history. Section 19 is the current architecture: every
> primitive and token lives in `packages/ui` (`@pg/ui`), and the shim, local primitive directories and drifted
> stylesheets are deleted.

# Admin UI System

## 1. Purpose and scope

> **Historical baseline (superseded 2026-11-27):** sections 1-18 record the Vuetify-era and vael-ui-shim iterations. The current implementation is §19: one `@pg/ui` package, no compatibility shim. References to Vuetify files, per-portal theme configuration, `components/vael/VuetifyShim.tsx`, `fintech-minimal.css`, `vael-shim.css` and `vael-theme.css` describe that history; those files no longer exist.

This part owns the design system and shell used by `admin-front`: visual tokens, self-hosted fonts, vael-ui provider and `--pg-*` theme bridge, the 13 required UI primitives and their extras, the 248 px navigation drawer and 56 px app bar, the split-screen authentication layout, and the cross-workspace rollout rules.

It does not own page-specific business logic, route authority decisions, table data contracts, or the guide content. Those are covered by `01-route-and-page-catalog.md`, `02-tables-filters-exports.md`, and `03-guide-and-academy.md`. It also does not replace the per-service rendering rules in the merchant and checkout parts.

The system is shared by four Vue 3 + Vuetify 3 TSX applications at different levels of adoption:

| Workspace | Adoption |
| :--- | :--- |
| `admin-front` | Full reference implementation: tokens, fonts, primitives, shell, table surface, compliance gate. |
| `merchant-front` | Mirrors tokens, fonts, Vuetify defaults, primitives, table surface, and the 248/56 shell with merchant navigation. |
| `checkout-front` | Uses tokens, fonts, Vuetify defaults, and a focused payer layout; it does not use the admin shell or the full navigation system. |
| `fake-rails-front` | Partial rollout: fonts, tokens, UI primitives, tables, row actions, and `SectionFields` exist, but it keeps its own portal/hosted layouts and is outside the admin compliance test. |

## 2. Design intent (extracted and synthesized from ./design)

The historical UI design starts from an anti-"AI-generated UI" premise. The target is a restrained fintech back office: a neutral canvas, hairline borders, flat surfaces, tabular numerals, a single semantic status dot or primary action, and no decorative gradients or stacked card shadows.

The key intent from `design/90-archive/superseded-ui/portal_ui_abstraction_and_modern_fintech_redesign.md` and `design/06-ui/portal_ui_abstraction_and_modern_fintech_redesign_2.md` is:

1. **Neutral architectural canvas.** Light background `#F8FAFC`, surface `#FFFFFF`, dark background `#09090B`, dark surface `#121215`. Color is reserved for semantic signals.
2. **Typography with a purpose.** Plus Jakarta Sans for Latin/LTR, Cairo for Arabic/RTL, and JetBrains Mono for references, UUIDs, hashes, and money-adjacent technical strings. All fonts are self-hosted; no CDN is required.
3. **Compact, flat Vuetify defaults.** Ripple off, cards flat and rounded, buttons 36 px with no text transform, inputs outlined/compact with automatic detail hiding, and a restrained dialog scrim.
4. **A precision shell.** A 248 px permanent drawer on desktop, a 56 px flat app bar, keycap-style active navigation, collapsible section groups, breadcrumbs, a global search entry point, help entry point, theme/locale controls, and an operator identity card.
5. **A split-screen auth surface.** Institutional brand and security posture on one side; the login panel on the other.
6. **A primitive layer instead of page-level Vuetify soup.** Pages compose `PageHeader`, `StatusBadge`, `MoneyDisplay`, `MonoRef`, `MetricStrip`, `SurfaceCard`, `FormModal`, `FormField`, `SlideOverDrawer`, `DescriptionList`, `SegmentedTabs`, `EmptyState`, and `JsonDiffViewer`. The unified table surface is the fourteenth deliverable even though the design prose sometimes calls it a fourteenth primitive.
7. **Disciplined tables.** 40 px single-line rows, no rainbow row tints, one primary row action plus an overflow menu, a sticky action column, a row-level right-click/`Shift+F10` context menu that reuses the same action model, collapsible filters, and XLSX export through the shared pipeline.
8. **No global scaling transform.** A previous whole-app `transform: scale(0.9)` caused fixed-position and RTL problems and was removed. The old `SCALING_FEATURE.md` files were deleted; do not reintroduce them.

The implementation plan records one correction to the design prose: the blueprint says "14 primitives" but names 13 components. The 13 named exports plus the unified table surface are the actual contract checked by the compliance test.

## 3. As-built architecture

### 3.1 Tokens and global styles

`admin-front/src/styles/fintech-minimal.css` is the canonical token sheet. It defines:

- Canvas, surface, hover, active, and glass backgrounds.
- Primary, secondary, muted, and faint ink colors.
- Subtle, strong, and focus borders.
- Primary and interactive accents.
- Success, warning, danger, info, and neutral status backgrounds, text, borders, and dots.
- Radii from 4 px to 10 px and low-spread shadows.
- Explicit screen, card, table toolbar, filter, chip, and footer padding tokens.
- Sans LTR, sans RTL, and monospace font-family tokens.

`admin-front/src/styles/globals/app.scss` supplies shared application behavior and selectors such as `.pg-skip-link`, focused main content, `hoverable` helpers, and the comment documenting the removed global transform. `admin-front/src/styles/command-palette.css` styles the global search palette. `admin-front/src/styles/settings.scss` is the Vuetify Sass entry point.

The same token sheet and font assets are mirrored in `merchant-front`, `checkout-front`, and `fake-rails-front`.

### 3.2 Fonts

`src/assets/fonts/fonts.css` registers self-hosted families:

| Family | Role | Weights present |
| :--- | :--- | :--- |
| Plus Jakarta Sans | Latin/LTR UI | 200-800 normal and italic |
| Cairo | Arabic/RTL UI | 200-900 normal |
| JetBrains Mono | References, code, technical strings | 400-700 |

No external font request is required. `tests/e2e/admin/a11y.spec.ts` and the shell tests cover rendered accessibility and layout rather than font network loading.

### 3.3 Vuetify theme and defaults

The pre-migration baseline used `admin-front/src/plugins/vuetify.ts` for Vuetify configuration; the current implementation uses `components/vael/VaelProvider.tsx` plus `styles/vael-theme.css`.

- Light theme: background `#F8FAFC`, surface `#FFFFFF`, primary `#0F172A`, secondary/accent/info `#2563EB`, success `#16A34A`, warning `#D97706`, error `#DC2626`.
- Dark theme: background `#09090B`, surface `#121215`, primary `#F8FAFC`, secondary/accent/info `#3B82F6`, success `#22C55E`, warning `#F59E0B`, error `#EF4444`.
- Locale: Arabic is RTL, English is LTR; fallback is English; the adapter is `adaptedLocale`.
- Icons: MDI default set plus the custom `i` set and aliases from `src/utils/iconSet`.
- Global defaults: ripple off.
- Component defaults: flat cards with `rounded: "lg"`; 36 px, `rounded: "md"`, no-transform buttons; outlined compact text fields/selects/autocompletes/textareas/comboboxes with `hideDetails: "auto"`; small rounded chips; a `rgba(15, 23, 42, 0.45)` dialog scrim.
- `VDateInput` receives an outlined default through the blueprint defaults block.

Theme mode is `system | light | dark`. `utils/theme` resolves the persisted mode (localStorage `theme`; absent means `system`) against `prefers-color-scheme`; `state/theme` applies it to Vuetify, listens to `matchMedia` changes while in `system` mode, and syncs across tabs. `plugins/vuetify.ts` uses `initialTheme()` for `defaultTheme` and `main.ts` calls `initTheme()` before mount, so every route (including the login page) starts in the operating-system theme with no light flash. `ThemeMenu` is the explicit three-option menu (System, Light, Dark) used by the shell, the auth layout and the merchant landing header; the old `toggleTheme` remains as a compatibility cycle (system -> light -> dark).

### 3.4 Primitives and extras

`packages/ui/src/index.ts` is the primitive barrel. The compliance test requires these 13 named exports:

| Primitive | Responsibility |
| :--- | :--- |
| `PageHeader` | Page title, subtitle, badge, breadcrumbs, optional actions/end slot; also defines help props that are currently unused by pages. |
| `StatusBadge` | Human-readable status pill with semantic tone and optional dot; centralizes status formatting and tone inference. |
| `MoneyDisplay` | Decimal-safe money rendering with currency, size, sign, and tabular formatting. |
| `MonoRef` | Monospace reference/UUID/hash display with copy affordance. |
| `MetricStrip` | Compact KPI strip used on dashboards and operational pages. |
| `SurfaceCard` | Flat hairline card with padding/title slots; `SurfaceCardText` is its body extra. |
| `FormModal` | Standard modal shell with title, body, footer, submit/loading/error behavior. |
| `FormField` | Static label, hint, error, required marker, and maker-checker hint wrapper. |
| `SlideOverDrawer` | Right/end slide-over shell used for details and contextual help. Open drawers keep a module-level stack and take a z-index from their position in it (base 1100, step 4, below Vuetify dialogs/menus), so the drawer opened last is always on top even when it is an always-mounted sibling of its parent (Vuetify otherwise gives earlier-registered items the higher z-index). |
| `AccountLinesTable` (`components/ledger`) | Server-paginated posting lines of one GL account with side/reference-type/date filters, search and totals of the filtered set; used by the wallet statement and the GL account drawer (`financeGlAccountLines`, `walletStatement`). |
| `DescriptionList` | Label/value lists with money, mono, and column options. |
| `SegmentedTabs` | Compact tab switch used for periods, roles, languages, and modes. |
| `EmptyState` | Empty/error-adjacent illustration-free state block. |
| `JsonDiffViewer` | Structured JSON patch/diff presentation. |

Additional exported primitives/extras are `SurfaceCardText`, `MetaPill`, `FormChecklist`, and `SummaryExportCard`. Legacy wrappers `StatusChip` and `MoneyText` remain as compatibility shims over `StatusBadge` and `MoneyDisplay`.

`src/components/ui/__tests__/ui-abstraction-compliance.test.ts` is the UI compliance gate. It asserts the required exports, absence of unlayered universal padding/margin resets, no rainbow row backgrounds, presence of `TableRowActions`, no raw `VDialog`/`VChip`/`VCard` in route pages, `PageHeader` usage on standard route pages, no gradients in the table/header/card system, and the v2 `SectionFields`, `ScreenContainer`, and `.pg-table-card` classes.

### 3.5 Shell

`admin-front/src/layouts/default.tsx` implements the authenticated shell:

- A skip link targeting `#pg-main-content`.
- A 56 px flat app bar with menu toggle, brand, breadcrumbs, live ledger invariant pill (for `profit.read` or `liquidity.read`), global search trigger (`Ctrl+K`/`Cmd+K`), help button, theme mode menu (System/Light/Dark), language menu, and user menu.
- A 248 px `PgNavigationDrawer`, permanent on desktop and temporary below the compact breakpoint. It contains the brand lockup (28 px mark, one-line 13.5 px wordmark with ellipsis, and a meta row with the "Admin Back Office" subtitle plus a small `LAN` environment badge), guide search pill (`Ctrl+Shift+K`/`Cmd+Shift+K`), collapsible navigation sections, and an operator card with role and maker/checker dots. The badge sits on the meta row rather than beside the wordmark so the title never has to compete for the remaining width.
- Route progress bar, focused `VMain`, global search palette (`Ctrl+K` on every route, including the guide), guide search modal (`Ctrl+Shift+K` on every route), and contextual help drawer.
- The `?` key opens help when the user is not typing in an input; `Escape` closes the topmost overlay.

`admin-front/src/layouts/sections.tsx` owns the visible navigation groups and both `routesAuthorities` and `routesRoles`. The shell hides a section when every route in it is hidden, so an empty group header never renders.

`merchant-front/src/layouts/default.tsx` mirrors the 248/56 geometry with merchant navigation, guide search, help, locale buttons, and an operator card. `checkout-front/src/layouts/checkout.tsx` is intentionally a single focused payer column, not the admin shell.

### 3.6 Authentication layout

`admin-front/src/layouts/auth.tsx` implements a split-screen institutional layout:

- Brand mark, platform name, and "Admin Back Office" subtitle.
- Security posture heading and explanatory copy.
- Three posture badges: TLS 1.3 mTLS Verified, AES-256-GCM Hardware Vault, Four-Eyes Governance.
- A live status line.
- A main panel slot for the login form.

The auth shell also carries the three-mode theme menu in its top-right corner. `initTheme()` runs before mount and `plugins/vuetify.ts` uses `initialTheme()`, so the login page follows the OS theme on first paint and tracks OS changes while in System mode.

The auth shell is presentation only. Authentication, MFA, and session authority enforcement live in the edge and core services.

### 3.7 Fake Rails rollout

`fake-rails-front` is an optional deploy target. The deploy engine only builds and serves it when `FAKE_RAILS_ENABLED` is true, with a production guard (`FAKE_RAILS_ALLOW_IN_PRODUCTION`) and required SSH/certificate/credential settings.

Its UI rollout is partial by design:

- Fonts, token sheet, `components/ui` primitives, table components, row actions, and `SectionFields` are present.
- It uses `layouts/portal.tsx` and `layouts/hosted.tsx`, not the admin 248/56 shell.
- It has no admin route, admin guide, academy, or admin authority model.
- The admin compliance test does not scan it, so the anti-slop and primitive rules are not automatically enforced there.
- Admin users do not control Fake Rails from the admin portal; seeded rails appear as ordinary catalog records.

### 3.8 Removed app scaling and stale files

The application no longer applies a global `transform: scale()` to `#app`. The removal is documented in `admin-front/src/styles/globals/app.scss` and checked by `tests/e2e/admin/shell.spec.ts`, `tests/e2e/merchant/shell.spec.ts`, and `tests/e2e/checkout/pay.spec.ts`, which assert that the computed transform is `none`.

However, the stale files are still physically present:

- `admin-front/src/styles/README.md`
- `merchant-front/src/styles/README.md`
- `checkout-front/src/styles/README.md`

`scripts/project-design/check.ts` explicitly fails while these files exist. The files still claim a current app-scaling feature and contain unrelated scratch notes. This is a documentation/cleanup gap, not current behavior.

## 4. Contracts and invariants

1. **Token names are stable.** Pages should consume `--pg-*` tokens rather than hard-coded colors.
2. **No global #app transform.** No scale/zoom transform may be reintroduced on the application root.
3. **Shell geometry is 248/56.** The admin and merchant desktop drawer is 248 px wide; the app bar is 56 px high.
4. **The 13 named primitives must remain exported** from `src/components/ui/index.ts`, and the unified table surface must remain under `src/components/Table`.
5. **Standard route pages use `PageHeader`.** Public/login/not-found pages are excluded from the compliance scan.
6. **Route pages do not use raw `VDialog`, `VChip`, or `VCard`.** They compose primitives instead. Component-level files may use Vuetify internally.
7. **Action columns do not stack multiple `VBtn` elements.** They use one primary action plus `TableRowActions` overflow items.
8. **Checklist flags are runtime-config controlled.** `areChecklistsVisible()` reads `window.__PG_RUNTIME_CONFIG__.showChecklists`, then the legacy `showSnapshotExportChecklist`, then `VITE_SHOW_CHECKLISTS`, then the legacy Vite alias, defaulting to true. `areHelpPanelsVisible()` reads `showHelpPanels`, then `VITE_SHOW_HELP_PANELS`, defaulting to true.
9. **Deploy is the source of truth for admin visibility.** `deploy/deploy.ts` writes both build-time Vite values and `runtime-config.js`; runtime values take precedence.
10. **English and Arabic catalogues stay in sync.** The UI is RTL-aware and uses Vuetify's locale adapter plus the app catalogue.

## 5. Data / API / config / deployment surface

| Surface | Location |
| :--- | :--- |
| vael-ui provider | `packages/ui/src/provider/PgProvider.tsx`, `packages/ui/src/provider/PgProvider.tsx`, `packages/ui/src/provider/PgProvider.tsx` |
| Tokens | `*/src/styles/fintech-minimal.css` |
| Global styles | `*/src/styles/globals/app.scss`, `admin-front/src/styles/command-palette.css` |
| Fonts | `*/src/assets/fonts/fonts.css` and the adjacent font files |
| Primitives | `packages/ui/src/**` |
| Tables | `*/src/components/Table/**` |
| Shells | `admin-front/src/layouts/default.tsx`, `merchant-front/src/layouts/default.tsx`, `checkout-front/src/layouts/checkout.tsx` |
| Auth layout | `admin-front/src/layouts/auth.tsx` |
| Compliance test | `packages/ui/test/governanceAudit.test.ts` |
| Deploy flags | `ADMIN_SHOW_CHECKLISTS`, `ADMIN_SHOW_SNAPSHOT_EXPORT_CHECKLIST`, `ADMIN_SHOW_HELP_PANELS`, `FAKE_RAILS_ENABLED`, `FAKE_RAILS_ALLOW_IN_PRODUCTION` |

## 6. Operational usage

- Adding a page: use `ScreenContainer`, `PageHeader`, and the relevant primitives; add a table config only if the page uses the shared table server mode; add a route and navigation entry separately.
- Adding a status: use `StatusBadge` and keep the tone mapping centralized.
- Rendering money: use `MoneyDisplay`/`MoneyText` or decimal-backed utilities; never format money with floating point.
- Adding a drawer/modal: use `SlideOverDrawer`/`FormModal` so focus, padding, and footer behavior stay consistent.
- Totals rows go in a `<tfoot>` of a `.pg-unified-table`/`.pg-table-card` table: the shared stylesheet gives them the body-row padding, edge insets and a top rule (before 2026-11-07 a `tfoot` had no padding and its label touched the table border).
- Changing the theme: edit `styles/vael-theme.css` / `state/theme.ts` and the `--pg-*` tokens together; do not add page-local hard-coded palettes.
- Learning surfaces: the Guide (`styles/guide.css`) and the Academy (`styles/academy/*.css`, see `03-guide-and-academy.md` §7.6) are built from these primitives and tokens. A feature area may add its own stylesheet under `src/styles/` imported from `main.ts`, but must not inject runtime `<style>` blocks, introduce a second palette, or cap the page width below the `ScreenContainer`; only reading text takes a measure (75 ch).
- Deploy-time visibility: set `ADMIN_SHOW_CHECKLISTS` and `ADMIN_SHOW_HELP_PANELS` in `deploy.env`; the deploy engine writes `runtime-config.js`. Rebuilding the SPA is not required for the runtime flags to change.

## 7. Status and deviations

### Implemented

- Admin, merchant, checkout, and partial Fake Rails token/font rollout.
- Vuetify theme, defaults, RTL locale, and MDI/custom icon setup.
- 248/56 admin and merchant shells with responsive temporary drawers.
- Split-screen admin auth layout.
- 13 required primitives plus `SurfaceCardText`, `MetaPill`, `FormChecklist`, and `SummaryExportCard`.
- Compliance test enforcing primitive usage, no raw page-level dialog/chip/card, no gradients, no universal reset, and table/action discipline.
- Removal of the global app-scaling transform.
- Runtime checklist/help-panel flags written by deploy.

### Partial

- Fake Rails UI adoption is partial and not compliance-tested.
- The 13-primitive layer is copied per workspace rather than shared as a package; merchant and checkout copies can drift.
- The design prose inconsistently calls the table surface a fourteenth primitive; the code treats it as a separate table subsystem.

### Missing / deferred

- No shared component package or generated primitive sync.
- No automated visual regression suite for the token system.
- No in-repo enforcement of the 13 exports for Fake Rails.

### Known bugs / risks

- **Documentation gap:** `SCALING_FEATURE.md` and `notes.md` were removed; the check script now fails if they are reintroduced.
- **Documentation gap:** the design blueprint says 14 primitives; the actual contract is 13 named exports plus the table surface.
- **Delivery risk:** per-workspace copies of primitives/tokens require manual synchronization.
- **Delivery risk:** Fake Rails can diverge because the admin compliance gate does not scan it.

## 8. Verification and tests

- `cd admin-front && bun run test:unit` runs the Bun content tests and Vitest, including `src/components/ui/__tests__/ui-abstraction-compliance.test.ts`.
- `tests/e2e/admin/shell.spec.ts` checks shell geometry, drawer behavior, RTL, theme toggling, navigation rendering, overflow, and the removed scaling transform.
- `tests/e2e/admin/table-and-padding-geometry.spec.ts` checks v2 table row/action/filter geometry.
- `tests/e2e/admin/a11y.spec.ts` checks accessibility basics.
- `tests/e2e/merchant/shell.spec.ts` checks the mirrored merchant shell and the removed scaling transform.
- `tests/e2e/checkout/pay.spec.ts` checks the payer surface and the removed scaling transform.

These are browser or unit checks; they do not require PostgreSQL or Redis.

## 9. Source references

### Old design sections

- `design/90-archive/superseded-ui/portal_ui_abstraction_and_modern_fintech_redesign.md` — v1 token system, primitive catalogue, shell and page map.
- `design/06-ui/portal_ui_abstraction_and_modern_fintech_redesign_2.md` — v2 geometry, tables, filters, padding, and anti-reset rules.
- `design/06-ui/portal_ui_implementation_plan.md` — as-built rollout and the 13-vs-14 primitive correction.

### Code paths

- `packages/ui/src/provider/PgProvider.tsx`
- `admin-front/src/styles/fintech-minimal.css`
- `admin-front/src/styles/globals/app.scss`
- `admin-front/src/assets/fonts/fonts.css`
- `admin-front/src/layouts/default.tsx`
- `admin-front/src/layouts/auth.tsx`
- `admin-front/src/layouts/sections.tsx`
- `packages/ui/src/index.ts`
- `packages/ui/test/governanceAudit.test.ts`
- `admin-front/src/constants/env/index.ts`
- `deploy/deploy.ts`
- `packages/ui/src/**`

### Generated appendices

- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/api-route-matrix.md`

## 10. Change history

- 2026-11-09 — Added system/light/dark theme modes across all four portals: `utils/theme` + `state/theme` resolve the persisted mode against `prefers-color-scheme`, `initialTheme()`/`initTheme()` apply it before mount (login included), a live `matchMedia` listener follows OS changes in System mode, and the explicit `ThemeMenu` replaces the light/dark toggle in the shell, auth layout and merchant landing. See `TRACKER.md`.
- 2026-11-03 — Initial canonical part created from the v1/v2 UI designs and working-tree code. Records the 13-primitive contract, 248/56 shell, Fake Rails partial rollout, removed app scaling, and the still-present stale files.

## Security hardening (2026-11-05)

- Blob previews whitelist png/jpeg/pdf and open with `noopener`; `ApiImage` renders raster images only; `resolveUploadPathWithMat` was removed.
- `console.log` is gated through `utils/devLog.ts` (DEV builds only).
- A fresh clone should `cp .env.example .env`; the real `.env` is no longer tracked.
- Catalogue keys added (EN and AR): "This file type cannot be previewed." and the full-backup confirmation text.
- **Logout and cookie sessions (GAP-019, RESOLVED).** The user store logout calls `POST v1/admin/auth/logout` (`urlsMap.authLogout`) through `revokeServerSession` (best effort, never throws) and always clears the local session. `utils/security/sessionToken.ts` handles the cookie mode: a login payload with `sessionCookie: true` is kept as the non-secret `cookie-session` sentinel and requests send `X-Pg-Csrf: 1` instead of a bearer token.
- **XLSX 0.20.3 (GAP-029).** `xlsx` is pinned to `https://cdn.sheetjs.com/xlsx-0.20.3/xlsx-0.20.3.tgz` (the maintained SheetJS build; the npm registry copy 0.18.5 is vulnerable) and `@types/xlsx` was dropped. The shared XLSX pipeline is unchanged. `@prisma/client` is still listed in `admin-front/package.json` although nothing imports it (residual).

## No raw operational JSON; structured builders (2026-11-06)

**Rule:** operational data is never shown as `JSON.stringify`/`<pre>`, and never edited in a JSON textarea. Allowed exceptions: raw HTTP wire traces (`gateways/ai-import`, the step/webhook trace blocks of `operator-cases/[id]`), data exports (`audit-logs` CSV/XLSX columns, the platform-settings backup file), and plain-text message bodies (rail instructions, notification template body, restore reason).

- **`JsonDiffViewer`** (rewritten) takes `diff: unknown`: an RFC-6902 array, `{operations}`, `{before, after}` or a plain payload (`DRAFT_AML_RULE`, `CREATE_ADJUSTMENT`...). The pure model `components/ui/jsonDiffModel.ts` humanises paths (`/payoutBankDetailsJson/iban` -> "Payout Bank Details · IBAN"), flattens nested objects to sub-rows, classifies money keys (`*Amount|*Ceiling|*Fee|*Balance|*Volume` -> `MoneyDisplay`), status strings (`StatusBadge`), lists (chips) and dates. `JsonValueCell`/`JsonValueList` render the same values as key/value rows. `components/JsonPatchDiff` is now a thin wrapper.
- **`summarizeAuditChange(before, after)`** (`utils/auditSummary.ts`) returns the humanised labels of the changed top-level keys (ignoring identical values and timestamps); `components/AuditChangeChips.tsx` shows up to 3 chips plus "+N more" in the audit-log table, Merchant 360 and the case timeline.
- **Builders** (`components/builders/**`, each with a pure model under `builders/model/` and unit tests): `CostModelBuilder` (+`formatCostModel`: `1.25% + 0.500 LYD (min…, max…)`), `RouteScopeBuilder` + `MismatchPolicyBuilder` (`tolerance_amount`, the only key the settlement engine reads), `MaintenanceWindowsBuilder` (absolute UTC `start`/`end`; a route is hidden while `start <= now < end`), `ParserConfigBuilder`/`ColumnMappingBadges` (statement sources), `AmlParamsBuilder`/summaries (7 rule types; `scope` is edited as a structured tree and the UI states that the engine does not evaluate it), `PlatformSettingTypedEditor` + `SettingValueView` (typed editors for the decision register OD-1..OD-11 and the policy keys; unknown keys fall back to a structured tree editor that preserves them), `LogoAssetPicker`, `ChipListInput`, `OptionChips`, `RepeatableRows`, `KeyValueSummary`, `StructuredValueEditor`. Every builder round-trips unknown keys losslessly. The Platform Settings workspace (`pages/settings/platform/**`) adds a pure catalog/search model (`builders/model/settingsCatalog.ts`, `settingsSearch.ts`): sections, lifecycle/status badges, reader/effect/risk metadata, effective/scheduled version selection, unconfigured and unregistered states, Arabic-aware search and a compact row + detail drawer. Every catalog field has a hint; unknown keys are shown as unregistered instead of being silently treated as understood.
- **Commission tiers:** `CommissionTiersEditor` (`pages/finance/pricing/components`) edits `{ upTo, flat, percent }` (percent is a fraction) and is shown for TIERED only (the calculator ignores tiers for FLAT/PERCENTAGE/HYBRID). The create form also carries min/max fee, fee bearer, rounding mode and optional merchant/application scope.
- **Shared drawers** (`components/ledger/JournalEntryDrawer`, `GlAccountDrawer`; `pages/merchants/components/WalletDetailDrawer`, `ApplicationDetailDrawer`) are opened by an id prop (`null` = closed) and emit `close`/`changed`. Governed actions share `ReasonModal` (>=10 characters) and a 202 handler that explains "submitted for approval" and links to `/approvals`.
- **i18n slices:** `constants/i18n/{commerce,ledgerOps,forms,builders}.ts` are merged by `plugins/i18n.ts` after the main catalogue; each new string has an `[English, Arabic]` pair and unit tests assert EN/AR sync. Table filter configs live in `components/Table/registry/{commerce,ledgerOps,forms}.ts` and are spread into `tableRegistry`.
- Compliance gate (`components/ui/__tests__/ui-abstraction-compliance.test.ts`): every standard route page uses `PageHeader` (helper components belong in `components/` subfolders), no raw `VCard`/`VDialog`/`VChip`.

## Remediation round 2 (2026-11-08): bundle size and translation gate

- **Lazy heavy chunks (GAP-060).** `utils/xlsx` is a lazy facade (the exceljs/xlsx chunk loads on the first export click) and charts load through `components/EChart/lazy.tsx` (`defineAsyncComponent`); `tests/unit/admin-bundle-lazy.test.ts` fails if the dashboard, profitability page, gateway health drawer or table header import the heavy libraries statically.
- **Translation gate (GAP-061).** `tests/unit/i18n-catalogue.test.ts` (scanner `tests/unit/helpers/i18nScan.ts`) fails on a literal `t()` key with no catalogue entry that is not in the shrink-only baselines `tests/unit/fixtures/i18n-missing-*.json`, and on a key whose Arabic value conflicts across catalogue files (the last spread silently won). The 18 conflicts were resolved; the existing missing keys stay in the baselines and are filled over time (`UPDATE_I18N_BASELINE=1` rewrites a baseline after a fix).

## Dark teleported overlays (2026-11-10)

Vuetify teleports dialogs, menus and drawers under a `.v-overlay__content` / `.v-navigation-drawer` element that receives the theme class and CSS variables but not a base text color. Custom surface components (`FormModal`, `SlideOverDrawer`, SafeguardDialog, the guide search surface, and any raw dialog content) therefore inherited the body's black text while sitting on the dark surface. `fintech-minimal.css` now sets `color: rgb(var(--v-theme-on-surface))` on `.v-overlay__content` and `.v-navigation-drawer__content`; component-specific text colors and status tones still override it. The same rule is mirrored in the merchant, checkout and Fake Rails portals, and `tests/unit/dark-overlay-colors.test.ts` guards all four stylesheets.

## Object & Asset Storage page

`/system/object-storage` (`pages/system/object-storage/index.tsx`) uses the shared
`ScreenContainer`, `PageHeader`, `MetricStrip`, `SegmentedTabs`, `SurfaceCard`,
`ApiTable` (with the built-in `TableFilters` toolbar), `TableRowActions`,
`SlideOverDrawer`, `DescriptionList` and `FormModal` primitives. The root uses
the standard 18 px section gap, the table cards are the `ApiTable` surfaces
(no nested `SurfaceCard`), and the page-header end slot carries the object,
quarantine and legal-hold summary badges beside Refresh. It has four tabs:
cluster/daemon health with maintenance jobs in a titled `SurfaceCard` and the
result in the shared `.pg-code-block`; object explorer with active locks;
quarantine/AV queue; and the access audit trail. Authority-gated actions:
`system:storage:read` (view), `system:storage:admin`
(maintenance/rewrap/GC/scrub/AV scan), `system:storage:legal-hold`
(place/lift hold with a written reason).

## 18. vael-ui Vapor migration (2026-11-26)

The four portals now run on the **vael-ui Vapor** UI layer. The branch `vael-ui-migration` starts from the `vapor-migration` TSX/Vapor baseline and replaces Vuetify end to end:

- **Runtime:** `vue@3.6.0-rc.16`, `vue-jsx@3.3.0-rc.7` (`vapor: true`), Vue Router `5.5.2` (Vapor router), `vael-ui@0.5.8` (imports only from `vael-ui/vapor`), `vael-form@0.0.3` and `@mdi/js@7.4.47`. `vuetify`, `vite-plugin-vuetify`, `@mdi/font` and `vue-echarts` are removed from every workspace; `vaporInteropPlugin` is no longer installed.
- **Provider:** each portal mounts `components/vael/VaelProvider.tsx` → `ConfigProvider` with the `--pg-*` theme bridge, `locale`, and the `Toaster`, `TooltipHost`, `DialogHost` and `PopoverHost` hosts.
- **Compatibility layer:** `components/vael/VuetifyShim.tsx` exports the Vuetify component names used by the existing pages (`VBtn`, `VTextField`, `VSelect`, `VAlert`, `VTable` shells, `VApp`, `VNavigationDrawer`, …) and renders vael-ui Vapor primitives. This is the strangler seam: a page can keep its JSX names while the implementation and dependency graph are vael-ui. Renaming the remaining shim tags to vael-ui names is a follow-up cleanup, not a runtime dependency.
- **Icons:** `scripts/generate-frontend-icons.ts` scans the source for `mdi-*` names and generates a per-portal `AppIcon/icons.generated.ts` from `@mdi/js` (238 admin, 138 merchant, 52 checkout, 35 Fake Rails). `AppIcon` renders inline SVG and supports RTL `directional` glyphs. The MDI webfont is gone.
- **Charts:** `components/EChart/index.tsx` owns an ECharts instance from a Vapor DOM ref (`echarts.init`, `setOption`, `ResizeObserver`, `dispose`); `EChart/lazy.tsx` preserves the lazy 600 kB chunk. `vue-echarts` is gone.
- **Composables:** `utils/vael-compat.ts` provides `useLocale` (vue-i18n singleton), `useDisplay` (matchMedia breakpoints), `useTheme` (the `--pg-*` palette) and `useRtl`; `utils/vuetify-compat.ts` is a re-export for the existing imports.
- **CSS:** `styles/vael-theme.css` maps `--pg-*` onto `--ui-*`; `styles/vael-shim.css` supplies the grid shell, drawer/table/list surfaces and compact native-control fallbacks; `[data-theme="dark"]` replaces `.v-theme--dark` and `state/theme` sets both the root attribute and the `.v-application` compatibility class.
- **Forms:** login is fully on `vael-form` (`useForm` + `validator`, `Field`, `Input`, `PasswordInput`, `OtpInput`, `Button`, `Message`). `FormField` and `FormModal` remain the primitives used by the rest of the portal; they render vael-ui `Field`/`Dialog`. The remaining page/modal forms still use their existing `rules` maps through the shim inputs. Converting every form to `useForm`/`Field` is the remaining form workstream (see GAP-2026-11-26-UI-01).
- **Verification:** admin Playwright 79 passed / 11 live skips, merchant 22 passed, checkout 7 passed; all four portals type-check and build; admin Vitest 48 and merchant content 23 pass. The admin suite covers shell geometry, RTL, themes, tables, inline filters, row context menus, wallet/GL drawers, approvals/safeguard checklists, guide context/reader, object storage and backups.

Known residuals: the shim tag names still read as Vuetify in JSX; all forms are not yet on `vael-form`; and the native `select`/checkbox fallbacks trade vael-ui search/motion for deterministic form behavior while the field adapters are completed. These are tracked as `GAP-2026-11-26-UI-01` and `GAP-2026-11-26-UI-02`.

### 18.1 Master integration (2026-11-26)

`master` (email-primary communication, email/Google merchant auth, the human-readable Platform Settings workspace, and the Applications & Channels API-token surface) was merged into `vael-ui-migration` and every new surface was migrated to the vael/Vapor layer rather than reintroducing Vuetify:

- **New pages/components:** the admin settings workspace (`pages/settings/platform/components/{CommunicationTab,NewSettingDrawer,SettingDetailDrawer,SettingRow,SettingsHealthStrip,SettingsSectionNav}.tsx`), admin forgot/reset-password pages, merchant forgot/reset-password, verify-email, Google-finish and `components/communication/MaintenanceScreen.tsx` now import `dc`/`defineComponent` from `@/utils/dc`, Vuetify-named components from `@/components/vael/VuetifyShim`, and `useLocale` from `@/utils/vael-compat`. No `vuetify` or `kt-dc` import remains in any portal.
- **PageHeader slot:** the master `end={() => …}` prop is expressed as the vael `PageHeader` default slot; the removed `PageHeader.end` prop is not reintroduced.
- **Shim `VTextField`:** now uses `inheritAttrs: false`, binds only real input attributes, keeps an explicit `aria-label` (falling back to `label`) so field names remain accessible, and renders a visible label/hint/error shell (`.pg-text-field`, `.pg-field-label`, `.pg-field-hint`) when those props are present. This restores labels on the new settings workspace and auth pages while `FormField` keeps owning labels in existing forms. The shim `VSwitch` keeps vael-ui's `role="switch"`; Playwright tests target `getByRole("switch")`.
- **Shim link resolution:** `VBtn`/`VListItem` resolve `to` through `useRouter()`, falling back to the app router on the current instance when the component is created inside a drawer slot. Before this fix, a `VBtn to=…` rendered inside `SlideOverDrawer`'s `v-slots` silently dropped its link (a `TypeError` was swallowed by the slot render).
- **Theme bridge:** `styles/vael-theme.css` now also defines the Vuetify-style RGB triplets (`--v-theme-primary`, `--v-theme-on-surface`, `--v-theme-background`, …) inherited styles still reference (`rgb(var(--v-theme-primary))`), in light and dark. Native `<option>` elements from the shim `VSelect` are visible to `getByText`, so tests scope environment text to the table.
- **ECharts lazy chunk:** `merchant-front/src/charts/EChart/lazy.tsx` was added (the merchant cards imported `@/components/EChart/lazy` without the module).
- **Icons:** the generator now emits 244 admin icons (the new settings/section/auth `mdi-*` names) while merchant/checkout/Fake Rails stay at 138/52/35.

## 19. 2026 Fintech Vapor design system (`@pg/ui`) — 2026-11-27

The plan `design/06-ui/fintech_2026_vapor_ui_architecture_and_remediation_plan.md` was implemented as a shared
package plus a migration sweep. The previous `vael-ui-migration` branch kept four copies of a compatibility shim and
still rendered native `<select>`, `<input type="date">`, `<input type="checkbox">`, raw text fields and a dead
snackbar. That is now replaced by one source of truth.

### 19.1 Architecture

- **Package:** `packages/ui` (`@pg/ui`), a 100% Vue 3.6 Vapor TSX package. It is consumed through the
  `@pg/ui` Vite alias (`../packages/ui/src`) and the matching `tsconfig` paths in all four portals, so every
  portal compiles the same source with `vueJsx({ vapor: true })`; there is no duplicate build artifact.
- **Provider:** `PgProvider` supplies `PgUiConfig` (API client, error extractor, XLSX exporter, confirm dialog,
  router resolve/navigate, clipboard, admin contextual-help button) and mounts the one `PgToaster`. It wraps
  vael-ui's `ConfigProvider` only for the checkbox/switch/radio/file controls that remain vael-based; vael-ui is
  never imported by page code.
- **Tokens:** `tokens/fintech-2026.css` (the exact "Calm Precision" palette: neutral obsidian focus ring, 40 px
  controls, 2026 radii/shadows/status tokens, dark theme, `--ui-*` bridge), `tokens/layout-policy.css`
  (28/36 px desktop and 20/16 px mobile page padding, 1480 px max width, 28 px section rhythm, 24 px card body,
  20/24 header, 16/24 footer, 48 px table rows, 42 px sticky header, seamless metric grid) and
  `tokens/components.css` (all primitives plus the inherited pre-migration layout classes).
- **Primitives:** `PgPage`, `PgSection`, `PgCard`, `PgPageHeader`, `PgButton`, `PgIcon`, `PgTextField`,
  `PgTextarea`, `PgSearchInput`, `PgAutocomplete`, `PgApiAutocomplete`, `PgDateInput`, `PgDateRangeInput`,
  `PgCheckbox`, `PgChoice`, `PgSwitch`, `PgRadioGroup`, `PgFileUpload`, `PgOtpInput`, `PgCodeEditor`,
  `PgAlert`, `PgToast`, `PgStatusBadge`, `PgEmptyState`, `PgStateView`, `PgDialog`, `PgDrawer`,
  `PgFormModal`, `PgConfirmDialog`, `PgDetailsDialog`, `PgCommandPalette`, `PgMenu`, `PgTooltip`,
  `PgMetricStrip`, `PgMoneyText`, `PgMonoRef`, `PgDescriptionList`, `PgField`, `PgFieldsSection`,
  `PgTable`, `PgApiTable`, `PgTableFilters`, `PgTableRowActions`, `PgTableHeader`, `PgTableFooter`,
  `PgFormChecklist`, `PgSummaryExportCard`, `PgThemeMenu`, `PgThemeLanguageControls`, `PgSegmentedTabs`
  and the JSON diff/viewer set. `packages/ui/CATALOG.md` lists props and usage.
- **Icons:** `scripts/generate-ui-icons.ts` scans the package and all four portals for `mdi-*` names and writes
  one `actions/icons.generated.ts`. The old per-portal `AppIcon` directories are deleted.

### 19.2 Defect fixes from the plan

1. **Dropdowns/autocomplete:** `PgAutocomplete` is a WAI-ARIA combobox with single/multi select, removable chips,
   `+N` overflow, `creatable`, full keyboard navigation, fixed-position viewport-flipping panel and no native
   `<select>` anywhere. `VSelect`, `VAutocomplete` and `VCombobox` are aliases of the same component.
2. **Date input:** `PgDateInput` has a typed `YYYY-MM-DD` field, calendar grid, month/year jump, today ring,
   min/max, clear, and a range mode with `Today`, `Last 7 Days`, `Last 30 Days`, `This Month`, `Last Month` and
   `Year to Date` presets.
3. **Checkbox:** `PgCheckbox` uses the shared animated control with `indeterminate` and a `variant="card"`
   safeguard row; `PgChoice` wraps the native radio/checkbox for exam/lab/safeguard cards, so no page writes a
   raw checkbox input.
4. **Text fields/table search:** `PgTextField`/`PgSearchInput` restore label, hint, error, icons, prefix/suffix,
   clear, password reveal, max-length counter and rules. Focus is one 2 px monochrome outline
   (`#0f172a` light / `#e4e4e7` dark, danger for errors) with no blue ring, inner outline or grey halo.
   `PgSearchInput` is the table/toolbar search.
5. **Snackbar:** the broken shim snackbar is deleted. `showToast` has a guaranteed 4.5 s / 6.5 s timer, a 2 px
   countdown bar, pause-on-hover/focus, a four-toast stack cap, an action button and a close button.
6. **Alerts:** one `PgAlert` with `tone` mapped 1:1 to `--pg-status-*` replaces `SandboxBanner`, `AlertView`,
   `VAlert` and every hand-styled `role="alert"` banner.
7. **KPI strips:** `PgMetricStrip` is one rounded, overflow-hidden parent surface. A 1 px grid gap over the
   `--pg-border-subtle` parent paints the internal separators; child cells are square, borderless, shadowless and
   have their legacy negative seam margins reset. The strip wraps 5→2→1 without a grey dead cell.
   `PageStats`/`MiniStats` remain aliases and the transparent-text hack is gone.
8. **Dialogs and command palette:** `PgDialog` uses a strict three-row header/body/footer; the close button is a
   flex-end header item, never absolute, so it cannot overlap a title, input or badge. The `bare` prop removes the
   dialog surface and body padding so a command palette can be the only card. `PgCommandPalette` has a bare 56 px
   search header and padded results.
9. **Duplication:** the four `VuetifyShim`/`VaelProvider` copies, the 48 duplicated primitive directories and the
   four drifted `fintech-minimal.css`/`vael-shim.css`/`vael-theme.css` sets are deleted. Feature-only composites
   moved to `src/features`, `src/forms`, `src/tables` and `src/printables` (the ECharts wrapper now lives in
   `packages/ui`).

### 19.3 Migration and governance

- `scripts/migrate-to-pg-ui.ts` rewrote 461 files: shim imports and `V*` tags became `Pg*`, pure local component
  imports became `@pg/ui`, and the feature folders moved out of `src/components`.
- The four apps import `@pg/ui/tokens/index.css` once in `main.ts`; `App.tsx` mounts `PgProvider` with a small
  `src/uiConfig.tsx` host object. `utils/vael-compat.ts`, `utils/vuetify-compat.ts` and `state/theme.ts` are
  re-exports of the package services, so existing page imports keep working.
- **Gate:** `scripts/ui-full-sweep-audit.ts` runs the pure rules in
  `packages/ui/src/testing/governanceAudit.ts`: UI-01 raw `<select>`, UI-02 date inputs, UI-03 raw checkbox,
  UI-04 raw input/textarea, UI-05 VuetifyShim/vael-ui imports, UI-06 hardcoded page hex, UI-07 container padding
  (only `PgPage`/`PgCard`/`PgDialog`/`PgDrawer`/`PgSection`/`SurfaceCard`/`PgFormModal`), UI-08 hand-styled
  `role="alert"`, UI-09 transparent text fill, UI-10 duplicated primitive directories and UI-11 legacy
  stylesheets. The current tree passes with **0 violations**. The UI-07 scope is the plan's stated policy: table
  cells, chips and compact rows keep their own metric; pages may not override a layout container's padding.
- `bun run ui:audit`, `bun run ui:test`, `bun run ui:typecheck` and `bun run ui:icons:check` are the frontend
  gates; the policy is appended to the root `AGENTS.md`.

### 19.4 Verification and deviations

- All four portals type-check and build; `packages/ui` type-checks and its 428 unit tests pass; the root Vitest
  suite is 564 passing. Admin Playwright is 102 passed / 11 live skips, merchant + checkout 31 passed.
- Browser smoke (cached Chromium against `vite preview`/`vite dev` with mocked APIs): admin login, dashboard,
  sidebar, KPI strip, checklist, currency autocomplete (open/select), user menu and toast; no page errors and no
  console errors. The login page renders `PgTextField`/`PgButton`/`PgOtpInput` with zero native selects.
- **Deviation — Teleport:** Vue `Teleport` does not mount inside the `dc` Vapor render path on this rc, so
  `PgAutocomplete`, `PgDateInput`, `PgMenu`, `PgTooltip`, `PgDialog`, `PgDrawer` and `PgCommandPalette` use
  `position: fixed` panels with viewport flip/clamping. They are not clipped by `overflow: hidden` because no
  ancestor establishes a containing block; revisit when the runtime supports Teleport here (GAP-084).
- **Deviation — Vapor dynamic branches:** the rc's manual `DynamicFragment` + `renderEffect` path leaves
  `currentInstance` null while patching DOM props, so a re-render crashes on `hasFallthrough`. The package and
  the four app `dc` helpers therefore stay on the normal Vapor path, and branch components (`PgDialog`,
  `PgDrawer`, `PgCommandPalette`, `PgStateView`, the merchant/KYB/join detail pages) use the runtime's
  `createIf` for reactive loading/error/content switches. `PgMoneyText`, `PgMonoRef`, `PgDescriptionList`,
  `PgFieldsSection` and `PgIcon` render one always-present surface instead of a top-level early return.
- **Deviation — workspace:** `@pg/ui` is consumed by Vite/TS aliases rather than a hoisted Bun workspace so the
  four independent portal lockfiles and installs are untouched (GAP-086). The single-source guarantee is the
  alias, the package barrel and the governance gate, not a root install.
- **Residual:** feature-level `DataTable`, `DataPage`, `InputFields`, `FiltersContainer`, `AuthoritiesPicker`,
  `ApiImage`, `CordsInputMap` and `Printables` remain per-portal composites under
  `src/{tables,forms,features,printables}`. They are data-connected feature code, not duplicated primitives,
  but they still copy some logic (GAP-085).

### 19.5 Follow-up interaction and layout pass — 2026-11-27

The first implementation review produced a concrete polish list; every item is implemented at the shared layer,
not patched per page.

- **Buttons:** `tonal` is now a quiet outlined utility action (surface background, 1 px border) so Refresh, Export
  Excel/Summary, Copy summary and the other page utilities are never filled. Hover adds the surface-hover tone and
  `--pg-shadow-xs`; press is a 1 px settle (`translateY(1px)`), not a scale transform, so the label never appears to
  shrink. Only `primary` and `danger` remain filled. Documented in `packages/ui/CATALOG.md` and enforced by
  `tests/unit/ui-2026-polish.test.ts`.
- **Inputs:** every family (text/search/textarea/OTP/code editor/date/autocomplete/checkbox/radio/switch/choice/
  dropzone/slider) shares one monochrome focus outline with `outline-offset: 1px` and no box-shadow. The final token
  layer restores `--pg-border-focus` to `#0f172a` in light and `#e4e4e7` in dark after the legacy component palette.
- **Autocomplete:** the panel is a flat, square popover with a clear 1 px strong border, zero padding and
  full-width option rows separated by hairlines. Hover/active use `--pg-bg-surface-active` (visibly stronger in dark
  mode), selected rows use the brand-soft surface. Multi-select still keeps the menu open after each toggle; chips
  shrink/wrap inside the control instead of breaking the trigger.
- **Table chrome:** the table card is flat (no outer border, radius or shadow; the page/card surface is the frame).
  The sticky action column uses a 2 px `--pg-border-strong` end rule and no shadow. The filter surface has no border
  or radius and is not rendered at all when there are no filter definitions. Empty-state medallions inside a table
  are flat.
- **Help:** the contextual-help inspector owns the full viewport height (top `0`, `100dvh`, above the app bar) on
  every screen. Its disclosure cards have a hover surface and 12 px content top padding. The merchant queue/table
  help panel renders directly on the page canvas (no `SurfaceCard` wrapper), its panel is its own bordered
  container, and its body uses symmetric 20/16 px rhythm.
- **Merchant detail:** section headers are one row (label/subtitle start, count + chevron end), hover with the
  surface-hover tone, and body padding is 20/16 px. Identifier/detail groups are real collapsible sections;
  table-only sections use `flush` (0 body padding) so the table is the surface. Expand all/Collapse all update every
  section through the `command` prop. Page-header actions wrap inside the centered page; Suspend/Reinstate are
  outlined; the action cluster no longer overflows.
- **Overlay stack and Vapor branches:** the newest dialog/drawer gets a stack z-index (`1000 + rank among open modal surfaces`) so a
  confirmation dialog always renders above the page modal that opened it. Outside-click handlers ignore surfaces
  that are no longer topmost; clicking inside a nested dialog cannot close the drawer below it. Drawer body children
  keep their content height (`flex: 0 0 auto`) so a card can no longer collapse to a 2 px strip that hides the rest
  of the drawer. Guide glossary/reference popovers, the application detail drawer and merchant sections use
  function-based reactive reads or `createIf` instead of a top-level early return.
- **New gates:** `tests/e2e/admin/ui-polish.spec.ts` covers merchant section commands/layout, the flat table and
  filter chrome, monochrome focus in light/dark, the autocomplete panel/multi-select, the full-height help drawer,
  direct-on-canvas merchant help and outlined utility buttons. `packages/ui/test/table-page-swap.test.tsx` pins the
  stable row-key pagination fix; `tests/unit/ui-2026-polish.test.ts` pins the shared CSS contracts. Playwright:
  admin 102 passed / 11 live skips, merchant + checkout 31 passed.


### 19.6 Audit remediation — 2026-11-27

A second full audit (five parallel reviewers plus real-browser probes) found that the first polish pass had fixed
symptoms but not all root causes. This pass corrects the shared primitives and the page composition:

- **Autocomplete multiple-select closure (root cause):** `TableFilters` read `props.values` synchronously in
  `setup()`, which subscribed the creating `TopSlot` effect to the prop. Every selection recreated the whole
  `TableFilters`/`PgAutocomplete` tree, so the dropdown closed and focus was lost. The filter now copies values in
  its own `watch`, `PgApiTable` no longer reads `loading.value` inside the `TopSlot` expression, and
  `SandboxResourceTable` uses one stable `topSlot` function. The option list no longer calls `isSelected` while
  building rows; selection updates per-option getters and keeps the same DOM nodes. `PgApiAutocomplete` only
  injects missing selected items and returns the same array otherwise. Table filters cap visible chips at one plus
  `+N`, and the chip rail is nowrap with a shrinking input, so 300 px filter columns render a full chip instead of
  clipped text. `PgAutocomplete` no longer changes `activeIndex` on hover, removing the hover-driven row rebuild.
  Tests: package multi/API multi/hover identity, E2E 800 ms survival + node identity + chip geometry.
- **Buttons:** `tonal` + `error`/`warning`/`success` map to `outlined-danger`/`outlined-warning`/
  `outlined-success`; `outlined-danger`/`text-danger` are canonical again; press backgrounds are per-variant
  (no blue flash on a red action) and heights follow the 36/40/44 control tokens. Retry actions are neutral.
  Merchant/admin/fake-rails auth CTAs are primary. `Review attention` is pinned to
  `pg-btn pg-btn--outlined-danger` with a transparent background.
- **Dashboard:** see §19.7 for the final KPI seam, checklist rhythm, header inset and the Route
  health / Approval queue list design. A selected checkbox keeps its selected surface on hover.
- **Cards and sections:** `PgCard` now honours `color` even when `tone` is the default, implements
  `variant` (`tonal`/`outlined`/`flat`/`elevated`), `bodyPadding` and `bodyGap`. `SurfaceCardText` no longer adds a
  second inset inside the card body. Merchant sections keep the card surface and shadow; Expand/Collapse all covers
  identifiers, details, transactions, wallets, applications, finance, pending changes, AML, join requests, KYB,
  beneficial owners, access and field history. `BeneficialOwnersCard` and `MerchantAccessCard` are now disclosure
  sections themselves. `defaultExpanded` is respected, `alwaysOpen` no longer persists a forced-open state, and
  section bodies have `role="region"`/`aria-labelledby`.
- **Disclosure primitives:** `PgExpansionPanel` no longer renders the legacy default slot twice; the help panels,
  AI vector results and operator-case logs use the explicit `title` prop/`title` slot and a single body. The
  legacy `PgExpansionPanelTitle` padding hack and duplicate-render CSS are removed, so header heights and title
  alignment are consistent.
- **Layout system:** `PgRow` is a real 12-track grid (gap no longer wraps 2×50% + gap), `PgCol` supports
  `cols/sm/md/lg/xl`, and the Vuetify-compatible utility subset (`d-flex`, `flex-wrap`, `ga-*`, `mt/mb/pa/px/py`,
  `text-caption`, …) is defined once in `@pg/ui`. Report Studio, chrome forms, fake-rails dashboard and
  checklists keep their authored columns. `PgTextField type="date"` delegates to `PgDateInput`.
- **Chrome:** settings toolbar targets `.pg-field`; card-header actions wrap instead of clipping; dialog bodies keep
  child height; autocomplete panels are clamped to the viewport and no longer offset inside dialogs
  (`backdrop-filter` removed from the dialog backdrop); table filter wrapper ids are unique; wallet Links sections
  and MiniTable frames are flat. The checkout per-rail help banner uses a reactive `createIf` branch (it no longer
  freezes on the first rail or stays absent when the first rail has no guide), the Fake Rails hosted/portal frame
  classes are defined, the merchant Webhooks page has one `h1` plus a `PgSubHeader`, and icon-only Rails/Signature
  actions have accessible names.

### 19.7 Second interaction audit — 2026-11-27

A third browser pass (tabs, palette, navigation, shell, authoring pages, row menus) found these root causes and
fixes:

- **Segmented tabs:** the last-loaded `parts/actions.css` rule was `height: 36px` with 3 px padding and a 1 px
  border (28 px content) around a 30 px tab. `overflow-x: auto` therefore forced `overflow-y: auto` and every
  `SegmentedTabs` became vertically scrollable. The base is now 38 px (`sm` 34, `lg` 42) with an explicit
  `overflow-y: hidden`; the duplicate legacy rule in `components.css` was deleted.
- **Search palettes:** the Ctrl+K palette was `PgDialog` (surface, radius, shadow, 24 px body) around
  `.pg-command-surface` (a second surface). `PgDialog` now supports `bare`, which removes the dialog surface and
  body padding; the global palette and the Ctrl+Shift+K guide palette are each exactly one card. `UI-20` also
  rejects the Vapor slot trap below.
- **Navigation state:** `PgListItem` built its class and `aria-current` in local strings, which Vapor captures once.
  After the first navigation every later route kept the initial `--active` marker and `aria-current`. The bindings
  are now inline JSX expressions and a package reactivity test toggles `active` on a mounted row. The route watcher
  no longer focuses the persistent `<main>`; mouse/keyboard navigation keeps focus on the clicked nav link, and the
  skip link focuses the page `<h1>`.
- **Shell scrolling:** `.pg-main` was `position: static`, so absolutely positioned `.pg-sr-only` spans (1 px, but
  placed at the static position near the bottom of long pages) used the document as their containing block and
  extended `document.scrollingElement.scrollHeight` by 244-698 px. The window scrolled, taking the sticky drawer
  and app bar with it. `.pg-app` is now the clipped viewport (`overflow: hidden`) and `.pg-main` is
  `position: relative; overflow: auto`. The inline `height: 100%` that overrode `100dvh` was removed from the three
  portal `PgApp` roots.
- **Focus rings:** the viewport-wide `<main>:focus-visible` 3 px ring is removed; `[tabindex="-1"]` programmatic
  targets and page headings have no outline; a clickable table row no longer paints a 2 px outline around the whole
  `<tr>` on `:focus-within` when a row menu opens. The nav section header uses a surface hover instead of a white
  border. Real inputs and buttons keep their keyboard focus ring.
- **Report authoring:** `v-slots={condition ? {...} : undefined}` in Vapor `vue-jsx` compiles to slot input without
  a `default`, so `PgCard` rendered an empty padded body. The five occurrences (Studio Step 2/3/4, Chrome upload,
  diagnostics) now use an object literal with a function slot value. Studio Step 1 stacks the Domains autocomplete
  above its two download buttons instead of a 5/7 row with `align="center"`. UI-20 rejects the broken form.
- **Row action menus:** a fixed panel inside `td.pg-col-actions` is still trapped by the `position: sticky`
  stacking context even at `z-index: auto`. `TableRowActions` now adopts its panel into a body-level
  `.pg-floating-layer` before measuring/focusing, so `--pg-z-popover` participates at the root. Outside-click and
  scroll handling recognise the relocated panel.
- **Dashboard final:** the checklist title-to-items gap is 4 px and the items gap is 2 px (separate containers);
  `noPadding` no longer removes the card header/footer inset; Route health is a distribution bar plus a three-row
  legend; Approval queue is a compact domain list with count, oldest age and urgency dot; both footers are pinned
  with a top rule and an end-aligned arrow action. The KPI parent seam is the shared border token, visible in both
  themes.
- **Checklists:** `PgFormChecklist` no longer draws a frame at all. The legacy `.pg-checklist` root rule in
  `components.css` painted a zero-padding bordered box around the title, items and warning; it is removed and
  `data.css` now explicitly resets border/radius/background/overflow. There is also no inner list border/background
  and no separate select-all box, so the checklist merges with the card, drawer or modal body and all content
  aligns with the parent inset.
  `.pg-chk` keeps a 32 px touch box in forms but is sized to its 20 px content inside a checklist row, removing the
  hidden 12-14 px bottom gap; rows are 10 px top and bottom around the visible label. This fixes the asymmetric
  "Summary export checklist" items and the flat checklist is covered by an `ui-polish` geometry test.

Audit evidence and screenshots are under `/tmp/opencode/ui-audit/` (`final-autocomplete.png`,
`final-merchant-detail.png`, `final-settings.png`). Final gates: package 431 tests + typecheck, root Vitest 564,
admin Playwright 111/11 live skips, merchant+checkout 33, ui audit 0, 294 icons, four portal builds,
project-design build/check and `git diff --check`.

### 19.8 Drawer brand lockup — 2026-11-27

The sidebar wordmark had **1 px too little room**: "Payment Gateway" measured 123.5 px at 14 px/600 in Plus Jakarta
Sans, while the brand text column received 122.56 px (248 px drawer − 1 px border − 32 px padding − 28 px mark −
2 × 10 px gap − 43.44 px `LAN` badge). The browser therefore broke the title between the two words and rendered the
header 33.59 px tall instead of 16.19 px. The merchant portal had the same defect, and its wider `SANDBOX` badge
would have truncated the title even after a font reduction.

The brand is now a two-row lockup inside `.pg-drawer__brand-text`: the title is 13.5 px and strictly one line
(`white-space: nowrap` + ellipsis), and the subtitle shares `.pg-drawer__meta` with a small (`size="sm"`)
environment badge. The wordmark gains the whole remaining width (176 px measured), which fits the English, Arabic
and merchant `SANDBOX` variants. `.pg-drawer__brand-text` is `flex: 1 1 auto`, the subtitle truncates with ellipsis,
and the badge no longer participates in the title's line box. The same markup and CSS are mirrored in
`merchant-front/src/layouts/default.tsx` and `merchant-front/src/styles/globals/app.scss`.

Regression: `tests/e2e/admin/shell.spec.ts` and `tests/e2e/merchant/shell.spec.ts` assert the title renders on one
line (`height <= 1.5 × line-height`) and does not overflow its box (`scrollWidth <= clientWidth + 1`) in admin and
in merchant LIVE/SANDBOX routes.

### 19.9 `dc` re-render context and the merchant detail tables — 2026-11-27

The merchant detail page (`admin-front/src/pages/merchants/[id].tsx`) renders every resource table through the
`rerender: true` option of the shared `dc` helper. That option exists for render functions with a top-level reactive
early return: Vapor normally evaluates a render function once, so `rerender` builds a `DynamicFragment` and updates it
from a `renderEffect`.

The original implementation evaluated the render function inside a `computed`:

```ts
const block = computed(() => invokeRender(render));
renderEffect(() => fragment.update(() => block.value));
```

When the page changed from loading to loaded, the computed was re-evaluated during reactivity propagation
(`walkDirty`), where no Vapor instance is active. `createIf`/`renderEffect` inside the new branch then had no owner,
so the branch's child components were mounted **detached from the component tree** and lost every `provide`/`inject`:
`usePgUiConfig()` returned the empty fallback, so every `PgApiTable` threw "No API client configured" and rendered
"Could not load data" without sending a request; router and i18n injections were also missing. The same defect
affected `ApplicationDetailDrawer`, the Platform Settings page and any other `rerender` component that mounts
provider-dependent children after a reactive branch change.

The render is now evaluated **inside its own `renderEffect`** (so `currentInstance` is the owning Vapor component),
and a second `renderEffect` applies the stored block to the fragment. Splitting the two effects keeps DOM insertion
and child setup out of the render pass's dependency set (tracking mount-time writes together with the render caused
the `PgDetailsDialog` tests to time out under the full package run). Children created after the branch change are
therefore mounted inside the owning component, inherit `PgProvider`, router and i18n, and the merchant detail
transactions, wallets, applications, cash-outs, disputes, adjustments, notifications, audit and field-history
tables load their data.

Regression: `packages/ui/test/dc.test.tsx` (`dc rerender branch`) mounts a `PgProvider` around a `rerender`
component that flips from a loading branch to a child calling `usePgUiConfig()`; the child must report the injected
page size (77) rather than the fallback (25). The test fails with the `computed` implementation and passes with the
split-effect implementation. Live verification uses the real merchant detail page against the local stack; the
section shows "Could not load data" before the fix and real rows plus `200` responses for `/transactions` and
`/wallets` after it, with no `usePgUiConfig`/`renderEffect` warnings in the console.

### 19.10 Async detail pages and one-shot render snapshots — 2026-11-27

Vapor evaluates a component render function once. A page that reads async data into a plain local at the top of its
render function (`const entry = detail.value!`) keeps the initial `null` forever: the loading branch never flips, and
after a successful API response the page shows its "not found" fallback. `merchants/[id].tsx` already opted into
`{ rerender: true }`; the join-request and KYB detail pages (and the academy certificate/exam and object-form
module/lesson/lab/track pages) did not. Every such page now opts in.

The same class was fixed where a local snapshot fed live UI without a full re-render: the exam runner now reads
`currentQuestion` (a `computed`) so Previous/Next changes the stem and choices, the exam result empty message and the
Team table visible count are computed, the gateway Flow Builder reads `activePhase.value` directly (and maps
`flowForPhase(activePhase.value).steps`) so switching phases updates the list, the Customer Catalog reads
`props.model.rails` directly so rail tabs and add/remove update, and the checkout help drawer opts into `rerender`.

Guards: `admin-front/src/pages/__tests__/vapor-render-reactivity.test.ts` parses every `src/pages/**/*.tsx` file with
the TypeScript AST and fails when a `dc`/`defineComponent` setup ref is snapshotted in a one-shot render without
`rerender: true` (it is also checked for the object-form `defineComponent({ setup, rerender })`). Removing the option
from `join-requests/[id].tsx` makes it fail with `join-requests/[id].tsx:138 snapshots entry = detail.value! without
{ rerender: true }`. `tests/e2e/admin/detail-pages.spec.ts` loads both reported pages against a mocked API and asserts
the real sections render and the not-found fallbacks are absent.

### 19.11 Mobile bottom-sheet date pickers — 2026-11-28

`PgDateInput` and `PgDateRangeInput` (and therefore `PgTextField type="date"`, `TableFilters` date/daterange
filters and the report input forms) open as a bottom sheet on phones instead of the fixed-position popover. On a
360–430 px screen the old range popover was 152 px presets + 304 px month + padding, wider than the viewport, and the
single picker's 34 px cells were below touch-target size while the numeric keyboard covered the calendar.

- **Trigger:** the `sheet` prop (`"auto"` default, `true`/`"always"`, `false`/`"never"`) resolves through
  `useSheetMode` against `PG_SHEET_MEDIA_QUERY` = `(max-width: 640px), (pointer: coarse) and (max-height: 520px)`
  (`packages/ui/src/lib/dom.ts`). Desktop rendering, metrics and DOM are unchanged when the query does not match.
- **Sheet:** the panel gets `.pg-date-sheet`, anchors to the bottom edge (max 560 px wide, `100dvh - 16px` tall,
  safe-area padding), `aria-modal="true"`, locks body scroll with the shared `lockBodyScroll`, and renders a
  `[data-pg-date-scrim]` backdrop. The scrim is part of the click-outside set and closes on `click`, so a tap on the
  backdrop never falls through to the page beneath. The header (`PgDateSheetHead`) has a grab handle with
  swipe-down-to-dismiss (`createSheetDrag`, 72 px threshold), the field label as title, the current value and a 40 px
  close button.
- **Calendar:** full-width 7-column grid, 44 px day cells, 44 px month navigation, 52 px month/year tiles, and a
  continuous range band (no column gap).
- **PgDateInput:** the text input becomes read-only with `inputmode="none"` in sheet mode so no virtual keyboard opens;
  Today/Clear are full-width 44 px buttons; legacy `multiple="range"` presets become a horizontal chip row.
- **PgDateRangeInput:** a Start/End endpoint selector shows both dates and which one the next tap sets (tapping End
  keeps the start and re-targets only the end); presets are a horizontally scrolling chip row; one month is shown; the
  Clear/Cancel/Apply footer is sticky with a full-width primary Apply.

All sheet CSS lives in `packages/ui/src/tokens/parts/inputs-advanced.css` under `.pg-date-sheet`, with
`prefers-reduced-motion` and RTL (arrow flip) handled. Tests: `packages/ui/test/inputs-advanced.test.tsx`
"Date pickers — mobile bottom sheet" (desktop unchanged, automatic switch from `matchMedia`, keyboard suppression,
scroll lock, scrim close without click-through, endpoint retargeting, Apply, CSS contract).

## Admin Route and Page Catalog

> Status: `partial` · Last verified: 2026-11-25

## 1. Purpose and scope

This part records every protected admin route, the merchant portal routes, and the public checkout routes as they are defined in the router tables. It identifies each route's purpose, UI authority gate, role restriction, and contextual-help mapping, and it records where the UI gate is absent even though the backend still authorizes the request.

It does not define the backend authority matrix or duplicate the API surface. It also does not claim that a UI gate is a security boundary: `core-back` and the edge BFFs re-check every protected request.

## 2. Design intent (extracted and synthesized from ./design)

The route design follows five rules:

1. **One explicit router table per SPA.** Admin, merchant, and checkout use `createRouter` with explicit route records; admin does not use file-based routing.
2. **Navigation and route gates are separate.** `layouts/sections.tsx` decides what is visible; `routesAuthorities` decides whether a direct navigation is allowed. A hidden item is not automatically protected, and a missing route gate is not automatically denied.
3. **Parent names drive active state and help.** Detail routes set `meta.parentName` so the parent navigation item is highlighted and the contextual-help drawer resolves the parent's guide mapping.
4. **Roles are layered on authorities.** Admin AML routes additionally require a `COMPLIANCE` or `MLRO` role. No other admin route has a role restriction.
5. **The backend is authoritative.** UI checks are advisory and server-side authority checks remain the real boundary.

The historical operator-case design also expects a dedicated operator-case inquiry schedule route; that is implemented as `GatewayInquirySchedules` rather than a separate top-level module.

## 3. As-built architecture

### 3.1 Admin router composition

`admin-front/src/router/index.ts` defines:

- One protected parent at `/` using `layouts/default`, with 37 child route records.
- One visitor-only login route at `/login`.
- One catch-all `NotFound` route.
- A global `beforeEach` guard that redirects unauthenticated users to `Login` with a `redirect` query, redirects authenticated visitors to `Dashboard`, checks `routesAuthorities[name]`, and then checks `routesRoles[name]`.
- A global `afterEach` that clears route loading/error and dynamic-import retry state.
- A dynamic-import retry path for stale chunk errors.

`admin-front/src/layouts/sections.tsx` groups visible navigation into Overview, Onboarding, Governance, Operations, Finance, Gateways, and Learning. Sections and route items are filtered by their `if` callbacks. Empty sections are removed.

### 3.2 Admin protected routes (48)

The authority column is the UI gate. "None" means no effective `routesAuthorities` entry; the backend may still require an authority. Help shows the guide screen used by the generated context map; "none" means no mapping resolves.

| # | Path | Name | UI authority / role | Help | Purpose |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | `/dashboard` | `Dashboard` | `[]` (authenticated only) | 1 / 1.1 | Live platform health, attempts/volume-by-state bar charts, queues, recent activity, snapshot export; Open Action Queues and Unknown Backlog are all-time, not period-filtered. |
| 2 | `/join-requests` | `JoinRequests` | `joinrequests.review` | 9 / 9.1 | Onboarding application queue, SLA health, summary export. |
| 3 | `/join-requests/new` | `JoinRequestNew` | `joinrequests.review` | 9 / 9.1 via parent | Admin-assisted onboarding package creation. |
| 4 | `/join-requests/:id` | `JoinRequestDetail` | `joinrequests.review` | 9 / 9.1 | Review profile, owners, documents, checklist, decisions, audit. |
| 5 | `/kyb` | `KybReview` | `kyb.review` | 9 / 9.3 | KYB document queue, integrity, expiry and duplicate review. |
| 6 | `/kyb/:id` | `KybReviewDetail` | `kyb.review` | 9 / 9.3 | Document inspection and per-document disposition. |
| 7 | `/merchants` | `Merchants` | `merchants.read` or `support.read_merchant` | 9 / 9.4 (broken) | Merchant portfolio, risk/KYB posture, governed changes. |
| 8 | `/merchants/:id` | `MerchantDetail` | `merchants.read` or `support.read_merchant` | 9 / 9.4 (broken) | Merchant 360, transactions, wallets, finance, compliance, audit. |
| 9 | `/approvals` | `Approvals` | `approvals.approve` or `approvals.reject` | 2 / 2.4 | Maker-checker queue, diffs, approve/reject, bulk reject, export. |
| 10 | `/users` | `AdminUsers` | `[]` (none; backend `user:read`/`security:read`) | none | Admin operator list, invite, edit, status, authority posture. |
| 11 | `/users/:id` | `AdminUserDetail` | none (parent `AdminUsers`) | none | Operator identity, authorities and access history. |
| 12 | `/audit-logs` | `AuditLog` | `security:read` | none | Immutable operator/system activity, detail drawer, export. |
| 13 | `/aml/cases` | `AmlCases` | `aml.read_confidential` + role `COMPLIANCE`/`MLRO` | 10 / 10.1 | AML case investigation, proposal and escalation. |
| 14 | `/aml/screenings` | `AmlScreenings` | `aml.read_confidential` + role `COMPLIANCE`/`MLRO` | 10 / 10.1 | Sanctions/PEP screening queue and match disposition. |
| 15 | `/aml/rules` | `AmlRules` | `aml.read_confidential` + role `COMPLIANCE`/`MLRO` | 10 / 10.1 | AML rule versions, thresholds and maker-checker drafts. |
| 16 | `/aml/reports` | `AmlReports` | `aml.read_confidential` + role `COMPLIANCE`/`MLRO` | 10 / 10.1 | Regulatory report drafting, payload/output review, generation, submission and acknowledgement. |
| 17 | `/aml/reporting-studio` | `AmlReportingStudio` | `aml.read_confidential` + role `COMPLIANCE`/`MLRO` | 10 / 10.1 | Declarative XML/XLSX schema registry, compile/simulate, promotion and default bindings. |
| 18 | `/operator-cases` | `OperatorCases` | `case:read` or `operator:read` | 7 / 7.2 | Type-aware operator queue: case reference/title/type, subject/context, priority, state, SLA and assignee; Open is the primary action. |
| 19 | `/operator-cases/inquiries` | `GatewayInquirySchedules` | `case:read` or `operator:read` | 7 / 7.2 | Gateway inquiry schedule monitoring, run/retry/cancel. |
| 20 | `/operator-cases/:id` | `OperatorCaseDetail` | `case:read` or `operator:read` | 7 / 7.2 | Case context and source link, type-aware narrative/timeline, technical identifiers collapsed, maker-checker resolution; payment cards render only for attempt cases. |
| 21 | `/disputes` | `Disputes` | `dispute:read` | 11 / 11.1 | Chargeback queue, evidence deadlines, adjustment linkage; an attempt-detail link starts on All scoped by `attemptId` and `merchantId`. |
| 22 | `/adjustments` | `Adjustments` | `adjustments.propose` | 11 / 11.2 | Refund/manual adjustment drafting and review. |
| 23 | `/cashouts` | `CashOuts` | `cashout.process` | 12 / 12.1 | Cash-out processing with wallet, destination and AML checks. |
| 24 | `/reconciliation` | `Reconciliation` | `reconciliation.run` or `reconciliation.resolve` | 8 / 8.2 | Statement upload, run monitoring and variance resolution. |
| 25 | `/finance/pricing` | `PricingControls` | none (nav hides without `profit.read`/`liquidity.read`) | none | Commission profiles and velocity controls under governance. |
| 26 | `/finance/profitability` | `Profitability` | `profit.read` | 12 / 12.1 | Gross commission, gateway cost and net contribution. |
| 27 | `/finance/liquidity` | `Liquidity` | `liquidity.read` | 12 / 12.1 | Treasury cover, clearing ageing, cash-out demand and holds. |
| 28 | `/finance/invariant` | `Invariant` | `profit.read` or `liquidity.read` | 12 / 12.1 | Double-entry invariant, treasury cover and account balances. |
| 29 | `/gateways` | `Gateways` | `gateways.edit` | 6 / 6.1 | Gateway portfolio, version state, rollback and creation. |
| 30 | `/gateways/ai-import` | `GatewayAiImport` | none (direct URL; not in nav) | 6 / 6.2 | External-AI integration spec import with local/backend verification. |
| 31 | `/gateways/wizard/:id` | `GatewayWizard` | `gateways.edit` | 6 / 6.1 | Eight-step gateway version wizard. |
| 32 | `/rails` | `Rails` | `gateways.edit` | 3 / 3.2 | Rail catalog, collection modes and customer fields. |
| 33 | `/routes` | `GatewayRoutes` | `gateways.edit` | 3 / 3.2 | Route priority, limits, credential policy and circuit-breaker health. |
| 34 | `/guide` | `AdminGuide` | none (intentional) | 1 / 1.1 | Interactive admin system guide, glossary, simulators and checklists. |
| 35 | `/reports/catalog` | `ReportsCatalog` | `reports.run`/`reports.draft`/`report_engine:run`/`report_engine:author`/`report:review`/`report:approve`/`security:write` | none | Published report catalog, language prompt, typed inputs, preview and print. |
| 36 | `/reports/studio` | `ReportsStudio` | `reports.studio`/`reports.draft`/`report_engine:author`/`report:review`/`report:approve`/`security:write` | none | AI transcript, JSON spec editor, five-layer verification, authority override and publish. |
| 37 | `/reports/chrome` | `ReportsChrome` | `reports.studio` (projected from `report_engine:author`) | none | Reusable header/footer registry and single global default per type. |
| 38 | `/reports/merchant-reports` | `ReportsMerchantReports` | `report:review`/`report:approve`/`security:read`/`security:write` | none | Merchant-authored report registry, per-merchant execution history, Studio suspend/resume. |
| 38 | `/academy` | `AdminAcademy` | none (intentional learning) | 1 / 1.1 | Employee Academy home (full-width hero with the single Continue action and progress rings, tracks, certificates list, Guide reading). Sub-routes `AdminAcademyTracks`, `AdminAcademyTrack`, `AdminAcademyModule`, `AdminAcademyLesson`, `AdminAcademyLab`, `AdminAcademyExam`, `AdminAcademyCertificate`, `AdminAcademyHelp` (none gated) and `AdminAcademyTeam` (role `SECURITY_ADMIN`); see `03-guide-and-academy.md` §7. |
| 39 | `/settings/platform` | `AdminPlatformSettings` | `settings:read` / `settings:write` (plus security fallback) | `/settings/platform?section=<id>&open=<key>` | Searchable, sectioned, versioned platform settings with a reader/effect/risk and field hints; backup export and restore preview. |
| 40 | `/settings/checkout-help` | `AdminCheckoutHelp` | none (backend `settings:read`/`settings:write`) | 4 / 4.2 | Checkout support config, preview, version history and diff. |
| 41 | `/system/backups` | `SystemBackups` | `security:read` or `gateway:read` | none | WAL/daemon/target health, backup history, drills and policy. |
| 42 | `/guide/book/:bookId` | `AdminGuideBook` | none (learning surface) | 1 / 1.1 | One guide book with ordered articles and progress. |
| 43 | `/guide/a/:articleId` | `AdminGuideArticle` | none (learning surface) | 1 / 1.1 | Guide article reader with glossary, TOC, widgets and read tracking. |
| 44 | `/guide/glossary/:slug?` | `AdminGuideGlossary` | none (learning surface) | 13 / 13.1 | A–Z glossary and deep-linkable term detail. |
| 45 | `/guide/tools/:tool?` | `AdminGuideTools` | none (learning surface) | 1 / 1.1 | Five client-only teaching simulators. |
| 46 | `/guide/playbook/:id?` | `AdminGuidePlaybook` | none (learning surface) | 10 / 10.1 | Symptom-to-action situation playbook. |
| 47 | `/guide/cards/:id?` | `AdminGuideCards` | none (learning surface) | 1 / 1.1 | Safeguard checklist card catalog. |
| 48 | `/guide/edge-cases` | `AdminGuideEdgeCases` | none (learning surface) | 13 / 13.5 | Filterable 140-case edge-case catalog. |

Public admin routes are `/login` (`Login`, visitor-only) and the catch-all `NotFound`. The root `/` redirects to `Dashboard`.

### 3.3 Merchant portal routes (16)

`merchant-front/src/router/index.ts` defines public `Landing`, `Login`, `Register`, and `NotFound`, plus 16 protected children under `/portal`.

| # | Path | Name | UI authority | Help chapter | Purpose |
| :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | `/portal/dashboard` | `Dashboard` | `stats.read` | M-02 | Wallet, volume, success rate and recent payments. |
| 2 | `/portal/onboarding` | `Onboarding` | `[]` (authenticated only) | M-01 | Five-step KYB, owners, documents, payout and submission. |
| 3 | `/portal/guide` | `MerchantGuide` | none (learning surface) | M-01 | Merchant operations guide and fee/code tools. |
| 4 | `/portal/guide/developers` | `MerchantDeveloperGuide` | none (learning surface) | D-01 | Developer API chapter reader and code templates. |
| 5 | `/portal/wallets` | `Wallets` | `wallets.read` | M-07 | Wallet balances, pending/negative amounts and wallet creation. |
| 6 | `/portal/statements` | `Statements` | **none (gap)** | M-07 | Monthly wallet statement and XLSX export. |
| 7 | `/portal/applications` | `Applications` | `applications.read` | M-02 | Applications, environments, wallet assignment and sensitive proposals. |
| 8 | `/portal/links` | `Links` | `links.read` | M-03 | Payment-link creation, QR, attempts inspector and cancellation. |
| 9 | `/portal/pos` | `PosTerminals` | `pos.manage` or `pos.operate` | M-05 | Terminals and paired customer screens. |
| 10 | `/portal/pos/screen/:code` | `PosScreen` | `pos.manage` or `pos.operate` | M-05 | Full-screen live POS status via SSE. |
| 11 | `/portal/payments` | `Payments` | `payments.read` | M-06 | Payment list, status, commission and net. |
| 12 | `/portal/disputes` | `Disputes` | `payments.read` | M-08 | Chargeback list and evidence upload. |
| 13 | `/portal/cashouts` | `Cashouts` | `cashout.read` or `cashout.request` | M-07 | Cash-out requests and bank destination details. |
| 14 | `/portal/developers/tokens` | `DeveloperTokens` | `tokens.read` | D-02 | API token creation, scopes, revocation and IP allowlists. |
| 15 | `/portal/credentials` | `Credentials` | `credentials.manage` | M-09 | Merchant-owned gateway credential sets. |
| 16 | `/portal/team` | `Team` | `users.manage` | M-10 | Team members, roles, scopes and authorities. |

### 3.4 Checkout routes

`checkout-front/src/router/index.ts` defines three route records and no authentication guard:

| Path | Name | Behavior |
| :--- | :--- | :--- |
| `/` | `Home` | Redirects to `NotFound`. |
| `/pay/:linkKey` | `Pay` | Payer summary, rail form, action renderer, confirmation and receipt. |
| `/:pathMatch(.*)*` | `NotFound` | Token-styled 404 page; its `Dashboard` button targets a route that does not exist in this SPA. |

## 4. Contracts and invariants

1. **Protected route count is 38.** The generated catalog and tests must treat the 38 children under `/` as the protected admin surface; `/login` and `NotFound` are excluded.
2. **Merchant protected route count is 16.** Public landing/login/register/not-found are excluded.
3. **A UI gate exists only when the authority array is non-empty.** `[]`, `undefined`, and a missing key all behave as "no UI gate".
4. **Authority checks use OR semantics.** `hasOneOfAuthorities` accepts any listed authority.
5. **Role checks are additional.** AML routes require an allowed role after the authority check.
6. **Unauthenticated protected navigation goes to `Login`.** Admin preserves a `redirect` query; merchant does not.
7. **`meta.parentName` controls active navigation and contextual help.** Detail routes often use the parent's guide chapter.
8. **The backend re-checks authorities.** No UI route table is a security authority.

## 5. Data / API / config / deployment surface

| Surface | Location |
| :--- | :--- |
| Admin routes | `admin-front/src/router/index.ts` |
| Admin navigation and gates | `admin-front/src/layouts/sections.tsx` |
| Merchant routes | `merchant-front/src/router/index.ts` |
| Merchant navigation and gates | `merchant-front/src/layouts/sections.tsx` |
| Checkout routes | `checkout-front/src/router/index.ts` |
| Admin help map | `admin-front/src/content/guide/generated/context-map.json` |
| Merchant help map | `merchant-front/src/components/guide/ContextualHelpDrawer.tsx` |

### 5.1 Missing admin UI authority gates

| Route | Actual UI behavior | Backend evidence | Classification |
| :--- | :--- | :--- | :--- |
| `AdminUsers` | `routesAuthorities.AdminUsers = []`, so any authenticated admin can open it. | `/users` requires `user:read` or `security:read`; mutations require `user:write`/`security:write`. | Privilege gap. |
| `AdminUserDetail` | No entry; direct navigation is allowed. | `/users/:id` requires `user:read` or `security:read`. | Privilege gap. |
| `PricingControls` | No entry; only the nav item is hidden without `profit.read`/`liquidity.read`. | Commission/velocity endpoints require finance/commission/velocity authorities. | Privilege gap. |
| `GatewayAiImport` | No entry; it is reachable by URL even though it is not in the nav. | AI transcript/spec endpoints require `gateway:read`/`gateway:write`. | Privilege gap. |
| `AdminGuide` | No entry. | No business-data authority required. | Intentional learning surface. |
| `AdminAcademy*` | No entry (only `AdminAcademyTeam` has a role gate: `SECURITY_ADMIN`). | Progress and exams need only a back-office session; the team view requires the `SECURITY_ADMIN` role in admin-back and core-back. | Intentional learning surface; exams are server-graded. |

The merchant portal has a similar gap: `Statements` is shown in navigation only with `statements.read`/`statements.export`, but `routesAuthorities` has no `Statements` entry, so a direct URL is not redirected by the router. `Onboarding` intentionally has `[]` because every authenticated merchant must complete it.

## 6. Operational usage

- Adding an admin page: add the explicit router record, the navigation item, the authority entry, and a `context-map.json` screen/route-name entry in the same change.
- Adding a detail page: set `meta.parentName` so navigation/help resolve to the parent; if the parent has no context-map screen, add the route name to the owning screen or `General`.
- Adding a merchant page: add the route, section item, `routesAuthorities` entry (unless intentionally open), and the merchant `ROUTE_HELP` entry.
- Adding a checkout page: keep the router minimal; do not assume the `Dashboard` route exists.
- Testing a route: verify both the hidden-navigation case and the direct-URL case; a hidden nav item is not a route gate.

## 7. Status and deviations

### Implemented

- 37 protected admin routes with explicit components and names.
- 16 protected merchant routes plus public landing/login/register/not-found.
- Three checkout route records (home redirect, payer page, catch-all).
- Authority and role guards in admin and merchant routers.
- Parent-aware navigation, breadcrumbs, and contextual-help lookup.
- Admin dynamic-import retry and route error state.

### Partial

- Merchant `Statements` is not route-gated.
- Contextual help covers most admin routes but not all (see `04-contextual-help.md`).
- The admin route-authority table is advisory and must be kept in sync with core; the Guide/Academy reader routes are login-only and the Team page keeps its own `SECURITY_ADMIN` check.

### Missing / deferred

- No generated route-authority matrix test that fails when a protected route has no gate.
- No shared route metadata between the router, navigation, guide map, and tests.
- No checkout home page; `/` is a 404 redirect.

### Known bugs / risks

- **Checkout 404 recovery bug:** `checkout-front/src/pages/public/not-found/index.tsx` links to `{ name: "Dashboard" }`, but the checkout router has no `Dashboard` route. The recovery button leads back to the catch-all.
- **Admin help gap:** `Merchants` and `MerchantDetail` point to Book 9 Chapter 9.4, but the chapter object lives in Book 7's `chapters` array, so no chapter resolves.
- **Admin help gap:** `AdminUsers`, `AdminUserDetail`, `AuditLog`, `PricingControls`, `AdminPlatformSettings`, and `SystemBackups` have no effective help chapter.
- **Documentation gap:** the stale design claim of 36 admin routes / 15 merchant routes is superseded by the current 37 / 16 counts.

## 8. Verification and tests

- `tests/e2e/admin/shell.spec.ts` checks that every navigation destination renders, that role/authority-hidden sections behave, that direct access to a denied page redirects, and that the shell is responsive.
- `tests/e2e/exhaustive/exhaustive-admin-surface.spec.ts` enumerates the admin route list, including `/guide`, `/academy`, and `/settings/checkout-help`.
- `tests/e2e/exhaustive/exhaustive-merchant-surface.spec.ts` enumerates merchant portal routes.
- `tests/e2e/exhaustive/exhaustive-checkout-surface.spec.ts` enumerates the checkout surface.
- `tests/e2e/admin/global-search.spec.ts` verifies deep links to records open the expected drawers.

These suites require a running stack and are skipped without the live/edge services.

## 9. Source references

### Old design sections

- `design/06-ui/portal_ui_implementation_plan.md` — page and shell rollout.
- `design/10-fixes/_0001_operator_cases.md` — operator-case and inquiry workflow.
- `design/07-guides-and-academy/guide_system_design_and_content.md` — current guide routes, context map and content.

### Code paths

- `admin-front/src/router/index.ts`
- `admin-front/src/layouts/sections.tsx`
- `admin-front/src/pages/**`
- `merchant-front/src/router/index.ts`
- `merchant-front/src/layouts/sections.tsx`
- `merchant-front/src/pages/**`
- `checkout-front/src/router/index.ts`
- `checkout-front/src/pages/public/not-found/index.tsx`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/code-surface-map.md`

## 10. Change history

- 2026-11-03 — Initial canonical route catalog. Confirms 37 admin protected routes and 16 merchant portal routes, records missing UI authority gates, the broken 9.4 help chapter placement, and the checkout 404 recovery bug.

## Security hardening (2026-11-05)

`AdminPlatformSettings` and `AdminCheckoutHelp` are gated by `settings:read`/`settings:write` (plus the security fallback); the backend still enforces the same authorities. The settings workspace deep links use `?section=` and `?open=`.

The `VITE_AUTHORIZED` bypass was removed. The route authority table moved to `src/utils/routeAuthorities.ts` with a default-deny guard. `PUBLIC_FOR_AUTHENTICATED` covers Dashboard, every Guide reader route and every Academy route (the Team page keeps its own `SECURITY_ADMIN` check); `AUTHORITY_ALIASES` normalizes dotted and colon forms. AdminUsers/Detail accept `user:read`/`user:write`/`security:*`, AdminPlatformSettings accepts `settings:read`/`settings:write` (plus the security fallback), and PricingControls includes `liquidity.read`. These checks are advisory; core enforces authorities. Any route not in the table is denied to authenticated users unless it is in `PUBLIC_FOR_AUTHENTICATED`.

## Admin UI completion: six new routes (2026-11-06)

Six protected children were added to `admin-front/src/router/index.ts` (and the sidebar in `layouts/sections.tsx`, authorities in `utils/routeAuthorities.ts`, guide context-map screens). The numbered table in 3.2 and the "37" counts in this part predate the Guide/Academy routes; the router now has **60** protected children (the six below included), so treat the table as a historical catalog and this section as current for these routes.

| Path | Name | Sidebar section | UI authority | Backend authority | Purpose |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `/wallets` | `Wallets` | Onboarding | `merchants.read` or `support.read_merchant` | `merchant:read` (freeze `merchant:write`) | Cross-merchant wallets: KPI strip, live/checkpoint balance ("Restricted" for non-financial roles), freeze (immediate) / unfreeze (approval) from the row menu. **Inspect** (or the wallet id) navigates to `WalletDetail`; `?open=<id>` redirects there. "Inspect GL account" still opens the GL drawer. |
| `/wallets/:id` | `WalletDetail` (`meta.parentName: Wallets`) | Onboarding | same as `Wallets` | `merchant:read` (freeze `merchant:write`) | Wallet details page replacing the old wallet drawer: header with status badge, frozen banner, pending approvals, Freeze/Request unfreeze, Refresh; metric strip (live, checkpoint, posted since checkpoint, pending cash-outs). `?tab=` (`overview` default, `statement`, `links`, `activity`): Overview (details card, shard table with a padded **Total** row and a shards-vs-live-balance integrity badge), Statement (`AccountLinesTable`: server-paginated posting lines with side/reference-type/date filters, search, totals of the whole filtered set, links to the source record and to the journal entry drawer), Links and cash-outs (assigned applications, last 10 cash-outs), Status history (`/wallets/:id/audit-events`: when, action, change, reason, by, approval). Merchant 360 and the application drawer link here. |
| `/applications` | `Applications` ("Applications & Channels") | Onboarding | same | `merchant:read` / `merchant:write` | Tabs Applications, API Tokens, Payment Links, POS Terminals; the API-tokens tab lists every token with its environment, scopes and IP allowlist (stored CIDRs stay visible when the switch is off) and can revoke; Applications shows rail-whitelist pills plus token/IP-allowlist counts; drawer with rail whitelist, redirect domains, API tokens (revoke), link cancel, terminal status; suspend immediate, reactivation and policy edits go to approval. `?tab=tokens\|links\|pos`, `?open=<id>`. |
| `/transactions` | `Transactions` ("Transactions & Webhooks") | Operations | `merchants.read`, `support.read_merchant` or `attempt:read` | `attempt:read` (+`merchant:read`/`finance:read`) | Tabs Payment Attempts and Inbound Webhooks (verified / unmatched filters); the attempt drawer shows summary, step logs, inbound events and the checkout retry group as structured rows. |
| `/credential-sets` | `CredentialSets` | Gateways | `credentials.manage` or `gateways.edit` | `credential:read`/`gateway:read`, `credential:write` | Vault entries: create, rotate, verify, revoke (reason); secrets are write-only. `?highlight=<id>` (from search hits and Merchant 360). |
| `/finance/journal-entries` | `JournalEntries` | Finance | `profit.read` or `liquidity.read` | `finance:read` | Double-entry explorer: balanced badge, T-account drawer, GL account drawer; `?glAccountId=`, `?open=`. |
| `/system/jobs-outbox` | `JobsOutbox` ("Jobs & Outbox") | Operations | `security:read` | `security:read` / `security:write` | Outbox and audit-outbox monitors (no retry exists), background-job requeue, failed-notification retry. The metric strip also shows the ledger automation: shards behind their checkpoint (with the most pending lines), shards failing the checkpoint proof, and the last shard scaling. |

Existing routes that changed: `Invariant` is now "Ledger Audit & Invariant" with per-account actions (shards and lines, journal entries, checkpoint rollup); `MerchantDetail` shows the Wallets tab to every `merchant:read` role and gained interactive wallets/applications, structured beneficial owners, KYB revalidation, access rows and pending-change diffs; `Gateways` gained a route-health drawer; `Liquidity` shows route daily-cap utilisation; `GatewayRoutes`, `AdminPlatformSettings`, `Reconciliation`, `AmlRules`, `Rails`, `Approvals`, `AuditLog`, `Disputes`, `PricingControls` lost their raw-JSON views/inputs (see `admin-ui.system`). The GL account drawer (`GlAccountDrawer`) shows the routing width, a derived checkpoint status badge, a per-shard table (balance, lines, pending, checkpoint, checkpoint age, status, padded Total row), the paginated Lines table, "Run checkpoint rollup" (verifies every shard, names a failing one) and "Set shard count" (`finance:write`, reason, audited) and, per failed shard, **Repair** (`ShardRepairModal`: preview from the journal; an intact shard is recomputed at once with a reason, a damaged one is submitted to Approvals as `GL_SHARD_REPAIR`). Shared drawers are opened by id prop and clear themselves on `close`: `JournalEntryDrawer`, `GlAccountDrawer`, `WalletDetailDrawer`, `ApplicationDetailDrawer`. `attempt:read` was added to `AUTHORITY_ALIASES` (no portal equivalent).

Gaps: the dashboards/global search still route `payment_attempt` hits to Merchant 360's transactions tab (a test pins it; `Transactions?open=` would be a one-line change); approvals' "Open subject" has no target for `WALLET`/`APPLICATION`/`POS_TERMINAL`; merchant users open the `AdminUserDetail` route (works: `GET /users/:id` serves any user id).

## Remediation round 2 (2026-11-08): invitation route

`/accept-invitation` (`pages/public/auth/accept-invitation`) is a public route reached from the invitation message; the Users page creates users without a password and shows invitation state with a re-invite action; the login page links to nothing new.

## Reporting Studio completion, incidents and filing adapters (2026-11-10)

- `/reporting-studio` (`AmlReportingStudio`) now includes a workbook-template card on XLSX schemas: upload, analysis summary, named-range/sheet/column mapping and save; a rule-schema override panel that submits each rule's XML/XLSX/DOCX binding for approval; DOCX as a schema format with a narrative-JSON definition; and a "Filing adapters" route is available from the Compliance menu.
- `/incidents` (`Incidents`) is the expanded incident workspace: filters, severity/status metrics, create dialog and a detail drawer with Overview (timeline timestamps, impacted services, links), Timeline, Responders, Actions, Communications and Postmortem. Status transitions are offered only when the core lifecycle allows them; a regulatory report can be drafted from the incident.
- `/filing-adapters` (`FilingAdapters`) lists manual/HTTP adapters, shows authority/kind/status/endpoint/last use, creates an adapter with an HTTPS endpoint and optional encrypted auth secret, and disables an adapter. The AML report drawer offers an active HTTP adapter and a "File via adapter" action for an APPROVED report.

All three routes are gated by `aml.read_confidential` at the edge/UI; writes are re-checked by core.

## Final compliance UI sweep (2026-11-10)

- `Incidents` now uses the shared `ApiTable`/`TableRowActions` surface with server pagination, search, status/severity/category filters, correct server summary metrics, row actions, refresh and confidential badge. The detail drawer resets transient state, preserves the active tab on refresh, supports editing incident facts, commander/reporter names, affected merchant/attempt IDs, regulator notification, link removal, responder acknowledgement/release, full action status changes, communication bodies, postmortem due date and a link to the drafted report.
- `FilingAdapters` uses the shared table surface and exposes edit, re-enable/disable approval requests, secret-present state, endpoint display, confirmation and maker-checker messaging. The create/edit form never sends a blank secret (so an existing secret is kept).
- `AmlReports` filters include INCIDENT, the generic draft dialog no longer offers INCIDENT, and the drawer shows `filingChannel`, external submission history, adapter filing confirmation and reset-safe adapter selection. `AmlReportingStudio` labels DOCX correctly, preserves template analysis after upload, and offers analyze/download/remove plus narrative, total and prototype-row mappings.

## Object & Asset Storage route

| Route | Name | Page | Authorities |
| :--- | :--- | :--- | :--- |
| `/system/object-storage` | `SystemObjectStorage` | `pages/system/object-storage/index.tsx` | `system:storage:read`, `system:storage:admin`, `system:storage:legal-hold` | Operations |

The nav entry is under **Operations** ("Object & Asset Storage") and the route-authority
aliases normalize the colon names to `system.storage` for the UI guard. The page has server-paginated/filtered object and access-log tables, a real quarantine query, a full detail drawer, legal-hold approval requests and maintenance confirmation/results.

## v38-v39 sandbox pages (2026-11-13)

New routes and a "Sandbox & Fake Rails" sidebar section: `/sandbox/overview` (plane/Fake Rails health, reference readiness, sync audits, per-merchant reset and global reset), `/sandbox/merchants` (portfolio table with summary, filters and seed/reset actions), `/sandbox/merchants/:id` (sandbox merchant detail with wallets, applications, links, payments, cash-outs, disputes, Fake Rails accounts and audits) and `/sandbox/fake-rails` (tabbed accounts, clearing pools/statements, chaos scenarios and transaction tables). All use the amber sandbox banner, standard tables/filters/drawers/export and call `/api/v1/admin/sandbox/*` only.

A "Sandbox Live Mirror" section maps `/sandbox/mirror/*` to the real admin pages: merchants, wallets, applications, transactions, approvals, audit log, operator cases, disputes, adjustments, cash-outs, reconciliation, pricing/profitability/liquidity, journal entries, invariant, credential sets, gateways/routes, reports, platform settings, jobs/outbox and object storage. Mirror pages are open to any signed-in staff member (the sandbox data is isolated), use the same `SandboxBanner`, and Exit sandbox returns to the Live page. The Guide context map's `Sandbox` screen covers the Studio and all mirror routes.

## Dashboard gross volume metric (2026-11-16)

The Dashboard **Gross Volume** card sums `payment_attempts.total_charged_amount` only for attempts created in the selected period with `status = SUCCEEDED` and `currency = LYD`. The card sub-label now shows the number of succeeded LYD attempts behind that figure. The snapshot export carries the same `gross_volume` value plus `gross_volume_attempts`. Before this change the metric summed every attempt in the success status set (`SUCCEEDED`, `PARTIALLY_REFUNDED`, `REFUNDED`, `DISPUTED`) across every currency while the card always displayed “LYD”. Success Rate, the Attempts By State chart and the Volume chart keep their existing definitions (`core-back/api/internal/admin.ts` `GET /stats/overview`).

## Dashboard all-time queue metrics (2026-11-16)

**Open Action Queues** is a current-state count, not a period count: pending approvals (`DRAFT`/`PENDING_REVIEW`), open operator cases (`OPEN`/`IN_PROGRESS`/`PENDING_CHECKER`), open join requests and open AML cases (`OPEN`/`IN_REVIEW`/`PENDING_CHECKER`/`FROZEN`/`ESCALATED_STR`). Its sub-label now names all four sources and carries **All time (not period-filtered)**. **Unknown Backlog** counts every `UNKNOWN` payment attempt, so its sub-label carries the same all-time note before the oldest age. Only Gross Volume, Success Rate, the Attempts By State chart, the Volume chart and Reconciliation use the selected period.

## Dashboard success-rate denominator (2026-11-16)

The **Success Rate** card is `attemptsSucceeded / attemptsCounted`. Successes are `SUCCEEDED`, `PARTIALLY_REFUNDED`, `REFUNDED` and `DISPUTED`; counted attempts add `FAILED` and `UNKNOWN`. Pending/in-flight attempts and deliberate/no-processing outages (`CANCELLED`, `EXPIRED`, `BLOCKED`) are excluded from the denominator, so the rate measures payment-processing outcomes rather than the whole attempt volume. The card sub-label shows `N succeeded / M counted`; the Attempts By State chart and the snapshot's `attempts_total` still include every attempt created in the selected period. The API returns `attemptsCounted` with `successRate`.

## Route health drawer (2026-11-16)

The **Routes** table's primary row action opens a 760 px health drawer instead
of opening the editor. The drawer separates effective, computed and override
state; shows canary percent/maximum, consecutive failures, probe counters,
last/next probe, override reason/expiry/actor, recent sample windows, probe
history and the newest state transitions. It can run a read-only probe, request a
forced `HEALTHY` (second approval), force `DEGRADED`/`OPEN_BREAKER` immediately,
or clear an override (second approval when the computed state is healthier).
The table Health cell marks a forced route. Edit is now the overflow action.
The Dashboard Route health card shows forced and conflict counts. See
`core.route-health`.

## Safeguard checklist and UX pass (2026-11-23)

- **Login** adds “Resend code” with a 30-second cooldown (restarted on success or failure), a new challenge ID, and “Copy sign-in diagnostics”. Accept-invitation shows password visibility, the 12-character/phone/match readiness list, and the country-code hint.
- **Approvals** links `WALLET` to the wallet page, `APPLICATION` to `Applications?open=<id>`, and `POS_TERMINAL` to `Applications?tab=pos&search=<id>`; the Applications page now watches `?tab` and seeds the POS search from `?search`. The maker name links to the user detail. The subject-type filter includes `BACKUP_POLICY`, `STORAGE_LEGAL_HOLD` and `GL_SHARD_REPAIR`.
- **Exports and destructive actions** across users, merchants, AML, incidents, gateways/rails/routes, finance, reconciliation, disputes, adjustments, cash-outs, operator cases/inquiries, backups, object storage, settings, report engine, sandbox and academy use the shared `FormChecklist`; most also submit the checked keys for audit. The checklist is an advisory UI gate; `ADMIN_SHOW_CHECKLISTS=false` hides it and sends no keys.
- **Copy summaries** were added across the same pages. Clipboard summaries mask email identifiers and omit object-storage bucket/key paths; they remain client-side actions (not server-audited).
- **Incidents** gained audited list and summary exports (with the 5,000-row truncation warning) and transition/communication checklists.
- **Report Catalog/Studio/Chrome** gained run, publish, reconcile and suspension checklists; version-row publish and chrome set/clear default open the publish checklist instead of bypassing it. The migration queue exports with a checklist.
- **Academy** adds lab draft persistence (per user and lab, content-version checked, cleared on completion/reset), an exam briefing with three explicit acknowledgements, certificate copy ID/verification/share actions, a team progress export and copy summary. The certificate page fetches the opaque `publicId`/`displayId` issuance identifier from `GET /academy/certificates/:trackId/verification` and builds the public URL from `academyCertificateVerifyUrl`; Security Admins can revoke an issuance by its display ID from Team progress.
- **Sandbox** reset, seed, scenario and transaction actions use checklists; the merchant reset requires `confirm: "RESET"`.
- **Guide** adds a reading-progress bar, copy-link actions, version-aware read counts and edge-case deep-link scrolling.

- **Currency selector (2026-11-24).** Dashboard and merchant 360 monetary cards follow the selected reporting currency; the dashboard sends `currency` to `/stats/overview` and `/stats/export`, and merchant 360 uses the stats response currency instead of the first wallet.

## Accuracy remediation: dashboard, adjustments and jobs (2026-11-25)

- The Dashboard now renders the fifth metric tile **Webhook Inbox Lag** from `webhookInboxLagSeconds` (target under 30 s). The actual metric strip is Gross Volume, Success Rate, Open Action Queues, Unknown Backlog and Webhook Inbox Lag; the header pill is `Operational`.
- The Adjustments page consumes `?attemptId=` and `?merchantId=` and pre-fills the create form, so **Create refund/adjustment** from the Transaction drawer no longer opens an empty page.
- The Jobs & Outbox type filter includes `REFUND_INQUIRY`.
- The Journal Entries unbalanced tile includes entries with zero lines, not only entries whose lines do not sum to zero.

## v46 authentication and communication settings routes (2026-11-26)

Public admin routes `/forgot-password` and `/reset-password` complete the
email-OTP reset flow. The login MFA copy uses the server's `deliveryChannels`,
and the invitation page makes the phone optional. Platform Settings adds a
**Communication** tab (`CommunicationTab`) with email/SMS/Google status,
missing-field diagnostics, last test/delivery results and "send test" actions
for `settings:write`; the shell shows a warning banner while merchant auth is in
maintenance. Typed setting namespaces: `communication.email`,
`communication.sms`, `communication.policy` and `auth.google`; secret fields are
password controls with a stored placeholder and are never echoed by the API.

## Tables Filters and Exports

> Status: `partial` · Last verified: 2026-11-23

## 1. Purpose and scope

The table primitives (`Table`, `TableFilters`, `TableRowActions`, `HeaderFooter`, `ApiTable`, filter types, status tone and the table CSS) live in `packages/ui/src/data/table/**` and are shared by every portal. This part owns the admin table layer built on them: `DataTable`, `tableRegistry`, `referenceOptions`, the admin XLSX/export and summary-export cards, and the runtime checklist flags that gate export/action checklists.

It does not own the business meaning of each column or the backend list endpoints. Those belong to the page and API parts. It also does not claim that every portal uses the same table features: merchant and Fake Rails reuse the shared primitives on their own registry-like pages, while checkout uses only a minimal subset.

## 2. Design intent (extracted and synthesized from ./design)

The v2 design intends tables to look operational rather than decorative:

1. **Compact single-line rows.** Approximately 40 px tall, 16 px horizontal cell padding, 20 px on first/last cells, text truncation around 240 px, no wrapped action stacks.
2. **No semantic row paint.** Status is expressed by `StatusBadge` pills and small dots, not full-row rainbow tints.
3. **One action hierarchy.** A single 26 px primary action plus a 26 px overflow menu. Action columns must not stack multiple `VBtn` elements.
4. **Collapsible filters.** Filters live in a padded surface under the toolbar, with an active-filter count and removable chips, rather than in an always-open gradient box.
5. **Stable chrome.** Toolbar, filters, table card, and footer use explicit padding tokens and the `.pg-table-card` class.
6. **Predictable exports.** Every spreadsheet export goes through the shared XLSX pipeline, with translated headers, styled header rows, frozen header row, widths, and a stable title.
7. **Human checklist before risky exports.** Summary/export cards can require checklist items; deploy flags can hide checklists without changing behavior.
8. **Actions are always reachable.** The action column is sticky to the inline end, so the visible primary action and the overflow trigger never require horizontal scrolling. A row-level context menu offers the same actions at the pointer (right-click) and from the keyboard (`Shift+F10`); the menu lists the primary action first, then the overflow items. The sticky trigger remains the touch path and the accessible baseline; links and form fields keep their native context menu.

## 3. As-built architecture

- The shared `MonitorTable` used by Jobs & Outbox declares every prop it reads in its `dc(...)` call (`title`, `url`, `listKey`, `headers`, `filters`, `initialFilters`, `refreshSignal`, `rowColor`, `searchable`) and uses `props.filters ?? []` before `buildFilterQuery`; a missing props declaration previously made `filters` undefined and crashed the page with `undefined.reduce`. The contract is pinned by `admin-front/src/pages/system/jobs-outbox/components/__tests__/MonitorTable.test.ts` and `tests/e2e/admin/jobs-outbox.spec.ts`.

### 3.1 Components

| Component | File | Responsibility |
| :--- | :--- | :--- |
| `ApiTable` / `PgApiTable` | `packages/ui/src/data/table/PgApiTable.tsx` | Page-driven server fetch. The parent supplies `onRefresh`, data/total extractors, headers and optional filters. Supports local search suppression, refresh hooks, and XLSX export of the rendered page. |
| `DataTable` | `admin-front/src/tables/DataTable.tsx` | Either local data mode or "server" mode driven by a `server` prop or `tableRegistry[route.name]`. Server mode fetches one page of up to 200 rows and paginates locally. Persists server search/filter/sort state in `sessionStorage`. |
| `Table` / `PgTable` | `packages/ui/src/data/table/Table.tsx` | Renders the table, compact row styling, selection, column filters, row tone, and cell rendering. |
| `TableFilters` | `packages/ui/src/data/table/TableFilters.tsx` | Renders filter controls by type, active chips, summary text, a mobile/desktop surface, and an injection key so the toolbar can toggle filters. |
| `TableRowActions` | `packages/ui/src/data/table/TableRowActions.tsx` | One optional primary action plus a right-aligned overflow menu. Supports danger/disabled/hidden items and dividers. It also binds the row context menu (`contextmenu` + `Shift+F10`), shares the menu panel with the overflow trigger, and owns the one-open-menu coordinator. |
| `HeaderFooter` | `packages/ui/src/data/table/HeaderFooter.tsx` | Desktop/mobile toolbar and pagination, search, refresh, filter trigger, record count, XLSX button, and `useTableXlsx`. |
| `tableRegistry` | `admin-front/src/tables/tableRegistry.ts` | Maps a route name to a URL, list key, filters, default sort, optional storage key, params, and row mapper. |
| `filters` | `packages/ui/src/data/table/filters.ts` | Filter union type, active-state detection, query mapping, and server config type. |
| `referenceOptions` | `admin-front/src/tables/referenceOptions.ts` | Cached `/options/:kind` loaders for merchant/rail/gateway/user/wallet filters. |
| `statusTone` | `packages/ui/src/data/table/statusTone.ts` | Status-to-tone mapping used by filters and status pills. |

### 3.1.1 Row context menu and sticky action column (2026-11-07)

- **Sticky action column.** `.table-wrapper .pg-col-actions` is `position: sticky; inset-inline-end: 0` with an opaque surface background, a header above the body cells, and the hover surface on `tr:hover`. Removing `.modern-table { overflow: hidden }` was required so the sticky cell resolves against `.table-wrapper` (the actual horizontal scroll container).
- **One integration point.** `TableRowActions` finds its row (`root.closest("tr")`) on mount, marks it with `data-pg-row-actions-bound="true"`, and binds `contextmenu` and `keydown`. No page changes are needed; `MiniTable` rows that use the same component are covered too. The first action cell in a row owns the binding.
- **Context menu semantics.** Right-click opens the shared menu at the pointer through a hidden fixed activator; Vuetify flips it near the viewport edge and handles RTL. The activator's element ref MUST be composed with the one Vuetify passes in `activatorProps.ref` (`composeActivatorRef`): a second `ref` on the same element, before or after the spread, replaces Vuetify's and the menu then has no anchor and opens at the top-left of the page (found and fixed 2026-11-08; the same applies to the overflow button, whose focus return depends on its own ref). The e2e specs assert the menu position against the pointer. The menu always contains the primary action first (disabled/loading respected), a divider, then the visible overflow items. `hidden`/`disabled`/`dividerBefore` behave exactly as in the overflow menu.
- **Native exclusions.** `a`, inputs, text areas, selects, contenteditable fields, `@pg/ui` field/checkbox/switch/choice controls and `[data-no-row-context-menu]` keep the browser menu. Right-clicking a button (including the action buttons) opens the row menu.
- **Keyboard and focus.** `Shift+F10`/the ContextMenu key on any focused, non-editable element in the row opens the menu anchored at the action cell. Opening moves focus to the first enabled item; `Escape` is handled by a capture-phase window listener (so it also works when another overlay owns the global-top flag and when focus stayed on the row) and `restoreFocus()` returns focus to the overflow/primary button. The visible action button remains the accessible baseline.
- **One menu at a time.** A module-level closer is registered when either the overflow or the context menu opens; opening another row's menu closes the previous one. The button and context menus share the same panel renderer (max-height `min(70vh, 420px)`, internal scrolling).
- **Scope.** Admin shared tables (`ApiTable`/`DataTable`/`DataPage`) and `TableRowActions` used inside `MiniTable` rows. Custom inline action cells that do not use `TableRowActions` are not covered. The merchant portal uses the same `packages/ui` component, so both get the behaviour from one implementation.

### 3.2 Filter types

`filters.ts` supports six filter types:

| Type | UI | Query behavior |
| :--- | :--- | :--- |
| `text` | Text input | `[query ?? key]=value` |
| `data-autocomplete` | Local options, optional multi-select | Comma-joined values under `query ?? key` |
| `api-autocomplete` | Debounced option loader, optional multi-select | Comma-joined values under `query ?? key` |
| `boolean` | True/false option set | String `true`/`false` under `query ?? key` |
| `number-range` | Min/max number inputs | `<key>Min`/`<key>Max` unless `queryMin`/`queryMax` override |
| `date` | Date range | `from`/`to` unless `queryFrom`/`queryTo` override |

`filterToQuery` ignores inactive values. `activeFilterCount` powers the toolbar badge. `isFilterActive` treats arrays as active only when non-empty, and objects as active only when at least one nested value is set.

### 3.3 Registry coverage (19 configurations)

| Registry key | List key | Filters |
| :--- | :--- | :--- |
| `Gateways` | `gateways` | 6 |
| `AuditLogs` | `auditLogs` | 4 |
| `Users` | `users` | 3 |
| `Rails` | `rails` | 5 |
| `GatewayRoutes` | `routes` | 6 |
| `Merchants` | `merchants` | 13 |
| `JoinRequests` | `joinRequests` | 6 |
| `KybReview` | `kybDocuments` | 12 |
| `Approvals` | `approvals` | 9 |
| `AmlCases` | `cases` | 6 |
| `AmlScreenings` | `screenings` | 6 |
| `AmlRules` | `rules` | 5 |
| `AmlReports` | `reports` | 5 |
| `Adjustments` | `adjustments` | 6 |
| `CashOuts` | `cashouts` | 5 |
| `Disputes` | `disputes` | 8 |
| `OperatorCases` | `cases` | 9 (including `caseType`) |
| `GatewayInquiries` | `schedules` | 8 |
| `Reconciliation` | `sources` | 1, with storage key `pg.admin.reconciliation.sources` |

`referenceOptions.ts` caches option lookups per `kind:search` key and requests `/options/:kind` with a search string and `limit=50`.

`Disputes` also exposes the `attemptId` text filter (`Attempt ID`, placeholder `Attempt UUID`). The attempt detail drawer deep-links `/disputes?attemptId=…&merchantId=…`; the page starts on All with those filters, keeps the attempt/merchant scope when switching Open/Resolved, and removes the route scope when filters are cleared.

### 3.4 Session persistence

Only `DataTable` server mode persists state:

- Default key: `pg.table.<route.name>`.
- Override key: `server.storageKey` (used by `Reconciliation`).
- Persisted fields: search, filter values, sort key, sort direction.
- Restored on component initialization; writes are best-effort and swallow storage errors.
- Local `DataTable` mode and `ApiTable` do not persist table state.

### 3.5 Server-mode data flow

`DataTable` chooses its server config from `props.server` or `tableRegistry[String(route.name)]`. When server mode is active:

1. It restores persisted state from `sessionStorage`.
2. It calls the configured URL with `page=1`, `pageSize=200`, optional `search`, `sortKey`, `sortDirection`, `buildFilterQuery(...)`, and any configured params.
3. It reads rows from `payload[listKey] ?? payload.rows ?? payload.items ?? []` after unwrapping `payload.data ?? payload`.
4. It reads `payload.total`, applies an optional mapper, then paginates the fetched rows locally.
5. It schedules fetches with a 300 ms debounce after search/filter/sort changes.

This is a hybrid: the first fetch is server-side, but pagination beyond the fetched 200 rows is not.

`ApiTable` instead delegates paging to the parent's `onRefresh` callback. It sends the configured API request for the page and uses the parent-provided data/total extractors. It can filter the already-fetched page locally unless `localSearch={false}`.

### 3.6 XLSX pipeline

`admin-front/src/utils/xlsx/templateDownload.ts` is the shared spreadsheet engine. It uses `exceljs` for styled workbooks and `xlsx` (SheetJS 0.20.3, installed from `cdn.sheetjs.com` since GAP-029) for reading/upload and CSV conversion.

`xlsxUIPipeline` exposes:

- `downloadXlsxFromHeadersAndData` — styled workbook from typed headers and rows.
- `downloadXlsxFromCsvText` — parses CSV text and converts it into the same styled workbook.
- `downloadXlsxFromCsvLines` — joins CSV lines and delegates to the text path.
- `uploadXlsxFromHeadersAndData` — reads the first sheet, maps header text to keys, applies validation rules, and returns valid/invalid rows.

Table exports use `useTableXlsx` in `HeaderFooter.tsx`:

- Headers with a `value` accessor are translated and exported; headers without `value` are skipped.
- Cell values come from the header accessor or an empty string.
- The workbook title is the translated table title and is normalized to `.xlsx`.
- The export covers the currently rendered page only.

Summary exports occur on 20 pages via `SummaryExportCard` and on additional pages via direct `downloadXlsxFromCsvLines` calls (academy, dashboard, finance, merchant detail and others). The server endpoints return summary JSON or CSV-like metric rows; the client converts them to the same styled workbook.

### 3.7 Summary export cards and checklists

`SummaryExportCard` renders:

- A title and optional export button.
- An optional `FormChecklist`.
- A `MetricStrip` of headline metrics.
- A default slot for extra content.

Pages that use it include adjustments, AML cases/reports/rules/screenings, approvals, audit logs, cashouts, disputes, gateways, join requests, KYB, merchants, operator cases, rails, reconciliation, routes, checkout help, platform settings, and users. The export button is typically disabled until the checklist is complete, and some pages also send the checked keys to the backend for audit.

### 3.8 Checklist and help-panel flags

`admin-front/src/constants/env/index.ts` controls visibility:

- `areChecklistsVisible()`:
  1. `window.__PG_RUNTIME_CONFIG__.showChecklists` when boolean.
  2. `showSnapshotExportChecklist` when boolean (legacy).
  3. `VITE_SHOW_CHECKLISTS`, then `VITE_SHOW_SNAPSHOT_EXPORT_CHECKLIST`.
  4. Default `true`.
- `areHelpPanelsVisible()`:
  1. `window.__PG_RUNTIME_CONFIG__.showHelpPanels` when boolean.
  2. `VITE_SHOW_HELP_PANELS`.
  3. Default `true`.

When checklists are hidden, page-side completeness computations generally become `true` and the checklist component returns `null`. This keeps the underlying action/export path unchanged.

`deploy/deploy.ts` writes both build-time Vite values and `runtime-config.js`; the runtime object wins at boot. `ADMIN_SHOW_CHECKLISTS` falls back to the legacy `ADMIN_SHOW_SNAPSHOT_EXPORT_CHECKLIST`.

## 4. Contracts and invariants

1. **Money is never formatted with floating point.** Table money cells use `MoneyDisplay` or decimal-backed utilities.
2. **Server table responses are envelope-shaped.** The shared code unwraps `data` and then the configured list key; pages must keep the list key current.
3. **Filters map to explicit query names.** Custom query names are declared in the filter definition, not hard-coded in pages.
4. **Table header exports use the rendered column accessors.** A column without `value` is not exported.
5. **All spreadsheet exports use the shared XLSX pipeline.** CSV-producing endpoints are converted client-side into the same workbook style.
6. **Export checklists are advisory UI gates.** The backend may also audit the submitted checklist keys, but the UI flag controls visibility only.
7. **Action columns use `TableRowActions`.** The compliance test fails a page action column that stacks multiple `VBtn` elements without it.
8. **Full-row semantic tints are not allowed.** The v2 table styling keeps neutral rows and a status badge.

## 5. Data / API / config / deployment surface

| Surface | Location |
| :--- | :--- |
| Shared table primitives | `packages/ui/src/data/table/**` |
| App table registry and DataTable | `admin-front/src/tables/**` |
| Table registry | `admin-front/src/tables/tableRegistry.ts` |
| Filter types and query mapping | `admin-front/src/tables/filters.ts` |
| XLSX engine | `admin-front/src/utils/xlsx/**` |
| Summary export card | `packages/ui/src/data/PgSummaryExportCard.tsx` |
| Checklist component | `packages/ui/src/data/PgFormChecklist.tsx` |
| Visibility flags | `admin-front/src/constants/env/index.ts` |
| Deploy flags | `admin-front/deploy` schema and `deploy/deploy.ts` |

Common export endpoints include `*/export` and `*/summary/export` routes in `admin-front/src/constants/urlsMap/index.ts`, for example:

- `v1/admin/users/export`, `v1/admin/users/summary/export`
- `v1/admin/merchants/export`, `v1/admin/merchants/summary/export`
- `v1/admin/approvals/export`, `v1/admin/approvals/summary/export`
- `v1/admin/operator-cases/export`, `v1/admin/operator-cases/summary/export`
- `v1/admin/settings/summary/export`, `v1/admin/settings/checkout-support/summary/export`
- The Academy team view has no server export; it exports the visible rows as CSV client-side (`TeamTable`, formula-injection guarded).

## 6. Operational usage

- Add a new server table: add a `tableRegistry` entry keyed by the route name, define the list key and filters, and ensure the page uses `DataTable` (not `ApiTable`) if it wants registry-driven server mode.
- Add a filter: prefer a registry definition so the filter surface and query mapping stay together; use `query`/`queryFrom`/`queryTo` when the API name differs from the UI key.
- Add a row action: use one primary action plus `TableRowActions` items; do not add two or three `VBtn` elements to the action cell.
- Add a summary export: use `SummaryExportCard` and `FormChecklist`, and route the download through `xlsxUIPipeline.downloadXlsxFromCsvLines` or the shared typed workbook function.
- Change checklist visibility: set `ADMIN_SHOW_CHECKLISTS`/`ADMIN_SHOW_HELP_PANELS` in deploy config; do not remove checklist controls from the page.
- Debug a missing export: confirm the header has a `value` accessor, the current page has rows, and the XLSX pipeline received a non-empty title.

## 7. Status and deviations

### Implemented

- Shared `ApiTable`, `DataTable`, `TableFilters`, `TableRowActions`, table chrome and filter query mapping.
- 19 registry configurations.
- Server-mode state persistence for `DataTable`.
- Styled XLSX export, CSV-to-XLSX conversion, and XLSX upload parsing.
- Summary export cards and audit-aware checklist keys.
- Runtime checklist/help-panel flags with deploy precedence.

### Partial

- "Server" mode is limited to the first 200 rows and local pagination.
- Table XLSX export is current-page only; full-result exports are not wired into the table header.
- Only `DataTable` server mode persists state; `ApiTable` re-fetches from its parent defaults after navigation.
- Filter state ownership is split: pages with custom filter surfaces can bypass registry definitions or duplicate them.

### Missing / deferred

- No shared keyset/server export endpoint used directly by the table toolbar.
- No automatic test that every registry `listKey`/filter matches its backend API.
- No generic column-visibility or saved-view system.

### Known bugs / risks

- **Data gap:** a result set larger than 200 rows paginates only within the first 200 fetched rows in `DataTable` server mode.
- **Export gap:** users may expect the XLSX button to export the full filtered result, but it exports only the current page.
- **Consistency risk:** `ApiTable` and `DataTable` have different persistence and search behavior, so two pages with similar tables can behave differently.
- **Documentation gap:** older design prose implies fully server-side pagination and all-dashboard replica reads; neither is true for this table subsystem.

## 8. Verification and tests

- `tests/e2e/admin/table-and-padding-geometry.spec.ts` checks compact rows, row-action discipline, filter padding, toolbar/table padding, and expanded filters.
- `tests/e2e/admin/create.spec.ts` checks table search behavior on gateway data.
- `packages/ui/test/governanceAudit.test.ts` checks `TableRowActions` existence, action-column discipline, no rainbow tints, no gradients, and the presence of the unified table components.
- `tests/e2e/admin/a11y.spec.ts` covers table accessibility basics.

No database is required for the unit/static compliance checks; the Playwright geometry suite requires the live stack.

## 9. Source references

### Old design sections

- `design/90-archive/superseded-ui/portal_ui_abstraction_and_modern_fintech_redesign.md` — v1 table, status, row-action and export intent.
- `design/06-ui/portal_ui_abstraction_and_modern_fintech_redesign_2.md` — v2 40 px rows, filter drawer/chips, summary export cards, checklist flags.
- `design/06-ui/portal_ui_implementation_plan.md` — as-built table and CSV-to-XLSX rollout.

### Code paths

- `admin-front/src/tables/ApiTable.tsx`
- `admin-front/src/tables/DataTable.tsx`
- `admin-front/src/tables/TableFilters.tsx`
- `admin-front/src/tables/TableRowActions.tsx`
- `admin-front/src/tables/tableRegistry.ts`
- `admin-front/src/tables/filters.ts`
- `admin-front/src/tables/HeaderFooter.tsx`
- `packages/ui/src/data/PgSummaryExportCard.tsx`
- `packages/ui/src/data/PgFormChecklist.tsx`
- `admin-front/src/utils/xlsx/**`
- `admin-front/src/constants/env/index.ts`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-11-03 — Initial canonical table/export part. Records the 19 registry configurations, hybrid 200-row server mode, current-page-only XLSX export, summary export surfaces, and runtime checklist flags.

## Registry slices (2026-11-06)

`components/Table/tableRegistry.ts` (keyed by ROUTE NAME) now spreads three area slices, `registry/commerce.ts`, `registry/ledgerOps.ts` and `registry/forms.ts`, so independent areas add filter configs without editing one shared literal. The approvals subject-type filter lists the new `WALLET` and `POS_TERMINAL` subjects. Pages with several tables (Applications: applications / API tokens / payment links / POS terminals; Transactions: attempts / inbound events; Jobs & Outbox) pass their filters explicitly to `ApiTable`. The API-tokens registry filters by lifecycle status, environment, IP-allowlist state, merchant, application and creation date.

## Safeguard/export extension (2026-11-23)

- **Summary exports added:** `GET /v1/admin/transactions/summary/export`, `/finance/journal-entries/summary/export`, `/gateway-inquiries/summary/export`, `/aml/incidents/summary/export`, `/aml/incidents/export` and `/academy/team/export` (the last is the first server-side Academy export; the old Academy CSV path remains client-side). The incidents export is capped at 5,000 rows and the UI warns when `truncated` is true.
- **Checklists on list exports:** every audited list export now receives the checked keys as a comma-separated `checklist` query; the backend allow-lists and audits them. Summary export cards keep the same contract.
- **Client-side exports/copies:** user access record, KYB review record, merchant execution history, report migration queue and sandbox summaries are generated client-side through the shared XLSX pipeline. Their checklists are UI-only and they write no server audit. Clipboard summaries mask email identifiers; object-storage copies omit the bucket/key path. These remain explicit residuals (GAP-073).
- **Hidden mode:** `ADMIN_SHOW_CHECKLISTS=false` hides the checklists, forces completeness true and sends an empty/absent checklist; core accepts the action and records an empty list. Visibility is not authorization.

- **Currency filters (2026-11-24).** Disputes/adjustments/cashouts summaries and finance profitability/liquidity accept `?currency=`. Reconciliation uploads send `currency`/`autoPost` and show the statement currency.

## Admin Guide and Academy

> Status: `partial` · Last verified: 2026-11-27

## 1. Purpose and scope

This part owns two employee learning products in `admin-front`:

- The Admin Interactive Guide at `/guide/**`: 14 books, 137 articles, glossary, safeguard cards, situation playbook, 140-case catalog, five simulators, reading paths, search palette, contextual help and read tracking.
- The Employee Academy under `/academy/**`: eight tracks, lessons with practice checks, simulated labs, server-graded certification exams, 12-month badges, certificates and a `SECURITY_ADMIN` team view.

It does not own the merchant guide or the checkout help center. The future-guide design is now implemented; its detailed implementation notes live in `06-guide-v2.md`.

## 2. Guide content pipeline

The canonical content is `design/07-guides-and-academy/guide_system_design_and_content.md` (a root duplicate with CRLF line endings is also accepted as a fallback).

`admin-front/scripts/extract-guide-content.ts` (`bun run content:guide`) parses only the `<!-- CONTENT:BEGIN -->` … `<!-- CONTENT:END -->` region, validates every cross-reference, enforces the design counts, and emits committed JSON into `admin-front/src/content/guide/generated/`:

| Artifact | Count / notes |
| :--- | :--- |
| `books.json` | 14 books |
| `articles.en.json` | 137 articles with headings, plain text, roles, UI status and related ids |
| `glossary.en.json` | 154 terms with aliases, Arabic term and related slugs |
| `cards.en.json` | 25 cards and 111 required checklist items |
| `playbook.en.json` | 32 situations with screens, cases and articles |
| `paths.json` | 8 reading paths (`ALL` plus seven staff roles) |
| `faq.en.json` | 60 quick answers |
| `data.json` | `ledger-events`, `visible-rails`, `attempt-transitions` |
| `context-map.json` | 32 screens (including `Transactions`, `Wallets`, `SystemBackups`, `SystemObjectStorage`, `AmlReportingStudio`, `Incidents`, `FilingAdapters` and `Reports`), the last being the `General` fallback |
| `error-codes.en.json` | 19 codes parsed from `b13-01` |
| `edge-cases.en.json` | 140 rows parsed from the v4.1 design |
| `meta.json` | `contentVersion`, deterministic `generatedAt`, counts and source SHA-256 |

The extractor output is deterministic and byte-stable. The content test re-runs it into a temporary directory and fails on drift, count changes, unresolved links, empty bodies, external URLs, missing context-map routes, missing widgets or a gzip total above 400 KB.

`scripts/overhaul-guide-and-academy-clarity.ts` is the content clarity gate. It labels every bare inline `[[a:…]]` / `[[c:…]]` / `[[s:…]]` / `[[g:…]]` token outside tables with a short natural title, skips code fences, table rows and already-labelled links, and supports `--check` (used by `guide-content.test.ts`). Table cells stay unlabelled because a `|` inside a link label would split the markdown cell; the readers shorten bare table links at render time instead. Parenthetical reference dumps are removed at render time (see §3), so the canonical prose preserves the links. The clarity overhaul (2026-11-07) rewrote 101 Guide articles (Books 2 and 4–12; Books 0, 1, 3 and 13 untouched) so each opens with a `:::summary` "In plain words" callout and a plain-language opening, and rewrote 40 Academy lessons as self-contained 350–600 word tutorials (all 51 lessons are now in that form); it also added short labels on bare references. Counts, ids, headings, check ids, quiz structure and table rows are unchanged. Each rewrite was validated mechanically and then reviewed independently against the old text and the code; the factual corrections that review found are listed in `design/07-guides-and-academy/guide_content_fixes.md` and `academy_content_fixes.md`. The authoring standard is §10.

## 3. Guide reader and navigation

Eight routes are registered with no authority gate:

| Route name | Path | Page |
| :--- | :--- | :--- |
| `AdminGuide` | `/guide` | Home: start here, role path, continue reading, books, tools, playbook |
| `AdminGuideBook` | `/guide/book/:bookId` | Ordered article list with per-book progress |
| `AdminGuideArticle` | `/guide/a/:articleId` | Reader with book outline, TOC, glossary, widgets, report and read toggle |
| `AdminGuideGlossary` | `/guide/glossary/:slug?` | A–Z glossary and deep-linkable term detail |
| `AdminGuideTools` | `/guide/tools/:tool?` | Five client-only simulators |
| `AdminGuidePlaybook` | `/guide/playbook/:id?` | Situation cards and linked cases/articles |
| `AdminGuideCards` | `/guide/cards/:id?` | Safeguard card catalog |
| `AdminGuideEdgeCases` | `/guide/edge-cases` | Filterable 140-case catalog |

`MarkdownView` uses `markdown-it` (`html:false`, `linkify:false`) and adds callouts, diagram fences, table scrolling, stable heading ids, article/card/situation/glossary links, glossary auto-linking (first occurrence per article, never in headings, links, code or table headers) and widget placeholders. The glossary popover is keyboard reachable and focus-trapped. Markdown and edge-case tables keep a `9.5em` minimum column width, so a table narrower than that budget scrolls horizontally inside its focusable wrapper (with themed thin scrollbars and contained overscroll) instead of compressing; cells use `overflow-wrap: normal` and never break a word letter by letter. The edge-case filter controls also cap at the row width so the page itself never overflows on a phone.

The clarity renderer adds:

- **Automatic parenthetical extraction.** Parenthetical pointers such as `([[a:b06-12]])`, `(see [[a:b07-03]])` or `(see [[a:b06-05]], [[a:b06-07]])` are removed from the sentence, deduplicated and rendered in a per-`##`-section **Related** tray of typed pills (`Guide`, `Screen`, `Playbook`, `Term`). Meaningful parenthetical prose is preserved: `(called rails, see [[a:b02-06]])` becomes `(called rails)`. Links extracted this way carry `data-ref-kind` and `data-ref-id`.
- **Short inline labels.** A bare `[[a:id]]` renders the target's short title (the clause before a colon, or at most 12 words) instead of dumping the full 10-to-15-word title into the sentence. The full title is still the anchor's `title` attribute.
- **Summary and reference callouts.** `:::summary` renders a warm "In plain words" banner for a two-sentence orientation at the top of an article; `:::refs` renders a "Where to go next" callout whose links explain why the reader would follow them. Explicit `:::refs` links are excluded from the automatic section tray to avoid duplicates.
- **Reference preview popover.** In the full reader (not compact embedded views), clicking a guide, screen or playbook pill opens a keyboard-accessible popover with the type badge, title, reading time or risk, a short plain-text body and two actions: **Stay here** and **Read full page →**. Compact views (`ContextHelpDrawer`, `SafeguardDialog`, Academy help drills) keep direct navigation so the hosting dialog is not covered.

## 4. Search and contextual help

`GuideSearch.ts` builds a lazy MiniSearch index over articles, terms, cards, situations, edge cases, quick answers and error codes. Both index and query normalisation lowercase text, strip Arabic diacritics/tatweel, unify alef/ya/ta-marbuta and convert Arabic-Indic digits. Searches use prefix matching, fuzzy 0.2 and `AND` with an `OR` fallback; results are grouped with at most eight per type.

`GuideSearchPalette` is mounted in the default layout. Ctrl/Cmd+Shift+K opens the guide palette on every admin route; Ctrl/Cmd+K always opens the global record palette (which also searches guide entries). The app-bar trigger and drawer "Search guide…" button also open the guide palette. Recent documents are stored under `pg.guide.recent`.

`PageHeader` automatically renders `ContextHelpButton`; a shared `ContextHelpDrawer` resolves the current route through `resolveGuideScreenForPath` (exact path, dynamic route, exact route name, longest segment-aligned page-directory prefix, then `fallbackScreenId`) and shows the screen summary, safeguard cards, situations and articles. The resolver never uses a broad prefix, so `/operator-cases` cannot capture `/transactions`. The drawer never unmounts the page. `SafeguardDialog` is mounted globally and `useSafeguard(cardId).confirm()` blocks 22 risky actions until every required box is ticked; Cancel resolves `false` without sending a request.

## 5. Simulators

Five deterministic client-only tools live in `components/guide/widgets/`:

- `TransformSandbox` uses the closed operation library and `decimal.js` rounding.
- `CryptoLab` computes HMAC-SHA256 and shows the exact canonical string, key byte length and output encoding.
- `LedgerExplorer` evaluates the 16 journal events with a tokenizer/`Decimal` expression engine (no `eval`).
- `VisibleRailsExplainer` implements the nine predicates and route-level checks.
- `AttemptStateExplorer` implements the teaching transition table, including `SAME` events and `UNKNOWN`.

Each tool has a Reset button, an explanation panel, bilingual labels and states that it is a teaching tool, not a real system. Unit tests cover the published transform, signature, ledger, visible-rails and attempt-state vectors.

## 6. Progress record

One JSON record per user in `users.academy_progress_json` (the column pre-dates the rebuild; no migration). It is shared by the Guide and the Academy.

```ts
AcademyProgress { schema:1; rev; startedAt; updatedAt; contentVersion; activeTrack?; integrityAcceptedAt?;
  guideRead: Record<articleId,{v,at}>; lessons: Record<lessonId,{at,v,checkScore:0|1|2}>;
  labs: Record<labId,{bestScore,attempts,passedAt?,criticalErrors,v}>;
  exams: Record<examId,{attempts[],open?,passedAt?,v}>; badges: {id,track,earnedAt,expiresAt,v}[] }
```

- **Browser-writable keys** are only `guideRead`, `lessons`, `labs` and `activeTrack`, through `PUT /api/v1/admin/academy/progress` with `{ baseRev, patch }`. The server ignores `exams`, `badges`, `contentVersion`, `rev`, `schema`, `integrityAcceptedAt` and `_server` in a patch, and drops lesson/lab ids that are not in the catalog.
- **Server-written keys** are `exams`, `badges`, `integrityAcceptedAt`, `rev`, `contentVersion`.
- **Merge rules** (server `engine/academy/progress.ts` and client `components/academy/progressMerge.ts` agree): lessons keep the later `at`; labs keep the max `bestScore`/`attempts`, the earliest `passedAt`, and `criticalErrors`/`v` from the best entry; `guideRead` keeps the later `at`. Keys are never deleted: un-reading a Guide article writes a tombstone `{ v: "", at }`.
- **Concurrency:** a stale `baseRev` returns `409 ACADEMY_REV_CONFLICT` with `details:{progress,rev}`; the client refetches, merges and retries once. `rev` also bumps on exam start/submit. The store compare-and-swaps on `User.updatedAt` (retry up to 4, then `ACADEMY_BUSY`).
- **Server-only state** lives in the same JSON under the reserved key `_server` (open exam sessions with question ids and opaque option ids, previous attempt's question ids, attempt counters, last submitted session ids). `publicProgress()` is the only exit and strips it, including from `GET /users/:id`. Stored size limit 64 KB (`413 ACADEMY_PROGRESS_TOO_LARGE`).
- **Legacy rows** (no `schema:1`, the pre-rebuild academy shape) are replaced by a fresh record that carries over only `guideRead`.
- **Client:** `useAcademyProgress` keeps the last record and a queue of unsent patches in `localStorage["pg.academy.progress"]`, stamped with the owner's user id (a record with no owner or another user's is dropped, never adopted; `setUserState` fires `pg:user-changed` on every login/logout/switch and `resetAcademyProgress` drops the in-memory singletons, with a generation counter so a request in flight for the previous user cannot write into the next user's state; before 2026-11-08 user A's queued patches could be sent under user B's token); a failed save never blocks learning and shows a "not saved yet" indicator. `useGuideProgress` (the Guide's hook) is a thin layer over it and one-time migrates `pg.guide.read`.

## 7. Academy (rebuilt 2026-11-04)

Specification: `design/07-guides-and-academy/academy_system_design_and_content.md` (Parts 0-II are the spec, Part III is the content; the file carries a dated repository note listing the reconciliations made during implementation).

### 7.1 Content pipeline

`admin-front/scripts/extract-academy-content.ts` (`bun scripts/extract-academy-content.ts`) parses only the `<!-- CONTENT:BEGIN -->` … `<!-- CONTENT:END -->` whole-line markers, validates every block and reference, deep-validates lab JSON, and writes deterministic output:

| Output | Content | Audience |
| :--- | :--- | :--- |
| `admin-front/src/content/academy/generated/` | `meta`, `tracks`, `modules`, `lessons.en` (markdown `body`, rendered `html`, `plainText`), `checks.en` (100 practice questions WITH keys), `labs.en` (WITH keys), `drills.en`, `pages.en`, `lab-vectors`, `exam-blueprints.public` (no question ids) | browser |
| `core-back/content/academy/exam-bank.json` | 224 exam-pool questions WITH keys + 8 blueprints | server only, never served |
| `core-back/content/academy/catalog.json` | tracks → lesson/lab/exam ids, lesson/lab titles, badge ids; no questions | server (eligibility, team view) |

Counts (asserted by `academy-content.test.ts`): 8 tracks, 11 modules, 51 lessons, 102 checks, 224 exam-pool questions (209 single, 13 number, 2 order; 44 critical), 16 labs / 92 tasks, 8 exams, 11 drills, 7 pages (+ `lab-vectors`). Generated output is ~75 KB gzipped (budget 600 KB). Exam-pool question ids never appear under `admin-front/src/content/academy/generated/`.

### 7.2 Tracks, badges, routes

`FOUNDATION` (everyone) plus one role track per back-office role (`OPERATOR`, `SUPPORT`, `FINANCE`, `COMPLIANCE`, `MLRO`, `GATEWAY_ADMIN`, `SECURITY_ADMIN`; the role enum and track ids coincide). A user's required tracks = Foundation + their role track. Badges last 12 months and show **Recertification required** when expired or when `meta.recertifyFrom` major is newer than the badge's `v`. Certification is evidence, not permission: nothing in the platform switches authorities on a badge.

| Route name | Path | Notes |
| :--- | :--- | :--- |
| `AdminAcademy` | `/academy` | My learning: active track, **Continue**, rings, badges, Guide reading progress |
| `AdminAcademyTracks` / `AdminAcademyTrack` | `/academy/tracks`, `/academy/track/:trackId` | modules, lesson/lab state, exam Locked (missing prerequisites in words) / Ready |
| `AdminAcademyModule` / `AdminAcademyLesson` | `/academy/module/:moduleId`, `/academy/lesson/:lessonId` | lesson = body, Read now list, two checks, **Mark lesson complete** (needs both checks answered and every reading article opened or read) |
| `AdminAcademyLab` | `/academy/lab/:labId` | lab runner |
| `AdminAcademyExam` | `/academy/exam/:examId` | briefing → runner → result |
| `AdminAcademyCertificate` | `/academy/certificate/:badgeId` | printable |
| `AdminAcademyTeam` | `/academy/team` | `SECURITY_ADMIN` only (`routesRoles`, `admin-back`, `core-back`) |
| `AdminAcademyHelp` | `/academy/help` | learner texts, trainer guide, optional live drills (staging only) |

All ten route names are in the Guide context map's `Academy` screen. No route has an authority gate except Team.

### 7.3 Labs (browser)

`components/academy/labScoring.ts` is pure and unit-tested against the 18 published vectors. Six task kinds: choice, multi, ledger, order, checklist, numeric. Rules: hint costs 1 point (floor 0); multi `max(0,(right-wrong)/totalCorrect)`; ledger compares Decimal cells per expected line and penalises non-zero cells on unexpected accounts, with a live Balanced/NOT BALANCED badge; order partial credit rounded down to 1 decimal; any critical option/wrong id is a critical error. Lab score = round(100·earned/possible); pass = ≥ `passPercent` (80) and zero critical errors. Labs are deterministic (no shuffle, no timers), make no network calls except saving progress, and show a "TRAINING — nothing here is real" ribbon and a `SANDBOX` badge. `progress.labs` keeps best score, attempts, first pass and the critical-error count of the best attempt.

### 7.4 Exams (server)

Endpoints under `/api/v1/admin/academy/` (admin-back proxy → `core-back` `/internal/admin/academy/`): `GET progress`, `PUT progress`, `GET exams/:examId/eligibility`, `POST exams/:examId/start`, `POST exams/:examId/submit`, `GET team`. admin-back rate-limits 60 requests/minute per user (`429 ACADEMY_RATE_LIMITED`). Merchant principals get `403 ACADEMY_BACK_OFFICE_ONLY`.

- **Eligibility:** role exams need a valid (not expired, not below `recertifyFrom`) Foundation badge; every lesson of the track completed; every lab of the track passed (`bestScore ≥ passPercent` and `criticalErrors == 0`, else `lab_critical`). Cooldown after a failed attempt (`cooldownMinutes`). After 3 consecutive failures each module below 70 % in the last attempt needs one of its lessons re-opened after that attempt. `missing[].text` names lessons and labs by title.
- **Start** requires `{ integrityAccepted: true }` (records `integrityAcceptedAt`; `page-integrity` is shown in the briefing). One open session per user per exam; a live session is returned again (`resumed:true`) with the same questions and option ids. The set is built deterministically from `sha256(userId:examId:attemptNumber)` → mulberry32: per-module seeded shuffle preferring questions not in the previous attempt, a floor of `criticalPick` critical questions (swaps inside the same module), seeded order shuffles, opaque random option ids per session. Starting consumes the attempt number and remembers the set even if never submitted (an abandoned session cannot be replayed for free). The start payload has no `correct`, `critical`, explanation, notes or refs.
- **Submit** grades 1 point per question (single/truefalse exact, multi all-or-nothing, order exact sequence, number `decimal.js` within tolerance, unanswered wrong). `scorePercent` rounds half up; pass = `scorePercent ≥ passPercent` and `criticalMissed == 0`. One submission per session (`422 ACADEMY_SESSION_USED`); a submit after expiry + 2 minutes is a failed attempt scored 0 (`expired:true`). A pass issues the track badge (`expiresAt` = +12 calendar months, replaces an older badge). Result items carry the answer, correct answer, `why`, option notes, refs and critical flag.
- **Audit:** `ACADEMY_PROGRESS` (key counts), `ACADEMY_EXAM_STARTED`, `ACADEMY_EXAM_SUBMITTED` (score, pass, critical missed, attempt number only), `ACADEMY_BADGE_ISSUED`, `ACADEMY_TEAM_VIEWED`. Answers and question ids are never logged.
- **Error codes:** 403 `ACADEMY_TEAM_FORBIDDEN`/`ACADEMY_BACK_OFFICE_ONLY`, 404 `ACADEMY_EXAM_NOT_FOUND`, 409 `ACADEMY_REV_CONFLICT`/`ACADEMY_BUSY`, 413 `ACADEMY_PROGRESS_TOO_LARGE`, 422 `ACADEMY_NOT_ELIGIBLE`/`ACADEMY_INTEGRITY_REQUIRED`/`ACADEMY_SESSION_EXPIRED`/`ACADEMY_SESSION_USED`.

### 7.5 Team view

`GET team` (`SECURITY_ADMIN` role, audited) returns one row per back-office user (`merchantId` null, status not `DISABLED`): name (email local part), role, maker/checker flags, required tracks, lessons/labs done vs required, badges with expiry, last activity and a status with precedence `RECERTIFICATION_REQUIRED` > `EXPIRING_SOON` (within 30 days) > `CERTIFIED` > `EXAM_READY` > `IN_PROGRESS` > `NOT_STARTED`. No question text, answers or per-question results. The page filters by role/status/search and exports the visible rows as CSV with a formula-injection guard.

### 7.6 Visual system v2 (2026-11-05)

The first rebuild (7.1-7.5) was functionally complete but visually foreign: it injected a private UI kit (`.ac-btn`, `.ac-chip`, `.ac-card`, `.ac-nav`, `.ac-skel`) through a runtime `<style innerHTML>` on every page, used glyph/emoji icons, mixed `--pg-*` and `--v-theme-*` tokens, and capped the whole Academy at `max-inline-size: 820px` inside the 1600 px `ScreenContainer` (the system container; the 820 px figure is the Guide's *reading measure*, not a page width). v2 re-expresses the same screens, content and behaviour in the admin design system (`00-ui-system.md`).

**Frame.** `components/academy/AcademyShell.tsx` renders `ScreenContainer > .ac-wrap > [page header, section toolbar, body, footer]`. Each page file passes its own `PageHeader` through the `header` render prop (the compliance gate requires the literal `PageHeader` in every route entry). The toolbar holds `ui/AcademyNav` (a segmented-tabs look built from real links; keeps `nav[aria-label="Academy sections"]`, the section stays lit on sub-pages, `aria-current="page"` only on the exact route) and the "not saved yet" `MetaPill`. The shell still loads the progress record on mount and flushes unsent patches on leave.

**Width and layout.** No page-level cap. Pages are grids: `.ac-grid` (auto-fill cards, `--ac-min`), `.ac-split` (main + sticky `.ac-aside`, one column below 1100 px; `.ac-split--reading` caps the main column at 920 px for the lesson, exam runner and review), `.ac-hero` (My learning). Only reading text has a measure (`.ac-prose`, 75 ch).

**Styles.** `src/styles/academy/{base,learner,lesson,lab,exam,team}.css`, imported once through `styles/academy/index.css` from `main.ts`. Tokens only (`--pg-*`), logical properties, flat hairline surfaces, no gradients, `prefers-reduced-motion` honoured, RTL via logical properties and `.ac-flip` for directional icons. The runtime `<style>` block is gone.

**Components.** Pages compose the shared primitives (`PageHeader`, `SurfaceCard`, `StatusBadge`, `MetaPill`, `MetricStrip`, `SegmentedTabs`, `EmptyState`, `DescriptionList`, `VBtn`) plus Academy atoms in `components/academy/ui/`: `StateIcon` (MDI state marker, always paired with words), `ProgressBar`, `Callout` (inline status message), `IconTile`, `trackMeta` (track icons, badge-state → tone). `BadgeChip` is now a `StatusBadge` inside `span.ac-chip[data-track]`; `ProgressRing` is a thin flat ring. Date helpers live in `components/academy/format.ts`.

**Screens (what changed).**

| Route | v2 |
| :--- | :--- |
| `/academy` | Hero card (active track, next-step sentence, one primary **Continue** link, three rings) + split: your tracks (progress, badge, make active) / certificates list with links, Guide reading, quick links. |
| `/academy/tracks` | Filter tabs (All · For my role · Certified) over a card grid with icon, badge state, facts, progress and Required/Active markers. |
| `/academy/track/:id` | Summary + timeline-style module cards; sticky **Exam readiness** aside (status, facts, missing prerequisites in words, exam link). |
| `/academy/module/:id` | Module list with "Up next" marker and previous/next module links. |
| `/academy/lesson/:id` | 75 ch article, Read now, progressive practice checks, finish card; sticky aside with the lesson checklist and the module outline; previous/next tiles. |
| `/academy/lab/:id` | Calm TRAINING/SANDBOX strip (warning tokens, no solid fill), task stage + sticky lab-progress aside, panels grid, token-based answer rows, ledger as a unified-table look with a Balanced badge, task-by-task result. |
| `/academy/exam/:id` | Briefing facts strip + requirements + integrity + coverage; runner with sticky timer/progress/question navigator aside; result with verdict, metrics, filterable review (All · Incorrect · Critical). |
| `/academy/certificate/:id` | Formal sheet (print CSS unchanged) + status/actions aside. |
| `/academy/team` | Status summary strip + the unified table surface (`pg-table-card`/toolbar/footer), `StatusBadge` statuses and mini progress bars; CSV export unchanged. |
| `/academy/help` | Topic rail + `.ac-prose` page; live drills as expandable cards. |

**Defects fixed while verifying the redesign.** (1) Strings with `{placeholders}` were translated without their values (`fmt(t("Continue: lesson {title}"), …)`), but vue-i18n consumes placeholders at translation time, so titles, counts and "x of y" rendered blank; every call now passes the values to `t(key, values)` (`fmt` removed) and content titles are bidi-isolated (`format.ts` `isolate`) inside Arabic sentences. (2) Lesson bodies end with the structural `### Read now` / `### Check yourself` sections (a link list and raw check ids) that the page renders as its own cards; `components/academy/lessonBody.ts` `lessonProse()` stops the displayed prose before them (the content itself is untouched; unit test `tests/unit/academy-lesson-body.test.ts`). (3) The old `.ac-btn` painted a fixed white label on `--pg-accent-primary`, which is near-white in dark mode. (4) `kt-dc` `dc((props) => …)` only declares runtime props when the options argument lists them (`{ props: [...] }`); the exam, certificate and team components now do. (5) Partial-credit lab points are shown with at most two decimals (`pts()`). (6) An independent review of the redesign found and fixed: authored English (`dir="auto"`) sitting at the far edge of RTL option rows (Chrome resolves `text-align: match-parent` to the element's own start, so `html[dir="rtl"]` rules in `base.css` state `right` outright), the lesson checklist reporting "0 of 0 / done" before the checks had loaded (totals now come from `lesson.checkIds`), the exam runner's visual order differing from its DOM order on narrow screens (the aside now follows the question in both; a visual-only clock repeats in the question header), the Team person cell losing its `th scope="row"` role, and the Team 403 state losing its heading.

**Test hooks kept** (see `tests/e2e/admin/academy-*.spec.ts`, `academy-live.ts`): `.ac-wrap`, `.ac-nav`, `.ac-card` (never nested, so the overlap check holds), `.ac-chip[data-track]`, `aria-busy` skeletons, every heading/button/label/region name the specs query. No logic file changed (`useAcademyProgress`, `progressMerge`, `nextStep`, `labScoring`, `useEligibility`, `readingOpened`).

### 7.7 Content accuracy pass (2026-11-05)

The guide was checked against the built admin screens and the current core behaviour. Stale "no screen" claims were removed: staff user management (Admin Users), audit search (Audit Log), commission/velocity changes (Pricing & Limits) and versioned platform settings (Platform Settings) all have screens. The menu table now lists Audit Log, Admin Users, Inquiry Schedule, Backups, Platform Settings and Pricing & Limits, and the Admin Users, Inquiry Schedule and Platform Settings articles describe those screens. MFA is described as an SMS code to the registered phone (not an authenticator app), sign-out is documented as server-side revocation, the authority catalogue is described as closed with no self-escalation, reconciliation fingerprints are per statement source, and the Backups screen/drill/policy flow is described. Academy `l-m1-5` uses the same SMS wording. The exact corrections are logged in `guide_content_fixes.md` and `academy_content_fixes.md`.

### 7.8 Offline companion (2026-11-06)

`companion-app/` is a separate offline-first Android app that mirrors the complete Guide and
the learner-facing Academy. It runs the same canonical extractors with redirected output and
commits the resulting snapshot in `companion-app/public/content/`. It deliberately excludes
the Academy exam bank, team view and server-graded certification. The app is documented in
`project-design/parts/10-companion/00-offline-companion.md` and
`design/06-ui/pg_companion_offline_android_app.md`. No runtime code in `admin-front` is
imported by the companion; this part remains the authority for the web Guide/Academy.

## 8. Contracts and invariants

1. The design file content is the single source of truth; article prose is never retyped into TSX.
2. Generated JSON is committed and byte-stable; count changes require updating the design table and meta counts.
3. Guide content contains no live data, external links or secrets.
4. Guide routes have no authority gate; every admin may read the guide.
5. Money math in simulators uses `decimal.js`; no `eval`, `new Function` or `vm`.
6. Safeguards never replace existing confirmations or maker-checker rules.
7. Opening contextual help must not reset the current form.
8. The guide and Academy share one progress record; a save from either page preserves the other's fields.
9. Exam keys, `critical` flags and explanations never reach the browser before submit; the browser cannot write `exams` or `badges`.
10. The Academy never changes `is_maker`, `is_checker`, a role or an authority.
11. Academy content is never retyped into TSX; labels are corrected only in the design file and logged in `academy_content_fixes.md`.
12. The Academy composes the shared admin primitives and `src/styles/academy/*.css`; it defines no parallel button/chip/card kit, applies no page-width cap (only `.ac-prose` has a measure), never nests `.ac-card` (the e2e `layoutProblems` helper asserts no overlap) and keeps `PageHeader` literally present in every `pages/academy/*.tsx` entry (UI compliance gate).
13. Strings with `{placeholders}` are translated with their values (`t("Continue: lesson {title}", { title })`); never format after translating. Authored English content interpolated into a translated sentence is wrapped with `isolate()`.

## 9. Verification

```bash
cd admin-front && bun run content:guide && bun run content:academy && bun run type-check && bun run test:unit && bun run build
bun scripts/overhaul-guide-and-academy-clarity.ts --check
cd ../tests && bunx vitest run unit/guide- unit/academy-
cd ../core-back && bun run typecheck && bun test test/academy-
cd ../admin-back && bun run typecheck && bun test test/academy-progress.test.ts test/admin-surface.test.ts
cd ../tests && bunx playwright test --project=admin e2e/admin/guide-*.spec.ts e2e/admin/academy-*.spec.ts   # needs a deployed stack
```

## 10. Authoring standard (readability)

Every new or edited Guide article and Academy lesson follows this standard. Readers range from an intern to the CEO and most read English as a second language, so articles are **layered**: the summary and tables serve the expert, the story and example serve the newcomer.

**Article anatomy.** (1) `:::summary Big picture in 20 seconds`: at most two sentences, 45 words. (2) An opening in everyday terms (a situation the reader knows, or their real question), with at most one analogy, noting where it stops being true. (3) Short `###` sections whose headings say what they answer (never `##`). (4) A worked example with the shared cast wherever numbers or a sequence matter. (5) Reference tables only for lookup, each introduced by one sentence, at most five columns, no explanations hidden in cells. (6) Operator articles end with what you do and never do. (7) At most three callouts and an optional `:::refs` of at most three links, each with a reason to click.

**Sentences.** Average at most 18 words, none over 28; one idea per sentence, four sentences per paragraph at most; active voice. Introduce a term in its own short sentence before using it; at most one parenthesis per paragraph. One name per concept; spell out abbreviations at first use; no idioms, no "simply/just/obviously". Code identifiers stay exact in backticks, but say what they mean in words first. LYD amounts use three decimals (25.500 LYD) and every example sum must be recomputed.

**Links.** Inline links use a natural two-to-six word anchor that reads as part of the sentence; never a parenthetical link, never an article id in prose. Inside a table use a bare `[[a:id]]`. Every existing link target is kept.

**Shared cast.** Layla (payer), Noon Mart (merchant), Sadad / MobiCash / Edfali (partner wallets), Ali (operator), Huda (finance), Omar (compliance). Default example: Layla pays 25.500 LYD for a phone case at Noon Mart with Sadad. Example roles must follow the approval matrix (`b04-05`). Invented numbers are labelled as examples.

**Facts are sacred.** Rewriting changes readability only. Never add, drop, soften or strengthen a claim, state name, number, limit, role, screen name or safeguard. A claim the code contradicts is corrected only with evidence recorded in the `*_content_fixes.md` files; a disagreement between text and code that needs a product decision goes to `*_content_questions.md`.

**Lessons.** Six headings in order (`You will be able to`, `Key ideas`, `A worked example`, `Common mistakes`, `Read now`, `Check yourself`); 350–600 words that a learner can pass without opening the Guide; every correct answer and the reason each wrong option is wrong is taught in the lesson; check ids and Read-now links unchanged.

**Review before merging.** A mechanical diff (header, link targets, widgets, dropped numbers and code terms) is not enough: the rewrite of 101 articles and 51 lessons found 21 high-severity and about 67 medium problems (invented behaviour, wrong example roles, misleading analogies) only when a second reader compared old text, new text and the code.

## Backup and disaster-recovery content (2026-11-06)

Added from `design/02-storage-and-performance/backup_engine_reliability_architecture_and_test_plan.md` section 5, corrected against the real product: Guide articles `b12-09` (full/delta/WAL/PITR, topologies, encryption and the three storage tiers), `b12-10` (the Backups screen: real tile, badge and column labels) and `b12-11` (manual triggers, maker-checker policy changes, queueing and idempotency); safeguard cards `sg-trigger-backup`, `sg-run-restore-drill`, `sg-update-backup-policy`; situations `s-backup-daemon-unreachable`, `s-wal-archive-lag-high`, `s-restore-drill-failed`; a `SystemBackups` context-map screen. Academy: lesson `l-m10-4` (GATEWAY_ADMIN and SECURITY_ADMIN tracks only, to avoid adding certification time for every learner), lab `lab-backup-dr-desk`, drill `drill-pitr-recovery` and exam questions `q-m10-113..117`.

Corrections to the draft: the exam question ids `q-m10-004..008` collided with existing questions and were renumbered; the extractor requires exactly two checks per lesson, so the third moved into the exam pool; `@@map` takes a JSON block, not the draft's one-liner; the real route is `SystemBackups` (not `AdminSystemBackups`); the menu path is Operations -> Backups; the drill has three invariant checks, not five gates; unverified claims (cron gap minimums, hard-coded retention defaults, a 30-second tick) were removed. Content stays English-only like the rest of the Guide/Academy bodies. The three new cards are content only: they are not wired into `pages/system/backups/index.tsx` with `useSafeguard`.

## Object storage content

Guide Book 12 adds `b12-12` "Shared Object & Asset Storage: how files, locks,
quarantine and retention work" and `b12-13` "Operating the Object & Asset Storage
screen: legal holds, KEK rotation and maintenance jobs", plus card
`sg-place-legal-hold`, terms `object-storage-vault`/`storage-object-lock`/
`legal-hold`, FAQ `q-059`/`q-060` and context-map screen `SystemObjectStorage`.
Academy module 10 adds lesson `l-m10-5`, checks `c-l-m10-5-1/2` and exam
question `q-m10-118`. Counts are 137 articles, 154 terms, 25 cards, 51
lessons, 102 checks and 224 exam-pool questions. Generated Guide/Academy and
Companion snapshots were regenerated.

## Route health content (2026-11-16)

Guide `b06-11` and `b06-12` now describe the automatic outcome-based circuit
breaker, the `DEGRADED` canary exception in condition 5, read-only probes and
the effective/computed/override split. `b10-02` (RB-01) and the Dashboard
screen article (`b03-05`) describe the Routes health drawer, forced/conflict
counts, probe action and the maker-checker force-HEALTHY path. Academy
`l-m8-1`, `l-m8-5` and `l-m9-1` were updated with the same facts. Counts and
exam structure are unchanged (137 articles, 154 terms, 25 cards, 51 lessons,
224 pool questions); the generated Guide/Academy and Companion snapshot were
regenerated.

## Certificate verification and lab drafts (2026-11-23)

- **Lab drafts.** `LabRunner` persists `{stage,index,draft,submitted,checked,hintShown,version}` per user and lab in `localStorage` (`labDraftStore.ts`). The key is scoped by `userId`; drafts are skipped without a signed-in user. The task-id fingerprint is the version: an older/unknown fingerprint is discarded and loaded keys are filtered to the current lab, so removed tasks cannot inflate progress. Completion clears the draft; Reset suppresses the watcher and clears it through `nextTick`. Drafts remain browser-local and tamperable; they are convenience state, not evidence.
- **Exam briefing.** Starting an exam requires three acknowledgements (integrity, no outside help, time limit) and sends `checklist` keys `EXAM_INTEGRITY_ACCEPTED`, `EXAM_NO_OUTSIDE_HELP`, `EXAM_TIME_LIMIT_ACKNOWLEDGED`; core audits `ACADEMY_EXAM_STARTED_WITH_CHECKLIST`. The keys remain advisory server-side.
- **Certificate.** The page fetches `GET /academy/certificates/:trackId/verification`, which returns the issuance `publicId` and short `displayId`. The public verification URL is `academyCertificateVerifyUrl` (deploy writes the checkout public origin plus `/verify/certificate`). The public page is `checkout-front /verify/certificate/:publicId`; checkout-back calls `GET /internal/checkout/academy/certificates/:publicId`. Issuance is a durable `academy_certificates` row with an opaque `publicId`, unique per user/track/earnedAt; verification reads the row and the holder's live badge and returns `valid`, `expired` or `revoked` plus holder/track/badge/dates/content version. No email, role or employment status is returned. A new badge supersedes the previous issuance; `SECURITY_ADMIN` can revoke via `POST /academy/certificates/:identifier/revoke` (opaque `publicId` or short `displayId`) from Team progress. Disabled/deleted users do not expose a valid credential. No HMAC token or user UUID appears in the URL.
- **Team export.** `GET /academy/team/export` requires `SECURITY_ADMIN`, accepts the three team checklist keys, and audits `ACADEMY_TEAM_EXPORTED`. The page-level XLSX export uses the shared pipeline; the in-table CSV and the new “Copy team summary” remain client-side (the copy masks emails).

## Sandbox and Live content accuracy (2026-11-25)

- **Guide Book 1 `b01-08`.** Rewritten from the v38-v39 code instead of the older partner-only framing: Sandbox is a separate core service and database with test-money wallets, `sbx_` links, `pg_test_` tokens and Fake Rails; Live is separate; a pending merchant trains in the Sandbox plane; Fake Rails is refused in a production deployment. The claim that a sandbox webhook sent to Live "raises an alert" was removed: `core-back/api/internal/checkout.ts` rejects an inbound channel that is not bound to the requested environment, but no operator case or alert is opened.
- **Aligned content.** `b05-01` now says a `PENDING` merchant uses the separate Sandbox envelope (no non-existent platform setting); `b06-10` says the wrong environment is rejected; `b07-05` says it is rejected with no priority-2 alert; `b12-06`, glossary terms `sandbox`/`fake-rails`, and quick answers `q-055`/`q-056` describe the Sandbox plane and Fake Rails accurately; Academy lesson `l-m5-5` and exam question `q-m1-009` use the corrected answer.
- **Merchant shell.** The drawer badge follows `sandboxMode` (`SANDBOX` inside `/sandbox/*` and the mirror, `LIVE` elsewhere) so the shell no longer displays `LIVE` while the amber Sandbox banner is shown. This exposed a pre-existing route bug: portal routes are mounted under `/portal`, but `isSandboxPath()` matched only `/sandbox`, so `sandboxMode` never turned on and the mirror pages called Live API paths. `isSandboxPath()` now accepts both; `tests/e2e/merchant/shell.spec.ts` covers the badge and asserts that a mirror page requests only `/api/v1/merchant/sandbox/...`.
- Counts and ids are unchanged (137 articles, 154 terms, 60 quick answers, 51 lessons, 224 exam-pool questions); the generated Guide/Academy and Companion snapshot were regenerated.

## Full Guide/Academy accuracy audit (2026-11-25)

Fourteen read-only domain scans covered all 137 Guide articles, 154 terms, 60 quick answers, 32 situations, 25 safeguard cards, the 31-screen context map, 51 Academy lessons, 102 lesson checks, 224 exam-pool questions and 16 labs. The deduplicated register is `design/07-guides-and-academy/accuracy-audit-2026-11-25.md`.

- **Content corrections.** Counts, menu/screen lists, statuses, timings, action labels and workflow prose were corrected to the working tree: 119 models, 10 menu sections, 5 reporting screens, 31 context screens, 4 report types, 17 ledger scenarios, 14 deploy steps, 21 named networks, 7 runtime phases, 4 backup-drill checks, approval expiry, pausing join-request SLA, 4/24/72/120-hour AML SLAs, emergency auto-lift, permanent inbound dedupe, 64 KiB unverified bodies, dashboard tiles, shard widths and error codes. The Guide no longer claims unsupported maker-checker, cash-out, AML-monitoring, canary, OIDC, webhook-replay, step-up-auth, password-change, retention or POS-token behavior; where a feature is intended but missing, the text says so.
- **Academy corrections.** Wrong keys were fixed (`q-m0-002`, the 60/40 four-eyes example, masked-token visibility, approval expiry, check recording, report types, SLA hours, stored shard balances, cash-out/reserve behavior, breaker classes), counts were aligned to 51/102/224/16/92, and role examples now name the authority a task needs rather than a default role that lacks it. The Academy still carries open product-decision notes in `academy_content_questions.md`.
- **Code changes made in the same pass.** See the 2026-11-25 rows in `TRACKER.md` and the affected core/edge/merchant parts. The highest-risk fixes are AML `TRUE_MATCH` case/suspension, neutral screening reasons, AML approval-context confidentiality, provisional-report gate, object-GC lock/retention, refund/chargeback ceilings, settlement-fee eligibility, OTP render fields, read-only inquiry, link/application/wallet enforcement, merchant profile protection and withdraw, default role authorities, dashboard Webhook Inbox Lag, adjustments deep link, Jobs `REFUND_INQUIRY` filter, empty-journal tile and backup alert fallback.
- **Verification.** Guide/Academy extractors, Companion snapshot, content/clarity gates, typechecks, targeted DB-free suites, front builds and Playwright are run after regeneration; the DB-backed full core suite and live deployment remain environment-dependent.

## Second-pass accuracy sweep (2026-11-25)

A second read-only sweep of all Guide books and Academy modules found residual target-state claims after the first remediation commit. The Guide/Academy now state:

- the join-request clock pauses on `INFO_REQUESTED` and starts at submission;
- a `HIGH` tier chosen at decision time re-runs four eyes; a `CONTROLLER` satisfies the ownership gate;
- only a `FINANCE` checker approves an adjustment; a legal-name/payout/category change screens on the next periodic cycle, not immediately;
- one `cashout:review` actor processes a payout, drift opens a P1 case but does not stop payouts, and a confirmed screening match is a direct suspension rather than the emergency-ratification path;
- the report catalog is authority-filtered, provisional rules are rejected before filing, report corrections are not linked, and a correction is a new report;
- OTP resend only refreshes the cooldown; unmatched 2xx is `SUCCEEDED`; the wizard `CREDENTIAL_CHECK` only previews phases; an unknown-reference webhook is rejected and not matched later;
- the dashboard Gross Volume follows the selected currency; the restore-drill UI reads the daemon `ok` flags and shows object storage; the sandbox mirror is a full sandbox-data copy, not read-only;
- Security Admin defaults can read credential sets and settings; Finance defaults can open reconciliation and pricing; sandbox routes are visible to Gateway/Security roles;
- no step-up re-authentication, self-service password change, storage client-certificate enforcement or gateway-credential overlap is claimed. Counts remain 137 articles, 154 terms, 25 cards, 60 FAQ, 51 lessons, 102 checks, 224 exam-pool questions, 16 labs and 92 lab tasks.

## Contextual Help

> Status: `implemented` · Last verified: 2026-11-27

## 1. Purpose and scope

This part owns the admin contextual-help button and drawer, the 32-screen context map, and the safeguard dialog that appears before risky actions. The merchant portal drawer and payer checkout help are separate products; this part only records their boundary.

## 2. As-built architecture

### 2.1 Button

`packages/ui/src/layout/PgPageHeader.tsx` renders `ContextHelpButton` automatically. The button uses the current route name, preferring `route.meta.parentName` over `route.name`, and opens a shared drawer through `useContextHelp()`. Pages never wire the button by hand. The app-bar "Help & SOP" button and the `?` shortcut open the same drawer. The drawer resolves the current path through `resolveGuideScreenForPath`, so path specificity decides the screen even when a stored route name is ambiguous.

The accessible name is "How this page works".

### 2.2 Context map

`context-map.json` is generated from `@@map id=context-map` in the guide design. It contains `fallbackScreenId` plus 32 `ContextScreen` entries with `screenId`, `routeNames`, `pageDir`, `summary`, `articles`, `cards` and `situations`.

Resolution rules (`resolveGuideScreenForPath`):

1. Normalize the path (`?query`/`#hash` and trailing slashes removed).
2. Match an exact path from the router records or a screen's `pageDir`.
3. Match an exact dynamic route (`/wallets/:id`, `/wallets/abc`).
4. Match an exact route name (`route.meta.parentName ?? route.name`).
5. Match the longest segment-aligned path prefix (`/finance/pricing` -> `/finance`). A broad `/operator-cases` entry can never capture `/transactions`.
6. Use the screen whose `screenId` equals `fallbackScreenId` (`General`).
7. `pageDir` is also the `admin-front/src` folder used by the label-verification procedure.

The route-coverage unit test parses every named route in `router/index.ts` (except `Login` and `NotFound`) and fails if a name has no context-map entry. `tests/unit/guide-screen-resolution.test.ts` pins `/transactions`, `/merchants`, `/reports/catalog`, `/operator-cases` and `/wallets/:id`. Missing names were added to the owning screen or `General` and logged in `design/07-guides-and-academy/guide_content_fixes.md`.

### 2.3 Drawer

`ContextHelpDrawer` is a non-modal navigation drawer, 420 px wide, placed on the inline-end side (right in LTR, left in RTL). The header is a flex row (title block `min-width: 0`, 32 px close button `flex-shrink: 0`) and never overlays the content. It shows:

1. **What this screen is for** — the screen summary.
2. **Before you act** — collapsible safeguard cards. The risk pill is `PgStatusBadge` (`HIGH` is sent as `HIGH_RISK`; `CRITICAL` is `CRITICAL`), so both use the shared danger tokens; an irreversible action uses a compact `PgAlert`.
3. **Common problems** — situation links.
4. **Learn more** — article links.
5. **Open the whole guide** — route to `AdminGuide`.

The drawer does not unmount or reset the page, and a test types into the merchant filter, opens the drawer, closes it and asserts the value remains. `ContextualHelpDrawer` is a compatibility shell and delegates to `ContextHelpDrawer` so the two drawers cannot drift.

### 2.4 Safeguard dialog

`SafeguardDialog` is mounted once in the default layout. `useSafeguard(cardId).confirm()` returns `Promise<boolean>`:

- Every `- [ ]` item in the card's `Check first` section is a required checkbox.
- **Continue** is disabled until every box is ticked.
- **Cancel** resolves `false`.
- Ticks reset on every open and are never stored or sent.

The integration points are the 22 action areas named in the guide design: approvals, adjustments, cash-outs, operator cases, join requests, merchants, AML cases/screenings/rules/reports, gateway wizard, routes, AI import and reconciliation. Existing confirmation and maker-checker mechanisms remain in place after the safeguard. Two cards (`sg-reverse-adjustment`, `sg-release-reservation`) have no separate current UI action; this is documented in `design/07-guides-and-academy/guide_content_questions.md`.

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
| Safeguard dialog | `admin-front/src/components/guide/SafeguardDialog.tsx` |
| Safeguard composable | `admin-front/src/components/guide/useSafeguard.ts` |
| PageHeader mount | `packages/ui/src/layout/PgPageHeader.tsx` |
| Global mount | `admin-front/src/layouts/default.tsx` |
| Context map | `admin-front/src/content/guide/generated/context-map.json` |
| Merchant drawer | `merchant-front/src/components/guide/ContextualHelpDrawer.tsx` |
| Checkout help | `checkout-front/src/components/help/**` |

## 5. Verification

`tests/unit/guide-content.test.ts` checks route coverage; `tests/unit/guide-screen-resolution.test.ts` checks the path resolver. `tests/e2e/admin/guide-context.spec.ts` checks representative routes (including `/transactions` mapping to Transactions rather than OperatorCases) and form-state preservation. `tests/e2e/admin/guide-safeguard.spec.ts` checks the disabled Continue button, required checks and that Cancel sends no request.

## Backups Settings and Operations

> Status: `partial` · Last verified: 2026-12-01

## 1. Purpose and scope

This part owns the admin operational pages that are neither the primary merchant/payment queues nor the guide:

- Backup management at `/system/backups`.
- Platform settings versioning and restore at `/settings/platform`.
- Checkout support configuration, history and diff at `/settings/checkout-help`.
- Academy team view at `/academy/team` (`SECURITY_ADMIN`).
- Their shared export/checklist behavior and authority gating.

It does not own the backup daemon, PostgreSQL WAL configuration or restore-drill engine. Those are in the deploy and storage parts. It documents the admin UI and the backend contracts that the UI calls.

## 2. Design intent (extracted and synthesized from ./design)

The operations surfaces follow the same governance pattern as the rest of the admin portal:

1. **Read is separate from write.** Operators with read authority can inspect health, versions and history; writes require a stronger authority and are visibly hidden from read-only users.
2. **Versioned configuration, not in-place edits.** Platform settings and checkout support create a new immutable version; the effective version is the highest version whose effective date has passed.
3. **Restore is preview-first.** A backup file is parsed and summarized before anything is written; invalid entries and version conflicts block apply.
4. **Reason and checklist are part of the audit.** Restore and settings edits record the operator, reason and checklist keys.
5. **Backup policy is maker-checker.** A policy save creates a pending approval; a different checker executes the policy through the approvals queue.
6. **Exports are audited.** Summary and certification exports write audit entries and use the shared XLSX pipeline.
7. **Visibility flags are runtime-config controlled.** Checklist panels can be hidden by deploy configuration without changing the underlying action path.

## 3. As-built architecture

### 3.1 Backup management (`/system/backups`)

Page: `admin-front/src/pages/system/backups/index.tsx`.

Endpoints:

| Operation | Endpoint | Authority |
| :--- | :--- | :--- |
| Overview | `GET v1/admin/system/backups/overview` | `security:read` or `gateway:read` |
| Trigger backup | `POST v1/admin/system/backups/trigger` | `security:write` |
| Run restore drill | `POST v1/admin/system/backups/drill` | `security:write` |
| Update policy | `PUT v1/admin/system/backups/policy` | `security:write` |

The page renders:

- Metric strip: WAL archive lag vs alert threshold, daemon reachability, healthy storage targets, latest backup status/time, latest drill status.
- Alerts when backups are not configured or the daemon is unreachable.
- WAL archive lag card: archive lag, current LSN, last archived LSN, lag bytes, alert threshold.
- Daemon status card: engine mode, configured, overall health, generated time.
- Storage target cards: target name, kind, health and detail.
- Backup history table (latest 30 from daemon or local catalog): id, target, kind, engine, status, start/completion, duration, size, error.
- Latest drill card: status, target time, replayed LSN, double-entry drift, balance mismatches, audit broken links, journal line count and the three invariant checks (double-entry zero drift, sharded balance parity, audit hash chain).
- Trigger modal: target `all`/`postgres_core`/`audit_db`/`redis`; kind `full`/`delta`.
- Restore drill confirmation: explains the isolated scratch restore and invariant verification.
- Policy modal: full cron, delta cron, drill cron, full retention days, WAL retention days, alert lag seconds.

The write buttons are hidden without `security:write`, and the backend re-checks the same authority. A policy update without an `approvalRequestId` returns `202 PENDING_REVIEW`; the page displays the approval id but does not open the approval. The checker executes the policy through the general approvals flow, where `BACKUP_POLICY` has a dedicated handler. The checker must differ from the maker.

The overview endpoint is `no-store`, syncs daemon catalog rows into `backupCatalogRun`/`backupRestoreDrill`, and falls back to the local catalog when the daemon returns no data. The page does not call the separate `/catalog` endpoint.

### 3.2 Platform settings (`/settings/platform`)

Page: `admin-front/src/pages/settings/platform/index.tsx`.
Catalog: `admin-front/src/components/builders/model/settingsCatalog.ts`.
Search/merge/version model: `admin-front/src/components/builders/model/settingsSearch.ts`.
Typed value definitions: `admin-front/src/components/builders/model/settingsSchemas.ts`.

Endpoints:

| Operation | Endpoint | Authority |
| :--- | :--- | :--- |
| List settings | `GET v1/admin/settings` | `settings:read` |
| Summary | `GET v1/admin/settings/summary` | `settings:read` |
| Summary export | `GET v1/admin/settings/summary/export` | `settings:read` |
| Backup export | `GET v1/admin/settings/export` | `settings:read` |
| Restore preview | `POST v1/admin/settings/restore-preview` | `settings:read` |
| Restore apply | `POST v1/admin/settings/restore-apply` | `settings:write` |
| Save setting | `PUT v1/admin/settings` | `settings:write` |

The page is a searchable workspace, not a flat key list:

- **Sections**: All settings, Payments & routing, Merchants & onboarding, Risk &
  screening, Reporting & compliance, Governance & approvals, Operations & data,
  Checkout & support, Advanced & unregistered.
- **Search** matches the title, key, section, summary, description, reader,
  effect, field labels, field hints, option hints, keywords, current value and
  Arabic text. Multi-word search is AND; the result count is announced.
- **Status filters**: All, Live policies, Decision records, Using defaults and
  Needs attention.
- **Rows** show the human title, technical key, lifecycle/status badge, risk,
  effective version, scheduled marker, summary, a one-line value preview and the
  effect. Clicking a row opens a detail drawer.
- **Detail drawer** tabs: Overview (description, reader, effect, risk reason,
  default, related settings, Guide link, governance warning), Value (typed editor
  grouped by field group with hints, units, option hints and a field filter) and
  History (current/scheduled/superseded versions, diff, load into editor).
- **Deep links**: `?section=risk&open=screening.fail_closed`.
- **New setting** lists known runtime settings with no stored row and an advanced
  custom-key path. A custom key is explicitly described as stored value only; the
  platform will not read it until a core reader and catalog entry exist.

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

The UI distinguishes **latest**, **effective** and **scheduled** versions:

- Latest = highest version number.
- Effective = highest version whose `effectiveFrom` has passed.
- Scheduled = future-effective versions.

The row shows the effective value. A scheduled version is flagged and the drawer
warns that saving a new version now supersedes it. The edit form is prefilled
from the latest version so a scheduled value is not silently replaced in the
editor.

A save:

1. Validates the key against `^[A-Za-z0-9._:-]{2,120}$`.
2. Requires a JSON object (not an array or scalar) and the typed field checks.
3. Requires the setting checklist when checklists are visible.
4. Requires a change note of at least three characters.
5. Calls `PUT v1/admin/settings` with `settings: { [key]: parsed }`, the checked
   keys and `reason`.
6. Core writes the next immutable version, audit `PLATFORM_SETTINGS_UPDATED`
   with the settings, checklist and reason, and invalidates the merchant-report
   and route-health policy caches.

The settings page is **not maker-checker**. The UI does not show a false
"Four-Eyes Required" badge; it states that the change is immediate and audited,
and recommends a second reviewer for high-risk settings. Maker-checker for
platform settings remains a separate future feature.

`checkout.support_config` is listed as **Managed elsewhere** and links to
`/settings/checkout-help`.

Page: `admin-front/src/pages/settings/checkout-help/index.tsx`.

Endpoints:

| Operation | Endpoint | Authority |
| :--- | :--- | :--- |
| Current config | `GET v1/admin/settings/checkout-support` | `settings:read` |
| Version history | `GET v1/admin/settings/checkout-support/history` | `settings:read` |
| Summary | `GET v1/admin/settings/checkout-support/summary` | `settings:read` |
| Summary export | `GET v1/admin/settings/checkout-support/summary/export` | `settings:read` |
| Save config | `PUT v1/admin/settings/checkout-support` | `settings:write` |

The form edits the `checkout.support_config` platform setting:

- `enabled`.
- `show_platform_contact`, `show_merchant_contact`.
- Support phone, WhatsApp and email.
- Working hours in Arabic and English.
- A bilingual FAQ list.

Validation:

- Email must look like an email when present.
- Phone/WhatsApp digits must be 6-15 when present.
- At least one of Arabic/English question and answer must be present for an FAQ entry to be saved.
- The edit checklist is `SUPPORT_CHANNELS_VERIFIED`, `FAQ_CONTENT_REVIEWED`, `WORKING_HOURS_VERIFIED`, `PAYER_VISIBILITY_REVIEWED`.
- The page warns when there are unsaved changes and registers `beforeunload`.

Saving creates the next immutable version directly, writes `CHECKOUT_SUPPORT_UPDATED` with the before/after value, and writes `CHECKOUT_SUPPORT_EDIT_CHECKLIST` with the version and checklist keys. This is versioned and audited but not maker-checker.

The live preview shows the current working hours, platform contact block, merchant-contact explanation and FAQ entries. It does not simulate the actual payer drawer; the real drawer also includes state help, reference copy and per-rail guide.

The version history card lists all versions with effective/created timestamps. "Compare with current" flattens the selected and current JSON and lists added/removed/changed paths. "Load into editor" copies the selected version into the form; saving creates a new version.

### 3.4 Academy reporting and certification

The Academy was rebuilt on 2026-11-04 and is specified in `03-guide-and-academy.md` (§6-7). Its operational surface is the `SECURITY_ADMIN` team view and the per-user progress calls:

| Operation | Endpoint | Authority |
| :--- | :--- | :--- |
| Own progress | `GET/PUT v1/admin/academy/progress` | authenticated back-office user |
| Exam eligibility / start / submit | `GET .../exams/:examId/eligibility`, `POST .../start`, `POST .../submit` | authenticated back-office user (server-graded) |
| Team view | `GET v1/admin/academy/team` | `SECURITY_ADMIN` role (admin-back + core-back; audited `ACADEMY_TEAM_VIEWED`) |

The old summary/overview/export endpoints (`/progress/overview*`, `ACADEMY_SUMMARY_EXPORTED`, `ACADEMY_CERTIFICATIONS_EXPORTED`) and their export checklist were removed; the team page exports the visible rows as CSV client-side. Only `AdminAcademyTeam` is role-gated in the router; every other Academy route needs no authority.

### 3.5 Exports and checklist behavior

All spreadsheet exports use `admin-front/src/utils/xlsx/**`:

- Summary metric rows are converted with `downloadXlsxFromCsvLines`.
- Table exports use `useTableXlsx` and export the currently rendered page.
- The summary export card disables the export button until the checklist is complete.
- When `ADMIN_SHOW_CHECKLISTS` is false, the checklist is hidden and the completeness guard is treated as true.
- Export endpoints generally write audit entries with the checklist keys.

The deploy engine writes both build-time Vite values and `runtime-config.js`; runtime values take precedence. `ADMIN_SHOW_HELP_PANELS` controls the inline KYB/approvals/merchants help panels, not these exports.

### 3.6 Authority gating summary

| Surface | UI route gate | Backend read | Backend write |
| :--- | :--- | :--- | :--- |
| Backups | `security:read` or `gateway:read` | `security:read`/`gateway:read` | `security:write` |
| Platform settings | none | `settings:read` | `settings:write` |
| Checkout help | none | `settings:read` | `settings:write` |
| Academy pages | none (Team: role `SECURITY_ADMIN`) | self: authenticated; team: `SECURITY_ADMIN` | self: authenticated |
| Approvals | `approvals.approve`/`reject` | approval authority | `approval:check` and checker separation |

The UI hides write controls where it knows the authority. The backend remains authoritative.

## 4. Contracts and invariants

1. **Platform settings are append-only versions.** A save never mutates an existing row; the next version is `latest + 1`.
2. **The effective version is the highest version whose effective date has passed.** The row shows the effective value; a future version is shown as scheduled and is never displayed as current.
3. **The catalog is the explanation.** Every seeded key and every runtime key must have a catalog definition with a section, summary, description, reader, effect, risk, risk reason, defaults and hints for every field. An unknown key is shown as Unregistered, not silently edited as if it were understood.
4. **Restore must preview first.** Apply requires explicit confirmation, a reason, the checklist, and matching `expectedCurrentVersion` values.
5. **Invalid restore entries block apply.** The UI and backend both refuse to apply when `invalid > 0`.
6. **Backup policy is maker-checker.** The maker submits; a different checker executes through approvals.
7. **Backup trigger/drill are immediate writes under `security:write`.** They are not maker-checker approvals.
8. **Checkout support save creates a new version and audit entries.** It is not a maker-checker execution.
9. **Platform settings are immediate and audited, not maker-checker.** The UI states this and requires a change note; high-risk settings should be reviewed by a second person out of band.
10. **The Academy team view requires the `SECURITY_ADMIN` role and writes an audit entry; exam grading is server-side.**
11. **All spreadsheet exports use the shared XLSX pipeline.**
12. **Runtime visibility flags override build-time flags.**

## 5. Data / API / config / deployment surface

| Surface | Location |
| :--- | :--- |
| Backup page | `admin-front/src/pages/system/backups/index.tsx` |
| Platform settings page | `admin-front/src/pages/settings/platform/index.tsx` |
| Checkout help page | `admin-front/src/pages/settings/checkout-help/index.tsx` |
| Academy pages | `admin-front/src/pages/academy/*.tsx` |
| URL map | `admin-front/src/constants/urlsMap/index.ts` |
| XLSX pipeline | `admin-front/src/utils/xlsx/**` |
| Summary/checklist primitives | `packages/ui/src/data/PgSummaryExportCard.tsx`, `FormChecklist.tsx` |
| Deploy flags | `ADMIN_SHOW_CHECKLISTS`, `ADMIN_SHOW_SNAPSHOT_EXPORT_CHECKLIST`, `ADMIN_SHOW_HELP_PANELS` |
| Backup config | deploy `FAKE_RAILS_*` is unrelated; backup daemon config is in the deploy/backup parts |

## 6. Operational usage

- Review backups: start with WAL lag, daemon reachability, target health and the latest drill. A failed/absent drill is not a healthy backup posture.
- Trigger a backup: choose a target and kind; `delta` is not a substitute for a full restore point.
- Change backup policy: submit the form, then have a different checker execute the pending approval. The backup page will not execute it directly.
- Change a platform setting: search by name or key, open the row, read the reader/effect/risk and field hints, complete the checklist, write a change note and save. Verify the current and scheduled versions. The change is immediate and audited; ask a second person to review high-risk settings out of band.
- Restore settings: preview, inspect invalid/missing/version conflicts, then apply with a real reason. Do not retry a version conflict without re-previewing.
- Change checkout support: ensure contact channels and FAQ content are valid in both languages, preview the result, and save. This changes payer-visible help immediately for new fetches.
- Academy team view not visible: it needs the `SECURITY_ADMIN` role.

## 7. Status and deviations

### Implemented

- Backup health, WAL lag, targets, backup history, drill verification, trigger, drill and policy UI.
- Backup policy maker-checker execution through the approvals queue.
- Platform settings list, version history, diff, backup export, restore preview/apply, summary and summary export.
- Checkout support config, live preview, version history, diff, summary and summary export.
- Academy team view (CSV export of the visible rows).
- Shared XLSX and checklist behavior.

### Partial

- The backup page does not hand the operator into the specific pending approval after a policy save.
- `BACKUP_POLICY` is missing from the shared approvals subject-type filter options, even though the backend supports it.
- Platform settings and checkout support are versioned/audited but not maker-checker. The settings page states this honestly and requires a change note.
- The settings catalog is frontend metadata; a new core key without a catalog entry appears as Unregistered until the catalog, hints and translations are added.
- Checkout support is managed on its own screen and appears read-only in the settings workspace.
- Academy labs are browser-graded practice; certification is decided only by server-graded exams.

### Missing / deferred

- No immutable certificate registry or re-certification cycle.
- No backup catalog browser beyond the latest-30 history.
- No direct restore-from-backup UI; only restore drills.
- No schedule editor validation preview for cron syntax beyond the five-field check.

### Known bugs / risks

- **Workflow gap:** a backup policy maker cannot continue directly to approval; the pending request must be found in the general approvals queue.
- **Filter gap:** the approvals subject filter cannot select `BACKUP_POLICY`.
- **Governance gap:** platform settings/checkout help saves are immediate and audited, not maker-checker. High-risk settings rely on an out-of-band second review.
- **Catalog drift risk:** a runtime key added without a catalog definition will display as Unregistered and cannot explain its effect.
- **Export scope risk:** table exports are current-page only; do not treat them as full-result exports.
- **Documentation gap:** historical design claims about weekly drills/hourly Redis/ready-to-run backup certificates are superseded by the storage/backup parts.

## 8. Verification and tests

- `tests/e2e/admin/platform-settings.spec.ts` proves sections, search, status badges, the drawer, current vs scheduled versions, unconfigured/managed settings, the typed save body with change note and the phone layout.
- `tests/unit/platform-settings.test.ts` proves seeded-key catalog coverage, field hints, section/status translation, defaults, effective/scheduled versions, unregistered keys, search (including Arabic) and go-live aspect editors.
- `tests/e2e/admin/backups.spec.ts` mocks the backup overview and verifies the rendered health/schedule/drill state and the trigger request payload.
- `core-back/test/backup-admin/backup-admin-routes.test.ts` covers backup route authority, trigger/drill/policy behavior and audit entries.
- `core-back/test/automation/business-time.test.ts` covers the `calendar.holidays` object shape.
- `admin-back/test/core-contract.test.ts` proves the change note (`reason`) is forwarded to core.
- `tests/unit/academy-content.test.ts` covers the Academy content counts.
- The XLSX pipeline has no dedicated unit test in this repository; coverage is through page-level usage and the shared UI compliance test.

The backup E2E suite requires the live stack; the core backup test requires PostgreSQL/Redis.

## 9. Communication settings (2026-11-26)

The settings catalog registers four runtime keys with typed editors:

| Key | Section | Purpose |
| :--- | :--- | :--- |
| `communication.email` | Operations & data | Primary SMTP channel: host, port, security, credentials, sender and timeout. Merchant registration and sign-in stay in maintenance while it is not configured. |
| `communication.sms` | Operations & data | Optional signed SMS aggregator webhook and sender ID. SMS is additive; email remains primary. |
| `communication.policy` | Operations & data | Which templates may also use SMS (`OFF`, `AUTH_ONLY`, `CRITICAL_ONLY`, `ALL`) and whether staff may fall back to SMS when email is missing. |
| `auth.google` | Merchants & onboarding | Server-side Google OAuth 2.0 client ID, secret, redirect URI and optional hosted domain for merchant sign-in and registration. |

All four use `showWhenUnconfigured`, so they appear as **Using default** before the first save and can be created from the detail drawer. Secrets (`smtpPassword`, `webhookSecret`, `clientSecret`) use the `secret` field kind: the API returns a mask, a blank input keeps the stored value, and the value is stored encrypted in `platform_setting_secrets`.

The **Communication** tab sits beside **Platform settings** and **Notification templates**. It shows email, SMS and Google readiness (configured, source, missing fields, last test, last delivery, consecutive failures), the merchant maintenance banner and test-send actions. Each card opens the matching typed setting in the same detail drawer. The tab does not save values itself, so the change-note, checklist and immutable-version rules are identical to every other setting.

`tests/unit/platform-settings.test.ts` requires every definition string and field hint to have an Arabic entry; the communication strings live in `constants/i18n/settings.ts`. `tests/e2e/admin/platform-settings.spec.ts` covers the tab, the maintenance banner and opening the typed email editor.

## 10. Adding or changing a platform setting

The full developer checklist is in `docs/developer/platform-settings.md`. The
canonical rule is:

1. Decide whether it is a platform setting, deploy/env config, a domain column or
   static UI text. Never store secrets, personal data or AML-confidential
   evidence in a setting.
2. Choose an immutable `domain.name` key and a JSON object value with safe
   defaults.
3. Add the default to `core-back/prisma/platformSettingsSeed.ts` when every
   environment should have it.
4. Add the core reader with defensive parsing, a safe fallback and cache
   invalidation after a settings save.
5. Add the catalog definition in `settingsCatalog.ts`: section, summary,
   description, readBy, effect, risk, riskReason, defaults, keywords, edit/create
   flags and a hint for every field.
6. Add the typed namespace in `settingsSchemas.ts`; every field needs a label,
   hint, type and optional unit/default/options.
7. Add English and Arabic text in `admin-front/src/constants/i18n/settings.ts`.
8. Add or update unit, core, edge and Playwright tests.
9. Update this part, the route/test catalogues, `TRACKER.md`, the Guide article
   and the Companion snapshot when the operator-facing behavior changes.
10. Run `bun scripts/project-design/build.ts --check`, `git diff --check` and the
    relevant workspace gates.

Lifecycle status must be honest: if nothing reads the key at runtime, mark it
`DECISION` and say so. Do not present a recorded decision as a live switch.

## 11. Source references

### Old design sections

- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` — backup/restore/drill intent and corrected as-built notes.
- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` — admin operations/guide placement.
- `design/06-ui/portal_ui_implementation_plan.md` — settings, backups and export rollout.

### Code paths

- `admin-front/src/pages/system/backups/index.tsx`
- `admin-front/src/pages/settings/platform/index.tsx`
- `admin-front/src/pages/settings/platform/components/**`
- `admin-front/src/components/builders/model/{settingsSchemas,settingsCatalog,settingsSearch}.ts`
- `admin-front/src/pages/settings/checkout-help/index.tsx`
- `docs/developer/platform-settings.md`
- `admin-front/src/pages/academy/*.tsx`
- `admin-front/src/utils/xlsx/**`
- `packages/ui/src/data/PgSummaryExportCard.tsx`
- `packages/ui/src/data/PgFormChecklist.tsx`
- `core-back/api/internal/backups.ts`
- `core-back/api/internal/admin.ts` (settings handlers), `core-back/api/internal/academy.ts`
- `core-back/lib/approvalQueue.ts`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/test-inventory.md`

## 12. Change history

- 2026-11-03 — Initial canonical operations part. Records backup/target/drill/policy behavior, settings versioning/restore, checkout-support history/diff, academy reporting, export/checklist behavior, and the authority/workflow gaps.

## Security hardening (2026-11-05)

Backups page: actions are disabled unless backups are configured and the daemon is reachable; a full backup of all targets needs an extra confirmation; trigger and drill send an `Idempotency-Key` header (required by admin-back); policy form validation mirrors the edge rules (cron, minimum gaps, retention floors); server error text is sanitized and clipped.

## Safeguard checklists (2026-11-23)

Backup trigger, restore drill and policy changes now require the shared checklist before submission. Trigger keys: `BACKUP_TARGET_VERIFIED`, `LOAD_IMPACT_REVIEWED`, `AUTHORITY_CONFIRMED`; drill keys: `DRILL_SCOPE_VERIFIED`, `SCRATCH_ISOLATION_REVIEWED`, `AUTHORITY_CONFIRMED`; policy keys: `POLICY_SCOPE_REVIEWED`, `RETENTION_IMPACT_REVIEWED`, `APPROVAL_PATH_CONFIRMED`. The drill is now a checklist modal instead of an immediate confirm. Core filters the keys and records them in `BACKUP_TRIGGERED` / `BACKUP_DRILL_TRIGGERED` (including deduplicated retries) and the policy approval payload. Jobs/Outbox retries, notification retries, object-storage legal holds/maintenance, notification-template edits and settings/checkout-help exports use the same pattern. `ADMIN_SHOW_CHECKLISTS` hides the UI gate without changing the server path.

## Second-pass restore-drill rendering (2026-11-25)

The Backups page now reads the daemon's camelCase check objects (`doubleEntry`, `balanceParity`, `auditChain`, `objectStorage`) and their `ok` boolean before falling back to counters. A failed check with a successful query counter can no longer render as **Passed**. The object-storage parity check is shown as a fourth badge when the daemon includes it; the core DTO exposes `checks.objectStorage` as optional.

## Track E Evolution Admin UI (2026-12-01)

- **Platform Settings (`admin-front/src/pages/settings/platform/`):** Added `EvolutionConfigTab` (`Dynamic Configuration` — schema-driven `ConfigRegistry` list, scoped `PLATFORM -> JURISDICTION -> GATEWAY -> RAIL -> MERCHANT -> APPLICATION` resolution preview, JSON/structured override editor, history timeline, and version rollback) and `EvolutionFlagsPoliciesTab` (`Flags & Policies` — feature flag table/editor with deterministic merchant rollout simulator, retry policy editor, SLA/jurisdiction reference view, and regional business calendar holiday/override modal).
- **Jobs & Outbox (`admin-front/src/pages/system/jobs-outbox/`):** Added `RuntimeWorkersOpsTab` (`Workers & Ops Health` — live KPI strip across active workers/outbox/jobs/inbound queues, worker control editor honoring money-critical maker-checker approval proposals, and `Sandbox` reference-table dry-run/execute sync panel).
- **Reconciliation (`admin-front/src/pages/reconciliation/index.tsx`):** Added `MT940` and `CAMT053` formats to `STATEMENT_FORMATS` alongside a client-side parser preview for `:61:` SWIFT MT940 lines and ISO 20022 `camt.053` `<Ntry>` records.
