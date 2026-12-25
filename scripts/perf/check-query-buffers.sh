#!/usr/bin/env bash
# §6 performance guard: fail when hot-path pg_stat_statements queries exceed a buffers/call budget,
# and optionally report/gate WAL bytes and commits per payment.
#
# Usage:
#   scripts/perf/check-query-buffers.sh --database-url "$DATABASE_URL" [options]
#
# Options:
#   --database-url URL                PostgreSQL URL (or set DATABASE_URL)
#   --budget N                        Max allowed (shared_blks_hit + shared_blks_read) / calls (default: 100)
#   --min-calls N                     Only check statements with calls > N (default: 100)
#   --allowlist REGEX                 POSIX ERE of query text prefixes/patterns allowed above budget
#                                     (default matches only known bulk/batch/maintenance statements)
#   --reset                           Reset pg_stat_statements and exit
#   --snapshot                        Print "WAL_LSN XACT_COMMIT" for before/after delta checks and exit
#   --wal-start-lsn LSN               Starting LSN from --snapshot
#   --xact-start N                    Starting xact_commit from --snapshot
#   --payments N                      Number of completed payments for per-payment WAL/commit math
#   --max-wal-bytes-per-payment N     Fail if WAL bytes / payments exceeds N
#   -h, --help                        Show this help

set -euo pipefail

DB_URL="${DATABASE_URL:-}"
BUDGET=100
MIN_CALLS=100
ALLOWLIST='^(COPY |VACUUM |ANALYZE |CREATE INDEX |REINDEX |INSERT INTO pg_bench|DO \$\$)'
DO_RESET=0
DO_SNAPSHOT=0
WAL_START_LSN=""
XACT_START=""
PAYMENTS=""
MAX_WAL_PER_PAYMENT=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --database-url) DB_URL="$2"; shift 2 ;;
    --budget) BUDGET="$2"; shift 2 ;;
    --min-calls) MIN_CALLS="$2"; shift 2 ;;
    --allowlist) ALLOWLIST="$2"; shift 2 ;;
    --reset) DO_RESET=1; shift ;;
    --snapshot) DO_SNAPSHOT=1; shift ;;
    --wal-start-lsn) WAL_START_LSN="$2"; shift 2 ;;
    --xact-start) XACT_START="$2"; shift 2 ;;
    --payments) PAYMENTS="$2"; shift 2 ;;
    --max-wal-bytes-per-payment) MAX_WAL_PER_PAYMENT="$2"; shift 2 ;;
    -h|--help) sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

if [[ -z "$DB_URL" ]]; then
  echo "ERROR: --database-url or DATABASE_URL is required" >&2
  exit 2
fi

if [[ "$DO_RESET" -eq 1 ]]; then
  psql -v ON_ERROR_STOP=1 -Atqc "SELECT pg_stat_statements_reset();" "$DB_URL" >/dev/null
  echo "pg_stat_statements reset."
  exit 0
fi

if [[ "$DO_SNAPSHOT" -eq 1 ]]; then
  psql -v ON_ERROR_STOP=1 -AtF' ' -c \
    "SELECT pg_current_wal_lsn()::text, xact_commit FROM pg_stat_database WHERE datname = current_database();" \
    "$DB_URL"
  exit 0
fi

FAILED=0

if [[ -n "$WAL_START_LSN" && -n "$PAYMENTS" && "$PAYMENTS" -gt 0 ]]; then
  DELTA_LINE=$(psql -v ON_ERROR_STOP=1 -AtF' ' -c \
    "SELECT pg_wal_lsn_diff(pg_current_wal_lsn(), '$WAL_START_LSN'::pg_lsn)::bigint, xact_commit FROM pg_stat_database WHERE datname = current_database();" \
    "$DB_URL")
  read -r WAL_BYTES XACT_END <<<"$DELTA_LINE"
  WAL_PER_PAYMENT=$(awk -v w="$WAL_BYTES" -v p="$PAYMENTS" 'BEGIN { printf "%.1f", w / p }')
  echo "WAL delta: ${WAL_BYTES} bytes across ${PAYMENTS} payments (${WAL_PER_PAYMENT} bytes/payment)"
  if [[ -n "$XACT_START" ]]; then
    XACT_DELTA=$((XACT_END - XACT_START))
    COMMITS_PER_PAYMENT=$(awk -v c="$XACT_DELTA" -v p="$PAYMENTS" 'BEGIN { printf "%.2f", c / p }')
    echo "Commits delta: ${XACT_DELTA} commits across ${PAYMENTS} payments (${COMMITS_PER_PAYMENT} commits/payment)"
  fi
  if [[ -n "$MAX_WAL_PER_PAYMENT" ]]; then
    EXCEEDED=$(awk -v actual="$WAL_PER_PAYMENT" -v max="$MAX_WAL_PER_PAYMENT" 'BEGIN { print (actual > max) ? 1 : 0 }')
    if [[ "$EXCEEDED" -eq 1 ]]; then
      echo "FAIL: WAL bytes/payment (${WAL_PER_PAYMENT}) exceeds budget (${MAX_WAL_PER_PAYMENT})" >&2
      FAILED=1
    fi
  fi
fi

echo "=== Top 20 pg_stat_statements (calls > ${MIN_CALLS}, budget <= ${BUDGET} buffers/call) ==="
psql -v ON_ERROR_STOP=1 "$DB_URL" -c "
SELECT calls,
       (shared_blks_hit + shared_blks_read) / calls AS buffers_per_call,
       left(regexp_replace(query, E'[\\n\\r\\t ]+', ' ', 'g'), 160) AS query
FROM pg_stat_statements
WHERE calls > ${MIN_CALLS}
ORDER BY 2 DESC
LIMIT 20;
"

VIOLATIONS=$(psql -v ON_ERROR_STOP=1 -AtF $'\t' "$DB_URL" -c "
SELECT calls,
       (shared_blks_hit + shared_blks_read) / calls AS buffers_per_call,
       left(regexp_replace(query, E'[\\n\\r\\t ]+', ' ', 'g'), 160) AS query
FROM pg_stat_statements
WHERE calls > ${MIN_CALLS}
  AND (shared_blks_hit + shared_blks_read) / calls > ${BUDGET}
  AND query !~ '${ALLOWLIST}'
ORDER BY 2 DESC;
")

if [[ -n "$VIOLATIONS" ]]; then
  echo "FAIL: statements exceeding ${BUDGET} buffers/call budget:" >&2
  echo "$VIOLATIONS" >&2
  FAILED=1
else
  echo "OK: no non-allowlisted statements exceed ${BUDGET} buffers/call."
fi

exit "$FAILED"
