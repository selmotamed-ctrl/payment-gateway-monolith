-- pgw:no-transaction
-- Round 2: Replace payment_attempts_route_daily_cov_idx with a partial expression
-- covering index matching COALESCE(terminal_at, created_at) for pure Index-Only Scans
-- on visible_rails::load_daily_processed.
SET lock_timeout = '5s';

DROP INDEX CONCURRENTLY IF EXISTS public."payment_attempts_route_daily_cov_idx";

CREATE INDEX CONCURRENTLY IF NOT EXISTS "payment_attempts_route_daily_cov_idx"
  ON public."payment_attempts" ((COALESCE("terminal_at", "created_at")), "route_id")
  INCLUDE ("total_charged_amount")
  WHERE "status" = 'SUCCEEDED' AND "route_id" IS NOT NULL;
