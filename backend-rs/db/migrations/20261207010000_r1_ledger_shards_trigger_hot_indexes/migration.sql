-- pgw:no-transaction
-- ============================================================================
-- Round 1 performance migration (2026-12-07):
-- 1. Widen MERCHANT_WALLET GL accounts from shard_count=1 to 16 so concurrent
--    credits spread across 16 shards (debits remain pinned to shard 0 in Rust).
-- 2. Deduplicate pgw_check_journal_entry_balanced() per entry_id within a
--    transaction using a transaction-local GUC, eliminating N-1 redundant
--    aggregations on N-line entries while preserving 23514 enforcement.
-- 3. Add covering index for route daily-cap volume query and set fillfactor=80
--    on payment_attempts for HOT updates.
-- ============================================================================

SET lock_timeout = '5s';
SET statement_timeout = '15min';

UPDATE public."gl_accounts"
   SET "shard_count" = 16
 WHERE "account_type"::text = 'MERCHANT_WALLET'
   AND "shard_count" = 1;

CREATE OR REPLACE FUNCTION pgw_check_journal_entry_balanced() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
  v_net numeric;
  v_line_count integer;
  v_seen text;
  v_entry_text text;
BEGIN
  IF COALESCE(current_setting('pgw.enforce_journal_balance', true), 'on') <> 'on' THEN
    RETURN NEW;
  END IF;

  v_entry_text := NEW.entry_id::text;
  v_seen := COALESCE(current_setting('pgw.balanced_entries', true), '');
  IF v_seen <> '' AND position(',' || v_entry_text || ',' IN ',' || v_seen || ',') > 0 THEN
    RETURN NEW;
  END IF;

  SELECT
    COUNT(*),
    COALESCE(SUM(
      CASE
        WHEN direction::text = 'DEBIT' THEN amount
        ELSE -amount
      END
    ), 0)
  INTO v_line_count, v_net
  FROM "journal_lines"
  WHERE entry_id = NEW.entry_id;

  IF v_line_count < 2 OR v_net <> 0 THEN
    RAISE EXCEPTION 'JOURNAL_ENTRY_UNBALANCED: entry_id=% lines=% net=%',
      NEW.entry_id, v_line_count, v_net
      USING ERRCODE = '23514';
  END IF;

  IF length(v_seen) < 2048 THEN
    PERFORM set_config(
      'pgw.balanced_entries',
      CASE WHEN v_seen = '' THEN v_entry_text ELSE v_seen || ',' || v_entry_text END,
      true
    );
  END IF;

  RETURN NEW;
END $$;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "payment_attempts_route_daily_cov_idx"
  ON public."payment_attempts" ("status", "route_id", "created_at")
  INCLUDE ("total_charged_amount");

ALTER TABLE public."payment_attempts"
  SET (fillfactor = 80, autovacuum_vacuum_scale_factor = 0.01);
