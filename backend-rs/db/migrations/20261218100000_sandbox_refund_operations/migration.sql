-- pgw:no-transaction
-- Durable Sandbox refund operation state (schema 54).
--
-- The Sandbox Studio refund previously invoked the provider network call inside one transaction
-- holding the payment-attempt FOR UPDATE lock. Refunds now use a durable three-phase state
-- machine: reserve capacity and intent in a short transaction, dispatch the provider call outside
-- any transaction, then finalize ledger/status/outbox/audit atomically. These columns record the
-- intent, immutable provider idempotency identity, provider evidence, retry/reconciliation state
-- and client idempotency key on the existing `adjustments` row.

SET lock_timeout = '5s';

ALTER TABLE "adjustments"
  ADD COLUMN IF NOT EXISTS "provider_operation_state" TEXT,
  ADD COLUMN IF NOT EXISTS "provider_idempotency_key" TEXT,
  ADD COLUMN IF NOT EXISTS "client_idempotency_key" TEXT,
  ADD COLUMN IF NOT EXISTS "client_request_hash" TEXT,
  ADD COLUMN IF NOT EXISTS "provider_attempted_at" TIMESTAMPTZ,
  ADD COLUMN IF NOT EXISTS "provider_confirmed_at" TIMESTAMPTZ,
  ADD COLUMN IF NOT EXISTS "provider_error" TEXT,
  ADD COLUMN IF NOT EXISTS "provider_response_json" JSONB,
  ADD COLUMN IF NOT EXISTS "operation_attempts" INTEGER NOT NULL DEFAULT 0,
  ADD COLUMN IF NOT EXISTS "next_reconcile_at" TIMESTAMPTZ,
  ADD COLUMN IF NOT EXISTS "operation_source" TEXT;

DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint
     WHERE conname = 'adjustments_provider_operation_state_check'
  ) THEN
    ALTER TABLE "adjustments"
      ADD CONSTRAINT "adjustments_provider_operation_state_check"
      CHECK (
        "provider_operation_state" IS NULL
        OR "provider_operation_state" IN (
          'RESERVED',
          'DISPATCHING',
          'PROVIDER_CONFIRMED',
          'PROVIDER_REJECTED',
          'AMBIGUOUS',
          'RECONCILIATION_REQUIRED',
          'FINALIZED',
          'FAILED'
        )
      );
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint
     WHERE conname = 'adjustments_operation_attempts_check'
  ) THEN
    ALTER TABLE "adjustments"
      ADD CONSTRAINT "adjustments_operation_attempts_check"
      CHECK ("operation_attempts" >= 0);
  END IF;
END $$;

CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS "adjustments_sandbox_client_idempotency_key"
  ON "adjustments" ("source_attempt_id", "client_idempotency_key")
  WHERE "client_idempotency_key" IS NOT NULL AND "type" = 'REFUND';

CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS "adjustments_provider_idempotency_key"
  ON "adjustments" ("provider_idempotency_key")
  WHERE "provider_idempotency_key" IS NOT NULL;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "adjustments_sandbox_operation_recovery"
  ON "adjustments" ("next_reconcile_at", "updated_at")
  WHERE "provider_operation_state" IN (
    'RESERVED',
    'DISPATCHING',
    'PROVIDER_CONFIRMED',
    'AMBIGUOUS',
    'RECONCILIATION_REQUIRED'
  );

UPDATE "schema_versions" SET "version" = 54 WHERE "id" = 1;
