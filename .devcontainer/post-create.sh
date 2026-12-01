#!/usr/bin/env bash
# Runs once when the Codespace is created. Installs frontend/tooling dependencies, prepares
# databases with `core-rs`, generates local dev mTLS certificates with `pgctl`, and ensures
# Rust toolchain components are installed.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
ROOT="$PWD"

echo "== Waiting for PostgreSQL 18 (${DB_HOST:-db}:${DB_PORT:-5432})"
for _ in $(seq 1 60); do
  pg_isready -h "${DB_HOST:-db}" -p "${DB_PORT:-5432}" >/dev/null 2>&1 && break
  sleep 2
done
pg_isready -h "${DB_HOST:-db}" -p "${DB_PORT:-5432}"

for database in payment_gateway_monolith payment_gateway_monolith_test payment_gateway_sandbox; do
  if ! psql -h "${DB_HOST:-db}" -U postgres -tAc "SELECT 1 FROM pg_database WHERE datname = '${database}'" | grep -q 1; then
    psql -h "${DB_HOST:-db}" -U postgres -c "CREATE DATABASE ${database}" >/dev/null
    echo "created database ${database}"
  fi
done

echo "== Installing JavaScript frontend/test workspace dependencies (frozen lockfiles)"
workspaces=(admin-front merchant-front checkout-front fake-rails-front companion-app uat-studio tests)
printf '%s\n' "${workspaces[@]}" | xargs -P 4 -I{} bash -c 'cd "$1/{}" && bun install --frozen-lockfile >/dev/null 2>&1 && echo "   installed {}" || { echo "   FAILED {} (run bun install in that workspace to see why)" >&2; exit 1; }' _ "$ROOT"

echo "== Preparing the Rust toolchain components"
if command -v rustup >/dev/null 2>&1; then
  rustup component add rustfmt clippy >/dev/null 2>&1 || true
fi

echo "== Building core-rs and pgctl, then migrating test database"
test_url="${POSTGRES_TEST_DATABASE_URL:-postgresql://postgres@db:5432/payment_gateway_monolith_test}"
(cd "$ROOT/backend-rs" && cargo build -p core-rs -p pgctl)
(cd "$ROOT/backend-rs" && DATABASE_URL="$test_url" target/debug/core-rs migrate deploy 2>&1 | tail -5)

echo "== Preparing internal mTLS certificates"
(cd "$ROOT/backend-rs" && [[ -f ../.local/certs/core-back.crt ]] || target/debug/pgctl pki dev)

for portal in admin-front merchant-front checkout-front fake-rails-front; do
  if [[ -f "$portal/.env.example" && ! -f "$portal/.env" ]]; then cp "$portal/.env.example" "$portal/.env"; fi
done

chmod +x scripts/*.sh .devcontainer/*.sh 2>/dev/null || true

echo
echo "Ready. Start the demo stack with:  ./scripts/codespaces-start.sh"
