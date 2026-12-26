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

require_arg() {
  if [[ "$2" -lt 2 ]]; then
    echo "ERROR: option $1 requires a value" >&2
    exit 2
  fi
}

require_uint() {
  if [[ ! "$2" =~ ^[0-9]+$ ]]; then
    echo "ERROR: $1 must be a non-negative integer" >&2
    exit 2
  fi
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --database-url) require_arg "$1" "$#"; DB_URL="$2"; shift 2 ;;
    --budget) require_arg "$1" "$#"; BUDGET="$2"; shift 2 ;;
    --min-calls) require_arg "$1" "$#"; MIN_CALLS="$2"; shift 2 ;;
    --allowlist) require_arg "$1" "$#"; ALLOWLIST="$2"; shift 2 ;;
    --reset) DO_RESET=1; shift ;;
    --snapshot) DO_SNAPSHOT=1; shift ;;
    --wal-start-lsn) require_arg "$1" "$#"; WAL_START_LSN="$2"; shift 2 ;;
    --xact-start) require_arg "$1" "$#"; XACT_START="$2"; shift 2 ;;
    --payments) require_arg "$1" "$#"; PAYMENTS="$2"; shift 2 ;;
    --max-wal-bytes-per-payment) require_arg "$1" "$#"; MAX_WAL_PER_PAYMENT="$2"; shift 2 ;;
    -h|--help) sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
  esac
done

if [[ -z "$DB_URL" ]]; then
  echo "ERROR: --database-url or DATABASE_URL is required" >&2
  exit 2
fi

require_uint "--budget" "$BUDGET"
require_uint "--min-calls" "$MIN_CALLS"
if [[ -n "$PAYMENTS" ]]; then
  require_uint "--payments" "$PAYMENTS"
fi
if [[ -n "$XACT_START" ]]; then
  require_uint "--xact-start" "$XACT_START"
fi
if [[ -n "$MAX_WAL_PER_PAYMENT" && ! "$MAX_WAL_PER_PAYMENT" =~ ^[0-9]+(\.[0-9]+)?$ ]]; then
  echo "ERROR: --max-wal-bytes-per-payment must be a non-negative number" >&2
  exit 2
fi
if [[ -n "$WAL_START_LSN" && ! "$WAL_START_LSN" =~ ^[0-9A-Fa-f]+/[0-9A-Fa-f]+$ ]]; then
  echo "ERROR: --wal-start-lsn must match <hex>/<hex>" >&2
  exit 2
fi

# Parse DB_URL via env (never argv) into libpq PG* environment variables so credentials
# are never exposed in /proc/<pid>/cmdline when invoking psql.
PG_ENV_ARGS=()
while IFS= read -r -d '' kv; do
  PG_ENV_ARGS+=("$kv")
done < <(PGW_DB_URL="$DB_URL" python3 - <<'PY'
import os
import shlex
import sys
from urllib.parse import parse_qsl, unquote, urlsplit

ENV_MAP = {
    "host": "PGHOST",
    "hostaddr": "PGHOSTADDR",
    "port": "PGPORT",
    "user": "PGUSER",
    "password": "PGPASSWORD",
    "dbname": "PGDATABASE",
    "sslmode": "PGSSLMODE",
    "sslrootcert": "PGSSLROOTCERT",
    "sslcert": "PGSSLCERT",
    "sslkey": "PGSSLKEY",
    "sslcrl": "PGSSLCRL",
    "options": "PGOPTIONS",
    "application_name": "PGAPPNAME",
    "connect_timeout": "PGCONNECT_TIMEOUT",
    "target_session_attrs": "PGTARGETSESSIONATTRS",
}

url = os.environ["PGW_DB_URL"]
out = {}
if url.startswith(("postgres://", "postgresql://")):
    parts = urlsplit(url)
    if parts.hostname:
        out["PGHOST"] = parts.hostname
    if parts.port is not None:
        out["PGPORT"] = str(parts.port)
    if parts.username is not None:
        out["PGUSER"] = unquote(parts.username)
    if parts.password is not None:
        out["PGPASSWORD"] = unquote(parts.password)
    db = unquote(parts.path.lstrip("/"))
    if db:
        out["PGDATABASE"] = db
    for k, v in parse_qsl(parts.query, keep_blank_values=True):
        env_key = ENV_MAP.get(k)
        if not env_key:
            sys.stderr.write(f"ERROR: unsupported DATABASE_URL parameter: {k}\n")
            sys.exit(2)
        out[env_key] = v
else:
    for token in shlex.split(url):
        if "=" not in token:
            sys.stderr.write("ERROR: unsupported DATABASE_URL format\n")
            sys.exit(2)
        k, v = token.split("=", 1)
        env_key = ENV_MAP.get(k)
        if not env_key:
            sys.stderr.write(f"ERROR: unsupported DATABASE_URL parameter: {k}\n")
            sys.exit(2)
        out[env_key] = v

for k, v in out.items():
    sys.stdout.buffer.write(f"{k}={v}\0".encode("utf-8"))
PY
)
unset DB_URL

psql_run() {
  (
    local kv
    for kv in "${PG_ENV_ARGS[@]+"${PG_ENV_ARGS[@]}"}"; do
      export "$kv"
    done
    exec psql --no-password -v ON_ERROR_STOP=1 "$@"
  )
}

if [[ "$DO_RESET" -eq 1 ]]; then
  psql_run -Atq >/dev/null <<'SQL'
SELECT pg_stat_statements_reset();
SQL
  echo "pg_stat_statements reset."
  exit 0
fi

if [[ "$DO_SNAPSHOT" -eq 1 ]]; then
  psql_run -AtF' ' <<'SQL'
SELECT pg_current_wal_lsn()::text, xact_commit
FROM pg_stat_database
WHERE datname = current_database();
SQL
  exit 0
fi

FAILED=0

if [[ -n "$WAL_START_LSN" && -n "$PAYMENTS" && "$PAYMENTS" -gt 0 ]]; then
  DELTA_LINE=$(psql_run -AtF' ' -v wal_start_lsn="$WAL_START_LSN" <<'SQL'
SELECT pg_wal_lsn_diff(pg_current_wal_lsn(), :'wal_start_lsn'::pg_lsn)::bigint,
       xact_commit
FROM pg_stat_database
WHERE datname = current_database();
SQL
  )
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
psql_run -v min_calls="$MIN_CALLS" <<'SQL'
SELECT calls,
       (shared_blks_hit + shared_blks_read) / calls AS buffers_per_call,
       left(regexp_replace(query, E'[\n\r\t ]+', ' ', 'g'), 160) AS query
FROM pg_stat_statements
WHERE calls > :min_calls
ORDER BY 2 DESC
LIMIT 20;
SQL

VIOLATIONS=$(psql_run -AtF $'\t' -v min_calls="$MIN_CALLS" -v budget="$BUDGET" -v allowlist="$ALLOWLIST" <<'SQL'
SELECT calls,
       (shared_blks_hit + shared_blks_read) / calls AS buffers_per_call,
       left(regexp_replace(query, E'[\n\r\t ]+', ' ', 'g'), 160) AS query
FROM pg_stat_statements
WHERE calls > :min_calls
  AND (shared_blks_hit + shared_blks_read) / calls > :budget
  AND query !~ :'allowlist'
ORDER BY 2 DESC;
SQL
)

if [[ -n "$VIOLATIONS" ]]; then
  echo "FAIL: statements exceeding ${BUDGET} buffers/call budget:" >&2
  echo "$VIOLATIONS" >&2
  FAILED=1
else
  echo "OK: no non-allowlisted statements exceed ${BUDGET} buffers/call."
fi

exit "$FAILED"
