---
id: edge.merchant
title: Merchant Edge BFF
status: partial
confidence: high
last_verified: 2026-12-28
verified_against: round4-remediation-2026-12-19
code:
  - backend-rs/bins/merchant-edge/src/**
  - backend-rs/crates/pg-edge/src/**
  - backend-rs/crates/pg-upstream/src/**
  - backend-rs/crates/pg-http/src/**
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#21-service-roles-boundaries-and-security-constraints
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#162-merchant-back-public-api-apiv1merchant--apiv1external---forwards-to-core-back-internalmerchant
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#5-host-aware-ufw-firewall--network-isolation-provisioning
tests:
  - backend-rs/bins/merchant-edge/tests/**
  - backend-rs/bins/merchant-edge/src/contract.rs
  - backend-rs/bins/merchant-edge/src/schemas.rs
  - backend-rs/bins/merchant-edge/src/validate.rs
gaps:
  - Sandbox mirror forwarding shares the normal merchant schemas/mappers; a mirrored route whose normal contract rejects a field returns the same validation error as Live instead of silently disappearing. Mirror handlers now cover Forward, TokenCreate, BulkUsers, AttachmentContent, PosStream and SignedDownload on `Plane::Sandbox`; native Sandbox Studio token creation (`POST .../sandbox/tokens`) and user bulk patch (`PATCH .../sandbox/users`) go through the validated edge token/user policy instead of raw-proxying. Provider-identity badges/filters are portal-side presentation over core fields; no merchant-edge-specific policy logic was added.
  - The edge checks the session token shape (HS256 or EdDSA, shared `pg-edge` helper) and `aud` from unsigned claims; core verifies the signature, expiry, user/merchant status, authorities, session revocation and MFA. Cookie mode captures refresh tokens and requires the session-bound `x-pg-csrf` token delivered in the readable `pg_csrf` cookie.
  - The external API validates the `pg_live_`/`pg_test_` token shape (v1 or v2) and applies per-token/IP limits; the token hash, revocation, expiry, scopes, application status and IP allowlist are enforced by core.
  - The POS SSE stream has no `Last-Event-ID` replay; a reconnect starts from the current state.
  - Sandbox Studio is served by the same binary through a wildcard route; it is not a separate process, so Sandbox isolation is enforced by the core pool/database, not by the edge process.
  - Signed report/asset downloads are unauthenticated by design and rely on the core-signed URL plus a per-address rate limit; the Sandbox mirror download reads the Sandbox pool.
  - Edge limiters use shared Redis fixed/sliding windows when configured (bounded local fallback when Redis is unavailable).
---

# Merchant Edge BFF

## 1. Purpose and scope

`merchant-edge` is the public merchant edge. One Rust/ntex process serves:

- the authenticated merchant portal under `/api/v1/merchant/*`;
- the merchant server API under `/api/v1/external/*`, authenticated by a `pg_live_`/`pg_test_` bearer token;
- the Sandbox Studio wildcard under `/api/v1/merchant/sandbox/*`;
- public read-only reports/events metadata under `/api/v1/external/*`.

It owns request validation, edge translation to the canonical core contract, upload verification, rate limiting, the public merchant API shape and mTLS forwarding to `/internal/merchant/*`. It owns no database connection, no `DATABASE_URL`, no `KMS_MASTER_KEY` and no authority decisions.

The route table has **126 routes**: the 106 rows of the generated inventory (105 API + `GET /health`) plus 20 post-retirement additions (Evolution, refunds, webhooks, reports, refresh, POS cancel, and `GET /api/v1/merchant/options/:kind` → core `/internal/merchant/options/:kind`, restored 2026-12-03 — without it the wallet-create application picker, the cash-out wallet picker and the table filters were empty). Group counts are asserted by `routes.rs`:

| Group | Count |
| :--- | ---: |
| Public (`/health`, external event schema/OpenAPI, report asset download) | 4 |
| Auth | 17 |
| Onboarding | 9 |
| Protected portal | 82 (81 forwards/raw + the sandbox wildcard) |
| External API | 14 |

## 2. Design intent (extracted and synthesized from ./design)

The design splits the merchant experience into a portal API and a server-to-server API. The portal covers registration, identity verification, login/MFA, KYB onboarding, wallets, applications, links, POS terminals and cashier screens, payments, disputes, cash-outs, API tokens, credential sets, team users, webhooks and overview statistics. The external API covers link creation/inspection/cancellation, payment lookup/refund, webhook endpoints and report execution using a long-lived merchant token.

All operations are forwarded over mTLS 1.3 with `CN=merchant-back`. The edge validates multipart KYB/evidence files for MIME type, magic bytes and size before forwarding raw bytes to core. The portal may accept decimal-string amounts when the merchant owns link creation; the edge never performs money arithmetic and core re-validates every monetary field. The external API enforces a `pg_live_`/`pg_test_` bearer token and an IP allowlist, with core as the authority.

## 3. As-built architecture

### 3.1 Process, listener and middleware

`merchant-edge` is an ntex binary (`serve`, `config validate`, `routes`):

- binds `BIND_HOST:PORT` (default `0.0.0.0:4102`; deployment overrides to `127.0.0.1`);
- plain HTTP; TLS is terminated by Nginx;
- `GET /health` returns `{status, service:"merchant-back", release, commit, uptime, implementation:"rust"}`;
- structured access logs with redacted paths (`pg_live_`/token/OTP/cookie values masked) and `x-pg-served-by`;
- security headers and an exact-origin CORS allow-list (credentials disabled);
- optional loopback Prometheus metrics via `METRICS_BIND`.

Middleware layers:

| Layer | Behaviour |
| :--- | :--- |
| Cookie session | `pg_edge::cookie_session_decision` converts `pg_merchant_session` to a bearer when cookie mode is on (unsafe methods need the session-bound `x-pg-csrf` token; refreshToken is omitted in cookie mode); login/MFA are exempt. |
| Audience | `pg_edge::require_audience` checks the token's `aud` is `payment-gateway-merchant` on protected routes; a missing/foreign audience fails closed. |
| Auth limiters | 20/15 min per address, plus per-account failure buckets with a 5× account-wide ceiling; successful logins release the failure count. |
| Portal API limiter | 300/60 s on `/api/v1/merchant/*` and onboarding. |
| External limiters | 600/60 s per client (5× the token budget) and 120/60 s per token+IP. |
| External token shape | `valid_external_token` accepts legacy v1 `pg_<plane>_<43 base64url>` and v2 `pg_<plane>_<publicId 8-32>_<secret 32-96>`; `pg_test_` pins Sandbox, `pg_live_`/configured prefix pins Live. |
| Upload preflight | `preflight_upload` checks the per-address upload budget, live session shape, merchant audience and declared `Content-Length` before the multipart parser runs. |
| Signed downloads | The unauthenticated `/reports/assets/download` route has its own per-address budget; the signed asset URLs under an authenticated report route use that route's limiter. The core-signed token is the credential. |

The edge does not verify the session HMAC; it rejects malformed tokens and wrong audiences at the edge and lets core verify the signature, expiry, user/merchant status and authorities.

### 3.2 Forwarding and translation

`forward::deliver`:

1. requires `Authorization` unless the route is public (`requireAuth: false`);
2. validates path params and query strictly;
3. validates the public body with the route schema and applies `mapper`/`bodyFrom` where the public vocabulary differs;
4. re-validates the translated body against the canonical core schema when one is configured;
5. renders the core path with URI-encoded params and scalar query values only;
6. calls the core with request id, resolved client IP, user agent and bearer token;
7. relays core's status or the declared status (201 for creates, 202 for approval submissions), preserving the error envelope and rate-limit headers.

- `contract.rs` and `schemas.rs` hold the public→core translation and strict input schemas; `validate.rs` provides the strict-schema primitives (strict objects, `unrecognized_keys`, enum/cidr/money checks). `contract.rs` has 16 unit tests covering translation of onboarding, wallets, applications, cash-outs, credential sets, POS terminals, users, commissions and token scopes. `handlers.rs`/`forward.rs` add plane-aware variants (`deliver_with_body_on_plane`, `token_create_with_plane`, `bulk_users_with_plane`, `attachment_content_with_plane`, POS stream/signed download on `Plane::Sandbox`) so mirror execution uses normal edge validation/limits and the Sandbox pool.

### 3.3 Uploads and attachments

`multipart.rs` implements a bounded multipart scanner (parts, header bytes, file size). `MAX_UPLOAD_BYTES` defaults to 10 MiB; the edge refuses an oversized declared length before reading, enforces the limit while scanning, validates the declared MIME against `UPLOAD_ALLOWED_MIME` (default PNG/JPEG/PDF), checks PNG/JPEG/PDF magic bytes and computes SHA-256. Raw bytes are forwarded with `x-upload-filename`, `x-upload-content-type`, `x-upload-sha256`, `x-upload-size` and base64url `x-upload-metadata`.

Dispute evidence and dispute attachments are forwarded as raw bytes/streams; attachment content is proxied with the streaming relay and core refuses a quarantined object.

### 3.4 Route map

Auth (`/api/v1/merchant/auth`): `POST /logout`, `/register`, `/verify-identity` (retired: core answers `410`), `/accept-invitation`, `/login`, `/refresh`, `/google/start`, `/google` (alias), `GET /google/callback`, `POST /google/exchange`, `/email/verify`, `/email/resend`, `/password/forgot`, `/password/reset`, `/mfa/verify`, `/mfa/resend`, `GET /me`. Google is available when `auth.google`/communication settings configure it; otherwise the public status disables it.

Onboarding: `GET|PUT /join-request`, `POST /join-request/withdraw`, `GET /kyb-revalidations`, `POST /kyb-documents` (multipart), `GET|POST /beneficial-owners`, `DELETE /beneficial-owners/:id`, `POST /submit`.

Portal routes (public exceptions noted):

| Area | Routes |
| :--- | :--- |
| Wallets | `GET, POST /wallets`, `GET /wallets/:id`, `/:id/balance`, `/:id/statements`, `/:id/statements/:month/export` |
| Applications | `GET, POST /applications`, `GET, PATCH /applications/:id` |
| Links | `GET, POST /links`, `GET /links/:id`, `POST /links/:id/cancel`, `GET /links/:id/attempts` |
| POS | `GET, POST /pos/terminals`, `PATCH /pos/terminals/:id`, `GET /pos/terminals/:id`, `POST /pos/terminals/:id/screens`, `GET /pos/screens/:screenCode/stream` (SSE), `POST /pos/screens/:screenCode/cancel` |
| Payments / disputes | `GET /payments`; `GET /disputes`, `GET /disputes/:id`, `POST /disputes/:id/evidence`, `GET, POST /disputes/:id/attachments`, `GET, DELETE /disputes/:id/attachments/:attachmentId` (+ `/content`) |
| Cash-outs / tokens | `GET, POST /cashouts`; `GET, POST /tokens`, `PUT /tokens/:id/ips`, `DELETE /tokens/:id` |
| Credential sets / team | `GET, POST /credential-sets`, `GET, PUT /credential-sets/:id`; `GET, POST, PATCH /users`, `PATCH /users/:id` |
| Webhooks | `GET /webhooks/event-types`, `GET, POST /webhooks/endpoints`, `PATCH /webhooks/endpoints/:id`, `POST /webhooks/endpoints/:id/rotate-secret`, `POST /webhooks/endpoints/:id/test`, `GET /webhooks/deliveries`, `POST /webhooks/deliveries/:id/redeliver`, `GET /webhooks/deliveries/:id/attempts` |
| Reports | `GET /report-engine/catalog`, `GET /report-engine/autocomplete/:sourceKey`, `POST /report-engine/catalog/:code/execute`; Studio: specs/chrome/preview/transcript/verify/usage/template clone/needs-migration; `GET /events`, `GET /reports/bundles/:bundleId/assets/:assetKey/signed-url` |
| Stats / sandbox | `GET /stats/overview`; `/sandbox/*` wildcard |
| Public | `GET /external/events/schema`, `GET /external/openapi.json`, `GET /reports/assets/download` |

External (`/api/v1/external`):

| Method | Path | Notes |
| :--- | :--- | :--- |
| GET | `/links/:key` | link inspection |
| POST | `/links` | create link (idempotency key supported) |
| POST | `/links/:key/cancel` | cancel |
| GET | `/payments/:reference` | payment lookup |
| POST | `/payments/:reference/refund` | refund by attempt reference (F1) |
| GET | `/events` | merchant event feed |
| GET | `/events/schema` | public event catalogue |
| GET | `/openapi.json` | public OpenAPI 3.1 document |
| GET, POST | `/webhooks/endpoints` | list/create |
| PATCH, DELETE | `/webhooks/endpoints/:id` | update/disable |
| POST | `/webhooks/deliveries/:id/redeliver` | redelivery |
| GET | `/reports/catalog` | report catalogue |
| POST | `/reports/:code/execute` | run report |
| GET | `/reports/bundles/:bundleId/assets/:assetKey/signed-url` | signed asset link |

Core stamps the application/merchant scope on every external route; the edge never chooses it and a client-supplied merchant id is rejected/overwritten.

### 3.5 Sandbox Studio and plane isolation

`/api/v1/merchant/sandbox/{*rest}` is the last registered route and forwards only to `SANDBOX_CORE_BACK_URLS`:

- control calls (`/overview`, `/seed-demo`, `/seed-history`, `/reset`, `/wallets/:id/*`, `/payments/:id/*`, `/disputes/:id/resolve`, `/reconciliation/*`, `/fake-rails/*`, `/webhooks/test-ping`) map to `/internal/sandbox/merchant|admin/...`;
- Studio resource lists/creates (`wallets`, `applications`, `links`, `payments`, `tokens`, `accounts`, plus the server-side `fake-rails/accounts/summary`) use the sandbox core's `/internal/merchant/*` or the Sandbox control API (same router, separate database);
- `pg_test_*` external tokens select the Sandbox pool; the client keeps one pool per URL set, so failover never crosses planes;
- `/mirror/*` is resolved through the normal merchant route table (`match_route`, params/query/body validation, mappers and authorities) and delivered with an explicit `Plane::Sandbox` (`deliver_on_plane`/plane-aware handlers); the earlier raw `/internal/merchant/*` passthrough is removed. It covers Live-parity pages, including dispute evidence (multipart), report-engine bodies (24 MB), POS SSE, token creation through the normal TTL/CIDR/scope policy, bulk users, attachment content and signed report downloads on the Sandbox pool;
- native Sandbox Studio resource writes (`tokens`, `users` bulk patch) reuse the same validated edge policies with a `Plane::Sandbox` override instead of sending raw bodies;
- an unconfigured Sandbox pool is `503 SANDBOX_NODE_UNAVAILABLE`.

### 3.6 POS stream

`GET /pos/screens/:screenCode/stream` validates the screen code, requires a bearer (or accepted cookie), acquires a per-IP stream slot, opens the core stream with `POS_STREAM_TIMEOUT_MS` and disables buffering. Client disconnect aborts the upstream call and frees the slot. The stream does not accept `Last-Event-ID`; a reconnect gets the current screen state, not missed events. `POST /pos/screens/:screenCode/cancel` cancels the screen's pending attempt.

## 4. Contracts and invariants

- All portal business routes require an `Authorization` header at the edge; validity is decided by core.
- The external API requires a `pg_live_`/`pg_test_` token shape at the edge; access-token validity, revocation, scope and source-IP allowlist are decided by core.
- Every forwarded path stays under `/internal/merchant` (or `/internal/sandbox`); core re-checks `CN=merchant-back`.
- The edge never accepts arbitrary core paths.
- Link creation accepts decimal-string amounts and ISO 4217 currencies; the edge does no arithmetic and core re-validates amount, currency and fee model.
- Uploaded KYB/evidence files are validated for MIME, magic bytes and size before the core call.
- Team/user, credential-set and token operations are forwarded with the caller's bearer token; core enforces merchant roles and maker-checker where applicable.
- List queries accept any positive `page` (no upper bound) and cap `pageSize` at 200.
- A public signed asset link is accepted only on its dedicated route; the regular report/asset routes remain session-scoped.

## 5. Configuration and deployment surface

### Environment

| Key | Default | Meaning |
| :--- | :--- | :--- |
| `NODE_ENV` | `development` | `development`/`test`/`production`. |
| `PORT` | `4102` | Listener port. |
| `BIND_HOST` | `0.0.0.0` | Bind address; deploy overrides to loopback. |
| `CORE_BACK_URL` / `CORE_BACK_URLS` | required | Live core node(s), absolute HTTPS. |
| `SANDBOX_CORE_BACK_URL(S)` | optional | Sandbox core node(s); unset = `503`. |
| `MTLS_CLIENT_CERT_PATH`, `MTLS_CLIENT_KEY_PATH`, `MTLS_CA_CERT_PATH` | required | Edge mTLS material. |
| `CORE_REQUEST_TIMEOUT_MS` | `30000` | Per-attempt timeout (1 s–300 s). |
| `CORE_TOTAL_DEADLINE_MS` | `300000` | Whole-call deadline. |
| `CORE_MAX_RESPONSE_BYTES` | `67108864` | Buffered response cap. |
| `TRUSTED_PROXY_CIDRS` | loopback | Trusted forwarded-IP peers. |
| `CORS_ALLOWED_ORIGINS` | empty | Exact origin allow-list; no credentials. |
| `MAX_JSON_BODY_BYTES` | `2097152` | JSON limit (1 KiB–10 MiB). |
| `MAX_UPLOAD_BYTES` | `10485760` | Multipart file limit (1 KiB–25 MiB). |
| `UPLOAD_ALLOWED_MIME` | `image/png,image/jpeg,application/pdf` | Allowed upload types. |
| `UPLOAD_RATE_LIMIT_MAX` | `10` | Uploads per API window. |
| `PG_LIVE_TOKEN_PREFIX` | `pg_live_` | Live external token prefix (4–32 chars). |
| `AUTH_RATE_LIMIT_MAX` / `_WINDOW_MS` | `20` / `900000` | Auth limiter for the credential routes (login, MFA, password). `GET /auth/me` is a session read on every page load and uses the general portal limiter instead (2026-12-03). |
| `API_RATE_LIMIT_MAX` / `_WINDOW_MS` | `300` / `60000` | Portal/onboarding limiter. |
| `EXTERNAL_RATE_LIMIT_MAX` / `_WINDOW_MS` | `120` / `60000` | External token limiter. |
| `TOKEN_DEFAULT_TTL_DAYS` / `TOKEN_MAX_TTL_DAYS` / `TOKEN_MAX_SCOPES` | `90` / `365` / `20` | Token create policy. |
| `SESSION_COOKIE_MODE` / `SESSION_COOKIE_SECURE` | `false` / `true` | Cookie mode and Secure flag. |
| `MAX_STREAMS_PER_IP` | `5` | Concurrent SSE streams per address. |
| `POS_STREAM_TIMEOUT_MS` | `900000` | POS stream timeout. |

The report-engine mirror body uses a 24 MB JSON budget selected by the same path regex as the TypeScript edge (`/api/v1/merchant/sandbox/mirror/report-engine(/|$)`).

### Deployment

The deployment path (`pgctl local up`/service install) writes `BIND_HOST=127.0.0.1`, `PG_LIVE_TOKEN_PREFIX`, both core pools, mTLS paths and the edge credential set; `pg-deploy-plan` renders the Nginx vhost and unit. The merchant vhost proxies `/api/` to the loopback port, sizes `client_max_body_size` for KYB uploads and disables buffering on the POS stream. The edge unit never receives a database URL or KMS key.

## 6. Operational usage

```bash
cd backend-rs
cargo run -p merchant-edge -- config validate
cargo run -p merchant-edge -- serve
cargo run -p merchant-edge -- routes
cargo test -p merchant-edge
cargo clippy -p merchant-edge --all-targets -- -D warnings
```

- Public reachability is `https://merchant.<domain>/api`; the backend port stays loopback-only.
- For POS issues, verify the Nginx stream route disables buffering and its read timeout exceeds `POS_STREAM_TIMEOUT_MS`.
- For upload failures, check `UPLOAD_ALLOWED_MIME`, magic bytes, `MAX_UPLOAD_BYTES` and the core-side object-storage limits.
- For external API `401`, the edge did not see a well-formed `pg_live_`/`pg_test_` token; a core rejection means invalid/revoked token or IP.
- Google sign-in is disabled unless the communication `auth.google` settings are complete.

## 7. Status and deviations

### Implemented

- Two-audience routing with separate limiters, token shape checks and plane selection.
- Full portal, onboarding, external, webhook, report and sandbox route surface.
- Strict public schemas, canonical body translation and re-validation.
- MIME/magic-byte/size validation and hashed raw upload forwarding.
- mTLS pool, retries, trace/identity headers and channel confinement.
- POS SSE with per-IP slots and client-disconnect abort.
- Sandbox wildcard/mirror with fail-closed plane selection.
- Signed report/asset download route.

### Partial

- Portal authentication is a shape/audience check at the edge; all signature, expiry, status and authority enforcement is in core.
- External token validation is a shape check; core owns the hash, revocation and allowlist.
- POS SSE has no replay/resume.
- Platform-wide merchant reporting policy (enabled/assets) is enforced in core, not the edge.

### Missing / deferred

- Edge-side revocation/MFA cache (deliberately avoided).
- Per-route merchant role guards at the edge.
- SSE resume for POS.

### Known risks

- The edge accepts any structurally valid bearer on protected portal routes; core is the only authentication authority, so an edge-only deployment must never be exposed without core.
- `pg_test_`/`pg_live_` prefix selection is not a credential; log redaction must remain in place.
- The Sandbox Studio wildcard is broad; the core plane fence and database separation are the isolation boundary, not the edge process.
- Public signed asset links are bearer-like URLs; they are rate-limited but must remain short-lived and unlogged.

## 8. Verification and tests

```bash
cd backend-rs
cargo test -p merchant-edge
cargo clippy -p merchant-edge --all-targets -- -D warnings
```

Key suites:

- `tests/inventory.rs`: every inventory route registered, only the documented Sandbox wildcard plus eighteen named post-inventory additions are extra, and the 125/124 counts.
- `tests/core_forwarding.rs`: auth/onboarding translation, applications re-validation, users bulk patch, credential sets, cash-outs, POS terminals, dispute evidence, deep pagination, report engine/studio routes, webhook routes, KYB raw upload and health — all against a recording fake core.
- `tests/security_and_sandbox.rs`: external token shapes, token-create policy, unauthenticated/malformed/oversized upload refusal, magic bytes, upload budget, website/cash-out idempotency, header spoofing, CORS, logout/cookie/CSRF, audience refusal, rate-limit headers, sandbox control/mirror/plane selection (including token create/bulk/attachment/POS/signed download), POS stream relay and per-address stream limits.
- 2026-12-17 campaign closure: `merchant-edge` suites pass (mirror raw/upload/local handlers, plane-aware guard, token/BulkUsers/attachment/POS/signed downloads); admin-edge 152, merchant/checkout-edge suites pass; integrated fresh-PG18 + Redis workspace suite is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored).
- `tests/mtls_handshake.rs` + `tests/client_build.rs`: real TLS 1.3 mTLS against an in-test core, CA rejection, startup material validation, Sandbox plane reporting.
- `tests/http_server.rs`: real HTTP stack, health headers, the `NOT_FOUND` envelope and login.
- In-file tests: `app.rs` (cookie/audience, per-address budgets, signed download routes), `contract.rs` (16), `schemas.rs`/`validate.rs` (25), `routes.rs` (11), `access_log.rs` (10), `http.rs` (9), `multipart.rs`/`limits.rs`/`config.rs`/`error.rs`/`handlers.rs`/`server.rs`/`upstream.rs` (single-digit each).

## 9. Source references

### Design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` section 2.1, service boundaries.
- `design/01-platform-architecture/payment_gateway_final_design-v5.md` section 16.2, merchant API surface.
- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` section 5, firewall policy.
- Edge contracts are documented in this part; the historical Rust port contract reference was removed in the 2026-12-23 R8 cleanup.

### Code paths

- `backend-rs/bins/merchant-edge/src/main.rs`, `lib.rs`, `server.rs` — binary, listener, readiness.
- `backend-rs/bins/merchant-edge/src/routes.rs` — 126-route table.
- `backend-rs/bins/merchant-edge/src/{schemas,contract,validate}.rs` — input and translation.
- `backend-rs/bins/merchant-edge/src/{app,handlers,forward,upstream,multipart}.rs` — pipeline, forwarding, transport, uploads.
- `backend-rs/bins/merchant-edge/src/{access_log,limits,config,error,http}.rs`.
- `backend-rs/crates/pg-upstream/**`, `backend-rs/crates/pg-edge/**` — shared rules.

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-12-19 (round-4 remediation): account/ceiling shared limiter undo carries the Redis fixed-window epoch so a late successful request cannot decrement a newer window; local hits never carry a shared undo token.

- 2026-11-03: initial canonical part (TypeScript `merchant-back`).
- 2026-12-02: rewritten for `merchant-edge` (Rust/ntex): 125-route table, strict Rust schemas/contract, shared `pg-upstream` client, external v2 tokens, POS cancel/stream, webhook/report/Evolution/sandbox routes, real Rust tests and current gaps.
- 2026-12-17 (audit remediation): plane-aware mirror handlers (Forward/TokenCreate/BulkUsers/AttachmentContent/PosStream/SignedDownload) routed through normal validation/limits to the Sandbox pool; native Sandbox Studio token/user writes reuse edge policy instead of raw proxying; HS256/EdDSA token-shape check via shared `pg-edge`; cookie/CSRF exact exemptions; session-bound CSRF tokens; shared Redis limiters with bounded local fallback.

## 2026-12-27 Payment link options

Merchant options accept `link-rails` with an `applicationId` query. The sandbox proxy forwards the same lookup to sandbox core.

## 2026-12-28 Payment link redirectUrl parity

`link_create_schema()` (shared with `external_link_create_schema()`) and `core_link_create_schema()` now accept optional `redirectUrl` (string, max 1000 characters), forwarding it to `core-rs` where URL format and fail-closed `redirectDomainAllowlist` enforcement run identically to Sandbox Studio.
