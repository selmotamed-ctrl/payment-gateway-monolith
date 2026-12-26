#!/usr/bin/env bash
# Provision an isolated scratch PostgreSQL 18 + Redis for UAT build gates.
# Usage:
#   bash design/16-uat-redesign/build/gates/test-env.sh setup    # start, migrate, write /tmp/opencode/uat-test-env/env.sh
#   source /tmp/opencode/uat-test-env/env.sh
#   bash design/16-uat-redesign/build/gates/test-env.sh teardown # stop and remove
# No secrets are used: loopback trust auth for the throwaway postgres cluster.
set -euo pipefail

STATE_DIR="${UAT_TEST_ENV_DIR:-/tmp/opencode/uat-test-env}"
PGDATA="$STATE_DIR/pg"
PGLOG="$STATE_DIR/postgres.log"
SOCKDIR="$STATE_DIR/run"
ENV_FILE="$STATE_DIR/env.sh"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../../" && pwd)"

pg_bin() {
  local name="$1"
  if [ -x "/usr/lib/postgresql/18/bin/$name" ]; then
    echo "/usr/lib/postgresql/18/bin/$name"
  elif command -v "$name" >/dev/null 2>&1; then
    command -v "$name"
  else
    echo ""
  fi
}

free_port() {
  python3 - <<'PY'
import socket
s = socket.socket()
s.bind(("127.0.0.1", 0))
print(s.getsockname()[1])
s.close()
PY
}

teardown() {
  local pg_ctl_bin
  pg_ctl_bin="$(pg_bin pg_ctl)"
  if [ -n "$pg_ctl_bin" ] && [ -d "$PGDATA" ] && "$pg_ctl_bin" -D "$PGDATA" status >/dev/null 2>&1; then
    "$pg_ctl_bin" -D "$PGDATA" -m immediate stop >/dev/null 2>&1 || true
  fi
  if [ -f "$STATE_DIR/redis.pid" ]; then
    kill "$(cat "$STATE_DIR/redis.pid")" >/dev/null 2>&1 || true
  fi
  rm -rf "$STATE_DIR"
}

setup() {
  local initdb_bin pg_ctl_bin createdb_bin psql_bin redis_bin redis_cli_bin
  initdb_bin="$(pg_bin initdb)"
  pg_ctl_bin="$(pg_bin pg_ctl)"
  createdb_bin="$(pg_bin createdb)"
  psql_bin="$(pg_bin psql)"
  redis_bin="$(command -v redis-server || true)"
  redis_cli_bin="$(command -v redis-cli || true)"
  if [ -z "$initdb_bin" ] || [ -z "$pg_ctl_bin" ] || [ -z "$createdb_bin" ] || [ -z "$psql_bin" ]; then
    echo "[INPUT_REQUIRED] test PostgreSQL 18 binaries unavailable (need initdb/pg_ctl/createdb/psql)" >&2
    exit 2
  fi
  if [ -z "$redis_bin" ] || [ -z "$redis_cli_bin" ]; then
    echo "[INPUT_REQUIRED] test Redis unavailable (need redis-server/redis-cli)" >&2
    exit 2
  fi
  if [ -d "$STATE_DIR" ]; then
    teardown
  fi
  mkdir -p "$STATE_DIR" "$SOCKDIR"
  chmod 700 "$STATE_DIR" "$SOCKDIR"
  local pgport redisport
  pgport="$(free_port)"
  redisport="$(free_port)"

  "$initdb_bin" -D "$PGDATA" -U postgres -A trust --encoding=UTF8 --locale=C >/dev/null
  # The merchant export statistics test needs pg_stat_statements loaded at server start.
  printf "shared_preload_libraries = 'pg_stat_statements'\n" >> "$PGDATA/postgresql.conf"
  "$pg_ctl_bin" -D "$PGDATA" -l "$PGLOG" \
    -o "-h 127.0.0.1 -p $pgport -k $SOCKDIR -c fsync=on -c synchronous_commit=on -c listen_addresses=127.0.0.1" \
    start >/dev/null
  PGPASSWORD= "$psql_bin" -h 127.0.0.1 -p "$pgport" -U postgres -d postgres -v ON_ERROR_STOP=1 -tAc "CREATE DATABASE uat_test;" >/dev/null
  PGPASSWORD= "$psql_bin" -h 127.0.0.1 -p "$pgport" -U postgres -d postgres -v ON_ERROR_STOP=1 -tAc "CREATE DATABASE uat_audit_test;" >/dev/null
  PGPASSWORD= "$psql_bin" -h 127.0.0.1 -p "$pgport" -U postgres -d postgres -v ON_ERROR_STOP=1 -tAc "CREATE DATABASE uat_log_test;" >/dev/null

  "$redis_bin" --bind 127.0.0.1 --port "$redisport" --daemonize yes \
    --dir "$STATE_DIR" --dbfilename redis.rdb --save "" --appendonly no \
    --pidfile "$STATE_DIR/redis.pid" --logfile "$STATE_DIR/redis.log" >/dev/null
  local ready=0
  for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do
    if "$redis_cli_bin" -h 127.0.0.1 -p "$redisport" ping >/dev/null 2>&1; then ready=1; break; fi
    sleep 0.2
  done
  if [ "$ready" -ne 1 ]; then
    echo "test Redis did not become ready on port $redisport" >&2
    exit 2
  fi

  local db_url="postgresql://postgres@127.0.0.1:${pgport}/uat_test"
  local audit_url="postgresql://postgres@127.0.0.1:${pgport}/uat_audit_test"
  local log_url="postgresql://postgres@127.0.0.1:${pgport}/uat_log_test"
  local redis_url="redis://127.0.0.1:${redisport}"

  (
    cd "$REPO_ROOT/backend-rs"
    DATABASE_URL="$db_url" cargo run -q -p core-rs -- migrate deploy
    DATABASE_URL="$db_url" AUDIT_DATABASE_URL="$audit_url" LOG_DATABASE_URL="$log_url" \
      cargo run -q -p core-rs -- migrate audit deploy
    DATABASE_URL="$db_url" AUDIT_DATABASE_URL="$audit_url" LOG_DATABASE_URL="$log_url" \
      cargo run -q -p core-rs -- migrate log deploy
  )

  cat >"$ENV_FILE" <<EOF
export DATABASE_URL="$db_url"
export PG_TEST_DATABASE_URL="$db_url"
export AUDIT_DATABASE_URL="$audit_url"
export LOG_DATABASE_URL="$log_url"
export STORAGE_TEST_REDIS_URL="$redis_url"
export REQUIRE_DB_TESTS=1
export SCHEMA_GATE_DB_TESTS=1
export EXECUTION_PLANE=LIVE
export UAT_TEST_PG_PORT="$pgport"
export UAT_TEST_REDIS_PORT="$redisport"
EOF
  chmod 600 "$ENV_FILE"
  echo "UAT test environment ready: $ENV_FILE (PostgreSQL port $pgport, Redis port $redisport)"
  echo "Run: source $ENV_FILE"
}

case "${1:-setup}" in
  setup) setup ;;
  teardown) teardown ;;
  *) echo "usage: $0 setup|teardown" >&2; exit 2 ;;
esac
