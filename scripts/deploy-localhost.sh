#!/usr/bin/env bash
#
# Local all-in-one deployment on a development workstation (`backend-rs` + Vite portals).
#
# Provisions PostgreSQL 18 migrations, seeds reference data / dev users / Fake Rails catalog
# with `core-rs`, generates dev mTLS certificates with `pgctl pki dev`, builds the four SPAs,
# and starts the Rust backend stack via `pgctl local up --profile full` + portal previews.
# Usage: ./scripts/deploy-localhost.sh [--fast] [--reseed]
#
# `--fast` builds the backend with `[profile.fast-deploy]` (target/fast-deploy) and the portals
# with `bun run build:fast` (no `vue-tsc`, unminified Vite), and launches `pgctl local up`
# against those binaries. `--reseed` forces the base/dev/Fake Rails seeds even when the local
# `.seeded` marker exists.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LOCAL="$ROOT/.local"
CERTS="$LOCAL/certs"
SECRETS_FILE="${LOCAL_SECRETS_FILE:-$LOCAL/secrets.env}"
PGCTL_TOML="${PGCTL_CONFIG:-$LOCAL/pgctl.localhost.toml}"
LOGS="$LOCAL/logs"
PIDS="$LOCAL/pids"
SEED_MARKER="$LOCAL/.seeded"
FAST=0
RESEED=0
for arg in "$@"; do
  case "$arg" in
    --fast) FAST=1 ;;
    --reseed) RESEED=1 ;;
    -h|--help)
      echo "usage: $0 [--fast] [--reseed]" >&2
      exit 0
      ;;
    *)
      echo "unknown argument: $arg" >&2
      echo "usage: $0 [--fast] [--reseed]" >&2
      exit 2
      ;;
  esac
done
umask 077
mkdir -p "$LOCAL/fake-rails-data" "$LOGS" "$PIDS" "$CERTS"

if [[ "${NODE_ENV:-}" == "production" && "${LOCAL_TARGET:-}" != "1" ]]; then
  echo "Refusing to run: NODE_ENV=production is set. Set LOCAL_TARGET=1 to confirm local workstation deployment." >&2
  exit 1
fi

step() { printf '\n\033[1;36m== %s ==\033[0m\n' "$1"; }
SEED_FAKE_RAILS_PID=""
cleanup_seed_fake_rails() {
  if [[ -n "${SEED_FAKE_RAILS_PID:-}" ]]; then
    local pid="$SEED_FAKE_RAILS_PID"
    SEED_FAKE_RAILS_PID=""
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    local _i
    for _i in $(seq 1 40); do
      curl -fsS --max-time 1 "http://127.0.0.1:${FAKE_RAILS_BACK_PORT:-4104}/health" >/dev/null 2>&1 || break
      sleep 0.25
    done
  fi
}
trap cleanup_seed_fake_rails EXIT
command -v openssl >/dev/null 2>&1 || { echo "openssl is required to generate local secrets" >&2; exit 1; }
FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH="${FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH:-$LOCAL/fake-rails-data/webhook-rsa-private-key.pem}"
export FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH
if [[ ! -s "$FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH" ]]; then
  install -d -m 0700 "$(dirname "$FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH")"
  openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 \
    -out "$FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH"
  chmod 600 "$FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH"
fi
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
    elif [[ "$name" == "KMS_KEYS_JSON" ]]; then value="{\"credential-set\":\"$(openssl rand -base64 32 | tr -d '\n')\"}"
    elif [[ "$name" == "FAKE_RAILS_PROVIDER_API_KEY" ]]; then value="frk_$(gen_secret | cut -c1-24)"
    else value="$(gen_secret)"; fi
    printf -v "$name" '%s' "$value"
    if [[ "$name" == "KMS_KEYS_JSON" ]]; then
      printf "%s='%s'\n" "$name" "$value" >> "$SECRETS_FILE"
    else
      printf '%s=%q\n' "$name" "$value" >> "$SECRETS_FILE"
    fi
    chmod 600 "$SECRETS_FILE"
  fi
}
touch "$SECRETS_FILE"; chmod 600 "$SECRETS_FILE"
for s in KMS_MASTER_KEY KMS_KEYS_JSON OBJECT_STORAGE_KEK_KEYRING DEV_PASSWORD FAKE_RAILS_ADMIN_PASSWORD FAKE_RAILS_JWT_SECRET FAKE_RAILS_SEEDER_TOKEN FAKE_RAILS_CONTROL_TOKEN FAKE_RAILS_DB_PASSWORD FAKE_RAILS_PROVIDER_API_KEY FAKE_RAILS_PROVIDER_API_SECRET; do
  ensure_secret "$s"
done

validate_pg_ident() {
  [[ "$1" =~ ^[A-Za-z0-9_]+$ ]] || { echo "invalid PostgreSQL identifier '$1' (only letters, digits and underscore are allowed)" >&2; exit 1; }
}
DB_HOST="${DB_HOST:-127.0.0.1}"
DB_PORT="${DB_PORT:-5432}"
DB_USER="${DB_USER:-postgres}"
DB_NAME="${DB_NAME:-payment_gateway_monolith}"
SANDBOX_DB_NAME="${SANDBOX_DB_NAME:-${DB_NAME}_sandbox}"
FAKE_RAILS_DB_NAME="${FAKE_RAILS_DB_NAME:-payment_gateway_fake_rails}"
FAKE_RAILS_DB_USER="${FAKE_RAILS_DB_USER:-gw_fake_rails}"
validate_pg_ident "$DB_NAME"
validate_pg_ident "$SANDBOX_DB_NAME"
validate_pg_ident "$FAKE_RAILS_DB_NAME"
validate_pg_ident "$FAKE_RAILS_DB_USER"
if [[ -z "${DATABASE_URL:-}" ]]; then
  if [[ -n "${DB_PASSWORD:-}" ]]; then
    DATABASE_URL="postgresql://${DB_USER}:${DB_PASSWORD}@${DB_HOST}:${DB_PORT}/${DB_NAME}"
  else
    DATABASE_URL="postgresql://${DB_USER}@${DB_HOST}:${DB_PORT}/${DB_NAME}"
  fi
fi
export DATABASE_URL
grep -q '^DATABASE_URL=' "$SECRETS_FILE" || printf 'DATABASE_URL=%q\n' "$DATABASE_URL" >> "$SECRETS_FILE"
# The Sandbox execution plane is permanent; derive its database URL from the Live base URL.
if [[ -z "${SANDBOX_DATABASE_URL:-}" ]]; then
  if [[ -n "${DB_PASSWORD:-}" ]]; then
    SANDBOX_DATABASE_URL="postgresql://${DB_USER}:${DB_PASSWORD}@${DB_HOST}:${DB_PORT}/${SANDBOX_DB_NAME}"
  else
    SANDBOX_DATABASE_URL="postgresql://${DB_USER}@${DB_HOST}:${DB_PORT}/${SANDBOX_DB_NAME}"
  fi
fi
export SANDBOX_DATABASE_URL
export SANDBOX_DB_NAME
if [[ "$SANDBOX_DATABASE_URL" == *"options="* ]]; then
  SANDBOX_MIGRATE_URL="$SANDBOX_DATABASE_URL"
elif [[ "$SANDBOX_DATABASE_URL" == *"?"* ]]; then
  SANDBOX_MIGRATE_URL="${SANDBOX_DATABASE_URL}&options=-c%20app.execution_plane%3DSANDBOX"
else
  SANDBOX_MIGRATE_URL="${SANDBOX_DATABASE_URL}?options=-c%20app.execution_plane%3DSANDBOX"
fi
export SANDBOX_MIGRATE_URL

step "Building Rust workspace binaries"
if [[ "$FAST" = "1" ]]; then
  if [[ -f "$ROOT/scripts/adaptive-cargo-env.sh" ]]; then
    eval "$(PGCTL_BUILD_PROFILE=fast-deploy bash "$ROOT/scripts/adaptive-cargo-env.sh")"
  fi
  (cd "$ROOT/backend-rs" && cargo build --profile fast-deploy -p core-rs -p admin-edge -p merchant-edge -p checkout-edge -p fake-rails-rs -p object-storage-daemon-rs -p backup-daemon-rs -p wal-fetch -p pgctl)
  BIN_DIR="$ROOT/backend-rs/target/fast-deploy"
else
  # Release builds can OOM a small workstation; reuse the shared adaptive sizing helper.
  if [[ -f "$ROOT/scripts/adaptive-cargo-env.sh" ]]; then
    eval "$(bash "$ROOT/scripts/adaptive-cargo-env.sh")"
  fi
  (cd "$ROOT/backend-rs" && cargo build --release -p core-rs -p admin-edge -p merchant-edge -p checkout-edge -p fake-rails-rs -p object-storage-daemon-rs -p backup-daemon-rs -p wal-fetch -p pgctl)
  BIN_DIR="$ROOT/backend-rs/target/release"
fi
CORE_BIN="$BIN_DIR/core-rs"
PGCTL_BIN="$BIN_DIR/pgctl"

step "Preparing dev mTLS certificates & databases"
[[ -f "$CERTS/core-back.crt" ]] || "$PGCTL_BIN" pki dev --dir "$CERTS"
# The Sandbox and Fake Rails databases are mandatory. Create/update them in one psql session
# using psql variables and format(%I/%L) on stdin (no SQL interpolation or argv passwords).
if command -v psql >/dev/null 2>&1; then
  PGPASSWORD="${DB_PASSWORD:-}" psql --host="$DB_HOST" --port="$DB_PORT" --username="$DB_USER" --dbname=postgres --no-password \
    -v ON_ERROR_STOP=1 \
    -v sandbox_db="$SANDBOX_DB_NAME" \
    -v fake_role="$FAKE_RAILS_DB_USER" \
    -v fake_password="$FAKE_RAILS_DB_PASSWORD" \
    -v fake_db="$FAKE_RAILS_DB_NAME" >/dev/null <<'SQL'
SELECT format('CREATE DATABASE %I', :'sandbox_db')
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = :'sandbox_db')
\gexec
SELECT format('CREATE ROLE %I LOGIN PASSWORD %L', :'fake_role', :'fake_password')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = :'fake_role')
\gexec
SELECT format('ALTER ROLE %I WITH LOGIN PASSWORD %L', :'fake_role', :'fake_password')
\gexec
SELECT format('CREATE DATABASE %I OWNER %I', :'fake_db', :'fake_role')
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = :'fake_db')
\gexec
SQL
fi
"$CORE_BIN" migrate deploy
DATABASE_URL="$SANDBOX_MIGRATE_URL" "$CORE_BIN" migrate deploy
FAKE_RAILS_DATABASE_URL="postgresql://${FAKE_RAILS_DB_USER}:${FAKE_RAILS_DB_PASSWORD}@${DB_HOST}:${DB_PORT}/${FAKE_RAILS_DB_NAME}"
if [[ -x "$BIN_DIR/fake-rails-rs" ]]; then
  NODE_ENV=production FAKE_RAILS_ENABLED=true FAKE_RAILS_STORE=postgres \
    FAKE_RAILS_DATABASE_URL="$FAKE_RAILS_DATABASE_URL" FAKE_RAILS_EXECUTION_PLANE=SANDBOX \
    FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true \
    FAKE_RAILS_PUBLIC_BASE_URL="http://127.0.0.1:5104" \
    FAKE_RAILS_ADMIN_USER="tester_admin" \
    FAKE_RAILS_ADMIN_PASSWORD="$FAKE_RAILS_ADMIN_PASSWORD" \
    FAKE_RAILS_JWT_SECRET="$FAKE_RAILS_JWT_SECRET" \
    FAKE_RAILS_SEEDER_TOKEN="$FAKE_RAILS_SEEDER_TOKEN" \
    FAKE_RAILS_CONTROL_TOKEN="$FAKE_RAILS_CONTROL_TOKEN" \
    FAKE_RAILS_PROVIDER_API_KEY="$FAKE_RAILS_PROVIDER_API_KEY" \
    FAKE_RAILS_PROVIDER_API_SECRET="$FAKE_RAILS_PROVIDER_API_SECRET" \
    FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH="$FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH" \
    "$BIN_DIR/fake-rails-rs" db migrate >/dev/null
fi
if [[ "$RESEED" = "1" || ! -f "$SEED_MARKER" ]]; then
  KMS_MASTER_KEY="$KMS_MASTER_KEY" KMS_KEYS_JSON="$KMS_KEYS_JSON" "$CORE_BIN" seed base
  MTLS_REQUIRED=false DATABASE_URL="$SANDBOX_DATABASE_URL" KMS_MASTER_KEY="$KMS_MASTER_KEY" KMS_KEYS_JSON="$KMS_KEYS_JSON" "$CORE_BIN" seed base
  DEV_MERCHANT_UNSCOPED=true KMS_KEYS_JSON="$KMS_KEYS_JSON" DEV_PASSWORD="$DEV_PASSWORD" "$CORE_BIN" admin dev-users
  if ! curl -fsS --max-time 2 "http://127.0.0.1:${FAKE_RAILS_BACK_PORT:-4104}/health" >/dev/null 2>&1; then
    (
      NODE_ENV=production HOST=127.0.0.1 PORT="${FAKE_RAILS_BACK_PORT:-4104}" \
        FAKE_RAILS_ENABLED=true FAKE_RAILS_STORE=postgres \
        FAKE_RAILS_DATABASE_URL="$FAKE_RAILS_DATABASE_URL" FAKE_RAILS_EXECUTION_PLANE=SANDBOX \
        FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true \
        FAKE_RAILS_PUBLIC_BASE_URL="http://127.0.0.1:5104" \
        FAKE_RAILS_DATA_DIR="$LOCAL/fake-rails-data" \
        FAKE_RAILS_ADMIN_USER="tester_admin" \
        FAKE_RAILS_ADMIN_PASSWORD="$FAKE_RAILS_ADMIN_PASSWORD" \
        FAKE_RAILS_JWT_SECRET="$FAKE_RAILS_JWT_SECRET" \
        FAKE_RAILS_SEEDER_TOKEN="$FAKE_RAILS_SEEDER_TOKEN" \
        FAKE_RAILS_CONTROL_TOKEN="$FAKE_RAILS_CONTROL_TOKEN" \
        FAKE_RAILS_PROVIDER_API_KEY="$FAKE_RAILS_PROVIDER_API_KEY" \
        FAKE_RAILS_PROVIDER_API_SECRET="$FAKE_RAILS_PROVIDER_API_SECRET" \
        FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH="$FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH" \
        FAKE_RAILS_ALLOWED_HOSTS="127.0.0.1,localhost" \
        "$BIN_DIR/fake-rails-rs" serve >>"$LOGS/fake-rails-seed.log" 2>&1 &
      echo $! > "$PIDS/fake-rails-seed.pid"
    )
    SEED_FAKE_RAILS_PID="$(cat "$PIDS/fake-rails-seed.pid")"
    for _seed_i in $(seq 1 120); do
      curl -fsS --max-time 2 "http://127.0.0.1:${FAKE_RAILS_BACK_PORT:-4104}/health" >/dev/null 2>&1 && break
      if ! kill -0 "$SEED_FAKE_RAILS_PID" 2>/dev/null; then
        tail -n 50 "$LOGS/fake-rails-seed.log" >&2 || true
        echo "temporary Fake Rails failed to start for Sandbox provider seeding" >&2
        exit 1
      fi
      sleep 0.25
    done
    curl -fsS --max-time 2 "http://127.0.0.1:${FAKE_RAILS_BACK_PORT:-4104}/health" >/dev/null 2>&1 \
      || { echo "temporary Fake Rails did not become healthy" >&2; exit 1; }
  fi
  if ! MTLS_REQUIRED=false DATABASE_URL="$SANDBOX_DATABASE_URL" EXECUTION_PLANE=SANDBOX \
    SANDBOX_DB_NAME="$SANDBOX_DB_NAME" KMS_MASTER_KEY="$KMS_MASTER_KEY" KMS_KEYS_JSON="$KMS_KEYS_JSON" \
    FAKE_RAILS_CONTROL_URL="http://127.0.0.1:${FAKE_RAILS_BACK_PORT:-4104}" \
    FAKE_RAILS_CONTROL_TOKEN="$FAKE_RAILS_CONTROL_TOKEN" \
    FAKE_RAILS_SEEDER_TOKEN="$FAKE_RAILS_SEEDER_TOKEN" \
    FAKE_RAILS_PUBLIC_BASE_URL="http://127.0.0.1:5104" FAKE_RAILS_BROWSER_BASE_URL="http://127.0.0.1:5104" \
    FAKE_RAILS_PROVIDER_API_KEY="$FAKE_RAILS_PROVIDER_API_KEY" FAKE_RAILS_PROVIDER_API_SECRET="$FAKE_RAILS_PROVIDER_API_SECRET" \
    FAKE_RAILS_ALLOWED_HOSTS="127.0.0.1,localhost" \
    "$CORE_BIN" seed sandbox-providers; then
    cleanup_seed_fake_rails
    echo "seed sandbox-providers failed" >&2
    exit 1
  fi
  cleanup_seed_fake_rails
  touch "$SEED_MARKER"
else
  echo "seed marker present ($SEED_MARKER); pass --reseed to reseed"
fi

step "Building frontend portals"
portal_dirty() {
  local portal="$1"
  [[ -f "$ROOT/$portal/dist/index.html" ]] || return 0
  [[ "${FORCE_PORTALS:-0}" = "1" ]] && return 0
  if [ -n "$(find "$ROOT/$portal/src" "$ROOT/packages/ui/src" \
      "$ROOT/$portal/package.json" "$ROOT/$portal/vite.config.ts" "$ROOT/$portal/index.html" \
      -newer "$ROOT/$portal/dist/index.html" -print -quit 2>/dev/null)" ]; then
    return 0
  fi
  git -C "$ROOT" status --porcelain -uall -- "$portal" packages/ui 2>/dev/null | grep -q .
}
pids=()
for portal in admin-front merchant-front checkout-front fake-rails-front; do
  if ! portal_dirty "$portal"; then
    echo "  $portal unchanged"
    continue
  fi
  [[ -d "$ROOT/$portal/node_modules" ]] || (cd "$ROOT/$portal" && bun install --frozen-lockfile >/dev/null)
  [[ -f "$ROOT/$portal/.env" || ! -f "$ROOT/$portal/.env.example" ]] || cp "$ROOT/$portal/.env.example" "$ROOT/$portal/.env"
  if [[ "$FAST" = "1" ]]; then
    (cd "$ROOT/$portal" && bun run build:fast >> "$LOGS/build-$portal.log" 2>&1) &
  else
    (cd "$ROOT/$portal" && bun run build >> "$LOGS/build-$portal.log" 2>&1) &
  fi
  pids+=("$!")
done
status=0
for pid in "${pids[@]:-}"; do
  [[ -n "$pid" ]] || continue
  wait "$pid" || status=1
done
if [[ "$status" != "0" ]]; then
  echo "a portal build failed; see $LOGS/build-*.log" >&2
  exit 1
fi

start_portal() {
  local name="$1" port="$2" api="$3"
  local pidfile="$PIDS/$name.pid"
  if [[ -f "$pidfile" ]] && kill -0 "$(cat "$pidfile")" 2>/dev/null; then
    kill -TERM "$(cat "$pidfile")" 2>/dev/null || true
  fi
  (
    cd "$ROOT/$name"
    local env_args=(
      PATH="$PATH"
      HOME="$HOME"
      NODE_ENV=production
      VITE_API_URL="http://127.0.0.1:$api"
      VITE_FAKE_RAILS_API="http://127.0.0.1:$api"
    )
    [[ -n "${TMPDIR:-}" ]] && env_args+=(TMPDIR="$TMPDIR")
    [[ -n "${BUN_INSTALL:-}" ]] && env_args+=(BUN_INSTALL="$BUN_INSTALL")
    [[ -n "${USER:-}" ]] && env_args+=(USER="$USER")
    [[ -n "${LANG:-}" ]] && env_args+=(LANG="$LANG")
    [[ -n "${LC_ALL:-}" ]] && env_args+=(LC_ALL="$LC_ALL")
    nohup env -i "${env_args[@]}" \
      bun run preview -- --port "$port" --strictPort --host 127.0.0.1 >> "$LOGS/$name.log" 2>&1 < /dev/null &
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
echo "Backend profile   $([[ "$FAST" = "1" ]] && echo fast-deploy || echo release)"
# Critical: `pgctl local up` resolves service binaries from PGCTL_LOCAL_BIN_DIR before
# target/release, so a fast run must point it at target/fast-deploy.
exec env PGCTL_SECRETS_FILE="$SECRETS_FILE" PGCTL_LOCAL_BIN_DIR="$BIN_DIR" \
  FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH="$FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH" \
  "$PGCTL_BIN" local up --profile full --config "$PGCTL_TOML"
