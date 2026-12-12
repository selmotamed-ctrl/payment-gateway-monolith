-- ============================================================================
-- S-DB-07 integrity-constraint audit (read-only).
--
-- This script only reads. It is wrapped in `BEGIN TRANSACTION READ ONLY`, so
-- PostgreSQL refuses any write even if a statement were edited by mistake. It
-- never changes data and never adds a constraint.
--
-- Why: design/14-rust-port/04_database_v2.md §2.3 lists the foreign keys and
-- CHECKs the schema is missing. A constraint must not be added until the data
-- is proven clean, so each candidate is reported with a count of the rows that
-- would make `ADD CONSTRAINT ... NOT VALID` + `VALIDATE CONSTRAINT` fail.
--
--   * rows_null   is allowed by the design for the nullable FKs and is shown
--                 for context, not as a failure.
--   * rows_orphan is the blocking count for an FK: non-null values with no
--                 parent row. It must be 0 before the FK is added.
--   * A CHECK candidate is the count of violating rows. A non-zero count is a
--                 finding to investigate; the comment says whether the
--                 predicate is a hard invariant or only a candidate.
--
-- Run against the current schema (after `core-rs migrate deploy`):
--
--   psql "<owner-or-migration-connection-string>" -v ON_ERROR_STOP=1 \
--        -f backend-rs/db/audits/constraint-candidates.sql
--
-- A large table makes some scans expensive; run it off-peak. `journal_lines`
-- is included because `shard_seq > 0` is the one NOT VALID constraint whose
-- validation decision depends on this audit.
-- ============================================================================
BEGIN TRANSACTION READ ONLY;

-- ----------------------------------------------------------------------------
-- 0. Which objects does this database actually have?
-- ----------------------------------------------------------------------------
SELECT 'presence' AS section,
       name,
       to_regclass(name) IS NOT NULL AS present
FROM (VALUES
  ('payment_attempts'),
  ('wallets'),
  ('gl_accounts'),
  ('reconciliation_items'),
  ('gateways'),
  ('operator_cases'),
  ('gl_shard_repairs'),
  ('users'),
  ('approval_requests'),
  ('journal_lines')
) AS expected(name)
ORDER BY name;

-- ----------------------------------------------------------------------------
-- 1. Foreign-key candidates (design §2.3 item 3).
--    rows_total / rows_null / rows_orphan are explained in the header.
-- ----------------------------------------------------------------------------
SELECT 'fk-candidate' AS section,
       'payment_attempts.wallet_id -> wallets.id' AS candidate,
       count(*)::bigint AS rows_total,
       count(*) FILTER (WHERE pa.wallet_id IS NULL)::bigint AS rows_null,
       count(*) FILTER (WHERE pa.wallet_id IS NOT NULL AND w.id IS NULL)::bigint AS rows_orphan,
       'nullable by design: pre-v45 attempts carry no snapshot; safe once rows_orphan = 0' AS note
FROM payment_attempts pa
LEFT JOIN wallets w ON w.id = pa.wallet_id

UNION ALL
SELECT 'fk-candidate',
       'payment_attempts.wallet_gl_account_id -> gl_accounts.id',
       count(*)::bigint,
       count(*) FILTER (WHERE pa.wallet_gl_account_id IS NULL)::bigint,
       count(*) FILTER (WHERE pa.wallet_gl_account_id IS NOT NULL AND a.id IS NULL)::bigint,
       'nullable by design: the wallet snapshot also records its GL account'
FROM payment_attempts pa
LEFT JOIN gl_accounts a ON a.id = pa.wallet_gl_account_id

UNION ALL
SELECT 'fk-candidate',
       'reconciliation_items.gateway_id -> gateways.id',
       count(*)::bigint,
       count(*) FILTER (WHERE ri.gateway_id IS NULL)::bigint,
       count(*) FILTER (WHERE ri.gateway_id IS NOT NULL AND g.id IS NULL)::bigint,
       'nullable by design: historical items predate the context snapshot'
FROM reconciliation_items ri
LEFT JOIN gateways g ON g.id = ri.gateway_id

UNION ALL
SELECT 'fk-candidate',
       'gl_shard_repairs.actor_id -> users.id',
       count(*)::bigint,
       count(*) FILTER (WHERE r.actor_id IS NULL)::bigint,
       count(*) FILTER (WHERE r.actor_id IS NOT NULL AND u.id IS NULL)::bigint,
       'nullable: an automatic repair has no human actor'
FROM gl_shard_repairs r
LEFT JOIN users u ON u.id = r.actor_id

UNION ALL
SELECT 'fk-candidate',
       'gl_shard_repairs.approval_request_id -> approval_requests.id',
       count(*)::bigint,
       count(*) FILTER (WHERE r.approval_request_id IS NULL)::bigint,
       count(*) FILTER (WHERE r.approval_request_id IS NOT NULL AND ar.id IS NULL)::bigint,
       'nullable: only a REBASELINE repair has an approval'
FROM gl_shard_repairs r
LEFT JOIN approval_requests ar ON ar.id = r.approval_request_id;

-- `reconciliation_items.operator_case_id` is TEXT in the Prisma schema and in
-- the database, while `operator_cases.id` is UUID. A real FK needs an E-DB
-- column type change (or a validating trigger); the audit reports both the
-- non-UUID values and the unresolved UUIDs so that decision is data-driven.
SELECT 'fk-candidate' AS section,
       'reconciliation_items.operator_case_id -> operator_cases.id' AS candidate,
       count(*)::bigint AS rows_total,
       count(*) FILTER (WHERE ri.operator_case_id IS NULL)::bigint AS rows_null,
       count(*) FILTER (
         WHERE ri.operator_case_id IS NOT NULL
           AND NOT EXISTS (
             SELECT 1 FROM operator_cases oc
             WHERE oc.id = CASE
               WHEN pg_input_is_valid(ri.operator_case_id, 'uuid')
                 THEN ri.operator_case_id::uuid
             END
           )
       )::bigint AS rows_orphan,
       'column is TEXT, operator_cases.id is UUID: a real FK is an E-DB type change, not S-DB' AS note
FROM reconciliation_items ri;

SELECT 'fk-candidate-detail' AS section,
       count(*) FILTER (WHERE operator_case_id IS NOT NULL
                          AND NOT pg_input_is_valid(operator_case_id, 'uuid'))::bigint AS non_uuid_values,
       count(*) FILTER (WHERE operator_case_id IS NOT NULL
                          AND pg_input_is_valid(operator_case_id, 'uuid'))::bigint AS uuid_values
FROM reconciliation_items;

-- ----------------------------------------------------------------------------
-- 2. Internal-consistency candidates that would become CHECKs.
-- ----------------------------------------------------------------------------
SELECT 'check-candidate' AS section,
       'total_charged_amount = requested_amount + surcharge_amount (payment_attempts)' AS candidate,
       count(*) FILTER (
         WHERE total_charged_amount <> requested_amount + surcharge_amount
       )::bigint AS violating_rows,
       count(*)::bigint AS rows_total,
       'expected by checkout buildBreakdown, but the guard accepts a caller-supplied total: confirm before a CHECK' AS note
FROM payment_attempts;

SELECT 'check-candidate' AS section,
       'payment_attempts monetary columns are non-negative' AS candidate,
       (count(*) FILTER (WHERE requested_amount < 0)
        + count(*) FILTER (WHERE surcharge_amount < 0)
        + count(*) FILTER (WHERE total_charged_amount < 0)
        + count(*) FILTER (WHERE settled_amount < 0)
        + count(*) FILTER (WHERE gateway_fee_amount < 0)
        + count(*) FILTER (WHERE platform_commission_amount < 0))::bigint AS violating_rows,
       count(*)::bigint AS rows_total,
       'hard invariant candidates; net_merchant_amount is intentionally not asserted (it can be reduced by commission)' AS note
FROM payment_attempts;

SELECT 'check-candidate' AS section,
       'payment_attempts.wallet snapshot matches wallets.gl_account_id' AS candidate,
       count(*)::bigint AS violating_rows,
       count(*)::bigint AS rows_total,
       'a changed wallet GL account must not leave the attempt pointing at the old one' AS note
FROM payment_attempts pa
JOIN wallets w ON w.id = pa.wallet_id
WHERE w.gl_account_id IS DISTINCT FROM pa.wallet_gl_account_id;

SELECT 'check-candidate' AS section,
       'amount >= 0 (journal_lines / cashout_requests / adjustments / disputes)' AS candidate,
       (SELECT count(*) FROM journal_lines WHERE amount < 0)
       + (SELECT count(*) FROM cashout_requests WHERE amount < 0)
       + (SELECT count(*) FROM adjustments WHERE amount < 0)
       + (SELECT count(*) FROM disputes WHERE amount < 0) AS violating_rows,
       (SELECT count(*) FROM journal_lines)
       + (SELECT count(*) FROM cashout_requests)
       + (SELECT count(*) FROM adjustments)
       + (SELECT count(*) FROM disputes) AS rows_total,
       'journal_lines.amount is unsigned with a direction column; the other amounts are unsigned by contract' AS note;

-- ----------------------------------------------------------------------------
-- 3. Currency CHECK candidate: `currency ~ '^[A-Z]{3}$'`.
--    `char(3)` is blank-padded, so cast to text; a NULL nullable currency is
--    reported separately and is not a regex violation.
-- ----------------------------------------------------------------------------
SELECT 'currency-check' AS section, table_name,
       invalid_rows, null_rows, rows_total,
       'ISO 4217 uppercase three-letter code; a blank-padded char(3) value fails once trimmed' AS note
FROM (
  SELECT 'wallets' AS table_name,
         count(*) FILTER (WHERE currency IS NOT NULL AND currency::text !~ '^[A-Z]{3}$') AS invalid_rows,
         count(*) FILTER (WHERE currency IS NULL) AS null_rows,
         count(*) AS rows_total
  FROM wallets
  UNION ALL
  SELECT 'payment_links', count(*) FILTER (WHERE currency::text !~ '^[A-Z]{3}$'), 0, count(*) FROM payment_links
  UNION ALL
  SELECT 'gl_accounts', count(*) FILTER (WHERE currency::text !~ '^[A-Z]{3}$'), 0, count(*) FROM gl_accounts
  UNION ALL
  SELECT 'rails', count(*) FILTER (WHERE currency::text !~ '^[A-Z]{3}$'), 0, count(*) FROM rails
  UNION ALL
  SELECT 'statement_sources', count(*) FILTER (WHERE currency IS NOT NULL AND currency::text !~ '^[A-Z]{3}$'),
         count(*) FILTER (WHERE currency IS NULL), count(*) FROM statement_sources
  UNION ALL
  SELECT 'payment_attempts', count(*) FILTER (WHERE currency::text !~ '^[A-Z]{3}$'), 0, count(*) FROM payment_attempts
  UNION ALL
  SELECT 'reconciliation_runs', count(*) FILTER (WHERE currency IS NOT NULL AND currency::text !~ '^[A-Z]{3}$'),
         count(*) FILTER (WHERE currency IS NULL), count(*) FROM reconciliation_runs
  UNION ALL
  SELECT 'reconciliation_items', count(*) FILTER (WHERE currency IS NOT NULL AND currency::text !~ '^[A-Z]{3}$'),
         count(*) FILTER (WHERE currency IS NULL), count(*) FROM reconciliation_items
  UNION ALL
  SELECT 'reporting_rules', count(*) FILTER (WHERE currency::text !~ '^[A-Z]{3}$'), 0, count(*) FROM reporting_rules
  UNION ALL
  SELECT 'disputes', count(*) FILTER (WHERE currency::text !~ '^[A-Z]{3}$'), 0, count(*) FROM disputes
  UNION ALL
  SELECT 'rm_merchant_daily_stats', count(*) FILTER (WHERE currency::text !~ '^[A-Z]{3}$'), 0, count(*) FROM rm_merchant_daily_stats
  UNION ALL
  SELECT 'rm_route_daily_volumes', count(*) FILTER (WHERE currency::text !~ '^[A-Z]{3}$'), 0, count(*) FROM rm_route_daily_volumes
) counts
ORDER BY invalid_rows DESC, table_name;

-- ----------------------------------------------------------------------------
-- 4. Free-text status/mode columns: list the values before writing a CHECK.
--    Each branch is bounded to its 50 most frequent values.
-- ----------------------------------------------------------------------------
(SELECT 'status-values' AS section, 'merchant_webhook_endpoints.status' AS column_name, status AS value, count(*)::bigint AS rows
   FROM merchant_webhook_endpoints GROUP BY status ORDER BY rows DESC, value LIMIT 50)
UNION ALL
(SELECT 'status-values', 'merchant_webhook_deliveries.status', status, count(*)::bigint
   FROM merchant_webhook_deliveries GROUP BY status ORDER BY 4 DESC, 3 LIMIT 50)
UNION ALL
(SELECT 'status-values', 'gl_shard_checkpoints.status', status, count(*)::bigint
   FROM gl_shard_checkpoints GROUP BY status ORDER BY 4 DESC, 3 LIMIT 50)
UNION ALL
(SELECT 'status-values', 'backup_catalog_runs.status', status, count(*)::bigint
   FROM backup_catalog_runs GROUP BY status ORDER BY 4 DESC, 3 LIMIT 50)
UNION ALL
(SELECT 'status-values', 'backup_catalog_runs.kind', kind, count(*)::bigint
   FROM backup_catalog_runs GROUP BY kind ORDER BY 4 DESC, 3 LIMIT 50)
UNION ALL
(SELECT 'status-values', 'backup_restore_drills.status', status, count(*)::bigint
   FROM backup_restore_drills GROUP BY status ORDER BY 4 DESC, 3 LIMIT 50)
UNION ALL
(SELECT 'status-values', 'payment_attempts.mode', mode, count(*)::bigint
   FROM payment_attempts GROUP BY mode ORDER BY 4 DESC, 3 LIMIT 50)
UNION ALL
(SELECT 'status-values', 'payment_attempts.sub_mode', COALESCE(sub_mode, '<null>'), count(*)::bigint
   FROM payment_attempts GROUP BY sub_mode ORDER BY 4 DESC, 3 LIMIT 50)
UNION ALL
(SELECT 'status-values', 'payment_attempts.substatus', COALESCE(substatus, '<null>'), count(*)::bigint
   FROM payment_attempts GROUP BY substatus ORDER BY 4 DESC, 3 LIMIT 50)
UNION ALL
(SELECT 'status-values', 'payment_attempts.canonical_error', COALESCE(canonical_error, '<null>'), count(*)::bigint
   FROM payment_attempts GROUP BY canonical_error ORDER BY 4 DESC, 3 LIMIT 50)
UNION ALL
(SELECT 'status-values', 'flows.sub_mode', COALESCE(sub_mode, '<null>'), count(*)::bigint
   FROM flows GROUP BY sub_mode ORDER BY 4 DESC, 3 LIMIT 50)
ORDER BY section, column_name, rows DESC, value;

-- ----------------------------------------------------------------------------
-- 5. `journal_lines_shard_seq_positive` (CHECK shard_seq > 0) is NOT VALID.
--    Pre-genesis rows intentionally keep (shard_id 0, shard_seq 0); the
--    constraint cannot be validated while they exist. This block proves
--    whether any non-pre-genesis row has a non-positive sequence and shows
--    where the pre-genesis rows live.
-- ----------------------------------------------------------------------------
SELECT 'shard-seq' AS section,
       count(*)::bigint AS rows_total,
       count(*) FILTER (WHERE shard_seq = 0)::bigint AS pre_genesis_rows,
       count(*) FILTER (WHERE shard_seq < 0)::bigint AS negative_rows,
       count(*) FILTER (WHERE shard_seq > 0)::bigint AS sequenced_rows,
       'only negative_rows must be 0; pre_genesis_rows are the documented carve-out' AS note
FROM journal_lines;

SELECT 'shard-seq-by-month' AS section,
       date_trunc('month', created_at)::date AS month,
       count(*)::bigint AS rows_total,
       count(*) FILTER (WHERE shard_seq = 0)::bigint AS pre_genesis_rows,
       count(*) FILTER (WHERE shard_seq < 0)::bigint AS negative_rows
FROM journal_lines
GROUP BY 1
ORDER BY month DESC
LIMIT 36;

-- ----------------------------------------------------------------------------
-- 6. A summary of the foreign-key blockers only. Anything above 0 needs a
--    data fix (or an explicit NULL/legacy decision) before S-DB-07 proceeds.
-- ----------------------------------------------------------------------------
SELECT 'fk-blockers' AS section,
       (SELECT count(*) FROM payment_attempts pa
         WHERE pa.wallet_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM wallets w WHERE w.id = pa.wallet_id))
     + (SELECT count(*) FROM payment_attempts pa
         WHERE pa.wallet_gl_account_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM gl_accounts a WHERE a.id = pa.wallet_gl_account_id))
     + (SELECT count(*) FROM reconciliation_items ri
         WHERE ri.gateway_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM gateways g WHERE g.id = ri.gateway_id))
     + (SELECT count(*) FROM gl_shard_repairs r
         WHERE r.actor_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM users u WHERE u.id = r.actor_id))
     + (SELECT count(*) FROM gl_shard_repairs r
         WHERE r.approval_request_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM approval_requests ar WHERE ar.id = r.approval_request_id))
     AS orphan_rows_total,
       'must be 0 before the five plain UUID foreign keys are added' AS note;

COMMIT;
