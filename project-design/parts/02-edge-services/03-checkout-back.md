---
id: edge.checkout
title: Checkout Edge BFF
status: partial
confidence: high
last_verified: 2026-12-28
verified_against: round3-remediation-2026-12-18
code:
  - backend-rs/bins/checkout-edge/src/**
  - backend-rs/crates/pg-edge/src/**
  - backend-rs/crates/pg-upstream/src/**
  - backend-rs/crates/pg-http/src/**
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#21-service-roles-boundaries-and-security-constraints
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#161-checkout-back-public-api-apiv1pay--apiv1inbound---forwards-to-core-back-internalcheckout
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#62-edge-to-core-mtls-upstream-load-balancer--health-failover-admin-back-merchant-back-checkout-back
tests:
  - backend-rs/bins/checkout-edge/tests/**
  - backend-rs/bins/checkout-edge/src/routes.rs
  - backend-rs/bins/checkout-edge/src/validation.rs
gaps:
  - Provider-identity/test-mode fields are projected from the pay summary from per-rail provider metadata and the server-gated inspector; official provider sandbox integrations do not receive Fake Rails emulator tools. No live E2E for an official sandbox provider checkout is recorded (BLOCKED_EXTERNAL).
  - Established SSE streams are not resumed at the edge; checkout forwards `Last-Event-ID` into the core ring buffer but a broken connection must reconnect.
  - Inbound webhooks are acknowledged after core verification by default; the `202 Accepted` fast path is gated by the evaluated `async_inbound_v2` feature flag and worker; a caller `x-pg-ack-mode: async` header does not bypass a disabled flag.
  - The return handler trusts core's response only for display and never verifies the attempt itself; it tries Live first and retries on Sandbox only on a `404 PAYMENT_ATTEMPT_NOT_FOUND` when a Sandbox pool is configured. `?format=json` returns the core payload without a redirect; plain returns `302` to the configured front base/status path.
  - The edge exposes no authenticated operational route; all pay/return/inbound routes are anonymous by design.
  - The capture route is a checkout-channel core route; the staff settlement-fetch inquiry lives on the admin channel (`/internal/admin/checkout/...`) and the payer edge never exposes it.
  - Edge limiters use shared Redis windows when configured (bounded process-local fallback); stream handshake retry covers establishment only.
---

# Checkout Edge BFF

## Checkout window lifecycle

Checkout cancel validation forwards `windowEvent` only for `OPEN` and `CLOSE` with a valid `idempotencyKey`. Core scopes the attempt to the supplied payment link and enforces eligibility.

## 1. Purpose and scope

`checkout-edge` is the public checkout and inbound-webhook edge. It serves anonymous payers and external payment gateways:

- payer link resolution and attempt lifecycle under `/api/v1/pay/*`;
- the checkout status SSE stream with `Last-Event-ID` pass-through;
- browser return handling under `/api/v1/return/*`;
- raw inbound gateway webhooks under `/api/v1/inbound/:gateway/:env/:pathToken`;
- public Academy certificate verification under `/api/v1/verify/certificate/:publicId`;
- Sandbox-only payer inspector/account routes.

It owns edge schema validation, the zero-monetary-field assertion, raw webhook capture, header allowlisting, environment translation, client IP propagation, rate limiting, redirect construction and mTLS forwarding to `/internal/checkout/*`. It owns no database, no session, no money resolution and no gateway signature verification.

The route table has **20 method+path entries**: the 19 rows of the generated inventory plus `POST /api/v1/pay/:linkKey/logs/:attemptId/capture` (F1). Internally they map to 19 route variants (GET/POST return share one variant). Every route is implemented; an unknown path is the stable `404 NOT_FOUND` envelope, never a 501.

## 2. Design intent (extracted and synthesized from ./design)

The checkout edge is deliberately read/execute-only. A payer can select a rail and submit form data, but can never create a link, change a link or supply an amount or currency. `core-rs` resolves money from `payment_links` by `linkKey`.

Inbound webhooks are treated as untrusted. The design calls for capturing the raw bytes and headers, forwarding them unchanged to the core inbox, and returning the gateway's configured ack quickly. Core verifies the signature, IP allowlist and replay window. The return URL is an untrusted browser hint; core inspects the attempt and the edge redirects to the receipt page.

## 3. As-built architecture

### 3.1 Process, mount order and pipeline

`checkout-edge` is an ntex binary (`serve`, `config validate`):

- binds `BIND_HOST:PORT` (default `0.0.0.0:4103`; deployment overrides to `127.0.0.1`);
- plain HTTP; TLS and public ports are owned by Nginx;
- `GET /health` returns `{status, service:"checkout-back", release, commit, uptime, implementation:"rust"}`;
- security headers and exact-origin CORS (no credentials by default);
- structured access logs with link keys, attempt tokens, `/logs/` ids, inbound path tokens and certificate ids redacted;
- optional loopback Prometheus metrics.

Pipeline order, matching the retired TypeScript app:

1. security headers → CORS → request id → request log;
2. `GET /health` (HEAD served by GET);
3. inbound mount (`/api/v1/inbound`) before any JSON parser: method guard (GET/HEAD/POST, `405` with `Allow`) → per-client limiter → per-channel limiter → inflated raw body (1 MiB default; gzip/deflate/zstd/brotli) → parameter validation → core;
4. pay limiter (120/60 s) for every path under `/api/v1/pay`, **before the body is parsed**;
5. global JSON (1 MiB) and urlencoded parsers;
6. the API router, then `404 NOT_FOUND`.

### 3.2 Payer routes and monetary guard

The payer routes call the core directly (no generic forwarder). All of them are anonymous; the link key, attempt id/token, OTP and idempotency key are the only capabilities, and core validates each against database state.

`monetary.rs` ports `assertNoMonetaryFields`: 19 forbidden names (`amount`, `amountMinor`, `currency`, `total`, `fee`, `commission`, `price`, `netAmount`, `grossAmount`, `debitAmount`, `creditAmount`, …), normalized by lowercasing and dropping non-alphanumerics, scanned at any depth (max 8, 2 000 nodes). A hit is `400 AMOUNT_NOT_ACCEPTED` with `details.field` as the dotted path.

The guard runs on `initiate`, `confirm`, `resend`, `cancel`, `capture` and `client-event`. The client-event path is special: a widget `postMessage` carries the gateway's own view in `payload` (`{reference, amount, status}`), which the payer never sets and core ignores (the client event re-inquires the gateway). The guard therefore removes the top-level `payload` object before scanning; top-level monetary keys are still refused. The F3 fix also cleared the `fake-rails:cancel` alias, which previously fell through as an invalid enum.

The Sandbox inspector/account routes are the deliberate exception: they operate only on `sbx_` link keys and forward to the Sandbox plane, where a tester may set test-account balances and simulate actions. A non-`sbx_` key is `403`. The pay summary now carries explicit `executionPlane`, `provider` (`providerSource`/`providerEnvironment`), `testMode` and `sandboxInspectorEnabled`; the checkout SPA renders the inspector only when the server grants the capability and the provider is not official. Core inbound verification additionally checks `confirmation_channels.execution_plane` against the core plane and the `:env` segment (`INBOUND_PLANE_MISMATCH`), so a Sandbox channel callback cannot authenticate against Live through the edge.

### 3.3 Validation and client events

`validation.rs` ports the public schemas:

- link key 6–64 token characters; attempt id 6–64; attempt token 8–256; account id 1–128; certificate `publicId` 16–64;
- rail code 1–64; OTP `^\d{4,8}$`; idempotency key 8–128 of `[A-Za-z0-9_.:-]`;
- `formData` string ≤512 / number / boolean / null, keys ≤128; evidence keys ≤64;
- strict objects reject unknown keys with `unrecognized_keys`;
- failures are `400 VALIDATION_FAILED` with `{code, path, message}` and the dotted path.

Client-event aliases are normalized to `completeCallback`, `errorCallback`, `widgetEvent`, `returnHint`. Aliases include the camel/upper forms (`COMPLETE_CALLBACK`, `ERROR_CALLBACK`), widget forms (`WIDGET_READY`, `WIDGET_CLOSED`), kebab/colon forms and the Fake Rails bridge events:

```text
fake-rails:complete, fake-rails:payment_succeeded, fake-rails:succeeded  -> completeCallback
fake-rails:error, fake-rails:failed, fake-rails:cancel, fake-rails:cancelled -> errorCallback
fake-rails:ready, fake-rails:resized, fake-rails:state -> widgetEvent
returnHint -> returnHint
```

`capture` accepts an optional `attemptToken` and idempotency key and posts to the checkout core capture route. `initiate` returns 201; the other payer mutations return core's JSON.

### 3.4 Inbound webhooks

`inbound.rs` ports:

- `FORWARDABLE_HEADERS` — exactly `content-type`, `user-agent`, `x-signature`, `x-gateway-signature`, `x-hub-signature-256`, `x-moomalat-signature`, `x-timestamp`, `x-nonce`. `content-length` is deliberately absent because the body is forwarded after inflation, so the original length would no longer describe the bytes written (request-smuggling fix).
- Environment translation: `sandbox|test|uat` → `SANDBOX`; `live|production` → `LIVE`; anything else is `400 INBOUND_ENVIRONMENT_INVALID`.
- Limiter keys: a coarse per-address ceiling (`INBOUND_RATE_LIMIT_MAX * 5`) and a per-channel key `client|channel-digest`, where the digest covers gateway/environment/token.
- Public error vocabulary: `400/415/422 → INBOUND_REJECTED`, `401/403/404/410 → INBOUND_NOT_FOUND`, `409 → INBOUND_CONFLICT`, `413/429 → PAYLOAD_TOO_LARGE`/`RATE_LIMITED`, everything else `INBOUND_UNAVAILABLE`.

The edge preserves the raw bytes (after content-encoding inflation) and only sends allowlisted headers plus identity headers. Core stores/verifies the event, resolves the channel and attempt, performs synchronous signature/replay/IP verification and returns the channel ack. When the evaluated `async_inbound_v2` feature flag is enabled, core queues the raw bytes in `inbound_events_v2` and answers `202`; the edge relays that status. A caller `x-pg-ack-mode: async` header cannot override a disabled flag.

### 3.5 Return, certificate and SSE

- `GET|POST /api/v1/return/:attemptToken`: validates the token, calls core (`GET` with the single-valued query, or `POST {hint:"browser_return"}`). With `?format=json` it returns the core JSON payload directly (core status/envelope, `content-type: application/json`, no redirect) for both success and error responses; the checkout status page uses this mode. Without `format=json` it `302` redirects to `CHECKOUT_FRONT_BASE_URL + CHECKOUT_FRONT_STATUS_PATH` with `attempt_token` and an optional `reference`. The redirect base/path come only from configuration; `CHECKOUT_FRONT_BASE_URL` is rendered by `pg-deploy-plan::service_env` from the shared `checkout_front_base_url` rule (explicit `CHECKOUT_PUBLIC_BASE_URL` override → `checkout.public_host` in TLS/staging/production → planned checkout listener; local development with `deploy/deploy.local.env` yields `http://127.0.0.1:8083`). The edge tries the Live pool first; only a `404 PAYMENT_ATTEMPT_NOT_FOUND` from core with a configured Sandbox pool retries the same call on `Plane::Sandbox`, so a Sandbox attempt return no longer 404s while no Sandbox token is ever accepted by Live. Tests: `return_format_json_returns_the_core_payload_without_redirect`, `return_redirect_uses_configured_front_base`.
- `GET /api/v1/verify/certificate/:publicId`: rate-limited by the payer budget with a separate `certificate` bucket, calls core's checkout certificate route, returns `cache-control: no-store` and only the public projection.
- `GET /api/v1/pay/:linkKey/logs/:attemptId/status`: opens the core SSE stream with a 10-minute deadline; acquires a per-IP slot (`MAX_STREAMS_PER_IP`, default 5); forwards an inbound `Last-Event-ID`; relays `text/event-stream`, `no-cache, no-transform`, `keep-alive` and `x-accel-buffering: no`. Core's `SseRingBuffer` replays up to 15 minutes / 256 frames for the attempt. An upstream 4xx/5xx handshake is buffered (bounded) and mapped to the normal error envelope.

## 4. Contracts and invariants

- No payer schema accepts `amount`, `currency` or any normalized monetary field; the recursive assertion rejects nested occurrences before forwarding.
- The payer can submit only link key, rail code, sub-mode, form data, idempotency key, OTP, capture token and untrusted client-event hints.
- The edge never resolves money, fees or currency; core reads the authoritative link.
- Inbound bodies are forwarded byte-for-byte after inflation; the edge must not re-encode JSON/forms.
- Only allowlisted inbound headers cross the boundary; `authorization`, `cookie` and arbitrary `x-*` headers are dropped.
- Core is the only place where gateway signatures, replay windows, IP allowlists and channel/environment bindings are verified.
- The return redirect destination comes only from configured values, not from client input.
- SSE responses disable buffering; Nginx sets `proxy_buffering off` for the status route.
- The public certificate verifier accepts only an opaque `publicId`, forwards no session/body/payer data and never exposes a user UUID.
- Sandbox inspector/account/simulate routes require a `sbx_` link key and use only the Sandbox pool.

## 5. Configuration and deployment surface

### Environment

| Key | Default | Meaning |
| :--- | :--- | :--- |
| `NODE_ENV` | `development` | `development`/`test`/`production`. |
| `PORT` | `4103` | Listener port. |
| `BIND_HOST` | `0.0.0.0` | Bind address; deploy overrides to loopback. |
| `CORE_BACK_URL` / `CORE_BACK_URLS` | required | Live core node(s), absolute HTTPS. |
| `SANDBOX_CORE_BACK_URL(S)` | optional | Sandbox core node(s); unset = `503`. |
| `MTLS_CLIENT_CERT_PATH`, `MTLS_CLIENT_KEY_PATH`, `MTLS_CA_CERT_PATH` | required | Edge mTLS material. |
| `CORE_REQUEST_TIMEOUT_MS` | `30000` | Per-attempt timeout (1 s–300 s). |
| `CORE_TOTAL_DEADLINE_MS` | `300000` | Whole-call deadline. |
| `CORE_MAX_RESPONSE_BYTES` | `67108864` | Buffered response / error-body cap. |
| `TRUSTED_PROXY_CIDRS` | loopback | Trusted forwarded-IP peers. |
| `CORS_ALLOWED_ORIGINS` | empty | Exact origin allow-list; no credentials. |
| `MAX_STREAMS_PER_IP` | `5` | Concurrent status streams per address. |
| `MAX_JSON_BODY_BYTES` | `1048576` | JSON limit. |
| `MAX_INBOUND_BODY_BYTES` | `1048576` | Inflated webhook limit. |
| `CHECKOUT_FRONT_BASE_URL` | `http://localhost:5103` when unset | Return redirect base (http/https); deployments render it from the shared `checkout_front_base_url` rule (local `http://127.0.0.1:8083`, explicit `CHECKOUT_PUBLIC_BASE_URL` override or public host in TLS/staging/production). |
| `CHECKOUT_FRONT_STATUS_PATH` | `/pay/status` | Return redirect path. |
| `PAY_RATE_LIMIT_MAX` / `_WINDOW_MS` | `120` / `60000` | Pay and return limiter. |
| `INBOUND_RATE_LIMIT_MAX` / `_WINDOW_MS` | `600` / `60000` | Inbound limiter. |

### Deployment

The deployment path (`pgctl local up`/service install) writes `BIND_HOST=127.0.0.1`, `CHECKOUT_FRONT_BASE_URL=https://<checkout domain>`, `CHECKOUT_FRONT_STATUS_PATH=/pay/status`, both core pools and mTLS paths; `pg-deploy-plan` renders the Nginx vhost and unit. The checkout vhost proxies `/api/` to the loopback port, disables buffering for the status route and sizes `client_max_body_size` for the inbound limit. The edge unit has no database or KMS secret.

## 6. Operational usage

```bash
cd backend-rs
cargo run -p checkout-edge -- config validate
cargo run -p checkout-edge -- serve
cargo test -p checkout-edge
cargo clippy -p checkout-edge --all-targets -- -D warnings
```

- Public reachability is `https://pay.<domain>/api`; port 4103 stays loopback-only.
- To test a webhook locally, send the exact gateway bytes and signature headers to the inbound route; the edge preserves bytes and allowlisted headers.
- A gateway retry is expected after a non-2xx response. Dedupe is core's `channel.id + SHA-256(rawBody)`/inbound claim; the edge does not dedupe.
- For SSE problems, check Nginx buffering, the core 10-minute deadline and the ring-buffer window; the edge does not send its own keepalive comments.
- For a redirect loop, verify `CHECKOUT_FRONT_BASE_URL` and `CHECKOUT_FRONT_STATUS_PATH`.

## 7. Status and deviations

### Implemented

- Public pay, capture, return, SSE, inbound and certificate routes.
- Zero-monetary-field assertion with nested scanning and the client-event/gateway-payload exemption.
- Raw inbound capture with byte preservation, inflation and strict header allowlist.
- Environment and client-event vocabulary translation (including Fake Rails bridge events).
- Core pool, retries, trace/identity headers and channel confinement.
- Per-route rate limits and per-IP stream slots.
- `Last-Event-ID` forwarding to the core ring buffer.
- Sandbox-only inspector/account/simulate routes with `sbx_` gating.
- Browser redirect to the configured receipt page.

### Partial

- Inbound webhooks are verified synchronously by default; the `202 Accepted` fast path requires the evaluated `async_inbound_v2` feature flag and the v2 drain worker; the caller `x-pg-ack-mode: async` header cannot override a disabled flag.
- SSE replay exists in core; a broken edge stream still requires a client reconnect.
- The edge's stream handshake retry covers establishment only.

### Missing / deferred

- Edge-side operational/diagnostic routes.
- Signature pre-validation at the edge (intentionally left to core).
- A local fallback ack (the edge never fabricates one).

### Known risks

- The 10 s inbound call timeout can return `504 CORE_TIMEOUT` while core continues writing/processing; the gateway may retry and core dedupe should suppress duplicate effects.
- Synchronous verification puts crypto/IP/replay work on the webhook request path; a slow verification consumes the gateway's timeout budget.
- If the core ack status/body is misconfigured, the edge relays it; there is no fallback.
- The return handler surfaces a core error as an error, not a redirect with an error state.
- `CHECKOUT_FRONT_BASE_URL` accepts HTTP or HTTPS; production should use HTTPS.
- Changing checkout configuration requires a redeploy because the values are read at boot.

## 8. Verification and tests

```bash
cd backend-rs
cargo test -p checkout-edge
cargo clippy -p checkout-edge --all-targets -- -D warnings
```

Key suites:

- `tests/checkout_zero_trust.rs` (19): amount/currency rejection at initiate/confirm/resend/cancel, nested `formData`, compliant forwarding, unknown fields, link resolution, SSE without buffering, raw webhook bytes, environment aliases, header allowlist, legacy client-event aliases, unknown routes, stable error envelope.
- `tests/core_internal_client.rs` (23): pool URL rules, least-in-flight/round-robin, connection/timeout failover, no failover on 4xx, 502/503 replay for reads, non-idempotent POST rules, PUT/DELETE not replayed after send, connect-phase retry, idempotency-key replay, core 5xx never ejecting, half-open recovery, `CORE_UNAVAILABLE`, framing/content-length hygiene, path confinement and header validation. The `Last-Event-ID` pass-through is implemented in `service.rs` but not yet covered by an automated test.
- `tests/security_regressions.rs` (15) and `tests/transport_edge_cases.rs` (20): inbound limits/encodings, header smuggling, redaction, timeout/cancel and streaming edge cases.
- `tests/sandbox_checkout_forward.rs` (10): `sbx_` gating, Sandbox pool routing, create/patch/simulate payloads.
- `tests/exhaustive_matrix.rs` (10): route/method matrix and status mapping.
- `tests/certificate_and_return.rs` (7): public id validation/encoding/rate limit, GET/POST return and redirect.
- `tests/routes_served.rs` (4) and `src/routes.rs` (10 in-file tests): route table, method matching, OPTIONS/HEAD and capture.
- `src/validation.rs` (11) and `src/body.rs` (5): schemas, client-event aliases, inflation limits.

The suites use a deterministic fake core and need no PostgreSQL/Redis; `scripts/codespaces-smoke.ts` and `tests/e2e/exhaustive/full-platform-lifecycle-journeys.spec.ts` cover the live stack when enabled.

## 9. Source references

### Design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` section 2.1, checkout boundary.
- `design/01-platform-architecture/payment_gateway_final_design-v5.md` section 16.1, checkout API surface.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` section 6.2, pool behaviour.
- Checkout contracts are documented in this part; the historical Rust port contract reference was removed in the 2026-12-23 R8 cleanup.

### Code paths

- `backend-rs/bins/checkout-edge/src/main.rs`, `server.rs`, `lib.rs` — binary/listener.
- `backend-rs/bins/checkout-edge/src/routes.rs` — 20-entry route table.
- `backend-rs/bins/checkout-edge/src/service.rs` — pipeline, forwarding, streams, return/certificate.
- `backend-rs/bins/checkout-edge/src/{validation,monetary,inbound,body}.rs` — schemas, monetary guard, inbound translation, inflation.
- `backend-rs/bins/checkout-edge/src/{core,config,error,logging}.rs` — transport, environment, errors, redaction.
- `backend-rs/crates/pg-upstream/**`, `backend-rs/crates/pg-edge/src/{sse,sse_v2}.rs`.

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-11-03: initial canonical part (TypeScript `checkout-back`).
- 2026-12-02: rewritten for `checkout-edge` (Rust/ntex): 20-entry route table including capture, client-event monetary exemption and Fake Rails aliases, `Last-Event-ID` forwarding, raw/inflated inbound handling, real Rust tests and current gaps.

## Campaign v2 (2026-12-08)

- A retryable 502-504 `Live` body is capped at `max_response_bytes`; a core node or upstream
  returning an endless chunked body can no longer grow the edge without bound before failover.

- 2026-12-17: Pay-summary provider/plane/test-mode/sandboxInspector capability fields (per-rail provider identity), server-gated inspector, and channel execution-plane enforcement relayed from core (edge route table unchanged in count); return handler falls back from Live to Sandbox only on `404 PAYMENT_ATTEMPT_NOT_FOUND` when a Sandbox pool exists; HS256/EdDSA session shape via shared `pg-edge`; shared Redis-backed edge limiter with bounded local fallback (the inbound `x-pg-ack-mode` header no longer bypasses the flag).
- 2026-12-23 (UAT redesign): checkout return `?format=json` contract, `CHECKOUT_FRONT_BASE_URL` derivation (`http://127.0.0.1:8083` locally) and status-page JSON flow; edge guards unchanged.
