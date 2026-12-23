---
id: platform.security
title: Security and mTLS
status: implemented
confidence: high
last_verified: 2026-12-19
verified_against: round4-remediation-2026-12-19
code:
  - backend-rs/bins/core-rs/src/**
  - backend-rs/bins/core-rs/src/auth.rs
  - backend-rs/bins/core-rs/src/security/**
  - backend-rs/crates/pg-mtls/src/**
  - backend-rs/crates/pg-domain-auth/src/**
  - backend-rs/crates/pg-crypto/src/**
  - backend-rs/crates/pg-egress/src/**
  - backend-rs/crates/pg-http/src/**
  - backend-rs/crates/pg-edge/src/**
  - backend-rs/bins/admin-edge/src/**
  - backend-rs/bins/merchant-edge/src/**
  - backend-rs/bins/checkout-edge/src/**
  - backend-rs/bins/object-storage-daemon-rs/src/**
  - backend-rs/bins/backup-daemon-rs/src/**
  - backend-rs/crates/pg-db/src/rls.rs
  - backend-rs/crates/pg-db/src/uow.rs
  - backend-rs/bins/pgctl/src/pki/**
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/bins/core-rs/src/security/plane_fence.rs
  - backend-rs/bins/pgctl/src/attestation.rs
  - backend-rs/bins/fake-rails-rs/src/**
  - backend-rs/bins/core-rs/src/auth/sandbox_mirror.rs
  - backend-rs/crates/pg-objstore/src/plane.rs
  - backend-rs/crates/pg-redis/src/auth_state.rs
  - backend-rs/db/migrations/20261217090000_provider_identity_and_plane_policy
  - backend-rs/db/migrations/20261217120000_object_storage_plane_isolation
  - packages/ui/src/lib/providerIdentity.ts
design_sources:
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#22-mutual-tls-mtls-inter-service-transport-architecture
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#12-fourteen-engineering-safeguards-inter-service-double-validation--stride-threat-model
  - design/01-platform-architecture/payment_gateway_final_design-v5.md#21-service-roles-boundaries-and-security-constraints
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#101-the-14-code-level-engineering-safeguards
  - design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md#102-complete-24-item-stride-threat-register
  - design/90-archive/delivery-logs/opencode_technical_delivery_design.md#41-core-back-mtls-server--channel-bound-cn-guard
tests:
  - backend-rs/bins/core-rs/tests/**
  - backend-rs/crates/pg-mtls/src/lib.rs
  - backend-rs/crates/pg-crypto/tests/**
  - backend-rs/crates/pg-crypto/src/audit_anchor.rs
  - backend-rs/crates/pg-http/src/policy.rs
  - backend-rs/bins/admin-edge/src/http_tests.rs
  - backend-rs/bins/merchant-edge/tests/**
  - backend-rs/bins/checkout-edge/tests/**
  - backend-rs/bins/object-storage-daemon-rs/src/**
  - backend-rs/bins/backup-daemon-rs/tests/**
  - backend-rs/bins/pgctl/src/pki/**
  - backend-rs/crates/pg-provider-policy/src/lib.rs
  - backend-rs/bins/core-rs/src/security/plane_fence.rs
  - backend-rs/bins/pgctl/src/attestation.rs
  - backend-rs/bins/fake-rails-rs/src/**
  - backend-rs/bins/fake-rails-rs/tests/postgres.rs
  - backend-rs/bins/fake-rails-rs/tests/provider_conformance.rs
  - backend-rs/crates/pg-objstore/src/plane.rs
  - backend-rs/crates/pg-flow-engine/tests/egress_policy.rs
  - backend-rs/db/migrations/20261217090000_provider_identity_and_plane_policy
  - backend-rs/db/migrations/20261217120000_object_storage_plane_isolation
  - packages/ui/src/lib/providerIdentity.ts
gaps:
  - Hardware HSM/cloud KMS adapters are a trait seam (`pg_crypto::key_provider`); only the local credential provider ships.
  - PII blind-index columns (`*_bidx`) and the `pg_crypto::pii` helpers exist, but the runtime write paths do not populate them yet.
  - Tenant RLS policies cover 15 merchant tables; merchant-channel write transactions use a request-scoped `pgw_merchant_rt` context (2026-12-08), but merchant read handlers still query through the pooled bypass login and rely on explicit `merchant_id` binds (GAP-092).
  - The object-storage daemon cannot enforce S3 Object Lock; WORM retention is an advisory sidecar plus a no-overwrite rule.
  - Raw-body PAN scanning (`security::pan::guard_bytes`) exists but no raw upload/inbound route calls it yet; card data is refused on the JSON path.
  - PostgreSQL/Redis client certificates are issued by `pgctl pki` but the runtime database connections use PgBouncer/`sslmode=no-verify`, not a verified client certificate (an external-TLS database can be configured with its own CA/leaf).
  - Provider policy/attestation enforcement is implemented in the shared crate, core boot/API/flow, DB triggers and deploy validation (attestation `config_fingerprint`/key-id/no-expiry-time runtime recheck, key rotation overlap, DB plane-flag convergence). Live official-provider sandbox, attested testing-server Live and multi-host PKI/attestation rotation certification remain BLOCKED_EXTERNAL (no external credentials/hosts).
  - Fake Rails now has a dedicated PostgreSQL 18 runtime store (`sql_compat`, bounded multi-connection writer/read pools, row locks, readiness/schema reporting, schema v5 with credential-scheme constraints, 13 real-PG store tests plus a portal/session PG test; production refuses SQLite and SQLite is retained only for unit/dev), manifest-derived runtime tables/auth families, atomic auto-approval/webhook leases, per-credential webhook secrets/persistent RSA keys and plane-namespaced validation. Deploy delivers distinct per-plane Live/Sandbox object-storage client certificate leaves and fail-closed per-plane KEK keyrings; the Fake Rails tester portal uses revocable persisted cookie/CSRF sessions, multi-user roles, logout, durable login lockout, plane/merchant row scoping and session pruning; the Round 4 live four-portal Playwright matrix passed.
  - Cross-plane session revocation is plane-neutral (`AUTH_REVOCATION_REDIS_URL`/Redis DB0 with durable `session_revocations` fallback, fail-closed 503), and Sandbox now resolves an authoritative Live introspection/shared-Redis context. Edge fixed/sliding limiters now use shared Redis windows (`pg_redis::DistributedFixedWindow`) when `REDIS_URL`/`REDIS_NODES` is configured, with a bounded process-local fallback; admin/merchant cookie mode verifies the session-bound `x-pg-csrf` token (`SHA-256("pgw-csrf-v1:" || session)`) delivered in the readable `pg_csrf` cookie. `crypto_profiles.tolerance_seconds` is persisted (schema 53); schema 54 adds durable Sandbox refund operation state.
  - Pre-schema-52 object-vault on-disk layout migration requires the documented rebuild/copy procedure; a live two-host object-storage/backup isolation drill is not recorded.
---

# Security and mTLS

## 1. Purpose and scope

This part records the actual security controls of the platform: the TLS and mutual-TLS configuration, channel-bound certificate identity, bearer authentication and authority checks, MFA and revocation behavior, maker-checker enforcement, secret storage and redaction, SSRF protections, webhook verification, tenant isolation, edge LAN controls and the deployment PKI.

It describes what the Rust code enforces, not what the historical designs aspired to. Where a control exists only as a helper or an opt-in, the limitation is stated explicitly.

## 2. Design intent (extracted and synthesized from ./design)

The historical design is a zero-trust seven-service architecture:

- `core-back` (now `core-rs`) is the only service with database and KMS access and the only service that executes outbound money-moving calls.
- The three edge backends are untrusted from core's point of view. They authenticate to core with distinct client certificates whose common names are bound to namespaces: `admin-back`, `merchant-back`, `checkout-back`.
- Core independently re-validates every payload, token, user/merchant state, authority, amount, link state and maker-checker invariant. Compromising an edge must not be enough to move money or elevate authority.
- The engineering safeguards cover prototype-pollution-safe input handling, cached consumers, single-flight token refresh, jittered refresh timers, atomic rotated-refresh persistence, per-step timeouts, strict money-step retry boundaries, raw-text-first parsing, multi-layer secret redaction, SSRF/DNS-rebinding protection, host-pinned credentials, distributed invalidation, destination-correct encoding, final-URL re-validation, and edge-to-core double validation.
- Maker-checker is enforced at the database constraint/trigger, the approval service and the HTTP middleware. A checker must differ from the maker; system automation can never check.
- Browser callbacks and return URLs are untrusted hints. Webhooks are verified with constant-time signatures across active secret versions, source IP allowlists and replay windows.
- Secrets are write-only to clients, encrypted at rest, bound to a key id, redacted from logs, and never exported in configuration.

## 3. As-built architecture

### 3.1 TLS 1.3 server and client

The internal transport is `pg-mtls` on `rustls`:

- `MTLS_CA_CERT_PATH`, `MTLS_SERVER_CERT_PATH` and `MTLS_SERVER_KEY_PATH` must be set together; a missing file aborts startup with the legacy instruction to run `pgctl pki dev`.
- The server requires a client certificate and verifies it against the internal CA. TLS 1.2 and below are refused.
- ALPN is pinned to HTTP/1.1 on every internal endpoint, so a Rust edge client cannot silently negotiate HTTP/2 while the contract (and every error-body test) is HTTP/1.1.
- `MTLS_CRL_PATH` accepts comma-separated PEM/DER CRLs; the verifier checks the end-entity serial by default (whole-chain and CRL-expiry enforcement are explicit `CrlPolicy` options). With no CRL configured nothing is checked.
- `MTLS_RELOAD_SECONDS` (default 60, `0` disables) re-reads leaf/CA/CRL material behind the running config; a SIGHUP also triggers a reload. A rotated certificate therefore does not require a restart, and a bad new file leaves the old material in place.
- `security::transport` refuses a plain-HTTP listener in a deployed posture: production markers or a non-loopback bind without mTLS fail before the socket opens. Plain HTTP remains available only as the explicit development/test posture (`MTLS_REQUIRED=false`, loopback).
- Edges use a `reqwest`/rustls client with the `admin-back`/`merchant-back`/`checkout-back` client certificate, key and CA, TLS 1.3 and hostname verification. The URL host is the server name; an IP SAN is required for an IP literal.

### 3.2 Channel-bound common-name guard

`pg_mtls::allowed_channel_cns(path)` runs before every `/internal/*` router. It:

1. Reads the verified peer certificate from the `ntex` connection metadata (`PeerCertDer`).
2. Rejects with `401 MTLS_UNAUTHORIZED` if the certificate is absent or the handshake did not verify.
3. Reads the subject CN (and the DNS SAN where the daemon allow-lists SANs).
4. Compares against the channel table:
   - `/internal/admin/*` -> `admin-back`.
   - `/internal/merchant/*` -> `merchant-back`.
   - `/internal/checkout/*` -> `checkout-back`.
   - `/internal/sandbox/*` -> `merchant-back` or `admin-back`.
   - Any other `/internal/*` -> empty allow-list (fail closed).
5. Rejects with `403 FORBIDDEN_SERVICE_IDENTITY` on a mismatch.

The names `admin-back`, `merchant-back` and `checkout-back` are wire identifiers preserved from the retired TypeScript services. The running binaries are `admin-edge`, `merchant-edge` and `checkout-edge`; the certificate CNs did not change so a rolling replacement keeps the same PKI.

There is no mapping from a certificate to a specific core node or tenant. One certificate per edge role is the trust unit. The object-storage and backup daemons use their own CN/SAN allow-lists (section 3.10).

### 3.3 Session authentication and MFA

`AuthService` resolves a bearer credential in two modes:

1. **API token.**
   - v1 `pg_live_...`/`pg_test_...`: SHA-256 lookup by `token_hash`.
   - v2 `pg_<plane>_<publicId>_<secret>`: public-id lookup plus constant-time HMAC verification.
   - The token's `env` column must match the process plane (`LIVE`/`SANDBOX`), or the request is refused with the plane error.
   - Revoked, expired and IP-restricted tokens are refused; an IP allowlist uses the resolved client IP. The token's merchant must be `ACTIVE` (a suspended/closed merchant's token is refused with `403 MERCHANT_NOT_ACTIVE`).
   - `lastUsedAt` is best-effort and never fails the request.
   - API tokens may only call `/external/*`; a token principal on a session route is refused with `403 API_TOKEN_SCOPE_VIOLATION`.

2. **Session JWT.**
   - HS256 is the historical mode; `SESSION_SIGNING_V2_ENABLED=true` switches signing to EdDSA (Ed25519) with a key id and publishes the public JWK through `GET /internal/auth/jwks.json`. The verifier dual-accepts HS256 and EdDSA so existing sessions survive the rollout; EdDSA is accepted as soon as a published key exists.
   - Issuer, channel audience (`payment-gateway-admin`/`-merchant`/`-checkout`), expiry and signature are checked.
   - `jti` revocation is checked in the shared auth state (Redis) and the durable `session_revocations` table; logout revokes the session.
   - The user row is re-read (on the Sandbox core a missing row is first mirrored from the signed claims, `auth/sandbox_mirror.rs`): a missing user is `SESSION_USER_MISSING`, a non-`ACTIVE` user is `SESSION_USER_INACTIVE`, an empty authority set is `SESSION_AUTHORITIES_EMPTY`. Authorities never come from the token.
   - `sessions_invalid_before` lets a staff change invalidate older sessions.
   - Refresh-token families (`SESSION_REFRESH_TOKENS_ENABLED`, default follows Ed25519) store only token digests, rotate on use, detect reuse and revoke the family; logout and all-sessions/password-reset revoke the family. Session revocation is plane-neutral and fail-closed (`AUTH_REVOCATION_REDIS_URL`/Redis DB 0 plus durable `session_revocations`, `503 AUTH_STATE_UNAVAILABLE` if neither authority answers). Tokens carry plane/family/issued-at/MFA/maker/checker claims (`pln`/`fam`/`iatms`/`mfar`/`mkr`/`chk`); Live rejects a SANDBOX-stamped token and Sandbox refuses Sandbox-stamped tokens when resolving Live. Sandbox resolves a Live-minted session through authoritative Live mTLS `POST /internal/auth/introspect` (or a shared Redis snapshot where compatible) and fails closed in production/staging without either; the mirror copies status/role/authorities/MFA/maker-checker instead of synthesizing them. Idle timeout and required `jti`/issued-at are enforced; API tokens are rejected on `Authn::Session` routes and token audiences are channel-pinned.

MFA is enforced after login by the central authoriser (`security::mfa`), not only at the login gate:

- A staff session on any staff route is refused with `MFA_REQUIRED` when `users.mfa_required` is true and the token did not complete MFA.
- A merchant session is refused on the sensitive families (`cashouts`, `tokens`, `webhooks`, `users`, `onboarding`) under the same rule.
- API tokens are exempt because they cannot reach those routes.
- The MFA challenge itself is a `mfa_challenges` row (opaque id, HMAC-stored code, 5-minute expiry, attempt counter, per-IP throttle, single-use). Resend supersedes the previous challenge and suppresses its queued notification so a late SMS cannot deliver an old code.
- The admin console's staff-user PATCH accepts `mfaRequired`, `isMaker` and `isChecker` only with `security:write` (or `*`). Enabling MFA is a strengthening change applied immediately and audited (`ADMIN_USER_MFA_REQUIREMENT_UPDATED`); disabling MFA is a loosening change that goes through a `USER` maker-checker approval. The user version fingerprint includes the MFA flag, so a stale approval cannot flip it after another change.
- The user detail response carries `capabilities` derived from the caller (`manageAccess`, `manageSecurity`, `viewSecurity`, `viewApprovals`). Approval history is returned only with security/approval read, and audit trails plus recent `mfa_challenges` (masked IP, channel, purpose, status) only with `security:read`/`security:write`.
- **Invitation acceptance is not activation.** Accepting a staff invitation writes the invitee's own password and optional phone, clears the invitation token and expiry, and records `INTERNAL_USER_INVITATION_ACCEPTED`; the status deliberately remains `INVITED` until a different `SECURITY_ADMIN` approves activation. The list/detail projection exposes `passwordSet` and `invitationAccepted` booleans (never the hash), and the console labels the record **Invitation accepted / Password set / Activation pending** instead of treating it as an unaccepted invitation.

### 3.4 Authority enforcement and tenancy

- **Admin.** Each route policy names the accepted authorities; the handler/authoriser requires at least one (or `*` for a super-admin). The authority list is read from the database-backed principal.
- **Merchant.** The catalogue is closed: 17 authorities (`merchant:read`, `merchant:write`, `link:write`, `payment:read`, `link:read`, `wallet:create`, `application:manage`, `pos:manage`, `onboarding:write`, `dispute:respond`, `cashout:read`, `cashout:request`, `user:manage`, `token:manage`, `credential:manage`, `report_engine:run`, `report_engine:author`). Unknown strings and `*` are rejected. Implication rules expand `merchant:write`/`merchant:read`/`link:write` to the documented sets.
- **API token scopes.** v1 tokens carry the three-scope catalogue; v2 tokens carry the seven-scope catalogue (`link:write`, `link:read`, `payment:read`, `payment:write`, `event:read`, `webhook:manage`, `report:read`). The dispatcher enforces `ScopeRule::Required` on every external route; a missing scope is `403`.
- **Application scope.** `withAppScope`/`assertApplicationInScope` narrow an app-scoped merchant user to its application; cross-application access is refused with `403 APP_SCOPE_VIOLATION`/`APP_SCOPE_RESTRICTED`.
- **Tenant RLS.** Migration `20261201090000_evolution_database_v2` enables `pgw_tenant_isolation` on 15 merchant tables (`payment_attempts`, `payment_links`, `applications`, `wallets`, `access_tokens`, webhook endpoints/deliveries, `cashout_requests`, `disputes`, `adjustments`, `notifications`, `merchant_events`, two merchant report tables and `rm_merchant_daily_stats`). Since R1 (P2), every merchant-channel write transaction is opened through `routes::merchant::tenant::begin_merchant_tx`, which in one round trip sets `SET LOCAL ROLE pgw_merchant_rt` and `set_config('app.tenant_id'|'app.current_merchant_id', <merchant>, true)`; `SET LOCAL` ends with the transaction so the pooled connection returns to the trusted cross-tenant login. `pg_db::rls::apply_merchant_tenant_context` is the shared helper and still binds both keys. `pgw_app_login` remains `BYPASSRLS` for core/checkout/admin work, and handler `merchant_id` filters stay as defence in depth. A live test requires two merchants: the scoped transaction sees only its own attempts (`current_user = pgw_merchant_rt`) and zero of the second merchant's, and the scope disappears on rollback. Migration `20261211140000_merchant_runtime_default_privileges` adds `ALTER DEFAULT PRIVILEGES` so tables created after schema 48 are granted to `pgw_merchant_rt` automatically (current tree: 83 migrations).

### 3.5 Maker-checker enforcement

There are three enforcement layers:

1. **Database.** `approval_requests_checker_not_maker_insert` is a `CHECK` constraint and `approval_requests_checker_not_maker_update` is a `BEFORE UPDATE` trigger.
2. **Middleware.** `actorFromRequest` requires a human user id, rejects the system automation principal as a checker, computes `isChecker` from `approval:check` and rejects equal/missing maker and checker ids.
3. **Execution.** `pg-gov-exec` re-checks the checker domain role and maker ≠ checker before dispatching. It executes **27 subject families**, including commerce, finance, AML rule/case/screening, reporting rule/schema/binding, regulatory report, filing adapter, storage legal hold, gateway version, POS terminal, `WORKER_CONTROL`, `FEATURE_FLAG`, `CONFIG_DEFINITION_OVERRIDE`, `PLATFORM_SETTING` and `CASHOUT_REQUEST`.

System automation may draft but never check. The approval decision carries a version check so a stale approval cannot be applied after the underlying row changed. `USER` approvals cover role, authority, maker/checker and MFA-disable changes; restrictive status changes apply directly with an audit row, and nobody may approve a change to their own account.

### 3.6 Secrets and cryptographic material

- **Vault.** AES-256-GCM with a random 12-byte IV and the key id as AAD. Key material comes from `KMS_MASTER_KEY` (raw/base64/`keyId:base64`/JSON map), optional `KMS_KEYS_JSON`, or a systemd `LoadCredential` file; per-key material is derived with HKDF-SHA256.
- **Vault v2.** `VAULT_V2_WRITE_ENABLED=true` writes `v2:<keyId>:<version>:<iv>:<ciphertext||tag>` envelopes; `VAULT_V2_ACTIVE_VERSIONS` selects versions per key class, and `VAULT_V2_BOUND_AAD_ENABLED` advertises the row-bound contract where a caller uses `encrypt_secret_bound` with table/column/row AAD. Readers dual-read v1 and v2, so a rollout does not require a data rewrite. `pgctl ops vault-rewrap` is a documented dry-run stub until the rewrap loop is compiled; v1 remains readable.
- **Write-only secrets.** Credential-set entries, webhook secrets, platform-setting secrets, SMTP/SMS/Google secrets and MFA destinations are sealed. No route returns a secret; verification returns a verdict. A settings export masks sealed values.
- **Redaction.** Sensitive names, broad sensitive-name patterns, literal decrypted secrets (longest first), Luhn-valid PANs and PII keys (email, phone, msisdn, iban, account number, names, identity, national id, passport, dob, address) are redacted before logs. URLs are redacted for path tokens, link keys, attempt tokens and sensitive query values.
- **PAN guard.** `security::pan` rejects PAN/CVV fields on the JSON body path used by handlers (`parse_json_body_for_path` → `400 PAN_NOT_ACCEPTED`) and redacts PAN-shaped values from errors and logs; no rail is allow-listed for card data. `guard_bytes` is the raw-body equivalent for upload/inbound handlers that call it.
- **PII helpers.** `pg_crypto::pii` provides HMAC blind indexes and Libyan (`+218`) E.164 normalization for the `*_bidx`/`*_enc` column conventions.
- **Audit anchor.** The daily anchor is a `pg_crypto::audit_anchor` HMAC record; when WORM is enabled it is published to object storage as a compliance-lock object with retention metadata and a no-overwrite rule.

### 3.7 SSRF and outbound hardening

Outbound gateway and webhook calls run through `pg-egress`:

- **HTTPS only**, except the explicitly scoped Fake Rails host.
- **Host allowlist:** the final URL host must appear in the gateway version's `allowed_hosts`; an empty list fails closed (`HOST_ALLOWLIST_EMPTY`). Private/loopback/link-local literals are blocked unless the scoped Fake Rails relaxation is active.
- **No userinfo, fragments, backslashes, encoded separators, traversal or control characters.**
- **No redirects:** a 3xx is `GATEWAY_REDIRECT_BLOCKED`.
- **Pinned DNS:** the host is resolved once; every returned address must be public; the executor connects to the pinned address, so a second DNS answer cannot redirect the request.
- **Blocked ranges:** the full IPv4/IPv6 private, loopback, link-local, CGNAT, documentation, multicast, reserved, mapped/Teredo/6to4/NAT64 sets are rejected.
- **Fake Rails exception:** the flow executor resolves each outbound step through `pg-provider-policy::evaluate_outbound_target` with the attempt's provider snapshot; the URL-substring/host heuristics and injected `x-pg-*` headers are removed. Only an integration classified `EMULATED_FAKE_RAILS`/`EMULATOR` uses the scoped Fake Rails relaxation (`ALLOW_FAKE_RAILS_HOSTS`, exact host in `FAKE_RAILS_ALLOWED_HOSTS` and the version's `allowed_hosts`). `OFFICIAL_PROVIDER`/`SANDBOX` integrations use the normal HTTPS/public-address allowlist and are rejected if they target Fake Rails (`PROVIDER_POLICY_VIOLATION`) or run on Live. Provider classification is validated fail-closed by `pg-provider-policy` (`EMULATED_FAKE_RAILS`↔`EMULATOR`; `OFFICIAL_PROVIDER`↔`SANDBOX|PRODUCTION`); production never permits emulated or official-sandbox integrations on Live, and non-production Live permits them only with a valid signed non-production testing-server attestation (official sandbox additionally needs `ALLOW_OFFICIAL_SANDBOX_ON_LIVE=true`; attestation fingerprints/key-id and runtime expiry are rechecked).
- **Caps:** response byte cap, JSON depth cap, XML DTD/entity rejection, per-step timeout, and one attempt for any step that moves money. Timeouts, resets and 5xx on a money step become `UNKNOWN`, not retries.
- **Credentials:** gateway secrets are host-pinned; a token refresh is single-flight with jitter and the rotated token is persisted before the refresh resolves. Mutual-TLS gateway credentials are supported per credential set.

### 3.8 Inbound webhook verification

The inbound flow:

1. `checkout-edge` captures the raw bytes and a small forwardable header set.
2. Core resolves the confirmation channel by path token, checks the gateway/environment and computes a dedupe key from the channel id and raw body.
3. An `inbound_events` row is created/claimed; the callback verifier checks the source-IP allowlist, timestamp tolerance, correlation and the channel verification method.
4. Signed methods are verified in constant time against every active secret version of the attempt's credential set (HMAC or RSA, six canonicalisation modes).
5. `IP_ONLY`/`NONE_PLUS_INQUIRY` callbacks only mark `mustInquire`; the engine performs an inquiry before trusting the result.
6. Evidence is built from the payload plus derived status/reference/amount/currency/environment; payload fields may not overwrite the derived money facts.
7. The engine applies the trusted-success facts and posts the ledger only when status, reference, amount tolerance, currency and environment all match.
8. The async v2 path uses a lease, a nonce replay window (`pg_crypto::inbound_auth`), signature verification and exponential backoff; a failed signature is `401` and is never retried as success.

### 3.9 Edge controls

- `admin-edge` runs the LAN guard (`ADMIN_LAN_CIDRS`, `TRUSTED_PROXY_CIDRS`) on `/api/v1/admin` and refuses a non-private peer with `ADMIN_LAN_ONLY` before authentication.
- Rate limits: admin auth 10/15 min, admin protected 600/60 s, admin upload 20/window, backup jobs 6/10 min; merchant auth 20/15 min, portal 300/60 s, external 120/60 s; checkout pay 120/60 s, inbound 600/60 s.
- Uploads: admin 20 MiB, merchant 10 MiB, checkout inbound 1 MiB at the edge; core raw-body limit 25 MiB. Upload guards verify the session shape/expiry, a per-address limit and `Content-Length` before buffering; KYB uploads are checked by declared MIME and magic bytes in core, which stores the detected type.
- Session cookies: `SESSION_COOKIE_MODE` and `SESSION_COOKIE_SECURE` are opt-in. In cookie mode the edge sets an `HttpOnly; SameSite=Strict` cookie and converts it back to a bearer header for core; unsafe methods require `x-pg-csrf: 1` (`CSRF_HEADER_REQUIRED`), and login/MFA are exempt.
- Security headers: `nosniff`, `no-referrer`, `X-Frame-Options: DENY`, `frame-ancestors 'none'`, CORP, `no-store`; HTTPS edges add HSTS and a restrictive `Permissions-Policy`.
- CORS: admin/merchant emit no CORS headers unless `CORS_ALLOWED_ORIGINS` is set; checkout is same-origin by default. The bearer model and the reverse proxy are the real boundary.
- Client IP: forwarded headers are honoured only from a trusted proxy; the edge always overwrites `x-real-client-ip` towards core.

### 3.10 Daemon security

- **Object storage.** `object-storage-daemon-rs` terminates mTLS with the internal CA and authorizes the peer by CN or DNS SAN against `OBJECT_STORAGE_ALLOWED_CLIENT_CNS` and an optional per-identity plane ACL (`OBJECT_STORAGE_CLIENT_PLANES`; multiple enabled planes fail closed without it). Objects are plane-scoped (`<root>/live`/`<root>/sandbox`, API `/v1/planes/{PLANE}/...`), sealed with `pgos2` plane-bound AAD and per-plane HKDF KEKs (explicit distinct `OBJECT_STORAGE_LIVE_KEK_KEYRING`/`OBJECT_STORAGE_SANDBOX_KEK_KEYRING`, required in production which fails closed without them; shared `OBJECT_STORAGE_KEK_KEYRING` is a non-production fallback); legacy `pgos1` is readable only on LIVE/SANDBOX with matching plane metadata; the daemon never sees the plaintext key. A production daemon refuses to start without all three TLS files. GC/trash/purge/list/fsck are per-plane with claim-lease recovery.
- **Backup.** `backup-daemon-rs` classifies the peer certificate into the control plane (`BACKUP_ALLOWED_CLIENT_CNS`, default `backup-client`) and the WAL plane (`BACKUP_WAL_CLIENT_CNS`, default `wal-archive-client`) before routing. The WAL endpoint accepts only `PUT /v1/wal/...`; policy changes require a second checker. Per-plane backups write blob prefixes `<plane>/`, manifests `object-storage/<plane>/active-manifest.json` (schema v2, plane-validated) and plane-separated KEK escrow; drills verify only the requested plane and reject cross-plane metadata.
- **Fake Rails.** Its control plane requires `x-fake-rails-control-token` (or signed request) and is mandatory in production; the tester portal now uses persistent revocable `fake_portal_sessions` via an HttpOnly SameSite cookie with CSRF double-submit (`X-CSRF-Token`) on mutations, logout revocation, durable DB login lockout and optional multi-user admin/tester roles with plane/merchant scope checks (the server retains bearer-token compatibility for API clients; the browser never stores or sends the bearer token). Provider `/rails/*` and `/providers/{provider}/v1/*` requests select the manifest-derived auth profile from embedded contract tables (API key, bearer, Basic, permanent/OAuth token-endpoint, request signature HMAC, mTLS fallback) against plane-scoped hashed credentials issued by the control API; production requires `FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true`, strong control/portal/seeder secrets and a non-SQLite PostgreSQL store. Webhook targets are allow-listed at acceptance and send time and redirects are not followed. Mutable rows carry an `execution_plane` namespace (`SANDBOX` default or `LIVE`) and unknown explicit plane headers/bodies are rejected; the dedicated PostgreSQL store uses bounded writer/read pools with row locks and reports schema/readiness.

### 3.10a Certificate inventory update (2026-12-17)

`pgctl pki` issues distinct `object-storage-live-client` and `object-storage-sandbox-client` leaves plus daemon/operator/backup leaves; the deploy maps each per-plane leaf one-to-one (`object-storage-live-client=LIVE;object-storage-sandbox-client=SANDBOX`) and delivers only the matching plane certificate/key and fail-closed per-plane KEK keyring to each core (operator/backup `object-storage-client` remains privileged cross-plane material). The testing-server attestation keyring (`TESTING_SERVER_ATTESTATION_KEY_IDS`, `TESTING_SERVER_ATTESTATION_PUBKEYS`, previous-pubkeys overlap) and the signed attestation are delivered to core via `LoadCredential`; production refuses a `testing_server` designation before issuing any key. Fake Rails provider/bootstrap/control/database secrets and the dedicated Fake Rails PostgreSQL role leaf are delivered to the Fake Rails service only; the Live core never receives Fake Rails database/provider/control credentials.

### 3.10b UAT Studio review surface (2026-12-23)

- **Loopback and host guard.** `uat-studio/server/index.ts` binds `UAT_HOST` (`127.0.0.1` default); `bindGuard` refuses any non-loopback bind unless `UAT_ALLOW_NON_LOOPBACK=true` and the host is in `UAT_ALLOWED_HOSTS`. Requests must carry an allowlisted `Host` header (`UAT_ALLOWED_HOSTS`, default `127.0.0.1,localhost,[::1]`; failure `421 UAT_HOST_NOT_ALLOWED`) and unsafe requests must pass the same-origin `Origin`/`Sec-Fetch-Site` check (`403 UAT_ORIGIN_FORBIDDEN`). The deployed portal is behind Nginx HTTP basic auth on port `8448`.
- **Session cookie and CSRF.** `/api/health` and `/api/bootstrap` are public; every other API route requires the per-browser `uat_sid` session cookie (`HttpOnly; SameSite=Strict; Path=/; Max-Age=2592000`, `Secure` optional) and, for POST/mutations, the `x-pg-uat-csrf` header compared with the session's random CSRF token via `timingSafeEqual`. Missing session is `401 UAT_SESSION_REQUIRED`; missing/invalid CSRF is `403 UAT_CSRF_INVALID`.
- **Headers and limits.** Responses carry a strict CSP (`default-src 'self'`, `frame-ancestors 'none'`), `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, `Cache-Control: no-store`; the server emits no `Access-Control-Allow-Origin`. JSON bodies require `application/json` and are capped (64 KiB default; 8 KiB verify, 1/4 KiB Data Lab preflight/run).
- **Verifier identity and read-only client.** Exactly four fixture identities exist: `verifier` (`uat.verifier@pg.dev`), `datalab` (`uat.datalab@pg.dev`), `operator` (`uat.operator@pg.dev`) and `caseBOwner` (`uat.caseb.owner@uat.local`). The verifier account has a fixed 14-authority read-only set (`aml:read`, `approval:read`, `attempt:read`, `case:read`, `cashout:read`, `compliance:read`, `finance:read`, `gateway:read`, `kyb:read`, `merchant:read`, `sandbox:read`, `security:read`, `settings:read`, `system:storage:read`) and `ProductClient` enforces GET-only calls (`READ_ONLY_VIOLATION` on writes). Data Lab admin writes use the dedicated `datalab` identity and its sandbox/operator authorities; preparation never performs the behaviour under test.
- **Credential delivery (keys only).** UAT passwords are never stored in the unit or an env file. `pg-uat-studio.service` uses uppercase `LoadCredential` ids `UAT_DATA_LAB_PASSWORD`, `UAT_OPERATOR_PASSWORD`, `UAT_VERIFIER_PASSWORD`, `UAT_CASE_B_OWNER_PASSWORD` pointing at root-owned `0400` files `uat_data_lab_password`, `uat_operator_password`, `uat_verifier_password`, `uat_case_b_owner_password` under `/etc/pg/credentials/pg-uat-studio/`; the server reads `$CREDENTIALS_DIRECTORY/<ID>` first, then the matching env key (file path or raw value), trims one trailing newline and never logs or returns the value. `seed-uat` receives the four values only on stdin.
- **Redaction.** `redactString`/`redactValue` redact header values up to whitespace (`Authorization`, `Cookie`, `x-api-key`, `x-pg-csrf`), `Bearer` tokens, `sk_live_`/`sk_test_`, `pg_live_`/`pg_test_`/`pg_sbx_` tokens, JWTs, `password|token|secret|key|...=` assignments and URL `key=` parameters before storage or display; request logs log only the redacted path/query.

### 3.11 Execution plane and provider policy enforcement

- `pg-provider-policy` is the pure authority for deployment environment × execution plane × provider source/environment, outbound destination class and the Ed25519 testing-server attestation. `pg-deploy-config`, core config/boot, API creation/update validation, the flow executor (`pg-flow-engine/src/policy.rs` calling `evaluate_outbound_target`), inbound verification and the provider-contract tests all evaluate it; no runtime egress decision depends on URL substrings or caller headers.
- Schema 51 `20261217090000_provider_identity_and_plane_policy` makes gateway classification immutable (`provider_source`/`provider_environment`/`provider_family` cannot change; a new integration row is required), enforces the legal pair and plane matrix in triggers, snapshots classification on attempts/wire logs/routes, binds gateway env/auth/credential/confirmation-channel rows to the owner-maintained database plane, and removes the session-GUC strict escape. Schema 52 migration 81 adds `execution_plane` constraints and fence triggers to `storage_objects`/`storage_object_locks`/`storage_object_access_logs`; schema 53 migration 82 persists `crypto_profiles.tolerance_seconds` (default 300, range 0–86400); schema 54 migration 83 adds durable Sandbox refund intent/provider-evidence columns and concurrent indexes on `adjustments`. `system_execution_plane` is writable only by its owner; runtime roles receive SELECT.
- A `TESTING_SERVER=true` deployment in production is refused (`TESTING_SERVER_PRODUCTION_FORBIDDEN`); the legacy `IS_TEST_SERVER` is a non-production-only alias. An accused testing server must present a deploy-signed Ed25519 attestation bound to deployment name/environment/config fingerprint/key id/validity; the deploy delivers the attestation, public key and rotation-overlap keyring through `LoadCredential` and rechecks the deployment config fingerprint and runtime expiry. The signing key lives only on the deploy control host (0600 in state and in the encrypted state backup) and is never generated in production. The deploy converges `system_execution_plane` flags (`allow_fake_rails`, `allow_official_sandbox_on_live`) for managed databases and refuses external policy convergence.
- Core boot always refuses a database plane mismatch, unauthorized `allow_fake_rails`/`allow_official_sandbox_on_live` flags without the matching attested policy, or any stored gateway classification forbidden by the matrix (`FATAL_PLANE_FENCE_VIOLATION`), regardless of mTLS posture.
- Inbound verification scopes callback correlation to the channel's gateway/version/route/provider snapshot and validates that the attempt's pinned credential set belongs to the channel gateway/environment; channel plane mismatch is `INBOUND_PLANE_MISMATCH` and unknown/mismatched correlation is rejected before side effects. Channel IPv4 and IPv6 allowlists are evaluated from the resolved client address.

## 4. Contracts and invariants

1. **No plaintext core listener in a deployed posture.** `core-rs` refuses production/non-loopback plain HTTP.
2. **No edge database credentials.** Env isolation tests assert that `DATABASE_URL`, `KMS_MASTER_KEY` and other core-only variables are absent from edge plans.
3. **Certificate identity is namespace identity.** A valid CA certificate is not enough; the CN must match the channel.
4. **Authorities come from core's database.** The edge may decode a JWT to hide a screen but cannot grant access.
5. **Maker-checker is never relaxed for automation.** System automation may draft but never check.
6. **Money steps never auto-retry.** Enforced in `pg-flow-engine`/`pg-egress`.
6b. **Provider classification is explicit and fail-closed.** Unknown/unclassified pairs or forbidden deployment×plane combinations are rejected at config, DB trigger, API, boot, flow and inbound; source is never inferred from names or URLs.
7. **Secrets are write-only.** No route returns a credential value.
8. **Payload validation is repeated in core.** Edges validate for UX; core re-parses and enforces business invariants.
9. **Client-supplied amounts/currencies are rejected on checkout.** The edge forbids monetary fields; core reads the amount from the link.
10. **SSRF is default-deny.** The Fake Rails exception requires three simultaneous conditions and is exact-host.
11. **Tenant rows fail closed.** An RLS-bound transaction without `app.tenant_id` sees no merchant rows.

## 5. Data / API / config / deployment surface

### 5.1 Certificate inventory (`pgctl pki`)

| Certificate | Common name / SAN | Consumer | Purpose |
| :--- | :--- | :--- | :--- |
| `internal-ca` | CA | Core, edges, daemons | Signs and verifies internal certificates |
| `core-back` | `core-back` (dev) / `core-back.internal` (prod), plus core IPs | `core-rs` | TLS server |
| `admin-back-client` | `admin-back` | `admin-edge` | mTLS client to core |
| `merchant-back-client` | `merchant-back` | `merchant-edge` | mTLS client to core |
| `checkout-back-client` | `checkout-back` | `checkout-edge` | mTLS client to core |
| `fake-rails` | Fake Rails host | Fake Rails vhost | TLS server for the tester portal |
| `fake-rails-client` | `fake-rails-client` | core Sandbox control | Control-plane client |
| `backup-daemon` | `backup-daemon.internal` | `backup-daemon-rs` | mTLS server |
| `backup-client` | `backup-client` | core | Backup control client |
| `backup-admin` | `backup-admin` | Policy-change client (add its CN to `BACKUP_ALLOWED_CLIENT_CNS`) | Backup policy client (S-SEC-09) |
| `wal-archive-client` | `wal-archive-client` | PostgreSQL `archive_command` | WAL-only client |
| `object-storage-daemon` | `object-storage-daemon.internal` | object daemon | mTLS server |
| `object-storage-client` | `object-storage-client` | core, backup daemon | Vault client |
| `pg-client`, `audit-db-client`, `log-db-client`, `redis-client` | storage roles | Reserved for verified storage mTLS | PostgreSQL/Redis client certificates |

`pgctl pki` issues, renews, revokes and verifies the bundle, supports ECDSA rotation and a `--check-certs` inventory; `MTLS_RENEW_WITHIN_DAYS` re-issues leaves inside the window with the same CA.

### 5.2 Security env keys

- `MTLS_CA_CERT_PATH`, `MTLS_SERVER_CERT_PATH`, `MTLS_SERVER_KEY_PATH`, `MTLS_REQUIRED`, `MTLS_CRL_PATH`, `MTLS_RELOAD_SECONDS` on core.
- `MTLS_CA_CERT_PATH`, `MTLS_CLIENT_CERT_PATH`, `MTLS_CLIENT_KEY_PATH` on edges.
- `KMS_MASTER_KEY`, optional `KMS_KEYS_JSON`; `SESSION_SIGNING_V2_ENABLED`, `SESSION_SIGNING_ED25519_SEED`, `SESSION_SIGNING_KEY_ID`, `SESSION_REFRESH_TOKENS_ENABLED`, `SESSION_REFRESH_TTL_SECONDS`; `VAULT_V2_WRITE_ENABLED`, `VAULT_V2_ACTIVE_VERSIONS`, `VAULT_V2_BOUND_AAD_ENABLED`.
- `TRUST_PROXY` on core; `TRUSTED_PROXY_CIDRS`, `ADMIN_LAN_CIDRS` on the edges.
- `SESSION_COOKIE_MODE`, `SESSION_COOKIE_SECURE`.
- `BACKUP_DAEMON_*` and `OBJECT_STORAGE_*` certificate paths.
- `ALLOW_FAKE_RAILS_HOSTS`, `FAKE_RAILS_ALLOWED_HOSTS`.

### 5.3 Security-relevant routes

- Public within channel: `GET /internal/admin/health`, `GET /internal/merchant/health`, `GET /internal/checkout/health`, admin/merchant auth login/MFA/refresh/password-reset, merchant registration and invitation acceptance, checkout pay/return/inbound, `GET /internal/auth/jwks.json`.
- Authenticated: all other merchant routes and all admin routes after the session guard.
- Authorities: every business route policy names its accepted authorities; `Platform Setting`, backups, approvals, legal hold and staff management are the most sensitive.
- Maker-checker: `POST /internal/admin/approvals/:id/approve`, `/reject`, `/extend` and the proposal routes.
- Raw body: `/internal/checkout/inbound*`, `/internal/merchant/onboarding/kyb-documents`, `/internal/admin/reconciliation/upload`, `/internal/admin/join-requests/:id/kyb-documents`, object-storage uploads.
- Tenant RLS: merchant tables listed in `pg_db::rls::TENANT_RLS_TABLES`.

## 6. Operational usage

### 6.1 Generate and rotate PKI

```bash
cd backend-rs
cargo run -p pgctl -- pki dev --dir ../.local/certs      # local CA + leaves
cargo run -p pgctl -- pki issue --config pgctl.toml      # deployment bundle
cargo run -p pgctl -- pki verify --dir ../.local/certs    # expiry/chain inventory
```

A rotation must keep the old client certificate valid until every edge has switched, or a rolling restart produces TLS handshake failures. `MTLS_RELOAD_SECONDS` lets a running core pick up new material without a restart.

### 6.2 Verify channel isolation

1. Use the admin client certificate against `/internal/merchant/...`; expect `403 FORBIDDEN_SERVICE_IDENTITY`.
2. Use a certificate signed by a different CA; the handshake must fail.
3. Use no client certificate; the handshake must fail.
4. Use an authorized certificate with no bearer where the route requires one; expect `401 AUTH_REQUIRED`.
5. Use a `pg_test_` token on the Live plane; expect the sandbox-token-on-live error, and the reverse on the Sandbox plane.

### 6.3 Verify a `pg_live_` token

1. Create a token in the merchant portal; the plaintext is returned once.
2. Call `/api/v1/external/*` with `Authorization: Bearer pg_live_...`.
3. If the token has an IP allowlist and the request comes from another address, expect `403 ACCESS_TOKEN_IP_NOT_ALLOWED`.
4. Revoke it; the next call must return the revoked-token error.
5. Suspend the merchant; the next call must return `403 MERCHANT_NOT_ACTIVE`.

### 6.4 Emergency controls

- Disable a user (`status` away from `ACTIVE`); the next session request is rejected because the user is re-read.
- Revoke a session (logout) or rotate the signing key; `sessions_invalid_before` can invalidate older sessions for a user.
- Revoke an API token (`revokedAt`); the next API request is rejected.
- Suspend or close a merchant; token authentication refuses a non-ACTIVE merchant and checkout resolves the environment from the merchant status.
- Rotate `KMS_MASTER_KEY` only with the old key retained in `KMS_KEYS_JSON`, or existing vault ciphertext becomes unreadable.

## 7. Status and deviations

### Implemented

- TLS 1.3 mTLS server and clients with CA verification, CRLs and hot reload.
- Provider-identity classification/snapshots, owner-maintained `system_execution_plane`, unconditional plane fences, shared `pg-provider-policy` matrix, and Ed25519 testing-server attestation lifecycle/validation.
- Fake Rails provider credential domain, plane namespace, production config hardening and field-aware body redaction; provider-identity UI normalisation with no name/URL inference.
- Channel-bound CN authorization for the three internal namespaces plus the Sandbox channel.
- Database-backed authority checks on admin and merchant routes, closed catalogues and API-token scopes.
- Session JWTs (HS256/EdDSA), JWKS, refresh families, revocation and per-route MFA re-checks.
- Maker-checker at database, middleware and execution layers with 27 subject families.
- AES-256-GCM vault with v2 envelopes, write-only secrets, PAN guard and multi-layer redaction.
- Pinned-DNS SSRF guards in `pg-egress`, including the scoped Fake Rails exception.
- Signed/IP/inquiry webhook verification with fail-closed async v2, replay windows and dedupe.
- Edge LAN guard, rate limits, upload signature checks, raw-body preservation, session cookies/CSRF and strict headers.
- Object-storage and backup daemon CN/SAN authorization and `pgos1` encryption.

### Partial

- **Tenant RLS.** Policies exist for 15 tables and merchant-channel write transactions now run under `pgw_merchant_rt` with a request-scoped tenant (R1 P2). Merchant *read* handlers still query through the pooled `BYPASSRLS` login and rely on explicit `merchant_id` binds; a dedicated scoped merchant read login remains the next step for GAP-092. A missing merchant filter in the wallet list was found and fixed; the remaining merchant list modules were audited and carry `__merchant` or explicit binds.
- **PII blind indexes.** The schema columns and helpers exist; the runtime write paths do not fill them yet.
- **Storage mTLS.** Client certificates are issued; runtime PostgreSQL/Redis connections do not require a verified client certificate (external TLS databases can be configured with their own CA/leaf). The vault daemon has per-plane roots/KEK/AAD and a per-identity plane ACL; deploy delivers distinct Live/Sandbox client certificate leaves and fail-closed per-plane KEK keyrings (the operator/backup `object-storage-client` identity is explicitly cross-plane backup/ops material).
- **WORM retention.** Object-lock retention is advisory metadata plus a no-overwrite rule; the daemon cannot enforce S3 Object Lock.
- **Raw-body PAN guard.** The helper exists; the raw upload/inbound routes do not call it.
- **Sandbox continuity.** The Live-to-Sandbox session mirror resolves authoritative Live introspection/shared-Redis context, preserves status/role/authorities/MFA/maker-checker flags and fails closed without an authority; revocation is plane-neutral and fail-closed. Edge limiters use shared Redis windows when configured (bounded local fallback) and cookie CSRF uses the session-bound token.
- **Crypto tolerance.** `crypto_profiles.tolerance_seconds` is persisted (migration 82, schema 53, range 0–86400, default 300 s) and returned/updated through the admin API/wizard contract; channel/manifest webhook tolerances remain stored on `confirmation_channels.timestamp_tolerance_sec`.

### Missing / deferred

- Hardware HSM/cloud KMS adapters (the `KeyProvider` trait is the seam).
- A universal step-up re-authentication flow beyond the MFA-at-login rule.
- A verified PostgreSQL/Redis client-certificate posture.
- Data-loss-prevention or outbound secret scanning beyond redaction.
- Live multi-host PKI/attestation rotation and live official-provider/attested testing-server certification (BLOCKED_EXTERNAL: no external credentials/hosts).
- A live two-host object-storage/backup drill and automatic on-disk migration of pre-schema-52 vault layouts (documented manual move/rebuild remains).

### Known bugs / risks

- **Code risk:** the verified edge CN is not persisted in `http_access_logs`/`audit_outbox` (there is no column), so a forwarded-client-IP record cannot prove which edge forwarded the request.
- **Code risk:** a mirrored Sandbox user is resolved from authoritative Live introspection/shared state on refresh instead of trusting stale signed claims; a mirror created before introspection is configured still needs the refresh path or revocation to reach it.
- **Operational risk:** rotating the master key without retaining the old key id makes existing ciphertext unreadable.
- **Documentation gap:** historical claims that storage mTLS is enforced end to end and that every PII column is blind-indexed are wider than the code.
- **Provider policy risk:** the per-plane vault is physically and cryptographically isolated (roots, `pgos2` plane AAD, per-plane HKDF KEK keyrings delivered only to the matching core, distinct Live/Sandbox client certificates mapped one-to-one, per-plane backup manifests/escrow) and production fails closed without the explicit per-plane keyring; the pre-schema-52 vault layout migration is a documented manual copy/rebuild, and live official-sandbox/attested-testing-server and two-host vault certification remain BLOCKED_EXTERNAL/unrecorded.
- **Rate limiting and CSRF:** admin/merchant/checkout edges use shared Redis fixed/sliding windows when a shared store is configured (bounded local fallback otherwise); cookie sessions require the session-bound `x-pg-csrf` token exposed in the readable `pg_csrf` cookie.

## 8. Verification and tests

- `backend-rs/crates/pg-mtls/src/lib.rs` and `test_pki.rs` cover the mTLS/CN matrix and certificate material.
- `backend-rs/bins/core-rs/tests/**` and `backend-rs/crates/pg-http/src/policy.rs` cover channel/authn/authorities/MFA policy.
- `backend-rs/crates/pg-crypto/tests/**` covers Vault v1/v2, canonicalisation, webhooks, PII helpers and the audit anchor.
- `backend-rs/bins/admin-edge/src/http_tests.rs` covers the LAN guard and edge security behavior.
- `backend-rs/bins/merchant-edge/tests/**` and `backend-rs/bins/checkout-edge/tests/**` cover mTLS, env isolation, zero-trust checkout, raw inbound and sandbox routing.
- The in-file tests of `backend-rs/bins/object-storage-daemon-rs/src/main.rs` cover mTLS CN/SAN authorization and `pgos1`.
- `backend-rs/bins/backup-daemon-rs/tests/**` covers the control/WAL certificate planes and policy checks.
- `backend-rs/bins/pgctl/src/pki/**` covers issuance, renewal, revocation and inventory.
- Campaign closure (2026-12-17): `fake-rails-rs/tests/postgres.rs` 12 real-PG store tests + 1 portal/session PG test (migration/readiness, lifecycle/refunds/statements, idempotency/concurrent single-slot writes, restart/plane isolation, credentials, rollback, affected rows); `fake-rails-rs` lib 167 / provider_conformance 11 / http 46 pass; `pg-objstore` plane/pgos2 tests and object-storage-daemon 18 pass; `pg-flow-engine` egress policy/gateway contract and `pg-guard::resolver_contract` tests pass; core auth/sandbox-mirror/session tests and `core-rs` worker remediation 3 pass; `pg-redis`/`pg-domain-auth` revocation tests pass; deploy/plan/pgctl attestation and provider-policy tests pass (pg-deploy-config 121, pg-deploy-plan 289+3, pg-provider-policy 7, pgctl 546+4); integrated fresh-PG18 + Redis workspace suite is green (181 test-result summaries (145 test binaries + 36 doc-test blocks), 5,908 passed / 0 failed / 10 ignored). Official-provider sandbox and attested testing-server live external certification were not run (`BLOCKED_EXTERNAL`).

The finalization run executed the workspace suite against PostgreSQL 18 + Redis (5,301 passed / 3 skipped / 0 failed) plus the schema, route, golden-vector and migration gates. No separate external penetration test or live multi-host PKI rotation is recorded.

## 9. Source references

### Old design sections

- `design/01-platform-architecture/payment_gateway_final_design-v5.md` §2.1 service roles, §2.2 mTLS transport, §12 safeguards and STRIDE.
- `design/90-archive/superseded-architecture/payment-gateway-refined-design-v4.1.md` §10.1 safeguards, §10.2 STRIDE register, §15.2–§15.4 roles and four-eyes.
- `design/90-archive/delivery-logs/opencode_technical_delivery_design.md` §4.1 server/CN guard, §4.2 edge mTLS wrapper.
- The historical Rust port security design documents were removed in the 2026-12-23 R8 cleanup; this part is current.

### Code paths

- `backend-rs/crates/pg-mtls/src/**` for TLS/CRL/reload.
- `backend-rs/bins/core-rs/src/auth.rs`, `security/**` for authentication, MFA, PAN and transport checks.
- `backend-rs/crates/pg-http/src/policy.rs` for route policies.
- `backend-rs/crates/pg-domain-auth/src/**` for sessions, refresh families, API tokens and the authority catalogue.
- `backend-rs/crates/pg-crypto/src/{vault,vault_v2,key_provider,pii,audit_anchor,inbound_auth,redact}.rs` for secrets and anchors.
- `backend-rs/crates/pg-egress/src/**` for SSRF/egress.
- `backend-rs/crates/pg-edge/src/{client_ip,session_cookie,security,limits,upload}.rs` for edge controls.
- `backend-rs/crates/pg-db/src/{rls,uow}.rs` for tenant isolation.
- `backend-rs/bins/pgctl/src/pki/**` for the certificate bundle.

### Generated appendices

- `project-design/appendices/stale-claims-register.md`
- `project-design/appendices/env-and-config-matrix.md`
- `project-design/appendices/api-route-matrix.md`

## 10. Change history

- 2026-12-19 (round-4 remediation): session-bound CSRF is now mandatory in all cookie helpers (legacy static `x-pg-csrf: 1` accepted nowhere); distributed edge limiters recheck reconnect backoff under the lock and use epoch-safe fixed-window undo with bounded, non-evicting sliding-window memory fallback and mirrored shared/local failure counting; Fake Rails rejects caller-supplied client-certificate headers and accepts `X-Ssl-Client-Cert` only from a configured trusted proxy with `FAKE_RAILS_TRUST_PROXY_CLIENT_CERT=true` (Nginx requests optional client certs and overwrites the header); Sandbox rebuilds its verifier from local+current shared Live JWKS so removed Live keys stop verifying; Fake Rails webhooks resolve/pin public addresses and reject non-public targets; egress caches are bounded by TTL/client fingerprint and evaluate the attestation policy provider on every bind/send; provider/portal credentials and portal sessions enforce merchant/plane scope.

- 2026-12-19 (round-4 follow-up): Fake Rails provider request signing canonicalizes GET/DELETE query-only payloads and honors provider secret/output encodings; Nginx validates Fake Rails with the local PKI leaf and strips spoofed certificate headers; backup daemon provisioning installs PostgreSQL 18 client/server tools on dedicated backup hosts; core Sandbox emulator trust roots include the deployment internal CA (`MTLS_CA_CERT_PATH`) and rustls ring provider is installed at process start.

- 2026-11-03: Initial canonical security part written against `5a24f6f+working-tree`.
- 2026-11-05: Security hardening (MFA challenges, principal separation, cookie mode, shared throttles, PCI scope).
- 2026-11-08: Lockout, staff invitation, upload guards, durable revocations.
- 2026-11-16/25: Route-health hardening, sandbox control authorities, AML vocabulary, close-merchant revocation.
- 2026-12-01: Evolution Security v2 (Ed25519 sessions, refresh families, Vault v2, API Tokens v2, PII helpers, WORM anchor, inbound fail-closed, sliding-window limiter, RLS).
- 2026-12-17: Provider identity and plane policy enforcement (schema 51, owner-maintained plane metadata, unconditional fences, testing-server Ed25519 attestation, Fake Rails provider auth/credentials/plane namespace, scoped egress classification and production hardening).
- 2026-12-18 (round-3 remediation): admin/merchant cookie mode now validates the session-bound `x-pg-csrf` token (frontend session helpers read `pg_csrf`) and edge limiters use shared Redis windows when configured; core login/MFA/scope throttles fail closed when the configured shared auth-state store is unavailable; session idle and absolute lifetimes plus MFA-required cache removal are enforced; Fake Rails removes its credential cache (fresh authoritative DB or transaction-connection lookups), scopes portal/control idempotency after auth and adds revocable portal sessions; backup object-storage manifests are HMAC-authenticated and restored/drilled fail-closed; provider policy rechecks testing-server attestation at runtime; schema 54 adds durable Sandbox refund operations; provider docs add Arabic overview/getting-started/authentication/errors for all 20 providers and runtime tables expose capabilities/lifecycle/hosted/testing/examples. Residuals remain: per-plane Fake Rails separation, portal row-level merchant scope/session pruning, XLSX statement parser, external certification (`BLOCKED_EXTERNAL`) and live multi-host/DR evidence unrecorded.
- 2026-12-17 (audit remediation closure): Fake Rails dedicated PostgreSQL 18 runtime store + manifest-derived runtime auth/validation; plane-neutral fail-closed revocation and authoritative Live introspection/shared-Redis Sandbox mirror; API-token rejection on Session routes and refresh-family/idle-timeout enforcement; `evaluate_outbound_target` wired into flow egress (heuristics/header injection removed); inbound correlation binding and IPv4/IPv6 allowlists; per-plane object vault (`pgos2` AAD, fail-closed per-plane KEK keyrings, distinct Live/Sandbox client leaves, plane API/ACL, migration 81/schema 52) and tolerance persistence (migration 82/schema 53); per-plane backup manifests/escrow; attestation key-id/fingerprint/rotation delivery; Fake Rails portal HttpOnly cookie/CSRF sessions. Residuals: per-process edge limiters, admin/merchant cookie mode static CSRF marker, Fake Rails portal session pruning/row-level merchant filtering, external live certification BLOCKED_EXTERNAL, pre-schema-52 manual vault upgrade and live two-host vault drill unrecorded.
- 2026-12-02: Rewritten for the completed Rust/ntex implementation (rustls mTLS, CRL/hot reload, per-route MFA, 27 approval subjects, 653 routes).
