-- pgw:no-transaction
-- ============================================================================
-- Ledger projection sharding and checkout hot-path indexes (2026-12-06).
--
-- `rm_ledger_daily_balances` was keyed by (date, account, currency), so every
-- checkout posting upserted the same row and serialised on its lock. The base
-- table now includes the journal line's shard_id; the summary view restores the
-- original read grain for reports/reconciliation.
--
-- The AML window and merchant-event dedupe lookups now have covering indexes.
-- The merchant_events table is partitioned; PostgreSQL cannot build a
-- CONCURRENTLY index on the partitioned parent, so the current default
-- partition gets the index. The payment_attempts indexes are CONCURRENTLY and
-- the whole file is no-transaction for that reason.
-- ============================================================================

SET lock_timeout = '5s';
SET statement_timeout = '15min';

-- A development build briefly used a `_shards` base table plus a view with the
-- old name. Swap that back before applying the final shape.
DO $$
BEGIN
  IF EXISTS (
      SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
       WHERE n.nspname = 'public' AND c.relname = 'rm_ledger_daily_balances_shards' AND c.relkind = 'r')
     AND EXISTS (
      SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
       WHERE n.nspname = 'public' AND c.relname = 'rm_ledger_daily_balances' AND c.relkind = 'v')
  THEN
    DROP VIEW public.rm_ledger_daily_balances;
    ALTER TABLE public.rm_ledger_daily_balances_shards RENAME TO rm_ledger_daily_balances;
  END IF;
END $$;

ALTER TABLE public.rm_ledger_daily_balances
  ADD COLUMN IF NOT EXISTS shard_id SMALLINT NOT NULL DEFAULT 0;

DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'rm_ledger_daily_balances_pkey') THEN
    ALTER TABLE public.rm_ledger_daily_balances DROP CONSTRAINT rm_ledger_daily_balances_pkey;
  END IF;
  IF EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'rm_ledger_daily_balances_shards_pkey') THEN
    ALTER TABLE public.rm_ledger_daily_balances
      RENAME CONSTRAINT rm_ledger_daily_balances_shards_pkey TO rm_ledger_daily_balances_pkey;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'rm_ledger_daily_balances_pkey') THEN
    ALTER TABLE public.rm_ledger_daily_balances
      ADD CONSTRAINT rm_ledger_daily_balances_pkey
      PRIMARY KEY (balance_date, gl_account_id, currency, shard_id);
  END IF;
  IF EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'rm_ledger_daily_balances_shards_shard_id_range') THEN
    ALTER TABLE public.rm_ledger_daily_balances
      RENAME CONSTRAINT rm_ledger_daily_balances_shards_shard_id_range TO rm_ledger_daily_balances_shard_id_range;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'rm_ledger_daily_balances_shard_id_range') THEN
    ALTER TABLE public.rm_ledger_daily_balances
      ADD CONSTRAINT rm_ledger_daily_balances_shard_id_range
      CHECK (shard_id >= 0 AND shard_id < 256);
  END IF;
END $$;

CREATE OR REPLACE VIEW public.rm_ledger_daily_balances_summary AS
SELECT balance_date,
       gl_account_id,
       currency,
       SUM(debit_total) AS debit_total,
       SUM(credit_total) AS credit_total,
       SUM(net_balance) AS net_balance,
       SUM(line_count)::bigint AS line_count,
       MAX(updated_at) AS updated_at
  FROM public.rm_ledger_daily_balances
 GROUP BY balance_date, gl_account_id, currency;

GRANT SELECT ON public.rm_ledger_daily_balances_summary TO pgw_report_ro;

-- The insert is `WHERE NOT EXISTS (event_type, payload_json->>'id', last day)`.
-- PostgreSQL cannot build a partitioned-parent index CONCURRENTLY. The table currently has only
-- its default partition, so build the index there; a future partition-maintenance path must create
-- the same index on each new partition.
CREATE INDEX CONCURRENTLY IF NOT EXISTS "merchant_events_default_dedupe_idx"
  ON public."merchant_events_default" ("event_type", (("payload_json" ->> 'id')), "created_at");

-- The AML/velocity windows filter merchant/application + created_at and read the status,
-- currency and both amount columns. Covering indexes make them index-only after vacuum.
CREATE INDEX CONCURRENTLY IF NOT EXISTS "payment_attempts_aml_merchant_cov_idx"
  ON public."payment_attempts" ("merchant_id", "status", "created_at")
  INCLUDE ("application_id", "currency", "total_charged_amount", "requested_amount");

CREATE INDEX CONCURRENTLY IF NOT EXISTS "payment_attempts_aml_application_cov_idx"
  ON public."payment_attempts" ("application_id", "created_at")
  INCLUDE ("status", "merchant_id", "currency", "total_charged_amount", "requested_amount");
