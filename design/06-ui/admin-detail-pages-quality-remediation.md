# Admin detail pages quality remediation

Status: implemented (2026-12-28)
Scope: commit `6a05c526` admin detail surfaces and their related list pages.
Authority: this document records the audit, information architecture, API contract changes, permissions, table requirements, implementation phases, acceptance criteria and verification matrix for the remediation. Runtime authority remains `backend-rs` and the shared `@pg/ui` design system.

## 1. Why this work was needed

Commit `6a05c526` introduced detail routes for operational records, but the first pass left the pages thin and inconsistent:

- Several pages were drawers over list rows rather than standalone reloadable, linkable pages (`Cash-outs`, `Adjustments`, `Disputes`).
- Related collections were embedded inside the detail response or sliced in JavaScript (payment links, tokens, POS terminals, wallet links, adjustments, application attempts).
- Payment attempt detail was an implementation dump: lifecycle, money, provider references, payloads and related records had no reading order, and inbound webhooks were limited to a summary array.
- Wallet detail had no native GL-account investigation surface; shards were not paginated and account-wide totals could not be distinguished from page totals.
- Payment link detail had no dedicated endpoint; rows omitted identity/configuration fields; detail fetched the whole list and matched by key.
- Application detail had no period metrics; business-use description was not exposed or editable consistently.
- Journal-entry detail showed account IDs without wallet/merchant context; adjustments could not be filtered by wallet.
- Entity links were plane-blind and lost list filter state when moving between Live and Sandbox mirrors or between related records.
- Many new labels had no Arabic catalogue entries, and the Guide context map did not map the new detail routes.

## 2. Audit inventory and baseline

Baseline screenshots were captured from the running local stack before the redesign in `/tmp/opencode/before/` (Application detail, Applications list, Payment link detail, Wallet detail, Journal entry detail, Transactions, Cash-outs, Adjustments, Disputes). The screenshot harness is `/tmp/opencode/capture-fast.mjs`.

| Surface | Baseline finding | Decision |
| :--- | :--- | :--- |
| `/applications` | Server-backed list, row actions navigated to detail, but legacy `ApiTable` contract and no URL filter restoration. | Keep server-backed list; row actions open `ApplicationDetail`; add new detail page and deep links. |
| `/applications/:id` | Legacy cards + embedded arrays for attempts/links/tokens/POS/audit; no period metrics; `businessUseDescription` missing. | Rebuild as investigation workspace with overview KPIs and 7 URL-synced tabs, all collection tabs on `PgApiTable`. |
| `/payment-links` | Shared Applications/links page; links visible but not linked to a detail page. | Row/card link opens `PaymentLinkDetail`. |
| `/payment-links/:id` | No dedicated endpoint; rendered from list row; no title/description/env/rail whitelist/split/updatedAt/wallet status. | Add `GET /internal/admin/payment-links/:id`; enrich list rows; rebuild detail with metrics, identity, ownership/settlement, usage, configuration and server-backed attempts. |
| `/transactions` | Server-backed attempt list and separate Inbound Webhooks route; row action opened detail; no URL filter sync. | Add deep links to detail from attempt and webhook rows; detail rows preserve history. |
| `/transactions/:id` | Dense drawer-era content; no lifecycle timeline; inbound events embedded; no masked/technical separation; no URL tab state. | Rebuild as investigation workspace with 5 URL tabs (Overview, Lifecycle, Financials, Related records, Diagnostics); server-backed adjustments/disputes/cases/inbound tables in Related. |
| `/inbound-webhooks/:id` | Minimal payload view; no operational summary, verification state, failure reason or redacted grouping. | Rebuild with operational summary + identity/dedup cards + collapsible redacted diagnostics. |
| `/wallets` | Server-backed list; opens wallet detail page. | Keep list; open native wallet detail. |
| `/wallets/:id` | Drawer-era tabs; GL panel was a drawer; statement lines table used legacy contract; links/cashouts/adjustments tables were embedded. | Rebuild 8 URL tabs: Overview, Statement, GL account (native `GlAccountPanel`), Applications, Payment links, Cash-outs, Adjustments, Status history — all server-backed. Preserve sandbox mirror 404 fallback. |
| GL account detail | Only existed inside a drawer; shards unpaginated; no account-wide totals. | New standalone `/finance/gl-accounts/:id` + `GlAccountPanel`; shard pagination + account-wide `shardSummary`; wallet/merchant references; repair/rollup/scale preserved. |
| `/finance/journal-entries/:id` | Account IDs only; no wallet/merchant links or per-currency verification. | Rebuild accounting investigation page with per-currency balance verification, `PgTable` lines, account/wallet/merchant links and related-record action. |
| `/merchants/:id` | Navigation links to wallets/applications/links/attempts already existed; some linked to list drawers or old query URLs. | Navigation now uses mirror-aware detail routes or list deep links for cash-outs, adjustments, disputes and journal entries. |
| `/?open=` for cash-outs, adjustments, disputes | Opened a side drawer over the list and lost shareable URL. | Replace drawers on lists with standalone `/cashouts/:id`, `/adjustments/:id`, `/disputes/:id`; keep `?open=<id>` redirects for old bookmarks. |
| `/disputes`, `/adjustments`, `/cash-outs` | Server-backed lists but row actions opened drawers; filter/tab state not preserved in URL. | Rewrite lists on `PgApiTable` with URL-synced pagination/search/sort/filters; row actions navigate to detail; preserve health summaries, checklists, server export and proposal/export flows. |
| Sandbox mirrors | Mirrors did not cover new detail routes; related links could jump to Live. | Add `SandboxMirror*Detail` routes and `relatedRouteName()` so relationships stay in the active plane; history-preserving `goBack()`. |

## 3. Standard detail-page architecture

Every detail page follows the same information architecture:

1. **Identity header** (`PageHeader`): human title, context subtitle, state badge, breadcrumbs to originating list, identity meta slot (mono references, environment/plane badge, timestamps), primary actions and overflow actions.
2. **Financial/metric strip** (`MetricStrip`): only meaningful, non-duplicated numbers (amounts, success rate, usage, age, deadlines), respecting redacted fields.
3. **Reading order tabs** when a page has more than one investigation lens; active tab is stored in `?tab=` (unknown values fall back safely).
4. **Overview cards** (`SurfaceCard` + `DescriptionList`): identity, ownership, routing, configuration, next steps; masked customer fields use `PayloadRows`, never raw JSON.
5. **Growing collections**: `PgApiTable` only — server-side pagination, search (when endpoint supports it), filters, sort, total, page size, loading/refetch progress, error + retry, refresh, row actions and entity links. No embedded arrays, `MiniTable`, local slice, or client pagination.
6. **Focused actions**: destructive/governed actions open `FormModal` with `FormChecklist` and safeguard confirmation; list pages no longer host inspect/process/evidence drawers.
7. **Plane-aware links**: `relatedRouteName(route, liveName)` keeps Sandbox mirror navigation inside the mirror; `goBack(router, fallback)` uses history when available and falls back to the parent list when opened directly.

Shared primitives added/updated in `packages/ui`:

- `PgApiTable`: `searchable?: boolean` hides the search control for endpoints without server-side search (e.g., application audit logs, webhook lists).
- `PageHeader`: `meta` slot for compact identity badges/references.
- `CATALOG.md` updated and package tests kept green.

## 4. Page-by-page summary

### Applications

- `ApplicationDetail` (`/applications/:id`) rebuilt:
  - Overview metrics from `GET /internal/admin/applications/:id/summary`: 30-day payment volume, success rate (counted denominator), active payment links/tokens/POS terminals, pending approvals.
  - Tabs: Overview, Payment attempts, Payment links, API tokens, POS terminals, Configuration & security, Activity & audit (authority-gated).
  - Attempts/links/tokens/POS/audit are server-backed `PgApiTable`s with filters, pagination, sort, subject deep links and XLSX where appropriate.
  - Identity/settlement/payment/security cards, `businessUseDescription`, pending approvals, governed lifecycle (`ReasonModal`, `ApplicationPolicyModal`, approval feedback) preserved.
  - Header overflow actions mirror the list actions (tokens tab, merchant, policy edit, suspend/reactivate) with authority gates.

### Payment links

- `PaymentLinkDetail` rebuilt with `GET /internal/admin/payment-links/:id`: identity, environment, expiry/cancellation, merchant/application/wallet ownership, fee bearer/split/rail whitelist, usage/remaining/active reservations; server-backed attempts table with `linkId` filter; cancel action with checklist + reason modal; old `?open=`/list URLs redirect cleanly.
- Payment link rows now include `title`, `description`, `env`, `railWhitelist`, `splitRatio`, `updatedAt`, `wallet`, `application.status`, and matched attempt where present.

### Payment attempts

- `AttemptDetail` rebuilt:
  - Header: reference, environment + provider badge, status/substatus summary.
  - Metrics: charged, settled, gateway fee, platform commission, net merchant (all Decimal strings via `MoneyDisplay`; redacted states preserved).
  - Tabs: Overview (outcome, parties/routing with merchant/application/link/wallet/GL links, masked customer info, next steps), Lifecycle (chronological timeline built from creation/OTP/steps/unknown/inbound/adjustments/disputes/terminal timestamps + retry-group table), Financials (amount breakdown, settlement/ledger/journal links, provider references), Related records (server-backed adjustments, disputes, operator cases, inbound webhooks via `sourceAttemptId`, `attemptId`, case reference and attempt UUID search), Diagnostics (redacted step logs with `PayloadRows`, technical metadata, eligibility).
  - Actions: Schedule inquiry modal with checklist (preserved); links to refund/adjustment and dispute flows.

### Inbound webhooks

- `InboundWebhookDetail` rebuilt with operational summary (processing status, signature verification, provider, environment, matched attempt link, received/processed, result, failure reason), event identity/dedup card, and collapsible redacted headers/body preview. No payload is fetched unredacted; no secrets logged.

### Wallets and GL accounts

- `WalletDetail` rebuilt with tabs: Overview, Statement, GL account, Applications, Payment links, Cash-outs, Adjustments, Status history. Statement lines use `AccountLinesTable` on `PgApiTable` with filters/date/direction/ref type and full-filtered totals; related tables use server endpoints with `walletId` params. Legacy `?tab=links` bookmarks map to `applications`; new links tab uses `?tab=payment-links`.
- `GlAccountPanel` + `/finance/gl-accounts/:id`: account identity, natural/stored balance, checkpoint/pending postings, shard distribution, integrity, wallet/merchant references, server-paginated shard table, posting lines table, rollup/scale/repair modals preserved. GL snapshot accepts `page`/`pageSize` and returns `shardsTotal`, `shardsPage`, `shardsPageSize`, account-wide `shardSummary` and `wallet`/`merchant` refs.

### Journal entries

- `JournalEntryDetail` rebuilt with per-currency balance verification, entry details, related record link, double-entry `PgTable` lines with GL account/wallet/merchant links, associated accounts and wallets card, and clean fallback when a source ref has no detail page.

### Cash-outs, adjustments and disputes

- New standalone detail pages replace list drawers:
  - `CashoutDetail` (`/cashouts/:id`): request context, wallet/merchant/destination, adjustment/journal linkage, age/overdue indicators, finance decision modal with checklist + safeguard (approve/reject, reason) and copy summary.
  - `AdjustmentDetail` (`/adjustments/:id`): context (merchant, source attempt, dispute, target owner, reverse commission, reason), approval/ledger panel (approval request, checker, rejection reason, journal entry, external/provider refs), reverse-executed modal with checklist + safeguard + reason, copy summary.
  - `DisputeDetail` (`/disputes/:id`): context (merchant, attempt, settled amount, rail/gateway, reason, deadlines), adjustment/ledger panel, submitted evidence (`JsonValueList` + supporting links), vault attachments download/delete/upload, evidence submission modal with validation + checklist, copy summary; blocked reasons explained.
- List pages rewritten on `PgApiTable` with URL-synced state, same segmented views (`open`/`history` or `executed` / `resolved` / `all`), health summary cards, checklists, server XLSX export, and proposal flow (adjustments). Row actions now navigate to the detail pages.

### Sandbox parity

- Every new Live detail route has a `SandboxMirror*Detail` alias in the router and sandbox API rewrite map: `SandboxMirrorCashoutDetail`, `SandboxMirrorAdjustmentDetail`, `SandboxMirrorDisputeDetail`, `SandboxMirrorGlAccountDetail` in addition to existing mirror detail routes.
- Route authorities are inherited from the underlying Live route plus `sandbox:read`.
- Legacy `?open=` redirects work inside mirror routes too (`prefix + screen`).
- `goBack`/`relatedRouteName` keep navigation inside the mirror and preserve list filters in browser history.

## 5. API and backend contract changes

| Endpoint / contract | Change |
| :--- | :--- |
| `GET /internal/admin/applications/:id/summary` | **New.** Last 30-day payment volume, successful/counted payments, success rate, total payments, active/total links, tokens, POS terminals, pending approvals, wallet identity. |
| `GET /internal/admin/applications` / `:id`, PATCH | Enriched with `businessUseDescription`; summary tests and validation updated. |
| `GET /internal/admin/payment-links/:id` | **New.** Returns `{ paymentLink }` with identity/configuration/ownership fields. |
| `GET /internal/admin/payment-links` | Rows enriched with title, description, env, rail whitelist, split ratio, updatedAt, wallet, application status, matched attempt. Filters/sort preserved. |
| `GET /internal/admin/finance/gl-accounts/:id` | Accepts `page`/`pageSize`; returns paginated shards plus account-wide `shardSummary` and `wallet`/`merchant` references. Backwards-compatible fields retained. |
| `GET /internal/admin/finance/journal-entries/:id` | Lines include `glAccount.walletId` for wallet drill-through. |
| `GET /internal/admin/adjustments` | Accepts `walletId` filter with UUID validation. |
| Admin edge routes | New upstream routes forwarded: application summary, payment link detail; GL detail query schema and route inventory updated (452 routes; applications 6, payment links 3). |
| Core route policy | Regenerated `routes-policy.json` with **675** unique routes (application summary + payment link detail added). |

Money remains `Decimal` / `NUMERIC(18,4)` end-to-end; new computations aggregate in SQL and serialize decimal strings. No schema migration was required.

## 6. Permissions, redaction and governance

- UI route authorities remain advisory; server authorities are enforced in `core-rs`.
  - Applications/links/attempts/webhooks/wallets: existing `merchants.read` / `support.read_merchant` / `attempt:read` gates.
  - Journal/GL: `profit.read`, `liquidity.read`, `finance:read`.
  - Disputes: `dispute:read`. Adjustments: `adjustments.propose`. Cash-outs: `cashout.process`.
  - Action visibility: `finance:write` for reverse, `attempt:inquire`, `dispute:write`, `cashout.process/cashout:review`, `merchant:write` etc. Server re-checks every action and maker≠checker.
- Redaction: attempt/provider/customer fields honor `redactedFields` (amounts, provider/network/gateway references, ledger entry, masked customer fields); restricted fields render `Restricted`, never raw values. Webhook headers/body are rendered from server-redacted data only and collapsed by default.
- Maker-checker: application lifecycle/policy, wallet freeze/unfreeze, cash-out decision checklist, adjustment creation/reversal, dispute evidence submission keep their checklists/safeguards and approval request feedback. No new bypass was added.
- Sandbox isolation: mirror routes and API paths stay under `/sandbox`/`SandboxMirror*`; no Live data is requested from mirror pages. Wallet detail retains the mirror 404 "Open in Live" fallback.

## 7. Implementation phases

1. **P0 audit and baseline** — inspected existing portal routes/pages/tables, captured baseline screenshots, identified embedded collections and missing endpoints.
2. **P0 shared contracts** — `PgApiTable.searchable`, `PageHeader.meta`, mirror-aware `navigation.ts`, URL maps, router + authority + mirror route tables.
3. **P1 backend APIs** — application summary, payment link detail/enrichment, GL shard pagination/summary, journal wallet ref, adjustment wallet filter, edge forwarding and route policy regeneration.
4. **P1 core detail rebuilds** — Application detail (highest priority), Payment link detail, Attempt detail, Webhook detail, Wallet detail + GL account panel/standalone page, Journal entry detail.
5. **P1 missing detail pages** — Cash-out, adjustment and dispute standalone detail pages; list rows navigate to detail; legacy `?open=` redirects.
6. **P2 list refactors** — Cash-outs, adjustments and disputes lists moved to modern URL-synced `PgApiTable`; applications/links/transactions/inbound/wallets/journal rows link to new detail routes.
7. **P2 i18n & docs** — 243 new Arabic catalogue entries (`constants/i18n/details.ts`), guide context-map routes for the 8 new detail routes (including mirrors), Companion snapshot sync, this document, project-design parts and TRACKER.
8. **P3 verification & deploy** — UI/icon audits, typechecks, unit/Vitest, backend fmt/clippy/tests, Playwright mocked suite, before/after screenshots, local fast deploy with smoke verification.

## 8. Acceptance criteria and verification matrix

| Criterion | Verification |
| :--- | :--- |
| All listed detail pages render as standalone reloadable pages, with old `?open=` links redirecting | Router redirects + Playwright (`adjustment-reversal`, `approvals-subjects`, `transactions-inspect`, `wallet-details`, detail mocks) and live smoke |
| Every growing collection is server-backed with real pagination/search/sort/filters/loading/empty/error/refresh | `PgApiTable` contract; code review; live requests with `page`/`pageSize`/filters; unit tests (`wallet-details`, drawer-single-column updated) |
| No raw controls, ad-hoc alerts, inline container padding overrides, missing icons | `bun run ui:audit` 0 violations; `ui:icons:check`; `packages/ui` typecheck/tests |
| EN/AR parity for every new literal key | `tests/unit/i18n-catalogue.test.ts` passes; `details.ts` 246 keys (243 new + 3 cancel checklist labels) |
| Routes/mirrors/authorities covered | `tests/unit/guide-content.test.ts` (context map), `sandbox-provider-ui.test.ts`, `frontend-security-admin.test.ts` |
| Backend compile, lint, route policy, golden vectors | `cargo fmt`, `cargo clippy` (changed crates), `migrate lint`, `routes check` 675, `sha256sum -c MANIFEST.sha256` |
| Mocked admin Playwright suite passes | `tests` Playwright `--project=admin` (see verification log for count) |
| Before/after screenshots at required viewports/locales/themes | `/tmp/opencode/before/` and `/tmp/opencode/after/` captures (1920×1080, 1440×900, 1366×768, 1024×768, 390×844; EN/AR; light/dark; edge data) |
| Guide content regenerated and Companion synced | `bun run content:guide`, `companion-app` `content:sync`, test checks |
| Local fast deploy contains the new routes and APIs | `./deploy/deploy.sh deploy/deploy.local.env --fast --yes` + live API/page checks |

## 9. Verification log (2026-12-28)

- Backend: `cargo fmt --all --check`; `cargo clippy -p core-rs -p admin-edge --all-targets -- -D warnings`; `cargo test -p admin-edge` (159 pass); `cargo test -p core-rs --lib admin_commerce::tests` (4 pass, 18 admin commerce routes) and `admin_ledger::tests` (2 pass); `core-rs migrate lint` (89 migrations, 0 failing); `core-rs routes check` (675 routes); `sha256sum -c tests/golden-vectors/MANIFEST.sha256`.
- Unexpected defects found and fixed during live verification:
  - `GET /internal/admin/applications/:id/summary` read the trailing `summary` segment as the id (400) and then bound `uuid[]` to a `uuid` parameter (500). Added `path_id_before_suffix` and bound the parsed application UUID.
  - `GlAccountPanel` subscribed an immediate watcher before initialising `slotReset`; the shard table stayed on Loading and the shard width showed the legacy `gl_accounts.shard_count` instead of the account-wide shard count. Reordered setup, removed the snapshot write inside the shard fetcher (which caused a refetch loop), and used the account-wide shard count for display/scale/not-routed state.
  - Applying the same page title count to the GL account detail made its metrics clip at 1440 px; removed the duplicated checkpoint tile (the value is in Balance and integrity) and changed the breadcrumb to Ledger Audit & Invariant.
  - Mobile metric values clipped/overlapped at 390 px (shared `PgMetricStrip` kept two columns with 28 px money text). Added a mobile CSS rule (19 px, wrapping money and hidden overflow inside tiles) and documented it.
  - Merchant Sandbox mirror tables did not resolve `SandboxMirror*` route names to their table registry entries; `merchant-front/src/tables/DataTable.tsx` now strips the prefix, and the shell test waits for the request deterministically.
  - Attempt lifecycle gateway steps coloured `AWAITING_CUSTOMER` and `ACCEPTED` as failures; tone now distinguishes failure outcomes, success outcomes and informational steps.
  - Dispute evidence-window/blocked messages were missing Arabic entries; added to `constants/i18n/details.ts` (258 entries in the new catalogue slice: 243 initial detail-page keys + 3 link-cancel checklist labels + 3 dispute-blocked messages + 9 GL account-type labels/Evidence submitted; Admin baseline shrunk 560 → 553 keys, merchant 99 → 93, checkout 44 → 43 after stale-entry cleanup).
- Frontend: `bun run ui:audit` (0 violations, 482 sources, 302 icons); `bun run ui:icons:check` (302 icons); `cd packages/ui && bun run typecheck && bun run test` (29 files, 472 pass); `cd admin-front && bun run type-check && bun run test:unit && bun run build` (17 files, 76 unit/content tests); `cd merchant-front && bun run type-check && bun run build`; `cd tests && bun run test:unit` (66 files, 705 pass including i18n, guide context map, routes/authority, wallet details, ledger links, checklist/drawer guards); `cd tests && bun playwright test --project=admin` (137 passed, 11 live skips — final rerun recorded in TRACKER); merchant/checkout Playwright included in the final combined run: 212 passed / 11 skipped / 0 failed across admin+merchant+checkout.
- Live local stack (development, single host): three fast deployments succeeded (`fast-6a05c526-1798474098-35062`, `-1798474433-45910`, final `-1798476612-74994`, 29–61 s, 7/7 smoke each; the final deploy built admin/merchant/checkout/fake-rails portals and deployed the new admin/merchant bundles). Verified live APIs: application summary 200 (`paymentVolume 16849.6300 LYD`, `130/174`, `74.71%`, 3354 total attempts, 83 active links of 1859, 1 active token); payment link detail 200; GL account snapshot with 10 shards/page of 64 total and account-wide summary; journal detail line `glAccount.walletId`; adjustments filtered by wallet 134 total. Admin portal served the new bundle and returned 200.
- Screenshots (inspected): `/tmp/opencode/before/` (old build at 1440×900 EN light for 19 page views) and `/tmp/opencode/after/` (final build): all 19 page views at 1440×900 EN/AR × light/dark; core 10 detail pages at 1920×1080, 1440×900, 1366×768, 1024×768, 390×844 with EN light and AR dark; 390×844 EN/AR × light/dark for core 10 pages. No page errors, console errors, or horizontal overflow reported by the capture sweep. Visual inspection fixes: metric strip clipping at 390 px, GL metric clipping at 1440 px, shard-width mismatch, RTL breadcrumb and untranslated evidence banner.

## 10. Known limitations and follow-ups

- Applications, Payment Links, Transactions/Inbound Webhooks, Wallets and Journal Entries **list** pages remain on the legacy server-backed `ApiTable` contract (real server pagination/search/sort/filters/total/XLSX, but filter state is not URL-synchronized); Cash-outs, Adjustments and Disputes lists are on the modern `PgApiTable` contract. Migrating the remaining lists is a follow-up.
- Attachment evidence on disputes uses the dedicated `/disputes/:id/attachments` collection (separate server API, not embedded in the dispute detail payload) and is rendered as a list because that endpoint is not yet paginated.
- Application audit logs require `security:read`/`security:write`; the tab is hidden for roles without it, matching server enforcement.
- `ApiToken`/POS terminal configuration rows deliberately stay on the application/kind pages rather than standalone detail routes; their growing collections are server-backed tables with row actions.
- Live-stack screenshots use the seeded COMPACT dataset; visual assertions at phone width are limited to responsive layouts checked in the screenshot sweep.
- `gl_accounts.shard_count` in the seeded database is 1 while the account has 64 `gl_account_shards` rows; the UI now displays the account-wide shard count (64) so the scaler/repair surfaces agree with the actual shards. Backend `account.shardCount` still reports the legacy column value (unchanged API semantics) — a data cleanup/backfill is a follow-up.
- Some pre-existing enum/status labels and catalogue baseline gaps remain untranslated in Arabic (555 legacy baseline keys after adding 255 detail-page translations); all new detail-page labels and keys touched here are translated.
