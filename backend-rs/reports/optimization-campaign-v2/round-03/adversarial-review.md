# Round 3 — Adversarial Diff Review

The reviewer focused on the MFA cache and the cache invalidation wiring (shared with the R4 review
record, which contains the full text).

## Confirmed sound
- Bounded `HashMap<Uuid, _>` (16,384), 5 s TTL, ≤30 s cap, poison-safe; failed lookups never cached;
  API-token principals return before the cache is consulted.
- The two invalidation hooks run after commit and hold no lock; `restore-apply` was added to the
  communication reset set.
- No new panics/unwraps, no wire/claim change, no secret logging.

## Tracked P3 notes
- A stale `mfa_required=false` after a staff security edit is bounded by the 5 s TTL (max 30 s);
  `reset_mfa_required_cache()` exists but the staff user-edit path relies on the TTL.
- Secondary settings/template writers are TTL-bounded (freshness only).

**Verdict: no P0/P1; ship.**
