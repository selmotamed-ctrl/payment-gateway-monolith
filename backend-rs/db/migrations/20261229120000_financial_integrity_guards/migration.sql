-- Financial integrity hardening: GL account lifecycle, wallet binding, reclassification
-- linkage, and durable versioned audit run / finding tables (schema 55).
--
-- Non-destructive forward migration:
-- 1. Adds gl_accounts.lifecycle_status ('ACTIVE' | 'ARCHIVED') and archives pre-existing
--    merchant-owned MERCHANT_WALLET GL accounts that have no current row in wallets.
-- 2. Adds UNIQUE (id, gl_account_id) on wallets and NOT VALID wallet-binding CHECK/FK on
--    payment_attempts (existing synthetic rows with both NULL remain allowed).
-- 3. Adds WALLET_RECLASSIFICATION to AdjustmentType and structured correction/reversal
--    linkage columns on adjustments.
-- 4. Adds financial_integrity_audit_runs and financial_integrity_findings tables to store
--    durable, commit-safe reconciliation results and keep full-history scans off request paths.

SET lock_timeout = '5s';

ALTER TYPE "AdjustmentType" ADD VALUE IF NOT EXISTS 'WALLET_RECLASSIFICATION';

ALTER TABLE "gl_accounts"
  ADD COLUMN IF NOT EXISTS "lifecycle_status" TEXT NOT NULL DEFAULT 'ACTIVE';

DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint WHERE conname = 'gl_accounts_lifecycle_status_check'
  ) THEN
    ALTER TABLE "gl_accounts"
      ADD CONSTRAINT "gl_accounts_lifecycle_status_check"
      CHECK ("lifecycle_status" IN ('ACTIVE', 'ARCHIVED')) NOT VALID;
  END IF;
END $$;

ALTER TABLE "gl_accounts" VALIDATE CONSTRAINT "gl_accounts_lifecycle_status_check";

-- Preserve historical orphan MERCHANT_WALLET GL accounts while marking them ARCHIVED so new
-- forward postings cannot accidentally credit them. Historical corrections and reversals use
-- explicit historical-account authorization.
UPDATE "gl_accounts" g
   SET "lifecycle_status" = 'ARCHIVED',
       "updated_at" = now()
 WHERE g."account_type" = 'MERCHANT_WALLET'
   AND g."owner_id" IS NOT NULL
   AND g."lifecycle_status" = 'ACTIVE'
   AND NOT EXISTS (
     SELECT 1 FROM "wallets" w WHERE w."gl_account_id" = g."id"
   );

DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint WHERE conname = 'wallets_id_gl_account_id_key'
  ) THEN
    ALTER TABLE "wallets"
      ADD CONSTRAINT "wallets_id_gl_account_id_key" UNIQUE ("id", "gl_account_id");
  END IF;
END $$;

DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint WHERE conname = 'payment_attempts_wallet_pair_check'
  ) THEN
    ALTER TABLE "payment_attempts"
      ADD CONSTRAINT "payment_attempts_wallet_pair_check"
      CHECK (("wallet_id" IS NULL) = ("wallet_gl_account_id" IS NULL)) NOT VALID;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint WHERE conname = 'payment_attempts_wallet_binding_fkey'
  ) THEN
    ALTER TABLE "payment_attempts"
      ADD CONSTRAINT "payment_attempts_wallet_binding_fkey"
      FOREIGN KEY ("wallet_id", "wallet_gl_account_id")
      REFERENCES "wallets" ("id", "gl_account_id")
      ON UPDATE CASCADE ON DELETE RESTRICT NOT VALID;
  END IF;
END $$;

CREATE TABLE IF NOT EXISTS "financial_integrity_audit_runs" (
  "id" UUID NOT NULL,
  "execution_plane" TEXT NOT NULL,
  "mode" TEXT NOT NULL,
  "scope_json" JSONB NOT NULL DEFAULT '{}'::jsonb,
  "cutoff_at" TIMESTAMPTZ NOT NULL,
  "started_at" TIMESTAMPTZ NOT NULL DEFAULT now(),
  "completed_at" TIMESTAMPTZ,
  "status" TEXT NOT NULL,
  "complete" BOOLEAN NOT NULL DEFAULT false,
  "cursor_state_json" JSONB,
  "payments_checked" BIGINT NOT NULL DEFAULT 0,
  "journals_checked" BIGINT NOT NULL DEFAULT 0,
  "shards_checked" BIGINT NOT NULL DEFAULT 0,
  "findings_count" BIGINT NOT NULL DEFAULT 0,
  "critical_count" BIGINT NOT NULL DEFAULT 0,
  "summary_json" JSONB NOT NULL DEFAULT '{}'::jsonb,
  "error_message" TEXT,
  "triggered_by_user_id" UUID REFERENCES "users" ("id") ON UPDATE CASCADE ON DELETE SET NULL,
  "created_at" TIMESTAMPTZ NOT NULL DEFAULT now(),
  "updated_at" TIMESTAMPTZ NOT NULL DEFAULT now(),
  CONSTRAINT "financial_integrity_audit_runs_pkey" PRIMARY KEY ("id"),
  CONSTRAINT "financial_integrity_audit_runs_plane_check"
    CHECK ("execution_plane" IN ('LIVE', 'SANDBOX')),
  CONSTRAINT "financial_integrity_audit_runs_mode_check"
    CHECK ("mode" IN ('INCREMENTAL', 'FULL', 'SCOPED')),
  CONSTRAINT "financial_integrity_audit_runs_status_check"
    CHECK ("status" IN ('RUNNING', 'COMPLETED', 'FAILED', 'PARTIAL'))
);

CREATE TABLE IF NOT EXISTS "financial_integrity_findings" (
  "id" UUID NOT NULL,
  "finding_key" TEXT NOT NULL,
  "audit_run_id" UUID REFERENCES "financial_integrity_audit_runs" ("id") ON UPDATE CASCADE ON DELETE SET NULL,
  "code" TEXT NOT NULL,
  "severity" TEXT NOT NULL,
  "status" TEXT NOT NULL DEFAULT 'OPEN',
  "execution_plane" TEXT NOT NULL,
  "currency" CHAR(3),
  "merchant_id" UUID,
  "application_id" UUID,
  "wallet_id" UUID,
  "source_entity_type" TEXT NOT NULL,
  "source_entity_id" TEXT,
  "source_reference" TEXT,
  "journal_entry_id" UUID REFERENCES "journal_entries" ("id") ON UPDATE CASCADE ON DELETE RESTRICT,
  "expected_account_id" UUID REFERENCES "gl_accounts" ("id") ON UPDATE CASCADE ON DELETE RESTRICT,
  "actual_account_id" UUID REFERENCES "gl_accounts" ("id") ON UPDATE CASCADE ON DELETE RESTRICT,
  "expected_amount" NUMERIC(18,4),
  "actual_amount" NUMERIC(18,4),
  "difference_amount" NUMERIC(18,4),
  "confidence" TEXT NOT NULL DEFAULT 'HIGH',
  "remediation_category" TEXT NOT NULL,
  "requires_maker_checker" BOOLEAN NOT NULL DEFAULT true,
  "auto_repair_safe" BOOLEAN NOT NULL DEFAULT false,
  "economic_correction_required" BOOLEAN NOT NULL DEFAULT false,
  "evidence_blocked" BOOLEAN NOT NULL DEFAULT false,
  "evidence_json" JSONB NOT NULL DEFAULT '{}'::jsonb,
  "approval_request_id" UUID REFERENCES "approval_requests" ("id") ON UPDATE CASCADE ON DELETE SET NULL,
  "correction_journal_entry_id" UUID REFERENCES "journal_entries" ("id") ON UPDATE CASCADE ON DELETE RESTRICT,
  "first_detected_at" TIMESTAMPTZ NOT NULL DEFAULT now(),
  "last_detected_at" TIMESTAMPTZ NOT NULL DEFAULT now(),
  "resolved_at" TIMESTAMPTZ,
  "created_at" TIMESTAMPTZ NOT NULL DEFAULT now(),
  "updated_at" TIMESTAMPTZ NOT NULL DEFAULT now(),
  CONSTRAINT "financial_integrity_findings_pkey" PRIMARY KEY ("id"),
  CONSTRAINT "financial_integrity_findings_finding_key_key" UNIQUE ("finding_key"),
  CONSTRAINT "financial_integrity_findings_severity_check"
    CHECK ("severity" IN ('P0', 'P1', 'P2', 'INFO')),
  CONSTRAINT "financial_integrity_findings_status_check"
    CHECK ("status" IN ('OPEN', 'CORRECTION_PENDING', 'CORRECTED', 'UNRESOLVED', 'RESOLVED', 'DISMISSED')),
  CONSTRAINT "financial_integrity_findings_plane_check"
    CHECK ("execution_plane" IN ('LIVE', 'SANDBOX')),
  CONSTRAINT "financial_integrity_findings_confidence_check"
    CHECK ("confidence" IN ('HIGH', 'MEDIUM', 'LOW'))
);

ALTER TABLE "adjustments"
  ADD COLUMN IF NOT EXISTS "source_gl_account_id" UUID,
  ADD COLUMN IF NOT EXISTS "original_journal_entry_id" UUID,
  ADD COLUMN IF NOT EXISTS "reverses_adjustment_id" UUID,
  ADD COLUMN IF NOT EXISTS "finding_id" UUID;

DO $$
BEGIN
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint WHERE conname = 'adjustments_source_gl_account_id_fkey'
  ) THEN
    ALTER TABLE "adjustments"
      ADD CONSTRAINT "adjustments_source_gl_account_id_fkey"
      FOREIGN KEY ("source_gl_account_id") REFERENCES "gl_accounts" ("id")
      ON UPDATE CASCADE ON DELETE RESTRICT NOT VALID;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint WHERE conname = 'adjustments_original_journal_entry_id_fkey'
  ) THEN
    ALTER TABLE "adjustments"
      ADD CONSTRAINT "adjustments_original_journal_entry_id_fkey"
      FOREIGN KEY ("original_journal_entry_id") REFERENCES "journal_entries" ("id")
      ON UPDATE CASCADE ON DELETE RESTRICT NOT VALID;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint WHERE conname = 'adjustments_reverses_adjustment_id_fkey'
  ) THEN
    ALTER TABLE "adjustments"
      ADD CONSTRAINT "adjustments_reverses_adjustment_id_fkey"
      FOREIGN KEY ("reverses_adjustment_id") REFERENCES "adjustments" ("id")
      ON UPDATE CASCADE ON DELETE RESTRICT NOT VALID;
  END IF;
  IF NOT EXISTS (
    SELECT 1 FROM pg_constraint WHERE conname = 'adjustments_finding_id_fkey'
  ) THEN
    ALTER TABLE "adjustments"
      ADD CONSTRAINT "adjustments_finding_id_fkey"
      FOREIGN KEY ("finding_id") REFERENCES "financial_integrity_findings" ("id")
      ON UPDATE CASCADE ON DELETE SET NULL NOT VALID;
  END IF;
END $$;

UPDATE "schema_versions" SET "version" = 55 WHERE "id" = 1;
