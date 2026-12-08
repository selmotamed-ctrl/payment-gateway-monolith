-- pgw:no-transaction
-- ============================================================================
-- Campaign v2 R1: covering recency index for the admin transaction list and
-- short-term search (2026-12-07).
--
-- The admin list orders by (created_at DESC, id DESC) with LIMIT/OFFSET; the
-- short-term search path reads the newest 20,000 attempts and filters the five
-- search columns index-only. The plain key columns are immutable; the INCLUDE
-- columns (reference/provider/network/gateway/idempotency) are patched once on
-- finalize, so this index gets one update per finalize and no update on status
-- changes. `created_at`/`id` are never updated, so status/amount updates do not
-- touch it (HOT is already 0% on this table, Campaign 2 R0).
--
-- A single covering index replaces the earlier plain (created_at, id) index:
-- the plain index was built and then dropped in a later migration, wasting a
-- full concurrent build on a populated table (RADV-03). DROP+CREATE repairs an
-- INVALID index left by an aborted concurrent build.
-- ============================================================================
SET lock_timeout = '5s';

DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_search_recency_cov_idx";
CREATE INDEX CONCURRENTLY "payment_attempts_search_recency_cov_idx"
  ON "payment_attempts" ("created_at" DESC, "id" DESC)
  INCLUDE (
    "reference",
    "provider_reference",
    "network_reference",
    "gateway_reference",
    "idempotency_key",
    "merchant_id"
  );

DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_created_id_keyset_idx";

RESET lock_timeout;
