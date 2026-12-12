-- Log database, migration 2 of 2: DEFAULT partitions, partition alerts and maintenance (S-DB-04).
--
-- Before this migration a log table with no monthly partition rejected inserts
-- (`no partition of relation ... found for row`) until the deploy cron ran. After it:
--
--   * both log tables have a `*_default` partition, so an insert always lands somewhere and the
--     service keeps logging even when the cron is stopped for a month;
--   * the monthly partitions are still created by `pgw_ensure_log_partitions` (cron and the log
--     maintenance path), and the months found in the DEFAULT partition are recorded in
--     `log_partition_alerts` and logged as a WARNING instead of aborting the maintenance run;
--   * rows in the DEFAULT partition do not block creating other months: only the affected month is
--     skipped until an operator moves its rows (`pgw_repair_log_default_partition`, below);
--   * retention drops monthly partitions older than the window and never touches the DEFAULT
--     partition.
--
-- Supersedes `ensure_log_partitions()` from the TypeScript provisioner. The compatibility wrapper
-- keeps the old name working for the existing deploy cron, but `pgw_ensure_log_partitions` is the
-- function that owns the logic; `core-rs migrate log deploy --reapply` restores this definition if
-- an older deploy engine rendered the previous one again.
SET lock_timeout = '5s';
SET statement_timeout = '15min';

CREATE TABLE IF NOT EXISTS attempt_step_logs_default
  PARTITION OF attempt_step_logs DEFAULT;

CREATE TABLE IF NOT EXISTS http_access_logs_default
  PARTITION OF http_access_logs DEFAULT;

CREATE TABLE IF NOT EXISTS log_partition_alerts (
  id            BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  table_name    TEXT        NOT NULL,
  month         TEXT        NOT NULL,
  rows          BIGINT      NOT NULL,
  first_seen_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  last_seen_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
  resolved_at   TIMESTAMPTZ NULL,
  CONSTRAINT log_partition_alerts_month_check CHECK (month ~ '^[0-9]{4}_(0[1-9]|1[0-2])$')
);

CREATE UNIQUE INDEX IF NOT EXISTS log_partition_alerts_table_month_key
  ON log_partition_alerts (table_name, month);

CREATE INDEX IF NOT EXISTS log_partition_alerts_open_idx
  ON log_partition_alerts (table_name, resolved_at) WHERE resolved_at IS NULL;

-- ---------------------------------------------------------------------------------------------
-- Maintenance: create the months ahead, record stranded DEFAULT rows, apply retention.
-- Bounds: 1..60 months ahead and 1..120 months retained, so a compromised caller cannot create or
-- drop an unbounded number of tables.
-- ---------------------------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION pgw_ensure_log_partitions(
  months_ahead INT DEFAULT 6,
  retention_months INT DEFAULT 12
)
RETURNS TABLE(created_partitions TEXT[], dropped_partitions TEXT[], open_alerts INT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public
SET timezone = 'UTC'
SET lock_timeout = '5s'
AS $$
DECLARE
  v_table TEXT;
  v_offset INT;
  v_start DATE;
  v_end DATE;
  v_suffix TEXT;
  v_partition TEXT;
  v_default TEXT;
  v_cutoff DATE;
  v_rows BIGINT;
  v_created TEXT[] := ARRAY[]::text[];
  v_dropped TEXT[] := ARRAY[]::text[];
  v_alerts INT := 0;
  v_child RECORD;
  v_partition_start DATE;
BEGIN
  IF months_ahead IS NULL OR months_ahead < 1 OR months_ahead > 60 THEN
    RAISE EXCEPTION 'pgw_ensure_log_partitions: months_ahead must be between 1 and 60 (got %)', months_ahead
      USING ERRCODE = '22023';
  END IF;
  IF retention_months IS NULL OR retention_months < 1 OR retention_months > 120 THEN
    RAISE EXCEPTION 'pgw_ensure_log_partitions: retention_months must be between 1 and 120 (got %)', retention_months
      USING ERRCODE = '22023';
  END IF;

  FOREACH v_table IN ARRAY ARRAY['attempt_step_logs', 'http_access_logs'] LOOP
    v_default := v_table || '_default';

    FOR v_offset IN 0..months_ahead - 1 LOOP
      v_start := (date_trunc('month', now())::date + make_interval(months => v_offset))::date;
      v_end := (v_start + interval '1 month')::date;
      v_suffix := to_char(v_start, 'YYYY_MM');
      v_partition := v_table || '_' || v_suffix;

      CONTINUE WHEN to_regclass(format('public.%I', v_partition)) IS NOT NULL;

      v_rows := 0;
      IF to_regclass(format('public.%I', v_default)) IS NOT NULL THEN
        EXECUTE format(
          'SELECT count(*) FROM public.%I WHERE created_at >= $1 AND created_at < $2',
          v_default
        ) INTO v_rows USING v_start, v_end;
      END IF;

      IF v_rows > 0 THEN
        -- The month cannot be attached while the DEFAULT partition holds its rows. Record the
        -- evidence and keep the other months moving.
        INSERT INTO log_partition_alerts AS a (table_name, month, rows)
        VALUES (v_table, v_suffix, v_rows)
        ON CONFLICT (table_name, month) DO UPDATE
          SET rows = EXCLUDED.rows, last_seen_at = now(), resolved_at = NULL;
        RAISE WARNING
          'pgw_ensure_log_partitions: % row(s) of % are in %; month % not created (see log_partition_alerts)',
          v_rows, v_table, v_default, v_suffix;
      ELSE
        BEGIN
          EXECUTE format(
            'CREATE TABLE public.%I PARTITION OF public.%I FOR VALUES FROM (%L) TO (%L)',
            v_partition, v_table, v_start, v_end
          );
          v_created := v_created || v_partition;
        EXCEPTION
          WHEN check_violation THEN
            -- A concurrent insert landed in the DEFAULT partition between the count and the DDL.
            INSERT INTO log_partition_alerts AS a (table_name, month, rows)
            VALUES (v_table, v_suffix, 1)
            ON CONFLICT (table_name, month) DO UPDATE
              SET rows = EXCLUDED.rows, last_seen_at = now(), resolved_at = NULL;
            RAISE WARNING
              'pgw_ensure_log_partitions: % % could not be created because % holds rows of that month',
              v_table, v_suffix, v_default;
        END;
      END IF;

      UPDATE log_partition_alerts
         SET resolved_at = now()
       WHERE table_name = v_table AND month = v_suffix
         AND resolved_at IS NULL
         AND to_regclass(format('public.%I', v_partition)) IS NOT NULL;
    END LOOP;

    -- Retention: monthly partitions only. The DEFAULT partition and unrelated tables are never
    -- dropped.
    v_cutoff := (date_trunc('month', now()) - make_interval(months => retention_months))::date;
    FOR v_child IN
      SELECT child.relname AS name
        FROM pg_inherits i
        JOIN pg_class parent ON parent.oid = i.inhparent
        JOIN pg_class child ON child.oid = i.inhrelid
       WHERE parent.relname = v_table
         AND child.relname ~ ('^' || v_table || '_[0-9]{4}_[0-9]{2}$')
    LOOP
      v_partition_start := to_date(right(v_child.name, 7), 'YYYY_MM');
      IF v_partition_start < v_cutoff THEN
        EXECUTE format('DROP TABLE IF EXISTS public.%I', v_child.name);
        v_dropped := v_dropped || v_child.name;
        DELETE FROM log_partition_alerts
         WHERE table_name = v_table
           AND to_date(month, 'YYYY_MM') < v_cutoff;
      END IF;
    END LOOP;
  END LOOP;

  SELECT count(*)::int INTO v_alerts FROM log_partition_alerts WHERE resolved_at IS NULL;
  RETURN QUERY SELECT v_created, v_dropped, v_alerts;
END;
$$;

-- Operator repair: move the rows of one DEFAULT month into their own partition, in one transaction.
-- The id columns and `created_at` are preserved (`OVERRIDING SYSTEM VALUE` keeps the identity ids of
-- `http_access_logs`). A dry run reports the row count without moving anything.
CREATE OR REPLACE FUNCTION pgw_repair_log_default_partition(
  p_table TEXT,
  p_month TEXT,
  p_dry_run BOOLEAN DEFAULT true
)
RETURNS TABLE(moved BIGINT, partition_name TEXT)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public
SET timezone = 'UTC'
SET lock_timeout = '5s'
AS $$
DECLARE
  v_table TEXT := p_table;
  v_default TEXT;
  v_start DATE;
  v_end DATE;
  v_partition TEXT;
  v_count BIGINT;
  v_deleted BIGINT;
  v_moved BIGINT := 0;
  v_columns TEXT;
BEGIN
  IF v_table IS NULL OR v_table NOT IN ('attempt_step_logs', 'http_access_logs') THEN
    RAISE EXCEPTION 'pgw_repair_log_default_partition: % is not a log table', p_table
      USING ERRCODE = '22023';
  END IF;
  IF p_month IS NULL OR p_month !~ '^[0-9]{4}_(0[1-9]|1[0-2])$' THEN
    RAISE EXCEPTION 'pgw_repair_log_default_partition: month must be YYYY_MM (got %)', p_month
      USING ERRCODE = '22023';
  END IF;
  v_start := to_date(p_month, 'YYYY_MM');
  v_end := (v_start + interval '1 month')::date;
  v_default := v_table || '_default';
  v_partition := v_table || '_' || p_month;

  IF to_regclass(format('public.%I', v_default)) IS NULL THEN
    RAISE EXCEPTION 'pgw_repair_log_default_partition: % does not exist', v_default;
  END IF;

  EXECUTE format('SELECT count(*) FROM public.%I WHERE created_at >= $1 AND created_at < $2', v_default)
    INTO v_count USING v_start, v_end;

  IF p_dry_run THEN
    RETURN QUERY SELECT v_count, v_partition;
    RETURN;
  END IF;

  SELECT string_agg(quote_ident(attname), ', ' ORDER BY attnum) INTO v_columns
    FROM pg_attribute
   WHERE attrelid = format('public.%I', v_table)::regclass AND attnum > 0 AND NOT attisdropped;

  EXECUTE format('LOCK TABLE public.%I IN ACCESS EXCLUSIVE MODE', v_default);
  EXECUTE format('DROP TABLE IF EXISTS pg_temp.pgw_repair_log_rows');
  EXECUTE format(
    'CREATE TEMP TABLE pgw_repair_log_rows ON COMMIT DROP AS
       SELECT %s FROM public.%I WHERE created_at >= $1 AND created_at < $2',
    v_columns, v_default
  ) USING v_start, v_end;
  EXECUTE format('DELETE FROM public.%I WHERE created_at >= $1 AND created_at < $2', v_default)
    USING v_start, v_end;
  GET DIAGNOSTICS v_deleted = ROW_COUNT;
  IF v_deleted <> v_count THEN
    RAISE EXCEPTION 'pgw_repair_log_default_partition: deleted % row(s) of %, expected %',
      v_deleted, v_table, v_count;
  END IF;

  EXECUTE format(
    'CREATE TABLE IF NOT EXISTS public.%I PARTITION OF public.%I FOR VALUES FROM (%L) TO (%L)',
    v_partition, v_table, v_start, v_end
  );
  EXECUTE format(
    'INSERT INTO public.%I (%s) OVERRIDING SYSTEM VALUE SELECT %s FROM pg_temp.pgw_repair_log_rows',
    v_table, v_columns, v_columns
  );
  GET DIAGNOSTICS v_moved = ROW_COUNT;
  IF v_moved <> v_count THEN
    RAISE EXCEPTION 'pgw_repair_log_default_partition: moved % row(s) of %, expected %',
      v_moved, v_table, v_count;
  END IF;

  UPDATE log_partition_alerts
     SET resolved_at = now()
   WHERE table_name = v_table AND month = p_month AND resolved_at IS NULL;

  RETURN QUERY SELECT v_moved, v_partition;
END;
$$;

-- Compatibility wrapper with the name the existing deploy cron calls. It delegates to the function
-- above so both produce the same partitions, guards and alerts.
CREATE OR REPLACE FUNCTION ensure_log_partitions(
  months_ahead INT DEFAULT 6,
  retention_months INT DEFAULT 12
)
RETURNS void
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public
SET timezone = 'UTC'
SET lock_timeout = '5s'
AS $$
BEGIN
  PERFORM * FROM public.pgw_ensure_log_partitions(months_ahead, retention_months);
END;
$$;

-- The alert table is operational evidence; the log writer may read it, nobody but the functions
-- writes it.
DO $$
DECLARE
  v_role text := COALESCE(NULLIF(current_setting('pgw.log_writer_role', true), ''), 'gw_log_writer');
BEGIN
  IF EXISTS (SELECT 1 FROM pg_catalog.pg_roles WHERE rolname = v_role) THEN
    EXECUTE format('GRANT SELECT ON log_partition_alerts TO %I', v_role);
    EXECUTE format('REVOKE INSERT, UPDATE, DELETE ON log_partition_alerts FROM %I', v_role);
  END IF;
EXCEPTION
  WHEN insufficient_privilege THEN
    RAISE NOTICE 'log partitions: cannot grant/revoke on log_partition_alerts (%)', SQLERRM;
END $$;

SELECT * FROM pgw_ensure_log_partitions(6, 12);
