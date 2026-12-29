---
id: core.api
title: Core API Surface
status: implemented
confidence: high
last_verified: 2026-12-29
verified_against: financial-integrity-remediation-2026-12-29
code:
  - backend-rs/bins/core-rs/src/routes/**
  - backend-rs/bins/core-rs/routes-policy.json
  - backend-rs/crates/pg-http/src/**
  - backend-rs/crates/pg-domain-auth/src/**
  - backend-rs/crates/pg-domain-gov/src/**
  - backend-rs/crates/pg-gov-exec/src/**
  - backend-rs/crates/pg-mtls/src/lib.rs
  - backend-rs/crates/pg-db/src/list_query.rs
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/bins/core-rs/src/routes/admin_writes/catalog.rs
  - backend-rs/bins/core-rs/src/routes/admin_gateways/gateways.rs
  - backend-rs/bins/core-rs/src/routes/admin_gateways/credentials.rs
  - backend-rs/bins/core-rs/src/routes/admin_operations/attempts.rs
  - backend-rs/bins/core-rs/src/routes/checkout/pay.rs
  - backend-rs/bins/core-rs/src/routes/checkout/inbound_writes.rs
  - backend-rs/bins/core-rs/src/routes/admin_gateways/route_health.rs
  - backend-rs/bins/core-rs/src/routes/admin_gateways.rs
  - backend-rs/bins/core-rs/src/routes/auth_v2.rs
  - backend-rs/bins/core-rs/src/routes/checkout/service.rs
  - backend-rs/bins/core-rs/src/routes/search/providers.rs
  - backend-rs/bins/core-rs/src/seed/sandbox_providers.rs
  - packages/ui/src/data/PgProviderIdentity.tsx
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#16-complete-multi-service-api-surface-mapping
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#161-checkout-back-public-api-apiv1pay-apiv1inbound--forwards-to-core-back-internalcheckout
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#162-merchant-back-public-api-apiv1merchant-apiv1external--forwards-to-core-back-internalmerchant
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#163-admin-back-lan-only-api-apiv1admin--forwards-to-core-back-internaladmin
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#154-the-four-eyes-action-matrix
  - design/10-fixes/_0001_operator_cases.md
tests:
  - backend-rs/bins/core-rs/src/routes/admin_operations/tests.rs
  - backend-rs/bins/core-rs/tests/shell.rs
  - backend-rs/bins/core-rs/tests/route_contract.rs
  - backend-rs/bins/core-rs/tests/evolution_e2e.rs
  - backend-rs/bins/core-rs/tests/seed_sandbox_providers_db.rs
  - backend-rs/crates/pg-db/tests/golden_cursor.rs
  - backend-rs/crates/pg-gov-exec/tests/cashout_netting_live.rs
  - backend-rs/bins/core-rs/tests/seed_base_db.rs
  - tests/unit/sandbox-provider-ui.test.ts
gaps:
  - Keyset pagination is implemented in `pg-db::list_query` and adopted by merchant payments/links, the AML lists, admin disputes, incidents, object-storage objects/access-logs and report-engine merchant specs; other admin lists/exports remain offset-paged.
  - There is no `/api/public` namespace; the public surface is the three edge services.
  - The route policy records `rateClass`; limiters are enforced by the edges (shared Redis windows when configured, bounded local fallback) and not by core.
  - A few report paths still answer `501 SERVER_PDF_NOT_CONFIGURED` when a server-rendered PDF is requested; the supported print path is client-side Paged.js.
  - Commission and velocity creation propose an approval only when the caller sets `proposeApproval: true`; the direct create path is still available to an authorised maker.
  - Provider classification is returned on gateway/credential/route/attempt/provider-policy APIs and accepted as create/filter fields; portal badges are assembled from flat provider fields. Official-provider sandbox/emulated Live external E2E remains BLOCKED_EXTERNAL.
  - The deploy orchestrator and local launchers run `seed sandbox-providers` (20 families) against the Sandbox database and create/migrate a dedicated Fake Rails PostgreSQL database; a live fresh-deploy of that stage is unrecorded.
  - Inbound async v2 is gated by the runtime-evaluated `async_inbound_v2` feature flag; the caller `x-pg-ack-mode` header cannot override a disabled flag. `crypto_profiles.tolerance_seconds` is persisted (schema 53, default 300 s, range 0–86400); Sandbox clearing imports now use the shared reconciliation worker path and Sandbox Studio refunds execute the provider refund flow transactionally.
---

# Core API Surface

## Route and summary regression coverage

The merchant route test checks the 49 frozen GETs plus the Rust payment detail GET at `/internal/merchant/payments/:id`. The application summary fixture counts its single UNKNOWN attempt, yielding a success rate of 0.00%.

## Admin earnings fields

The attempt detail exposes four-place strings `confirmationIncome`, `confirmationCost` and `currentNetRevenue` from the linked confirmation journal. The current figure includes posted income and expense changes from executed adjustments and fee variances. Missing confirmation and support redaction yield null. Profitability adds `allTimePlatformIncome`, `earningsMismatch` and a Sandbox-only `journalNetRevenue` comparison (null on Live). The export uses the same snapshot.

## Checkout window lifecycle

The link-scoped cancel endpoint accepts an optional `windowEvent` of `OPEN` or `CLOSE` with a required per-document `idempotencyKey`. These notifications return the observed attempt status. They never invoke the gateway cancel phase. An ordinary cancel request retains its existing behavior.

## 1. Purpose and scope

This part maps the Rust core's internal HTTP surface: the channel namespaces, the route families, authentication and authority behaviour, the shared list/export/summary contract, the maker-checker subjects and execution, and the checkout/inbound paths. The generated `appendices/api-route-matrix.md` is the authoritative one-row-per-route inventory.

At verification time `core-rs routes check` reports **679 mounted routes** (schema 55). The registry is declared once in `routes::mounted_routes()` (modules under `bins/core-rs/src/routes/**`) and exported to `bins/core-rs/routes-policy.json`; a route cannot exist without a policy, and a policy cannot name a route the binary does not mount. The 2026-12-17 audit campaign added `GET /internal/admin/provider-policy` and `POST /internal/auth/introspect` (plus per-plane/object-storage route scoping and route-policy entries for the new provider-identity enumeration), taking the inventory from 653 to 672; the 2026-12-28 admin detail remediation added `GET /internal/admin/applications/:id/summary` and `GET /internal/admin/payment-links/:id` (672 → 675); the 2026-12-29 financial integrity remediation added four `/internal/admin/finance/integrity/*` routes (675 → 679).

## 2. Design intent (extracted and synthesized from ./design)

The design defines three machine surfaces and one optional public surface:

- **Admin internal API** `/internal/admin/*`, called only by `admin-edge` over mTLS: users, onboarding/KYB, merchants, approvals, AML, gateways/rails/routes, credentials, reconciliation, disputes, adjustments, cash-outs, commissions, velocity, finance, settings, incidents, audit, backups, object storage, reports and academy.
- **Merchant internal API** `/internal/merchant/*`, called only by `merchant-edge`: auth, onboarding, wallets, applications, links, payments, disputes, cash-outs, tokens, credential sets, users, POS, webhooks, report studio and the external API. External calls use `pg_live_`/`pg_test_` tokens with scopes and optional CIDRs.
- **Checkout internal API** `/internal/checkout/*`, called only by `checkout-edge`: link resolution, initiate, confirm/resend/cancel/capture/settlement-fetch, browser return, SSE status and raw inbound webhooks. It never accepts a client-supplied amount or currency.
- **Sandbox plane** `/internal/sandbox/*` on the second core process: merchant/admin Studio read models, Fake Rails control and destructive sandbox actions, authorised by the same edge identities.
- **Public API** `/api/public/*` was reserved; the Rust core does not mount it.

The design expects a stable error envelope, validation at the edge and in core, stable list contracts, export/summary variants, maker-checker on every sensitive decision and authority checks on every admin operation.

## 3. As-built architecture

### 3.1 Channels, mounting and authentication

| Channel | Prefix | Edge identity | Route count | Bearer behaviour |
| :--- | :--- | :--- | ---: | :--- |
| Admin | `/internal/admin` | `admin-back` | 462 | session after the auth routes; 353 routes declare explicit authorities |
| Merchant | `/internal/merchant` | `merchant-back` | 127 | session, except the public auth routes and the 14 `session_or_api_token` external routes |
| Sandbox | `/internal/sandbox` | `merchant-back` or `admin-back` | 67 | session; the handler scopes the merchant from the principal |
| Checkout | `/internal/checkout` | `checkout-back` | 20 | no bearer; link key/attempt token capability |
| Internal | `/health`, `/internal/auth/jwks.json`, `/internal/auth/introspect` | any valid certificate / none | 3 | `/health` none; introspect/JWKS mTLS CN allow-list |

Only 52 routes have `authn: none` (health, channel health, admin/merchant auth entry points, JWKS, introspection and certificate verification). 609 are session-only and 14 accept a session or an API token; API tokens are rejected on all session-only routes (`403 API_TOKEN_SCOPE_VIOLATION`). 107 routes require a merchant binding (`merchantScope: required`).

The checkout edge maps `/api/v1/pay/* → /internal/checkout/pay/*`, `/api/v1/return/* → /internal/checkout/return/*` and `/api/v1/inbound/* → /internal/checkout/inbound/*`. The merchant edge maps `/api/v1/merchant/*` to the merchant channel and `/api/v1/external/*` to `/internal/merchant/external/*`; the admin edge maps `/api/v1/admin/*` to `/internal/admin/*`. Edge-specific behaviour belongs to `02-edge-services/**`.

Authentication is the double check described in `00-foundations.md` §3.4: session JWT (HS256 or Ed25519 v2), API token v1/v2, revocation, MFA re-check, principal guard and OR-semantics authorities. An API token may call only `/internal/merchant/external/*`; any merchant session route answers `403 API_TOKEN_SCOPE_VIOLATION` when presented with one.

### 3.2 Admin namespace

The admin surface is grouped by URL prefix. Counts are route rows, including list/export/summary variants.

| Family | Routes | Representative routes | Authorities |
| :--- | ---: | :--- | :--- |
| Auth | 10 | `POST /auth/login`, `/auth/mfa`, `/auth/mfa/resend`, `/auth/password/forgot`, `/auth/password/reset`, `/auth/logout`, `/auth/change-password`, `/auth/accept-invitation`, `POST /auth/refresh`, `GET /auth/me` | public entry points; `me` session |
| Users | 9 | `GET/POST /users`, `PATCH /users` (bulk by id), `GET/PATCH /users/:id`, summaries/exports; detail returns authority-scoped `capabilities`, audit events by/about the user and recent MFA challenges. The list enriches roles, direct/denied authorities, provenance, SoD warnings and the state version with three set-based queries for the whole page (`pg_gov_exec::access_roles::enrich_users`), not per row; the detail uses the same enrichment for one user | `user:*` / `security:*` (`security:write` for MFA and maker/checker fields) |
| Join requests / KYB | 28 | list/export/summary, `admin-assisted`, profile, beneficial owners, documents, `submit`, `withdraw`, `checklist`, `screening/retry`, `assign`, `request-info`, `decide`; `/kyb-documents/:id/{review,request-replacement,request-revalidation}` | `kyb:*` / `compliance:*` |
| Merchants / 360 | 28 | list/export/summary, detail, transactions, applications, wallets, cash-outs, disputes, adjustments, notifications, audit events, stats, pending/detail changes, owners, `propose-edit`, `suspend`, `reinstate`, `close`, `revalidations` | `merchant:*` |
| Approvals | 9 | list/export/summary/detail, `approve`, `reject`, `extend-emergency`, `withdraw` | `approval:read`, `approval:check` + domain checker |
| AML | 67 | screenings, matches, cases/evidence, rules, reporting rules and bindings, report schemas/compile/simulate/template/workbook, reports/payload/outputs/request-approval/submit/acknowledge/file, filing adapters, schema defaults, context catalog | confidential AML or reporting authority |
| Incidents | 16 | list/export/summary/detail, create/patch/transition/timeline/responders/actions/links/communications/report | `case:*` / `security:*` |
| Operator cases / inquiries | 19 | list/export/summary/detail, bulk inquire/assign/state, resolve, acknowledge; gateway inquiry schedules | `case:*` / `operator:*` |
| Gateways / rails / routes / credentials | 61 | gateways, versions, environment/auth/settings/crypto/flows/channels/status-rules/error-maps, dry-run/run-suite/submit-approval/rollback, spec transcript/verify/import, rails/fields, routes/state, route health/probe/override, assets, wire logs, credential sets | `gateway:*`, `credential:*` |
| Finance | 18 | profitability, liquidity, route caps, invariant check, journal entries, GL accounts/shards/checkpoint/repair, settlement sweeps, fee variances | `finance:*` |
| Reconciliation | 10 | sources, runs, summary/export, upload, MT940/CAMT.053 preview | `reconciliation:*` |
| Disputes / adjustments / cash-outs | 24 | list/export/summary/detail, evidence, create; adjustments; cash-outs and `process` | `dispute:*`, `finance:*`, `cashout:*` |
| Commission / velocity | 10 | profiles/history/create/expire, velocity rules/history/create/deactivate (create may propose an approval) | `commission:*`, `velocity:*` |
| Settings / config / control | 31 | platform settings/history/restore, checkout support, config v1 definitions/values/history/rollback, workers v1, feature flags, policies, sandbox sync | `settings:*`, `system:*`, `ops:*` |
| System / audit / stats | 22 | stats overview/recent activity/exports, audit logs/export/summary/client export, jobs/outbox/audit-outbox/notifications + requeue/retry, backups overview/catalog/trigger/policy/drill. `GET /system/jobs-outbox/summary` resolves its independent scalars (unpublished/oldest outbox, audit queue/oldest, failed notifications, 24 h job breakdown) in one statement with scalar subqueries instead of seven sequential queries | `security:*`, authenticated stats |
| Object storage | 7 | summary, objects, object detail, access logs, legal hold, maintenance | `system:storage` / `security:*` |
| Report engine | 31 | catalog, specs/versions/publish/default/suspend, chrome, execute/preview/export/migration, merchant report oversight | `report_engine:*`, `report:*` |
| Academy | 9 | progress, certificates/revalidation/revoke, exams eligibility/start/submit, team/export | session / `SECURITY_ADMIN` |
| Wallets / applications / transactions | 24 | wallets, applications, transactions, payment links, POS terminals, access tokens, attempts, inbound events | `merchant:*`, `gateway:*`, `attempt:*` |
| Operations / health / search | 4 | operations, health, options, global search | session |

Admin list endpoints apply `settings:read`, `gateway:read`, etc., as declared per route; `GET /stats/overview` and `POST /search` require a session but no additional authority.

**AML detail and case-ref search (UAT redesign, 2026-12-23).** `GET /internal/admin/aml/cases/:id` reads the pinned hold journal entry with `ref_type::text` (`admin_aml.rs`), so the PostgreSQL enum projects as text. The AML cases list splits a `search` value of the form `AML-<suffix>` (`split_case_ref_search`) and searches the hyphen-stripped case UUID suffix (`push_case_ref_condition`), so `search=AML-00021565` returns the canonical Case B record and `AML-FFFFFFFF` returns none.

Global search runs providers sequentially. The payment-attempt provider splits attempt-column matches from merchant-name matches so each can use its own index. A non-UUID term first reads the newest 20,000 attempts index-only through `payment_attempts_search_recency_cov_idx` (covering the five search columns and merchant id); if that window holds the candidate count the result is final. Otherwise the exact fallback runs: the attempt branch materialises the matching ids through the trigram GIN (`payment_attempts_trgm_search_idx`) in a `MATERIALIZED` CTE — forcing the index the planner otherwise skips in favour of an ordered 521k-row recency walk (697 ms measured; 4.9 ms via GIN) — and the merchant-name branch takes the newest `take` attempts per matching merchant through a covering-index `LATERAL` (a plain join flipped to a generic plan after five executions and walked all 521k rows for a term matching zero merchants; 0.33-0.47 ms after the rewrite). UUID terms go straight to the exact branch. Both branches apply the same Arabic-normalised predicate and the newest-`take` merge is exact.

### 3.3 Merchant namespace

| Family | Routes | Representative routes |
| :--- | ---: | :--- |
| Health/auth | 18 | `health`, `auth/register`, `auth/email/verify`, `auth/email/resend`, `auth/login`, `auth/refresh`, `auth/logout`, `auth/google/start|callback|exchange`, `auth/password/forgot|reset`, `auth/mfa/verify|resend`, `auth/accept-invitation`, `auth/me` |
| Onboarding | 9 | `GET/PUT onboarding/join-request`, `withdraw`, `submit`, `kyb-documents`, `beneficial-owners` (+ delete), `kyb-revalidations` |
| Wallets | 6 | list/create/detail, balance, statements, monthly export |
| Applications / links | 9 | applications list/create/detail/patch; links list/create/detail/attempts/cancel |
| Payments / disputes | 8 | payments list; disputes list/detail/evidence/attachments (+ content/delete) |
| Cash-outs | 2 | list/create |
| Tokens | 4 | list/create, `PUT /tokens/:id/ips`, delete |
| Credential sets | 5 | list/create/detail/rotate/verify |
| Users | 4 | list/create/patch/patch-by-id (application-scoped) |
| POS | 7 | terminals list/create/detail/patch, screens create, SSE stream, cancel |
| Webhooks | 9 | event types, endpoints list/create/patch/rotate-secret/test, deliveries list/redeliver/attempts |
| Report engine | 23 | catalog/execute, studio specs/chrome/usage/transcript/verify/preview/publish/archive/templates/clone/migration, autocomplete, merchant asset signed URL/download |
| External API (session or token) | 16 | links create/get/cancel, payments get/refund, events/events schema/openapi, webhooks endpoints/deliveries, reports catalog/execute/signed asset |
| Stats/options/events/assets | 6 | `stats/overview`, `options/:kind`, merchant events, report assets, sandbox mirror |
| Sandbox mirror | — | served by the Sandbox plane `/internal/sandbox/merchant/*`; the portal rewrites `/api/v1/merchant/sandbox/*` to it |

All merchant business routes carry a merchant binding and are tenant-filtered by `merchant_id` and, where the user is scoped, `app_scope_ids`. The external API binds the token to one application; a request naming another application answers `403 APP_SCOPE_VIOLATION`, and by-id reads answer `404` outside the token's application. Merchant API tokens use the v2 `pg_<plane>_<publicId>_<secret>` format with O(1) HMAC lookup; v1 remains accepted.

Merchant **domain events** (`/internal/merchant/events`), webhook **delivery attempts**, the OpenAPI 3.1 document and the signed report-asset URL are Evolution additions. The webhook fan-out stores one `merchant_webhook_deliveries` row per endpoint and event and one attempt row per delivery try; the portal reads attempts through `GET /webhooks/deliveries/:id/attempts`.

### 3.4 Checkout namespace

| Route | Behaviour |
| :--- | :--- |
| `GET /health` | channel health (CN only) |
| `GET /academy/certificates/:publicId` | public certificate verification; returns holder, track, badge, dates, status and content version only |
| `GET /pay/:linkKey` | resolves link, merchant, fee breakdown, visible rails, excluded reasons, support config and rail fields |
| `POST /pay/:linkKey/initiate` | validates rail/form/idempotency, resolves the visible route, runs the guard pipeline, creates the attempt and calls the engine initiate |
| `GET /pay/:linkKey/logs/:attemptId` | attempt state summary with hydrated `clientAction` and `publicOutputs` |
| `GET /pay/:linkKey/logs/:attemptId/status` | SSE stream with a Redis ring buffer and `Last-Event-ID` resume; database poll fallback |
| `POST …/confirm` | atomic claim, engine SUBMIT, trusted success, atomic ledger post |
| `POST …/resend` | atomic OTP resend reserve with `lastOtpSentAt`/max attempts; the gateway call is the rail's own resend step |
| `POST …/cancel` | atomic cancel and slot release before the point of no return |
| `POST …/capture` | CAPTURE phase (`E-F07`) |
| `POST …/settlement-fetch` | SETTLEMENT_FETCH phase (`E-F07`) |
| `POST …/client-event` | untrusted hint; triggers inquiry; monetary fields are rejected |
| `GET|POST /return/:attemptToken` | resolves the attempt by reference and runs the rate-limited inquiry; plain requests redirect to the configured checkout status page, while `?format=json` returns the core JSON payload directly (see `02-edge-services/03-checkout-back.md`) |
| `POST /inbound/:gateway/:env/:pathToken` | raw bytes, channel/environment check, dedupe, inbox row, synchronous verification, ack template; a transient failure answers `503 Retry-After` and leaves the row for the inbox worker |
| `GET /pay/:linkKey/sandbox-accounts`, `GET/PATCH …/sandbox-accounts/:id` | Sandbox payer inspector |
| `GET …/movements`, `GET …/sandbox-inspector` | Sandbox account ledger and attempt inspector |
| `POST …/sandbox-simulate` | Sandbox-only payment outcome/QR/webhook simulation |

Checkout has no bearer auth. The attempt token/`reference` is the capability. The route never accepts amount or currency; the edges additionally reject monetary fields before forwarding.

**OTP on the initial form (UAT redesign, 2026-12-23).** Visible-rail fields whose type is `OTP` (case-insensitive) are skipped by the initial pay summary (`checkout/pay.rs`) and are not required on initiate (`checkout/initiate_writes.rs`, unit test `otp_fields_are_not_required_on_initiate`). The payer submits the first form, the gateway returns the OTP client action, and the checkout shows the OTP screen with the payment reference; a retryable OTP step accepts only the OTP input.

### 3.5 Sandbox control plane

The Sandbox core mounts three families under `/internal/sandbox`:

- **merchant (30)**: Studio overview, wallets/applications/links/payments/tokens read models, wallet ledger, seed-history/seed-demo/reset, balance/cash-out/refund/dispute simulation, webhook test, reconciliation import.
- **admin (24)**: portfolio overview, merchant list/detail/overview, audits, Fake Rails accounts/scenarios/transactions/webhooks/statements, reset.
- **fake-rails (13)**: accounts/movements/holds/clearing, create/restore/adjust/reset, generate statement, settle.

Every action is scoped to the Sandbox database; the API is never allowed to touch the Live plane. The edge proxy adds the Sandbox-only path prefix and the `EXECUTION_PLANE=SANDBOX` process refuses a Live database (see `00-platform/05-sandbox-execution-plane.md`).

### 3.6 List, export and summary contract

`pg_db::list_query` is the shared contract:

- `page >= 1`, `pageSize` clamped to 1..200 (default 50), `sortDirection` `asc|desc`, `includeTotal` to skip the COUNT.
- `search` ORs over mapped paths; `contains`, `equals`, `in`, `booleans`, date ranges (`from`/`to` and `<name>From`/`<name>To`) and numeric ranges (`amountMin`/`amountMax`, score ranges) are ANDed.
- An unknown `sortKey` silently falls back to the default sort; `id DESC` is always appended as the tie-break.
- Offset pagination is the default. When every ORDER BY term is a top-level NOT NULL column (`createdAt`, `updatedAt`, `id` plus spec `keysetFields`), the query is keyset-eligible and a full page returns an opaque base64url `nextCursor`; a valid `cursor` replaces OFFSET. An invalid cursor is ignored. `total` is the filtered total; on a cursor page it follows the TypeScript legacy behaviour (the keyset predicate is part of the COUNT), with a dedicated cursor-total contract change tracked as a gap.
- The response is `{ [key]: rows, total?, page, pageSize, nextCursor? }`; `includeTotal=false` omits the COUNT.
- A filter mapped to a `uuid` column parses its value before binding; a malformed UUID is `400 INVALID_FILTER`, never a database `22P02`/500.
- An enum filter binds `$n::"EnumType"` instead of casting the column (`status::text`), so the enum index stays usable; filter keys are separate from the textual sort keys, so ordering is unchanged. Enum values are validated against the route's closed catalogue before rendering.

Keyset adoption (2026-12-02): merchant payments and links, AML cases/reports/rules, admin disputes, incidents, object-storage objects/access logs and report-engine merchant specs. Other lists remain offset-paged.

Exports reuse the list filters, fetch at most 5,000 rows without OFFSET, include `exported`/`truncated` (and sometimes `total`), write an audit row and return JSON. The portals render XLSX/CSV through the shared frontend export pipeline; core does not stream a server-side spreadsheet from these routes.

### 3.7 Maker-checker subjects and execution

The approval read model explains the request in human terms. `GET /internal/admin/approvals` hydrates `subjectContext` for the page in **one query per normalized subject type** (the same projection used by `GET /internal/admin/approvals/:id`, widened from `= $1` to `= ANY($1)`), plus per-subject fallbacks for string-keyed settings/flags and the confidential AML gate. List and detail contexts are byte-identical; the previous one-query-per-row hydration (up to the 200-row cap) is gone. `GET /internal/admin/approvals/summary` is one grouped aggregate over `(subject_type, state, mode)` (with expiry and ratification buckets), so the number of rows it reads is bounded by the number of groups, not the queue size. The context is a subject-specific projection: `USER` includes e-mail, role, status, maker/checker flags, MFA, `passwordSet`, `invitationAccepted`, invitation expiry, authority map, invited-by and timestamps; cash-out includes the merchant, amount, currency and wallet; AML, reporting, credential-set, legal-hold, shard-repair and the other modelled subjects carry their own human fields. No password hash, MFA secret, credential ciphertext or token hash is ever selected. AML case context keeps the confidential AML gate. `GET /internal/admin/users/:id` also returns `pendingApproval` (the open `USER` approval for that account, when one exists) so the console can link to the existing request instead of offering another one. The polled AML and regulatory summaries are single statements: `GET /internal/admin/aml/{screenings,cases,rules,reports}/summary` resolve their scalar counts and distributions together in one round trip (distributions through `jsonb_object_agg`) instead of 4-8 sequential queries, with the same payload and text-sorted count keys. The polled operations summaries follow the same rule: `GET /internal/admin/{disputes,adjustments,cashouts}/summary` resolves their distributions (status/state/type), per-currency roll-up, open (and executed) buckets, overdue/due-soon counts and oldest timestamps in one `UNION ALL` statement each; `GET /internal/admin/audit-logs/summary` resolves its total, 24 h and distinct-actor scalars in one statement beside the two grouped distributions (5 → 3 statements). `GET /internal/admin/merchants/export` runs the merchant count once and sets `includeTotal=false` on every page after the first, so a 201-row export executes exactly one count statement (verified with `pg_stat_statements`). `GET /internal/admin/merchants` resolves each page's pending-approval counts and latest join request in one `UNION ALL` statement (2 → 1 per page). `GET /internal/admin/settings/summary` (the live route) uses the same single-statement shape as the export helper: a `DISTINCT ON (key)` latest-version CTE with scalar counts and a `jsonb_object_agg` scope distribution, instead of streaming every settings version. `GET /internal/admin/finance/liquidity` aggregates the cash-out queue per currency (`FILTER` counts plus the next-day demand sum) and the 90-day settlement ageing into three buckets in SQL, instead of streaming every cash-out and every successful attempt. `GET /internal/admin/merchants/summary` groups the portfolio distributions (status/kyb/risk/channel), the two KYB-review buckets and the pending-approval scalar in one statement instead of streaming every merchant row and running a second count. `GET /internal/admin/finance/journal-entries/summary` resolves its total, 24 h and unbalanced-entry scalars in one statement beside the volume distribution (4 → 2 statements). `GET /internal/admin/merchants/:id/wallets` (Merchant 360) now reads the page's live balance, shard-checkpoint sum and pending cash-out count as scalar columns on the list statement, instead of the shared wallet reader plus two set-based queries; the merchant-wide wallet load is gone, so a page costs **6 → 2 statements** for financial users and renders identical balances. The sandbox Studio wallet list resolves its four per-wallet counters (applications, links, pending cash-outs, payments) in one `UNION ALL` statement instead of four grouped queries, and the same helper feeds the wallet detail counts. The sandbox admin merchant-detail route reads its wallets together with the live shard sums and checkpoint summaries in one statement (the shared wallet-amount reader was a second round trip for the same wallet set). The shared sandbox wallet-amount reader resolves live shard sums and the checkpoint summary in one statement now (`LEFT JOIN` of the shard-total and checkpoint aggregates per account), so every sandbox screen that lists wallet balances (merchant detail, overview, Studio wallets) spends one fewer round trip. `GET /internal/sandbox/admin/merchants/:merchantId/overview` resolves its five compact counters (applications, links, attempts, cash-outs, disputes) in one scalar-subquery statement instead of five queries (7 → 3 statements with the wallet and audit reads). The sandbox Studio links and payments summaries compute their state/status distribution and their amount/use/confirmed (or charged/settled/fees/commission/net) totals in one statement each via a cross-joined `totals` CTE, with all-zero totals when the filter matches nothing (3 → 2 statements each). The sandbox Studio wallet, application and token summaries resolve their page counters (applications, links, payments, pending cash-outs; token total/active/revoked/expiring) in one scalar-subquery statement each instead of one query per counter. `GET /internal/admin/settings/checkout-support/summary` reads the latest config version plus the version count in one statement (instead of streaming every version), and the sandbox Studio overview aggregates payment counts, money totals and the 24 h sums per status in one grouped statement instead of streaming every attempt row. `GET /internal/admin/users/summary` and `GET /internal/admin/settings/summary` aggregate their staff-role/status/maker-checker counts and their keys/versions/scopes/time buckets in one grouped statement each (each was streaming every user or every settings version). `GET /internal/admin/{commission-profiles,velocity-rules}/summary` aggregate their counters and distributions in SQL (`GROUP BY calc_type, rail_code` / `scope_type, action` with `count(*) FILTER` buckets and `max(window_seconds)`), so the summaries transfer one row per group instead of every configuration row. `GET /internal/admin/merchants/:id/stats` derives the requested-currency wallet ids from the shared wallet-balance read (no duplicate wallet query) and resolves open disputes plus pending merchant approvals in one statement (8 → 6 statements). `GET /internal/admin/gateway-inquiries/summary` folds the overdue-schedule count into its status distribution (2 → 1 statement; `byStatus` still sums to `total`). `GET /internal/admin/gateways/:id/health` batches its per-route health samples and 30-day daily volumes into one statement each (`route_id = ANY(...)`), with the per-route 100-sample window applied in Rust after grouping, so a gateway with N routes costs 4 statements instead of 3 + 2N. `GET /internal/admin/routes/summary` aggregates the effective route health in SQL with the same CASE the helper applies (unexpired override wins, else computed state), so the summary counts groups instead of transferring every route row; `byHealth` and `byStatus` still sum to `total`. `GET /internal/merchant/stats/overview` reads the merchant wallets together with their shard-sum balances and per-wallet pending cash-out counts in one statement (the card sums only the selected currency's wallets) (one fewer round trip per dashboard poll; the natural-sign conversion is unchanged). `GET /internal/sandbox/admin/merchants/summary` derives the portfolio total from its status groups and resolves attempts, pending cash-outs and open disputes in one statement. `GET /internal/sandbox/admin/overview` resolves its ten sandbox catalogue/portfolio counters in one statement (12 → 3 statements with the plane row and sync audits). `GET /internal/sandbox/merchant/overview` resolves its eight Studio counters (applications, links, attempts, sandbox tokens, pending cash-outs, rails, gateways, routes) in one scalar-subquery statement beside the sync-audit page (10 → 3 statements). `GET /internal/admin/object-storage/summary` resolves its five independent storage scalars (active locks, legal holds, quarantine backlog, scrub errors/objects, total objects) in one statement beside the status and namespace roll-ups (6 → 3 statements). `GET /internal/admin/wallets/summary` folds the pending-cash-out wallet count into the wallet count statement (3 → 2 statements per request; the money-bearing per-currency balance query stays separate). The onboarding summaries also aggregate in SQL: `GET /internal/admin/join-requests/summary` and `GET /internal/admin/kyb-documents/summary` compute their status/risk/doc distributions, open-queue/SLA buckets, expiry windows and cross-merchant duplicate count in one grouped statement each instead of aggregating every row in Rust. `GET /internal/admin/stats/overview` resolves the merchant counts, UNKNOWN backlog and the join-request/AML/operator queue scalars in one statement, and aggregates the pending-approval queue by subject type in SQL (group counts, oldest, expired and emergency due) instead of transferring every pending row (11 → 6 statements per poll). `transactions/summary` folds the escalated-attempt count into the status distribution, and `reconciliation/summary` fetches the source count and every run's stats in one `UNION ALL` (the result distribution stays a second grouped query) (amounts stay typed `numeric` and are formatted by the shared `money4` path, so the payload is unchanged and `byCurrency` stays currency-sorted).

Approval concurrency is enforced by the partial unique index `approval_requests_one_open_subject_idx` on `(upper(subject_type), subject_id)` for `state IN ('DRAFT','PENDING_REVIEW','APPROVED')`. `write_support::create_approval_on` checks first and maps a concurrent unique violation to `409 APPROVAL_ALREADY_PENDING` with the existing `approvalRequestId` when available; the other producers that insert directly use the same helper. Executing a `USER` approval expires every other open request for that account, and a no-op `PATCH /users/:id` (the proposed values already match the row) answers `409 USER_NO_CHANGES` instead of creating an empty request.

Approvals live in `approval_requests` and are executed by `pg_gov_exec::execute_approval_subject` inside the checker's transaction. The dispatcher enforces a checker, system-automation refusal, maker ≠ checker and a domain checker role before dispatch. **27 subject types are executable**:

| Family | Subjects |
| :--- | :--- |
| Commerce | `MERCHANT`, `WALLET`, `APPLICATION`, `POS_TERMINAL`, `USER`, `JOIN_REQUEST`, `BENEFICIAL_OWNER`, `COMMISSION_PROFILE`, `VELOCITY_RULE` |
| Finance / ledger | `ADJUSTMENT`, `AML_CASE`, `OPERATOR_CASE`, `GL_SHARD_REPAIR`, `ROUTE_HEALTH_OVERRIDE` |
| Compliance / reporting | `AML_RULE`, `REPORTING_RULE`, `REPORTING_RULE_SCHEMA_BINDING`, `REGULATORY_REPORT`, `REGULATORY_REPORT_SCHEMA`, `FILING_ADAPTER` |
| Storage | `STORAGE_LEGAL_HOLD` |
| Gateway | `GATEWAY_VERSION` (twelve go-live gates) |
| Evolution / settings | `WORKER_CONTROL`, `FEATURE_FLAG`, `CONFIG_DEFINITION_OVERRIDE`, `PLATFORM_SETTING`, `CASHOUT_REQUEST` |

Execution is atomic with the subject mutation, the ledger posting where money moves, the audit row and the approval state change. Unknown/inapplicable subjects answer `409 NO_EXECUTABLE_SUBJECT`. `GATEWAY_VERSION` also evaluates the twelve gates (`MAKER_CHECKER_APPROVAL`, `SANDBOX_SCENARIO_SUITE`, amount/reference/crypto contracts, channel strength, rollback, route limits, evidence level, PCI scope, canary plan, alerts/runbooks) and supersedes the previous live version in the same transaction.

Approval lifecycle: `PENDING_REVIEW → APPROVED → EXECUTED`, or terminal `REJECTED` / `WITHDRAWN` / `EXPIRED`. Emergency suspension can execute immediately and is ratified later; unratified emergency actions escalate and lapse per the 24 h + 48 h policy. `extend-emergency` extends once, with a second officer.

Commission and velocity creation: an authorised maker may create directly, or set `proposeApproval: true` to create a `COMMISSION_PROFILE`/`VELOCITY_RULE` approval whose `subject_id` is pre-allocated and whose payload is `{kind: CREATE, ...}`; the checker transaction inserts the row (`catalog_create.rs`). Expiry/deactivation is always an approval.

### 3.8 Evolution endpoints

The Evolution Phase adds route families that are part of the surface, not side tables:

- `GET /internal/admin/config/v1/{definitions,values,history}`, `PUT /values`, `POST /rollback` — typed dynamic configuration with version history.
- `GET /internal/admin/workers/v1`, `PUT /workers/v1/:name` — worker controls batch/concurrency/dry-run/interval (approval).
- `GET/PUT /internal/admin/feature-flags[/:key]` — plane-aware flags with `rules_json`.
- `GET /internal/admin/policies/v1`, `POST /calendar`, `PUT /retry/:name` — retry/SLA/business-calendar policy.
- `GET/POST /internal/admin/sandbox/sync` — controlled Live→Sandbox reference-data sync (`pgctl sandbox sync`).
- `GET /internal/merchant/payments/:id` — merchant-safe single-payment inspection (attempt scalars, rail, gateway, link, application, wallet, safe adjustments/`refundableAmount`, disputes, and phase-level timeline without raw payloads, headers, GL internals, or Sandbox inspector); enforces `payment:read`, `merchant_id`, and `app_scope_ids`.
- `GET /internal/merchant/events`, `/external/events`, `/external/events/schema`, `/external/openapi.json` — merchant event catalogue and OpenAPI 3.1.
- `GET /internal/auth/jwks.json`, `POST /internal/{admin,merchant}/auth/refresh` — Ed25519 JWKS and refresh rotation.
- `GET /internal/merchant/reports/bundles/:bundleId/assets/:assetKey/signed-url` — HMAC-signed, expiring report asset URLs.

### 3.6 Provider identity, plane policy and auth introspection (schema 51–53, 2026-12-17)

- `GET /internal/admin/provider-policy` returns the deployment/plane policy context: deployment environment, execution plane, testing-server/attestation state and `allowedProviderClasses` derived from `pg-provider-policy` (no secrets). `POST /internal/auth/introspect` is an mTLS-only Live endpoint (CN allow-list) that verifies a presented session/token and returns the authoritative user/merchant/plane/MFA/maker-checker/authority context for Sandbox mirroring; `/internal/auth/jwks.json` is also mTLS-gated.
- Gateway/provider fields: `POST /internal/admin/gateways` accepts explicit `providerFamily` (defaults to `code`), `providerSource`, `providerEnvironment`, `provenance`, `contractVersion`, `contractHash`; omitted class defaults to the plane's legal pair (Sandbox emulated/emulator; Live official/production). Forbidden/illegal pairs return `400 PROVIDER_POLICY_VIOLATION` before insert and again at the DB trigger; classification is immutable (a change requires a new integration). `GET /internal/admin/gateways`, credentials, routes/route-health and attempts expose provider fields and accept equality filters. `PUT` env/auth and credential create reject a plane mismatch (`PROVIDER_ENVIRONMENT_MISMATCH`, `CREDENTIAL_ENV_MISMATCH`).
- Checkout `GET /internal/checkout/pay/:linkKey` adds `executionPlane`, `provider` (selected route's source/environment or null), `testMode` and `sandboxInspectorEnabled`, with per-rail `providerSource`/`providerEnvironment`. Inbound processing validates the channel's `execution_plane`, correlates the reference within the channel gateway/version/route/provider snapshot, checks the attempt's pinned credential set belongs to the channel gateway/environment and evaluates IPv4/IPv6 allowlists.
- Sandbox mirror requests (`admin`/`merchant`) resolve through normal route tables/schemas/mappers/authorities and forward on the Sandbox plane; the reconciliation summary/export aliases map to the core routes. `GET /internal/sandbox/merchant/fake-rails/accounts/summary` is a server-side aggregate. Per-route `sandbox:*` authorities separate reads/writes/secrets/global reset; the Sandbox admin vault-maintenance/backup routes are refused (403) and Sandbox reset cleans its plane's storage.
- Seed commands: `seed base` seeds reference data only (no blueprints/credential sets); `seed sandbox-providers` (alias `seed fake-rails`) runs only against a SANDBOX database and provisions all 20 emulator families with independent vault-sealed credentials. Route inventory is **675** (admin 458, merchant 127, sandbox 67, checkout 20, internal 3; 355 GET, 248 POST, 30 PATCH, 28 PUT, 14 DELETE).

### Sandbox merchant portfolio

`GET /internal/sandbox/admin/merchants` searches the UUID text alongside trade, legal and display names. The `merchantId` filter matches all or part of the UUID, case-insensitively. Search, ID, status and creation dates are combined before counting and paging.

## 4. Contracts and invariants

Checkout initiation serializes the saved attempt status in both execution planes. A successful challenge dispatch returns `AWAITING_CUSTOMER` with the client action. Confirmation includes the updated `otpAttempts` count for immediate retry feedback. A duplicate confirm observing `AUTHORIZING` returns the pending snapshot without calling the finalizer.

1. **Internal routes require the channel certificate.** There is no bearer-only path from a non-edge caller.
2. **Every route has a policy and an origin.** `routes check` refuses a route without one and fails CI on drift.
3. **Admin routes check authorities in core**, not only in the edge/UI. OR semantics, `*` satisfies.
4. **Merchant routes are tenant-scoped.** `merchant_id` and `app_scope_ids` are enforced server-side; a token is bound to one application.
5. **Checkout never accepts money fields.** Amount and currency come from the link/attempt.
6. **Confirm is single-winner.** The atomic claim allows only one SUBMIT; duplicates return the persisted state.
7. **Approvals require a different checker and the domain role.** The database also enforces maker ≠ checker.
8. **List filters and sorts are server-side.** Page size is capped at 200; keyset is used where eligible.
9. **Exports are bounded and audited.** The default cap is 5,000 rows.
10. **The error envelope is stable.** `ApiError → {code,message,reference?,details?}`.

## 5. Data / API / config / deployment surface

### 5.1 Route counts

| Channel | Routes |
| :--- | ---: |
| Admin | 458 |
| Merchant | 127 |
| Sandbox | 67 |
| Checkout | 20 |
| Internal | 3 |
| **Total** | **675** |

Method distribution: 355 GET, 248 POST, 30 PATCH, 28 PUT, 14 DELETE.

### 5.2 Edge mapping

| Edge path | Core path | Edge binary |
| :--- | :--- | :--- |
| `/api/v1/admin/*` | `/internal/admin/*` | `admin-edge` |
| `/api/v1/merchant/*` | `/internal/merchant/*` | `merchant-edge` |
| `/api/v1/external/*` | `/internal/merchant/external/*` | `merchant-edge` |
| `/api/v1/merchant/sandbox/*` | `/internal/sandbox/merchant/*` | `merchant-edge` |
| `/api/v1/admin/sandbox/*` | `/internal/sandbox/admin/*` | `admin-edge` |
| `/api/v1/pay/*`, `/api/v1/return/*`, `/api/v1/inbound/*` | `/internal/checkout/*` | `checkout-edge` |

### 5.3 Keyset and export keys

`ListSpec` names `search`, `contains`, `equals`, `in`, `booleans`, `dates`, `ranges`, `sortable`, `defaultSort`, `defaultPageSize` and `keysetFields`. The generated route matrix and the per-domain table registry (`admin-front/src/tables/tableRegistry.ts`) are the source of the per-endpoint subset.

## 6. Operational usage

### 6.1 Exercise an admin route

```bash
curl --cert certs/admin-back.crt --key certs/admin-back.key \
     --cacert certs/internal-ca.crt \
     -H "Authorization: Bearer $ADMIN_SESSION" \
     "https://127.0.0.1:4000/internal/admin/merchants?page=1&pageSize=20&sortKey=createdAt&sortDirection=desc"
```

A wrong channel certificate fails at the CN guard (`403 FORBIDDEN_SERVICE_IDENTITY`); a missing/invalid session at `401 AUTH_REQUIRED`; a missing authority at `403 AUTHORITY_REQUIRED` with `details.required`.

### 6.2 Exercise checkout

1. `GET /internal/checkout/pay/:linkKey` for visible rails.
2. `POST …/initiate` with `railCode`, `formData`, `idempotencyKey`.
3. Subscribe to `GET …/logs/:attemptId/status` or wait for the webhook.
4. `POST …/confirm` with the OTP (payer `evidence` is ignored).
5. `POST …/cancel` only before the point of no return; `capture`/`settlement-fetch` when the rail declares those phases.

### 6.3 Add a route or subject

1. Define the `Policy` in the owning module (channel, authn, authorities, merchant scope, body rule) and export the registry.
2. Add an integration test for the authority/scope and the error envelope.
3. For a new approval subject, add the dispatcher branch (or `NO_EXECUTABLE_SUBJECT` is returned), the domain checker roles, the execution transaction and a maker ≠ checker test.
4. Regenerate `api-route-matrix.md`; never hand-edit it.

## 7. Status and deviations

### Implemented

- 675 mounted routes with policy export/check and route-contract tests (schema 54, 83 migrations).
- Admin, merchant, sandbox and checkout namespaces with the documented auth model; provider-policy and introspection endpoints; plane-neutral fail-closed session revocation, refresh-family/idle timeout and API-token rejection on session routes.
- Session + API token v1/v2, merchant/application scoping, MFA re-check, channel-pinned audiences.
- Keyset-capable list contract with adoption on the F3 route set.
- Bounded/audited JSON exports and summaries with consolidated SQL summaries.
- 27 executable approval subjects with domain checkers and atomic execution.
- Evolution config/worker/flag/policy/sandbox-sync/event/OpenAPI routes; semantic sandbox sync rejects immutable `gateways` rather than materialising them.
- Full checkout lifecycle including capture/settlement-fetch and the provider-aware server-gated Sandbox inspector.
- 20-family Sandbox provider seed with independent vault-sealed credentials; per-plane object-storage route scoping and Sandbox vault-maintenance refusal.

### Partial

- **Pagination adoption.** Keyset exists but the long tail of admin lists still uses offset + COUNT.
- **Rate limiting.** `rateClass` is declared; enforcement lives in the edges using shared Redis windows when configured with bounded local fallback.
- **Report PDF.** Only the client Paged.js print path is supported; server PDF is a `501`.
- **Direct-vs-approval creation.** Commission/velocity create supports both paths; only the approval path is four-eyes.
- **Provider/edge residuals.** Official-provider sandbox/emulated Live external certification is `BLOCKED_EXTERNAL`; no live multi-host deploy or automated live-stack browser journey is recorded. Inbound async v2 is gated by the evaluated `async_inbound_v2` feature flag (the header cannot override it); Fake Rails `CREDENTIAL.*` profile refs and timestamp-selector headers are normalized during inbound verification; `crypto_profiles.tolerance_seconds` is persisted in schema 53; Sandbox clearing imports share the reconciliation worker path and Sandbox refunds use the provider flow transactionally.

### Missing / deferred

- A `/api/public` namespace.
- A server-side XLSX stream from the list/export routes (the portals export client-side).
- Full keyset coverage for every admin list.
- Per-session CSRF binding and shared edge rate-limit buckets.

### Known risks

- An export audit row is written by the route after the read; a failed audit write does not always prevent the response.
- A direct commission/velocity create bypasses the approval queue by design; the UI should steer operators to `proposeApproval`.

## 8. Verification and tests

- `bins/core-rs/tests/route_contract.rs` — every mounted route matches its `routes-policy.json` entry (method, path, channel and authentication) and policy validation passes.
- `bins/core-rs/tests/shell.rs` — health, channel identity, auth and error envelope.
- `bins/core-rs/tests/evolution_e2e.rs` — Evolution config/flags/worker/policy/events routes against PostgreSQL.
- `crates/pg-db/tests/golden_cursor.rs` — cursor encoding/decoding and keyset predicates.
- `crates/pg-gov-exec/tests/cashout_netting_live.rs` — cash-out approval/execution against live PostgreSQL.
- `routes check` (663) and `cargo nextest run --workspace` are the gates.

Verified 2026-12-02: schema 48; 5,301 tests passed / 3 skipped / 0 failed. 2026-12-17 campaign closure: `routes check` 672, schema/check-sql-objects 544, migration lint 82/0 failing; targeted core/edge/provider/flow tests pass, and the integrated fresh-PG18 + Redis `cargo test --workspace --no-fail-fast -- --test-threads=1` is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored; see `project-design/TRACKER.md`).

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §16.1–16.3.
- `design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md` §15.4 four-eyes matrix.
- `design/10-fixes/_0001_operator_cases.md` for the operator-case family.

### Code paths

- `backend-rs/bins/core-rs/src/routes/**`, `routes-policy.json`
- `backend-rs/bins/core-rs/src/{app,auth}.rs`
- `backend-rs/crates/pg-http/src/**`, `pg-domain-auth/src/**`, `pg-domain-gov/src/**`, `pg-gov-exec/src/**`
- `backend-rs/crates/pg-db/src/list_query.rs`

### Generated appendices

- `project-design/appendices/api-route-matrix.md` (authoritative inventory)
- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-12-14 — v3opt 09: the access-token summary counts `access_token_ips` in a scalar subquery of the same statement as the five token counters (previously a second query). The counters and the independent CIDR count cannot multiply each other.
- 2026-12-14 — v3opt 08: the merchant detail financial block now fetches `openDisputes` and `pendingCashouts` with one statement of two scalar subqueries (previously two separate count queries). The predicates are unchanged, the counts cannot multiply each other, and neither query nor field is emitted without financial access.
- 2026-12-14 — v3opt 07: the route health detail (`GET /internal/admin/routes/:id/health`) now reads the rail code/name, gateway code/name and override-setter e-mail in the route SELECT with `LEFT JOIN`s instead of 2-3 dependent lookups. A missing required label fails closed through `col_text`; a null rail name (defensive, the column is NOT NULL) and an absent setter map to JSON null; samples/probes/events queries are unchanged.
- 2026-12-14 — v3opt 06: `GET /internal/admin/routes/summary/export` now reuses `admin_gateways::route_health::route_summary` instead of a second implementation in `admin_extras` that fetched every route and recomputed effective health in Rust. The shared summary already groups status, effective health (unexpired override wins) and rail/gateway pairs in SQL; the export keeps its checklist, authorization and `ROUTE_SUMMARY_EXPORTED` audit, and `with_exported_at`.
- 2026-12-13 — v3opt 02: the `api_token_double_check_happy_path_and_failures` shell test now polls `access_tokens.last_used_at` for up to one second instead of racing the authenticator's spawned touch; the assertion and the negative cases are unchanged.
- 2026-11-03: Initial canonical core API part written against the TypeScript tree.
- 2026-12-10: Audited and exported the 10 `/internal/admin/roles/**` and `/internal/admin/authorities/:key/holders` routes (`routes-policy.json` 663 routes), added `roleId` list filtering on `GET /internal/admin/users`, added `hasAuthority` filtering and full archive/delete diff metadata on access roles, and added `ACCESS_ROLE` / RBAC user context to approvals.
- 2026-12-17 (audit remediation): 672 routes (added `/internal/admin/provider-policy`, `/internal/auth/introspect` and per-plane/sandbox/provider-identity additions), schema 52, provider policy/gateway classification API validation and filters, inbound correlation/credential-binding validation, 20-family Sandbox seed, semantic sandbox sync, fail-closed session/API-token boundaries and Sandbox vault-maintenance 403.
- 2026-12-23 (UAT redesign / R8): AML `ref_type::text` and case-ref search fix, checkout `?format=json` return and initial-OTP behaviour, WP-17 attempt projection/group-success/link filter, and `route_contract.rs` replacement for the removed migration-comparison route-inventory test.
- 2026-12-28 (admin detail remediation): 675 routes (admin 458; +2: `GET /internal/admin/applications/:id/summary`, `GET /internal/admin/payment-links/:id`), application `businessUseDescription`, enriched payment-link rows, paginated GL shard snapshot with account-wide `shardSummary` and wallet/merchant refs, journal line `glAccount.walletId`, adjustments `walletId` filter.

## 2026-12-27 Payment link options

GET `/internal/merchant/options/link-rails` requires an in-scope applicationId and returns unblocked rail codes and bilingual names filtered by merchant, wallet currency and application whitelist. Link creation rejects codes outside an explicit application list. Omitting expiresAt leaves expiry null.

### Admin link lookup · 2026-12-28

The merchant-read payment link list accepts an exact UUID `linkId`. Without that filter, a complete payment reference in `search` selects its link and adds `matchedAttempt` with the ID and reference of that exact payment on the matching row. Otherwise key substring search applies. Merchant, application, wallet, date and state constraints still scope the result and count. Attempt history uses the existing transactions list with `linkId`.

### Admin detail-page APIs · 2026-12-28

- `GET /internal/admin/applications/:id/summary` (authority `merchant:read`) returns the last-30-day payment volume, successful/counted payments and success rate, total attempts, active/total links, API tokens and POS terminals, pending approvals and wallet identity for the application. `GET /internal/admin/applications` and `:id` include `businessUseDescription` (also validated on PATCH).
- `GET /internal/admin/payment-links/:id` returns `{ paymentLink }` with identity, title/description, state, environment, redirect URL, allowed rails, split ratio, expiry/updated timestamps and merchant/application/wallet ownership. List rows carry the same enriched fields plus `matchedAttempt`.
- `GET /internal/admin/finance/gl-accounts/:id` accepts `page`/`pageSize` (shards are paginated independently of the ten-line preview/rollup queries) and returns `shardsTotal`, `shardsPage`, `shardsPageSize`, account-wide `shardSummary` (stored/natural totals, drift, pending lines, parity/gap/integrity counts) and `wallet`/`merchant` references. Existing accepted `limit`/page semantics remain compatible.
- `GET /internal/admin/finance/journal-entries/:id` line `glAccount` objects include `walletId` for wallet drill-through.
- `GET /internal/admin/adjustments` accepts the UUID filter `walletId` (invalid UUIDs return `400 INVALID_FILTER`); cash-out and dispute lists already accept server filters used by the detail related tables.
- All amounts remain decimal strings (`NUMERIC(18,4)`); no migration was required by this remediation.

## 2026-12-29 — Financial integrity routes (schema 55, 679 core routes)

- Added four admin routes under `/internal/admin/finance/integrity/*` (`admin_ledger/integrity.rs`):
  - `GET /internal/admin/finance/integrity/summary` (`finance:read`) — persisted audit run summary, currency-separated exposure counts/totals, cutoff, freshness and completeness.
  - `GET /internal/admin/finance/integrity/findings` (`finance:read`) — paginated/filterable findings list (`status`, `severity`, `code`, `currency`, `merchantId`, `walletId`, `executionPlane`).
  - `POST /internal/admin/finance/integrity/audit` (`finance:write`) — triggers a read-only audit run (optionally persisted) and never modifies posted journals or balances.
  - `POST /internal/admin/finance/integrity/findings/:id/propose-correction` (`finance:write`) — creates a maker-checker `WALLET_RECLASSIFICATION` adjustment proposal (`source_gl_account_id != target_gl_account_id`, linked `finding_id`, `original_journal_entry_id`) without executing or auto-approving.
- `GET /internal/admin/finance/profitability` now reports audit coverage/freshness metadata (`auditRunId`, `auditCutoffAt`, `auditComplete`, `auditFresh`, `openEarningsFindings`) from persisted integrity audits rather than relying on request-time full-history scans.
- `GET /internal/admin/wallets/:id`, `GET /internal/admin/transactions/:id` (attempt Financials) and `GET /internal/admin/finance/journal-entries/:id` expose wallet posting verification and integrity payloads; `GET /internal/merchant/payments/:id` exposes merchant-safe `postingStatus` (`RECONCILIATION_PENDING` when a mismatch exists).
- Sandbox refund reserve/finalize SQL fixed in `routes/sandbox/writes.rs` (`JOIN rail_routes rr ON rr.id = pa.route_id JOIN gateways g ON g.id = rr.gateway_id`, fixing the non-existent `pa.gateway_id` column reference) and wallet top-up uses `post_wallet_adjustment_mode(..., WalletMode::Credit, ...)`.
