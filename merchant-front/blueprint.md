<!-- GENERATED FILE. Edit project-design/parts/** instead. Do not hand-edit this file. -->

# merchant-front blueprint

Generated from: `merchant-ui.portal`, `merchant-ui.guide`.

## Merchant Portal

> Status: `partial` · Last verified: 2026-12-29

## 1. Purpose and scope

This part owns the merchant-facing portal in `merchant-front`: routes, authentication entry points, the 248/56 shell, onboarding, wallet/application/link/POS/payment/dispute/cash-out/statement pages, developer surfaces (tokens, webhooks, events), team scopes, reports, the Sandbox Studio and the guide surfaces.

It does not own `merchant-edge`, the external API or the guide content in detail (the latter is `01-guide-and-developer-api.md`). Checkout is `05-checkout-front/**`.

## 2. Design intent

1. **One merchant identity, many applications.** A merchant owns wallets and applications; each application maps to a wallet and controls the rails/redirect domains used by its links.
2. **KYB before live money.** A merchant can prepare onboarding and use the Sandbox while pending; live activation follows KYB approval.
3. **Wallet balances are ledger-derived.** The portal shows available, pending and negative amounts; it never edits a balance.
4. **Sensitive changes are governed.** Descriptive fields can change directly; wallet assignment, rail whitelist and redirect allowlist are sensitive proposals.
5. **Links are server-priced.** Checkout never accepts a client amount; the link record is the price authority.
6. **POS is a real-time surface.** A paired screen reflects the current payment state and is not a payment authority; the cashier can cancel a pending payment.
7. **Disputes are evidence workflows.** Evidence is uploaded before the deadline; money movement is an admin finance action.
8. **API tokens are scoped secrets.** Tokens are shown once, can be revoked, support IP CIDR allowlists and have a v1/v2 format.
9. **Help is merchant-specific.** The shell exposes the merchant guide search/help, not the admin 15-book guide.
10. **Money and spreadsheets use decimal arithmetic and the shared XLSX pipeline.**

## 3. As-built architecture

### 3.1 Public and protected routes

`merchant-front/src/router/index.ts` defines:

- Public `/` (`Landing`), `/login`, `/register`, `/verify-email`, `/forgot-password`, `/reset-password`, `/auth/google/finish` and a catch-all `NotFound`.
- A protected `/portal` parent using `layouts/default` with **54 children**.
- A visitor guard for auth pages and a landing-to-dashboard redirect for authenticated users. Scoped merchant users whose `GET /api/v1/merchant/stats/overview` answers `403 APP_SCOPE_RESTRICTED` see a clear scoped-account card with `Open Payments` and `Open Sandbox Studio` actions instead of the generic error state.
- A `routesAuthorities` check after authentication (OR semantics; empty/missing means no UI gate) and a dynamic-import retry path.

### 3.2 Public landing (`/`, `Landing`)

`merchant-front/src/pages/public/landing/**` is the visitor-facing marketing page; authenticated users are redirected to the dashboard. Sections: sticky header (anchors, AR/EN, theme, Login/Get started), hero with a payment simulator (five client-action experiences, real statuses, an illustrative balanced clearing journal), money-flow track, product bento with fee preview, stats, a lazy developer section with a schema-accurate request, security posture, onboarding steps, FAQ and final CTA.

**Performance (2026-12-14).** The landing was loading a 1.94 MB main JS chunk because `src/uiConfig.tsx` statically imported the shared XLSX pipeline (`exceljs` + `xlsx` + `file-saver`), even though the public page never exports. The exporter is now dynamically imported inside `exportXlsx`; the initial main chunk is **579 KB raw / 196 KB gzip** and the XLSX library is a lazy **1.3 MB** chunk loaded only on an export click. The portal-only confirm/details dialogs (and their field/date dependencies) moved from `App.tsx` to `layouts/default.tsx`, so the public landing/auth chunks do not download them either. The hero's three aurora blobs and every section glow used `filter: blur(26–76px)` over radial gradients that were already soft; those filters promoted large layers and held the page at ~15 FPS on a software/low-end compositor. The filters and all `backdrop-filter` declarations were replaced by the existing translucent surfaces, restoring **60 FPS** idle and scroll in the headless Chrome guard (97 frames / 1.6 s, zero frames over 50 ms). Nginx now gzips JS/CSS/JSON/SVG/wasm through the deploy plan (SSE excluded); the initial live transfer drops from ~2.5 MB uncompressed to ~345 KB gzip JS/CSS plus ~100 KB WOFF2 fonts (~463 KB total with the noise tile). The landing’s mono token uses the system monospace stack instead of four JetBrains Mono weights, and the portal-only dialogs load with the protected layout. Cold slow-4G + 4× CPU measured LCP 3.34 s (4.00 s before), with 60 FPS idle/scroll in every run. `tests/unit/landing-performance.test.ts` guards the lazy import and the absence of full-viewport blur/backdrop filters.

Rules:

- **No unverifiable claims.** No live status, uptime, fixed commission rate or currency list; demo numbers are labelled illustrative.
- **Motion** is CSS-first and disabled under `prefers-reduced-motion`; content is hidden only when JS enables motion.
- **RTL** uses logical properties and bidi isolation for LTR tokens inside Arabic.
- **Copy** lives in `src/constants/landingCatalogue.ts` (EN/AR pairs) merged by the i18n plugin; the landing test forbids collisions.
- When email delivery is not configured, `/login` and `/register` render a maintenance screen instead of their forms.

### 3.3 Shell

`merchant-front/src/layouts/default.tsx` mirrors the admin 248/56 shell:

- 56 px app bar with menu toggle, brand, breadcrumbs, guide search, help, theme menu (System/Light/Dark), AR/EN controls and account menu.
- 248 px drawer, permanent on desktop and temporary on compact screens.
- Brand lockup: 28 px mark, one-line 13.5 px wordmark with ellipsis, meta row with "Merchant Portal" and a `LIVE`/`SANDBOX` badge (the badge follows `sandboxMode`, including the mirror).
- Sections: Overview (dashboard, onboarding, both guides), Money (wallets, cash-outs, statements), Commerce (links, applications, POS, payments, disputes), Sandbox Studio, Sandbox Live Mirror and Developer (tokens, webhooks, events, reports/branding/migration/studio, credentials, team).
- Active navigation uses `meta.parentName` or the longest matching path; guide search is `Ctrl+K`; `?` opens the merchant help drawer; skip link, route progress and operator card with maker/checker dots.
- Auth pages use `layouts/auth.tsx` with the same theme menu. The POS screen is a focused full-height surface under the portal layout.
- Live and Sandbox payment links and POS QR codes share a checkout base resolved once per page load. The resolver prefers `runtime-config.js` → `checkoutBaseUrl`, then `VITE_CHECKOUT_BASE_URL`. Bases must be HTTP(S) without embedded credentials. Unconfigured loopback portals on 8085/8082 use 8083 and Vite 5102 uses 5103. Other unconfigured hosts retain same-origin routing.
- `merchant-front/index.html` loads `/runtime-config.js` before the bundle. `isSandboxEnabled()` (fail-closed) hides the Sandbox Studio/Live Mirror and refuses `/portal/sandbox/*` when the deployment has no Sandbox core; the deployed flag is `sandboxEnabled: true`. The router also validates the stored session once with an authenticated Live endpoint (`/v1/merchant/onboarding/join-request`) before a protected page mounts, so a token left over from a previous deployment redirects to Login once instead of producing a 401 storm. `api/sandbox.ts` carries the same defensive Sandbox guard.

### 3.4 Onboarding

`merchant-front/src/pages/onboarding/index.tsx` implements five steps:

1. **Business Profile** — legal/trade name, registration number, tax id, business category, address, contact phone/email, expected monthly volume, currency, website, sales-channel description.
2. **Beneficial Owners** — full name, ownership percent, national id, date of birth, nationality, PEP/controller flags; total ownership uses decimal arithmetic.
3. **Documents** — type, file, expiry; multipart upload; open revalidation requests accept a replacement file and expiry.
4. **Bank Details** — bank name, account holder, IBAN, account number, SWIFT. Saved payout identifiers return **masked** and are kept as hints, never as editable values; changing bank details requires re-entering the full IBAN.
5. **Review and Submit** — submit with acknowledgement.

On reload the page maps the server `merchantProfile` (masked payout identifiers) plus the join request, owners and KYB documents, so an in-progress application resumes. The profile `PUT` refuses sensitive legal/tax/registration edits after activation (`MERCHANT_PROFILE_REQUIRES_APPROVAL`) and while a join request is under review (`JOIN_REQUEST_UNDER_REVIEW`). **Withdraw application** returns the join request to `DRAFT` and the normal submit flow can run again. Onboarding completion is not an activation authority: the admin KYB/join-request process decides when a merchant is live. A Live application created by an already-`ACTIVE` merchant is `ACTIVE`; existing `PENDING` applications are activated when the join request is approved.

### 3.5 Wallets and statements

`Wallets` (`/portal/wallets`) lists name, currency, balance, pending, amount due/negative, status and last use; creates a wallet with application, label and currency; exposes server-side sorting (`currency`, `status`), XLSX export, `Open` / `Statements` / `Refresh balance` / `Copy wallet ID` row actions, and links to the read-only Live wallet detail page `/portal/wallets/:id` (`WalletDetail`, authority `wallets.read`, backed by existing `GET /wallets/:id` plus permission-safe `applications`/`links`/`cashouts` tabs — no Sandbox mutation controls); renders values through `PgMoneyText` with decimal math.

`Statements` (`/portal/statements`) selects a wallet and one of the last 12 months, shows opening/closing balance, gross credits, commission, net credits, adjustments, cash-outs, snapshot hash and line items, and exports through the shared XLSX pipeline. The route is gated by `statements.read`/`statements.export`.

### 3.6 Applications

`Applications` (`/portal/applications`) lists applications with status; supports creating a Live application (`POST /applications`, gated by `application:manage`); edits descriptive fields (display/name, sales-channel description, expected volume); proposes sensitive changes (assigned wallet, rail whitelist, redirect-domain allowlist); shows pending/approved status for proposals; exposes `Open` / `Create payment link` / `Edit` / `Propose` / `Copy application ID` actions, clickable wallet links, server-side sorting (`name`, `status`), XLSX export, and the Live detail page `/portal/applications/:id` (`ApplicationDetail`, authority `applications.read`) surfacing `redirectDomainAllowlist`, pending approval alerts, wallet status, linked payment links, and recent payments. The UI reflects maker-checker but does not approve changes. `POST /links` rejects `409 LINK_WALLET_MUST_MATCH_APPLICATION` when the requested wallet differs from the application wallet; links always settle to the application wallet.

### 3.7 Payment links

Live and sandbox create dialogs show the assigned wallet currency beside Amount and accept an optional `Redirect URL` (trimmed when sent, omitted when blank, validated server-side against the application's `redirectDomainAllowlist`, reset when reopening either dialog). A blank local date and time leaves the link without time expiry. The API multi-select inherits the application’s allowed rails when empty and resets on application change. See `tests/e2e/merchant/create-link.spec.ts`.

`Links` (`/portal/links`) lists amount, currency, use count (`confirmed / useCount` or `∞`), expiry, state and attempts; creates a link with title, description, amount, wallet currency, max uses (default `1`), infinite use (default `false`), optional expiry, optional redirect URL and rail selection; shows a QR code; opens the shared `LinkInspectDialog`; navigates to the Live link details page `/portal/links/:id` (`LinkDetail`, authority `links.read`); exports a localized multi-page PDF of link details and all attempts; cancels through `POST v1/merchant/links/:id/cancel`. `SandboxLinks` (`/portal/sandbox/links`) shares the same `LinkInspectDialog`, upgraded `PaymentLinkDetailView` (`/portal/sandbox/links/:id`) and multi-page PDF export. Core `GET /internal/merchant/links/:id`, `GET /internal/merchant/links/:id/attempts` and `GET /internal/sandbox/merchant/studio/links/:linkId` include application/wallet/merchant status, slot availability, per-status attempt summaries, rail names, provider identity and safe `canonicalError` codes. The amount is server-side; a single-use link locks its slot while an attempt is in progress, and checkout hides payable rails whenever no slot is free.

### 3.8 POS terminals and screens

`PosTerminals` (`/portal/pos`) lists terminals and paired screens, creates/edits a terminal (`POST`/`PATCH /pos/terminals` with name, location and `ACTIVE`/`INACTIVE` status), opens a `Terminal Details` modal backed by `GET /pos/terminals/:id`, creates/pairs a screen with a name and type, links to the application detail page, exposes `Copy terminal ID`, verified server sorting (`name`, `location`, `status`), XLSX export, and shows screen role/status/actions. The table uses the shared sticky action column and row context menu.

`PosScreen` (`/portal/pos/screen/:code`) loads the screen state, then consumes the SSE stream (fetch streaming with `Authorization` and reconnect backoff). It shows amount, status, rail, screen code, reference, last update and a live/pending badge, a **QR code and pay link** when a payment link is present, a one-second countdown that updates a single text node (so the QR is not rebuilt), and a **cashier cancel** action that cancels the customer's payment link after confirmation. It reflects attempts; it does not initiate or confirm a payment.

### 3.9 Payments and disputes

`Payments` (`/portal/payments`) is a server-driven attempt list with reference, rail, provider badge, status, amount, commission, net, customer, clickable application link, creation and confirmation times, verified server sorting (`reference`, `status`, `amount`, `createdAt`, `confirmedAt`), XLSX export, and `TableRowActions` (`Open`, `Open payment link`, `Open application`, `Copy reference`). `PaymentDetail` (`/portal/payments/:id`, authority `payments.read`) renders the merchant-safe read-only payment view backed by `GET /api/v1/merchant/payments/:id` (overview, provider identity, safe step-milestone timeline without raw payloads/headers, adjustments/refunds + `refundableAmount`, and linked disputes; no Sandbox mutation controls or Fake Rails inspector). `PaymentLinkDetailView` and `Dashboard` recent payments link directly to `/portal/payments/:id`.

`Disputes` (`/portal/disputes`, and mirror `/portal/sandbox/mirror/disputes`) lists reference, clickable payment link (`portalRouteName("PaymentDetail")`), source, state, amount, reason, evidence deadline and whether evidence was submitted, with server sorting (`disputeRef`, `status`, `amount`, `evidenceDueAt`), XLSX export, and `Open` / `Respond` / `Open payment` / `Copy reference` row actions. `DisputeDetail` (`/portal/disputes/:id` and `/portal/sandbox/mirror/disputes/:id`, authority `payments.read`) consumes existing `GET /disputes/:id` so read-only viewers can inspect dispute details and attachments while evidence upload/delete remain gated by `dispute:respond`. It does not move money.

### 3.10 Cash-outs

`Cashouts` (`/portal/cashouts`) lists state, clickable wallet link, amount, currency and lifecycle timestamps, with server sorting (`state`, `amount`, `requestedAt`), XLSX export, and `TableRowActions` (`Details` modal showing ID/adjustment ID/timestamps, `Open wallet`, `Copy cash-out ID`); requests a cash-out with wallet, amount, currency and bank details; validates the decimal amount (`^\d{1,14}(\.\d{1,4})?$`, greater than zero) and uses one idempotency key per intent plus a confirm dialog; shows processing states.

`Credentials` (`/portal/credentials`) also exposes a read-only `Details` modal backed by existing `GET /credential-sets/:id` (displaying entry keys/types and `[REDACTED]`/`[WRITE_ONLY]` markers without exposing secrets), `Copy credential ID`, server sorting (`gatewayCode`, `env`, `status`), and XLSX export. `PosTerminals`, `DeveloperTokens`, `Team`, and `Webhooks` add verified server sorting (where listed in `core-rs`), XLSX export, `Copy ID`/`Copy URL`, and plane-safe cross-links via `portalRouteName()`. Server-driven tables share `refreshKey` on `DataTable` so Create/Edit/Cancel actions refresh the active server page without duplicate initial fetches.

### 3.11 Developer tokens (v1 and v2)

Token creation requires a trimmed name of 2–120 characters and at least one selected scope. Each token is bound to one application. If the application ID is omitted, core chooses the oldest application within the issuer’s scope (breaking ties by ID) and rejects issuance if none exists. Requests that require an application ID must use the bound application.

Sandbox Overview displays a newly seeded test token once in a persistent, copyable dialog. Closing it clears the result. Repeat seeds with an active token explain why the secret is unavailable and link to `SandboxMirrorTokens` without rotating credentials.

Core includes effective `token:manage` in the merchant session’s `userInfo.authoritiesMap` for token creation, IP changes and revocation. A `MERCHANT_ADMIN` inherits it from `merchant:write`. An operator with only `merchant:write` does not. Explicit grants remain effective.

`DeveloperTokens` (`/portal/developers/tokens`) lists token name, status, version, prefix/public id, IP-whitelist state and revocation; creates a token with name, application, scopes, optional IP CIDRs and **token version**:

- **v1** — legacy `pg_live_...` bearer secret.
- **v2** (recommended) — `pg_<plane>_<publicId>_<secret>`, O(1) HMAC verification, application-isolated.

Evolution scopes add `event:read`, `webhook:manage` and `report:read` to the link/payment scopes. The one-time secret is shown once; revoke through `DELETE v1/merchant/tokens/:id`; update IP allowlists through `PUT v1/merchant/tokens/:id/ips`. Tokens authenticate the external API; the portal session is separate.

### 3.12 Webhooks and events

`Webhooks` (`/portal/developers/webhooks`) manages endpoints per application: HTTPS URL, event filter, status, a one-time `whsec_` signing secret on create/rotate, send-test, enable/disable, and the latest deliveries with a **redeliver** action. The **delivery attempts modal** shows each attempt's status, response code, error and timestamps for a delivery. Standard Webhooks headers and a five-minute replay window apply; verification uses the raw body.

`DeveloperEvents` (`/portal/developers/events`) has three tabs:

- **Events** — keyset-paginated event feed with an event-type filter and "load more".
- **Schemas** — published event schemas per event type with version, required fields and properties.
- **OpenAPI** — the OpenAPI 3.1 document viewer and download from the public edge routes.

The page reads only the merchant's application-scoped events.

### 3.13 Merchant credentials

`Credentials` (`/portal/credentials`) lists merchant-owned gateway credential sets; creates/edits name, gateway, environment, settlement target, username, write-only secret and secret reference; shows whether a secret exists. Requires `credentials.manage`. This supports `MERCHANT_DIRECT`, where the merchant's own gateway credentials are used and the platform records commission receivable rather than holding principal cash.

### 3.14 Team and application scopes

`Team` (`/portal/team`) lists merchant users, roles, status and authority posture; invites with full name, email, optional phone, role and temporary password; edits profile/status and scopes/authorities; sends changes through `POST/PATCH v1/merchant/users`. The editor carries **`appScopeIds`**: leaving it empty means all applications, selecting one or more restricts the member to those applications. Older rows without the field are preserved rather than treated as "all" after an edit. Requires `users.manage`.

### 3.15 Reports

`/portal/reports` runs platform templates plus the merchant's own published reports; `/portal/reports/studio` authors merchant reports; `/portal/reports/chrome` owns merchant branding; the two migration pages handle incompatible specs/chrome. Report bundle assets and downloads use HMAC-signed, plane-aware URLs. Authority: `reports.run`, `reports.studio`. See `02-reports.md`.

### 3.16 Sandbox Studio and Live Mirror

**Sandbox Studio** adds `/portal/sandbox/{overview,wallets,wallets/:id,applications,applications/:id,links,links/:id,payments,payments/:id,accounts,tokens}`. Pages call the sandbox namespace only, are wrapped in the shared `PgExecutionPlaneBanner`, use the table/filters/drawers/summary cards, show provider badges and source/environment filters on overview/lists and payment/link detail, display both emulated and official-sandbox provider inventory with a synthetic-history caveat, and expose the demo/history seeder, wallet balance/cash-out/freeze, application/link detail, payment timeline and adjustment/refund/dispute actions, Fake Rails account/movement/hold controls (accounts summary now loaded from one server endpoint), settlement import and `pg_test_` token/key/webhook actions. Provider identity is returned per rail/account/transaction by core and never inferred from names or URLs.

**Sandbox Live Mirror** reuses the Live pages under `/portal/sandbox/mirror/*` (cash-outs, disputes, POS, credentials, team, webhooks, tokens, developer events, statements, reports and their subpages). The API interceptor rewrites Live paths to `/sandbox/mirror/*`; the router aliases Live navigation; "Exit sandbox" removes `?live=1`. The environment badge follows `sandboxMode` (`SANDBOX` inside the Studio and mirror, `LIVE` elsewhere), and `isSandboxPath()` accepts both `/sandbox` and `/portal/sandbox`. `merchant-edge` resolves mirror token creation, bulk users, attachments, POS and signed report-asset downloads through the normal route table (schemas/authorities/limits) and forwards explicitly to the Sandbox core, so sandbox/user scoping and `pg_test_` token rules match Live APIs.

### 3.17 Authentication

Registration asks for full name, email and password only (no phone) or Google; a six-digit email code is verified on `/verify-email`. Login shows the `deliveryChannels` copy, supports resend, and links to forgot/reset password. Google uses the server authorization-code + PKCE flow: the button receives `authorizationUrl`, the edge callback redirects to `/auth/google/finish?ticket=...`, and the page exchanges the one-time ticket. All pages are EN/AR and use the auth layout primitives. Logout calls the merchant-edge logout route (server-side revoke, cookie cleared) and clears local state; cookie mode uses the `cookie-session` sentinel and `x-pg-csrf`.

## 4. Contracts and invariants

1. **The merchant SPA talks only to `merchant-edge` under `/api`.** It holds no database or core credential.
2. **The external API uses `pg_` bearer tokens, not the portal session.**
3. **Sensitive application changes are maker-checker proposals.** The current configuration stays active until approved.
4. **Wallet balances are ledger-derived.** The portal does not write balances.
5. **Payment-link amounts are server-authoritative.** Checkout never supplies them.
6. **POS screens are display surfaces.** They reflect attempts and can request a cancel; they do not create money movement.
7. **Evidence uploads are raw-body multipart and deadline-bound.**
8. **Credential and token secrets are write-only after save.**
9. **Money and exports use decimal arithmetic and the shared XLSX pipeline.**
10. **The UI authority check is advisory.** `core-rs` remains authoritative.
11. **English and Arabic catalogues stay in sync.**

## 5. Surface

| Surface | Location |
| :--- | :--- |
| Router | `merchant-front/src/router/index.ts` |
| Navigation/gates | `merchant-front/src/layouts/sections.tsx` |
| Shell / auth | `merchant-front/src/layouts/{default,auth}.tsx` |
| Pages | `merchant-front/src/pages/**` |
| API map | `merchant-front/src/constants/urlsMap/index.ts` |
| Guide content/components | `merchant-front/src/content/guide/**`, `components/guide/**` |
| Environment | `VITE_API_URL`, `VITE_CHECKOUT_BASE_URL`, `VITE_IDENTITY_HOSTS`, `VITE_SEND_NOT_FOUND_TRANSLATIONS`, `VITE_MY_TAILSCALE` |

The portal uses no admin checklist/help-panel flags; its shell always exposes guide search and help.

## 6. Operational usage

- **Start a merchant:** register/login, complete onboarding, wait for KYB approval, then create a wallet/application/link or POS screen.
- **Debug a missing page:** check `routesAuthorities` for the route name, then confirm the backend authority. A hidden nav item does not prove the route is gated.
- **Debug a link:** use the attempts inspector; confirm state, slot behavior and wallet match before creating a replacement.
- **Debug a POS screen:** check the screen code, the streaming connection, pairing and the current payment link.
- **Debug a dispute:** confirm the evidence deadline and that the file was attached and is AV-clean.
- **Debug API integration:** use the developer guide generator, then verify the token version, scopes, IP allowlist and webhook signature.
- **Debug reports:** check `merchant_reports.policy` (`enabled`, `assetsEnabled`), the merchant Studio suspension and the signed asset URL expiry.

## 7. Status and deviations

Implemented: 49 protected routes, public landing/login/register/verify/forgot/reset/Google finish, 248/56 shell, five-step onboarding with masked payout identifiers and withdraw, wallets/statements/applications/links/POS/payments/disputes/cash-outs, v1+v2 tokens, webhooks + delivery attempts, event feed/schemas/OpenAPI, merchant reports + signed assets, credentials, team with `appScopeIds`, Sandbox Studio and Live Mirror, merchant guide surfaces, shared XLSX statements and no-store portal responses. The portal loads `runtime-config.js` before the bundle; `sandboxEnabled` gates the Sandbox Studio and the session bootstrap validates a stored token before the first protected render.

Fixed residuals: `Statements` is route-gated; live applications activate; links must use the application wallet; onboarding reloads its server state; sandbox routing is detected under `/portal/sandbox`.

Partial: onboarding progress is client-assisted; guide/developer routes are intentionally open; the portal shows maker/checker posture without a full diff for every object; POS reliability depends on the edge stream; Google sign-in depends on server configuration (maintenance screen when email/Google is not configured).

## 8. Verification and tests

- `tests/e2e/merchant/shell.spec.ts` covers the shell, drawer, navigation, locale re-translation, overflow, mobile, the one-line wordmark and the sandbox badge/API rewrite; the route-mirror assertions pin that sandboxed lists call only `/api/v1/merchant/sandbox/...`.
- `tests/e2e/merchant/{auth,a11y,table-row-context-menu,landing}.spec.ts` cover auth, accessibility, tables and the landing page (headings/CTA/RTL/motion/fee preview).
- `tests/e2e/exhaustive/exhaustive-merchant-surface.spec.ts` enumerates the portal matrix.
- `merchant-front/src/content/__tests__/{content-completeness,landing-content}.test.ts` cover the guide chapters, landing catalogue, fee formulas, balanced demo journal, snippet fields and route names.
- `tests/unit/frontend-security-merchant.test.ts`, `tests/unit/system-finalization.test.ts`, `tests/unit/sandbox-provider-ui.test.ts` and `tests/unit/ci-content-playwright-gates.test.ts` pin security, evolution and provider-identity/portal factory contracts.

The Playwright suites run against `bun run preview` with mocked APIs; the content tests are Bun tests. The 2026-12-17 audit closure verified `merchant-front` type-check, 23 content tests and build; root Vitest 62 files / 680 tests; mocked Playwright admin/merchant/checkout 176 pass / 11 live skips and fake-rails exhaustive 28 pass.

## 9. Source references

### Design

- `design/06-ui/merchant_landing_page_redesign.md` — landing design.
- `design/06-ui/portal_ui_implementation_plan.md` — shared shell/primitives rollout.
- `design/15-system-finalization/00_full_system_finalization_plan.md` — F1–F5 completion (onboarding, POS, tokens, events, reports).

### Code

- `merchant-front/src/{router,layouts,pages,components,state,utils,constants}/**`
- `backend-rs/bins/merchant-edge/src/**`, `backend-rs/bins/core-rs/src/routes/merchant/**`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-12-08 — `index.html` now loads `runtime-config.js`; `isSandboxEnabled()` gates the Sandbox Studio/mirror and direct `/portal/sandbox/*` routes (fail-closed), and the router validates a stored session against an authenticated Live endpoint before a protected page mounts.
- 2026-12-17 — Provider-aware Sandbox Studio badges/filters/server-summary and merchant guide/developer API content; runtime-config provider/test-mode fields consumed; Fake Rails tester portal rebuilt in its own workspace.
- 2026-12-17 (audit closure) — Provider identity on sandbox payment/link/overview DTOs and filters; mirror token/bulk/attachment/POS/signed-download requests resolved through normal merchant-edge guards on the Sandbox plane; server-side Fake Rails accounts summary; portal factory shared with `@pg/ui` (`dc`); Fake Rails portal 22 unit tests, mocked Playwright 28 pass and local live-backend smoke; merchant guide/portal content regenerated.
- 2026-12-02 — Current: 49 protected routes, v2 tokens, webhooks/events/OpenAPI, delivery attempts, POS QR/countdown/cancel, `appScopeIds`, signed report assets, onboarding reload/masked payout, statements gate fixed.
- 2026-11-27 — `@pg/ui` migration and sandbox routing fix.
- 2026-11-13 — Sandbox Studio and mirror.
- 2026-11-03 — Initial canonical merchant portal part.

## Campaign v2 (2026-12-08)

- The statement CSV export uses typed `try_get` decoding and the standard `500 DATABASE_ERROR`
  envelope instead of panicking on a decode/type failure; valid CSV bytes are unchanged.

## 2026-12-28 — Sandbox mirror table registry fallback

`merchant-front/src/tables/DataTable.tsx` resolves `SandboxMirror*` route names to the underlying Live `tableRegistry` entry (stripping the `SandboxMirror` prefix) when no explicit `server` config is passed. Without it the Sandbox mirror Cash-Outs page rendered an empty client table and never called the Sandbox API path. The shell regression now polls for the sandbox API request instead of racing the first paint.

## 2026-12-29 — Merchant payment posting-status indicator

- `merchant-front/src/pages/payments/[id].tsx` renders a merchant-safe `postingStatus` warning when a payment is flagged `RECONCILIATION_PENDING` (no internal GL IDs or orphan account details exposed; EN/AR synced in `constants/i18nCatalogue.ts`).

## Merchant Guide and Developer API

> Status: `partial` · Last verified: 2026-12-17

## 1. Purpose and scope

This part owns the merchant-facing guide and developer reference in `merchant-front`:

- Operations guide content (M-01 to M-10).
- Developer API content (D-01 to D-05).
- The guide page, role filtering, chapter search, first-5 checklist, fee/net calculator, code generator and webhook checks.
- The dedicated developer guide page and its code templates.

It does not own the external API implementation or the portal data pages, and it does not reuse the admin guide-v2 content model.

## 2. Design intent

1. **Ten operations chapters cover the merchant lifecycle** (onboarding, wallets/applications, links, fees, POS, statuses, statements/cash-outs, disputes/refunds, merchant-owned credentials, team/roles).
2. **Five developer chapters cover integration** (how the API works, auth and IP allowlists, precision/redirect rules, endpoint reference, production templates).
3. **Role-aware reading.** Chapters are tagged `MERCHANT_ADMIN`, `MERCHANT_STAFF`, `MERCHANT_CASHIER`, `DEVELOPER` or `ALL`; the page filters by role.
4. **First-5 checklist.** A new merchant is guided through KYB, first wallet, first application, first link, and POS or API token.
5. **Interactive tooling.** The fee calculator explains fee bearers with decimal arithmetic; the code generator produces runnable TypeScript, PHP, Python and cURL snippets; the webhook section explains signature and replay safety.
6. **Deep links.** `?chapter=` and `?search=` open a chapter or filtered view from the shell search.
7. **The guide is content, not a live data console.** Live troubleshooting uses the portal, POS screen and API.

## 3. As-built architecture

### 3.1 Content modules

| Module | Contents |
| :--- | :--- |
| `merchant-front/src/content/guide/types.ts` | `MerchantGuideChapter`, roles, code languages and chapter shape. |
| `merchantOperationsGuide.ts` | M-01 to M-10. |
| `merchantDeveloperApiGuide.ts` | D-01 to D-05, including code templates. |

Chapters have an id, number, role, English/Arabic title and body, tags and optional code templates.

### 3.2 Operations chapters (10)

| Id | Role | Title | Core content |
| :--- | :--- | :--- | :--- |
| M-01 | `MERCHANT_ADMIN` | Getting Started — KYB Onboarding & Activating Live Payments | Five-step onboarding, masked IBAN re-entry, withdraw/resubmit, revalidation, activation; Sandbox Studio practise during review including emulated vs official-sandbox providers. |
| M-02 | `MERCHANT_ADMIN` | Wallets & Applications — How Your Store Is Organized | Wallet/ledger relationship, application-to-wallet assignment, descriptive vs sensitive edits. |
| M-03 | `ALL` | Creating Single-Use & Multi-Use Payment Links (`/links`) | Slot lock, max uses, expiry, redirect allowlist, QR, cancellation. |
| M-04 | `MERCHANT_ADMIN` | Commissions & Fee Bearers (`MERCHANT_ABSORBS`, `PAYER_SURCHARGE`, `SPLIT`) | Customer total, commission, net credit and split examples. |
| M-05 | `MERCHANT_CASHIER` | In-Store POS Terminals & Realtime Screens (`/pos`) | Terminal creation, screen pairing, QR/countdown, cashier cancel, reconnect. |
| M-06 | `ALL` | Payment Statuses — When Is It Safe to Hand Over the Goods? | `SUCCEEDED`, `AWAITING_CUSTOMER`, `VERIFYING`/`UNKNOWN`, `FAILED`/`EXPIRED`/`CANCELLED`. |
| M-07 | `MERCHANT_ADMIN` | Wallet Balance, Monthly Statements & Cash-Outs (`/wallets`, `/statements`, `/cashouts`) | Balances, hash-sealed statement, cash-out stages. |
| M-08 | `MERCHANT_STAFF` | Customer Disputes & Refunds (`/disputes`, `/payments`) | Evidence deadlines, reserve, won/lost outcomes, negative-balance ceiling. |
| M-09 | `DEVELOPER` | Using Your Own Gateway Credentials (`MERCHANT_DIRECT`, `/credentials`) | Credential sets, settlement target, commission receivable. |
| M-10 | `MERCHANT_ADMIN` | Team, Roles, Application Scopes & Security (`/team`) | Invitations, roles, `appScopeIds`, least privilege. |

### 3.3 Developer chapters (5)

| Id | Title | Core content |
| :--- | :--- | :--- |
| D-01 | How the API Works From Zero | Request/response model, server-side amount authority, link lifecycle, idempotency, Sandbox `pg_test_`/`sbx_` usage and runtime-config capability flags. |
| D-02 | Authentication (`pg_` Bearer Tokens, v1/v2) & IP CIDR Allowlists | Token creation, public id vs secret, scopes, application binding, rotation, revocation, IP allowlists. |
| D-03 | Money Precision & Redirect Allowlists | Decimal strings, no floating point, redirect allowlist, no trust in browser return. |
| D-04 | Complete Endpoint Reference (`/api/v1/external/*`) | Links, payments, refunds, events, schemas, OpenAPI, webhooks, reports; errors and status codes. |
| D-05 | Production Code Templates & Interactive Generator | TypeScript/Node/Bun, PHP/Laravel, Python/httpx, cURL; events, webhooks and OpenAPI examples. |

**Token facts taught (D-02):** a v2 token is `pg_live_<publicId>_<secret>` (Live) or `pg_test_<publicId>_<secret>` (Sandbox). The server stores the 16-character public id plus `HMAC-SHA256(pepper, secret)`; a v1 token is `pg_live_<43 base64url characters>` stored as SHA-256. Scopes are `link:write`, `link:read`, `payment:read`, `payment:write`, `event:read`, `webhook:manage`, `report:read`; a v2-only scope forces v2. Every token belongs to one application and is also checked against the issuer's application scope. An IP allowlist refusal is `403 ACCESS_TOKEN_IP_NOT_ALLOWED`.

**External endpoints taught (D-04):** `POST /links`, `GET /links/:key`, `POST /links/:key/cancel`, `GET /payments/:reference`, `POST /payments/:reference/refund`, `GET /events`, `GET /events/schema`, `GET /openapi.json`, the webhook endpoint/delivery routes and the report catalog/execute/signed-asset routes. The chapter notes that the current OpenAPI document also lists two list operations that are not mounted.

### 3.4 Operations guide page

`merchant-front/src/pages/guide/index.tsx` renders:

- `PageHeader` with title and subtitle.
- A first-5 checklist card (KYB, first wallet, first application, first link, POS or API token), a completion bar, chapter search, role filter tabs (All, Business Owner, Manager/Accountant, In-Store Cashier, Developer (API)), responsive chapter cards and a chapter modal with Markdown and code templates.
- The fee/net settlement calculator and the developer API code generator.
- The webhook sample and verification checks.

**First-5 checklist behaviour:** persisted in `localStorage["merchant-guide-checklist"]`; on mount the page loads onboarding, wallets, applications, links, POS terminals and tokens and auto-detects completed steps from successful responses and onboarding status (`APPROVED`, `ACTIVE` or `COMPLETED`); the user may toggle a step manually; storage failures fall back to memory. It never grants activation.

**Deep links:** `?search=<term>` prefills search (`?search=1` is empty); `?chapter=<id>` opens the chapter; the shell guide search routes here with `?chapter=`.

### 3.5 Fee and net calculator

`components/guide/MerchantFeeCalculator.tsx` uses decimal arithmetic and supports amount, rail, commission percent, gateway fee percent and platform share for split mode. Fee bearers:

- Commission = amount × commission%.
- `MERCHANT_ABSORBS`: customer total = amount; net = amount − commission.
- `PAYER_SURCHARGE`: customer total = amount + commission; net = amount; payer share = commission.
- `SPLIT`: payer share = commission × platform share%; customer total = amount + payer share; net = amount − (commission − payer share).

The gateway fee is estimated on the customer total and shown for transparency; the actual wallet credit follows the server commission/ledger logic. The calculator is local and does not call the commission engine.

### 3.6 Developer API code generator

Inputs: application id, bearer token, payment reference, amount and fee bearer (from the calculator). Language tabs: TypeScript/Node/Bun, PHP/Laravel, Python/httpx, cURL. Generated calls:

- `POST /api/v1/external/links` with `title`, decimal amount, `currency: "LYD"`, `feeBearer`, `maxUses`. The strict edge schema rejects `infiniteUse`, `useCount` and other legacy fields; `applicationId` may be supplied, and a `walletId` must equal the application wallet. The `201` body is `key`, `amount`, `currency`, `feeBearer`, `state`, `visibleRails`, `excludedRails`; the checkout page is `/pay/<key>`.
- `GET /api/v1/external/links/:key` for state and `confirmedCount`.
- `GET /api/v1/external/payments/:reference` for the attempt.
- The event feed and webhook examples: `GET /api/v1/external/events?limit=50`, `GET /events/schema`, `GET /openapi.json`, webhook create/redeliver, plus a receiver snippet per language that verifies Standard Webhooks headers (`webhook-id`, `webhook-timestamp`, `webhook-signature`) with HMAC-SHA256 over `id.timestamp.raw body`, a five-minute replay window and a constant-time compare accepting either of two rotation signatures.

The generated token is a placeholder shown in the browser; a real token must be created in `/portal/developers/tokens`, scoped, stored server-side and never committed.

### 3.7 Webhook checks

1. Reject any webhook without the three Standard Webhooks headers.
2. Recompute HMAC-SHA256 over `webhook-id.webhook-timestamp.raw body` with the base64 part after `whsec_`; compare in constant time and accept either signature during rotation.
3. Reject a timestamp more than five minutes away.
4. Compare amount and currency with the payment you created; fetch the payment when in doubt (ordering is not guaranteed).
5. Deduplicate by `webhook-id`: a failed delivery is retried (8 attempts over about 27 hours; an endpoint failing for five days is disabled).
6. Return `2xx` within 10 seconds and move slow work to a queue; `4xx` other than 408/429 stops retries.

The guide also demonstrates the raw-body concern: a parsed/re-serialized JSON body can change bytes and break verification. The merchant portal's Webhooks page shows delivery attempts and a redeliver action for support.

### 3.8 Dedicated developer guide page

`merchant-front/src/pages/guide/developers/index.tsx` renders a PageHeader, a pill list of the five D chapters, the selected chapter title/id/Markdown body, a language selector and code templates; `?chapter=<id>` deep links. It uses the same D-01..D-05 content as the operations guide's developer cards.

### 3.9 Shell search and contextual help

- `Ctrl+K` opens `GlobalGuideSearchModal`, which searches M/D chapters and routes to the right guide route with `?chapter=`.
- `?` opens the merchant contextual-help drawer with the route's M/D mapping.
- The drawer and full guide use the same content modules; the drawer is a narrower route-specific view.

## 4. Contracts and invariants

1. **Content is 10 operations + 5 developer chapters.** Do not split or merge without updating the content test and role mapping.
2. **Roles filter, not authorize.** The portal route authorities and backend decide access.
3. **Money calculations use decimal arithmetic.** No floating point in the calculator or examples.
4. **The calculator is illustrative.** It does not replace server commission or ledger posting.
5. **The code generator is illustrative.** It must not embed a real secret in source control.
6. **The external API amount is a decimal string.**
7. **Redirect URLs are allowlisted.** The example teaches the rule the server enforces.
8. **Webhook verification uses the raw body.**
9. **First-5 checklist state is local** and is not a server permission.
10. **Admin guide v2 is separate.** Merchant content remains the 10+5 baseline.

## 5. Surface

| Surface | Location |
| :--- | :--- |
| Operations content | `merchant-front/src/content/guide/merchantOperationsGuide.ts` |
| Developer content | `merchant-front/src/content/guide/merchantDeveloperApiGuide.ts` |
| Content types | `merchant-front/src/content/guide/types.ts` |
| Operations guide page | `merchant-front/src/pages/guide/index.tsx` |
| Developer guide page | `merchant-front/src/pages/guide/developers/index.tsx` |
| Fee calculator | `merchant-front/src/components/guide/MerchantFeeCalculator.tsx` |
| Code block renderer | `merchant-front/src/components/guide/GuideCodeBlock.tsx` |
| Shell search/help | `merchant-front/src/layouts/default.tsx`, `components/guide/**` |
| External API routes | `backend-rs/bins/merchant-edge/src/routes.rs` |
| Token format/verification | `backend-rs/crates/pg-domain-auth/src/api_token.rs` |
| Local storage | `merchant-guide-checklist` |

## 6. Operational usage

- **Onboarding a merchant:** point them at M-01; use the first-5 checklist as a training aid, then verify portal state.
- **Debugging an API integration:** open D-02, confirm the token version, application binding and CIDR allowlist, then D-04 and the generator for the exact request.
- **Explaining a payout amount:** use the calculator with the real configuration; do not treat the gateway-fee estimate as the ledger posting.
- **Explaining a dispute:** use M-08 and the disputes page; evidence is deadline-bound and money movement stays an admin action.
- **Adding content:** extend the typed modules and keep the role/tag/template shape; update the content test when counts change.
- **Deep-linking:** `/portal/guide?chapter=M-06` or `/portal/guide/developers?chapter=D-04`.

## 7. Status and deviations

Implemented: 10 operations + 5 developer chapters with role tags and bilingual bodies, first-5 checklist, role-filtered search/reader, decimal fee calculator with three fee bearers, four-language generator, v1/v2 token guidance, event/webhook/OpenAPI examples, five webhook checks, dedicated developer page, shell search/help.

Partial: Arabic coverage is chapter-dependent; the calculator's gateway fee is an estimate; the generator does not validate token/scopes/CIDR; the first-5 checklist can disagree with a stale list call; the OpenAPI document includes unmounted list operations.

Known risks: the token field is a plaintext browser input; the fee estimate is not ledger truth; the checklist is manually toggleable; keep the merchant 10+5 baseline distinct from the admin guide.

## 8. Verification and tests

- `merchant-front/src/content/__tests__/content-completeness.test.ts` asserts the chapter counts, id order, minimum body lengths, required phrases (`MERCHANT_ABSORBS`, `PAYER_SURCHARGE`, `SPLIT`, `negative_balance_ceiling`, `evidence_due_at`, `MERCHANT_DIRECT`, `pg_live_`, `maxUses`, `ACCESS_TOKEN_IP_NOT_ALLOWED`, `point of no return`) and the four D-05 templates.
- `tests/e2e/exhaustive/exhaustive-merchant-surface.spec.ts` includes `/portal/guide` in the surface matrix.
- `tests/e2e/merchant/shell.spec.ts` checks shell search/help entry points.

The content test is a Bun test; Playwright needs the live stack.

## 9. Source references

### Design

- `design/07-guides-and-academy/complete_zero_to_hero_guides_and_academy_specification.md` — merchant content baseline.
- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` — merchant guide architecture.
- `design/15-system-finalization/00_full_system_finalization_plan.md` — F5 merchant guide updates (M-01/M-03/M-05/M-07/M-10/D-02/D-04/D-05).

### Code

- `merchant-front/src/content/guide/**`, `pages/guide/**`, `components/guide/**`
- `merchant-front/src/layouts/default.tsx`
- `backend-rs/bins/merchant-edge/src/routes.rs`, `backend-rs/crates/pg-domain-auth/src/api_token.rs`

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/test-inventory.md`

## 10. Change history

- 2026-12-02 — v2 tokens, events/schemas/OpenAPI, webhook delivery attempts, updated M-01/M-03/M-05/M-07/M-10 and D-02/D-04/D-05.
- 2026-11-04 — Landing redesign and developer content corrections.
- 2026-11-03 — Initial canonical merchant guide/developer API part.


- 2026-12-17: Merchant operations guide (M-01/M-03/M-05/M-07/M-10 etc.) and developer API guide (D-01/D-02/D-04/D-05 etc.) updated for provider identity, Sandbox provider sources, provider point-of-view docs/contracts, runtime-config flags, synthetic/backup notes and webhook environment rules; content tests updated.
- 2026-12-17 (audit closure): Merchant guide/developer API content rechecked against the final implementation (20-family Sandbox seed, Fake Rails PostgreSQL store, per-plane vault/backup schema 52, strict semantic sync, provider contracts/docs and `BLOCKED_EXTERNAL` external certification); portal webhook/event/token/signed-download and mirror guidance updated; merchant-front 23 content tests pass; provider docs remain English (OD-11) with Arabic portal chrome.
