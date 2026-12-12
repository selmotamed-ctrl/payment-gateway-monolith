-- ============================================================================
-- S-DB-06 (retention BRIN indexes) and S-DB-09 (`updated_at` in the database).
--
-- Every object in this migration is SQL-only: no Prisma model, column or enum
-- changes, so `schema_versions` is NOT bumped (the same rule as
-- 20261129160000_retention_role_and_purge). The migration is N-1 compatible:
-- the TypeScript core and the previous Rust release keep working unchanged.
--
-- S-DB-06
--   Retention deletes scan `notifications` and `inbound_events` by time with no
--   usable index. Both get a BRIN index, which costs a few pages and keeps the
--   sequential-scan-friendly layout of a queue table.
--
--   The design names `background_jobs(finished_at)`; that column does not exist
--   in the schema (the job worker writes `completed_at`, and nothing purges
--   finished jobs), so no index is added there. Add the purge first, then the
--   index, in a later migration.
--
--   `attempt_step_logs(created_at)` from S-DB-06 is deliberately out of scope
--   here (it already has the `(attempt_id, created_at)` btree used by the
--   retention predicate).
--
-- S-DB-09
--   Prisma writes `updatedAt` from the application for 91 models; 88 are
--   mutable tables and get a shared `pgw_touch_updated_at()` trigger plus a
--   database DEFAULT so a forgotten or raw UPDATE cannot leave the row stale.
--   The three append-only histories (`journal_entries`, `journal_lines`,
--   `audit_log`) are skipped: their guards reject UPDATE and no update may
--   ever touch them. `journal_lines` is also a partitioned parent.
--
--   The trigger is type-aware. Most `updated_at` columns are
--   `timestamp(3) without time zone`, and the session time zone is not
--   guaranteed through PgBouncer, so a naive column is filled with the UTC
--   wall clock while a `timestamptz` column keeps the instant. The value is
--   `statement_timestamp()`, not `now()`: a long worker transaction must not
--   stamp every statement with the transaction start time (Prisma computes
--   `@updatedAt` at the statement, not at BEGIN), and one statement stamps all
--   its rows with the same instant, like `updateMany` does.
--
--   The DEFAULT follows the same rule (`now()` for timestamptz,
--   `now() AT TIME ZONE 'UTC'` for timestamp) and is added only to a column
--   that has no default yet, so a Prisma `@default(now())` expression is left
--   untouched.
--
-- Online notes
--   A migration runs inside one transaction (Prisma Migrate requires it), so
--   the BRIN builds cannot use CONCURRENTLY. They are cheap compared with a
--   btree but still take a SHARE lock while they scan. On a populated database
--   pre-build them online first, on both the core and the sandbox databases:
--
--     CREATE INDEX CONCURRENTLY IF NOT EXISTS notifications_created_at_brin_idx
--       ON notifications USING brin (created_at);
--     CREATE INDEX CONCURRENTLY IF NOT EXISTS inbound_events_received_at_brin_idx
--       ON inbound_events USING brin (received_at);
--
--   `IF NOT EXISTS` then makes this migration skip them. After a concurrent
--   build, check `pg_index.indisvalid`; a failed build leaves an INVALID index
--   under the same name that `IF NOT EXISTS` would keep, so drop it and retry
--   before deploying. `lock_timeout` makes the migration fail fast instead of
--   queueing every writer behind its locks; re-run it once the blocking
--   transaction is gone.
--
-- Everything is idempotent: CREATE OR REPLACE FUNCTION, DROP TRIGGER IF EXISTS,
-- CREATE INDEX IF NOT EXISTS and SET DEFAULT. `to_regclass` and the catalog
-- checks make the block a no-op for a table that an older or partial schema
-- does not have, so the migration never aborts halfway through.
--
-- This migration does not touch `pgw_journal_entries_append_only`,
-- `pgw_journal_lines_append_only` or `pgw_audit_log_append_only`.
-- ============================================================================

SET lock_timeout = '5s';
SET statement_timeout = '15min';

-- ----------------------------------------------------------------------------
-- 1. S-DB-06: time BRIN indexes for the two retention scans.
-- ----------------------------------------------------------------------------
DO $$
BEGIN
  IF to_regclass('notifications') IS NOT NULL THEN
    EXECUTE 'CREATE INDEX IF NOT EXISTS "notifications_created_at_brin_idx" '
         || 'ON "notifications" USING brin ("created_at")';
  ELSE
    RAISE NOTICE 'db_integrity_hardening: notifications is missing; skipped its BRIN index';
  END IF;

  IF to_regclass('inbound_events') IS NOT NULL THEN
    EXECUTE 'CREATE INDEX IF NOT EXISTS "inbound_events_received_at_brin_idx" '
         || 'ON "inbound_events" USING brin ("received_at")';
  ELSE
    RAISE NOTICE 'db_integrity_hardening: inbound_events is missing; skipped its BRIN index';
  END IF;
END $$;

-- ----------------------------------------------------------------------------
-- 2. S-DB-09: the shared touch function.
--
-- A BEFORE UPDATE row trigger overwrites whatever the client sent, so Prisma's
-- `@updatedAt`, a raw UPDATE and the Rust repositories all produce the same
-- value. `pg_typeof` reads the actual type of `NEW.updated_at`, so the branch
-- stays correct even when a future table uses `timestamptz`; the ELSE branch
-- is only reachable for a `timestamp without time zone` column.
-- ----------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION pgw_touch_updated_at() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
  IF pg_typeof(NEW."updated_at") = 'timestamp with time zone'::regtype THEN
    NEW."updated_at" := statement_timestamp();
  ELSE
    NEW."updated_at" := statement_timestamp() AT TIME ZONE 'UTC';
  END IF;
  RETURN NEW;
END $$;

-- ----------------------------------------------------------------------------
-- 3. S-DB-09: DEFAULT + trigger on every mutable table that has `updated_at`.
--
-- Generated from prisma/schema.prisma: every model with an `updatedAt` field,
-- mapped to its table, minus the three append-only histories. The list is
-- sorted. Keep it in sync with a later migration when a new model appears;
-- `core-back/test/db-integrity-migration.test.ts` fails if it drifts.
-- ----------------------------------------------------------------------------
DO $$
DECLARE
  table_name text;
  target regclass;
  relkind_now text;
  column_type oid;
  has_default boolean;
BEGIN
  FOREACH table_name IN ARRAY ARRAY[
    'academy_certificates', 'access_token_ips', 'access_tokens', 'adjustments',
    'aml_cases', 'aml_rules', 'aml_screening_matches', 'aml_screenings',
    'applications', 'approval_requests', 'assets', 'attempt_groups',
    'attempt_step_logs', 'background_jobs', 'beneficial_owners', 'cashout_requests',
    'commission_profiles', 'communication_channel_status', 'confirmation_channels', 'credential_sets',
    'crypto_profiles', 'detail_change_logs', 'disputes', 'error_maps',
    'external_filing_adapters', 'external_submissions', 'flow_steps', 'flows',
    'gateway_auth', 'gateway_environments', 'gateway_health_samples', 'gateway_inquiry_schedules',
    'gateway_settings', 'gateway_version_evidence', 'gateway_versions', 'gateways',
    'gl_account_shards', 'gl_accounts', 'inbound_events', 'incident_action_items',
    'incidents', 'join_requests', 'kyb_documents', 'kyb_revalidation_requests',
    'manual_instructions', 'merchant_report_chrome_specs', 'merchant_report_specs', 'merchant_report_studio_status',
    'merchant_webhook_deliveries', 'merchant_webhook_endpoints', 'merchants', 'notification_templates',
    'notifications', 'operator_cases', 'payment_attempts', 'payment_links',
    'platform_setting_secrets', 'platform_settings', 'poll_policies', 'pos_screens',
    'pos_terminals', 'rail_fields', 'rail_routes', 'rails',
    'reconciliation_items', 'reconciliation_runs', 'redirect_definitions', 'regulatory_report_outputs',
    'regulatory_report_schemas', 'regulatory_reports', 'regulatory_schema_default_bindings', 'report_chrome_specs',
    'report_definition_specs', 'reporting_rules', 'rm_merchant_daily_stats', 'rm_route_daily_volumes',
    'statement_sources', 'status_rules', 'step_outputs', 'step_parameters',
    'storage_objects', 'system_execution_plane', 'user_identities', 'users',
    'velocity_rules', 'wallets', 'widget_definitions', 'worker_cursors'
  ]
  LOOP
    target := to_regclass(table_name);
    IF target IS NULL THEN
      -- Older or partial schema: nothing to harden on this table.
      CONTINUE;
    END IF;

    SELECT c.relkind::text INTO relkind_now FROM pg_class c WHERE c.oid = target;
    IF relkind_now NOT IN ('r', 'p') THEN
      -- A view, foreign table or sequence cannot carry a row trigger.
      CONTINUE;
    END IF;

    SELECT a.atttypid, a.atthasdef
      INTO column_type, has_default
      FROM pg_attribute a
     WHERE a.attrelid = target
       AND a.attname = 'updated_at'
       AND NOT a.attisdropped
       AND a.atttypid IN ('timestamp'::regtype, 'timestamptz'::regtype);

    IF column_type IS NULL THEN
      RAISE NOTICE 'db_integrity_hardening: % has no timestamp updated_at; skipped', table_name;
      CONTINUE;
    END IF;

    -- Only a column without any default gets one. Prisma `@default(now())`
    -- columns already have `CURRENT_TIMESTAMP`; do not rewrite their expression
    -- (that would show up as a schema difference for no benefit).
    IF NOT has_default THEN
      IF column_type = 'timestamptz'::regtype THEN
        EXECUTE format('ALTER TABLE %s ALTER COLUMN "updated_at" SET DEFAULT now()', target);
      ELSE
        EXECUTE format(
          'ALTER TABLE %s ALTER COLUMN "updated_at" SET DEFAULT (now() AT TIME ZONE ''UTC'')',
          target
        );
      END IF;
    END IF;

    EXECUTE format('DROP TRIGGER IF EXISTS pgw_touch_updated_at ON %s', target);
    EXECUTE format(
      'CREATE TRIGGER pgw_touch_updated_at BEFORE UPDATE ON %s FOR EACH ROW EXECUTE FUNCTION pgw_touch_updated_at()',
      target
    );
  END LOOP;
END $$;
