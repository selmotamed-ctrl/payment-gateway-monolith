-- S-DB-02: close the audit-log delete bypass with a definer-only retention purge.
--
-- Before this migration `audit_log` was append-only through a trigger whose single bypass was the
-- transaction setting `pgw.audit_retention = 'on'`. `pgw_app` held DELETE on the table, so any bug
-- or injection in the application role could set the GUC and delete audit rows (GAP-035). It also
-- meant the retention period was enforced only by application code.
--
-- After it:
--
--   * `audit_log` DELETE is allowed only while `current_user` is `pgw_retention`, which can only
--     happen inside `pgw_retention_purge` (SECURITY DEFINER, owner `pgw_retention`, NOLOGIN role
--     that is granted to nobody);
--   * `pgw_app` lost DELETE on `audit_log` (and PUBLIC never had it);
--   * the purge is allowlisted by table and by time column in `retention_allowlist`, bounded per
--     call, and writes one summary row to `retention_runs` every time it runs (including a failure);
--   * the ledger maintenance escape (`pgw.ledger_maintenance` + superuser or
--     `pgw_ledger_maintenance`) still works for break-glass repairs; the application role is a
--     member of neither.
--
-- The TypeScript `RetentionWorker` calls the function for `audit_log` instead of issuing DELETE.
SET lock_timeout = '5s';
SET statement_timeout = '15min';

DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgw_retention') THEN
    CREATE ROLE pgw_retention NOLOGIN;
  END IF;
EXCEPTION
  WHEN insufficient_privilege THEN
    RAISE NOTICE 'retention: cannot create role pgw_retention (%); provision it manually', SQLERRM;
END $$;

-- One summary row per purge call. Never contains row data: table, cutoff, counts and the caller.
CREATE TABLE IF NOT EXISTS retention_runs (
  id              BIGINT      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  ran_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
  table_name      TEXT        NOT NULL,
  cutoff          TIMESTAMPTZ NOT NULL,
  requested_limit INT         NOT NULL,
  deleted         BIGINT      NOT NULL,
  caller          NAME        NOT NULL DEFAULT session_user,
  ok              BOOLEAN     NOT NULL DEFAULT true,
  error           TEXT        NULL
);

CREATE INDEX IF NOT EXISTS retention_runs_ran_at_idx ON retention_runs (ran_at DESC);
CREATE INDEX IF NOT EXISTS retention_runs_table_ran_at_idx ON retention_runs (table_name, ran_at DESC);

-- The tables the retention worker may purge, with their time column. An empty/disabled row removes
-- the permission without a code change. The ledger is deliberately absent: it is never purged.
CREATE TABLE IF NOT EXISTS retention_allowlist (
  table_name  TEXT    PRIMARY KEY,
  time_column NAME    NOT NULL,
  enabled     BOOLEAN NOT NULL DEFAULT true
);

INSERT INTO retention_allowlist (table_name, time_column) VALUES
  ('notifications',      'created_at'),
  ('inbound_events',     'received_at'),
  ('attempt_step_logs',  'created_at'),
  ('audit_log',          'created_at'),
  ('detail_change_logs', 'created_at')
ON CONFLICT (table_name) DO UPDATE SET time_column = EXCLUDED.time_column;

-- The purge. `p_table regclass` resolves through the caller's search_path, but only a relation whose
-- schema is `public` and whose name is allowlisted may be touched. `p_limit` is clamped to
-- 1..100000 so one call cannot delete a whole table.
CREATE OR REPLACE FUNCTION pgw_retention_purge(
  p_table regclass,
  p_before timestamptz,
  p_limit int
)
RETURNS bigint
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public
SET lock_timeout = '5s'
AS $$
DECLARE
  v_name TEXT;
  v_schema TEXT;
  v_kind "char";
  v_time_column NAME;
  v_batch INT;
  v_deleted BIGINT := 0;
BEGIN
  IF p_before IS NULL THEN
    RAISE EXCEPTION 'RETENTION_CUTOFF_REQUIRED: p_before is required' USING ERRCODE = '22023';
  END IF;
  v_batch := LEAST(GREATEST(COALESCE(p_limit, 1000), 1), 100000);

  SELECT n.nspname, c.relname, c.relkind
    INTO v_schema, v_name, v_kind
    FROM pg_catalog.pg_class c
    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
   WHERE c.oid = p_table;

  IF v_name IS NULL OR v_kind <> 'r' OR v_schema <> 'public' THEN
    RAISE EXCEPTION 'RETENTION_TABLE_NOT_ALLOWED: % is not an allowlisted table', p_table
      USING ERRCODE = '42501';
  END IF;

  SELECT a.time_column INTO v_time_column
    FROM public.retention_allowlist a
   WHERE a.table_name = v_name AND a.enabled;
  IF v_time_column IS NULL THEN
    RAISE EXCEPTION 'RETENTION_TABLE_NOT_ALLOWED: % is not in retention_allowlist', v_name
      USING ERRCODE = '42501';
  END IF;

  -- Identifiers come from pg_catalog (a relation name and an attribute name), never from caller
  -- text, and are quoted with %I.
  EXECUTE format(
    'DELETE FROM public.%I
      WHERE ctid IN (SELECT ctid FROM public.%I WHERE %I < $1 ORDER BY %I LIMIT $2)',
    v_name, v_name, v_time_column, v_time_column
  ) USING p_before, v_batch;
  GET DIAGNOSTICS v_deleted = ROW_COUNT;

  INSERT INTO public.retention_runs (table_name, cutoff, requested_limit, deleted, caller, ok)
  VALUES (v_name, p_before, v_batch, v_deleted, session_user, true);

  RETURN v_deleted;
EXCEPTION
  WHEN OTHERS THEN
    INSERT INTO public.retention_runs (table_name, cutoff, requested_limit, deleted, caller, ok, error)
    VALUES (COALESCE(v_name, p_table::text), p_before, v_batch, 0, session_user, false, SQLERRM);
    RAISE;
END;
$$;

-- The function must run as `pgw_retention`, because that is the only role the trigger accepts.
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgw_retention') THEN
    ALTER FUNCTION public.pgw_retention_purge(regclass, timestamptz, int) OWNER TO pgw_retention;
    GRANT USAGE ON SCHEMA public TO pgw_retention;
    GRANT SELECT, DELETE ON audit_log, notifications, inbound_events, attempt_step_logs, detail_change_logs
      TO pgw_retention;
    GRANT SELECT, INSERT ON retention_runs TO pgw_retention;
    GRANT SELECT ON retention_allowlist TO pgw_retention;
  END IF;
EXCEPTION
  WHEN insufficient_privilege THEN
    RAISE NOTICE 'retention: cannot hand pgw_retention_purge to pgw_retention (%); the superuser maintenance path still works', SQLERRM;
END $$;

REVOKE ALL ON FUNCTION pgw_retention_purge(regclass, timestamptz, int) FROM PUBLIC;

-- Runtime privileges: the application executes the function, reads the summary and the allowlist,
-- and can no longer delete audit rows directly.
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = 'pgw_app') THEN
    GRANT EXECUTE ON FUNCTION pgw_retention_purge(regclass, timestamptz, int) TO pgw_app;
    REVOKE DELETE, TRUNCATE ON audit_log FROM pgw_app;
    GRANT SELECT ON retention_runs, retention_allowlist TO pgw_app;
    REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON retention_runs, retention_allowlist FROM pgw_app;
  END IF;
EXCEPTION
  WHEN insufficient_privilege THEN
    RAISE NOTICE 'retention: cannot grant/revoke for pgw_app (%); apply manually', SQLERRM;
END $$;

REVOKE DELETE, TRUNCATE ON audit_log FROM PUBLIC;

-- The trigger: DELETE only inside the definer function. The transaction setting
-- `pgw.audit_retention` no longer has any effect, so a compromised application session cannot talk
-- its way past the guard.
CREATE OR REPLACE FUNCTION pgw_reject_audit_log_mutation() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'DELETE' AND current_user = 'pgw_retention' THEN
    RETURN OLD;
  END IF;
  IF pgw_ledger_maintenance_allowed() THEN
    IF TG_OP = 'DELETE' THEN RETURN OLD; END IF;
    RETURN NEW;
  END IF;
  RAISE EXCEPTION 'append-only table %: % is not allowed', TG_TABLE_NAME, TG_OP
    USING ERRCODE = '55000';
END $$;

DROP TRIGGER IF EXISTS pgw_audit_log_append_only ON audit_log;
CREATE TRIGGER pgw_audit_log_append_only
  BEFORE UPDATE OR DELETE ON audit_log
  FOR EACH ROW EXECUTE FUNCTION pgw_reject_audit_log_mutation();
