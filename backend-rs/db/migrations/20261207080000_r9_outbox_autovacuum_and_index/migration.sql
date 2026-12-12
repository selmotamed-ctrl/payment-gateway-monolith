-- pgw:no-transaction
-- ============================================================================
-- Round 9 performance & tail-latency migration (2026-12-07):
-- 1. Tune outbox_events for high-churn queue workloads (fillfactor=80 and
--    aggressive autovacuum every 1% / 200 dead tuples with 0 cost delay) so
--    OutboxRelayWorker never walks tens of thousands of dead index tuples
--    under sustained payment throughput.
-- 2. Add tight partial covering index on (id, topic) WHERE processed_at IS
--    NULL AND parked_at IS NULL matching both the idle EXISTS probe and
--    RELAY_SELECT_SQL.
-- ============================================================================

SET lock_timeout = '5s';
SET statement_timeout = '15min';

ALTER TABLE public."outbox_events"
  SET (
    fillfactor = 80,
    autovacuum_vacuum_scale_factor = 0.01,
    autovacuum_vacuum_threshold = 200,
    autovacuum_vacuum_cost_delay = 0
  );

CREATE INDEX CONCURRENTLY IF NOT EXISTS "outbox_events_pending_active_idx"
  ON public."outbox_events" ("id", "topic")
  WHERE "processed_at" IS NULL AND "parked_at" IS NULL;
