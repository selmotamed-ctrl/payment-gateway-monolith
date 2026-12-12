-- pgw:no-transaction
-- ============================================================================
-- Campaign v2 R1: merchant portal read indexes (2026-12-07).
--
-- 1. `payment_attempts (merchant_id, rail_id)` serves the rail-option picker
--    (`EXISTS` probe per rail) instead of a DISTINCT scan of the merchant's
--    whole attempt history on every payments page load.
-- 2. `adjustments (source_attempt_id)` serves the merchant-360 adjustments
--    scope and adjustment lookups by attempt; the table had no index on that
--    column.
--
-- All key columns are immutable (`rail_id` is fixed at attempt insert,
-- `source_attempt_id` at adjustment insert), so neither index can block a HOT
-- update. DROP+CREATE repairs an INVALID index left by an aborted concurrent
-- build (IF NOT EXISTS would keep it).
-- ============================================================================
SET lock_timeout = '5s';

DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_merchant_rail_idx";
CREATE INDEX CONCURRENTLY "payment_attempts_merchant_rail_idx"
  ON "payment_attempts" ("merchant_id", "rail_id");

DROP INDEX CONCURRENTLY IF EXISTS "adjustments_source_attempt_id_idx";
CREATE INDEX CONCURRENTLY "adjustments_source_attempt_id_idx"
  ON "adjustments" ("source_attempt_id");

RESET lock_timeout;
