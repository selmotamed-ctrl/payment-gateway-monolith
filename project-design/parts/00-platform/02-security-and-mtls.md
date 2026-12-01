---
id: platform.security
title: Security and mTLS
status: partial
confidence: high
last_verified: 2026-12-01
verified_against: ts-retirement+evolution
code:
  - backend-rs/bins/core-rs/src/**
  - backend-rs/crates/pg-mtls/src/lib.rs
  - backend-rs/crates/pg-domain-auth/src/**
  - backend-rs/crates/pg-edge/src/**
  - backend-rs/bins/admin-edge/src/**
  - backend-rs/bins/merchant-edge/src/**
  - backend-rs/bins/pgctl/src/**
  - backend-rs/crates/pg-deploy-plan/src/**
  - backend-rs/crates/pg-crypto/src/**
  - backend-rs/crates/pg-egress/src/**
  - backend-rs/crates/pg-flow-engine/src/**
  - backend-rs/crates/pg-domain-flow/src/**
  - backend-rs/bins/pgctl/src/pki/**
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#22-mutual-tls-mtls-inter-service-transport-architecture
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#12-fourteen-engineering-safeguards-inter-service-double-validation--stride-threat-model
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#101-the-14-code-level-engineering-safeguards
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#102-complete-24-item-stride-threat-register
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#21-service-roles-boundaries-and-security-constraints
  - design/90-archive/delivery-logs/opencode_technical_delivery_design.md#41-core-back-mtls-server--channel-bound-cn-guard
tests:
  - backend-rs/bins/core-rs/tests/**
  - backend-rs/crates/pg-guard/tests/**
  - backend-rs/bins/admin-edge/src/**
  - backend-rs/bins/merchant-edge/tests/**
  - backend-rs/bins/core-rs/tests/migrate_pg.rs
  - backend-rs/bins/checkout-edge/tests/**
  - backend-rs/bins/backup-daemon-rs/tests/**
gaps:
  - Session JWTs are stateless for normal requests, with a durable `session_revocations` table and optional Redis check; there is still no per-call MFA claim enforcement.
  - API-token scopes are stored but not enforced per merchant endpoint.
  - Merchant internal routes use per-route authority guards on the sensitive surfaces (2026-11-16 review); API-token scopes are only enforced on `/external/*`.
  - Google OIDC login returns 501.
  - Storage mTLS certificates are generated but not consumed by PostgreSQL/Redis.
  - The backup daemon certificate environment names are not aligned with core.
  - "Residual (GAP-019): httpOnly cookie storage is opt-in (`SESSION_COOKIE_MODE`, default off) and exists for admin and merchant only; the Fake Rails tester portal still keeps its token in localStorage."
  - "Residual (GAP-027): without `REDIS_URL`, or while Redis is failing, throttle counters and the revoke list degrade to per-process memory (deliberate availability-over-strictness); the durable MFA guarantee remains the attempt counter on `mfa_challenges`."
  - "Residual (GAP-026): the PCI scope statement and the deploy-config PAN guard exist, but the core-back PAN guard (rail registration and request-field rejection) is not implemented."
---

# Security and mTLS

## 1. Purpose and scope

This part records the actual security controls of the platform: the TLS and mutual-TLS configuration, channel-bound certificate identity, bearer authentication and authority checks, MFA and revocation behavior, maker-checker enforcement, secret storage and redaction, SSRF protections, webhook verification, edge LAN controls and the deployment PKI.

It describes what the code enforces, not what the historical designs aspired to. Where the historical documents claim a control that is only partially wired, the limitation is stated explicitly.

## 2. Design intent (extracted and synthesized from ./design)

The historical design is a zero-trust seven-service architecture:

- `core-back` is the only service with database and KMS access and the only service that executes outbound money-moving calls.
- The three edge backends are untrusted from core's point of view. They authenticate to core with distinct client certificates whose common names are bound to namespaces: `admin-back`, `merchant-back`, `checkout-back`.
- Core independently re-validates every payload, token, user/merchant state, authority, amount, link state and maker-checker invariant. Compromising an edge must not be enough to move money or elevate authority.
- Fifteen engineering safeguards are specified: prototype-pollution-safe `recursiveSet`, promise-cached consumers, single-flight token refresh, jittered refresh timers, atomic rotated-refresh persistence, per-step timeouts, strict money-step retry boundaries, raw-text-first parsing, multi-layer secret redaction, SSRF/DNS-rebinding protection, host-pinned credentials, distributed invalidation, destination-correct encoding, final-URL re-validation, and edge-to-core double validation.
- Maker-checker is enforced at the database constraint/trigger, the approval service and the HTTP middleware. A checker must differ from the maker; system automation can never check.
- Browser callbacks and return URLs are untrusted hints. Webhooks are verified with constant-time signatures across active secret versions, source IP allowlists and replay windows.
- Secrets are write-only to clients, encrypted at rest with AES-256-GCM, bound to a key id, redacted from logs, and never exported in configuration.

## 3. As-built architecture

### 3.1 TLS 1.3 server and client

`core-back/createHttpsServer()` reads the server key, server certificate and internal CA from `MTLS_SERVER_KEY_PATH`, `MTLS_SERVER_CERT_PATH` and `MTLS_CA_CERT_PATH`. A missing file aborts startup with a message instructing the operator to run `bun run generate-mtls-certs`.

The server is created with Node's `tls.createServer`:

```ts
tls.createServer({
  key: readSecretFile("mTLS server key", env.MTLS_SERVER_KEY_PATH),
  cert: readSecretFile("mTLS server certificate", env.MTLS_SERVER_CERT_PATH),
  ca: [readSecretFile("internal CA certificate", env.MTLS_CA_CERT_PATH)],
  requestCert: true,
  rejectUnauthorized: true,
  minVersion: "TLSv1.3",
});
```

A plain `http.Server` is created around the Express app, and every `secureConnection` socket is fed into it. TLS handshake errors are logged without certificate material. `x-powered-by` is disabled.

The edge backends use `https.Agent` with:

- `cert`, `key` and `ca` read from their client certificate paths.
- `minVersion: "TLSv1.3"` and `maxVersion: "TLSv1.3"`.
- `rejectUnauthorized: true`.
- keep-alive with 30-second keep-alive and 64 maximum sockets.
- the request timeout from `CORE_REQUEST_TIMEOUT_MS`.

The edge sets SNI `servername` only when the core URL host is not an IP literal. A core server certificate must therefore contain the DNS/IP identity used by `CORE_BACK_URLS`.

### 3.2 Channel-bound common-name guard

`requireEdgeIdentity(expectedCn)` runs before every internal namespace router. It:

1. Reads `request.socket` as a `TLSSocket`.
2. Rejects with `401 MTLS_UNAUTHORIZED` if `socket.authorized` is false.
3. Reads the peer certificate subject CN; array CNs use the first entry.
4. Rejects with `401 MTLS_UNAUTHORIZED` if the CN cannot be inspected.
5. Rejects with `403 FORBIDDEN_SERVICE_IDENTITY` if the CN differs from the expected edge name.

The bindings are exactly:

```text
/internal/admin/*     -> admin-back
/internal/merchant/*  -> merchant-back
/internal/checkout/*  -> checkout-back
```

There is no mapping from a certificate to a specific core node or tenant. One certificate per edge role is the trust unit.

### 3.3 Bearer authentication

`authenticate()` resolves a bearer token in two modes:

1. **`pg_live_...` API token.**
   - SHA-256 hashes the token and looks up `AccessToken` by `tokenHash`.
   - Rejects an unknown token with `401 ACCESS_TOKEN_INVALID`.
   - Rejects a revoked token with `401 ACCESS_TOKEN_REVOKED`.
   - Reads scopes from `AccessToken.scopes`.
   - If `ipWhitelistEnabled`, resolves the client IP from `x-real-client-ip` first and checks it against `AccessTokenIp.cidr` entries; failure is `403 ACCESS_TOKEN_IP_NOT_ALLOWED`.
   - Updates `lastUsedAt`.
   - Returns a principal with `kind: "apiToken"`, `role: "MERCHANT_API"`, the token merchant/application, and the scopes as both authorities and scopes.

2. **Session JWT (anything else).**
   - Verifies the HS256 signature, issuer `payment-gateway-core` and a channel audience: `payment-gateway-admin`, `payment-gateway-merchant` or `payment-gateway-checkout` (the old shared `payment-gateway-edge` audience is rejected). The admin router additionally requires the admin channel and the merchant router the merchant channel (`401 SESSION_AUDIENCE_INVALID`).
   - Rejects a session whose `jti` is on the revoke list with `401 SESSION_REVOKED`.
   - Rejects an invalid or expired token with `401 SESSION_INVALID`.
   - Loads the user and rejects a missing user with `401 SESSION_USER_MISSING`.
   - Rejects a non-`ACTIVE` user with `403 SESSION_USER_INACTIVE`.
   - Reads `authoritiesMap` from the database, not from the JWT; empty authorities are rejected with `403 SESSION_AUTHORITIES_EMPTY`.
   - Returns `kind: "session"`, user id, role, merchant id, authorities and `sessionId` equal to the JWT subject.

(Superseded for MFA: challenges are now rows in `mfa_challenges`, 5-minute lifetime; the `mfa-challenge` HKDF purpose no longer signs a challenge token. See section 11.) The session key and the legacy MFA-challenge key are derived with HKDF-SHA256 from `KMS_MASTER_KEY` using the purposes `session-signing` and `mfa-challenge`. Session lifetime is 12 hours; MFA challenge lifetime is 10 minutes. The JWT includes a `mfa` boolean claim and an `appScopeIds` array.

### 3.4 Actual MFA, revocation and IP behavior

| Control | Admin | Merchant | API token | Notes |
| :--- | :--- | :--- | :--- | :--- |
| Password login | Yes | Yes | N/A | bcrypt cost 12 |
| MFA challenge issued when `user.mfaRequired` | Yes | Yes | N/A | 6-digit code, HMAC stored on the `mfa_challenges` row; code and full phone encrypted in the notification row; no phone -> `409 MFA_DESTINATION_MISSING` |
| MFA enforced on every request | No | No | N/A | `resolveSessionPrincipal` does not inspect `claims.mfa` |
| Session revocation | No per-session revocation | No per-session revocation | Yes, `revokedAt` | Disabling a user blocks the next request because the user is re-read; changing a password does not invalidate existing JWTs |
| IP allowlist | Edge LAN CIDR only | API token CIDR only | Yes | Core does not enforce an admin IP list |
| Authority source | DB `authoritiesMap` | DB `authoritiesMap` | Token scopes | Session JWT authorities are not trusted for authorization decisions |
| Google OIDC | N/A | 501 | N/A | Merchant `/auth/google` is a stub |

The `pg_live_` token IP check trusts `x-real-client-ip` (always overwritten by the edge with the validated resolved IP; core's `edgeReportedClientIp` falls back to `request.ip` for an invalid value) without checking that the immediate peer is a trusted proxy. That is acceptable only because core is expected to be reachable solely through the mTLS edge and a private network; a direct core access path would make the header spoofable.

The admin edge also enforces `ADMIN_LAN_CIDRS` through `enforceLanAccess`, resolving the client IP through `TRUSTED_PROXY_CIDRS`. That is an edge control; core itself has no admin IP guard.

### 3.5 Authority enforcement

Most admin internal routes call `requireAuthorities(request, [...])` per handler. The semantics are OR: any one of the listed authorities (or `*`) satisfies the requirement. The authority list is read from the database-backed principal. Examples:

- `security:read` for users/audit/backups overview.
- `merchant:read` / `merchant:write` for merchant surfaces.
- `kyb:read` / `kyb:write`, `compliance:read` / `compliance:write`.
- `approval:read` and `approval:check` / `approval:write`.
- `gateway:read` / `gateway:write`, `gateway:test`.
- `settings:read` / `settings:write`, `finance:read` / `finance:write`, `cashout:read` / `cashout:review`.
- `case:read` / `case:write`, `operator:read` / `operator:write`.

Not every authenticated admin route has a specific authority. `GET /stats/overview`, `POST /stats/export-audit`, `GET /options/:kind` and the current-user academy progress/exam routes require only a valid back-office session (the team view requires the `SECURITY_ADMIN` role). See `01-core-back/01-api-surface.md`.

The admin edge's `requireAuthorities` parses unverified JWT claims only to hide/deny screens early. It normalizes a small role-to-authority alias map for `COMPLIANCE`/`MLRO`. Core is the authority.

Merchant internal routes authenticate, require a `merchantId` binding, and use `merchantIdOf(request)` to scope queries. The sensitive surfaces now call `assertMerchantAuthority` per route (wallets, applications, links, payments, disputes, cash-outs, users, tokens, credential sets, POS, onboarding, webhooks and the report engine), and application-scoped users are narrowed with `withAppScope` / `assertApplicationInScope`. API-token scopes are still a separate, narrower catalogue enforced on `/external/*`; `requireMerchantScope` remains exported for compatibility but has no production caller. As of 2026-11-16, all merchant reads and writes reviewed in the security sweep carry a route guard; new routes must follow the deny-by-default pattern.

The 2026-11-16 sweep also tightened the staff surface: AML mutations (match disposition, case evidence, case proposal, rule creation) require `aml:write` / `compliance:write` (or the COMPLIANCE/MLRO role) rather than the read-level confidential guard, gateway-version configuration writes require the version to be `DRAFT`, operator-case bodies are redacted before they leave core, credential-set and gateway responses no longer select ciphertext columns, and the object-storage KEK has no deterministic production fallback.

Checkout internal routes are intentionally unauthenticated: the long link key and attempt id are capabilities, and the payer must not need an account. The checkout edge validates the shape and forbids monetary fields; core re-validates and resolves the amount from `payment_links.amount`.

### 3.6 Maker-checker enforcement

There are three enforcement layers:

1. **Database:** `approval_requests_checker_not_maker_insert` is a `CHECK` constraint, and `approval_requests_checker_not_maker_update` is a `BEFORE UPDATE` trigger. Both are in the PostgreSQL baseline migration.
2. **Middleware:** `actorFromRequest` requires a human user id, rejects `SYSTEM_AUTOMATION` as an actor, and computes `isChecker` from `approval:check`. `assertCheckerIsNotMaker` rejects equal or missing maker/checker ids. `assertCheckerAuthority` requires the checker authority.
3. **Execution:** `executeApprovalSubject` re-checks that the checker is not the system automation principal, that a checker exists and that maker != checker before dispatching to a subject-specific handler.

The approval endpoint additionally applies domain checks:

- An admin-assisted join request prepared by the same operator cannot be checked by that operator.
- Merchant approvals restrict the checker role by payload domain via `merchantApprovalCheckerAllowed`.
- Backup policy approvals require the daemon to be configured and are executed out of band by the backup route.

The executable subject coverage is uneven. `executeApprovalSubject` handles `AML_CASE`, `OPERATOR_CASE`, `ADJUSTMENT`, `REGULATORY_REPORT`, `REPORTING_RULE`, `AML_RULE`, `JOIN_REQUEST`, `MERCHANT`, `COMMISSION_PROFILE`, `VELOCITY_RULE`, `USER` and `GATEWAY_VERSION`. Any other subject type throws `409 NO_EXECUTABLE_SUBJECT`. `BACKUP_POLICY` is handled specially in the approve route. `APPLICATION` approvals are created by the merchant route but have no handler, so they remain `PENDING_REVIEW` and cannot be executed. Cash-out processing and some settings/commission/velocity writes execute under a single authority-holding actor rather than through the approval queue; see `01-core-back/01-api-surface.md` for the exact list.

### 3.7 Secrets and cryptographic material

- The vault encrypts with AES-256-GCM, a random 12-byte IV and the key id as additional authenticated data. The payload is `keyId:iv:authTag:ciphertext` in base64 segments.
- The master key resolution supports `KMS_MASTER_KEY` as a 32-byte value, a base64 32-byte value, a `keyId:base64key` value, or a JSON key map. `KMS_KEYS_JSON` can hold multiple direct 32-byte keys.
- A non-32-byte master secret is SHA-256 hashed once; per-key material is derived with HKDF-SHA256 using the key id and the context `payment-gateway:vault:aes-256-gcm:v1`.
- Redaction covers exact sensitive names (`password`, `secret`, `token`, `otp`, `cvv`, `pan`, `authorization`, `apikey`, `webhooksecret`, `clientsecret`, `privatekey`), a broad sensitive-name pattern, literal decrypted secrets (longest first), and Luhn-valid 12-19 digit sequences.
- Credential sets store encrypted entries in `entriesCiphertext`; the API never returns a secret, only write/replace/verify operations.
- KMS material is core-only. Edge services receive only their client certificate, key and CA. Deploy writes database and KMS values only to the core host.

`CryptoEngine` implements the signing side of the declarative crypto profiles: HMAC-SHA256/512, RSA-SHA256 and SHA-256, with UTF8/HEX/BASE64 key decoding and HEX_LOWER/HEX_UPPER/BASE64 output. Canonicalization modes include `MOAMALAT_SECURE_HASH`, `DPAY_WEBHOOK_VERIFY`, `PLUTU_CALLBACK_HASH`, `MYPAY_RAW_BODY`, `SORTED_KEY_VALUE_AMP`, `TIMESTAMP_DOT_RAW_BODY`, `SORTED_VALUES_HASH`, `TEMPLATE_STRING`, `JSON_CANONICAL` and `RAW_BODY`. Signature comparison is constant-time via SHA-256 hashing plus `timingSafeEqual`.

### 3.8 SSRF and outbound hardening

Outbound gateway calls run through `StepExecutor` and/or `ApiConsumer`. Both enforce:

- **HTTPS only**, except for the explicitly scoped Fake Rails host.
- **Host allowlist:** the final URL host must appear in the gateway version's `allowed_hosts`. An empty list fails closed (`HOST_ALLOWLIST_EMPTY`) unless `ALLOW_EMPTY_OUTBOUND_HOST_ALLOWLIST=true`; private/loopback/link-local literals are blocked at compile time unless `allowPrivateHosts`.
- **No userinfo, no fragments, no backslashes, no encoded path separators, no `.`/`..` traversal.**
- **No control characters** in URLs, headers, query keys/values.
- **No redirects:** fetch uses `redirect: "manual"` and a 3xx response becomes `GATEWAY_REDIRECT_BLOCKED`.
- **DNS resolution guard:** for a hostname, every resolved address must be public. The blocked IPv4 ranges include `0.0.0.0/8`, `10/8`, `100.64/10`, `127/8`, `169.254/16`, `172.16/12`, `192.0.2/24`, `192.168/16`, `198.18/15`, `198.51.100/24`, `203.0.113/24`, multicast and reserved ranges. IPv6 blocks loopback, unspecified, IPv4-mapped/compatible, NAT64, discard, Teredo, 6to4, unique-local, link-local, multicast and documentation ranges.
- **Fake Rails exception:** only when `ALLOW_FAKE_RAILS_HOSTS=true`, the host is in `FAKE_RAILS_ALLOWED_HOSTS`, and the same host is in the gateway version's `allowed_hosts`. The exception is exact-host, not a CIDR.
- **Response cap:** default 2 MiB, enforced both by `Content-Length` and by streaming byte count.
- **JSON depth cap:** 64 by default.
- **XML DTD/entity block:** a response containing `<!DOCTYPE` or `<!ENTITY` is rejected.
- **Timeouts:** per-step `timeout_ms` or the consumer timeout, implemented with `AbortController`.
- **Retry boundary:** a `MOVES_MONEY` step always has one attempt. Timeouts, resets and 5xx on a money step become `UNKNOWN`, not retries. Non-money steps may retry according to the declarative policy.

`ApiConsumer` also blocks authentication errors on safe pre-money steps by refreshing once and retrying, with a single-flight refresh promise. Refresh timers use ±10% jitter and are unref'd. The newer refresh token is persisted before the refresh promise resolves.

### 3.9 Webhook verification

The inbound channel flow is:

1. Checkout edge captures the raw bytes and a small forwardable header set.
2. Core resolves `ConfirmationChannel` by `pathToken`.
3. Core checks the gateway code and the bound environment are enabled.
4. Core computes a dedupe key from `channel.id` and the raw body, creates an `inbound_events` row, and correlates the attempt from the channel's selector.
5. `PrismaCallbackVerifier` checks the source IP allowlist, timestamp tolerance (default 300 seconds), correlation, and the channel verification method.
6. For `IP_ONLY` or `NONE_PLUS_INQUIRY`, the callback is accepted only as `mustInquire`; the engine then performs an inquiry before trusting the result.
7. For signed methods, the signature is verified in constant time against every active secret version of the attempt's credential set.
8. Evidence is built from the payload plus derived status/reference/amount/currency and the attempt environment; raw payload fields may not overwrite the derived status/amount/currency.
9. The engine applies the trusted-success facts and posts the ledger only when status, reference, amount tolerance, currency and environment all match.

The inbox stores `content-type` and `content-length` in `redactedHeadersJson`, not the full signature header set. The live request path verifies with the full request headers before responding, so the synchronous path is correct; the inbox worker's replay path has less header material. That is recorded as a gap for asynchronous replay.

### 3.10 Edge controls

- `admin-back` runs `enforceLanAccess` on `/api/v1/admin`, using `ADMIN_LAN_CIDRS` and trusted proxy CIDRs.
- Admin auth has a 10-request/15-minute limiter; admin protected routes have a 600-request/60-second limiter.
- Merchant auth has a 20-request/15-minute limiter; portal API 300/60s; external API 120/60s.
- Checkout pay has 120/60s; inbound webhook has 600/60s.
- Upload limits: admin 20 MiB, merchant 10 MiB, checkout inbound 1 MiB at the edge (`MAX_INBOUND_BODY_BYTES`); core raw-body limit is 25 MiB.
- KYB uploads are checked by declared MIME and magic bytes in both the edge and core; core stores the detected type, not the declared one.
- The admin edge's authority guard is advisory; core re-checks authorities.
- CORS: admin-back and merchant-back emit no CORS headers unless `CORS_ALLOWED_ORIGINS` is set; checkout-back is permissive without credentials unless it is set. The source of truth for browser safety is the reverse proxy/CSP and the bearer-token model, not CORS.

## 4. Contracts and invariants

1. **No plaintext core listener.** `core-back` only exposes the `tls.Server` created by `createHttpsServer`. Tests may call `createApp()` directly, but production startup does not.
2. **No edge database credentials.** Env isolation tests assert that `DATABASE_URL`, `KMS_MASTER_KEY` and other core-only variables are absent from edge plans.
3. **Certificate identity is namespace identity.** A valid certificate from the internal CA is not enough; the CN must match the namespace.
4. **Authorities come from core's database.** The edge may decode a JWT to hide a screen, but cannot grant access.
5. **Maker-checker is never relaxed for automation.** `SYSTEM_AUTOMATION` may draft but may never check.
6. **Money steps never auto-retry.** This is enforced in both `StepExecutor` and `ApiConsumer`.
7. **Secrets are write-only.** No route returns a credential value; verification returns a verdict, not the secret.
8. **Payload validation is repeated in core.** Edges validate for UX; core re-parses with Zod and enforces business invariants.
9. **Client-supplied amount/currency is rejected on checkout.** The edge calls `assertNoMonetaryFields`; core reads the amount from the link.
10. **SSRF is default-deny.** The Fake Rails exception requires three simultaneous conditions and is exact-host.

## 5. Data / API / config / deployment surface

### 5.1 Certificate inventory

| Certificate | Common name | Consumer | Purpose |
| :--- | :--- | :--- | :--- |
| `internal-ca.crt/key` | CA | Core server, all edges, backup daemon | Signs and verifies internal certificates |
| `core-back.crt/key` | Server identity (SAN: core DNS/IPs) | `core-back` | TLS server |
| `admin-back-client.crt/key` | `admin-back` | `admin-back` | mTLS client to core |
| `merchant-back-client.crt/key` | `merchant-back` | `merchant-back` | mTLS client to core |
| `checkout-back-client.crt/key` | `checkout-back` | `checkout-back` | mTLS client to core |
| Backup daemon certificate/key | Daemon identity | `pg-backup-daemon` | mTLS server for core backup client |
| Storage client certs | Storage roles | Generated by deploy | PostgreSQL/Redis mTLS where configured |
| `object-storage-daemon.crt/key` | `object-storage-daemon.internal` | `pg-object-storage-daemon` | mTLS server for the shared vault |
| `object-storage-client.crt/key` | `object-storage-client` | Core nodes and `pgbackup` | mTLS client to the shared vault |

### 5.2 Security env keys

- `MTLS_CA_CERT_PATH`, `MTLS_SERVER_CERT_PATH`, `MTLS_SERVER_KEY_PATH` on core.
- `MTLS_CA_CERT_PATH`, `MTLS_CLIENT_CERT_PATH`, `MTLS_CLIENT_KEY_PATH` on edges.
- `KMS_MASTER_KEY` (minimum 16 characters), optional `KMS_KEYS_JSON`.
- `TRUST_PROXY` on core; `TRUSTED_PROXY_CIDRS` and `ADMIN_LAN_CIDRS` on the edges.
- `BACKUP_DAEMON_CA_CERT_PATH`, `BACKUP_DAEMON_CLIENT_CERT_PATH`, `BACKUP_DAEMON_CLIENT_KEY_PATH`.
- `ALLOW_FAKE_RAILS_HOSTS`, `FAKE_RAILS_ALLOWED_HOSTS`.
- `ACCESS_TOKEN`-related fields live in the database, not env.

### 5.3 Security-relevant routes

- Public within channel: `GET /internal/admin/health`, `GET /internal/merchant/health`, `GET /internal/checkout/health`, admin/merchant auth login and MFA routes, merchant registration/verify/accept-invitation, checkout pay/return/inbound.
- Authenticated: all other merchant routes and all admin routes after `router.use(requireAuthentication)`.
- Authorities: most admin business routes call `requireAuthorities`; backups and approvals are the most sensitive. The documented authenticated-only exceptions are the dashboard overview/export-audit, options and current-user academy progress/exams (the academy team view requires the `SECURITY_ADMIN` role).
- Maker-checker: `POST /internal/admin/approvals/:id/approve`, `/reject`, plus proposal routes.
- Raw body: `/internal/checkout/inbound*`, `/internal/merchant/onboarding/kyb-documents`, `/internal/admin/reconciliation/upload`, `/internal/admin/join-requests/:id/kyb-documents`.

## 6. Operational usage

### 6.1 Generate and rotate PKI

```bash
cd core-back
bun run generate-mtls-certs
```

The script writes the CA, server and three client certificates under `core-back/certs/`. Deploy regenerates or rotates the same material per environment. A certificate rotation must keep the old client certificate valid until every edge node has switched, or a rolling restart will produce `CORE_TLS_ERROR` handshakes.

### 6.2 Verify channel isolation

1. Use the admin client certificate against `/internal/merchant/...`; expect `403 FORBIDDEN_SERVICE_IDENTITY`.
2. Use a certificate signed by a different CA; the TLS handshake must fail.
3. Use no client certificate; the handshake must fail.
4. Use an authorized certificate with no bearer where the route requires one; expect `401 AUTH_REQUIRED`.

### 6.3 Verify a `pg_live_` token

1. Create a token in the merchant portal; the plaintext is returned once.
2. Call `/api/v1/external/*` with `Authorization: Bearer pg_live_...`.
3. If the token has an IP allowlist and the request comes from another address, expect `403 ACCESS_TOKEN_IP_NOT_ALLOWED`.
4. Revoke with `DELETE /internal/merchant/tokens/:id`; the next call must return `401 ACCESS_TOKEN_REVOKED`.

### 6.4 Emergency controls

- Disable a user by setting `status` away from `ACTIVE`; the next session request is rejected because the user is re-read.
- Revoke an API token with `revokedAt`; the next API request is rejected.
- Suspend a merchant; checkout resolves the environment from merchant status, and active links become unavailable according to the link/state checks.
- A suspected session compromise cannot be revoked per session; rotate `KMS_MASTER_KEY` or disable the user. Rotating the master key invalidates all sessions and makes existing vault ciphertext unreadable unless the old key is retained as a key id in `KMS_KEYS_JSON`.

## 7. Status and deviations

### Implemented

- TLS 1.3 mTLS server and clients with CA verification.
- Channel-bound CN authorization for the three internal namespaces.
- Database-backed authority checks on the admin namespace.
- `pg_live_` revocation and optional IP allowlists.
- Maker-checker at database, middleware and execution layers.
- AES-256-GCM vault with per-key derivation, write-only secrets and multi-layer redaction.
- SSRF guards in both `StepExecutor` and `ApiConsumer`, including scoped Fake Rails behavior.
- Signed/IP/inquiry webhook verification with replay and environment checks.
- Edge LAN guard, rate limits, upload signature checks and raw-body preservation.

### Partial

- **Session lifecycle.** JWTs are stateless with a 12-hour TTL. There is no session table, no per-session revoke and no per-request MFA assertion. Disabling a user is the effective emergency stop.
- **Merchant authorization.** Merchant routes scope by `merchantId` but do not enforce per-route authorities or token scopes. This is broader than the design.
- **Approval execution.** Some subject types have no executable handler; `APPLICATION` is the clearest example. Some money-adjacent writes bypass the approval queue.
- **Admin IP enforcement.** The CIDR check is at `admin-back`; a direct mTLS call that bypasses the edge is not IP-restricted.
- **Backup/storage mTLS.** The backup control plane is mTLS-capable but the provisioner variable names are mismatched; storage certificates are not consumed by PostgreSQL/Redis.
- **Inbound replay.** The inbox stores a reduced header set, which limits asynchronous signature replay.

### Missing / deferred

- Google OIDC login (501).
- A session-revocation list or token-version claim.
- Per-endpoint merchant scopes and authority checks.
- A universal approval handler for `APPLICATION`, `CASHOUT_REQUEST`, `GATEWAY`, `CREDENTIAL_SET`, `KYB_DOCUMENT`, `PLATFORM_SETTING` and similar subject types.
- Hardware KMS/HSM integration; the current KMS is an environment master key or an injected `VaultKms` resolver.
- Data-loss-prevention or outbound secret scanning beyond redaction.
- Full gateway wire-log redaction pipeline; step logs are redacted, but no separate wire log database exists.

### Known bugs / risks

- **Code gap:** `resolveSessionPrincipal` ignores the `mfa` claim, so MFA is a login gate, not a per-call assertion.
- **Code gap:** the `x-real-client-ip` header is trusted by the API-token IP check without verifying that the peer is the edge. Core's private-only boundary is the compensating control.
- **Code gap:** `requireMerchantScope` is dead code in production.
- **Code gap:** `auth/me` in both admin and merchant routers returns a static platform name/version and is not behind the authentication middleware in the admin router (it is registered before `router.use(requireAuthentication)`).
- **Documentation gap:** historical v5 §2.2 states that core checks revocation, MFA and IP allowlists on every call; the actual behavior is narrower, as above.

## 8. Verification and tests

- `core-back/test/phase1-mtls-and-schema.test.ts` verifies the PKI material and schema.
- `core-back/test/exhaustive/05-api-matrix/mtls-channel-isolation.test.ts` verifies the namespace/CN matrix.
- `core-back/test/exhaustive/08-security-edge/stride-24-and-15-safeguards.test.ts` covers the STRIDE/safeguard catalog at the unit level.
- `core-back/test/exhaustive/03-transforms-crypto/crypto-profiles-and-vault.test.ts` covers encryption, key derivation, canonicalization and redaction.
- `core-back/test/fake-rails-allowlist.test.ts` covers the three-condition SSRF exception.
- `core-back/test/runtime/raw-body.test.ts` covers opaque body preservation.
- `admin-back/test/env-isolation.test.ts`, `merchant-back/test/env-isolation.test.ts` and `checkout-back/test/env-isolation.test.ts` assert the secret boundary.
- `admin-back/test/mtls-client.test.ts`, `merchant-back/test/mtls-client.test.ts` and `checkout-back/test/mtls-client.test.ts` cover the client transport.

No test run was performed for this documentation change. Integration suites that need PostgreSQL/Redis or live certificates are environment-dependent.

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §2.1 service roles, §2.2 mTLS transport, §12 safeguards and STRIDE.
- `design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md` §10.1 fourteen safeguards, §10.2 STRIDE register, §15.2–§15.4 roles and four-eyes.
- `design/90-archive/delivery-logs/opencode_technical_delivery_design.md` §4.1 server/CN guard, §4.2 edge mTLS wrapper.
- `design/90-archive/superseded-architecture/Dynamic-Payment-Gateway-Management-Design-v2.md` §12 security.

### Code paths

- `core-back/index.ts` for TLS server configuration.
- `core-back/api/middleware/mtlsGuard.ts` for CN binding.
- `core-back/api/middleware/authDoubleCheck.ts` for bearer/session/API-token resolution.
- `core-back/api/middleware/makerCheckerGuard.ts` for maker/checker guards.
- `core-back/lib/auth/index.ts` for JWT/MFA derivation.
- `core-back/engine/crypto/Vault.ts` and `CryptoEngine.ts` for encryption, signing and redaction.
- `core-back/engine/apiConsumer/compileUrl.ts`, `ApiConsumer.ts`, `fakeRailsAllowlist.ts` for SSRF and outbound controls.
- `core-back/engine/flow/StepExecutor.ts` for the step-level SSRF/retry controls.
- `core-back/engine/runtime/callbackVerifier.ts` for webhook verification.
- `admin-back/api/middleware/lanGuard.ts` and `authorityGuard.ts` for edge controls.
- `scripts/generate-mtls-certs.ts` for local PKI.

### Generated appendices

- `project-design/appendices/stale-claims-register.md` (SC-025, SC-026, SC-027)
- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/api-route-matrix.md`

## 10. Change history

- 2026-11-03: Initial canonical security part written against `5a24f6f+working-tree`; records actual MFA/revocation/IP enforcement and the merchant authorization gap.

## 11. Security hardening (2026-11-05)

### Authentication and authorization (core)
- MFA challenges are `mfa_challenges` rows (opaque UUID, HMAC-stored code, single-use, channel-bound, 5 guesses then a 15-minute cool-down, 5-minute expiry). Login throttles (per identifier, per IP, MFA per IP) use the shared auth state (`core-back/lib/auth/sharedState.ts`): Redis when `REDIS_URL` is set (shared by every core instance), otherwise, or when a Redis call fails, per-process memory; the DB attempt counter on `mfa_challenges` is the durable guarantee (GAP-027).
- Principal separation: staff and merchant principals cannot cross routers (`STAFF_PRINCIPAL_REQUIRED`, `MERCHANT_PRINCIPAL_REQUIRED`); API tokens may only call `/external/*`. Merchant authority catalogue, escalation guards and token expiry are described in the core API part.
- Authorities remain enforced by core. The edge guard is advisory but now deny-by-default. `*` is honoured at the edge only because core re-verifies; the edge cannot verify signatures because the key lives in core.

### Edge client IP and headers
- `TRUSTED_PROXY_CIDRS` defaults to loopback only (`127.0.0.0/8,::1/128`; deploy sets `127.0.0.1/32,::1/128` plus the node's own private address, `<NODE_PRIVATE_IP>/32`, because nginx proxies to the address the backend binds to; with loopback only, `x-real-ip` was ignored on a multi-host deploy and every client looked like the nginx host). `resolveClientIp` honours forwarded headers only from trusted peers and requires a single valid IP (`x-real-ip` preferred, `x-real-client-ip` fallback). The edge always overwrites `x-real-client-ip` towards core.
- Hand-written security headers on all edges: `nosniff`, `no-referrer`, `X-Frame-Options`, `frame-ancestors 'none'`, CORP, default `no-store`.
- Redaction now covers PII keys (email, phone, msisdn, iban, account number, names, identity, national id, passport, dob, address). `redactUrl` masks sensitive query values and path tokens (inbound path tokens, link keys, attempt tokens, `/logs/` ids, `/external/links/` keys).
- Limiters key on the resolved client IP, with an extra per-account limiter on admin login/MFA and merchant auth POSTs. Window envs: `AUTH_RATE_LIMIT_WINDOW_MS`, `ADMIN_RATE_LIMIT_WINDOW_MS`, `API_RATE_LIMIT_WINDOW_MS`, `EXTERNAL_RATE_LIMIT_WINDOW_MS`, `PAY_RATE_LIMIT_WINDOW_MS`, `INBOUND_RATE_LIMIT_WINDOW_MS`.
- Ops note: cross-origin development frontends need `CORS_ALLOWED_ORIGINS`.

### Outbound and inbound engine controls
See the core engine part: empty `allowed_hosts` fails closed, unkeyed SHA256 webhooks are rejected, timestamp requirements and capped unverified inbound storage.

### Still open
Fake Rails tester tokens stay in localStorage (GAP-019 residual); httpOnly cookies are opt-in (`SESSION_COOKIE_MODE`, default off); throttle and revoke state degrade to per-process memory without Redis (GAP-027 residual); the core-back PAN guard (GAP-026 residual). The `x-real-client-ip` trust in core still depends on the private mTLS boundary.

## Gap resolutions (2026-11-05)

- **Session identity, revocation and per-channel audience (GAP-019, GAP-020; RESOLVED).** `signSession(claims, channel)` mints HS256 tokens with a unique `jti` and the audience of the channel: `admin` -> `payment-gateway-admin`, `merchant` -> `payment-gateway-merchant`, `checkout` -> `payment-gateway-checkout` (`SESSION_AUDIENCES`). `verifySessionToken(token, channel?)` accepts any of the three audiences, or exactly the given channel, and exposes `jti`, `exp` and `channel` on `SessionClaims`. Because the audience changed, **sessions issued before this deploy (audience `payment-gateway-edge`) are rejected and every admin and merchant user must sign in again.** Revocation: `POST /internal/{admin,merchant}/auth/logout` calls `revokePrincipalSession`, which stores `revoked:<jti>` in the shared auth state until the token's own expiry (`core-back/lib/auth/revocation.ts`, 12 h bound), and `resolveSessionPrincipal` refuses revoked sessions. The edges proxy `POST /api/v1/admin/auth/logout` and the merchant equivalent; `admin-front` calls the admin logout best effort from its user store and always clears the local session.
- **Optional httpOnly session cookie (GAP-019).** `SESSION_COOKIE_MODE` (`true`/`false`, default `false`) and `SESSION_COOKIE_SECURE` (default `true`; set `false` only for plain-HTTP local development) are validated in the admin-back and merchant-back env. In cookie mode login/MFA responses set the token as an `HttpOnly; SameSite=Strict` cookie (`pg_admin_session` path `/api/v1/admin`, `pg_merchant_session` path `/api/v1/merchant`, 12 h, `Secure` unless disabled) and the body carries `sessionCookie: true` instead of `token`; the edge turns the cookie back into the `Authorization: Bearer` header it forwards to core when the caller sent none, so core verifies the same JWT. Cookie-authenticated unsafe methods must carry the `x-pg-csrf: 1` header (`403 CSRF_HEADER_REQUIRED`). The cookie is ignored entirely when the mode is off, and login/MFA are exempt from the CSRF conversion so a stale cookie cannot block a new sign-in. The fronts keep a non-secret `cookie-session` sentinel (`utils/security/sessionToken.ts`) and send the CSRF header instead of a bearer token. Bearer headers keep working unchanged in both modes. The mode is off by default; enabling it needs HTTPS (or `SESSION_COOKIE_SECURE=false` locally). The frontend logout revoke call has a 5-second timeout and clears the local session regardless.
- **Shared throttle state (GAP-027).** `core-back/lib/auth/sharedState.ts` exposes an `AuthStateStore` (`incrWindow`, `setFlag`, `flagRemainingMs`, `del`, `clear`) backed by Redis when `REDIS_URL` is configured and by a bounded in-memory store (20,000 entries, oldest half dropped under a key flood) otherwise or when a Redis call fails. Login, MFA and the revoke list use it; keys are hashed, never a clear identifier. The policy is availability over strictness: login keeps working during a Redis outage.
- **PCI scope (GAP-026, partially resolved).** `deploy/docs/pci-scope.md` is the normative scope statement: the gateway is out of PCI DSS cardholder-data scope by design (no PAN, CVV/CVC, PIN or track data is received, processed, stored or logged; only opaque processor tokens, statuses and at most last four digits plus brand). `deploy/lib/configSchema.ts` `panRailGuardProblems` makes `loadDeployConfig` reject any `deploy.env` key naming a PAN/CVV/card-number rail and any value holding a Luhn-valid 13-19 digit token. **Still open:** the core-back guard (rejecting PAN-capable rails at registration and PAN-shaped request fields, and redacting PAN-shaped log strings) is not implemented.
- **Still open.** GAP-023 (operator-supplied SHA256 values) and GAP-025 (real malware scanner).

## Remediation round 2 (2026-11-08): account lockout, staff invitation, uploads, revocation durability

- **Login throttle (GAP-053).** The lock is keyed on `identifier|ip` (`LOGIN_PAIR_POLICY`: 5 failures / 15 min, 15 min lock) with a much larger identifier-only ceiling (`LOGIN_IDENTIFIER_POLICY`: 50 failures). An anonymous caller can no longer lock a known account for its real user from another address; a successful login clears the pair bucket (`recordLoginSuccess(identifier, ip)`). The admin and merchant edges mirror this with `createAccountLimiters(accountOf)` (`{ perAddress, ceiling }`, failures-only counting via `skipSuccessfulRequests`) in `lib/authLimiters.ts`.
- **Staff creation (GAP-052).** A maker no longer chooses a staff member's password or phone. `POST /internal/admin/users` creates an `INVITED` user; the invitee sets their own password and phone through a single-use, vault-sealed invitation token (`POST /internal/admin/auth/accept-invitation`, public and rate-limited). The `status: ACTIVE` approval is refused until the invitation is completed, and the checker context shows the masked phone and the invitation state.
- **Uploads (GAP-054).** Both edges verify the session shape and expiry and apply a per-address limiter and a `Content-Length` pre-check before multer buffers a byte (`uploadGuards`; admin limit `UPLOAD_RATE_LIMIT_MAX`, default 20 per window).
- **Revocation durability (GAP-058).** A revoked session is written atomically to Redis (`SET ... PX`) and to the `session_revocations` table, so a Redis eviction or restart cannot resurrect it; the lookup falls back to the table. See `core.data` section 13.

## v38 execution-plane security (2026-11-13)

API tokens are bound to a plane: `pg_live_*` is refused on SANDBOX with `401 LIVE_TOKEN_ON_SANDBOX_PLANE` and `pg_test_*` is refused on LIVE with `401 SANDBOX_TOKEN_ON_LIVE_PLANE`; core also compares the token row's `env`. A session minted by Live is accepted on the Sandbox core only after the signed claims are mirrored into the sandbox database (merchant envelope and user with the signed authorities); authorities never come from a header. The edge-to-core channel remains mTLS with the existing per-role client certificates; the sandbox pool uses the same client material but a separate URL set.

## Review of 2026-11-16, second pass

Done on top of `7cc40cf` (the remediation described above), after re-reading the object-storage and sandbox code that came with `master`.

- **Download file names.** Six download routes put a user-supplied file name straight into `Content-Disposition` (KYB document view, AML case evidence, admin and merchant dispute attachments, asset download, reconciliation statement). HTTP header values are Latin-1, so `response.setHeader` threw `ERR_INVALID_CHAR` for any name with a character above U+00FF: a file with an Arabic name could not be downloaded (500), and the "viewed" audit row had already been written. `lib/contentDisposition.ts` builds the value for every such route: a printable-ASCII `filename` fallback (quotes, backslashes, control characters and path separators removed, so the name can neither leave the quoted string nor start a header) plus `filename*=UTF-8''...` (RFC 6266 / RFC 5987) carrying the real name. Fixed, generated names (`report-<id>.docx`, `statement-<month>.csv`) stay hand-written.
- **Sandbox control routes enforce merchant authorities.** `/internal/sandbox/*` checked only that the caller was signed in and that the process was the SANDBOX plane. Any merchant user, a read-only one included, could wipe the merchant's sandbox (`POST /merchant/reset`), set wallet balances, post sandbox refunds and disputes, and obtain a `pg_test_` API token from `POST /merchant/seed-demo` without `token:manage`. A router-level guard (`assertSandboxControlAccess`) now requires a merchant read grant (`merchant:read`, `merchant:write`, `payment:read` or `link:read`) for a read and `merchant:write` for anything else; staff principals keep the routes' own checks. Still open: the demo seeder issues its token to a holder of `merchant:write`, not specifically `token:manage`.
- **KYB document view.** Core's own response now carries `Content-Security-Policy: sandbox; default-src 'none'`, as the admin edge already set, so an uploaded document cannot run script for any other caller of core.
- **Read and found sound:** the edge path guard (`assertCorePath`: no traversal, channel prefix) with core's certificate-to-channel binding (`requireEdgeIdentity`), so the sandbox proxies cannot be steered to another channel; the plane boot gate and `system_execution_plane` (the migration stamps `LIVE` by default); the attachment download headers (`attachment`, `nosniff`, sandbox CSP); the admin object-storage projections.
- **Not reviewed in depth:** the object-storage SDK internals (GC against bind and legal hold, AAD binding, KEK rewrap) and the Fake Rails control client.

## Admin MFA resend (2026-11-23)

`POST /internal/admin/auth/mfa/resend` (admin edge `POST /api/v1/admin/auth/mfa/resend`) accepts only an opaque `challengeId` UUID. It requires a live, unconsumed, unexpired `ADMIN` challenge whose user is `ACTIVE`, `mfaRequired`, back-office, and issues a fresh challenge under a per-user row lock. The old challenge is superseded and its queued `LOGIN_MFA` notification is set to `SUPPRESSED`, so a late SMS cannot deliver the old code after the new one. Issuance keeps the existing 5-per-15-minute window, 5-minute TTL and 5-attempt/15-minute lock. Core writes `ADMIN_MFA_CHALLENGE_RESENT` with the old/new challenge IDs and request IP (never the code or phone). Invalid/consumed/expired challenges are counted by the shared MFA IP throttle. The client shows a 30-second resend cooldown and restarts it on failure.

## Second-pass access-control corrections (2026-11-25)

- **API-token status gate.** `resolveApiTokenPrincipal` now loads the token's merchant and refuses a merchant that is not `ACTIVE` with `403 MERCHANT_NOT_ACTIVE`. A suspended or closed merchant's existing token can no longer read or write.
- **Closure revocation.** `executeMerchantLifecycle` revokes every unrevoked `access_token` row for the merchant inside the close transaction.
- **AML authority vocabulary.** Confidential AML access accepts `COMPLIANCE`/`MLRO` or `aml:read`/`aml:write`; the AML operator-case visibility check now uses the same helper instead of a separate `aml.read_confidential` test. The admin route table accepts the raw and projected names.
- **Default roles.** `SECURITY_ADMIN` now seeds `credential:read`, `settings:read` and `settings:write`; `FINANCE` seeds `reconciliation:read/write` and `velocity:read/write`. Credential-set reads also accept the write authorities for existing users.

## Evolution Security v2 (2026-12-01)

- **Ed25519 sessions & refresh rotation (`E-SEC-01`, `E-SEC-02`):** `pg_domain_auth::session_v2` adds Ed25519 (`EdDSA`) session key pairs, JWKS (`JsonWebKeySet`), dual-accept HS256+EdDSA verifier, lifecycle policy checks, and `RefreshFamilyState` rotation with reuse detection and device fingerprint hashing, backed by `session_signing_keys` and `refresh_token_families` tables.
- **Envelope KMS & Vault v2 (`E-SEC-03`):** `pg_crypto::{key_provider, vault_v2}` provides the `KeyProvider` trait (`LocalEnvelopeKeyProvider`) and `VaultV2` `v2:<keyId>:<keyVersion>:<iv>:<ct||tag>` envelope encryption with row/column AAD binding and dual-read v1/v2 decryption.
- **API Token v2 (`E-SEC-04`):** `pg_domain_auth::api_token` adds `ApiTokenV2` (`pg_<plane>_<publicId>_<secret>`), HMAC secret verification, and `API_TOKEN_V2_SCOPE_CATALOGUE` validation.
- **PII blind indexes & E.164 normalization (`E-SEC-05`):** `pg_crypto::pii` provides HMAC blind indexes and Libya (`+218`) E.164 normalization matching migration `*_bidx` / `*_enc` columns.
- **Rate limiter, inbound fail-closed & strict headers (`E-SEC-07`..`E-SEC-10`, `E-OPS-01`):** `pg_redis::sliding_window` provides Redis Lua sliding-window rate limiting (`GlobalRateLimiter`); `pg_crypto::inbound_auth` provides fail-closed inbound webhook verification and `ReplayNonceWindow`; `pg_crypto::audit_anchor` produces WORM `AuditChainAnchorRecord` payloads; `pg_http::security` exposes strict `Permissions-Policy` / HSTS headers; `pg_http::trace` and `pg_upstream::headers` propagate W3C `traceparent` headers.
- **PostgreSQL 18 tenant RLS (`E-DB-02`):** `pg_db::rls` (`apply_merchant_tenant_context` / `find_tables_missing_tenant_rls`) and `UowOptions::with_tenant` enforce `pgw_tenant_isolation` across 15 tenant tables under non-superuser roles.
