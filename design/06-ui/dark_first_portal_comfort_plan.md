# After hours — a dark-first redesign for the four payment portals

**Implementation brief · 12 December 2026 · Proposed**

**Owner preference:** Dark mode is the everyday workspace. Design it first, inspect it first, and use it to judge the result. Light mode and Arabic must feel equally deliberate. Keep System, Light and Dark choices and their persistence.

## 1. Hand this to the implementing agent

> Implement this plan end to end, starting with the shared `@pg/ui` package. Open the five images below at their intended size. First prove the direction on Admin Users and mobile Checkout with real components and populated fixtures. Compare screenshots, correct the visual differences, then carry the system through Admin, Merchant, Checkout and Fake Rails. Work through phases C0–C6, including the route inventory, interaction tests and visual review. Deliver the working changes, paired screenshots, measurements and a list of any unverified states. A palette swap or four polished demo pages is incomplete.

**The design problem:** A person opening Users should see people. A checker opening Approvals should see decisions. A payer should see whom they are paying, how much and what to do next. Give these things the most contrast and space. Put occasional work where it is needed, so daily work can breathe.

**Keep the familiar parts:** brand mark, left/right navigation rail, breadcrumbs, page actions, metrics, tables, inspectors, shortcuts and focused payer flow. Keep existing URLs, capabilities, business rules, exports, help and safeguards. No new backend, chart library, font download, UI kit or permanent second theme system is needed.

**Order of precedence:** financial accuracy, security, accessibility and action availability → clear task hierarchy → visual references → exact dimensions. The boards are original static studies using the project fonts and icons. Data, names, menu subsets, controls and text are illustrative. Never ship the images as UI, fake data, invent an API capability or remove a workflow to match a picture.

## 2. Visual target

### Admin · a directory rather than a stack of panels

**Current first viewport** — Chromium, 1440 × 900, dark, mocked staff account. The export checklist is visible, but the directory is below the fold.

![Current Admin Users screen with eight equally weighted metrics and a full summary export checklist occupying the viewport](comfort/users-before-dark.png)

**Target at the same size.** Look at the order: title and Invite → four useful counts → policy sentence → search and people. Notice the generous space *inside* the rows, the vertical alignment from title to table, and how little needs a border. The sixth row ends at about y=868.

![Dark Admin Users concept with four headline counts, secondary totals, access guidance and six complete records](comfort/users-dark.png)

### Merchant · follow the money

The balance and volume lead. A wide trend answers “when?”, a ranked comparison answers “where?”, and the transactions start immediately below. Keep amounts aligned and units attached. Use real period definitions and supported actions even where the illustration abbreviates them.

![Merchant dashboard concept showing balance, payment volume, volume by rail and recent payments](comfort/merchant-dark.png)

### Checkout · one decision at a time

Two **separate** 390 × 760 phone views, English and Arabic. The merchant identifies the recipient, the total is the strongest element, and the fee breakdown stays visible. The selected method has both a ring and a radio indicator. Arabic is composed from the right; the amount stays intact.

![English and Arabic mobile checkout concepts with an itemized total and three payment methods](comfort/payment-dark.png)

### Fake Rails · the same care on a small surface

Use the form proportions for sign-in, reset and verification screens. Keep a clear test-environment label, a calm empty canvas and visible field labels. A workstation login should feel as considered as a dashboard.

![Fake Payment Rails sign-in concept showing a single understated panel with labeled fields](comfort/tester-dark.png)

## 3. What to fix first

Observed on local built previews at revision `2d3be466`, with mocked APIs and default desktop layout. Values are CSS pixels relative to the **initial viewport**, before scrolling. Re-establish them on the implementation branch. Do not diagnose production data defects from incomplete mock payloads.

| Observed | Why it matters | Required response |
| --- | --- | --- |
| Users: metrics y=350, filters y=944, table header y=1110, first record y=1173 | The page spends its first screen preparing for an export. | Separate reading from exporting. Group metrics by importance. Keep search visible and advanced filters closed initially. |
| Approvals: filters y=940, header y=1323 | The decision queue is difficult to reach repeatedly. | Put actionable requests and blockers ahead of secondary analysis and long guidance. |
| Admin Dashboard: metrics start at y=528 | The dashboard delays the answers it exists to give. | Put scope beside the title, key figures next, then operational exceptions. |
| Dark canvas `#09090b`, card `#121215`, muted text `#71717a` | Muted text measures only 4.12:1 and 3.87:1 respectively. Labels disappear while bright text and outlines dominate. | Lift the dark surfaces, soften primary white and **brighten** supporting text. |
| Metric captions 11 px, table text 13 px, subtitle 13.5 px; sampled table header 63 px and rows 60 px | Tiny type inside tall boxes still feels dense. The documented 42/48 geometry does not describe this rendering. | Fix the cascade and content hierarchy. Increase legibility while controlling redundant padding and header height. |

**Visual rule:** remove a competing element before reducing a gap. If a page feels busy, first remove repeated titles, repeated status pills, duplicate buttons and permanently expanded secondary tasks. If it feels empty, move useful content up. Never solve either problem with browser zoom, a smaller root font, hidden overflow, or fixed-height text containers.

## 4. Shared visual specification

All measurements are design targets at 100% text size. Use semantic `--pg-*` tokens, `rem` for typography, logical spacing and minimum sizes that can grow. Reuse existing token names where possible. Add missing roles in the package only.

### 4.1 Surfaces, ink and emphasis

| Role / token suffix after `--pg-` | Dark | Light | Use |
| --- | --- | --- | --- |
| `bg-canvas` | `#10141c` | `#f4f6fa` | Main workspace and top bar |
| `bg-surface-subtle` | `#131923` | `#eef2f8` | Sidebar, inset fields |
| `bg-surface` | `#171d28` | `#ffffff` | Cards, table body, dialogs |
| `bg-table-head` | `#1c2432` | `#f1f4f9` | Column labels, quiet grouping |
| `bg-elevated` / `bg-surface-hover` | `#202938` | `#eef2f8` | Floating menus, hover, quiet tools |
| `bg-surface-active` | `#293453` | `#e4eaff` | Current route, selection, chosen method |
| `border-subtle` | `#2b3546` | `#dce3ed` | Decorative seams and dividers only |
| `border-strong` | `#75849d` | `#697b95` | Necessary field outlines and empty selection controls |
| `ink-primary` | `#e6ebf4` | `#172135` | Titles, identities, amounts |
| `ink-secondary` | `#b8c2d2` | `#455570` | Body, navigation and headers |
| `ink-muted` | `#9aa8be` | `#586880` | Supporting information, dates, axis labels |
| `accent-primary` / `accent-brand` | `#aebaff` | `#4054b8` | Main action, interactive text, selected marker |
| `accent-primary-hover` | `#c2cbff` | `#3446a1` | Hover on filled primary |
| `ink-on-accent` | `#10141c` | `#ffffff` | Text and icons on primary fill |
| `status-success-text` | `#74d9b2` | `#146448` | Confirmed, healthy, succeeded |
| `status-warning-text` | `#f6c47b` | `#85500a` | Pending attention, nearing expiry |
| `status-danger-text` | `#ffa09e` | `#a32a39` | Blocked, destructive, failed |
| `border-focus` | `#ffffff` | `#111827` | Keyboard outline, 2 px solid with 2 px offset |

- **Dark hierarchy:** the canvas recedes, the table reads as one plane and only the active control rises. Use a single 1 px seam or a surface change, rarely both between siblings. No black wells, glowing outlines, ornamental gradients, glass blur, neon charts or shadows on every card. One restrained shadow on floating layers, with an opaque fill. Preserve brand artwork.
- **Color budget:** periwinkle means interactive or selected. Prefer neutral text for ordinary values. Use a small dot plus explicit text for operational states; reserve a tinted block for a condition requiring attention. Never tint an entire row by status. Keep Live/Sandbox, drift and irreversible-action warnings unmistakable. Never imply a zero reading when data is unavailable.
- **Contrast:** `ink-muted` on surface/active is about **7.02/5.10:1 dark**, **5.67/4.72:1 light**. Primary button contrast is **9.89:1 dark**, **6.61:1 light**. Test computed, composited colors, including hover, sticky cells, autofill, focus, all status backgrounds and chart labels. Require ≥4.5:1 for readable text, ≥3:1 for essential non-text marks, boundaries and focus. Do not lower contrast by adding parent opacity. Reserve faint ink for decoration.
- **Theme behavior:** preserve initial paint, stored overrides, OS changes in System mode, cross-tab sync and `color-scheme`. Update body-level floating panels, native autofill, scrollbars, selection and charts while open. A dark reload must not flash white. Keep report paper, print output and embedded document assets on their intended colors.

### 4.2 Type and numbers

Use existing self-hosted **Plus Jakarta Sans** for Latin, **Cairo** for Arabic, **JetBrains Mono** for codes and references. Use actual available weights. Start Latin word spacing around `0.06em` where words run together; avoid doubling an existing rule. Arabic uses normal tracking and word spacing, with 1.65–1.8 line height for prose. Inspect mixed names, dots and diacritics.

| Role | Size / line height in px | Weight |
| --- | --- | --- |
| Page title | 30/38 desktop, 24/32 phone | 700 |
| Section / dialog heading | 18/26 or 20/28 | 600–700 |
| Metric / checkout total | 28/36 or 34/46 | 600–700 |
| Body, subtitle, identity | 15/24 | 400–500 |
| Table, navigation, control label | 14/21 | 500; 600 when selected |
| Metric label | 14/21, sentence case | 500 |
| Column header, metadata, hints | 13/20 minimum | 500–600 |
| Form input, mobile action | 16/24 | 400–600 |

Prefer weight and space over all caps. Keep explanatory text to about 60–75 characters per line. Use tabular numerals where supported and measure alignment with the actual bundled fonts. Use shared money formatting, original decimal strings, currency precision, signs and scale. Align amounts to the numeric column edge; use a nonbreaking gap before the smaller currency. Isolate amounts, references, emails and codes with bidi-safe markup. Never round, truncate, hide a negative sign or infer a currency for fit. Reflow the column or the value/unit group instead.

### 4.3 Rhythm, geometry and motion

| Element | Desktop reference | Adaptation |
| --- | --- | --- |
| Navigation / app bar | 256 px rail, 64 px bar, 44 px links, 20 px icons | Retain existing collapse/overlay behavior. Collapse before content collides. |
| Main page | 32 px top, 36 px sides at 1440; 24 px between sections | 24 px sides at laptop/tablet, 16–18 px phone. Keep existing large-screen content cap. |
| Grouped surface | 16 px radius, 24 px inset; no nested frame | 12 px radius and 16 px phone inset. Flush tables retain padded toolbar/footer. |
| Related elements | 4–8 px label to value, 8–12 px control cluster, 16–20 px fields | Use one spacing owner per gap. Never combine parent gap and child margins for the same space. |
| Toolbar / form | 42 px tools, 46 px inputs, 9 px corners | 44 px minimum touch targets; checkout methods 64 px minimum, CTA 52 px. |
| Table | 44 px header, 56 px single-line comfortable row, 16 px cell insets, 24 px outer edge | Explicit compact mode: 40 px header, 48 px row, 36–40 px tools. Keep type readable. |
| Inspector / dialog | 24 px inset, clear title and footer, one scrolling body | Preserve content-driven wide inspectors for comparisons. Full-width on small screens with safe-area insets. |

Use 100–140 ms color transitions and 160–200 ms enter/exit for overlays. No scaling labels, moving rows on hover, count-up money, continuous shimmer or decorative chart animation. Honor reduced motion. Use a distinct focus outline on every interactive element, including selected navigation, row menus and chip removers. The gap around a light primary button must expose the darker surrounding surface. Provide forced-colors equivalents.

### 4.4 How the workspace adapts

Use available **content width** after the navigation rail and page insets, not a device name. Start with these transitions and move them earlier if localized content collides:

| Content width | Directory and dashboard composition |
| --- | --- |
| 960 px and above | Title and actions share one line, four headline metrics across, search and tools in one row. Use the full desktop table. |
| 640–959 px | Wrap the actions as a group. Use two pairs of metrics if four values cannot fit. Stack chart panels before legends crowd the plot. Keep scope, search and Filters visible. |
| Below 640 px | Keep the primary action beside or directly below the title. Group other tools in a named menu. Use a two-column summary, secondary totals disclosure and full-width search with an adjacent filter trigger. For Users, combine identity and role, keep status visible and expose details through Open. |

At every width, keep DOM reading order aligned with the task. Mirror shell, disclosure chevrons and inline actions in RTL. Keep non-directional icons, identifiers and number sequences intact. Verify the longest EN and AR labels in each state. Add both translations together, including dialog titles, accessible names and result counts.

## 5. Implementation sequence

Start with `AGENTS.md`, `project-design/INDEX.md`, the current parts for each area, `packages/ui/CATALOG.md` and the linked tests. The current parts describe the running system; this brief describes the intended changes. Keep each phase independently reviewable. Resolve failures before expanding the rollout.

### C0 — Establish a trustworthy baseline

1. Inventory each portal's router, sidebar, standalone screens and routed dialogs. Produce a table with `portal · route · family · primary task · dominant component · current exceptions · test/fixture · coverage`. Include roles with fewer actions, restricted access, sandbox mirrors, mobile and hosted flows. Give every route a family and an owner; a shared package change alone does not prove coverage.
2. Rebuild the portals and use `tests/e2e/fixtures.ts`, `admin/users.spec.ts`, `admin/approvals-subjects.spec.ts`, `admin/ui-polish.spec.ts` and `checkout/payer-resilience.spec.ts` under `tests/e2e/` as starting points. Supply realistic synthetic data: ≥12 users, mixed request states with `subjectContext`, chart dates and amounts, recent payments, three selectable methods, long Arabic names, large and negative values. No real customer data or secrets in screenshots.
3. Capture dark first, then light, in EN and AR. Freeze dates, locale, timezone, fixture responses and browser version; wait for fonts, charts and settled requests. Record theme, viewport, root font, density, runtime flags, scroll position, element bounds and winning CSS declarations. Use the same data before and after. Capture the actual first viewport separately from full-page and scrolled states.
4. Trace `packages/ui/src/tokens/index.css`: `vael-ui` → `fintech-2026.css` → `layout-policy.css` → `components.css` → `parts/*.css` → `parts/tokens-final.css`. Also inspect portal globals, legacy compatibility variables and inline component dimensions. Map duplicate declarations to their owner. Check rendered values, not just token definitions.

**Exit:** populated baselines, route matrix and a list of conflicting selectors and test assumptions. Fix incomplete mocks before calling empty or `undefined` content a product bug.

### C1 — Establish the shared system

- **Tokens:** in `fintech-2026.css` own the theme pairs, typography and semantic aliases. In `layout-policy.css` own page, stack, form and card spacing. Consolidate duplicate definitions from `components.css` and `parts/tokens-final.css` into the appropriate owner without breaking existing aliases or the neutral focus policy. Preserve import order. Do not append a new “final override” sheet.
- **Layout:** update `layout/{PgLayout,PgPageHeader,PgShellPrimitives}.tsx` and `tokens/parts/layout.css` under `packages/ui/src/`. Make `PgPage`, `PgStack`, `PgCard` and `PgSection` express the rhythm through props. Title, subtitle and wrapping action group form one header. Remove duplicate separators. Give headings, toolbar search and table content consistent inline edges.
- **Controls:** update `actions/`, `inputs/`, `feedback/` and their token parts together. One filled action per decision area. Secondary actions are quiet, destructive actions labeled and separated. Rest → hover → pressed → focus-visible → disabled/loading must be distinguishable without changing bounds. Align labels, leading icons, caret and clear controls optically. Reserve room for meaningful validation, not a blank hint row beneath every compact filter.
- **Overlays:** use `PgDialog`, `PgDrawer`, `PgMenu`, `PgTooltip`, `PgCommandPalette`, existing date/autocomplete panels and the shared stack. Keep stacking, viewport flipping, focus return, Escape, nested dismissal and scroll lock intact. Test an autocomplete over a drawer with a confirmation on top. No clipping wrappers, manual page popovers or simultaneous dismissal of two layers.
- **Feedback:** distinguish loading from empty, no matches, denied, stale, partial failure and offline. Keep previous results visible during refresh when safe; label stale data. Stable skeletons approximate final geometry. Use `PgAlert` for actionable issues and existing toast APIs for transient outcomes. Keep errors near the field with accessible associations and a recovery action.

**Engineering rule:** all reusable primitives, styling and variants live in `packages/ui`. Use existing Vue 3.6 Vapor patterns; do not capture initial props, rebuild filter slots on selection or lose provider context on async branches. Keep public APIs compatible while migrating. For any new primitive, implement RTL, theme and keyboard behavior, export from `src/index.ts`, test in `packages/ui/test/` and document in `CATALOG.md` **before** consuming it. No raw controls, hard-coded portal colors, copied token files or inline spacing overrides.

**Exit:** component states work on all surface levels in both themes; package tests verify theme changes while mounted and asynchronous content changes without lost focus.

### C2 — Make Admin Users the reference workspace

Work in `admin-front/src/pages/users/{index.tsx,metrics.ts}`, `admin-front/src/layouts/default.tsx`, the shared components below and their token parts. Build the actual screen, not a disconnected showcase.

1. **Shell.** Keep a single brand lockup, environment, navigation groups and one account location. Remove duplicated page titles and duplicate account treatment. Keep breadcrumbs, drift indication, search, Guide, locale and theme available. Use a filled current link with an inline-start marker and `aria-current`. Keep active items visible in the independently scrolling rail. Preserve `Ctrl/Cmd+K`, `Ctrl/Cmd+Shift+K`, skip links and the single `PgMain` scroll owner. At narrow widths collapse search to a labeled trigger rather than clipping its text.
2. **Header.** “Admin users”, a one-line purpose, Help, Export, Invite user. Put refresh in one clear place; if it refreshes both summary and list, preserve that scope. Hide unavailable actions by existing capability rules. Keep Invite primary only where authorized.
3. **Metrics.** Extend `data/PgMetricStrip.tsx` with a primary/secondary grouping option. Show total, active, invited and activation pending in a single plane. Suspended, disabled, makers and checkers share a supporting line, still labeled and operable where applicable. Preserve definitions and drill-down filters. Pending activation can overlap invited; never sum them as exclusive states. Use text rather than repeated “Watch/Clear” chips. Keep critical exceptions visible regardless of grouping.
4. **Policy.** Replace the persistent saturated information banner with a small shield and a legible sentence about independent approval. Keep immediate restrictive-action rules available in the adjacent disclosure and repeat the relevant consequence in the actual edit flow. Never collapse an active blocker or critical warning.
5. **Directory.** Lead with user identity, role, status, access, MFA and actions. Make “invited”, “accepted, awaiting activation”, “activation requested” and “active” distinguishable. Keep all other fields available via columns or the existing inspector. Maintain default/saved visibility choices, `?roleId=`, pending-approval links, self-selection restrictions, bulk actions and current export scope.

#### Export interaction contract

`data/PgSummaryExportCard.tsx` currently hosts both `PgFormChecklist` and the strip. Separate them through a reusable review flow. Allow the existing inline composition during migration. Use a shared trigger/slot, dialog and checklist so the portal can place the trigger in the header without duplicating gating logic.

| Event | Expected behavior |
| --- | --- |
| Open Export | Offer the existing authorized operations by name, e.g. **Export summary** vs **Export records**. Explain whether the operation covers a summary, filtered set, selection or current page. Never conflate them. |
| Choose a guarded export | Open a review dialog with scope, count if known, required checks and Cancel / Download XLSX. Opening review must be possible before checks are completed. Opening never downloads. |
| Review | Preserve the current checklist IDs, array/record model shapes, change events and parent `checklistComplete` gate. Show progress and incomplete reason. No pre-checking or sharing acknowledgements between actions. |
| Confirm | Re-evaluate capability, disabled/loading, scope and checklist gates in the handler. Guard double submit. Call the same audited handler and shared XLSX pipeline exactly once. Preserve translated headings, filenames, formatting and error behavior. |
| Cancel, success or change of scope | Reset action-specific checks; restore focus. Invalidate review if filters, selected records, actor, environment or snapshot change. On recoverable failure, retain context and offer a deliberate retry for the same scope. |
| Runtime flags | Preserve `ADMIN_SHOW_CHECKLISTS` and `ADMIN_SHOW_HELP_PANELS` behavior. With checks hidden, follow the existing permitted path; respect independent disabled conditions. Never change server policy or weaken mutation/approval checklists. |

#### Table interaction contract

- Update `data/table/{PgApiTable,Table,HeaderFooter,TableFilters,TableRowActions}.tsx`, `filters.ts` and `tokens/parts/table.css`. Start with one toolbar: always-visible search, Filters + active count, result count, refresh and available column controls. Keep the data surface flat. Never nest an extra card around `PgApiTable`.
- Replace the desktop-wide expanded default from `createTableFilterSurface(!display.mobile.value)` with explicit initial-state rules. Default closed for optional filters, honor intentional overrides, keep required scope selectors visible. Active chips with removal and Clear all stay outside the disclosure. Deep links, server queries, debounce, sorting, pagination and selections must behave exactly as before. Opening or closing alone must not refetch or reset values.
- Keep `comfortable` as the normal presentation; make `compact` available for high-volume work through existing table preferences or a shared density control. Preserve explicit compact consumers. A density change never resets query, selection or column order. Do not force compact mode on phones.
- One named row action and one overflow button at most. Preserve sticky inline-end cells, opaque backgrounds, context menu, `Shift+F10`, native link behavior and keyboard navigation. Preserve real headers and sorting semantics. Show a contextual bulk toolbar only while selected, including selection count, clear and unavailable-action reasons.
- For phones prioritize identity, state, value or next step. Move secondary detail into a reachable disclosure. Wide ledger/comparison tables may scroll horizontally **inside** a labeled, keyboard-reachable region; keep the primary identifier readable and prevent the sticky action column obscuring values. No page-level horizontal scroll.

**Exit:** compare Users with both reference images. Exercise search → filter → inspect → back, invite, partial bulk failure, canceled export, blocked download and successful export. Verify a keyboard-only pass and the first-viewport targets in §6.

### C3 — Prove mobile Checkout before scaling

Start at `checkout-front/src/pages/pay/[linkKey]/index.tsx`, the payer components, help drawer and sandbox inspector. Use `@pg/ui` variants for the receipt, selectable methods, form controls and errors. Keep the payer route standalone with normal page scrolling and a centered reading width around 480 px on larger screens.

1. Merchant and compact utilities → itemized total → eligible methods → next step. Keep currency, fees, expiry and any exceptional condition visible. Display only supplied amounts; preserve rail-dependent updates and current selection rules. The chosen state in the board is after selection, not permission to preselect a method.
2. Allow the entire method row to activate the option. Give the group a name, radio semantics, keyboard behavior and explicit unavailable reasons. For many rails, preserve all eligible methods and a clear route to the action. Show method-specific fields only when relevant.
3. On details/OTP, retain a concise amount and recipient summary, persistent labels, paste support, correct keyboard type and visible resend/error state. Keep the focused field and action reachable with the virtual keyboard and safe-area insets. Do not use a sticky footer that obscures content.
4. Use **Continue** only for an intermediate step. Name the final action and amount accurately. Preserve existing retry/idempotency, pending verification, refresh/recovery, redirect/widget and return behavior. Distinguish processing, unknown, declined, expired and confirmed success with text and an appropriate next action. Never present uncertain payment as successful or encourage duplicate payment.
5. Inspect Help, public certificate verification, empty methods, long instructions, one/many methods and Sandbox separately. Keep Sandbox conspicuous without letting diagnostics compete with a live payer journey.

**Exit:** match both phone compositions, complete a mocked successful and failed journey, and verify interrupted submission recovery via `payer-resilience.spec.ts`. Compare the result with Users in dark mode; both must look like one product.

### C4 — Roll out the operational patterns

Apply these recipes throughout the C0 inventory. Migrate portal-specific wrappers in `src/{layouts,tables,forms,features,components,styles}` where they override shared behavior. Remove obsolete local rules as their owners move to the package. Check actual pages, including uncommon routes.

| Area / starting point within `admin-front/src/` | Required design and behavior |
| --- | --- |
| `pages/dashboard/` | Period and currency beside title. First row: leading metrics with denominators, currency and all-time distinctions. Next: exceptions, route health and approvals with count, age and direct action. Then trends and recent attempts. Move snapshot review to the export action. Never bury drift or service incidents. |
| `pages/approvals/` | Prioritize request, proposed change, requester, state and expiry. Keep urgent queues, active scopes and checker restrictions visible. Inspector order: decision brief → blockers → current/proposed diff → evidence → technical payload disclosure. Keep required rationale, safeguards, maker/checker separation and decision controls reachable on short screens. |
| `pages/roles/`, `components/users/`, `PgAuthorityMatrix`, `PgAuthorityDiff` | Quiet group surfaces, searchable authority names, readable counts, changes and warnings. Explicit inherited/granted/denied states and lock reasons; preserve select-group exclusions and pending locks. Never depend on red/green alone. Test long bilingual names. |
| Merchants, join requests, KYB, wallets, transactions, reconciliation and finance | Identity and state → exception/next action → key facts → tabbed records and history. One surface per task. Keep filters, deep links, currency, natural signs, before/after values and exact timestamps available. Long documents and journal details scroll independently where needed. |
| Settings, gateways, routes, backups, storage, jobs, cases and AML | Overview and health first, clear scope, grouped forms with persistent labels, concise hints, advanced options disclosed. Keep dangerous actions visually separate. Distinguish current vs scheduled, computed vs overridden, unavailable vs zero. Keep sensitive material masked. |
| Report Studio, catalogs, Guide, Academy, auth and Sandbox | Style editor chrome and controls, not printed reports. Give long reading views a comfortable line length and navigable tables. Preserve reader shortcuts, progress, exam controls, auth recovery, environment badges and independent sandbox navigation. |

For forms, use one column by default and two only for short related values with sufficient width. Group fields by the operator's decision. Keep inline errors, a reachable summary for long forms, focus on the first invalid field and a named next action. Preserve unsaved-change guards. On narrow screens stack comparisons with repeated “Current” / “Proposed” labels rather than squeezing columns into unreadable strips.

**Exit:** work through the admin route matrix, including a low-authority session, long diffs, tab changes, deep links, nested overlays, empty/error/loading states and a full multi-step form. No remaining unreviewed one-off admin layouts.

### C5 — Merchant and Fake Rails

**Merchant** — `merchant-front/src/layouts/default.tsx`, `src/pages/dashboard/index.tsx`, then onboarding, wallets/statements, cash-outs, payment links, payments, disputes, POS, team, credentials, developer tools, reports and Sandbox.

- Share the Admin shell geometry and navigation treatment with merchant-specific tasks and permissions. Keep Live/Sandbox and application scope evident. On Dashboard put period/currency controls on the title line when they fit; present four metrics, then trend and rail comparison in roughly **62:38** columns with a 24 px gap, then recent payments. Stack when the smaller panel would be below about 320 px.
- Use `volumeByDay` for trends and `volumeByRail` for ranked horizontal bars with readable labels and values. Use a zero baseline and common scale, expose counts, preserve precision in text and tooltips, and provide a keyboard-accessible data alternative. Show all rails or an explicit expansion. Distinguish gross, commission and net by mark shape, labels and color; never stack components on top of a total. Verify the scope of `todayVolume` against the response before changing “Monthly Volume” or “Gross” labels.
- Map chart colors to shared tokens (`tokens/parts/charts.css` and the existing chart adapter). Use muted but readable ticks, quiet gridlines, sparse dates, a visible zero and distinct series. Place legends outside plotted values. Resize and recolor on theme, direction and container changes without reload. Test no data, a single point, negative net, many rails and long labels.
- Keep the public landing page's distinct brand composition. Audit its dark backgrounds, typography, CTA contrast and transition to login. Use the shared login proportions for auth forms without stripping onboarding, maintenance or recovery guidance.

**Fake Rails** — `fake-rails-front/src/pages/{login,dashboard,transactions,statements,chaos-matrix,hosted}/`.

- Sign-in: one centered panel, maximum width about 436 px, 32 px desktop inset, 20 px phone inset. Clear tester identity, accessible password visibility, theme control, validation and obvious submission state.
- Dashboard and tables: apply the same numeric alignment, toolbar, row hierarchy and inspectors. Separate scenario configuration from running transaction status. Show active overrides, scope, reset affordances and effects in words. Keep test identity visible at all widths.
- Hosted/embedded: verify small frame widths, challenge, approve, decline, expiry and return. Preserve embedding contracts and existing authentication. Keep the customer-facing step visually independent of tester controls.

**Exit:** compare populated Merchant and tester login against §2, then inspect the remaining two portal inventories. All four portals now use the same underlying type, controls, surfaces, spacing, overlay and state conventions.

### C6 — Verify, refine and document

Run §6. Fix issues at their shared source, recapture affected routes and compare. Review the four portals side by side: a search box, date control, money value, status, primary button and drawer should be immediately recognizable across them. Preserve deliberate differences such as Checkout's larger touch actions.

Document adopted tokens and variants in `packages/ui/CATALOG.md`. Update the affected parts in `project-design/parts/{03-admin-front,04-merchant-front,05-checkout-front,06-fake-rails,08-testing}/`, the future register and `project-design/TRACKER.md` with actual results. Regenerate derived documentation. Record any residual visual exceptions and why they remain.

## 6. Acceptance contract

### 6.1 First-viewport tests

At 1440 × 900, English, 100%, comfortable density, full permitted fixture, normal healthy state, runtime checklists/help **enabled**, no active optional filters, fresh scroll position and loaded fonts:

| Screen | Required initial result |
| --- | --- |
| Admin Users | First metric label by y=240, search by y=460, first data row starts by y=550, **at least six complete rows** visible. No permanent export checklist. |
| Admin Approvals | Search/filter trigger by y=460; first request starts by y=570. At least four complete realistic requests, including an actionable state and a blocked one. |
| Admin Dashboard | First metrics by y=250; route health and approval queue summaries visible without scrolling, with period and currency legible. |
| Merchant Dashboard | Four readable figures, both chart titles and plots, first recent payment starts by y=830 and is fully visible. |
| Checkout at 390 × 760 | Merchant, full total, breakdown, three methods and entire Continue button in the sample selection step, in EN and AR. |
| Fake Rails at 1280 × 720 | Complete labeled login form and primary action visible and centered. No clipped helper/error text on shorter viewports. |

At 1280 × 720, Users and Approvals must each expose at least two complete records. At 390 × 844, expose search and the first record on those lists using a shorter summary with expand access to secondary facts. Validate Arabic independently; allow natural growth but keep the first actionable item in view on the standard fixtures. At high zoom, long translations, error states or critical incidents, let content flow. **Never hide warnings, reduce text size or clip data to pass a fold test.**

Measure using `getBoundingClientRect()` after loading. Count only real rows whose top and bottom fall inside the visible scrollport and viewport, excluding skeletons, sticky occlusion and covered controls. For standard one-line rows assert 56 ± 2 px comfortable, 48 ± 2 px compact; headers 44 ± 2 / 40 ± 2. Verify row actions are centered and no overlapping text. Test multiline decision rows separately.

### 6.2 Visual and interaction matrix

| Coverage | Required checks |
| --- | --- |
| Reference pages and Approvals | Dark/light × EN/AR × 1440×900, 1280×720, 768×1024, 390×844, 360×800. Add 390×760 for Checkout and a 320 px reflow pass. Verify 1920 px does not stretch prose or detach actions. |
| Every other routed family | Populated dark desktop and phone, plus light and Arabic samples. For every route record a render/interaction result or a concrete blocker. Check standalone, auth, print preview, overlay and embedded layouts separately. |
| States | Normal, loading, no content, no matches, partial failure, retry, read-only, pending, selected, hover, focused, disabled, validation error, destructive confirmation. Test flags on/off, long data, alternate currencies, Live/Sandbox and deep links. |
| Navigation and accessibility | Keyboard-only and touch, zoom 200%, reflow at 320 CSS px, reduced motion, forced colors, screen-reader names and announcements, focus visibility/return, RTL arrow behavior, safe areas, mobile keyboard. No inaccessible hover-only information or page overflow. |
| Stability | First paint and theme switches; no blank flashes, scroll jumps, clipped menus, changing chart height on load, duplicate requests, lost input focus, visual collisions or new console errors. Check sticky actions after horizontal scrolling in both directions. |

**Automate the regressions.**

1. Extend `packages/ui/test/` for density, metric grouping, controlled checklist shapes, guarded exports, active filter chips, live locale/theme changes and overlay focus. Assert the actual action count and request scope. Keep the existing raw-control, spacing and icon gates.
2. Add focused Playwright comfort specs alongside each portal's tests. `tests/playwright.config.ts` currently starts Admin, Merchant and Checkout only. Add a Fake Rails project with a built preview on an unused loopback port, e.g. 5104, and matching mocks. Include a hosted-frame fixture.
3. Migrate `tests/e2e/admin/table-and-padding-geometry.spec.ts` deliberately: its ≤48 px row/action assertions and 34–40 px filters assume compact layout. Keep explicit compact tests, add comfortable bounds and retain alignment, reachable actions and wrapping checks. Update `ui-polish.spec.ts` to open the export review before measuring checklist rows. Keep report-run checklists and other safeguards tested in their own locations. Review `tests/unit/ui-2026-polish.test.ts` and shell tests for obsolete token assumptions; replace them with equally strong checks.
4. Add deterministic first-viewport screenshots and focused crops for each reference screen, an approval diff, filter state, export review, nested overlay and OTP error. Pin browser/OS/fonts and DPR. Compare the **implemented** baselines in CI, not arbitrary pixels against a concept PNG. Start at ≤0.5% differing pixels on stable page captures; investigate even small changes to text, focus or money. Mask only truly volatile fields. Never bulk-accept screenshots to make CI pass.
5. Run existing accessibility, shell, context menu, users, approval, authority, onboarding, sandbox, chart, checkout resilience and print regression checks. Exercise a filter and an XLSX export before and after; verify data, scope, columns, checklist evidence and permissions, not only the downloaded filename.

**Commands from repository root** (after installing each workspace's frozen dependencies; follow the full repository gate as applicable):

```bash
bun run ui:audit
bun run ui:icons:check
bun run ui:typecheck
bun run ui:test
for app in admin-front merchant-front checkout-front fake-rails-front; do
  (cd "$app" && bun run type-check && bun run build) || exit 1
done
(cd admin-front && bun run test:unit)
(cd merchant-front && bun run test:unit)
(cd tests && bun run test:unit)
(cd tests && bunx playwright test --project=admin --project=merchant --project=checkout --project=fake-rails)
bun scripts/project-design/build.ts
bun scripts/project-design/build.ts --check
bun scripts/project-design/check.ts
git diff --check
```

Use the new project name after registering Fake Rails. Rebuild previews after edits and stop stale preview servers before capturing. Record skipped live-stack, browser or environment-dependent tests separately.

### 6.3 Human review — required in addition to passing tests

1. **Five seconds, dark mode first.** At normal scale, identify the screen, environment, main value or record, and next action. If a border, badge, unrelated instruction or secondary button wins attention, revise the hierarchy.
2. **Twenty minutes of real work.** Filter users, inspect access, compare an approval, cancel and repeat a guarded export, reconcile a payment value against a statement, then complete the phone flow in Arabic. Check at ordinary and low ambient light. Record where the reviewer squints, loses their place, scrolls unnecessarily or hesitates. Fix recurring friction and repeat those tasks.
3. **Paired comparison.** Show the same fixture before and after side by side. Ask a frequent dark-mode user which is easier to read, whether any information became harder to find, and whether primary actions feel clear. Record unresolved feedback. If human review is unavailable, label it pending rather than claiming approval.

**Definition of done:** the implementing agent returns the route matrix, dark-first before/after gallery, light and RTL evidence, measured fold and contrast results, test output, human-review status and remaining exceptions. The user can read the main task sooner, with larger type and less competing chrome, without losing a single necessary action or safeguard.
