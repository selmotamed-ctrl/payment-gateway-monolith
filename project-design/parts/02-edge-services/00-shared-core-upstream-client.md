---
id: edge.shared
title: Shared Core Upstream Client
status: implemented
confidence: high
last_verified: 2026-12-17
verified_against: provider-identity-and-plane-policy-2026-12-17
code:
  - backend-rs/crates/pg-upstream/src/**
  - backend-rs/crates/pg-edge/src/**
  - backend-rs/bins/admin-edge/src/**
  - backend-rs/bins/merchant-edge/src/**
  - backend-rs/bins/checkout-edge/src/**
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#22-mutual-tls-mtls-inter-service-transport-architecture
  - design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md#62-edge-to-core-mtls-upstream-load-balancer--health-failover-admin-back-merchant-back-checkout-back
tests:
  - backend-rs/crates/pg-upstream/src/**
  - backend-rs/bins/admin-edge/src/client.rs
  - backend-rs/bins/merchant-edge/tests/mtls_handshake.rs
  - backend-rs/bins/merchant-edge/tests/client_build.rs
  - backend-rs/bins/checkout-edge/tests/core_internal_client.rs
  - backend-rs/bins/checkout-edge/tests/transport_edge_cases.rs
gaps:
  - The mTLS client identity, CA and client key are read once at boot; certificate rotation needs an edge restart (core has SIGHUP/CRL reload, the edge has no equivalent).
  - No pool introspection, node-level metrics or administrative status endpoint; node state is visible only through access logs and `CORE_*` errors.
  - The coexistence route table and shadow-diff mode remain in `pg-upstream::shadow` but no TypeScript core pool exists, so shadow mode is dormant.
  - An `Idempotency-Key` is forwarded but does not widen the attempt budget, because core has no replay store (GAP-034); a retried backup/drill/refund could duplicate a job.
  - Checkout SSE can resume from the core-process ring buffer (15 minutes / 256 frames); the merchant POS stream has no `Last-Event-ID` replay.
---

# Shared Core Upstream Client

## 1. Purpose and scope

This part documents the edge-to-core transport used by `admin-edge`, `merchant-edge` and `checkout-edge`. It owns the mTLS client, the `CORE_BACK_URLS`/`SANDBOX_CORE_BACK_URLS` node pools, node selection, passive failure detection, retry classification, request identity and trace headers, the `x-pg-min-lsn` consistency hint, path/channel confinement, core error mapping, the SSE stream proxy and the limits (`CORE_REQUEST_TIMEOUT_MS`, `CORE_TOTAL_DEADLINE_MS`, `CORE_MAX_RESPONSE_BYTES`).

It does not own authorization or business validation. `core-rs` remains authoritative for token verification, authorities, maker-checker, amount resolution, idempotency and channel-bound client-certificate checks. The client only guarantees that a request reaches an allowed core channel over an authenticated TLS 1.3 connection.

Unlike the retired TypeScript edges, the client is one shared crate rather than three copies:

- `backend-rs/crates/pg-upstream` — pool, node health, attempt loop, retry policy, path/header rules, limits, consistency, errors, shadow mode.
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

### 3.9 Coexistence/shadow mode (retained, dormant)

`pg-upstream::shadow` still implements the port-era coexistence table: per-path `ts`/`rs`/`shadow` targets, GET/HEAD-only mirroring with `x-pg-shadow: 1`, one attempt per mirror, normalised response diffs appended (byte-bounded) to `SHADOW_DIFF_PATH`, and the rule that a write never falls back to the other implementation. With the TypeScript core retired there is no TS pool to route to, so no deployed edge enables this mode; it is retained for parity tests and future canary work.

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
- A YAML route-table reader for shadow mode (JSON subset only); shadow mode itself is dormant.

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

- `pg-upstream` in-file tests: URL parsing/deduplication, least-in-flight and round-robin, ejection/cooldown/half-open, attempt-loop decisions (connect vs replay, idempotency key handling, last-response behaviour), path confinement and channel prefixes, header construction/hygiene, consistency headers, limits and error mapping, shadow route validation.
- `merchant-edge/tests/mtls_handshake.rs`: a real TLS 1.3 mTLS call against an in-test core with the expected identity/plane headers, and a client outside the internal CA failing closed.
- `merchant-edge/tests/client_build.rs`: crypto provider installation, unreadable material refused at startup, configured Sandbox plane reported.
- `checkout-edge/tests/core_internal_client.rs` and `transport_edge_cases.rs`: node selection/failover, replay rules, path/header confinement, buffered/streaming executors and edge cases with a deterministic fake transport.
- `admin-edge/src/client.rs` and `http_tests.rs`: client construction, header contract, request id, limits and forwarding through the real ntex app with an injected transport.

## 9. Source references

### Design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` section 2.2, mutual TLS and forwarded context.
- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` section 6.2, edge-to-core upstream pool.
- `design/02-storage-and-performance/storage_driver_postgres18_backup_and_scaling_architecture.md` section 6.2, the same pool specification.
- `design/14-rust-port/02_contracts_reference.md`, edge transport contracts.

### Code paths

- `backend-rs/crates/pg-upstream/src/{pool,node,attempt,retry,path,headers,config,consistency,limits,error,shadow}.rs`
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
- 2026-12-02: rewritten for the Rust/ntex implementation after the TypeScript backends were retired: one `pg-upstream` crate replaces three copies; documented plane selection, header/trace rules, shadow-mode status, the real Rust test paths and current gaps.
