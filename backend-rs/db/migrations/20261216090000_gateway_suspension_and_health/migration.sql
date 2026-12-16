-- pgw:no-transaction
-- Gateway suspension, retirement and gateway-level circuit breaker (schema version 50).
--
-- Gateway health mirrors `rail_routes` health: `health_computed_state` is what the route-health
-- worker derives from the gateway's routes, `health_override_state` is an explicit admin
-- override and `health_state` is the effective value. `gateway_status_events` and
-- `gateway_health_events` are append-only histories for the gateway detail page and audit trail.

SET lock_timeout = '5s';

ALTER TABLE "gateways"
  ADD COLUMN IF NOT EXISTS "health_state" "HealthState" NOT NULL DEFAULT 'HEALTHY',
  ADD COLUMN IF NOT EXISTS "health_computed_state" "HealthState" NOT NULL DEFAULT 'HEALTHY',
  ADD COLUMN IF NOT EXISTS "health_computed_reason" TEXT,
  ADD COLUMN IF NOT EXISTS "health_computed_at" TIMESTAMP(3),
  ADD COLUMN IF NOT EXISTS "health_override_state" "HealthState",
  ADD COLUMN IF NOT EXISTS "health_override_reason" TEXT,
  ADD COLUMN IF NOT EXISTS "health_override_set_at" TIMESTAMP(3),
  ADD COLUMN IF NOT EXISTS "health_override_set_by" UUID,
  ADD COLUMN IF NOT EXISTS "health_override_expires_at" TIMESTAMP(3),
  ADD COLUMN IF NOT EXISTS "health_override_approval_id" UUID,
  ADD COLUMN IF NOT EXISTS "health_reason" TEXT,
  ADD COLUMN IF NOT EXISTS "health_changed_at" TIMESTAMP(3),
  ADD COLUMN IF NOT EXISTS "health_consecutive_failures" INTEGER NOT NULL DEFAULT 0,
  ADD COLUMN IF NOT EXISTS "health_probe_successes" INTEGER NOT NULL DEFAULT 0,
  ADD COLUMN IF NOT EXISTS "health_probe_failures" INTEGER NOT NULL DEFAULT 0,
  ADD COLUMN IF NOT EXISTS "health_last_probe_at" TIMESTAMP(3),
  ADD COLUMN IF NOT EXISTS "health_next_probe_at" TIMESTAMP(3);

DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'gateways_health_override_set_by_fkey') THEN
    ALTER TABLE "gateways"
      ADD CONSTRAINT "gateways_health_override_set_by_fkey"
      FOREIGN KEY ("health_override_set_by") REFERENCES "users"("id")
      ON DELETE SET NULL ON UPDATE CASCADE;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'gateways_health_override_approval_id_fkey') THEN
    ALTER TABLE "gateways"
      ADD CONSTRAINT "gateways_health_override_approval_id_fkey"
      FOREIGN KEY ("health_override_approval_id") REFERENCES "approval_requests"("id")
      ON DELETE SET NULL ON UPDATE CASCADE;
  END IF;
END $$;

UPDATE "gateways"
SET "health_computed_at" = COALESCE("health_computed_at", "updated_at"),
    "health_changed_at" = COALESCE("health_changed_at", "updated_at")
WHERE "health_computed_at" IS NULL OR "health_changed_at" IS NULL;

CREATE TABLE IF NOT EXISTS "gateway_status_events" (
  "id" UUID NOT NULL,
  "created_at" TIMESTAMP(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
  "gateway_id" UUID NOT NULL,
  "from_status" "GatewayStatus",
  "to_status" "GatewayStatus" NOT NULL,
  "action" TEXT NOT NULL,
  "reason_code" TEXT,
  "reason" TEXT,
  "actor_user_id" UUID,
  "approval_request_id" UUID,
  CONSTRAINT "gateway_status_events_pkey" PRIMARY KEY ("id")
);

CREATE TABLE IF NOT EXISTS "gateway_health_events" (
  "id" UUID NOT NULL,
  "created_at" TIMESTAMP(3) NOT NULL DEFAULT CURRENT_TIMESTAMP,
  "gateway_id" UUID NOT NULL,
  "from_state" "HealthState",
  "to_state" "HealthState" NOT NULL,
  "source" "RouteHealthEventSource" NOT NULL,
  "reason" TEXT,
  "evidence_json" JSONB,
  "actor_user_id" UUID,
  "approval_request_id" UUID,
  CONSTRAINT "gateway_health_events_pkey" PRIMARY KEY ("id")
);

DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'gateway_status_events_gateway_id_fkey') THEN
    ALTER TABLE "gateway_status_events"
      ADD CONSTRAINT "gateway_status_events_gateway_id_fkey"
      FOREIGN KEY ("gateway_id") REFERENCES "gateways"("id")
      ON DELETE CASCADE ON UPDATE CASCADE;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'gateway_status_events_actor_user_id_fkey') THEN
    ALTER TABLE "gateway_status_events"
      ADD CONSTRAINT "gateway_status_events_actor_user_id_fkey"
      FOREIGN KEY ("actor_user_id") REFERENCES "users"("id")
      ON DELETE SET NULL ON UPDATE CASCADE;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'gateway_status_events_approval_request_id_fkey') THEN
    ALTER TABLE "gateway_status_events"
      ADD CONSTRAINT "gateway_status_events_approval_request_id_fkey"
      FOREIGN KEY ("approval_request_id") REFERENCES "approval_requests"("id")
      ON DELETE SET NULL ON UPDATE CASCADE;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'gateway_health_events_gateway_id_fkey') THEN
    ALTER TABLE "gateway_health_events"
      ADD CONSTRAINT "gateway_health_events_gateway_id_fkey"
      FOREIGN KEY ("gateway_id") REFERENCES "gateways"("id")
      ON DELETE CASCADE ON UPDATE CASCADE;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'gateway_health_events_actor_user_id_fkey') THEN
    ALTER TABLE "gateway_health_events"
      ADD CONSTRAINT "gateway_health_events_actor_user_id_fkey"
      FOREIGN KEY ("actor_user_id") REFERENCES "users"("id")
      ON DELETE SET NULL ON UPDATE CASCADE;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'gateway_health_events_approval_request_id_fkey') THEN
    ALTER TABLE "gateway_health_events"
      ADD CONSTRAINT "gateway_health_events_approval_request_id_fkey"
      FOREIGN KEY ("approval_request_id") REFERENCES "approval_requests"("id")
      ON DELETE SET NULL ON UPDATE CASCADE;
  END IF;
END $$;

CREATE INDEX IF NOT EXISTS "gateway_status_events_gateway_id_created_at_idx"
  ON "gateway_status_events"("gateway_id", "created_at");
CREATE INDEX IF NOT EXISTS "gateway_health_events_gateway_id_created_at_idx"
  ON "gateway_health_events"("gateway_id", "created_at");
CREATE INDEX CONCURRENTLY IF NOT EXISTS "gateways_health_state_idx" ON "gateways"("health_state");
CREATE INDEX CONCURRENTLY IF NOT EXISTS "gateways_status_health_idx" ON "gateways"("status", "health_state");

UPDATE "schema_versions"
SET "version" = 50, "updated_at" = now()
WHERE "id" = 1;
