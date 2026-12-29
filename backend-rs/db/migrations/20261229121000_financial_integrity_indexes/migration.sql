-- pgw:no-transaction
-- Concurrent indexes for financial integrity lookups, wallet GL binding, and structured
-- correction/reversal linkage (stays schema 55).

SET lock_timeout = '5s';

CREATE INDEX CONCURRENTLY IF NOT EXISTS "payment_attempts_wallet_gl_account_id_idx"
  ON "payment_attempts" ("wallet_gl_account_id")
  WHERE "wallet_gl_account_id" IS NOT NULL;

CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS "gl_accounts_global_singleton_key"
  ON "gl_accounts" ("account_type", "currency")
  WHERE "owner_id" IS NULL
    AND "gateway_id" IS NULL
    AND "credential_set_id" IS NULL
    AND "env" IS NULL;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "gl_accounts_active_merchant_currency_idx"
  ON "gl_accounts" ("account_type", "owner_id", "currency")
  WHERE "owner_id" IS NOT NULL AND "lifecycle_status" = 'ACTIVE';

CREATE INDEX CONCURRENTLY IF NOT EXISTS "financial_integrity_audit_runs_plane_completed_idx"
  ON "financial_integrity_audit_runs" ("execution_plane", "completed_at" DESC NULLS LAST, "id" DESC);

CREATE INDEX CONCURRENTLY IF NOT EXISTS "financial_integrity_findings_status_sev_idx"
  ON "financial_integrity_findings" ("execution_plane", "status", "severity", "last_detected_at" DESC, "id" DESC);

CREATE INDEX CONCURRENTLY IF NOT EXISTS "financial_integrity_findings_code_idx"
  ON "financial_integrity_findings" ("execution_plane", "code", "status");

CREATE INDEX CONCURRENTLY IF NOT EXISTS "financial_integrity_findings_merchant_idx"
  ON "financial_integrity_findings" ("merchant_id", "status")
  WHERE "merchant_id" IS NOT NULL;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "financial_integrity_findings_wallet_idx"
  ON "financial_integrity_findings" ("wallet_id", "status")
  WHERE "wallet_id" IS NOT NULL;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "financial_integrity_findings_journal_idx"
  ON "financial_integrity_findings" ("journal_entry_id")
  WHERE "journal_entry_id" IS NOT NULL;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "financial_integrity_findings_source_ref_idx"
  ON "financial_integrity_findings" ("source_entity_type", "source_reference")
  WHERE "source_reference" IS NOT NULL;

CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS "adjustments_reverses_adjustment_id_key"
  ON "adjustments" ("reverses_adjustment_id")
  WHERE "reverses_adjustment_id" IS NOT NULL;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "adjustments_finding_id_idx"
  ON "adjustments" ("finding_id")
  WHERE "finding_id" IS NOT NULL;

CREATE INDEX CONCURRENTLY IF NOT EXISTS "adjustments_original_journal_entry_id_idx"
  ON "adjustments" ("original_journal_entry_id")
  WHERE "original_journal_entry_id" IS NOT NULL;

CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS "adjustments_reclass_unique_open_idx"
  ON "adjustments" ("original_journal_entry_id", "source_gl_account_id", "target_gl_account_id")
  WHERE "type" = 'WALLET_RECLASSIFICATION'
    AND "state" IN ('PENDING_REVIEW', 'APPROVED', 'EXECUTING', 'EXECUTED');
