---
id: core.api
title: Core API Surface
status: implemented
confidence: high
last_verified: 2026-12-10
verified_against: roles-and-authorities-audit-2026-12-10
code:
  - backend-rs/bins/core-rs/src/routes/**
  - backend-rs/bins/core-rs/routes-policy.json
  - backend-rs/crates/pg-http/src/**
  - backend-rs/crates/pg-domain-auth/src/**
  - backend-rs/crates/pg-domain-gov/src/**
  - backend-rs/crates/pg-gov-exec/src/**
  - backend-rs/crates/pg-mtls/src/lib.rs
  - backend-rs/crates/pg-db/src/list_query.rs
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#16-complete-multi-service-api-surface-mapping
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#161-checkout-back-public-api-apiv1pay-apiv1inbound--forwards-to-core-back-internalcheckout
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#162-merchant-back-public-api-apiv1merchant-apiv1external--forwards-to-core-back-internalmerchant
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#163-admin-back-lan-only-api-apiv1admin--forwards-to-core-back-internaladmin
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#154-the-four-eyes-action-matrix
  - design/10-fixes/_0001_operator_cases.md
tests:
  - backend-rs/bins/core-rs/tests/shell.rs
  - backend-rs/bins/core-rs/tests/inventory_parity.rs
  - backend-rs/bins/core-rs/tests/evolution_e2e.rs
  - backend-rs/crates/pg-db/tests/golden_cursor.rs
  - backend-rs/crates/pg-gov-exec/tests/cashout_netting_live.rs
gaps:
  - Keyset pagination is implemented in `pg-db::list_query` and adopted by merchant payments/links, the AML lists, admin disputes, incidents, object-storage objects/access-logs and report-engine merchant specs; other admin lists/exports remain offset-paged.
  - There is no `/api/public` namespace; the public surface is the three edge services.
  - The route policy records `rateClass`, but the limiters are enforced by the edges, not by core.
  - A few report paths still answer `501 SERVER_PDF_NOT_CONFIGURED` when a server-rendered PDF is requested; the supported print path is client-side Paged.js.
  - Commission and velocity creation propose an approval only when the caller sets `proposeApproval: true`; the direct create path is still available to an authorised maker.
---

# Core API Surface

## 1. Purpose and scope

This part maps the Rust core's internal HTTP surface: the channel namespaces, the route families, authentication and authority behaviour, the shared list/export/summary contract, the maker-checker subjects and execution, and the checkout/inbound paths. The generated `appendices/api-route-matrix.md` is the authoritative one-row-per-route inventory.

At verification time `core-rs routes check` reports **653 mounted routes**. The registry is declared once in `routes::mounted_routes()` (modules under `bins/core-rs/src/routes/**`) and exported to `bins/core-rs/routes-policy.json`; a route cannot exist without a policy, and a policy cannot name a route the binary does not mount.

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
| Admin | `/internal/admin` | `admin-back` | 437 | session after the auth routes; 434 routes declare explicit authorities |
| Merchant | `/internal/merchant` | `merchant-back` | 126 | session, except the public auth routes and the 14 `session_or_api_token` external routes |
| Sandbox | `/internal/sandbox` | `merchant-back` or `admin-back` | 67 | session; the handler scopes the merchant from the principal |
| Checkout | `/internal/checkout` | `checkout-back` | 21 | no bearer; link key/attempt token capability |
| Internal | `/health`, `/internal/auth/jwks.json` | any valid certificate / none | 2 | none |

Only 50 routes have `authn: none` (health, channel health, admin/merchant auth entry points, JWKS and certificate verification). 589 are session-only and 14 accept a session or an API token. 106 routes require a merchant binding (`merchantScope: required`).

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
| `GET|POST /return/:attemptToken` | resolves the attempt by reference, runs the rate-limited inquiry and returns the redirect path |
| `POST /inbound/:gateway/:env/:pathToken` | raw bytes, channel/environment check, dedupe, inbox row, synchronous verification, ack template; a transient failure answers `503 Retry-After` and leaves the row for the inbox worker |
| `GET /pay/:linkKey/sandbox-accounts`, `GET/PATCH …/sandbox-accounts/:id` | Sandbox payer inspector |
| `GET …/movements`, `GET …/sandbox-inspector` | Sandbox account ledger and attempt inspector |
| `POST …/sandbox-simulate` | Sandbox-only payment outcome/QR/webhook simulation |

Checkout has no bearer auth. The attempt token/`reference` is the capability. The route never accepts amount or currency; the edges additionally reject monetary fields before forwarding.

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

The approval read model explains the request in human terms. `GET /internal/admin/approvals` hydrates `subjectContext` for the page in **one query per normalized subject type** (the same projection used by `GET /internal/admin/approvals/:id`, widened from `= $1` to `= ANY($1)`), plus per-subject fallbacks for string-keyed settings/flags and the confidential AML gate. List and detail contexts are byte-identical; the previous one-query-per-row hydration (up to the 200-row cap) is gone. `GET /internal/admin/approvals/summary` is one grouped aggregate over `(subject_type, state, mode)` (with expiry and ratification buckets), so the number of rows it reads is bounded by the number of groups, not the queue size. The context is a subject-specific projection: `USER` includes e-mail, role, status, maker/checker flags, MFA, `passwordSet`, `invitationAccepted`, invitation expiry, authority map, invited-by and timestamps; cash-out includes the merchant, amount, currency and wallet; AML, reporting, credential-set, legal-hold, shard-repair and the other modelled subjects carry their own human fields. No password hash, MFA secret, credential ciphertext or token hash is ever selected. AML case context keeps the confidential AML gate. `GET /internal/admin/users/:id` also returns `pendingApproval` (the open `USER` approval for that account, when one exists) so the console can link to the existing request instead of offering another one. The polled AML and regulatory summaries are single statements: `GET /internal/admin/aml/{screenings,cases,rules,reports}/summary` resolve their scalar counts and distributions together in one round trip (distributions through `jsonb_object_agg`) instead of 4-8 sequential queries, with the same payload and text-sorted count keys. The polled operations summaries follow the same rule: `GET /internal/admin/{disputes,adjustments,cashouts}/summary` resolves their distributions (status/state/type), per-currency roll-up, open (and executed) buckets, overdue/due-soon counts and oldest timestamps in one `UNION ALL` statement each; `GET /internal/admin/audit-logs/summary` resolves its total, 24 h and distinct-actor scalars in one statement beside the two grouped distributions (5 → 3 statements). The merchant onboarding submission resolves the four-eyes policy keys and the volume threshold from one statement (three per-key lookups before). `GET /wallets/summary` obtains the redacted view’s distinct currencies from the same counts statement (`jsonb_agg` of the distinct list), so a non-financial summary is one statement. `GET /merchants/:id/stats` reads the merchant row and its attempt status/currency distribution in one statement (money sums aggregated as text inside the jsonb payload, so no precision is lost). The join-request detail resolves the screening’s `aml_screening_matches` and the AML cases it opened in one typed `UNION ALL` statement (each arm keeps its ordering). The join-request detail reads both readiness settings (required documents, four-eyes owner threshold) and the merchant’s payout-bank flag in one statement. The join-request readiness documents and the merchant’s active beneficial owners are read in one typed `UNION ALL` statement, so a readiness evaluation costs four statements (join, settings, documents+owners, verdicts). The join-request readiness verdict (screening result, unreviewed/true matches, open AML cases and the join's approval state) is read in one statement, so a readiness evaluation costs one fewer query. The join-request four-eyes policy resolution reads the primary policy key and the legacy `OD-2` record in one statement (and the submission path reads the policy keys together with the volume threshold), via a shared multi-key settings reader. The join-request readiness computation (and the merchant KYB status recomputation) reads both its platform settings — the required-document policy and the four-eyes owner threshold — in one statement instead of two per-key lookups. Promoting a storage object to ACTIVE reads the active-lock count and their retention floors in one statement (`count(*)` + `array_agg`). Releasing a storage-object lock (dispute-attachment deletion and AML evidence release) reads the remaining lock count, the object’s presence and its retention floor in one statement. `GET /wallets/:id` reads the wallet row and its GL account (prefixed columns) in one joined statement. `GET /kyb-documents/:id` resolves the cross-merchant duplicate matches and the merchant’s open join request in one typed `UNION ALL` statement. `GET /access-tokens/summary` counts the tokens and the allow-list CIDRs in one statement (the CIDR count is a scalar subquery). `GET /users/:id` resolves its approval history and the pending activation request in one typed `UNION ALL` statement (the history arm is gated by the caller’s approval access). `GET /users/:id` resolves both audit trails (events by the user and events about the user) in one typed `UNION ALL` statement. `GET /gateways/:id` resolves the gateway versions and credential sets (with their gateway code) in one typed `UNION ALL` statement (unused columns NULL, each arm ordered as before). `GET /rails/summary` resolves the rail totals, collection-mode distribution and route-health distribution in one statement, and `GET /gateway-inquiries/summary/export` resolves its status distribution and overdue count in one statement. `GET /gateways/summary` resolves its five gateway/route distributions and the pending-version count in one `UNION ALL` statement instead of six queries. `GET /merchants/:id/summary/export` reads its four counters (pending approvals, open disputes, pending cash-outs, open AML cases) in one statement instead of four. The reconciliation summary resolves the statement-source count, the run aggregates and the item result distribution in one `UNION ALL` statement. The join-request duplicate-flag refresh also resolves the cross-merchant owner and document hash matches in one `UNION ALL` statement, and the join-request detail reads both readiness settings and the payout-bank flag in one statement. `GET /object-storage/access-logs` does the same (window total on the page, count statement only for keyset or out-of-range pages). `GET /object-storage/objects` carries the filtered total on the page itself (`count(*) OVER ()`), so a normal page costs one statement plus the locks read; a keyset-cursor page or an out-of-range page still runs the count statement, and both report the same total. `GET /object-storage/objects/:id` resolves the object’s locks and its most recent access logs in one typed `UNION ALL` statement (unused columns NULL, each arm ordered/limited as before). `GET /object-storage/summary` resolves its status distribution, namespace roll-up and six storage scalars in one `UNION ALL` statement. `GET /stats/overview` derives its effective route-health distribution and forced/conflict counters from one grouped statement and reads the oldest unprocessed inbound event with the monitor scalars, instead of streaming every route row and issuing a separate inbound query; its four period/queue distributions (attempt status/currency, approval queue by subject type, effective route health, reconciliation results) are now one typed `UNION ALL` statement with a `kind` discriminant and typed NULL columns, so a dashboard poll costs two statements (monitor scalars + groups). `GET /finance/liquidity` resolves the per-currency cash-out queue and the oldest open case in one statement, and the audit-log summary resolves its three scalars and both distributions (top-25 actions, entity buckets) in one `UNION ALL` statement. `GET /finance/profitability` (and its export) aggregates the window in SQL — totals plus per-rail, per-day and per-gateway buckets — instead of streaming every attempt row and three reference maps. The admin route summary export delegates to the same grouped, single-pass summary aggregation as `GET /routes/summary`, replacing its own full `rail_routes` scan. `DELETE /internal/admin/assets/:id` deletes the asset, releases its storage lock and writes the `ASSET_DELETED` audit row in one transaction (a second audit transaction before), so the delete and its trail commit together. Binding a domain-record lock (`bind_object`, used by dispute evidence, reconciliation uploads and catalog assets) promotes the object from the row it already read under `FOR UPDATE` (`promote_loaded`) instead of re-reading it. Promoting a storage object (`promote_object`) reads the object, then promotes it and computes the retention floor from the active locks in one statement (a `GREATEST` over the existing retention, the namespace default and `max(retention_floor_until)`, with an `EXISTS` guard that turns “no active lock” into zero rows affected and the holder-required 409) instead of a lock-count read followed by an update. Releasing an object lock (`release_object`, used by dispute attachments, catalog assets and AML evidence) counts the remaining locks and stamps the GC grace window in one statement (a data-modifying CTE gated on “no unreleased lock left”, with `GREATEST(COALESCE(retain_until, grace), grace)` preserving the retention-floor choice) instead of a count read followed by an update. The GC claim decision locks the object row and reads its state in one `SELECT … FOR UPDATE` (`GC_CLAIM_READ_SQL`) instead of a locking read followed by a plain re-read. The object-storage orphan sweep (`maintenance` job `sweep`) reads the registered keys and statuses of each bucket in one query (`known_blob_keys`) and compares them in memory (`is_orphan_blob`: an unregistered key or a `PURGED` row), instead of issuing one look-up per vault file. The object-storage maintenance GC batch (`POST /internal/admin/object-storage/maintenance` job `gc`) excludes objects with an unreleased lock in its candidate page (`GC_CANDIDATE_SQL`), so the loop no longer issues a lock-count query per candidate; the locked in-transaction re-read still guards a lock taken between the page and the purge. The merchant onboarding KYB notification path seeds its twenty code-owned `notification_templates` (five codes × two channels × two languages) with one `jsonb_to_recordset` insert as well. The merchant KYB notifications seed their twenty code-owned `notification_templates` (five codes × two channels × two languages) and the merchant lifecycle notifications their six rows with one `jsonb_to_recordset` insert each, so `ensure_templates` replaces the per-row inserts. The merchant authentication paths seed their code-owned `notification_templates` in one `jsonb_to_recordset` statement each (sixteen auth rows across the eight codes and two languages, two staff-invitation rows) instead of one insert per row. `GET /internal/admin/system/jobs`, `/system/outbox`, `/system/notifications` and `/settings/notification-templates` carry their filtered total on the page (`count(*) OVER ()`, count kept for empty pages and skipped totals). `GET /internal/admin/rails` carries its filtered total on the page (`count(*) OVER ()`, count kept for an empty page), `GET /internal/admin/rails/summary` resolves its totals, blocked count, collection-mode and route-health distributions from one `UNION ALL` statement, and `GET /internal/admin/merchants/:id/detail-changes` carries its filtered total on the page. `GET /internal/admin/wallets/:id/audit-events` and `GET /internal/admin/approvals` carry their filtered total on the page (`count(*) OVER ()`, count kept for empty pages), and `GET /internal/admin/approvals/export` carries it on the 5000-row export while still honouring `includeTotal=false`. The 5000-row exports `GET /internal/admin/{routes,disputes,adjustments,cashouts}/export` carry their filtered total on the export statement (`count(*) OVER ()` before `LIMIT`), so a truncated export still reports the true total and an empty one reports zero; the disputes/adjustments/cashouts exports keep honouring `includeTotal=false` with a zero total. `GET /internal/admin/kyb-documents/export` carries its filtered total on the 5000-row export (`count(*) OVER ()` before `LIMIT`), and the reconciliation `sources` and `runs` lists carry theirs on the page (count kept for empty pages). `GET /internal/admin/operator-cases` and `GET /internal/admin/kyb-documents` (batch 125) carry their filtered total on the page (`count(*) OVER ()` appended to the projection), keeping the count only for an empty page so the total is always present. `PUT /internal/admin/gateway-versions/:vid/rollback-version` reads the version and its rollback target in one statement (a self `LEFT JOIN`), keeping the same not-found/invalid-target errors. The sandbox reference sync (`POST /internal/admin/evolution/sandbox-sync`) reports its `rowCounts` from one statement of scalar subqueries over the allowed safe tables (a `SELECT count(*)` per table before). `GET /internal/admin/gateway-versions/:vid` reads its children in two `try_join!` waves (version/gateway reads, then the flow/route-keyed children, each keeping its empty-id guard) — measured −33…−46 % on ten representative reads (E-016). It reads the optional `gateway_settings` row through a `LEFT JOIN` on the version read (amount pipeline scale/precision/rounding and OTP resend limit), so the wizard detail no longer issues a second statement for it. A reconciliation run's items (`GET /internal/admin/reconciliation/runs/:id` and `/export`) carry their filtered total on the item page (`count(*) OVER ()` before `LIMIT`), replacing a separate count read; an empty page is zero matching rows, so no fallback is needed. The sandbox list readers (admin merchants and sync audits; Studio statement lines, wallets, applications, links, payments and tokens) carry their filtered total on the page through `BuiltListQuery::select_sql_with_total`, keeping `count_unless_skipped` only for an empty offset page and `includeTotal=false` null totals. The other Merchant 360 lists (`/wallets`, `/cashouts`, `/disputes`, `/adjustments`, `/notifications`, `/audit-events`) carry their filtered total on the page the same way, keeping `count_rows` only for empty pages so the total stays always-present. `GET /internal/admin/merchants/:id/transactions` and `/applications` carry their filtered total on the page (`count(*) OVER ()`); these merchant-360 lists always return a total, so only an empty page runs `count_rows` and the total is never null. `GET /internal/admin/merchants/:id/stats` resolves the requested-currency pending cash-out count and amount together with the open-dispute and pending-approval counters in one scalar-subquery statement (an empty wallet list matches no cash-out, so the previous zero branch is unnecessary), so the endpoint costs one fewer statement. The merchant wallet-balance helper (used by the merchant detail, Merchant 360 stats/export and the sensitive merchant edit path) reads the merchant's wallets together with each GL account’s type and live shard sum in one statement (`LEFT JOIN LATERAL`), applying the natural-sign conversion in Rust, instead of a second `live_balances` query for the same accounts. The dedicated-audit-database reader `store_page` (audit-log list and export) carries the filtered total on the page (`count(*) OVER ()`, which runs before `LIMIT`/`OFFSET`), so a non-empty page costs one statement and only an empty offset page falls back to the count. `GET /internal/admin/users/export` carries its filtered total (including the `scope` predicate) on the 5000-row export with `count(*) OVER ()` instead of a separate count. `GET /internal/admin/gateways/export` and `GET /internal/admin/rails/export` carry their filtered total on the 5000-row export (`count(*) OVER ()` before `LIMIT`) instead of a separate `count_always` read, so an empty export reports zero. `GET /internal/admin/incidents/export` carries the filtered total on its 5000-row export (`count(*) OVER ()` runs before `LIMIT`), so a truncated export reports the same total in one statement and an empty export reports zero. `GET /internal/admin/incidents` carries its filtered total (`count(*) OVER ()`) and its four global summary counters (total, open, high, postmortem due) as uncorrelated scalar subqueries on the page statement, so a normal page costs one statement instead of the separate count and summary reads; an empty page (out-of-range or no match) still runs those two reads. `GET /internal/admin/merchants/:id` reads its two queue counters for financial viewers (open disputes over the merchant's attempts, pending cash-outs) in one scalar-subquery statement instead of two. The jobs/outbox summary reads the ledger shard checkpoint aggregates and the most recently scaled GL account in one statement (scalar subqueries beside the aggregate), so its ledger block costs one round trip. The sandbox Studio overview derives both its selected-currency and whole-portfolio balances from one wallet balance read. The sandbox merchant overview folds its commission-profile reference counter into the same statement as the other seven counters (8 → 1 there). The sandbox Studio wallet detail reads the wallet/GL row and its payment/dispute counters in one statement. The sandbox merchant wallet detail reads the wallet row and its four counters (pending cash-outs, applications, links, attempts) in one statement. The sandbox Studio links summary resolves the link-state distribution, its totals and the per-currency roll-up in one `UNION ALL` statement (2 → 1). The sandbox admin merchant portfolio summary resolves the merchant status distribution and its attempts/cash-out/dispute counters in one `UNION ALL` statement (2 → 1). The sandbox Studio applications summary resolves its status distribution and both catalogue counters (links, payments) in one `UNION ALL` statement with a `kind` discriminant, so the counters survive an empty application set. The sandbox Studio wallet detail resolves its payment and dispute counters in one statement (2 → 1). The sandbox Studio overview resolves its nine counters (applications, links, active test tokens, pending cash-outs, disputes, rails, gateways, routes, commission profiles) in one statement instead of nine. The sandbox dry-run start resolves the target gateway version and its optional rail in one statement through a tested `dry_run_context` helper. The route-health credential probe resolves the gateway's verified platform credential set and its active version in one statement (2 → 1) through a shared, directly tested `probe_context` helper. The sandbox merchant wallet detail resolves its four counters (pending cash-outs, applications, links, attempts) in one statement instead of four (wallet detail: 4 → 1 for that section). The credential-check version resolver reads the gateway's still-existing active version and its newest `LIVE` version in one statement instead of the active lookup followed by the fallback. `GET /internal/admin/aml/report-schemas/:id` resolves its three usage counters (default bindings, rule bindings, outputs) in one statement instead of three. `GET /internal/admin/applications/:id` reads its access tokens and their IP allow-list entries in one statement (`array_agg` subquery) instead of two. `GET /internal/admin/join-requests/export` carries the filtered total on its 5000-row export (`count(*) OVER ()` before `LIMIT`), so a truncated export reports the same total and an empty export reports zero. `GET /internal/merchant/links` carries the filtered total on the page itself (`count(*) OVER ()`; the `applications` join is NOT NULL and unique), so a non-empty page costs one statement and only an empty offset page falls back to the count. `GET /internal/merchant/disputes` carries the filtered total on the page itself (`count(*) OVER ()`; the `payment_attempts` join is NOT NULL and unique), so a non-empty page costs one statement and only an empty offset page falls back to the count. `GET /internal/merchant/wallets` carries the filtered total on the page itself (`count(*) OVER ()`; the account/merchant joins are NOT NULL and unique), so a non-empty page costs one statement and only an empty offset page falls back to the count. `GET /internal/merchant/applications` carries the filtered total on the page itself (`count(*) OVER ()` over the `wallets` join), so a non-empty page costs one statement and only an empty offset page falls back to the count. `GET /internal/merchant/pos/terminals` carries the filtered total on the page itself (`count(*) OVER ()` over the `applications` join), so a non-empty page costs one statement and only an empty offset page falls back to the count. `GET /internal/merchant/users` carries the filtered total on the page itself (`count(*) OVER ()` on the merchant's staff rows), so a non-empty page costs one statement and only an empty offset page falls back to the count. `GET /internal/merchant/credential-sets` carries the filtered total on the page itself (`count(*) OVER ()`; the `gateways` join is NOT NULL and unique), so a non-empty page costs one statement and only an empty offset page falls back to the count. `GET /internal/merchant/tokens` carries the filtered total on the page itself (`count(*) OVER ()` over the `access_tokens` page), so a non-empty page costs one statement and only an empty offset page falls back to the count. `GET /internal/merchant/cashouts` carries the filtered total on the page itself (`count(*) OVER ()`; the `wallets` join is NOT NULL and unique), so a non-empty page costs one statement and only an empty offset page falls back to the count. `GET /internal/merchant/payments` carries the filtered total on the page itself (`count(*) OVER ()`; the `rails` join is NOT NULL and unique), so a non-empty page costs one statement and only an empty offset page falls back to the count. The reporting endpoints seed the regulatory baseline schemas behind an advisory lock; the per-seed existence check (seven `SELECT`s per request) is now one `seed_key = ANY(...)` lookup, with the insert path unchanged for genuinely missing seeds. Every Evolution admin route seeds the runtime catalogue on entry (`ensure_evolution_seeded`); the eleven `config_definitions` upserts, the thirty `worker_controls` defaults, the four `feature_flags` defaults and the nine legacy worker renames (which were an insert+delete pair each) are now five set-based statements with the same conflict clauses and delete predicate. `GET /internal/admin/transactions` carries the filtered total on the page itself (`count(*) OVER ()`); every join on the page is NOT NULL-referenced and `gateway_settings` is unique per version, so the window equals the join-free count for the same WHERE — only an empty offset page runs the count, and `includeTotal=false` still returns a null total. `GET /internal/admin/system/audit-outbox` carries the filtered total on the page itself (`count(*) OVER ()`), so a non-empty page costs one statement; only an empty offset page falls back to the count, and `includeTotal=false` still returns a null total. `GET /internal/admin/{payment-links,pos-terminals,access-tokens}` each carry the filtered total on the page itself (`count(*) OVER ()`), so a non-empty page costs one statement; only an empty offset page falls back to the count, and `includeTotal=false` still returns a null total. `GET /internal/admin/applications` carries the filtered total on the page itself (`count(*) OVER ()`), so a non-empty page costs one statement; only an empty offset page falls back to the count, and `includeTotal=false` still returns a null total. `GET /internal/admin/wallets` carries the filtered total on the page itself (`count(*) OVER ()`), so a non-empty page costs one statement; only an empty offset page falls back to the count, and `includeTotal=false` still returns a null total. `GET /internal/admin/finance/journal-entries` carries the filtered total on the page itself (`count(*) OVER ()`), so a non-empty page costs one statement; only an empty offset page falls back to the count, and `includeTotal=false` still returns a null total. `GET /internal/admin/users` carries the filtered total on the page itself (`count(*) OVER ()`), so a non-empty page costs one statement; only an empty offset page falls back to the count, and `include_total=false` callers still skip it. `GET /internal/admin/join-requests` carries the filtered total on the page itself (`count(*) OVER ()` with the same WHERE, including the keyset predicate), so a non-empty page costs one statement and only an empty page falls back to the count. `GET /internal/admin/merchants` carries the filtered total on the page itself (`count(*) OVER ()`, which sees the same WHERE including the keyset predicate), so a non-empty page costs one statement; only an empty offset page falls back to the count, and `include_total=false` exports still skip it. `GET /internal/admin/merchants/export` runs the merchant count once and sets `includeTotal=false` on every page after the first, so a 201-row export executes exactly one count statement (verified with `pg_stat_statements`). `GET /internal/admin/merchants` resolves each page's pending-approval counts and latest join request in one `UNION ALL` statement (2 → 1 per page). `GET /internal/admin/settings` reads every settings version together with the sealed field names of that key and version (`LEFT JOIN LATERAL` + `array_agg`) in one statement, and `GET /internal/admin/settings/communication/status` reads its four communication settings the same way, so neither needs a second `platform_setting_secrets` query. `GET /internal/admin/settings/summary` (the live route) uses the same single-statement shape as the export helper: a `DISTINCT ON (key)` latest-version CTE with scalar counts and a `jsonb_object_agg` scope distribution, instead of streaming every settings version. `GET /internal/admin/finance/liquidity` aggregates the cash-out queue per currency (`FILTER` counts plus the next-day demand sum) and the 90-day settlement ageing into three buckets in SQL, instead of streaming every cash-out and every successful attempt. `GET /internal/admin/merchants/summary` groups the portfolio distributions (status/kyb/risk/channel), the two KYB-review buckets and the pending-approval scalar in one statement instead of streaming every merchant row and running a second count. `GET /internal/admin/finance/journal-entries/summary` resolves its total, 24 h and unbalanced-entry scalars in one statement beside the volume distribution (4 → 2 statements). `GET /internal/admin/merchants/:id/wallets` (Merchant 360) now reads the page's live balance, shard-checkpoint sum and pending cash-out count as scalar columns on the list statement, instead of the shared wallet reader plus two set-based queries; the merchant-wide wallet load is gone, so a page costs **6 → 2 statements** for financial users and renders identical balances. The sandbox Studio wallet list resolves its four per-wallet counters (applications, links, pending cash-outs, payments) in one `UNION ALL` statement instead of four grouped queries, and the same helper feeds the wallet detail counts. The sandbox admin merchant-detail route reads its wallets together with the live shard sums and checkpoint summaries in one statement (the shared wallet-amount reader was a second round trip for the same wallet set). The shared sandbox wallet-amount reader resolves live shard sums and the checkpoint summary in one statement now (`LEFT JOIN` of the shard-total and checkpoint aggregates per account), so every sandbox screen that lists wallet balances (merchant detail, overview, Studio wallets) spends one fewer round trip. `GET /internal/sandbox/admin/merchants/:merchantId/overview` resolves its five compact counters (applications, links, attempts, cash-outs, disputes) in one scalar-subquery statement instead of five queries (7 → 3 statements with the wallet and audit reads). The sandbox Studio links and payments summaries compute their state/status distribution and their amount/use/confirmed (or charged/settled/fees/commission/net) totals in one statement each via a cross-joined `totals` CTE, with all-zero totals when the filter matches nothing (3 → 2 statements each). The sandbox Studio wallet, application and token summaries resolve their page counters (applications, links, payments, pending cash-outs; token total/active/revoked/expiring) in one scalar-subquery statement each instead of one query per counter. `GET /internal/admin/settings/checkout-support/summary` reads the latest config version plus the version count in one statement (instead of streaming every version), and the sandbox Studio overview aggregates payment counts, money totals and the 24 h sums per status in one grouped statement instead of streaming every attempt row. `GET /internal/admin/users/summary` and `GET /internal/admin/settings/summary` aggregate their staff-role/status/maker-checker counts and their keys/versions/scopes/time buckets in one grouped statement each (each was streaming every user or every settings version). `GET /internal/admin/{commission-profiles,velocity-rules}/summary` aggregate their counters and distributions in SQL (`GROUP BY calc_type, rail_code` / `scope_type, action` with `count(*) FILTER` buckets and `max(window_seconds)`), so the summaries transfer one row per group instead of every configuration row. `GET /internal/admin/merchants/:id/stats` derives the requested-currency wallet ids from the shared wallet-balance read (no duplicate wallet query) and resolves open disputes plus pending merchant approvals in one statement (8 → 6 statements). `GET /internal/admin/gateway-inquiries/summary` folds the overdue-schedule count into its status distribution (2 → 1 statement; `byStatus` still sums to `total`). `GET /internal/admin/gateways/:id/health` batches its per-route health samples and 30-day daily volumes into one statement each (`route_id = ANY(...)`), with the per-route 100-sample window applied in Rust after grouping, so a gateway with N routes costs 4 statements instead of 3 + 2N. `GET /internal/admin/routes/summary` aggregates the effective route health in SQL with the same CASE the helper applies (unexpired override wins, else computed state), so the summary counts groups instead of transferring every route row; `byHealth` and `byStatus` still sum to `total`. `GET /internal/merchant/stats/overview` reads the merchant wallets together with their shard-sum balances and per-wallet pending cash-out counts in one statement (the card sums only the selected currency's wallets) (one fewer round trip per dashboard poll; the natural-sign conversion is unchanged). `GET /internal/sandbox/admin/merchants/summary` derives the portfolio total from its status groups and resolves attempts, pending cash-outs and open disputes in one statement. `GET /internal/sandbox/admin/overview` resolves its ten sandbox catalogue/portfolio counters in one statement (12 → 3 statements with the plane row and sync audits). `GET /internal/sandbox/merchant/overview` resolves its eight Studio counters (applications, links, attempts, sandbox tokens, pending cash-outs, rails, gateways, routes) in one scalar-subquery statement beside the sync-audit page (10 → 3 statements). `GET /internal/admin/object-storage/summary` resolves its five independent storage scalars (active locks, legal holds, quarantine backlog, scrub errors/objects, total objects) in one statement beside the status and namespace roll-ups (6 → 3 statements). `GET /internal/admin/wallets/summary` folds the pending-cash-out wallet count into the wallet count statement (3 → 2 statements per request; the money-bearing per-currency balance query stays separate). The onboarding summaries also aggregate in SQL: `GET /internal/admin/join-requests/summary` and `GET /internal/admin/kyb-documents/summary` compute their status/risk/doc distributions, open-queue/SLA buckets, expiry windows and cross-merchant duplicate count in one grouped statement each instead of aggregating every row in Rust. `GET /internal/admin/stats/overview` resolves the merchant counts, UNKNOWN backlog and the join-request/AML/operator queue scalars in one statement, and aggregates the pending-approval queue by subject type in SQL (group counts, oldest, expired and emergency due) instead of transferring every pending row (11 → 6 statements per poll). `transactions/summary` folds the escalated-attempt count into the status distribution, and `reconciliation/summary` fetches the source count and every run's stats in one `UNION ALL` (the result distribution stays a second grouped query) (amounts stay typed `numeric` and are formatted by the shared `money4` path, so the payload is unchanged and `byCurrency` stays currency-sorted). Creating a merchant token with `allowedCidrs` and replacing a token's allow-list (`POST /internal/merchant/tokens`, `PUT /internal/merchant/tokens/:id/ips`) writes every CIDR with one `INSERT … SELECT … FROM unnest($1::uuid[], $4::text[])` statement instead of one insert per CIDR; the ids are generated in request order, so the stored order and the allow-list flag are unchanged. `GET /internal/admin/cashouts/:id` reads the wallet balance with the cash-out row itself (a `LEFT JOIN LATERAL` aggregate over the wallet's GL account shards, natural-sign converted in Rust), so the detail costs one statement instead of a row read followed by a balance read. `GET /internal/admin/adjustments/:id` reads the adjustment row, its journal entry, its dispute and its newest approval in one statement (a `LEFT JOIN LATERAL` on `approval_requests` ordered newest-first), so the detail costs one statement instead of two.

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
- `GET /internal/merchant/events`, `/external/events`, `/external/events/schema`, `/external/openapi.json` — merchant event catalogue and OpenAPI 3.1.
- `GET /internal/auth/jwks.json`, `POST /internal/{admin,merchant}/auth/refresh` — Ed25519 JWKS and refresh rotation.
- `GET /internal/merchant/reports/bundles/:bundleId/assets/:assetKey/signed-url` — HMAC-signed, expiring report asset URLs.

## 4. Contracts and invariants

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
| Admin | 437 |
| Merchant | 126 |
| Sandbox | 67 |
| Checkout | 21 |
| Internal | 2 |
| **Total** | **653** |

Method distribution: 344 GET, 239 POST, 29 PATCH, 28 PUT, 13 DELETE.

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

- 653 mounted routes with policy export/check and inventory parity.
- Admin, merchant, sandbox and checkout namespaces with the documented auth model.
- Session + API token v1/v2, merchant/application scoping, MFA re-check.
- Keyset-capable list contract with adoption on the F3 route set.
- Bounded/audited JSON exports and summaries.
- 27 executable approval subjects with domain checkers and atomic execution.
- Evolution config/worker/flag/policy/sandbox-sync/event/OpenAPI routes.
- Full checkout lifecycle including capture/settlement-fetch and the Sandbox inspector.

### Partial

- **Pagination adoption.** Keyset exists but the long tail of admin lists still uses offset + COUNT.
- **Rate limiting.** `rateClass` is declared; enforcement lives in the edges.
- **Report PDF.** Only the client Paged.js print path is supported; server PDF is a `501`.
- **Direct-vs-approval creation.** Commission/velocity create supports both paths; only the approval path is four-eyes.

### Missing / deferred

- A `/api/public` namespace.
- A server-side XLSX stream from the list/export routes (the portals export client-side).
- Full keyset coverage for every admin list.

### Known risks

- An export audit row is written by the route after the read; a failed audit write does not always prevent the response.
- A direct commission/velocity create bypasses the approval queue by design; the UI should steer operators to `proposeApproval`.

## 8. Verification and tests

- `bins/core-rs/tests/inventory_parity.rs` — every core/edge inventory route is mounted and the counts agree.
- `bins/core-rs/tests/shell.rs` — health, channel identity, auth and error envelope.
- `bins/core-rs/tests/evolution_e2e.rs` — Evolution config/flags/worker/policy/events routes against PostgreSQL.
- `crates/pg-db/tests/golden_cursor.rs` — cursor encoding/decoding and keyset predicates.
- `crates/pg-gov-exec/tests/cashout_netting_live.rs` — cash-out approval/execution against live PostgreSQL.
- `routes check` (663) and `cargo nextest run --workspace` are the gates.

Verified 2026-12-02: 653 routes; schema 48; 5,301 tests passed / 3 skipped / 0 failed.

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

- 2026-11-03: Initial canonical core API part written against the TypeScript tree.
- 2026-12-10: Audited and exported the 10 `/internal/admin/roles/**` and `/internal/admin/authorities/:key/holders` routes (`routes-policy.json` 663 routes), added `roleId` list filtering on `GET /internal/admin/users`, added `hasAuthority` filtering and full archive/delete diff metadata on access roles, and added `ACCESS_ROLE` / RBAC user context to approvals.
