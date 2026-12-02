#!/usr/bin/env bash
#
# Prepares the PostgreSQL 18 databases the platform uses.
#
# The platform expects a PostgreSQL 18 server. This script does NOT start a
# server: it prepares the role and databases on the server it is pointed at,
# so it works with the system service, a container, or a server started by hand.
#
#   POSTGRES_HOST=127.0.0.1 POSTGRES_PORT=5432 \
#   POSTGRES_ADMIN_USER=postgres POSTGRES_ADMIN_PASSWORD=secret \
#   ./scripts/prepare-databases.sh
#
# The local development / CI server of this repository listens on 55432:
#
#   POSTGRES_PORT=55432 POSTGRES_ADMIN_USER=postgres \
#   ./scripts/prepare-databases.sh
#
# It creates:
#   - the application role                  (default `gateway`)
#   - the application database              (default `payment_gateway_monolith`)
#   - the test database                     (default `payment_gateway_monolith_test`)
# and then applies the committed SQL migrations (`core-rs migrate deploy`, schema v48) to all three databases.
#
# The three databases are separate on purpose: the integration suite rewrites its
# own data and must never touch the application database, and the Sandbox plane
# must never share the Live database.
#
# PostgreSQL 18 is the only supported engine. The former MySQL/MariaDB
# migration history and runtime adapter have been removed.
#
set -euo pipefail

POSTGRES_HOST="${POSTGRES_HOST:-127.0.0.1}"
POSTGRES_PORT="${POSTGRES_PORT:-5432}"
ADMIN_USER="${POSTGRES_ADMIN_USER:-postgres}"
ADMIN_PASSWORD="${POSTGRES_ADMIN_PASSWORD:-}"
APP_USER="${POSTGRES_APP_USER:-gateway}"
APP_PASSWORD="${POSTGRES_APP_PASSWORD:-gateway}"
DATABASE="${POSTGRES_DATABASE:-payment_gateway_monolith}"
TEST_DATABASE="${POSTGRES_TEST_DATABASE:-${DATABASE}_test}"
# v38: the Sandbox plane is a physically separate database in every topology.
SANDBOX_DATABASE="${POSTGRES_SANDBOX_DATABASE:-payment_gateway_sandbox}"
# A development LIVE database may intentionally target the Fake Rails emulator; production never
# does. `FAKE_RAILS_ENABLED` is accepted for older local scripts.
ALLOW_FAKE_RAILS_ON_LIVE="${ALLOW_FAKE_RAILS_ON_LIVE:-${FAKE_RAILS_ENABLED:-false}}"

psql_admin() {
  PGPASSWORD="${ADMIN_PASSWORD}" psql \
    --host="${POSTGRES_HOST}" \
    --port="${POSTGRES_PORT}" \
    --username="${ADMIN_USER}" \
    --dbname=postgres \
    --no-password \
    "$@"
}

echo "Checking the PostgreSQL server at ${POSTGRES_HOST}:${POSTGRES_PORT} ..."
psql_admin -tAc "SELECT version();" >/dev/null

echo "Creating or updating the application role ${APP_USER} ..."
psql_admin -v ON_ERROR_STOP=1 \
  -v role="${APP_USER}" \
  -v password="${APP_PASSWORD}" <<'SQL'
SELECT format('CREATE ROLE %I LOGIN PASSWORD %L', :'role', :'password')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = :'role')
\gexec
SELECT format('ALTER ROLE %I WITH LOGIN PASSWORD %L', :'role', :'password')
\gexec
SQL

for database in "${DATABASE}" "${TEST_DATABASE}" "${SANDBOX_DATABASE}"; do
  echo "Creating the database ${database} ..."
  exists="$(psql_admin -tAc "SELECT 1 FROM pg_database WHERE datname = '${database}'")"
  if [[ "${exists}" != "1" ]]; then
    psql_admin -v ON_ERROR_STOP=1 \
      -v database="${database}" \
      -v owner="${APP_USER}" <<'SQL'
SELECT format('CREATE DATABASE %I OWNER %I', :'database', :'owner')
\gexec
SQL
  fi
done

# v38: stamp each database with its execution plane before the migration
# inserts the single-row system_execution_plane lock. A development
# deployment that intentionally uses the Fake Rails emulator marks its LIVE
# database with app.allow_fake_rails=true; production never does.
stamp_plane() {
  local database="$1"
  local plane="$2"
  local allow_fake="false"
  if [[ "${plane}" == "SANDBOX" || "${ALLOW_FAKE_RAILS_ON_LIVE}" == "true" ]]; then
    allow_fake="true"
  fi
  psql_admin -v ON_ERROR_STOP=1     -v database="${database}"     -v plane="${plane}"     -v allow_fake="${allow_fake}" <<'SQL'
SELECT format('ALTER DATABASE %I SET app.execution_plane = %L', :'database', :'plane')
\gexec
SELECT format('ALTER DATABASE %I SET app.allow_fake_rails = %L', :'database', :'allow_fake')
\gexec
SQL
}

stamp_plane "${DATABASE}" "LIVE"
stamp_plane "${TEST_DATABASE}" "LIVE"
stamp_plane "${SANDBOX_DATABASE}" "SANDBOX"

echo
echo "Applying the PostgreSQL baseline migrations via core-rs ..."
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
BACKEND_RS_DIR="${ROOT_DIR}/backend-rs"
CORE_RS_BIN="${CORE_RS_BIN:-${BACKEND_RS_DIR}/target/release/core-rs}"
if [[ ! -x "${CORE_RS_BIN}" ]]; then
  CORE_RS_BIN="${BACKEND_RS_DIR}/target/debug/core-rs"
fi

run_migrate_deploy() {
  local db_url="$1"
  if [[ -x "${CORE_RS_BIN}" ]]; then
    DATABASE_URL="${db_url}" "${CORE_RS_BIN}" migrate deploy
  else
    (cd "${BACKEND_RS_DIR}" && DATABASE_URL="${db_url}" cargo run -p core-rs --bin core-rs -- migrate deploy)
  fi
}

for database in "${DATABASE}" "${TEST_DATABASE}" "${SANDBOX_DATABASE}"; do
  echo "  migrate deploy -> ${database}"
  run_migrate_deploy "postgresql://${APP_USER}:${APP_PASSWORD}@${POSTGRES_HOST}:${POSTGRES_PORT}/${database}"
done

echo
echo "Databases are ready."
echo "  DATABASE_URL=postgresql://${APP_USER}:${APP_PASSWORD}@${POSTGRES_HOST}:${POSTGRES_PORT}/${DATABASE}"
echo "  POSTGRES_TEST_DATABASE_URL=postgresql://${APP_USER}:${APP_PASSWORD}@${POSTGRES_HOST}:${POSTGRES_PORT}/${TEST_DATABASE}"
echo "  SANDBOX_DATABASE_URL=postgresql://${APP_USER}:${APP_PASSWORD}@${POSTGRES_HOST}:${POSTGRES_PORT}/${SANDBOX_DATABASE}"
echo
echo "Next:"
echo "  cd backend-rs"
echo "  export DATABASE_URL=postgresql://${APP_USER}:${APP_PASSWORD}@${POSTGRES_HOST}:${POSTGRES_PORT}/${DATABASE}"
echo "  export POSTGRES_TEST_DATABASE_URL=postgresql://${APP_USER}:${APP_PASSWORD}@${POSTGRES_HOST}:${POSTGRES_PORT}/${TEST_DATABASE}"
echo "  export SANDBOX_DATABASE_URL=postgresql://${APP_USER}:${APP_PASSWORD}@${POSTGRES_HOST}:${POSTGRES_PORT}/${SANDBOX_DATABASE}"
echo "  cargo run -p pgctl -- pki dev --dir ../.local/certs"
echo "  cargo run -p core-rs -- seed base"
echo "  cargo run -p pgctl -- --config ../pgctl.toml local up --profile full"
echo "  (../scripts/dev-cutover-to-rust.sh start prints the same command; it never starts processes)"
echo "  cargo test --workspace"
