-- ============================================================================
-- S-DB-08 index-usage audit (read-only).
--
-- Purpose: decide which indexes on `payment_attempts` (25 today) and
-- `background_jobs` are worth keeping. The rule from the design is:
--
--   drop an index only when BOTH are true
--     1. it has `idx_scan = 0` over a full 14-day production window, and
--     2. no TypeScript or Rust query plan uses it (route parity suite run with
--        `auto_explain`, or `EXPLAIN (ANALYZE, BUFFERS)` of the real lists);
--   then measure insert/update latency and WAL bytes per attempt before/after.
--
-- This script proves (1). It cannot prove (2); a plan that runs once a week
-- still matters even when the counter is zero. Never drop a unique or primary
-- index: the inventory marks them.
--
-- `idx_scan` is cumulative since `pg_stat_database.stats_reset`. A window
-- shorter than 14 days is not evidence; the first result says whether the
-- window is usable. `pg_stat_reset()` or a restart does not reset these
-- counters (only `pg_stat_reset()` does), but a failover/replica promotion does
-- start from zero.
--
-- This script only reads. `BEGIN TRANSACTION READ ONLY` refuses any write.
--
--   psql "<owner-or-migration-connection-string>" -v ON_ERROR_STOP=1 \
--        -f backend-rs/db/audits/index-usage.sql
-- ============================================================================
BEGIN TRANSACTION READ ONLY;
SET TIME ZONE 'UTC';

-- ----------------------------------------------------------------------------
-- 1. Statistics window.
-- ----------------------------------------------------------------------------
SELECT 'stats-window' AS section,
       datname,
       stats_reset,
       now() - stats_reset AS window_age,
       (now() - stats_reset) >= interval '14 days' AS window_ok,
       'window_ok must be true before an idx_scan = 0 is treated as unused' AS note
FROM pg_stat_database
WHERE datname = current_database();

-- ----------------------------------------------------------------------------
-- 2. Table activity: writes are what an index costs on every attempt.
-- ----------------------------------------------------------------------------
SELECT 'table-stats' AS section,
       relname,
       seq_scan,
       idx_scan,
       n_tup_ins,
       n_tup_upd,
       n_tup_hot_upd,
       n_tup_del,
       n_live_tup,
       n_dead_tup,
       last_vacuum,
       last_autovacuum,
       last_analyze,
       last_autoanalyze
FROM pg_stat_user_tables
WHERE relname IN ('payment_attempts', 'background_jobs')
ORDER BY relname;

-- ----------------------------------------------------------------------------
-- 3. Index inventory: size first, then usage.
-- ----------------------------------------------------------------------------
SELECT 'index-inventory' AS section,
       s.relname AS table_name,
       s.indexrelname AS index_name,
       s.idx_scan,
       s.idx_tup_read,
       s.idx_tup_fetch,
       pg_size_pretty(pg_relation_size(s.indexrelid)) AS index_size,
       pg_size_pretty(pg_total_relation_size(s.relid)) AS table_size,
       i.indisunique,
       i.indisprimary,
       pg_get_indexdef(s.indexrelid) AS definition
FROM pg_stat_user_indexes s
JOIN pg_index i ON i.indexrelid = s.indexrelid
WHERE s.relname IN ('payment_attempts', 'background_jobs')
ORDER BY pg_relation_size(s.indexrelid) DESC, s.indexrelname;

-- ----------------------------------------------------------------------------
-- 4. Unused candidates on the two tables.
--    Unique/primary indexes are excluded even when idx_scan = 0: they enforce
--    correctness, not just lookup speed.
-- ----------------------------------------------------------------------------
SELECT 'unused-candidate' AS section,
       s.relname AS table_name,
       s.indexrelname AS index_name,
       pg_relation_size(s.indexrelid) AS bytes,
       pg_size_pretty(pg_relation_size(s.indexrelid)) AS index_size,
       pg_get_indexdef(s.indexrelid) AS definition,
       'confirm with the route parity + auto_explain plans before dropping' AS note
FROM pg_stat_user_indexes s
JOIN pg_index i ON i.indexrelid = s.indexrelid
WHERE s.relname IN ('payment_attempts', 'background_jobs')
  AND s.idx_scan = 0
  AND NOT i.indisunique
  AND NOT i.indisprimary
ORDER BY pg_relation_size(s.indexrelid) DESC, s.indexrelname;

-- ----------------------------------------------------------------------------
-- 5. Prefix/duplicate indexes for the same table.
--    `longer_index` starts with the key columns of `shorter_index`; the longer
--    one can often serve every lookup the shorter one served. INCLUDE columns
--    are ignored through indnkeyatts.
-- ----------------------------------------------------------------------------
WITH idx AS (
  SELECT i.indexrelid,
         i.indrelid,
         c.relname AS index_name,
         string_to_array(i.indkey::text, ' ')::int2[] AS keys,
         i.indnkeyatts,
         i.indisunique,
         i.indisprimary
  FROM pg_index i
  JOIN pg_class c ON c.oid = i.indexrelid
  WHERE i.indrelid IN ('payment_attempts'::regclass, 'background_jobs'::regclass)
)
SELECT 'index-prefix' AS section,
       longer.index_name AS longer_index,
       shorter.index_name AS shorter_index,
       longer.indisunique OR shorter.indisunique AS involves_unique,
       pg_size_pretty(pg_relation_size(longer.indexrelid)) AS longer_size,
       pg_get_indexdef(longer.indexrelid) AS longer_definition,
       pg_get_indexdef(shorter.indexrelid) AS shorter_definition
FROM idx longer
JOIN idx shorter
  ON longer.indrelid = shorter.indrelid
 AND longer.indexrelid <> shorter.indexrelid
 AND longer.indnkeyatts > shorter.indnkeyatts
 AND longer.keys IS NOT NULL
 AND shorter.keys IS NOT NULL
 AND longer.keys[1:shorter.indnkeyatts] = shorter.keys[1:shorter.indnkeyatts]
ORDER BY pg_relation_size(longer.indexrelid) DESC, longer.index_name, shorter.index_name;

-- ----------------------------------------------------------------------------
-- 6. Storage parameters: S-DB-08 also asks for `fillfactor = 80` on the hot
--    attempt table (HOT updates) and the table's autovacuum settings.
-- ----------------------------------------------------------------------------
SELECT 'storage-parameters' AS section,
       c.relname,
       c.reloptions,
       pg_size_pretty(pg_total_relation_size(c.oid)) AS total_size,
       (SELECT count(*) FROM pg_index i WHERE i.indrelid = c.oid) AS index_count,
       (SELECT count(*) FROM pg_index i WHERE i.indrelid = c.oid AND i.indisunique) AS unique_index_count
FROM pg_class c
WHERE c.oid IN ('payment_attempts'::regclass, 'background_jobs'::regclass)
ORDER BY c.relname;

-- ----------------------------------------------------------------------------
-- 7. The verdict line: how many bytes the unused candidates would return.
-- ----------------------------------------------------------------------------
SELECT 'unused-summary' AS section,
       count(*) AS unused_candidates,
       pg_size_pretty(COALESCE(sum(pg_relation_size(s.indexrelid)), 0)::bigint) AS reclaimable,
       'reclaimable is an upper bound: an index also costs WAL on every write' AS note
FROM pg_stat_user_indexes s
JOIN pg_index i ON i.indexrelid = s.indexrelid
WHERE s.relname IN ('payment_attempts', 'background_jobs')
  AND s.idx_scan = 0
  AND NOT i.indisunique
  AND NOT i.indisprimary;

COMMIT;
