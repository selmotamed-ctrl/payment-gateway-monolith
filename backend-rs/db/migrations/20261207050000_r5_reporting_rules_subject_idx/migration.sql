-- pgw:no-transaction
-- Round 5: Partial btree index for regulatory_reports attempt lookup when rules match.
SET lock_timeout = '5s';

CREATE INDEX CONCURRENTLY IF NOT EXISTS "regulatory_reports_attempt_subject_idx"
  ON public."regulatory_reports" ("subject_id", "created_at")
  WHERE "subject_type" = 'PAYMENT_ATTEMPT';
