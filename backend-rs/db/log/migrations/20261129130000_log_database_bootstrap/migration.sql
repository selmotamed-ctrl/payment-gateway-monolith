-- Log database, migration 1 of 2 (P10-T02).
--
-- Moves the operational log schema out of `deploy/provisioners/auditAndLogDbProvisioner.ts`
-- (`LOG_DB_BASE`) into a versioned migration applied by `core-rs migrate log deploy`. The log
-- database is not Prisma-managed (it holds the partitioned copies of `attempt_step_logs` and
-- `http_access_logs`), so the runner keeps its own `schema_migrations` table.
--
-- Every statement is idempotent so an existing log database is adopted in place. The runtime writer
-- role is resolved from the session setting `pgw.log_writer_role`, which the runner sets from
-- `--writer-role`/`LOG_DB_USER` (default `gw_log_writer`).
SET lock_timeout = '5s';
SET statement_timeout = '15min';

CREATE TABLE IF NOT EXISTS attempt_step_logs (
  id                     UUID         NOT NULL,
  attempt_id             UUID         NOT NULL,
  gateway_version_id     UUID         NOT NULL,
  phase                  VARCHAR(32)  NOT NULL,
  step_id                UUID         NULL,
  step_order             INT          NOT NULL,
  redacted_request_json  JSONB        NOT NULL,
  redacted_response_text TEXT         NOT NULL,
  http_status            INT          NULL,
  duration_ms            INT          NULL,
  outcome                VARCHAR(64)  NOT NULL,
  created_at             TIMESTAMPTZ  NOT NULL DEFAULT now(),
  PRIMARY KEY (id, created_at)
) PARTITION BY RANGE (created_at);

CREATE INDEX IF NOT EXISTS attempt_step_logs_attempt_idx
  ON attempt_step_logs (attempt_id, step_order ASC);

CREATE INDEX IF NOT EXISTS attempt_step_logs_created_brin_idx
  ON attempt_step_logs USING brin (created_at);

CREATE TABLE IF NOT EXISTS http_access_logs (
  id             BIGINT GENERATED ALWAYS AS IDENTITY,
  request_id     VARCHAR(64)  NOT NULL,
  channel        VARCHAR(24)  NOT NULL,
  method         VARCHAR(10)  NOT NULL,
  route_pattern  VARCHAR(191) NOT NULL,
  status_code    SMALLINT     NOT NULL,
  duration_ms    INT          NOT NULL,
  db_queries     SMALLINT     NOT NULL DEFAULT 0,
  db_duration_ms INT          NOT NULL DEFAULT 0,
  actor_id       UUID         NULL,
  client_ip      VARCHAR(45)  NULL,
  created_at     TIMESTAMPTZ  NOT NULL DEFAULT now(),
  PRIMARY KEY (id, created_at)
) PARTITION BY RANGE (created_at);

CREATE INDEX IF NOT EXISTS http_access_logs_created_brin_idx
  ON http_access_logs USING brin (created_at);

-- Role creation is best effort: a managed PostgreSQL may forbid `CREATE ROLE` for the migration
-- role, in which case the deploy provisions the role itself.
DO $$
DECLARE
  v_role text := COALESCE(NULLIF(current_setting('pgw.log_writer_role', true), ''), 'gw_log_writer');
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = v_role) THEN
    BEGIN
      EXECUTE format('CREATE ROLE %I LOGIN', v_role);
    EXCEPTION
      WHEN insufficient_privilege THEN
        RAISE NOTICE 'log bootstrap: cannot create role % (%); provision it manually', v_role, SQLERRM;
    END;
  END IF;
END $$;

-- Least-privilege runtime writer: SELECT and INSERT only (no UPDATE/DELETE/TRUNCATE).
DO $$
DECLARE
  v_role text := COALESCE(NULLIF(current_setting('pgw.log_writer_role', true), ''), 'gw_log_writer');
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = v_role) THEN
    RAISE NOTICE 'log bootstrap: writer role % is missing; grants skipped', v_role;
    RETURN;
  END IF;
  EXECUTE format('GRANT CONNECT ON DATABASE %I TO %I', current_database(), v_role);
  EXECUTE format('GRANT USAGE ON SCHEMA public TO %I', v_role);
  EXECUTE format('GRANT SELECT, INSERT ON attempt_step_logs, http_access_logs TO %I', v_role);
  EXECUTE format('GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO %I', v_role);
  EXECUTE format('ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT SELECT, INSERT ON TABLES TO %I', v_role);
  EXECUTE format('ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT USAGE, SELECT ON SEQUENCES TO %I', v_role);
EXCEPTION
  WHEN insufficient_privilege THEN
    RAISE NOTICE 'log bootstrap: cannot grant to % (%); apply the grants manually', v_role, SQLERRM;
END $$;
