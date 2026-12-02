#!/usr/bin/env bash
#
# Local all-in-one deployment on a development workstation (`backend-rs` + Vite portals).
#
# Provisions PostgreSQL 18 migrations, seeds reference data / dev users / Fake Rails catalog
# with `core-rs`, generates dev mTLS certificates with `pgctl pki dev`, builds the four SPAs,
# and starts the Rust backend stack via `pgctl local up --profile full` + portal previews.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LOCAL="$ROOT/.local"
CERTS="$LOCAL/certs"
SECRETS_FILE="${LOCAL_SECRETS_FILE:-$LOCAL/secrets.env}"
PGCTL_TOML="${PGCTL_CONFIG:-$LOCAL/pgctl.localhost.toml}"
LOGS="$LOCAL/logs"
PIDS="$LOCAL/pids"
umask 077
mkdir -p "$LOCAL/fake-rails-data" "$LOGS" "$PIDS" "$CERTS"

if [[ "${NODE_ENV:-}" == "production" && "${LOCAL_TARGET:-}" != "1" ]]; then
  echo "Refusing to run: NODE_ENV=production is set. Set LOCAL_TARGET=1 to confirm local workstation deployment." >&2
  exit 1
fi

step() { printf '\n\033[1;36m== %s ==\033[0m\n' "$1"; }
command -v openssl >/dev/null 2>&1 || { echo "openssl is required to generate local secrets" >&2; exit 1; }
command -v cargo >/dev/null 2>&1 || { echo "cargo is required to build/run backend-rs" >&2; exit 1; }
command -v bun >/dev/null 2>&1 || { echo "bun is required to build/serve portals" >&2; exit 1; }

if [[ -f "$SECRETS_FILE" ]]; then
  chmod 600 "$SECRETS_FILE"
  # shellcheck disable=SC1090
  . "$SECRETS_FILE"
fi
gen_secret() { openssl rand -hex 24 | cut -c1-40; }
gen_password() { printf 'Dp1-%s' "$(openssl rand -hex 16)"; }
ensure_secret() {
  local name="$1"
  if [[ -z "${!name:-}" ]]; then
    local value
    if [[ "$name" == "DEV_PASSWORD" || "$name" == "FAKE_RAILS_ADMIN_PASSWORD" ]]; then value="$(gen_password)"
    elif [[ "$name" == "OBJECT_STORAGE_KEK_KEYRING" ]]; then value="v1:$(openssl rand -hex 32)"
    else value="$(gen_secret)"; fi
    printf -v "$name" '%s' "$value"
    printf '%s=%q\n' "$name" "$value" >> "$SECRETS_FILE"
    chmod 600 "$SECRETS_FILE"
  fi
}
touch "$SECRETS_FILE"; chmod 600 "$SECRETS_FILE"
for s in KMS_MASTER_KEY OBJECT_STORAGE_KEK_KEYRING DEV_PASSWORD FAKE_RAILS_ADMIN_PASSWORD FAKE_RAILS_JWT_SECRET FAKE_RAILS_SEEDER_TOKEN FAKE_RAILS_CONTROL_TOKEN; do
  ensure_secret "$s"
done

DB_HOST="${DB_HOST:-127.0.0.1}"
DB_PORT="${DB_PORT:-5432}"
DB_USER="${DB_USER:-postgres}"
DB_NAME="${DB_NAME:-payment_gateway_monolith}"
if [[ -z "${DATABASE_URL:-}" ]]; then
  if [[ -n "${DB_PASSWORD:-}" ]]; then
    DATABASE_URL="postgresql://${DB_USER}:${DB_PASSWORD}@${DB_HOST}:${DB_PORT}/${DB_NAME}"
  else
    DATABASE_URL="postgresql://${DB_USER}@${DB_HOST}:${DB_PORT}/${DB_NAME}"
  fi
fi
export DATABASE_URL
grep -q '^DATABASE_URL=' "$SECRETS_FILE" || printf 'DATABASE_URL=%q\n' "$DATABASE_URL" >> "$SECRETS_FILE"

step "Building Rust workspace binaries"
(cd "$ROOT/backend-rs" && cargo build --release -p core-rs -p admin-edge -p merchant-edge -p checkout-edge -p fake-rails-rs -p object-storage-daemon-rs -p pgctl)
CORE_BIN="$ROOT/backend-rs/target/release/core-rs"
PGCTL_BIN="$ROOT/backend-rs/target/release/pgctl"

step "Preparing dev mTLS certificates & database"
[[ -f "$CERTS/core-back.crt" ]] || "$PGCTL_BIN" pki dev --dir "$CERTS"
"$CORE_BIN" migrate deploy
KMS_MASTER_KEY="$KMS_MASTER_KEY" "$CORE_BIN" seed base
DEV_MERCHANT_UNSCOPED=true "$CORE_BIN" admin dev-users --password "$DEV_PASSWORD"
KMS_MASTER_KEY="$KMS_MASTER_KEY" FAKE_RAILS_SEEDER_TOKEN="$FAKE_RAILS_SEEDER_TOKEN" FAKE_RAILS_PUBLIC_BASE_URL="http://127.0.0.1:4104" FAKE_RAILS_ALLOWED_HOSTS="127.0.0.1,localhost" "$CORE_BIN" seed fake-rails

step "Building frontend portals"
for portal in admin-front merchant-front checkout-front fake-rails-front; do
  [[ -d "$ROOT/$portal/node_modules" ]] || (cd "$ROOT/$portal" && bun install --frozen-lockfile >/dev/null)
  [[ -f "$ROOT/$portal/.env" || ! -f "$ROOT/$portal/.env.example" ]] || cp "$ROOT/$portal/.env.example" "$ROOT/$portal/.env"
  (cd "$ROOT/$portal" && bun run build >> "$LOGS/build-$portal.log" 2>&1)
done

start_portal() {
  local name="$1" port="$2" api="$3"
  local pidfile="$PIDS/$name.pid"
  if [[ -f "$pidfile" ]] && kill -0 "$(cat "$pidfile")" 2>/dev/null; then
    kill -TERM "$(cat "$pidfile")" 2>/dev/null || true
  fi
  (
    cd "$ROOT/$name"
    env -u DATABASE_URL -u KMS_MASTER_KEY -u OBJECT_STORAGE_KEK_KEYRING \
      NODE_ENV=production VITE_API_URL="http://127.0.0.1:$api" VITE_FAKE_RAILS_API="http://127.0.0.1:$api" \
      nohup bun run preview -- --port "$port" --strictPort --host 127.0.0.1 >> "$LOGS/$name.log" 2>&1 < /dev/null &
    echo $! > "$pidfile"
  )
}

start_portal admin-front 5101 4101
start_portal merchant-front 5102 4102
start_portal checkout-front 5103 4103
start_portal fake-rails-front 5104 4104

if [[ ! -f "$PGCTL_TOML" ]]; then
  cp "$ROOT/backend-rs/pgctl.dev.toml.example" "$PGCTL_TOML"
  chmod 600 "$PGCTL_TOML"
fi

step "Starting Rust backends via pgctl local up"
echo "Admin portal      http://127.0.0.1:5101"
echo "Merchant portal   http://127.0.0.1:5102"
echo "Checkout portal   http://127.0.0.1:5103/pay/<linkKey>"
echo "Fake Rails portal http://127.0.0.1:5104  (user tester_admin; secrets in $SECRETS_FILE)"
exec env PGCTL_SECRETS_FILE="$SECRETS_FILE" "$PGCTL_BIN" local up --profile full --config "$PGCTL_TOML"
