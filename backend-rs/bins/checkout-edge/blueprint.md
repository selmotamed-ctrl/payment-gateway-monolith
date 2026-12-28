<!-- GENERATED FILE. Edit project-design/parts/** instead. Do not hand-edit this file. -->

# checkout-edge blueprint

Generated from: `edge.shared`, `edge.checkout`.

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

## Checkout Edge BFF

> Status: `partial` · Last verified: 2026-12-28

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
