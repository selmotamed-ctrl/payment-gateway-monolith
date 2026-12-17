---
id: admin-ui.help
title: Contextual Help
status: implemented
confidence: high
last_verified: 2026-12-17
verified_against: provider-identity-and-plane-policy-2026-12-17
code:
  - admin-front/src/components/guide/ContextHelpButton.tsx
  - admin-front/src/components/guide/ContextHelpDrawer.tsx
  - admin-front/src/components/guide/ContextualHelpDrawer.tsx
  - admin-front/src/components/guide/resolveGuideScreen.ts
  - admin-front/src/components/guide/useContextHelp.ts
  - admin-front/src/components/guide/SafeguardDialog.tsx
  - admin-front/src/components/guide/useSafeguard.ts
  - packages/ui/src/layout/PgPageHeader.tsx
  - admin-front/src/layouts/default.tsx
  - admin-front/src/content/guide/generated/context-map.json
  - admin-front/src/content/guide/generated/cards.en.json
  - merchant-front/src/components/guide/ContextualHelpDrawer.tsx
  - checkout-front/src/components/help/**
design_sources:
  - design/07-guides-and-academy/guide_system_design_and_content.md
  - design/07-guides-and-academy/complete_zero_to_hero_guides_and_academy_specification.md
tests:
  - tests/unit/guide-content.test.ts
  - tests/unit/guide-screen-resolution.test.ts
  - tests/e2e/admin/guide-context.spec.ts
  - tests/e2e/admin/guide-safeguard.spec.ts
  - tests/e2e/admin/global-search.spec.ts
  - tests/e2e/exhaustive/exhaustive-admin-surface.spec.ts
gaps:
  - Drawer summaries, card titles and situation titles are English-only; the screen map is generated from the English guide design.
  - "`sg-release-reservation` has no wired UI action; `sg-reverse-adjustment` is wired on the Adjustments page."
  - The merchant drawer and checkout help center are separate products and are not fed by the admin context map.
---

# Contextual Help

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
