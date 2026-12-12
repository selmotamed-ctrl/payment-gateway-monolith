-- pgw:no-transaction
-- ============================================================================
-- Campaign v2 R2: active grace-expiry claim index (2026-12-07).
--
-- `ExpirySweeperWorker` claims terminal candidates by
-- `COALESCE(grace_expires_at, expires_at) <= now()` ordered by the same
-- expression every 5 s. `grace_expires_at` is NOT NULL, so the expression is
-- just `grace_expires_at`; no index covered it and each tick full-scanned the
-- 521k-row table (12 scans/minute of the idle tax). This partial index keeps
-- only non-terminal attempts (the claim's predicate) and covers the id/substatus
-- the claim returns.
-- ============================================================================
SET lock_timeout = '5s';

DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_active_grace_expiry_partial_idx";
CREATE INDEX CONCURRENTLY "payment_attempts_active_grace_expiry_partial_idx"
  ON "payment_attempts" ("grace_expires_at", "status")
  INCLUDE ("id", "substatus")
  WHERE "terminal_at" IS NULL;

RESET lock_timeout;
