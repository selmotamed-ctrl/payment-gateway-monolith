-- pgw:no-transaction
-- ============================================================================
-- Campaign v2 R4: drop the unused timezone-expression index (2026-12-07).
--
-- `payment_attempts_created_at_tz_idx` (11 MB) is maintained by a trigger on
-- every insert but no query references `created_at_tz` (R0 W5: idx_scan = 0;
-- `rg created_at_tz` finds only the generated model field). The column and its
-- sync trigger stay; only the unused index is removed, cutting one btree write
-- from every payment insert (X-01).
-- ============================================================================
SET lock_timeout = '5s';

DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_created_at_tz_idx";

RESET lock_timeout;
