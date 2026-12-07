-- pgw:no-transaction
-- ============================================================================
-- Round 8 performance migration (2026-12-07):
-- 1. Add monthly partition bounds to pgw_check_journal_entry_balanced() so
--    PostgreSQL prunes 25 of 26 journal_lines partitions on every posting
--    (all lines of an entry are inserted in one transaction and share
--    transaction_timestamp() as created_at).
-- 2. Drop duplicate payment_attempts_route_daily_cov_idx (duplicates
--    payment_attempts_succeeded_settled_at_idx) and subsumed
--    payment_attempts_merchant_id_created_at_idx (subsumed by
--    payment_attempts_merchant_keyset_cov_idx).
-- 3. Increase gin_pending_list_limit on payment_attempts_trgm_search_idx from
--    4MB default to 16MB to amortize pending-list flushes under high write
--    rates while keeping trigram search intact.
-- ============================================================================

SET lock_timeout = '5s';
SET statement_timeout = '15min';

CREATE OR REPLACE FUNCTION pgw_check_journal_entry_balanced() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
  v_net numeric;
  v_line_count integer;
  v_seen text;
  v_entry_text text;
  v_month_start timestamp;
BEGIN
  IF COALESCE(current_setting('pgw.enforce_journal_balance', true), 'on') <> 'on' THEN
    RETURN NEW;
  END IF;

  v_entry_text := NEW.entry_id::text;
  v_seen := COALESCE(current_setting('pgw.balanced_entries', true), '');
  IF v_seen <> '' AND position(',' || v_entry_text || ',' IN ',' || v_seen || ',') > 0 THEN
    RETURN NEW;
  END IF;

  v_month_start := date_trunc('month', NEW.created_at);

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
  WHERE entry_id = NEW.entry_id
    AND created_at >= v_month_start
    AND created_at < v_month_start + interval '1 month';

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

DROP INDEX CONCURRENTLY IF EXISTS public."payment_attempts_route_daily_cov_idx";
DROP INDEX CONCURRENTLY IF EXISTS public."payment_attempts_merchant_id_created_at_idx";

ALTER INDEX public."payment_attempts_trgm_search_idx"
  SET (fastupdate = on, gin_pending_list_limit = 16384);
