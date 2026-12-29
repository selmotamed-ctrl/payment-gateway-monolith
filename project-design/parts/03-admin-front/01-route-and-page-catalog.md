---
id: admin-ui.routes
title: Admin Route and Page Catalog
status: implemented
confidence: high
last_verified: 2026-12-29
verified_against: financial-integrity-remediation-2026-12-29
code:
  - admin-front/src/router/index.ts
  - admin-front/src/layouts/sections.tsx
  - admin-front/src/utils/routeAuthorities.ts
  - admin-front/src/pages/**
  - admin-front/src/pages/sandbox/**
  - admin-front/src/state/providerPolicy/index.ts
  - admin-front/src/utils/providerIdentity.ts
  - admin-front/src/pages/gateways/ai-import/index.tsx
  - admin-front/src/pages/gateways/wizard/[id].tsx
  - admin-front/src/components/gateway-wizard/**
  - admin-front/src/pages/sandbox/**
  - admin-front/src/router/index.ts
  - admin-front/src/pages/settings/platform/**
  - admin-front/src/pages/approvals/**
  - admin-front/src/pages/roles/**
  - admin-front/src/pages/users/**
  - admin-front/src/components/users/**
  - admin-front/src/api/roles.ts
  - admin-front/src/constants/i18n/roles.ts
  - admin-front/src/constants/urlsMap/index.ts
  - admin-front/src/pages/system/**
  - merchant-front/src/router/index.ts
  - merchant-front/src/layouts/sections.tsx
  - merchant-front/src/pages/**
  - checkout-front/src/router/index.ts
  - checkout-front/src/pages/**
design_sources:
  - design/06-ui/admin-payment-investigations.md
  - design/06-ui/portal_ui_implementation_plan.md
  - design/07-guides-and-academy/guide_system_design_and_content.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
  - design/06-ui/role_and_authority_management_redesign_plan.md
tests:
  - tests/unit/platform-earnings.test.ts
  - tests/e2e/admin/transactions-inspect.spec.ts
  - tests/unit/wallet-details.test.ts
  - tests/e2e/admin/sandbox-merchants.spec.ts
  - tests/unit/guide-content.test.ts
  - tests/unit/guide-screen-resolution.test.ts
  - tests/unit/frontend-security-admin.test.ts
  - tests/unit/commerce-actions.test.ts
  - tests/unit/ui-authorities.test.ts
  - tests/e2e/admin/shell.spec.ts
  - tests/e2e/admin/wallet-details.spec.ts
  - tests/e2e/admin/detail-pages.spec.ts
  - tests/e2e/admin/application-tokens.spec.ts
  - tests/e2e/admin/platform-settings.spec.ts
  - tests/e2e/admin/table-row-context-menu.spec.ts
  - tests/e2e/admin/application-tokens.spec.ts
  - tests/e2e/admin/platform-settings.spec.ts
  - tests/e2e/exhaustive/exhaustive-admin-surface.spec.ts
  - tests/e2e/exhaustive/exhaustive-merchant-surface.spec.ts
  - tests/e2e/exhaustive/exhaustive-checkout-surface.spec.ts
gaps:
  - The admin route table is advisory and must stay aligned with the core authority names; a mismatch hides a page the server would allow (or shows one it denies). The router and sections now support `allAuthorities` requirements (used for restricted Sandbox/credential operations) in addition to OR semantics.
  - The Sandbox Live Mirror page routes are reachable by signed-in staff because the sandbox data is isolated; its API calls reuse normal Live route guards, schemas and authority checks on the Sandbox core, so a caller still needs the corresponding Live authority. The mirror navigation hides entries the user cannot open.
  - Merchant route guards are advisory; `merchant-edge`/`core-rs` remain authoritative.
  - Gateway create/wizard/importer require explicit immutable provider classification filtered by plane, use real credential verification and lossless per-environment auth/flow/step saves; `GET /internal/admin/provider-policy` is reflected read-only in the admin state. Official-provider live browser journeys remain BLOCKED_EXTERNAL.
  - Sandbox Studio uses `/portal/sandbox`/`/sandbox`-aware links and the server-gated inspector; copy updated for retained journal/GL history on Sandbox reset. No live multi-host/browser journey recorded.
---

# Admin Route and Page Catalog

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
