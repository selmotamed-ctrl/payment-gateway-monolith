---
id: edge.admin
title: Admin Edge BFF
status: partial
confidence: high
last_verified: 2026-12-29
verified_against: financial-integrity-remediation-2026-12-29
code:
  - backend-rs/bins/admin-edge/src/**
  - backend-rs/crates/pg-edge/src/**
  - backend-rs/crates/pg-upstream/src/**
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#21-service-roles-boundaries-and-security-constraints
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#163-admin-back-lan-only-api-apiv1admin---forwards-to-core-back-internaladmin
  - design/03-deployment/payment_gateway_deployment_and_guides_architecture.md#5-host-aware-ufw-firewall--network-isolation-provisioning
tests:
  - backend-rs/bins/admin-edge/src/http_tests.rs
  - backend-rs/bins/admin-edge/src/contract_tests.rs
  - backend-rs/bins/admin-edge/src/routes.rs
  - backend-rs/bins/admin-edge/src/auth.rs
  - backend-rs/bins/admin-edge/src/dispatch.rs
gaps:
  - Edge authority hints are advisory and cannot verify the session signature (core owns the key); core remains the enforcement point. The session-shape check accepts both legacy HS256 and EdDSA (86-char signature) tokens and does not verify signatures, expiry/revocation/status/authorities/MFA.
  - "Cookie session mode is opt-in (`SESSION_COOKIE_MODE`, default off); with it off the token lives in browser storage (GAP-019 residual). Cookie mode captures a refreshed session from `/auth/refresh`, omits refreshToken in cookie mode, exempts exact auth paths (not suffix-matched paths), and verifies the session-bound `x-pg-csrf` token derived from the session (`SHA-256("pgw-csrf-v1:" || session)`) and delivered in the readable `pg_csrf` cookie."
  - The staff settlement-fetch route is an admin-channel core route (`/internal/admin/checkout/pay/:linkKey/logs/:attemptId/settlement-fetch`, `finance:read`), so config validate, the admin path guard and core channel policy agree.
  - Backup trigger/drill relay an `Idempotency-Key` but core has no replay store, so a retry can start a second job.
  - `ADMIN_AUTHORITY_HINTS` is a restriction list; a copied old value can deny routes until it is cleared.
  - Sandbox mirror `/mirror/*` supports Forward/Raw/Local/Upload handlers through the normal admin route table (normal schemas/mappers/authorities) and forwards with `Plane::Sandbox`; `GET /provider-policy` is proxied for the policy state UI. Provider identity is rendered from core fields; an edge-specific cache does not exist.
  - Edge limiters use shared Redis fixed/sliding windows when `REDIS_URL`/`REDIS_NODES` is configured; when Redis is unavailable they fall back to the bounded in-process map (availability trade-off documented).
---

# Admin Edge BFF

## 1. Purpose and scope

`admin-edge` is the Rust/ntex private-LAN API edge for the back office. It terminates browser requests from `admin-front`, enforces the LAN boundary and coarse-grained authority hints, validates and translates the public admin vocabulary into the canonical `core-rs` contract, and forwards every operation over mTLS to `/internal/admin/*`.

The JSON forwarding table has **456 rows** (10 auth + 446 protected JSON/raw/local routes), asserted by `routes.rs`; five additional multipart routes and `GET /health` are registered separately. Together they serve every route of the generated TypeScript inventory (420 rows) plus the post-retirement additions (auth refresh/change-password, approvals withdraw, adjustment reverse, wire logs, client export, roles/authorities, Track-E Evolution routes, provider-policy, sandbox mirror support, notification retry, staff settlement-fetch, and the four `/finance/integrity/*` routes). There are **no `501 NOT_IMPLEMENTED_ROUTE` answers**; the Sandbox Studio is a catch-all `/api/v1/admin/sandbox/*` prefix.

It owns no database connection, no `DATABASE_URL`, no `KMS_MASTER_KEY` and no business authority.

Scope boundaries:

- Owns admin LAN ingress, rate limiting, request logging, upload buffering/scanning, schema validation, body/response translation and the Sandbox proxy.
- Does not own JWT signature verification, session revocation, MFA state, per-user IP allowlists, maker-checker enforcement or money movement; core does.
- Does not own the backup daemon or object-storage daemon; it proxies their control routes through core.

## 2. Design intent (extracted and synthesized from ./design)

The historical design places the admin portal on a private LAN behind a non-forwarded reverse proxy on port 8443. The admin backend binds to loopback. Every request is forwarded to the core over TLS 1.3 using a client certificate with `CN=admin-back`; core rejects that certificate on the merchant or checkout channels.

The design describes the edge as validating input with shared schemas, enforcing LAN rate limits and admin session/MFA headers, and leaving session verification, revocation, MFA and authority checks to core. It also requires maker-checker for sensitive actions, with the checker different from the maker, enforced by core.

The admin-detail overlay adds `GET /applications/:id/summary` and `GET /payment-links/:id` forwards (applications prefix count 6, payment-links 3).

The admin surface is intentionally broad: users, join requests and KYB, merchants, approvals, AML, gateway catalog and wizard, rails/routes, operations, reconciliation, finance, settings, audit logs, storage, reporting, sandbox and backup controls.

## 3. As-built architecture

### 3.1 Process and listener

`admin-edge` is an ntex binary (`serve`, `config validate`) built on shared `pg_http` listener helpers:

- listens on `ADMIN_BIND_HOST:PORT` (default `127.0.0.1:4101`), plain HTTP with the optional `SO_REUSEPORT`/readiness handoff used by the deploy plan;
- `GET|HEAD /health` returns `{status, service:"admin-back", release, commit, uptime, impl:"rust"}`;
- `GET /metrics` is served only when `METRICS_BIND` is a loopback `ip:port`; the registry is process-wide (request counters/histograms/status classes);
- one structured, redacted access-log line per request (`request_id`, method, redacted path, status, duration, `channel=admin`, client IP, actor `sub`, upstream node); 5xx logs at error and 4xx at warn;
- security headers and a CORS allow-list (`CORS_ALLOWED_ORIGINS`, credentials disabled) are applied centrally;
- the incoming `x-request-id` is reused when it matches `^[A-Za-z0-9._:-]{1,128}$`, otherwise a UUIDv4 is minted; the id is forwarded to core, echoed exactly once on the response and used as the error `reference`;
- the listener sits behind the admin Nginx vhost on the planned LAN port (8443 by default), restricted to `LAN_ALLOWED_CIDRS`/`ADMIN_LAN_CIDRS`.

### 3.2 Middleware order and guards

| Layer | Behaviour |
| :--- | :--- |
| Security headers / CORS | nosniff, no-referrer, frame denial, CORP, no-store by default; CORS only for an allowed exact origin. |
| Request id / access log | See 3.1; no bodies, cookies, credentials or PAN/CVV are logged. |
| Health | `GET`/`HEAD` only (a trailing slash is accepted). |
| LAN guard | Resolves the client through `TRUSTED_PROXY_CIDRS` (`x-real-ip` first, `x-real-client-ip` second) and requires `ADMIN_LAN_CIDRS`; failure is `403 ADMIN_LAN_ONLY` with `details.clientIp`. Applied to the whole `/api/v1/admin` router, including `/auth`. `pg-deploy-plan` renders `ADMIN_LAN_CIDRS` from the deployment `LAN_ALLOWED_CIDRS`; when `expose_public=true` and the risk is acknowledged it renders `0.0.0.0/0,::/0` so the public vhost and the edge agree. |
| Cookie session | With `SESSION_COOKIE_MODE=true`, converts the `pg_admin_session` cookie to `Authorization` when no header was sent; unsafe methods require the session-bound `x-pg-csrf` token from the readable `pg_csrf` cookie; login/MFA are exempt. `/auth/refresh` captures a rotated token into the cookie and clears both cookies on logout; cookie-exempt paths are matched exactly (not by suffix) so `/anything/login`-shaped protected paths cannot bypass CSRF. |
| Limiters | Admin protected 600/60 s; auth 10/15 min; per-account failed-login buckets (account+address, 5× account ceiling); search 120/min per (address, subject); academy 60/min per user; uploads 20/window; backup jobs 6/10 min. Limiters are in-process (per edge node). |
| Session shape | `require_session` rejects anything that is not a live core-shaped session JWT: HS256 or EdDSA (`alg`, `typ`, admin audience, `exp`, optional `nbf`, signature length 43 for HS256 or 86 for EdDSA). Signatures are not verified. |
| Authority hints | Mount-level any-of read/write lists; `COMPLIANCE`/`MLRO` alias `aml:read`/`aml:write`; `*` honoured; `ADMIN_AUTHORITY_HINTS` can only narrow. Failure is `403 EDGE_AUTHORITY_DENIED`. |
| Validation / translation | Strict schemas reject unknown keys before any core call; contract mappers emit only canonical core fields; scalar query values only. |
| Forward / response | Core envelope and status relay, request-id echo, rate-limit headers, cookie capture on login/MFA. |

Handlers that are not a single forwarded request: `POST /auth/logout` forwards to core to revoke the session `jti` and always clears the cookie; `POST /approvals/bulk-reject` fans out and aggregates per-subject results; `PATCH /users` bulk fans out and reports partial success. `PATCH /users/:id` preserves the path id and forwards the governed fields (`role`, `status`, `authorities`→`authoritiesMap`, `isMaker`, `isChecker`, `mfaRequired`, `reason`, `checklist`, `baseVersion`); an explicit empty authority list clears the map. MFA and maker/checker fields are accepted by the strict schema and re-checked by core for `security:write`.

### 3.3 Forwarding, translation and uploads

`dispatch::forward`:

1. renders the route's core template with validated path parameters;
2. serialises the validated/mapped JSON body (none for GET/HEAD);
3. calls the shared pool with request id, resolved client IP, user agent, bearer token, optional `x-pg-min-lsn` and a validated `Idempotency-Key`;
4. maps a non-2xx core envelope through `map_core_http_error` and relays `retry-after`/draft-6 rate-limit headers;
5. returns the declared status (201/202/204) or relays core's status for `relay_status` routes;
6. on login/MFA in cookie mode, moves `token` into a `Set-Cookie` and returns `sessionCookie: true`.

`contract.rs` is the single public→core translation table (1,600+ lines) and `schemas.rs` the strict input schemas. Both are pinned by `contract_tests.rs`, which asserts every mapper only emits core keys and that required canonical fields are present.

Five multipart routes use `upload.rs`: join-request KYB, dispute attachment, AML case evidence, reconciliation statement and brand asset. The edge refuses a declared length above `MAX_UPLOAD_BYTES + 256 KiB` before reading, enforces the file limit while scanning, validates the declared MIME (fixed PNG/JPEG/PDF for KYB and evidence, `UPLOAD_ALLOWED_MIME` for reconciliation), sniffs magic bytes, computes SHA-256 and forwards raw bytes with `x-upload-filename`, `x-upload-content-type`, `x-upload-sha256`, `x-upload-size`, base64url `x-upload-metadata` and (for reconciliation) `x-statement-source-id`. Brand assets accept PNG or SVG within 5 MiB.

Raw downloads (KYB content, brand asset content, statements, report outputs) relay `content-type`, `content-disposition`, `x-content-sha256`, `x-pg-served-by` and `x-pg-min-lsn`; document/asset downloads are forced to an attachment/inline disposition with a sandbox CSP and a fixed content-type allow-list.

### 3.4 Sandbox proxy

`/api/v1/admin/sandbox/*` is forwarded only to `SANDBOX_CORE_BACK_URLS`; an unconfigured sandbox pool is `503 SANDBOX_NODE_UNAVAILABLE`, never a Live fallback. `pg-deploy-plan::service_env` renders the pool on `pg-admin-back` from the planned sandbox core service (same host, port 4005, TLS), so a standard full-stack deploy enables the proxy without a manual edit. Verified live on 2026-12-05: overview, merchant, Fake Rails account/clearing, and `/mirror/auth/me` / `/mirror/finance/invariant-check` all return 200.

`sandbox.rs::target_path` maps the Studio vocabulary:

- `/overview` → `/internal/sandbox/admin/overview`; `/global-reset` → `/internal/sandbox/admin/reset`;
- `/merchants/:id/overview|seed|seed-history`, `/wallet-balance/:id`, `/reset` → the sandbox merchant control routes;
- `/fake-rails/*` → `/internal/sandbox{fake-rails path}`, with account/scenario/transaction/webhook/statement admin lists under `/internal/sandbox/admin/fake-rails/*`;
- `/mirror/reconciliation/runs/summary[/export]` → the core `/internal/admin/reconciliation/summary[/export]` routes (the old path was parsed as a run id);
- every other `/mirror/*` raw-forwards to `/internal/admin/*` for the Live-parity pages.

Control calls carry `x-execution-plane: SANDBOX` and `x-sandbox-proxy: admin-back`; the merchant selector is resolved header → query → body. **`/mirror/*` (2026-12-17):** mirror requests are resolved through the normal admin route table (`match_route` path+method, params/query/body schemas, route mapper, authority hints) and delivered with an explicit `Plane::Sandbox` (`forward_on_plane`), including Forward, Raw, Local and multipart Upload handlers; reconciliation `summary[/export]` aliases map to `/reconciliation/summary[/export]`. The previous raw body passthrough to `/internal/admin/*` is removed. The report-engine mirror body uses the same 24 MB JSON budget. `GET /provider-policy` is forwarded through the normal contract translator for the admin policy state view.

### 3.5 Route map

All routes are prefixed with `/api/v1/admin`. Auth routes sit inside the LAN guard but outside `requireSession`.

| Area | Routes | Notes |
| :--- | ---: | :--- |
| Auth | 10 | login, MFA + resend, accept-invitation, password forgot/reset, refresh, change-password, me, logout. |
| Search / Academy | 1 + 9 | `POST /search`; academy progress/exams/certificates/team/export. |
| Users | 9 | list/export/summary/create/invite/bulk patch/patch/detail. |
| Join requests / KYB | 18 + 9 | onboarding decisions, screening retry, assignment, beneficial owners, documents/review/replacement/revalidation, multi-part KYB. |
| Merchants / Applications | 28 + 5 | lifecycle, stats, owners, revalidations, applications and token revoke; wallets and payment links/terminals in adjacent areas. |
| Access tokens / wallets / links / POS | 2 + 6 + 2 + 2 | global token list/summary; wallet statement/audit/status; link state; terminal state. |
| Approvals | 10 | list/export/summary/detail/approve/reject/bulk-reject/extend-emergency/withdraw. |
| AML | 82 + 1 multipart | screenings, matches, cases/evidence, rules, reporting rules, reports, schemas/templates/workbooks, incidents, filing adapters; confidential guard. |
| Gateways / rails / routes | 16 + 13 + 8 + 12 | catalog, versions, AI import, wire logs, provider policy, rail/route health and probe/override. |
| Credential sets / assets | 6 + 5 + 1 | verify/revoke; JSON/raw + multipart upload. |
| Reconciliation | 9 + 1 | sources, runs, summary, statement, export + multipart upload. |
| Finance | 18 + 10 + 7 + 6 + 5 + 5 | journal/GL/shard repair/checkpoint, disputes + attachment, adjustments, cash-outs, commission profiles, velocity rules. |
| Transactions / inbound events | 3 + 2 | transaction list/summary/export; inbound webhook list/detail. |
| Settings / stats / audit | 17 + 5 + 5 + 1 | platform settings, restore, communication, checkout support, notification templates; dashboard; audit logs; client-export audit. |
| System | 12 | backups; jobs/outbox/audit-outbox/notifications. |
| Object storage | 7 | summary, access logs, objects, legal hold, maintenance. |
| Reports | 31 | report-engine catalog/specs/execution/chrome/merchant reports/AML bypass/migrations. |
| Operators | 12 + 7 + 2 | operator cases, gateway inquiries, attempts. |
| Sandbox | catch-all | Studio control + `/mirror/*`. |
| Evolution | 15 | config v1, workers, operations metrics, feature flags, policies/calendar/retry, sandbox sync. |
| Checkout (staff) | 1 | `POST /checkout/pay/:linkKey/logs/:attemptId/settlement-fetch` → core `/internal/admin/checkout/...` (admin channel). |

Authority groups are declared beside each route (`G_USERS`, `G_KYB`, `G_GATEWAY`, `G_MERCHANT`, `G_APPROVALS`, `G_AML`, `G_FINANCE`, `G_SYSTEM`, `G_REPORT_ENGINE`, …). `src/routes.rs` also asserts the per-prefix counts and that no method+pattern is duplicated.

## 4. Contracts and invariants

- The admin API is reachable only from `ADMIN_LAN_CIDRS`; the deploy plan aligns the firewall with `LAN_ALLOWED_CIDRS` and renders the edge allowlist from the same policy (public exposure = all addresses, LAN-only = the configured CIDRs).
- Every forwarded path stays under the admin edge's channel prefixes; core re-checks `CN=admin-back`.
- The edge never accepts a core path from the request; route modules construct it.
- The edge never performs money arithmetic; amounts/currencies are validated and forwarded for core to re-check.
- Sensitive mutations are not approved at the edge. Maker-checker, base-version checks, state transitions and audit writes happen in core.
- Backup policy changes create a maker-checker approval when no `approvalRequestId` is supplied; a checker must differ from the maker.
- Error envelopes (`code`, `message`, `details`, `reference`) are preserved.
- The admin edge never receives database credentials, the KMS key or another host's certificate.

## 5. Configuration and deployment surface

### Environment

| Key | Default | Meaning |
| :--- | :--- | :--- |
| `PORT` | `4101` | Listener port. |
| `ADMIN_BIND_HOST` | `127.0.0.1` | Bind address (≤64 chars). |
| `CORE_BACK_URL` / `CORE_BACK_URLS` | required | Live core node(s), absolute HTTPS. |
| `SANDBOX_CORE_BACK_URL(S)` | optional | Sandbox core node(s); unset = `503`. |
| `MTLS_CLIENT_CERT_PATH`, `MTLS_CLIENT_KEY_PATH`, `MTLS_CA_CERT_PATH` | required | Edge mTLS material. |
| `CORE_REQUEST_TIMEOUT_MS` | `60000` | Per-attempt timeout (1 s–300 s). |
| `CORE_TOTAL_DEADLINE_MS` | `300000` | Whole-call deadline. |
| `CORE_MAX_RESPONSE_BYTES` | `67108864` | Buffered response cap. |
| `TRUSTED_PROXY_CIDRS` | loopback | Trusted forwarded-IP peers. |
| `ADMIN_LAN_CIDRS` | loopback + RFC1918 | Allowed admin clients (at least one CIDR). Rendered from `LAN_ALLOWED_CIDRS`; `0.0.0.0/0,::/0` when `ADMIN_EXPOSE_PUBLIC=true` + `ADMIN_ACKNOWLEDGE_PUBLIC_RISK=true`. |
| `ADMIN_AUTHORITY_HINTS` | empty | Optional restriction list. |
| `CORS_ALLOWED_ORIGINS` | empty | Exact origin allow-list; no credentials. |
| `MAX_JSON_BODY_BYTES` | `4194304` | JSON limit (1 KiB–20 MiB). |
| `MAX_UPLOAD_BYTES` | `20971520` | Multipart file limit (1 KiB–50 MiB). |
| `UPLOAD_ALLOWED_MIME` | `text/csv,application/vnd.ms-excel,application/json` | Reconciliation upload types. |
| `UPLOAD_RATE_LIMIT_MAX` | `20` | Uploads per admin window. |
| `ADMIN_RATE_LIMIT_MAX` / `_WINDOW_MS` | `600` / `60000` | Protected router limiter. |
| `AUTH_RATE_LIMIT_MAX` / `_WINDOW_MS` | `10` / `900000` | Auth limiter for the credential routes (login, MFA, password). `GET /auth/me` is a session read on every page load and uses the general portal limiter instead (2026-12-03). |
| `BACKUP_JOB_RATE_LIMIT_MAX` | `6` | Backup trigger/drill per 10 min. |
| `SESSION_COOKIE_MODE` / `SESSION_COOKIE_SECURE` | `false` / `true` | Cookie session mode and Secure flag. |
| `RECONCILIATION_TIMEOUT_MS` | `120000` | Reconciliation upload forward timeout (1 s–10 min). |
| `METRICS_BIND` | unset | Loopback-only Prometheus listener. |
| `APP_RELEASE` / `APP_COMMIT` | empty | Health payload. |

Request bodies over 4 MiB are refused except `^/api/v1/admin/(sandbox/mirror/)?report-engine(/|$)`, which uses 24 MB; the sandbox report mirror uses the same 24 MB parser.

### Deployment

The deployment path (`pgctl local up`/service install) writes `PORT`, `ADMIN_BIND_HOST` (the host address in a remote `.env` deployment), `ADMIN_LAN_CIDRS`, core/sandbox URLs, mTLS paths and the edge credential set. The LAN allowlist is derived from `LAN_ALLOWED_CIDRS`, or `0.0.0.0/0,::/0` when `ADMIN_EXPOSE_PUBLIC=true` and `ADMIN_ACKNOWLEDGE_PUBLIC_RISK=true`. `pg-deploy-plan` renders the Nginx vhost and systemd unit; a LAN-only admin vhost keeps its CIDR restriction, while an explicitly public admin vhost has no CIDR allowlist and the edge guard uses the matching all-addresses rule. No edge unit receives `DATABASE_URL` or `KMS_MASTER_KEY`.

## 6. Operational usage

```bash
cd backend-rs
cargo run -p admin-edge -- config validate
cargo run -p admin-edge -- serve
cargo run -p admin-edge -- routes        # local print command used by the route tests/README
cargo test -p admin-edge
cargo clippy -p admin-edge --all-targets -- -D warnings
```

- Open the portal through the LAN vhost, not directly against `:4101`.
- `GET /health` is unauthenticated and does not probe core; the deploy verification performs an mTLS upstream check.
- For `403 ADMIN_LAN_ONLY`, inspect `ADMIN_LAN_CIDRS` and the reverse proxy's `X-Real-IP`.
- `403 EDGE_AUTHORITY_DENIED` means the token payload did not carry a required role/authority; core may still accept a token the edge refuses.
- Backup policy changes normally return `202 PENDING_REVIEW`; a second user supplies the `approvalRequestId`.

## 7. Status and deviations

### Implemented

- LAN-only ingress with CIDR guard and firewall alignment.
- Complete admin forwarding surface with strict schemas and a single translation table.
- mTLS pool, channel confinement, retries, trace/identity headers, LSN propagation and rate-limit-header relay.
- Advisory session shape/authority guards, cookie mode with session-bound CSRF, search/academy/backup/upload limiters (shared Redis when configured).
- Multipart parsing with magic-byte validation, hashed raw upload and raw download disposition/CSP.
- Sandbox Studio proxy and Live-parity mirror resolved through regular route/schema/mapper validation (no raw passthrough).
- Provider-identity fields on gateway/credential/route/attempt/sandbox responses and provider filters pass through the strict contract translators.
- Report-engine 24 MB paths, object-storage console, Evolution config/workers/flags/policies and sandbox sync forwards.
- Optional loopback Prometheus metrics and structured access logs.

### Partial

- Edge authority gating is advisory and based on unsigned claims.
- Cookie mode is opt-in; otherwise the token remains in browser storage.
- Only AML, backup, system, object-storage and the grouped read/write guards are checked at the edge; core enforces every route.
- The staff settlement-fetch route is on the admin channel end to end; the injected-transport test is backed by `admin-edge config validate` and core route tests.

### Missing / deferred

- Edge-side JWT verification/revocation/MFA cache (deliberately avoided; core owns the key).
- Pool status/metrics beyond the process HTTP registry.
- A route manifest generated from the Rust table (the golden inventory and `routes check` are the current gates).

### Known risks

- A forged token with the right shape can pass the edge's AML/backup gate; core rejects it, but the edge response may differ from a pure authentication failure.
- The edge does not enforce per-call MFA, session revocation or per-user IP allowlists; core enforces session expiry/status/authorities but these additional controls remain unevenly implemented.
- The join-request KYB upload validates MIME/magic bytes at the edge, but core must still treat the file as untrusted.
- CORS is off unless configured; the LAN guard is the network control.
- Edge limiters use shared Redis fixed/sliding windows when `REDIS_URL`/`REDIS_NODES` is configured (bounded local fallback); per-session CSRF binding is wired; the Sandbox mirror runs in the same process as the Live admin edge and relies on the core plane fence/DB separation.

## 8. Verification and tests

```bash
cd backend-rs
cargo test -p admin-edge
cargo clippy -p admin-edge --all-targets -- -D warnings
```

Key suites:

- `src/http_tests.rs` (55+ HTTP tests): health/security headers, request-id echo, rate-limit headers, LAN guard, session shape/authority hints (incl. EdDSA shape acceptance/rejection), strict schemas, contract translation, 24 MB report paths, limiters (draft-6 headers, IPv6 /56 keying, auth failures only), backup limiter/status relay, sandbox pool/path/selector/mirror (Forward/Raw/Local/Upload), multipart upload forwarding and mismatch, upload length limits, cookie/CSRF (exact exemptions, refresh capture), CORS, min-LSN validation, academy team gate, relay vs declared status, trusted proxy, bulk approval/user fan-out, search limiter, report length cap, HEAD, logout, incident filters, unsupported methods, metrics, OPTIONS, unknown-path order, KYB headers, object-storage/legal hold, client-export audit, sandbox sync, translators, settlement fetch, refresh, adjustments/withdraw/change-password.
- `src/contract_tests.rs` (8 tests): every mapper emits only core keys, required canonical fields, unsupported decisions, user-create credential stripping, tiered commissions, environment dedupe/clamping, backup cron gaps.
- `src/routes.rs` unit tests: 450-route count, per-prefix counts, core-path channel check, documented inventory additions, no duplicate method+pattern.
- `src/auth.rs`, `src/config.rs`, `src/dispatch.rs`, `src/limits.rs`, `src/upload.rs`, `src/sandbox.rs`, `src/metrics.rs`: unit tests for token shape, environment validation, request-id/header rules, limiter windows, multipart scanning, sandbox path mapping and the loopback metrics listener.

There is no live PostgreSQL/Redis requirement; a live mTLS check is part of the deploy verification.

## 9. Source references

### Design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` section 2.1, service boundaries.
- `design/01-platform-architecture/payment_gateway_final_design-v5.md` section 16.3, admin API surface.
- `design/03-deployment/payment_gateway_deployment_and_guides_architecture.md` section 5, firewall policy.
- Edge contracts are documented in this part; the historical Rust port contract reference was removed in the 2026-12-23 R8 cleanup.

### Code paths

- `backend-rs/bins/admin-edge/src/main.rs` — binary/CLI, listener and state.
- `backend-rs/bins/admin-edge/src/routes.rs` — the 452-route table and guards.
- `backend-rs/bins/admin-edge/src/schemas.rs`, `contract.rs` — strict schemas and translation.
- `backend-rs/bins/admin-edge/src/dispatch.rs` — pipeline, forwarding, uploads, cookies.
- `backend-rs/bins/admin-edge/src/auth.rs` — session shape and authority hints.
- `backend-rs/bins/admin-edge/src/client.rs` — mTLS executor and core client.
- `backend-rs/bins/admin-edge/src/{sandbox,upload,limits,metrics,access_log,config}.rs`.
- `backend-rs/crates/pg-upstream/**`, `backend-rs/crates/pg-edge/**` — shared rules.

### Generated appendices

- `project-design/appendices/api-route-matrix.md`
- `project-design/appendices/env-and-config-matrix.md`

## 10. Change history

- 2026-12-19 (round-4 remediation): shared failure limiters mirror failures into local state and intersect shared/local peek results; fixed/sliding shared checks degrade consistently to bounded local budgets; static CSRF helpers removed.

- 2026-11-03: initial canonical part (TypeScript `admin-back`).
- 2026-12-02: rewritten for `admin-edge` (Rust/ntex): 433-route table, strict Rust schemas/contract, shared `pg-upstream` client, sandbox/Evolution/report/storage forwards, real Rust tests, and the admin-channel settlement-fetch route.
- 2026-12-05: fixed public admin access. The edge LAN guard defaulted to loopback/RFC1918 even when the public vhost had no allowlist, so a public login got `403 ADMIN_LAN_ONLY`. `pg-deploy-plan` now renders `ADMIN_LAN_CIDRS` from `LAN_ALLOWED_CIDRS`, and `0.0.0.0/0,::/0` for an explicitly acknowledged public admin deployment. Verified by a public `POST /api/v1/admin/auth/login` for `salem@pg.dev` returning 200.

## Campaign v2 (2026-12-08)

- The multipart parser rejects a crafted part whose delimiter immediately follows the header block
  with `400 UPLOAD_INVALID` instead of slicing with `end < start` (authenticated panic/500 removed).

## 2026-12-17 audit remediation

- Route table now 450 rows (provider-policy added; prior doc count 433 was stale relative to the route assertions). Mirror `/mirror/*` resolves Forward/Raw/Local/Upload handlers through the normal route/schema/mapper/authority pipeline on `Plane::Sandbox`; raw body passthrough removed.
- Session shape accepts HS256 and EdDSA (86-char signature) without verifying signatures; `/auth/refresh` captures the rotated token into the cookie in cookie mode; cookie-exempt paths match exactly to prevent suffix bypass; session-bound `x-pg-csrf` validation is wired.
- Settlement-fetch is a valid admin-channel core route (`/internal/admin/checkout/...`, `finance:read`); the earlier channel-defect risk note is resolved. Edge limiters use shared Redis windows when configured. Verification: `admin-edge` 152 tests pass, clippy clean; round-3 remediation added cookie-CSRF/rate-limit coverage (see TRACKER).

## 2026-12-28 — Admin detail-page forwards

- Added forwarding rows for `GET /applications/:id/summary` and `GET /payment-links/:id`; updated `applications` prefix count 5 → 6 and `payment-links` 2 → 3. The JSON forwarding table is now **452 rows**. GL account detail query schema accepts `page`/`pageSize` and forwards them to core.

## 2026-12-29 — Financial integrity routes

- Added four forwarding rows under `/finance/integrity/*` (`POST_INVENTORY_ADDITIONS`), growing `/finance` from 18 to **22** and total JSON forwarding rows from 452 to **456** (`admin-edge` tests 159/159 pass).
