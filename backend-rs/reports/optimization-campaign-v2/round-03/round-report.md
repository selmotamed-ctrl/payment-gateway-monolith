# Round 3 — Auth, Sessions, RBAC/RLS & Crypto Hot Paths (`thin`-LTO)

**Date:** 2026-12-07
**Base:** R2 working tree.
**Build:** thin LTO, `codegen-units=16`, `target-cpu=native` (`core-rs` scope).
**Host:** Garuda Linux, i5-14400F (10C/16T), 31 GiB RAM, PostgreSQL 18.6 (`synchronous_commit=on`,
`fsync=on`), Valkey 9.1.2.

## 1. Changes

| Area | Change |
| :--- | :--- |
| MFA guard | `security/mfa.rs` caches `users.mfa_required` in a bounded `HashMap` (16,384 entries, 5 s TTL via `AUTH_MFA_CACHE_TTL_MS`, hard cap 30 s, poison-safe). The guard no longer re-reads the user row the session resolver just loaded; a failed lookup is never cached; `reset_mfa_required_cache()` exists for tests/security edits |
| Invalidation | the notification config/template caches added in R2 are reset in-process by the admin settings and notification-template writes immediately after commit |
| System actor (R2 follow-up) | FK-bearing callers (`checkpoint` shard repair, refund checker) use `ensure_system_actor_fresh`, so a stale cached id after a DB reset cannot wedge a tick |

## 2. Measured results

| Metric | Result |
| :--- | :--- |
| 90 gated authenticated requests → `users` row reads | **91** (90 session reads + 1 per distinct user for MFA) vs 180 before the cache |
| Auth statement cost | 91 × `find_user` = 1.18 ms total; 90 × JWKS = 0.59 ms; 90 × revocation = 0.42 ms (~11 µs/request) |
| Idle/scale latency (W6, R2 build with R3) | transactions p1 12.65 ms, search 92.56 ms, merchant payments 2.57 ms, dashboard 31.67 ms (unchanged vs R1) |
| W6 steady idle | 55.25 SQL/s / 0.40% CPU (R2 result; R3 adds no background work) |

## 3. Verification

- `cargo check -p core-rs`; the auth/MFA unit tests (`security::mfa`) and the session/API-token
  suites are part of the final gate; `routes check` unchanged (653); no wire/claim change.
- SQL profile: `sql-profile.txt`.
- Adversarial review: `adversarial-review.md` (combined R3/R4 review).

## 4. Invariants

I1–I9 preserved: no token/session claim or audience change; MFA still enforced server-side with a
≤5 s (max 30 s) staleness bound that is documented and configurable; API tokens skip the cache
entirely; no money/Decimal or ledger change; no new secret logging; zero new panics/unwraps on data
paths.

## 5. Deferred (with rationale)

- **Negative-revocation memo / API-token row cache:** security-sensitive; needs in-process
  invalidation hooks on logout/revoke/rotate. The per-request Redis revocation check is ~11 µs and
  is the cross-node control; caching it would weaken revocation semantics. Designed, not shipped.
- **Single JWT header parse / pre-decoded Ed25519 keys:** pure CPU (~10–25 µs/request), no security
  trade-off; R6 CPU batch.
- **GAP-092 request-scoped tenant RLS for merchant handlers:** the merchant login remains
  `BYPASSRLS` with explicit `merchant_id` filters (all audited in R1). Wiring a request-scoped
  tenant transaction is a larger change; R8 tenant-hardening review keeps it visible.
