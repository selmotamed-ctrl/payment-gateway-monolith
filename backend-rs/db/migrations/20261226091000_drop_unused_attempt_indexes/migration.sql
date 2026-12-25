-- pgw:no-transaction
-- Drop three verified-redundant/unused payment_attempts indexes (F2 / Task 2).
-- Keeps payment_attempts_merchant_rail_idx (serves merchant rail picker).
-- Schema stays 54.
--
-- Rollback DDL:
--   CREATE INDEX CONCURRENTLY idx_payment_attempts_provider_created
--     ON public.payment_attempts USING btree (provider_source, provider_environment, created_at DESC);
--   CREATE INDEX CONCURRENTLY payment_attempts_merchant_id_status_created_at_idx
--     ON public.payment_attempts USING btree (merchant_id, status, created_at);
--   CREATE INDEX CONCURRENTLY payment_attempts_status_next_check_at_idx
--     ON public.payment_attempts USING btree (status, next_check_at);
SET lock_timeout = '5s';

DROP INDEX CONCURRENTLY IF EXISTS "idx_payment_attempts_provider_created";
DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_merchant_id_status_created_at_idx";
DROP INDEX CONCURRENTLY IF EXISTS "payment_attempts_status_next_check_at_idx";

RESET lock_timeout;
