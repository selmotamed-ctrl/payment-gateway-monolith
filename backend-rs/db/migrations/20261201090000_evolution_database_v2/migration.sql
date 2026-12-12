-- ============================================================================
-- Evolution Phase Database v2 (E-DB-01 .. E-DB-13, E-SEC-01/02/04, E-F01..E-F17)
--
-- Applied after TypeScript backend retirement. Follows online-safe migration
-- conventions (S-DB-10): lock_timeout, statement_timeout, NOT VALID foreign keys
-- on existing tables, expand/contract columns for zero-rewrite upgrades, and
-- `pgw_touch_updated_at()` triggers on new mutable tables.
-- ============================================================================

SET lock_timeout = '5s';
SET statement_timeout = '15min';

-- ----------------------------------------------------------------------------
-- 1. E-DB-05: Service roles (idempotent creation & least-privilege grants)
-- ----------------------------------------------------------------------------
DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'pgw_core_rt') THEN
    CREATE ROLE pgw_core_rt NOLOGIN BYPASSRLS;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'pgw_merchant_rt') THEN
    CREATE ROLE pgw_merchant_rt NOLOGIN NOBYPASSRLS;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'pgw_worker_rt') THEN
    CREATE ROLE pgw_worker_rt NOLOGIN BYPASSRLS;
  END IF;
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'pgw_report_ro') THEN
    CREATE ROLE pgw_report_ro NOLOGIN;
  END IF;
END $$;

GRANT USAGE ON SCHEMA public TO pgw_core_rt, pgw_merchant_rt, pgw_worker_rt, pgw_report_ro;
GRANT pgw_merchant_rt TO pgw_core_rt;
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'pgw_app') THEN
    GRANT pgw_merchant_rt TO pgw_app;
  END IF;
END $$;

-- ----------------------------------------------------------------------------
-- 2. E-DB-10: Currencies reference table
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS "currencies" (
  "code" text PRIMARY KEY,
  "minor_unit" smallint NOT NULL DEFAULT 2,
  "active" boolean NOT NULL DEFAULT true,
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  "updated_at" timestamptz(3) NOT NULL DEFAULT now(),
  CONSTRAINT "currencies_code_iso_check" CHECK ("code" ~ '^[A-Z]{3}$'),
  CONSTRAINT "currencies_minor_unit_check" CHECK ("minor_unit" >= 0 AND "minor_unit" <= 6)
);

INSERT INTO "currencies" ("code", "minor_unit", "active")
VALUES
  ('LYD', 3, true),
  ('USD', 2, true),
  ('EUR', 2, true),
  ('GBP', 2, true),
  ('AED', 2, true),
  ('SAR', 2, true),
  ('EGP', 2, true),
  ('TND', 3, true)
ON CONFLICT ("code") DO NOTHING;

-- Attach FK from payment_attempts(currency) -> currencies(code) safely as NOT VALID.
DO $$
BEGIN
  IF to_regclass('payment_attempts') IS NOT NULL
     AND NOT EXISTS (
       SELECT 1 FROM pg_constraint WHERE conname = 'payment_attempts_currency_fkey'
     ) THEN
    ALTER TABLE "payment_attempts"
      ADD CONSTRAINT "payment_attempts_currency_fkey"
      FOREIGN KEY ("currency") REFERENCES "currencies"("code") NOT VALID;
  END IF;
END $$;

-- ----------------------------------------------------------------------------
-- 3. E-DB-08: Ledger integrity in the database (balanced entries + payload hash)
-- ----------------------------------------------------------------------------
ALTER TABLE "journal_entries"
  ADD COLUMN IF NOT EXISTS "payload_hash" text;

CREATE OR REPLACE FUNCTION pgw_check_journal_entry_balanced() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
  v_net numeric;
  v_line_count integer;
BEGIN
  IF COALESCE(current_setting('pgw.enforce_journal_balance', true), 'on') <> 'on' THEN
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

  RETURN NEW;
END $$;

DO $$
BEGIN
  IF to_regclass('journal_lines') IS NOT NULL THEN
    DROP TRIGGER IF EXISTS "journal_entry_balanced" ON "journal_lines";
    CREATE CONSTRAINT TRIGGER "journal_entry_balanced"
      AFTER INSERT ON "journal_lines"
      DEFERRABLE INITIALLY DEFERRED
      FOR EACH ROW
      EXECUTE FUNCTION pgw_check_journal_entry_balanced();
  END IF;
END $$;

-- ----------------------------------------------------------------------------
-- 4. E-DB-02: Split bulky attempt details from hot payment_attempts row
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS "payment_attempt_details" (
  "attempt_id" uuid PRIMARY KEY REFERENCES "payment_attempts"("id") ON DELETE CASCADE,
  "customer_fields_enc" text,
  "context_ciphertext" text,
  "user_agent" text,
  "client_ip_bidx" bytea,
  "client_ip_enc" text,
  "raw_customer_fields_enc" text,
  "phone_bidx" bytea,
  "phone_enc" text,
  "card_alias_bidx" bytea,
  "card_alias_enc" text,
  "device_fingerprint_bidx" bytea,
  "device_fingerprint_enc" text,
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  "updated_at" timestamptz(3) NOT NULL DEFAULT now()
);

-- ----------------------------------------------------------------------------
-- 5. E-DB-03 & E-SEC-01/02/04: Blind indexes, encrypted PII, token v2 & sessions
-- ----------------------------------------------------------------------------
ALTER TABLE "merchants"
  ADD COLUMN IF NOT EXISTS "contact_email_bidx" bytea,
  ADD COLUMN IF NOT EXISTS "contact_email_enc" text,
  ADD COLUMN IF NOT EXISTS "contact_phone_bidx" bytea,
  ADD COLUMN IF NOT EXISTS "contact_phone_enc" text,
  ADD COLUMN IF NOT EXISTS "support_email_bidx" bytea,
  ADD COLUMN IF NOT EXISTS "support_email_enc" text,
  ADD COLUMN IF NOT EXISTS "support_phone_bidx" bytea,
  ADD COLUMN IF NOT EXISTS "support_phone_enc" text,
  ADD COLUMN IF NOT EXISTS "tax_id_bidx" bytea,
  ADD COLUMN IF NOT EXISTS "tax_id_enc" text,
  ADD COLUMN IF NOT EXISTS "registration_no_bidx" bytea,
  ADD COLUMN IF NOT EXISTS "registration_no_enc" text,
  ADD COLUMN IF NOT EXISTS "payout_bank_details_enc" text;

ALTER TABLE "users"
  ADD COLUMN IF NOT EXISTS "email_bidx" bytea,
  ADD COLUMN IF NOT EXISTS "email_enc" text,
  ADD COLUMN IF NOT EXISTS "phone_bidx" bytea,
  ADD COLUMN IF NOT EXISTS "phone_enc" text,
  ADD COLUMN IF NOT EXISTS "last_activity_at" timestamptz(3);

ALTER TABLE "beneficial_owners"
  ADD COLUMN IF NOT EXISTS "full_name_bidx" bytea,
  ADD COLUMN IF NOT EXISTS "full_name_enc" text,
  ADD COLUMN IF NOT EXISTS "dob_enc" text;

ALTER TABLE "cashout_requests"
  ADD COLUMN IF NOT EXISTS "destination_bank_enc" text;

ALTER TABLE "access_tokens"
  ADD COLUMN IF NOT EXISTS "token_version" smallint NOT NULL DEFAULT 1,
  ADD COLUMN IF NOT EXISTS "public_id" text,
  ADD COLUMN IF NOT EXISTS "secret_hmac" text,
  ADD COLUMN IF NOT EXISTS "rate_limit_rpm" integer,
  ADD COLUMN IF NOT EXISTS "last_used_ip" text;

CREATE TABLE IF NOT EXISTS "refresh_token_families" (
  "id" uuid PRIMARY KEY DEFAULT uuidv7(),
  "user_id" uuid NOT NULL REFERENCES "users"("id") ON DELETE CASCADE,
  "active_token_id" text NOT NULL,
  "retired_token_ids" jsonb NOT NULL DEFAULT '[]'::jsonb,
  "device_hash" text,
  "revoked" boolean NOT NULL DEFAULT false,
  "expires_at" timestamptz(3) NOT NULL,
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  "updated_at" timestamptz(3) NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS "refresh_token_families_user_id_idx"
  ON "refresh_token_families" ("user_id", "revoked");

CREATE TABLE IF NOT EXISTS "session_signing_keys" (
  "kid" text PRIMARY KEY,
  "algorithm" text NOT NULL DEFAULT 'EdDSA',
  "public_jwk" jsonb NOT NULL,
  "active" boolean NOT NULL DEFAULT true,
  "expires_at" timestamptz(3),
  "created_at" timestamptz(3) NOT NULL DEFAULT now()
);

-- ----------------------------------------------------------------------------
-- 6. E-DB-01: Timestamptz expand columns + partitioned journal_lines_v2
-- ----------------------------------------------------------------------------
ALTER TABLE "payment_attempts"
  ADD COLUMN IF NOT EXISTS "created_at_tz" timestamptz(3),
  ADD COLUMN IF NOT EXISTS "updated_at_tz" timestamptz(3),
  ADD COLUMN IF NOT EXISTS "terminal_at_tz" timestamptz(3);

CREATE OR REPLACE FUNCTION pgw_sync_attempt_tz() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
  IF NEW."created_at_tz" IS NULL AND NEW."created_at" IS NOT NULL THEN
    NEW."created_at_tz" := NEW."created_at" AT TIME ZONE 'UTC';
  END IF;
  IF NEW."updated_at" IS NOT NULL THEN
    NEW."updated_at_tz" := NEW."updated_at" AT TIME ZONE 'UTC';
  END IF;
  IF NEW."terminal_at" IS NOT NULL THEN
    NEW."terminal_at_tz" := NEW."terminal_at" AT TIME ZONE 'UTC';
  END IF;
  RETURN NEW;
END $$;

DO $$
BEGIN
  IF to_regclass('payment_attempts') IS NOT NULL THEN
    DROP TRIGGER IF EXISTS "pgw_sync_attempt_tz" ON "payment_attempts";
    CREATE TRIGGER "pgw_sync_attempt_tz"
      BEFORE INSERT OR UPDATE ON "payment_attempts"
      FOR EACH ROW
      EXECUTE FUNCTION pgw_sync_attempt_tz();
  END IF;
END $$;

CREATE TABLE IF NOT EXISTS "journal_lines_v2" (
  "id" uuid NOT NULL DEFAULT uuidv7(),
  "entry_id" uuid NOT NULL REFERENCES "journal_entries"("id"),
  "gl_account_id" uuid NOT NULL REFERENCES "gl_accounts"("id"),
  "direction" "JournalDirection" NOT NULL,
  "amount" numeric(18, 4) NOT NULL,
  "shard_id" smallint NOT NULL DEFAULT 0,
  "shard_seq" bigint NOT NULL,
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  PRIMARY KEY ("id", "created_at"),
  CONSTRAINT "journal_lines_v2_amount_positive" CHECK ("amount" > 0),
  CONSTRAINT "journal_lines_v2_shard_seq_positive" CHECK ("shard_seq" > 0)
) PARTITION BY RANGE ("created_at");

CREATE TABLE IF NOT EXISTS "journal_lines_v2_default"
  PARTITION OF "journal_lines_v2" DEFAULT;

CREATE TABLE IF NOT EXISTS "journal_lines_v2_2026_12"
  PARTITION OF "journal_lines_v2"
  FOR VALUES FROM ('2026-12-01 00:00:00+00') TO ('2027-01-01 00:00:00+00');

CREATE TABLE IF NOT EXISTS "journal_lines_v2_2027_01"
  PARTITION OF "journal_lines_v2"
  FOR VALUES FROM ('2027-01-01 00:00:00+00') TO ('2027-02-01 00:00:00+00');

CREATE OR REPLACE VIEW "journal_lines_all" AS
SELECT
  id,
  entry_id,
  gl_account_id,
  direction,
  amount,
  shard_id,
  shard_seq,
  created_at AT TIME ZONE 'UTC' AS created_at
FROM "journal_lines"
UNION ALL
SELECT
  id,
  entry_id,
  gl_account_id,
  direction,
  amount,
  shard_id,
  shard_seq,
  created_at
FROM "journal_lines_v2";

-- ----------------------------------------------------------------------------
-- 7. E-DB-06: Partitioned queue v2 tables with drop-based retention & autovacuum
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS "outbox_events_v2" (
  "id" bigint GENERATED BY DEFAULT AS IDENTITY,
  "topic" text NOT NULL,
  "aggregate_type" text NOT NULL,
  "aggregate_id" text NOT NULL,
  "merchant_id" uuid,
  "payload_json" jsonb NOT NULL,
  "published_at" timestamptz(3),
  "attempts" integer NOT NULL DEFAULT 0,
  "last_error" text,
  "next_retry_at" timestamptz(3),
  "parked_at" timestamptz(3),
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  PRIMARY KEY ("id", "created_at")
) PARTITION BY RANGE ("created_at");

CREATE TABLE IF NOT EXISTS "outbox_events_v2_default"
  PARTITION OF "outbox_events_v2" DEFAULT
  WITH (autovacuum_vacuum_scale_factor = 0.01, fillfactor = 80);

CREATE TABLE IF NOT EXISTS "audit_outbox_v2" (
  "id" uuid NOT NULL DEFAULT uuidv7(),
  "seq" bigint GENERATED BY DEFAULT AS IDENTITY,
  "actor_id" uuid NOT NULL,
  "actor_email" text,
  "role" text NOT NULL,
  "action" text NOT NULL,
  "entity_type" text NOT NULL,
  "entity_id" text NOT NULL,
  "merchant_id" uuid,
  "approval_request_id" uuid,
  "request_id" text,
  "client_ip" text,
  "user_agent" text,
  "before_json" jsonb NOT NULL,
  "after_json" jsonb NOT NULL,
  "shipped_at" timestamptz(3),
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  PRIMARY KEY ("id", "created_at")
) PARTITION BY RANGE ("created_at");

CREATE TABLE IF NOT EXISTS "audit_outbox_v2_default"
  PARTITION OF "audit_outbox_v2" DEFAULT
  WITH (autovacuum_vacuum_scale_factor = 0.01, fillfactor = 80);

CREATE TABLE IF NOT EXISTS "background_jobs_v2" (
  "id" bigint GENERATED BY DEFAULT AS IDENTITY,
  "job_type" text NOT NULL,
  "payload_json" jsonb NOT NULL,
  "state" text NOT NULL DEFAULT 'PENDING',
  "attempts" integer NOT NULL DEFAULT 0,
  "available_at" timestamptz(3) NOT NULL DEFAULT now(),
  "completed_at" timestamptz(3),
  "last_error" text,
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  "updated_at" timestamptz(3) NOT NULL DEFAULT now(),
  PRIMARY KEY ("id", "created_at")
) PARTITION BY RANGE ("created_at");

CREATE TABLE IF NOT EXISTS "background_jobs_v2_default"
  PARTITION OF "background_jobs_v2" DEFAULT
  WITH (autovacuum_vacuum_scale_factor = 0.01, fillfactor = 80);

CREATE TABLE IF NOT EXISTS "notifications_v2" (
  "id" bigint GENERATED BY DEFAULT AS IDENTITY,
  "channel" text NOT NULL,
  "merchant_id" uuid,
  "recipient" text NOT NULL,
  "template_code" text NOT NULL,
  "payload_json" jsonb NOT NULL,
  "status" text NOT NULL DEFAULT 'QUEUED',
  "attempts" integer NOT NULL DEFAULT 0,
  "sent_at" timestamptz(3),
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  PRIMARY KEY ("id", "created_at")
) PARTITION BY RANGE ("created_at");

CREATE TABLE IF NOT EXISTS "notifications_v2_default"
  PARTITION OF "notifications_v2" DEFAULT
  WITH (autovacuum_vacuum_scale_factor = 0.01, fillfactor = 80);

CREATE TABLE IF NOT EXISTS "merchant_webhook_deliveries_v2" (
  "id" bigint GENERATED BY DEFAULT AS IDENTITY,
  "endpoint_id" uuid NOT NULL,
  "merchant_id" uuid NOT NULL,
  "event_type" text NOT NULL,
  "payload_json" jsonb NOT NULL,
  "status" text NOT NULL DEFAULT 'PENDING',
  "attempts" integer NOT NULL DEFAULT 0,
  "delivered_at" timestamptz(3),
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  PRIMARY KEY ("id", "created_at")
) PARTITION BY RANGE ("created_at");

CREATE TABLE IF NOT EXISTS "merchant_webhook_deliveries_v2_default"
  PARTITION OF "merchant_webhook_deliveries_v2" DEFAULT
  WITH (autovacuum_vacuum_scale_factor = 0.01, fillfactor = 80);

CREATE TABLE IF NOT EXISTS "inbound_events_v2" (
  "id" bigint GENERATED BY DEFAULT AS IDENTITY,
  "gateway_code" text NOT NULL,
  "dedupe_key" text NOT NULL,
  "headers_json" jsonb NOT NULL DEFAULT '{}'::jsonb,
  "raw_body" bytea NOT NULL,
  "signature_verified" boolean NOT NULL DEFAULT false,
  "status" text NOT NULL DEFAULT 'RECEIVED',
  "processed_at" timestamptz(3),
  "last_error" text,
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  PRIMARY KEY ("id", "created_at"),
  CONSTRAINT "inbound_events_v2_dedupe_uidx" UNIQUE ("gateway_code", "dedupe_key", "created_at")
) PARTITION BY RANGE ("created_at");

CREATE TABLE IF NOT EXISTS "inbound_events_v2_default"
  PARTITION OF "inbound_events_v2" DEFAULT
  WITH (autovacuum_vacuum_scale_factor = 0.01, fillfactor = 80);

-- ----------------------------------------------------------------------------
-- 8. E-DB-07 & E-DB-13: Archives and ledger daily balances read model
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS "payment_attempts_archive" (
  "id" uuid NOT NULL,
  "merchant_id" uuid NOT NULL,
  "application_id" uuid,
  "link_id" uuid,
  "gateway_id" uuid,
  "status" text NOT NULL,
  "currency" text NOT NULL,
  "requested_amount" numeric(18, 4) NOT NULL,
  "total_charged_amount" numeric(18, 4) NOT NULL,
  "created_at" timestamptz(3) NOT NULL,
  "terminal_at" timestamptz(3) NOT NULL,
  "archived_at" timestamptz(3) NOT NULL DEFAULT now(),
  PRIMARY KEY ("id", "terminal_at")
) PARTITION BY RANGE ("terminal_at");

CREATE TABLE IF NOT EXISTS "payment_attempts_archive_default"
  PARTITION OF "payment_attempts_archive" DEFAULT;

CREATE OR REPLACE FUNCTION pgw_archive_attempts(p_before timestamptz, p_limit integer DEFAULT 1000)
RETURNS integer
LANGUAGE plpgsql
SECURITY DEFINER AS $$
DECLARE
  v_moved integer := 0;
BEGIN
  WITH candidates AS (
    SELECT id
    FROM "payment_attempts"
    WHERE status::text IN ('SUCCEEDED', 'FAILED', 'CANCELLED', 'EXPIRED', 'BLOCKED')
      AND COALESCE(terminal_at AT TIME ZONE 'UTC', updated_at AT TIME ZONE 'UTC') < p_before
    ORDER BY id
    LIMIT GREATEST(1, LEAST(p_limit, 10000))
    FOR UPDATE SKIP LOCKED
  ),
  moved AS (
    INSERT INTO "payment_attempts_archive" (
      id, merchant_id, application_id, link_id, gateway_id, status,
      currency, requested_amount, total_charged_amount, created_at, terminal_at
    )
    SELECT
      pa.id,
      pa.merchant_id,
      pa.application_id,
      pa.link_id,
      pa.gateway_id,
      pa.status::text,
      pa.currency,
      pa.requested_amount,
      pa.total_charged_amount,
      pa.created_at AT TIME ZONE 'UTC',
      COALESCE(pa.terminal_at AT TIME ZONE 'UTC', pa.updated_at AT TIME ZONE 'UTC')
    FROM "payment_attempts" pa
    JOIN candidates c ON c.id = pa.id
    ON CONFLICT DO NOTHING
    RETURNING id
  )
  SELECT COUNT(*) INTO v_moved FROM moved;

  RETURN v_moved;
END $$;

CREATE TABLE IF NOT EXISTS "ledger_archive_manifests" (
  "id" uuid PRIMARY KEY DEFAULT uuidv7(),
  "gl_account_id" uuid NOT NULL REFERENCES "gl_accounts"("id"),
  "shard_id" smallint NOT NULL,
  "archived_through_seq" bigint NOT NULL,
  "line_count" bigint NOT NULL,
  "debit_sum" numeric(18, 4) NOT NULL,
  "credit_sum" numeric(18, 4) NOT NULL,
  "manifest_hash" text NOT NULL,
  "object_key" text NOT NULL,
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  CONSTRAINT "ledger_archive_manifests_uniq" UNIQUE ("gl_account_id", "shard_id", "archived_through_seq")
);

CREATE TABLE IF NOT EXISTS "rm_ledger_daily_balances" (
  "balance_date" date NOT NULL,
  "gl_account_id" uuid NOT NULL REFERENCES "gl_accounts"("id") ON DELETE CASCADE,
  "currency" text NOT NULL,
  "debit_total" numeric(18, 4) NOT NULL DEFAULT 0,
  "credit_total" numeric(18, 4) NOT NULL DEFAULT 0,
  "net_balance" numeric(18, 4) NOT NULL DEFAULT 0,
  "line_count" bigint NOT NULL DEFAULT 0,
  "updated_at" timestamptz(3) NOT NULL DEFAULT now(),
  PRIMARY KEY ("balance_date", "gl_account_id", "currency")
);

-- ----------------------------------------------------------------------------
-- 9. E-F01 .. E-F17: Dynamic configuration, workers, feature flags, policies,
--    regionalisation, approvals v2, merchant events, FTS & idempotency
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS "config_definitions" (
  "key" text PRIMARY KEY,
  "schema_json" jsonb NOT NULL,
  "scopes" text[] NOT NULL,
  "default_json" jsonb NOT NULL,
  "sensitivity" text NOT NULL,
  "requires_approval" text,
  "reload_mode" text NOT NULL DEFAULT 'live',
  "owner_team" text NOT NULL DEFAULT 'platform',
  "labels_json" jsonb NOT NULL DEFAULT '{}'::jsonb,
  "definition_version" integer NOT NULL DEFAULT 1,
  "updated_at" timestamptz(3) NOT NULL DEFAULT now()
);

ALTER TABLE "platform_settings"
  ADD COLUMN IF NOT EXISTS "scope_type" text NOT NULL DEFAULT 'PLATFORM',
  ADD COLUMN IF NOT EXISTS "scope_id" text NOT NULL DEFAULT '',
  ADD COLUMN IF NOT EXISTS "effective_to" timestamptz(3);

CREATE TABLE IF NOT EXISTS "worker_controls" (
  "name" text PRIMARY KEY,
  "enabled" boolean NOT NULL DEFAULT true,
  "interval_ms" integer NOT NULL,
  "batch_size" integer NOT NULL DEFAULT 100,
  "concurrency" integer NOT NULL DEFAULT 1,
  "dry_run" boolean NOT NULL DEFAULT false,
  "paused_until" timestamptz(3),
  "version" integer NOT NULL DEFAULT 1,
  "updated_by" uuid,
  "approval_request_id" uuid,
  "updated_at" timestamptz(3) NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS "feature_flags" (
  "key" text PRIMARY KEY,
  "description" text NOT NULL,
  "enabled" boolean NOT NULL DEFAULT false,
  "rules_json" jsonb NOT NULL DEFAULT '{}'::jsonb,
  "version" integer NOT NULL DEFAULT 1,
  "updated_by" uuid,
  "updated_at" timestamptz(3) NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS "retry_policies" (
  "name" text PRIMARY KEY,
  "delays_ms" integer[] NOT NULL,
  "jitter_pct" smallint NOT NULL DEFAULT 10,
  "max_attempts" integer NOT NULL,
  "version" integer NOT NULL DEFAULT 1,
  "updated_at" timestamptz(3) NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS "sla_policies" (
  "domain" text NOT NULL,
  "severity_or_priority" text NOT NULL,
  "hours" integer NOT NULL,
  "business_hours" boolean NOT NULL DEFAULT true,
  "updated_at" timestamptz(3) NOT NULL DEFAULT now(),
  PRIMARY KEY ("domain", "severity_or_priority")
);

CREATE TABLE IF NOT EXISTS "case_types" (
  "code" text PRIMARY KEY,
  "default_priority" text NOT NULL,
  "sla_policy" text NOT NULL,
  "labels_json" jsonb NOT NULL DEFAULT '{}'::jsonb,
  "context_presenter" text NOT NULL,
  "updated_at" timestamptz(3) NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS "aml_policies" (
  "rule_code" text NOT NULL,
  "version" integer NOT NULL DEFAULT 1,
  "active" boolean NOT NULL DEFAULT true,
  "config_json" jsonb NOT NULL,
  "updated_by" uuid,
  "updated_at" timestamptz(3) NOT NULL DEFAULT now(),
  PRIMARY KEY ("rule_code", "version")
);

CREATE TABLE IF NOT EXISTS "jurisdictions" (
  "code" text PRIMARY KEY,
  "name_json" jsonb NOT NULL,
  "timezone" text NOT NULL,
  "business_weekdays" smallint[] NOT NULL,
  "base_currency" text NOT NULL REFERENCES "currencies"("code"),
  "regulator_code" text NOT NULL,
  "active" boolean NOT NULL DEFAULT true,
  "updated_at" timestamptz(3) NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS "business_calendar" (
  "jurisdiction" text NOT NULL REFERENCES "jurisdictions"("code") ON DELETE CASCADE,
  "calendar_date" date NOT NULL,
  "kind" text NOT NULL,
  "label_json" jsonb NOT NULL DEFAULT '{}'::jsonb,
  PRIMARY KEY ("jurisdiction", "calendar_date"),
  CONSTRAINT "business_calendar_kind_check" CHECK ("kind" IN ('HOLIDAY', 'HALF_DAY', 'WORKDAY_OVERRIDE'))
);

CREATE TABLE IF NOT EXISTS "regulator_profiles" (
  "code" text PRIMARY KEY,
  "name_json" jsonb NOT NULL,
  "status" text NOT NULL DEFAULT 'PROVISIONAL',
  "report_types_json" jsonb NOT NULL DEFAULT '[]'::jsonb,
  "updated_at" timestamptz(3) NOT NULL DEFAULT now()
);

INSERT INTO "regulator_profiles" ("code", "name_json", "status", "report_types_json")
VALUES (
  'CBL',
  '{"en":"Central Bank of Libya","ar":"مصرف ليبيا المركزي"}'::jsonb,
  'PROVISIONAL',
  '["PSP-M","AML-Q","AML-A","LTR","STR","INC"]'::jsonb
)
ON CONFLICT ("code") DO NOTHING;

INSERT INTO "jurisdictions" ("code", "name_json", "timezone", "business_weekdays", "base_currency", "regulator_code", "active")
VALUES (
  'LY',
  '{"en":"Libya","ar":"ليبيا"}'::jsonb,
  'Africa/Tripoli',
  ARRAY[0, 1, 2, 3, 4]::smallint[],
  'LYD',
  'CBL',
  true
)
ON CONFLICT ("code") DO NOTHING;

CREATE TABLE IF NOT EXISTS "approval_policies" (
  "subject_type" text PRIMARY KEY,
  "required_approvals" integer NOT NULL DEFAULT 1,
  "checker_roles" text[] NOT NULL,
  "maker_roles" text[] NOT NULL DEFAULT ARRAY[]::text[],
  "expiry_hours" integer NOT NULL DEFAULT 72,
  "allow_emergency" boolean NOT NULL DEFAULT false,
  "ratification_hours" integer NOT NULL DEFAULT 24,
  "version" integer NOT NULL DEFAULT 1,
  "updated_at" timestamptz(3) NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS "merchant_events" (
  "id" bigint GENERATED BY DEFAULT AS IDENTITY,
  "merchant_id" uuid NOT NULL,
  "application_id" uuid,
  "event_type" text NOT NULL,
  "schema_version" text NOT NULL DEFAULT '1.0',
  "payload_json" jsonb NOT NULL,
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  PRIMARY KEY ("id", "created_at")
) PARTITION BY RANGE ("created_at");

CREATE TABLE IF NOT EXISTS "merchant_events_default"
  PARTITION OF "merchant_events" DEFAULT;

CREATE INDEX IF NOT EXISTS "merchant_events_merchant_id_idx"
  ON "merchant_events" ("merchant_id", "id");

CREATE TABLE IF NOT EXISTS "webhook_delivery_attempts" (
  "id" uuid PRIMARY KEY DEFAULT uuidv7(),
  "delivery_id" uuid NOT NULL,
  "attempt_no" integer NOT NULL,
  "started_at" timestamptz(3) NOT NULL DEFAULT now(),
  "duration_ms" integer NOT NULL DEFAULT 0,
  "status_code" integer,
  "error_class" text,
  "response_snippet_enc" text
);

CREATE INDEX IF NOT EXISTS "webhook_delivery_attempts_delivery_idx"
  ON "webhook_delivery_attempts" ("delivery_id", "attempt_no");

CREATE TABLE IF NOT EXISTS "idempotency_records" (
  "scope_key" text NOT NULL,
  "idempotency_key" text NOT NULL,
  "request_hash" text NOT NULL,
  "response_status" integer NOT NULL,
  "response_body_json" jsonb NOT NULL,
  "expires_at" timestamptz(3) NOT NULL,
  "created_at" timestamptz(3) NOT NULL DEFAULT now(),
  PRIMARY KEY ("scope_key", "idempotency_key")
);

CREATE INDEX IF NOT EXISTS "idempotency_records_expires_idx"
  ON "idempotency_records" ("expires_at");

-- E-F15: Arabic normalization helper + generated search_vector support
CREATE OR REPLACE FUNCTION pgw_normalize_arabic(input text) RETURNS text
LANGUAGE sql
IMMUTABLE
STRICT AS $$
  SELECT trim(regexp_replace(
    translate(
      lower(input),
      'أإآىةًٌٍَُِّْ',
      'ااايه'
    ),
    '\s+',
    ' ',
    'g'
  ));
$$;

-- ----------------------------------------------------------------------------
-- 10. E-DB-04: Enable Row Level Security + tenant isolation policies
-- ----------------------------------------------------------------------------
DO $$
DECLARE
  tbl text;
  tbl_reg regclass;
BEGIN
  FOREACH tbl IN ARRAY ARRAY[
    'payment_attempts',
    'applications',
    'wallets',
    'access_tokens',
    'merchant_webhook_endpoints',
    'merchant_webhook_deliveries',
    'cashout_requests',
    'merchant_events',
    'merchant_report_specs',
    'merchant_report_chrome_specs',
    'rm_merchant_daily_stats'
  ]
  LOOP
    tbl_reg := to_regclass(tbl);
    IF tbl_reg IS NULL THEN
      CONTINUE;
    END IF;
    EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', tbl_reg);
    EXECUTE format('DROP POLICY IF EXISTS pgw_tenant_isolation ON %s', tbl_reg);
    EXECUTE format(
      'CREATE POLICY pgw_tenant_isolation ON %s TO pgw_merchant_rt USING ("merchant_id" IS NOT NULL AND "merchant_id" = NULLIF(current_setting(''app.tenant_id'', true), '''')::uuid) WITH CHECK ("merchant_id" IS NOT NULL AND "merchant_id" = NULLIF(current_setting(''app.tenant_id'', true), '''')::uuid)',
      tbl_reg
    );
  END LOOP;

  IF to_regclass('notifications') IS NOT NULL THEN
    ALTER TABLE "notifications" ENABLE ROW LEVEL SECURITY;
    DROP POLICY IF EXISTS pgw_tenant_isolation ON "notifications";
    CREATE POLICY pgw_tenant_isolation ON "notifications" TO pgw_merchant_rt
      USING (
        "recipient_merchant_id" IS NOT NULL
        AND "recipient_merchant_id" = NULLIF(current_setting('app.tenant_id', true), '')::uuid
      )
      WITH CHECK (
        "recipient_merchant_id" IS NOT NULL
        AND "recipient_merchant_id" = NULLIF(current_setting('app.tenant_id', true), '')::uuid
      );
  END IF;

  IF to_regclass('payment_links') IS NOT NULL THEN
    ALTER TABLE "payment_links" ENABLE ROW LEVEL SECURITY;
    DROP POLICY IF EXISTS pgw_tenant_isolation ON "payment_links";
    CREATE POLICY pgw_tenant_isolation ON "payment_links" TO pgw_merchant_rt
      USING (EXISTS (
        SELECT 1 FROM "applications" a
        WHERE a."id" = "payment_links"."application_id"
          AND a."merchant_id" = NULLIF(current_setting('app.tenant_id', true), '')::uuid
      ))
      WITH CHECK (EXISTS (
        SELECT 1 FROM "applications" a
        WHERE a."id" = "payment_links"."application_id"
          AND a."merchant_id" = NULLIF(current_setting('app.tenant_id', true), '')::uuid
      ));
  END IF;

  IF to_regclass('disputes') IS NOT NULL THEN
    ALTER TABLE "disputes" ENABLE ROW LEVEL SECURITY;
    DROP POLICY IF EXISTS pgw_tenant_isolation ON "disputes";
    CREATE POLICY pgw_tenant_isolation ON "disputes" TO pgw_merchant_rt
      USING (EXISTS (
        SELECT 1 FROM "payment_attempts" pa
        WHERE pa."id" = "disputes"."attempt_id"
          AND pa."merchant_id" = NULLIF(current_setting('app.tenant_id', true), '')::uuid
      ))
      WITH CHECK (EXISTS (
        SELECT 1 FROM "payment_attempts" pa
        WHERE pa."id" = "disputes"."attempt_id"
          AND pa."merchant_id" = NULLIF(current_setting('app.tenant_id', true), '')::uuid
      ));
  END IF;

  IF to_regclass('adjustments') IS NOT NULL THEN
    ALTER TABLE "adjustments" ENABLE ROW LEVEL SECURITY;
    DROP POLICY IF EXISTS pgw_tenant_isolation ON "adjustments";
    CREATE POLICY pgw_tenant_isolation ON "adjustments" TO pgw_merchant_rt
      USING (EXISTS (
        SELECT 1 FROM "gl_accounts" g
        WHERE g."id" = "adjustments"."target_gl_account_id"
          AND g."owner_id" = NULLIF(current_setting('app.tenant_id', true), '')
      ))
      WITH CHECK (EXISTS (
        SELECT 1 FROM "gl_accounts" g
        WHERE g."id" = "adjustments"."target_gl_account_id"
          AND g."owner_id" = NULLIF(current_setting('app.tenant_id', true), '')
      ));
  END IF;
END $$;

GRANT SELECT, INSERT, UPDATE ON ALL TABLES IN SCHEMA public TO pgw_core_rt, pgw_merchant_rt, pgw_worker_rt;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO pgw_core_rt, pgw_merchant_rt, pgw_worker_rt;
GRANT DELETE ON
  "outbox_events", "outbox_events_v2",
  "audit_outbox", "audit_outbox_v2",
  "background_jobs", "background_jobs_v2",
  "idempotency_records"
  TO pgw_worker_rt;
GRANT SELECT ON "currencies", "rm_ledger_daily_balances", "journal_lines_all" TO pgw_report_ro;

-- Attach pgw_touch_updated_at triggers to new mutable tables carrying updated_at
DO $$
DECLARE
  tbl text;
  tbl_reg regclass;
BEGIN
  FOREACH tbl IN ARRAY ARRAY[
    'currencies',
    'payment_attempt_details',
    'refresh_token_families',
    'background_jobs_v2',
    'rm_ledger_daily_balances',
    'config_definitions',
    'worker_controls',
    'feature_flags',
    'retry_policies',
    'sla_policies',
    'case_types',
    'aml_policies',
    'jurisdictions',
    'regulator_profiles',
    'approval_policies'
  ]
  LOOP
    tbl_reg := to_regclass(tbl);
    IF tbl_reg IS NOT NULL THEN
      EXECUTE format('DROP TRIGGER IF EXISTS pgw_touch_updated_at ON %s', tbl_reg);
      EXECUTE format(
        'CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON %s FOR EACH ROW EXECUTE FUNCTION pgw_touch_updated_at()',
        tbl_reg
      );
    END IF;
  END LOOP;
END $$;

UPDATE "schema_versions" SET "version" = 48;
