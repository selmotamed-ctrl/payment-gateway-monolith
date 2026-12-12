-- pgw:no-transaction
-- ============================================================================
-- Campaign v2 R1: ordered-scan indexes for the secondary global-search
-- providers (2026-12-07).
--
-- Each provider ORs its own text columns with a joined table (users for
-- approvals, payment_attempts for adjustments/cases/disputes) and orders by a
-- timestamp that had no standalone btree, so 10-16k-row tables paid 20-27 ms
-- per search. These indexes let the planner read in recency order and stop
-- after the candidate window instead of sorting the whole table.
--
-- created_at/id are immutable: no HOT impact.
-- ============================================================================
SET lock_timeout = '5s';

DROP INDEX CONCURRENTLY IF EXISTS "approval_requests_created_id_idx";
CREATE INDEX CONCURRENTLY "approval_requests_created_id_idx"
  ON "approval_requests" ("created_at" DESC, "id" DESC);

DROP INDEX CONCURRENTLY IF EXISTS "adjustments_created_id_idx";
CREATE INDEX CONCURRENTLY "adjustments_created_id_idx"
  ON "adjustments" ("created_at" DESC, "id" DESC);

DROP INDEX CONCURRENTLY IF EXISTS "operator_cases_created_id_idx";
CREATE INDEX CONCURRENTLY "operator_cases_created_id_idx"
  ON "operator_cases" ("created_at" DESC, "id" DESC);

DROP INDEX CONCURRENTLY IF EXISTS "aml_cases_created_id_idx";
CREATE INDEX CONCURRENTLY "aml_cases_created_id_idx"
  ON "aml_cases" ("created_at" DESC, "id" DESC);

RESET lock_timeout;
