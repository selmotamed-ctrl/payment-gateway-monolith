-- ============================================================================
-- System Finalization: runtime reliability
--   * payment_attempt_details carries the attempt's public outputs and rail
--     metadata next to client_action (one consistent snapshot per write).
--   * inbound_events_v2 gains a durable claim lease so a crashed worker's
--     PROCESSING rows are reclaimed after the lease expires.
-- Online-safe: nullable columns without defaults only (catalog-only change,
-- no table rewrite on the partitioned parent or its partitions).
-- ============================================================================

SET lock_timeout = '5s';
SET statement_timeout = '15min';

-- Runtime role attributes converge here for databases where the bootstrap ran before the
-- evolution migration: `pgw_worker_rt` is BYPASSRLS (workers operate across tenants) and
-- `pgw_core_rt` is BYPASSRLS only for staff-scoped code paths. The app login is deliberately a
-- member of `pgw_merchant_rt` only; there is no protected `SET ROLE` path for the other three,
-- so they are never granted to it.
-- Only roles whose attributes actually differ are altered: changing BYPASSRLS needs a
-- superuser, and the least-privilege migration owner must be able to apply this file on a
-- cluster whose bootstrap (run as superuser) already converged the attributes. Real drift still
-- fails loudly.
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'pgw_core_rt' AND (rolcanlogin OR NOT rolbypassrls)) THEN
    ALTER ROLE pgw_core_rt NOLOGIN BYPASSRLS;
  END IF;
  IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'pgw_merchant_rt' AND (rolcanlogin OR rolbypassrls)) THEN
    ALTER ROLE pgw_merchant_rt NOLOGIN NOBYPASSRLS;
  END IF;
  IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'pgw_worker_rt' AND (rolcanlogin OR NOT rolbypassrls)) THEN
    ALTER ROLE pgw_worker_rt NOLOGIN BYPASSRLS;
  END IF;
  IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'pgw_report_ro' AND (rolcanlogin OR rolbypassrls)) THEN
    ALTER ROLE pgw_report_ro NOLOGIN NOBYPASSRLS;
  END IF;
END $$;

ALTER TABLE "payment_attempt_details"
  ADD COLUMN IF NOT EXISTS "public_outputs" jsonb,
  ADD COLUMN IF NOT EXISTS "rail_metadata" jsonb;

ALTER TABLE "inbound_events_v2"
  ADD COLUMN IF NOT EXISTS "claimed_at" timestamptz(3),
  ADD COLUMN IF NOT EXISTS "claimed_by" text;
