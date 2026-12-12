-- ============================================================================
-- S-DB-09 `updated_at` audit (read-only).
--
-- This script only reads. `BEGIN TRANSACTION READ ONLY` makes PostgreSQL refuse
-- any write. It verifies the state the S-DB-09 migration
-- (20261130140000_db_integrity_hardening) is supposed to create:
--
--   * every mutable table with an `updated_at` column has the shared
--     `pgw_touch_updated_at` BEFORE UPDATE trigger;
--   * every such column has a DEFAULT (`now()` for timestamptz,
--     `now() AT TIME ZONE 'UTC'` for a naive timestamp);
--   * no row has a NULL `updated_at` (the columns are NOT NULL, so a hit means
--     the schema drifted from prisma/schema.prisma);
--   * no row is stamped in the future, and (where the table has `created_at`)
--     no row is stamped before it was created.
--
-- The three append-only histories (`journal_entries`, `journal_lines`,
-- `audit_log`) are listed but not scanned: their UPDATE guards make an
-- `updated_at` trigger meaningless and a full scan of the partitioned journal
-- expensive. `schema_versions` is the one SQL-only system table with an
-- `updated_at` column; every migration sets it explicitly and it is not a
-- Prisma model, so it is listed as `is_system_table` and exempt from the
-- trigger/default failure counters.
--
-- Run against the current schema (after `core-rs migrate deploy`):
--
--   psql "<owner-or-migration-connection-string>" -v ON_ERROR_STOP=1 \
--        -f backend-rs/db/audits/updated_at-null.sql
--
-- `query_to_xml` builds one SELECT per table from the catalog; it is read-only
-- in this transaction. The before-created check scans every mutable table, so
-- run it off-peak on a production-sized database.
-- ============================================================================
BEGIN TRANSACTION READ ONLY;
SET TIME ZONE 'UTC';

-- ----------------------------------------------------------------------------
-- 1. Catalog: one row per updated_at column.
--    `default_ok` / `trigger_ok` are the decisions: a mutable table needs both;
--    the append-only histories are the documented exception.
-- ----------------------------------------------------------------------------
WITH updated AS (
  SELECT c.table_schema,
         c.table_name,
         c.data_type,
         c.is_nullable,
         c.column_default,
         c.table_name IN ('journal_entries', 'journal_lines', 'audit_log') AS is_append_only,
         c.table_name = 'schema_versions' AS is_system_table,
         EXISTS (
           SELECT 1
           FROM pg_class rel
           JOIN pg_trigger trg
             ON trg.tgrelid = rel.oid
            AND trg.tgname = 'pgw_touch_updated_at'
            AND NOT trg.tgisinternal
           WHERE rel.oid = to_regclass(format('%I.%I', c.table_schema, c.table_name))
         ) AS has_touch_trigger,
         EXISTS (
           SELECT 1
           FROM information_schema.columns cc
           WHERE cc.table_schema = c.table_schema
             AND cc.table_name = c.table_name
             AND cc.column_name = 'created_at'
         ) AS has_created_at
  FROM information_schema.columns c
  JOIN information_schema.tables t
    ON t.table_schema = c.table_schema
   AND t.table_name = c.table_name
   AND t.table_type = 'BASE TABLE'
  WHERE c.column_name = 'updated_at'
    AND c.table_schema = current_schema()
)
SELECT 'catalog' AS section,
       table_name,
       data_type,
       is_nullable,
       column_default,
       is_append_only,
       is_system_table,
       has_touch_trigger,
       has_created_at,
       (CASE WHEN is_append_only OR is_system_table THEN NULL ELSE column_default IS NOT NULL END) AS default_ok,
       (CASE WHEN is_append_only OR is_system_table THEN NULL ELSE has_touch_trigger END) AS trigger_ok
FROM updated
ORDER BY is_append_only, is_system_table, table_name;

-- ----------------------------------------------------------------------------
-- 2. Row scans for the mutable tables.
--    `null_rows` and `before_created_rows` must be 0. `future_rows` above 0
--    means a clock skew or an application write from the future.
-- ----------------------------------------------------------------------------
WITH updated AS (
  SELECT c.table_schema,
         c.table_name,
         c.table_name IN ('journal_entries', 'journal_lines', 'audit_log') AS is_append_only,
         c.table_name = 'schema_versions' AS is_system_table,
         EXISTS (
           SELECT 1
           FROM information_schema.columns cc
           WHERE cc.table_schema = c.table_schema
             AND cc.table_name = c.table_name
             AND cc.column_name = 'created_at'
         ) AS has_created_at
  FROM information_schema.columns c
  JOIN information_schema.tables t
    ON t.table_schema = c.table_schema
   AND t.table_name = c.table_name
   AND t.table_type = 'BASE TABLE'
  WHERE c.column_name = 'updated_at'
    AND c.table_schema = current_schema()
)
SELECT 'scan' AS section,
       u.table_name,
       counts.null_rows,
       counts.future_rows,
       counts.before_created_rows
FROM updated u
CROSS JOIN LATERAL (
  SELECT
    (xpath(
       '/row/c/text()',
       query_to_xml(
         format('SELECT count(*) AS c FROM %I.%I WHERE "updated_at" IS NULL',
                u.table_schema, u.table_name),
         false, true, ''
       )
     ))[1]::text::bigint AS null_rows,
    (xpath(
       '/row/c/text()',
       query_to_xml(
         format('SELECT count(*) AS c FROM %I.%I WHERE "updated_at" > now() + interval ''1 hour''',
                u.table_schema, u.table_name),
         false, true, ''
       )
     ))[1]::text::bigint AS future_rows,
    CASE WHEN u.has_created_at THEN
      (xpath(
         '/row/c/text()',
         query_to_xml(
           format('SELECT count(*) AS c FROM %I.%I WHERE "updated_at" < "created_at"',
                  u.table_schema, u.table_name),
           false, true, ''
         )
       ))[1]::text::bigint
    END AS before_created_rows
) counts
WHERE NOT u.is_append_only AND NOT u.is_system_table
ORDER BY counts.null_rows DESC, counts.before_created_rows DESC, u.table_name;

-- ----------------------------------------------------------------------------
-- 3. Failures only: mutable tables missing the DEFAULT or the trigger, or a
--    column of the wrong type. Each result must be empty.
-- ----------------------------------------------------------------------------
WITH updated AS (
  SELECT c.table_name,
         c.data_type,
         c.column_default,
         c.table_name IN ('journal_entries', 'journal_lines', 'audit_log') AS is_append_only,
         c.table_name = 'schema_versions' AS is_system_table,
         EXISTS (
           SELECT 1
           FROM pg_class rel
           JOIN pg_trigger trg
             ON trg.tgrelid = rel.oid
            AND trg.tgname = 'pgw_touch_updated_at'
            AND NOT trg.tgisinternal
           WHERE rel.oid = to_regclass(format('%I.%I', c.table_schema, c.table_name))
         ) AS has_touch_trigger
  FROM information_schema.columns c
  JOIN information_schema.tables t
    ON t.table_schema = c.table_schema
   AND t.table_name = c.table_name
   AND t.table_type = 'BASE TABLE'
  WHERE c.column_name = 'updated_at'
    AND c.table_schema = current_schema()
)
SELECT 'missing-default' AS failure,
       table_name,
       data_type,
       column_default
FROM updated
WHERE NOT is_append_only
  AND NOT is_system_table
  AND column_default IS NULL
ORDER BY table_name;

WITH updated AS (
  SELECT c.table_name,
         c.table_name IN ('journal_entries', 'journal_lines', 'audit_log') AS is_append_only,
         c.table_name = 'schema_versions' AS is_system_table,
         EXISTS (
           SELECT 1
           FROM pg_class rel
           JOIN pg_trigger trg
             ON trg.tgrelid = rel.oid
            AND trg.tgname = 'pgw_touch_updated_at'
            AND NOT trg.tgisinternal
           WHERE rel.oid = to_regclass(format('%I.%I', c.table_schema, c.table_name))
         ) AS has_touch_trigger
  FROM information_schema.columns c
  JOIN information_schema.tables t
    ON t.table_schema = c.table_schema
   AND t.table_name = c.table_name
   AND t.table_type = 'BASE TABLE'
  WHERE c.column_name = 'updated_at'
    AND c.table_schema = current_schema()
)
SELECT 'missing-trigger' AS failure,
       table_name
FROM updated
WHERE NOT is_append_only
  AND NOT is_system_table
  AND NOT has_touch_trigger
ORDER BY table_name;

WITH updated AS (
  SELECT c.table_name, c.data_type
  FROM information_schema.columns c
  JOIN information_schema.tables t
    ON t.table_schema = c.table_schema
   AND t.table_name = c.table_name
   AND t.table_type = 'BASE TABLE'
  WHERE c.column_name = 'updated_at'
    AND c.table_schema = current_schema()
)
SELECT 'wrong-type' AS failure,
       table_name,
       data_type
FROM updated
WHERE data_type NOT IN ('timestamp without time zone', 'timestamp with time zone')
ORDER BY table_name;

-- ----------------------------------------------------------------------------
-- 4. Summary: the counts that must be zero.
-- ----------------------------------------------------------------------------
WITH updated AS (
  SELECT c.table_name,
         c.data_type,
         c.column_default,
         c.table_name IN ('journal_entries', 'journal_lines', 'audit_log') AS is_append_only,
         c.table_name = 'schema_versions' AS is_system_table,
         EXISTS (
           SELECT 1
           FROM pg_class rel
           JOIN pg_trigger trg
             ON trg.tgrelid = rel.oid
            AND trg.tgname = 'pgw_touch_updated_at'
            AND NOT trg.tgisinternal
           WHERE rel.oid = to_regclass(format('%I.%I', c.table_schema, c.table_name))
         ) AS has_touch_trigger
  FROM information_schema.columns c
  JOIN information_schema.tables t
    ON t.table_schema = c.table_schema
   AND t.table_name = c.table_name
   AND t.table_type = 'BASE TABLE'
  WHERE c.column_name = 'updated_at'
    AND c.table_schema = current_schema()
)
SELECT 'summary' AS section,
       (SELECT count(*) FROM updated WHERE NOT is_append_only AND NOT is_system_table) AS mutable_tables,
       (SELECT count(*) FROM updated WHERE NOT is_append_only AND NOT is_system_table AND NOT has_touch_trigger) AS missing_triggers,
       (SELECT count(*) FROM updated WHERE NOT is_append_only AND NOT is_system_table AND column_default IS NULL) AS missing_defaults,
       (SELECT count(*) FROM updated WHERE data_type NOT IN ('timestamp without time zone', 'timestamp with time zone')) AS wrong_types;

COMMIT;
