-- pgw:no-transaction
-- Index outbox_events(aggregate_id) for insert_transition_outbox NOT EXISTS checks (V2).
-- Schema stays 54 (index-only concurrent DDL).
SET lock_timeout = '5s';

DROP INDEX CONCURRENTLY IF EXISTS "outbox_events_aggregate_id_idx";
CREATE INDEX CONCURRENTLY "outbox_events_aggregate_id_idx"
  ON "outbox_events" ("aggregate_id");

RESET lock_timeout;
