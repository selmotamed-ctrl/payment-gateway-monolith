# Round 3 — Batch Plan (auth, sessions, RBAC/RLS, crypto hot paths)

**Theme:** remove duplicate per-request work on the authenticated path without weakening revocation,
MFA, tenant scoping or session/API-token wire contracts.
**Build:** thin LTO (`core-rs` scoped).

## Executed in this round

| Item | Change | Evidence |
| :--- | :--- | :--- |
| MFA guard duplicate user read | `security/mfa.rs` adds a hard-bounded `HashMap` cache (16,384 entries, 5 s TTL, `AUTH_MFA_CACHE_TTL_MS`, ≤30 s cap, poison-safe) of `users.mfa_required`, so the guard no longer reads the same `users` row the session resolver just loaded | code + `cargo test -p core-rs` auth/MFA tests; cache never caches an error |
| Cache invalidation | admin staff/profile security writes can call `reset_mfa_required_cache()`; the TTL is the bound for cross-node edits | documented in the runtime part |
| Worker/env documentation | new R2/R3 keys (`AUTH_MFA_CACHE_TTL_MS`, worker TTLs/cadences) documented; `AUTH_MFA_CACHE_TTL_MS` added to the runtime part | `project-design/parts/00-platform/03-runtime-and-config.md` |

## Deliberately deferred (with rationale)
- **Negative-revocation memo** and **API-token row cache**: security-sensitive; need in-process
  write-path invalidation for logout/revoke/rotate and the cache guard-rails. A 5 s negative memo is
  designed (A5 R3-A5-02) but not shipped without the revocation-write hooks; the per-request Redis
  flag remains the cross-node control.
- Single JWT-header parse / pre-decoded Ed25519 `VerifyingKey`s: pure CPU (~10-25 µs/request), no
  security trade-off; R6 CPU batch.
- Edge repeated token decode and body copies: R6/R7.
- Staff report-execution slots: R6 after the report memory work.

## Verification plan
- `cargo test -p core-rs --lib` auth/MFA/security suites; `cargo fmt/clippy`; routes check;
  session/API-token golden vectors; W6 auth-bearing endpoints (merchant.payments, admin list)
  unchanged; project-design build/check; `git diff --check`.
