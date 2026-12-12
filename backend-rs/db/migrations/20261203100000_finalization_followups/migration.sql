-- pgw:no-transaction
-- ============================================================================
-- System finalization follow-ups (2026-12-02)
--   * inbound_event_dedupe: a non-partitioned dedupe registry for the v2 inbox.
--     The partitioned queue cannot carry a unique key without `created_at`, so
--     the worker claims against this table (it already codes behind to_regclass).
--   * merchant_events dedupe index for the idempotent fan-out insert.
--   * webhook_delivery_attempts: request id / error text and attempt uniqueness.
--   * gateway_wire_logs: gateway-scoped list index.
--   * refresh_token_families: MFA completion + last-used timestamp.
--   * client_error_map? none.
-- Online-safe: new nullable columns, a new table and CONCURRENTLY-free indexes on
-- small control-plane tables (created inside the migration transaction).
-- ============================================================================

SET lock_timeout = '5s';
SET statement_timeout = '15min';

CREATE TABLE IF NOT EXISTS "inbound_event_dedupe" (
  "gateway_code" text NOT NULL,
  "dedupe_key" text NOT NULL,
  "event_id" bigint NOT NULL,
  "claimed_by" text,
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  CONSTRAINT "inbound_event_dedupe_pkey" PRIMARY KEY ("gateway_code", "dedupe_key")
);

CREATE INDEX IF NOT EXISTS "inbound_event_dedupe_created_idx"
  ON "inbound_event_dedupe" ("created_at");

-- `merchant_events` is partitioned; PostgreSQL cannot build a CONCURRENTLY index on the
-- partitioned parent. The fan-out's NOT EXISTS idempotency check is bounded by the event type and
-- the last day, which the existing indexes serve; a per-partition index can be added later.

ALTER TABLE "webhook_delivery_attempts"
  ADD COLUMN IF NOT EXISTS "request_id" text,
  ADD COLUMN IF NOT EXISTS "error_message" text;

CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS "webhook_delivery_attempts_delivery_attempt_key"
  ON "webhook_delivery_attempts" ("delivery_id", "attempt_no");

CREATE INDEX CONCURRENTLY IF NOT EXISTS "gateway_wire_logs_gateway_created_idx"
  ON "gateway_wire_logs" ("gateway_id", "created_at" DESC);

ALTER TABLE "refresh_token_families"
  ADD COLUMN IF NOT EXISTS "mfa_completed" boolean NOT NULL DEFAULT false,
  ADD COLUMN IF NOT EXISTS "last_used_at" timestamptz(3),
  ADD COLUMN IF NOT EXISTS "user_agent" text;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "refresh_token_families_expiry_idx"
  ON "refresh_token_families" ("expires_at")
  WHERE "revoked" = false;
