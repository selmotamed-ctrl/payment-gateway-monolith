---
id: merchant-ui.guide
title: Merchant Guide and Developer API
status: partial
confidence: high
last_verified: 2026-12-17
verified_against: fake-rails-sandbox-audit-closure-2026-12-17
code:
  - merchant-front/src/content/guide/merchantOperationsGuide.ts
  - merchant-front/src/content/guide/merchantDeveloperApiGuide.ts
  - merchant-front/src/content/guide/types.ts
  - merchant-front/src/pages/guide/index.tsx
  - merchant-front/src/pages/guide/developers/index.tsx
  - merchant-front/src/components/guide/**
  - backend-rs/bins/merchant-edge/src/routes.rs
  - backend-rs/crates/pg-domain-auth/src/api_token.rs
design_sources:
  - design/07-guides-and-academy/complete_zero_to_hero_guides_and_academy_specification.md
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md
  - design/15-system-finalization/00_full_system_finalization_plan.md
tests:
  - merchant-front/src/content/__tests__/content-completeness.test.ts
  - tests/e2e/exhaustive/exhaustive-merchant-surface.spec.ts
  - tests/e2e/merchant/shell.spec.ts
gaps:
  - The Merchant Guide and Developer API chapters are canonical static source regenerated into the portal bundle; provider contract references describe the `docs/providers`/`provider-contracts` schema but do not execute every provider endpoint live.
  - "`redirectDomainAllowlist` is enforced at link creation/checkout redirect, not by the guide's client-side examples."
  - The merchant guide ships 10 operations chapters and 5 developer chapters; it is not the admin guide-v2 model.
  - The first-5 checklist is stored in localStorage and auto-detected from list endpoints; completion is a convenience signal.
  - The fee calculator is a client-side estimate; it does not call the commission engine.
  - The code generator displays a sample bearer token in the browser; use a real scoped token and never share it.
---

# Merchant Guide and Developer API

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
