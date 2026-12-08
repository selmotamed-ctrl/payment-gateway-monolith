# Round 3 — Audit Findings (auth, sessions, RBAC/RLS, crypto hot paths)

**Measured context:** payer checkout routes are `Authn::None`, so W1 does not pay auth. The cost is
paid by admin/merchant UI traffic (W2/W3) and machine API-token traffic. Per staff session request
today: **2 JWT verifications, 3 DB round trips, 1 Redis round trip, ~150 allocations**, ~0.7-1.5 ms.

## Per-request path (A5)

| Step | Cost | File |
| :--- | :--- | :--- |
| route lookup allocates 2 Strings | ~100 ns | `routes/mod.rs:250-267` |
| bearer token owned String | 1 alloc | `auth.rs:973-985` |
| JWT header decoded 2-3× | 3-9 µs + allocs | `auth.rs:553`, `session_v2.rs:424,544,663,879` |
| HS256 HKDF derived per verify | 1-3 µs | `session.rs:301,369` |
| revocation: Redis PTTL + DB SELECT | 0.3-0.9 ms | `auth.rs:120-146,785` |
| `find_user` full row | DB RTT + JSONB allocs | `auth.rs:798`, `pg-db/repo.rs:184` |
| authorities/scope arrays materialised 3× | ~150 Strings | `auth.rs:831`, `principal.rs:96`, `authorities.rs:416` |
| MFA guard: full JWT verify again + `find_user` again | +1 verify + 1 DB RTT | `security/mfa.rs:144-179` |

## Findings

### [R3-A5-01] MFA guard duplicates the JWT verification and the user read on every staff request
- **P1** · `security/mfa.rs:144-179`, `auth.rs:615-627`, `routes/mod.rs:362-368`
- **Fix:** request-scoped `MfaContext { token_mfa, user_mfa_required }` extension written by `resolve_session` (both values already in hand; `UserRow.mfa_required` exists but is dropped). Keep the fallback path for API tokens/tests and the `same_subject` UUID check.
- **Impact:** −1 JWT verify + −1 DB RTT per staff request (~25-35% of auth cost).

### [R3-A5-02] Revocation costs a Redis RTT + a DB SELECT on every authenticated request
- **P1** · `auth.rs:120-146,785`, `pg-redis/auth_state.rs:484-494`, `pg-db/repo.rs:213-223`
- **Fix:** negative-revocation memo (jti → Instant) with 5 s TTL, 65,536-entry bound, poison-safe, plus a process-local revoked denylist checked first (write-path invalidation); keep the Redis PTTL on every request (cross-node signal).
- **Impact:** −1 DB query/RTT per authenticated request; staleness only widens the Redis-loss fallback ≤5 s (documented, env-tunable).

### [R3-A5-03] HS256 session key HKDF-derived per verification
- **P2** · `pg-domain-auth/session.rs:301-319,363-390`
- **Fix:** derive once per process into `SessionRuntime` (OnceLock `EncodingKey`/`DecodingKey`); keep free functions for golden tests.
- **Impact:** −1-3 µs/request; bytes unchanged (I8).

### [R3-A5-04] JWT header decoded 2-3×; Ed25519 keys re-parsed per request
- **P2** · `auth.rs:553,541-545`, `session_v2.rs:424,544-586,663-694,879-890`
- **Fix:** parse header once, pass `(alg,kid)`; pre-decode `VerifyingKey`s when the verifier/JWKS is built (one scalar mult per request instead of base64+decompress).
- **Impact:** −10-20 µs EdDSA, −2 JSON header parses HS256.

### [R3-A5-05] Edges re-parse the session token 2-4× per request into full `Value` trees
- **P2** · `admin-edge/dispatch.rs:568-749`, `admin-edge/auth.rs:86-234`; merchant edge equivalents
- **Fix:** decode once per request into `SessionHints` (`&str` slices / compact strings), pass to guards; keep `extract_authority_hints` as the test-facing decoder.
- **Impact:** −1-4 base64+JSON parses and authority copies per admin request (~10-40 µs edge CPU).

### [R3-A5-06] API-token auth has no cache (row + array_agg + HMAC + decode per request)
- **P2** · `auth.rs:669-776`, `pg-db/repo.rs:82-167`
- **Fix:** bounded cache keyed by token hash/public id, 16,384 entries, TTL 5 s (env-overridable downward), poison-safe; invalidate on revoke/rotate in-process; never cache the raw secret.
- **Impact:** −1 DB query/RTT (~0.3-0.5 ms) per API-token request; IP allow-list/expiry/plane/merchant status still evaluated per request.

### [R3-A5-07] Authorities/scope arrays materialised 3× per session request
- **P3** · `auth.rs:831-842`, `principal.rs:96-104`, `authorities.rs:416-433`
- **Fix:** one `Arc<[String]>` shared by `authorities`/`scopes` or a `scopes()` accessor.
- **Impact:** −51-102 String allocs per staff request.

### [R3-A5-08] Route lookup allocates 2 Strings/request; security headers rebuild names/values per response
- **P3** · `routes/mod.rs:250-267`, `pg-http/security.rs:52-80`
- **Fix:** borrowed `(&'static str,&'static str)` index; cache header name/value pairs in a `OnceLock`.
- **Impact:** −2 allocs/request core, −8-16 allocs/response edges (~20k allocs/s at W1 rate).

### [R3-A5-09] Sandbox plane reads `users` 3× per request
- **P3** · `auth/sandbox_mirror.rs:113-148`, `auth.rs:798,615`
- **Fix:** add `updated_at` to `UserRow` (removes `user_updated_at` query) + R3-A5-01 (removes the third).
- **Impact:** −1 DB query/request; −3 → −1 with R3-A5-01.

### [R3-A5-10] Cache guard-rails (security finding, not a defect)
- **P2** · `auth.rs:105-146,184-189`, `pg-db/repo.rs:184-223`
- Any new auth cache: hard MAX_ENTRIES, TTL ≤5 s, in-process write invalidation, poison-safe, never raw secrets, env-rendered TTL with a documented maximum. Do **not** cache `users` rows across requests this round (status/suspension lag).

### [R3-A5-11] Edge request bodies materialised as `Value` then copied twice per response
- **P3** · `admin-edge/dispatch.rs:694-814,1113-1123`, `merchant-edge/{upstream,forward}.rs`
- **Fix:** pass `Vec<u8>` through `body_response` (zero-copy into `Body`), reuse the serialized buffer when no mapper changed it; signatures over final bytes.
- **Impact:** −2 body copies per edge response (0.2-1 ms on 100-500 KB list pages).

### [R3-A5-12] Core has no runtime limiter; staff report execute is unbounded
- **P2** · `pg-http/policy.rs:51-92`, `report_host.rs:1067-1112`, `admin_report_engine/writes.rs:2864`
- **Fix:** generic execution slots keyed by `(plane, subject)` (global 4 + per-user 2) applied to staff report execute/preview; keep merchant behaviour identical; coordinate any new error code with the transcript owner.
- **Impact:** protects the 8-connection report line and PG CPU from a single session.

## RBAC/RLS audit result
No access-widening defect found. `pgw_app_login` is BYPASSRLS (GAP-092), so isolation rests on explicit
filters; `routes/merchant/scope_guard.rs` statically fails the build if a merchant ListSpec omits
`__merchant`/`__owner`/`__applications`; 25+ sites use `assert_application_in_scope`; report tenant
scope is injected per alias and re-asserted per row with a P1 escalation. Residual P3: `Principal::
require_application_scope` is dead code; delete or wire it to the token path to avoid future drift.

## R3 implementation status (this round)

- **Implemented:** R3-A5-01 partial — a hard-bounded (16,384), 5 s-TTL, poison-safe cache of
  `users.mfa_required` in `security/mfa.rs` (`AUTH_MFA_CACHE_TTL_MS`) removes the guard's second
  user-row read on every staff/merchant-sensitive request. The duplicate token verification
  remains (the guard intentionally re-verifies the presented token; the DB read was the larger
  cost).
- **Implemented:** worker documentation for the new R2/R3 keys.
- **Deferred:** negative-revocation memo and API-token row cache (security-sensitive; require the
  cache guard-rails and write-path invalidation in a dedicated change), single header parse and
  pre-decoded Ed25519 keys, edge multi-decode and body copies, staff report execution slots.

## R3 batch plan
1. MFA context + `UserRow.updated_at` (P1, no cache risk).
2. Negative-revocation memo + API-token cache behind `AUTH_CACHE_TTL_MS` (P1, bounded, invalidated).
3. HKDF/header/verifying-key pre-computation (P2, pure CPU).
4. Edge single decode + body-copy removal (P2).
5. Execution slots + cache guard-rail docs (P2).

**Must not change:** session/API-token wire formats, Principal JSON, error codes/order, `x-pg-*`
headers, revocation semantics beyond the agreed TTL, golden session/token vectors, mTLS CN table.
