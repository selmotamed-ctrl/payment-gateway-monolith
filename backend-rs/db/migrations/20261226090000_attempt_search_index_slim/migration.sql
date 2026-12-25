-- pgw:no-transaction
-- Slim payment_attempts_trgm_search_idx from 5 columns to 4 (drop idempotency_key) and add
-- a B-tree index on idempotency_key for exact, case-sensitive search matches (F1 / Task 1).
-- Schema stays 54.
SET lock_timeout = '5s';

DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_idempotency_key_idx";
CREATE INDEX CONCURRENTLY "payment_attempts_idempotency_key_idx"
  ON "payment_attempts" ("idempotency_key");

DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_trgm_search_idx_new";
CREATE INDEX CONCURRENTLY "payment_attempts_trgm_search_idx_new"
  ON "payment_attempts" USING gin (
    "reference" gin_trgm_ops,
    "provider_reference" gin_trgm_ops,
    "gateway_reference" gin_trgm_ops,
    "network_reference" gin_trgm_ops
  ) WITH (fastupdate = on, gin_pending_list_limit = 16384);

DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_trgm_search_idx";
ALTER INDEX "payment_attempts_trgm_search_idx_new"
  RENAME TO "payment_attempts_trgm_search_idx";

RESET lock_timeout;
