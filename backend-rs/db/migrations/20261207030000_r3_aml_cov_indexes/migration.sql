-- pgw:no-transaction
-- Round 3: Include currency & status in AML covering index keys so Index-Only Scans
-- don't range-scan mismatched currencies or statuses.
SET lock_timeout = '5s';

DROP INDEX CONCURRENTLY IF EXISTS public."payment_attempts_aml_merchant_cov_idx";
CREATE INDEX CONCURRENTLY IF NOT EXISTS "payment_attempts_aml_merchant_cov_idx"
  ON public."payment_attempts" ("merchant_id", "currency", "status", "created_at")
  INCLUDE ("application_id", "total_charged_amount", "requested_amount");

DROP INDEX CONCURRENTLY IF EXISTS public."payment_attempts_aml_application_cov_idx";
CREATE INDEX CONCURRENTLY IF NOT EXISTS "payment_attempts_aml_application_cov_idx"
  ON public."payment_attempts" ("application_id", "currency", "status", "created_at")
  INCLUDE ("merchant_id", "total_charged_amount", "requested_amount");
