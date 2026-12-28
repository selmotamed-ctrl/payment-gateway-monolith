<!-- GENERATED FILE. Edit project-design/parts/** instead. Do not hand-edit this file. -->

# merchant-edge blueprint

Generated from: `edge.shared`, `edge.merchant`.

## Shared Core Upstream Client

> Status: `implemented` · Last verified: 2026-12-18

## 1. Purpose and scope

This part documents the edge-to-core transport used by `admin-edge`, `merchant-edge` and `checkout-edge`. It owns the mTLS client, the `CORE_BACK_URLS`/`SANDBOX_CORE_BACK_URLS` node pools, node selection, passive failure detection, retry classification, request identity and trace headers, the `x-pg-min-lsn` consistency hint, path/channel confinement, core error mapping, the SSE stream proxy and the limits (`CORE_REQUEST_TIMEOUT_MS`, `CORE_TOTAL_DEADLINE_MS`, `CORE_MAX_RESPONSE_BYTES`).

It does not own authorization or business validation. `core-rs` remains authoritative for token verification, authorities, maker-checker, amount resolution, idempotency and channel-bound client-certificate checks. The client only guarantees that a request reaches an allowed core channel over an authenticated TLS 1.3 connection.

Unlike the retired TypeScript edges, the client is one shared crate rather than three copies:

- `backend-rs/crates/pg-upstream` — pool, node health, attempt loop, retry policy, path/header rules, limits, consistency and errors.
- `backend-rs/crates/pg-edge` — cross-edge helpers: client-IP resolution, session cookies, header safety, upload limits/multipart scanning, SSE/sse-v2, rate-limit headers, OpenAPI/event catalogue, relay/CORS.
- Each binary owns only its socket executor: `admin-edge/src/client.rs` (`CoreClient` + `ReqwestSender`), `merchant-edge/src/upstream.rs` (`HttpCoreTransport`), `checkout-edge/src/core.rs` (`CoreClient` + `ReqwestTransport`).

The per-edge differences are configuration and wiring, not duplicated rules.

## 2. Design intent (extracted and synthesized from ./design)

The historical design requires every edge request to cross a private LAN boundary over mutual TLS 1.3. The edge authenticates with a dedicated client certificate whose CN names the service, and `core-rs` binds each internal namespace to that CN. Edge services never receive `DATABASE_URL`, `KMS_MASTER_KEY` or another host's client key.

When core scales horizontally, each edge receives a node list. The intended behaviour is:

- persistent keep-alive connections to every core node;
- least-in-flight selection with round-robin tie-breaking;
- passive removal of a failed node, a cooldown and a single half-open probe;
- retry of replay-safe requests on a different node;
- propagation of `x-pg-min-lsn` so LSN-aware reads wait for a replica that has replayed the caller's write;
- preservation of the edge's identity headers (`x-request-id`, `x-real-client-ip`, `x-client-user-agent`, `x-edge-service`);
- a separate Sandbox pool that never falls back to Live.

## 3. As-built architecture

### 3.1 Agent and TLS material

`ReqwestSender::new` (`admin-edge`) and `build_client` (`merchant-edge`, `checkout-edge`) construct one `reqwest::Client` with:

- client certificate and key from `MTLS_CLIENT_CERT_PATH` / `MTLS_CLIENT_KEY_PATH` as one PEM identity;
- the internal CA from `MTLS_CA_CERT_PATH` as the only additional root;
- `min_tls_version = max_tls_version = TLS 1.3`;
- `redirect = none` (a 3xx is returned to the caller, never followed);
- 30 s pool idle timeout and 64 idle connections per host (SSE uses the same client; checkout additionally tracks per-IP stream slots).

`pg_mtls::install_crypto_provider()` installs the rustls ring provider once before any client is built. A missing/unreadable certificate, key or CA is a startup error: the process refuses to boot instead of failing the first request. The material is not watched, so rotating certificates requires an edge restart.

`merchant-edge` builds one `reqwest::Client` per plane (Live and Sandbox); `admin-edge` and `checkout-edge` share one client across both pools. In every case the TLS identity is the edge's own certificate — an edge never loads another service's key.

### 3.2 Plane configuration

`pg_upstream::CorePoolConfig::from_values` parses:

- `CORE_BACK_URLS` with `CORE_BACK_URL` as the fallback;
- `SANDBOX_CORE_BACK_URLS` with `SANDBOX_CORE_BACK_URL` as the fallback.

Rules:

- entries are comma-split, trimmed and de-duplicated by WHATWG-normalised URL;
- every entry must be an absolute `https:` URL; plain HTTP is a configuration error;
- an empty list entry is `CORE_BACK_URLS must not contain an empty entry`;
- a Sandbox pool is `None` when neither Sandbox variable is set; `urls(Plane::Sandbox)` then returns `503 SANDBOX_NODE_UNAVAILABLE` and never the Live list.

A plane is selected by the caller, not by a redirect:

| Edge | Live marker | Sandbox marker |
| :--- | :--- | :--- |
| `admin-edge` | every ordinary route | `/api/v1/admin/sandbox/*` (and `/mirror/*` resolved through the normal route table), explicit `Plane::Sandbox` |
| `merchant-edge` | ordinary portal / `pg_live_*` external | `/api/v1/merchant/sandbox/*` (mirror routes resolved through the normal merchant route table), `pg_test_*` external tokens |
| `checkout-edge` | `pl_*` link keys and `LIVE` inbound | `sbx_*` link keys and `SANDBOX` inbound |

Every Sandbox call adds:

```text
x-execution-plane: SANDBOX
x-sandbox-proxy: admin-back | merchant-back | checkout-back
```

The checkout edge never reaches `/internal/sandbox`; its channel permits only `/internal/checkout`.

### 3.3 Pool lifecycle and selection

`UpstreamPool::new` creates one `UpstreamNode` per configured URL. Node state tracks `in_flight`, `consecutive_failures`, `ejected_until` and a single half-open claim flag.

`select_node` implements:

1. **Half-open first.** Every ejected node whose `cooldown_ms` elapsed and whose `in_flight == 0` is a candidate; exactly one caller may claim it (`AtomicBool` compare-exchange). A successful claim returns that node immediately.
2. **Least in-flight.** Otherwise select among nodes with `consecutive_failures < failure_threshold`; ties are broken by a single monotonic round-robin cursor shared by the process.
3. **No candidate** → `None`, which the attempt loop turns into `503 CORE_UNAVAILABLE`.

The request-local `Exclusions` set is inserted before each attempt, so one logical call never targets the same URL twice. `HealthPolicy::default()` is 3 consecutive failures and a 5 s cooldown (`CORE_FAILURE_THRESHOLD` / `CORE_FAILURE_COOLDOWN_MS` parity).

Only transport/TLS failures count against a node (`TransportFailure::Timeout`, `ConnectionRefused`, `ConnectionReset`, `Unreachable`, `Dns`, `Tls`). `Other` (local validation, response decoding, client abort) never counts. **Any complete HTTP response**, including core's own 502/503/504, calls `record_healthy()` and resets the failure count.

### 3.4 Retries: connect phase versus replay after send

`AttemptLoop` is the per-call state machine; the executor owns the socket. `RetryPolicy` separates two independent decisions:

- **Connect-phase failure** (nothing reached the wire): `GET/HEAD/PUT/DELETE/OPTIONS` retry by default. `POST/PATCH` retry only with `retryIfUnavailable`/`retryIdempotent`.
- **Replay after send** (a response was produced, or the request may have reached core): only `GET/HEAD/OPTIONS`, a syntactically valid `Idempotency-Key`, or an explicit opt-in. `PUT`/`DELETE` are never replayed after send because core's `PUT` routes create a new version per call.

`DEFAULT_MAX_ATTEMPTS = 2`, floored to at least one. An `Idempotency-Key` is forwarded only when it is 8–128 characters of `[A-Za-z0-9._:-]`; an invalid key is dropped. It **does not widen the attempt budget** (`RetryPolicy::attempts_for_request` ignores it) because core has no replay store: a retried backup trigger, drill or refund could duplicate a job.

Status replay applies only to 502/503/504. A 502/503/504 answer never ejects the node, even when a proxy generated it; when every attempt ends in one of those statuses, the last core response is returned, not a local error.

### 3.5 Headers, identity and consistency

`build_core_headers` starts from caller headers, strips framing/hop-by-hop headers (`content-length`, `transfer-encoding`, `content-encoding`, `connection`, `keep-alive`, `upgrade`, `te`, `trailer`, `host`, `expect`) and then applies, last:

- `accept: application/json`;
- `x-request-id` (resolved once by the edge);
- `x-real-client-ip` (trusted-proxy resolution, never taken from the caller);
- `x-client-user-agent` (printable ASCII, truncated to 512);
- `x-edge-service: admin-back | merchant-back | checkout-back` (the mTLS CN);
- `authorization` when present;
- `content-type` (`application/json` for a parsed body, or the supplied raw type);
- `idempotency-key` when valid;
- `x-pg-min-lsn` when supplied;
- the two Sandbox headers on the Sandbox plane;
- a valid W3C `traceparent` (E-OPS-01): an existing valid header is preserved/advanced, an invalid one is removed.

`prepare_request_headers` then validates names/values as printable ASCII (`400 CORE_HEADER_INVALID`) and sets `content-length` from the bytes actually written. Relaying back to the browser uses an allow-list: `x-pg-served-by` and `x-pg-min-lsn` for JSON forwards; `content-type`, `content-disposition`, `x-content-sha256`, `x-pg-served-by`, `x-pg-min-lsn` for raw/byte forwards. The edges additionally relay `retry-after` and the IETF draft-6 rate-limit headers produced by core.

`x-pg-min-lsn` is validated only by `admin-edge` against `^[0-9A-Fa-f]{1,16}/[0-9A-Fa-f]{1,16}$`; a malformed value is `400 INVALID_MIN_LSN`. Merchant and checkout never mint or validate one. Core's storage layer converts it into an `atLeastLsn` read with a bounded wait.

### 3.6 Path and channel confinement

`assert_core_path` rejects empty/non-rooted paths, `//`, `://`, backslashes, invalid percent escapes and decoded `.`/`..` segments. It then requires the raw path to be inside the edge's prefixes:

| Edge (`x-edge-service`) | Allowed core prefixes |
| :--- | :--- |
| `admin-back` | `/internal/admin`, `/internal/sandbox` |
| `merchant-back` | `/internal/merchant`, `/internal/sandbox` |
| `checkout-back` | `/internal/checkout` |

`resolve_core_url` pins the request to the configured base origin (preserving a base pathname) and appends the validated path/query. This is a client-side guard; core independently checks the client CN with `pg_mtls::allowed_channel_cns`:

| Core path prefix | Accepted CNs |
| :--- | :--- |
| `/internal/sandbox` | `merchant-back`, `admin-back` |
| `/internal/admin` | `admin-back` |
| `/internal/merchant` | `merchant-back` |
| `/internal/checkout` | `checkout-back` |

Whole-segment matching is enforced, so `/internal/administrator` is not the admin channel. The CN strings are wire identifiers and must not be renamed.

### 3.7 Limits and error mapping

`Limits::for_channel`:

| Limit | Admin | Merchant / Checkout |
| :--- | ---: | ---: |
| `CORE_REQUEST_TIMEOUT_MS` (per attempt, idle) | 60 000 | 30 000 |
| `CORE_TOTAL_DEADLINE_MS` (whole call) | 300 000 | 300 000 |
| `CORE_MAX_RESPONSE_BYTES` | 64 MiB | 64 MiB |

The deadline is `max(total_deadline, request_timeout)`. A declared `content-length` above the cap is rejected before reading; the running body total is checked while streaming. Checkout inbound explicitly uses a 10 s call timeout and the status stream a 10 min timeout; merchant POS uses `POS_STREAM_TIMEOUT_MS` (default 900 000).

`PoolError` maps transport failures to stable edge envelopes:

| Condition | Edge error |
| :--- | :--- |
| timeout | `504 CORE_TIMEOUT` |
| refused / reset / pipe / unreachable | `502 CORE_UNREACHABLE` |
| DNS failure | `502 CORE_DNS_FAILURE` |
| mTLS/TLS handshake | `502 CORE_TLS_ERROR` |
| other transport failure | `502 CORE_CONNECTION_ERROR` |
| response above cap | `502 CORE_RESPONSE_TOO_LARGE` |
| no eligible node | `503 CORE_UNAVAILABLE` |
| unconfigured Sandbox pool | `503 SANDBOX_NODE_UNAVAILABLE` |
| invalid path | `500 CORE_PATH_INVALID` |
| wrong channel | `403 CORE_CHANNEL_VIOLATION` |
| invalid header characters | `400 CORE_HEADER_INVALID` |
| client disconnected | `499 CLIENT_CLOSED_REQUEST` |

Core's own error envelope (`code`, `message`, `details`, `reference`) is preserved by each edge's `map_core_http_error`/`EdgeFailure`.

### 3.8 SSE streams

`pg_edge::sse` owns the stream headers (`text/event-stream`, `no-cache, no-transform`, `keep-alive`, `x-accel-buffering: no`). Each edge opens a stream through its transport:

- selection/retry semantics are the same as buffered calls, but an established stream is never resumed at the edge;
- client disconnect aborts the upstream request and frees the in-flight slot;
- a 502/503/504 handshake may be retried on another node; an error body is buffered up to `CORE_MAX_RESPONSE_BYTES` and mapped with the normal envelope;
- checkout forwards an inbound `Last-Event-ID` to core, whose `pg_edge::SseRingBuffer` (15 minutes / 256 frames, monotonic ids) replays missed frames; the merchant POS stream forwards no `Last-Event-ID`;
- checkout enforces `MAX_STREAMS_PER_IP` (default 5) and merchant uses the same stream-slot pattern with `POS_STREAM_TIMEOUT_MS`.

There is no polling fallback at the edge when an established stream breaks.

### 3.9 Coexistence mode (removed)

The port-era coexistence route table, shadow-diff mode and its dedicated module were removed in the 2026-12-23 R8 cleanup together with the retired TypeScript core pool; edges route only to the Rust core.

## 3.x Mirror forwarding (2026-12-17)

Both admin-edge and merchant-edge Live Mirror requests are resolved through their normal route tables (path match, params/query/body schemas, mappers, authorities) and then delivered to the Sandbox core with an explicit `Plane::Sandbox`. The earlier raw `/internal/{admin,merchant}/*` passthrough is removed; a mirrored path that does not match a normal route returns 404 and no method bypasses edge validation. Provider classification returned by core (gateway/credential/route/attempt DTOs) is passed through unchanged.

## 4. Contracts and invariants

- Every core URL is an absolute `https:` URL; TLS 1.3 is the only accepted version and the internal CA is the only root.
- The client certificate CN must match the channel; the edge path guard prevents accidental cross-channel calls and core prevents forged ones.
- A call never retries the same URL twice.
- Only transport/TLS failures affect passive health; any HTTP answer restores health.
- A 502/503/504 answer fails over only for a replay-safe request and is never treated as node failure.
- Request identity headers and `authorization` are forwarded verbatim; the edge never mints or re-signs a session.
- A stateful request is never replayed after send unless it is read-only, carries a valid idempotency key, or the caller explicitly opts in.
- The Sandbox pool is separate and fail-closed; no request can cross planes.
- The client never receives `DATABASE_URL`, `KMS_MASTER_KEY` or another service's certificate.

## 5. Configuration and deployment surface

### Environment

| Key | Required | Used by | Meaning |
| :--- | :--- | :--- | :--- |
| `CORE_BACK_URL` | yes (or `CORE_BACK_URLS`) | all edges | First Live node / fallback. |
| `CORE_BACK_URLS` | no | all edges | Comma-separated Live pool. |
| `SANDBOX_CORE_BACK_URL` / `SANDBOX_CORE_BACK_URLS` | no | all edges | Sandbox pool; unset = Sandbox unavailable. |
| `MTLS_CLIENT_CERT_PATH` | yes | all edges | Client certificate (CN = service name). |
| `MTLS_CLIENT_KEY_PATH` | yes | all edges | Client private key. |
| `MTLS_CA_CERT_PATH` | yes | all edges | Internal CA. |
| `CORE_REQUEST_TIMEOUT_MS` | no | all edges | Per-attempt timeout (admin 60 s, merchant/checkout 30 s). |
| `CORE_TOTAL_DEADLINE_MS` | no | all edges | Whole-call deadline (300 s). |
| `CORE_MAX_RESPONSE_BYTES` | no | all edges | Buffered response cap (64 MiB). |
| `TRUSTED_PROXY_CIDRS` | no | all edges | Peers whose forwarded IP headers are honoured (default loopback). |
| `MAX_STREAMS_PER_IP` | no | checkout | Concurrent SSE streams per address (default 5). |
| `POS_STREAM_TIMEOUT_MS` | no | merchant | POS SSE timeout (default 900 000). |

### Deployment

`pgctl local up` derives `CORE_BACK_URLS`/`SANDBOX_CORE_BACK_URLS` from the planned core services (with `CORE_BACK_URL`/`SANDBOX_CORE_BACK_URL` as the first node). The deploy plan installs only the CA and the edge's own certificate under the release tree; the generated environment uses absolute paths. Edge systemd units receive only the edge credential set (`pg-deploy-plan::credentials_for`), never the core database URL or Vault/KMS key. `pg_http::net::service_listener` and the readiness handoff are shared by all edges.

## 6. Operational usage

- Adding a core node: update the desired-state config/host plan and redeploy the affected edge tier; the pool is built at boot.
- Rotating certificates: redeploy or restart the edge process. Replacing files in place does not affect the running client.
- Diagnosing selection/health: inspect the edge access log (`upstream`, `request_id`, status, duration) and the `CORE_*` error; there is no pool metrics endpoint.
- Correlating with core: `x-request-id` is forwarded and echoed; core uses it as the error `reference`. A valid `traceparent` is preserved across the hop.
- A persistent `403 CORE_CHANNEL_VIOLATION` is a code/route wiring error, not a core outage; the path is outside the edge's allowed prefixes.

## 7. Status and deviations

### Implemented

- Shared TLS 1.3 mTLS client with a pinned internal CA and no redirects.
- Separate Live/Sandbox pools with fail-closed Sandbox selection.
- Least-in-flight selection, monotonic round-robin ties, 3-failure ejection and a single half-open probe.
- Connect-phase and replay-after-send retry classification.
- Identity, trace, idempotency, sandbox-plane and LSN headers with framing hygiene.
- Channel path confinement matching core's CN table.
- Buffered/stream executors with response, deadline and stream limits.
- Stable `CORE_*`/`SANDBOX_*` error envelopes.
- Checkout SSE `Last-Event-ID` forwarding into the core ring buffer.

### Partial

- Certificate material is loaded once; no hot reload at the edge.
- The idempotency key is forwarded but cannot make core deduplicate a retried mutation.
- POS streams have no replay window.

### Missing / deferred

- Pool metrics/introspection and a status endpoint.
- Request hedging and per-attempt deadlines separate from the total deadline.
- Jitter on cooldown/selection.

### Known risks

- A proxy that answers 502 for a dead backend is not treated as a node failure; with one core node behind it every request still reaches that node.
- A half-open node is preferred while any probe candidate exists, so several recovering nodes are probed one at a time rather than traffic-spread.
- `max_attempts` may exceed the node count; the exclusion set stops the loop early.
- An empty URL list is rejected at boot by configuration validation, but a runtime pool that becomes all-ejected answers `CORE_UNAVAILABLE` until a probe succeeds.

## 8. Verification and tests

```bash
cd backend-rs
cargo test -p pg-upstream
cargo test -p pg-edge
cargo test -p admin-edge
cargo test -p merchant-edge
cargo test -p checkout-edge
```

Coverage:

- `pg-upstream` in-file tests: URL parsing/deduplication, least-in-flight and round-robin, ejection/cooldown/half-open, attempt-loop decisions (connect vs replay, idempotency key handling, last-response behaviour), path confinement and channel prefixes, header construction/hygiene, consistency headers, limits and error mapping.
- `merchant-edge/tests/mtls_handshake.rs`: a real TLS 1.3 mTLS call against an in-test core with the expected identity/plane headers, and a client outside the internal CA failing closed.
- `merchant-edge/tests/client_build.rs`: crypto provider installation, unreadable material refused at startup, configured Sandbox plane reported.
- `checkout-edge/tests/core_internal_client.rs` and `transport_edge_cases.rs`: node selection/failover, replay rules, path/header confinement, buffered/streaming executors and edge cases with a deterministic fake transport.
- `admin-edge/src/client.rs` and `http_tests.rs`: client construction, header contract, request id, limits and forwarding through the real ntex app with an injected transport.

## 9. Source references

### Design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` section 2.2, mutual TLS and forwarded context.
- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` section 6.2, edge-to-core upstream pool.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` section 6.2, the same pool specification.
- Edge transport contracts are documented in this part; the historical Rust port contract reference was removed in the 2026-12-23 R8 cleanup.

### Code paths

- `backend-rs/crates/pg-upstream/src/{pool,node,attempt,retry,path,headers,config,consistency,limits,error}.rs`
- `backend-rs/crates/pg-edge/src/{client_ip,session_cookie,sse,sse_v2,relay,rate_limit,upload,multipart,openapi}.rs`
- `backend-rs/crates/pg-mtls/src/lib.rs` — channel CN table and client/server TLS.
- `backend-rs/bins/admin-edge/src/{client.rs,config.rs,dispatch.rs}`
- `backend-rs/bins/merchant-edge/src/{upstream.rs,config.rs,app.rs}`
- `backend-rs/bins/checkout-edge/src/{core.rs,config.rs,service.rs}`

### Generated appendices

- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/api-route-matrix.md`

## 10. Change history

- 2026-11-03: initial canonical part (TypeScript edges).
- 2026-12-02: rewritten for the Rust/ntex implementation after the TypeScript backends were retired: one `pg-upstream` crate replaces three copies; documented plane selection, header/trace rules, the real Rust test paths and current gaps.
- 2026-12-23 (R8 cleanup): removed the dormant coexistence/shadow mode; edges route only to the Rust core.

## Merchant Edge BFF

> Status: `partial` · Last verified: 2026-12-28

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
