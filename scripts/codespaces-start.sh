#!/usr/bin/env bash
#
# One-command launcher for GitHub Codespaces & local workstations (`backend-rs` + Vite portals).
#
#   ./scripts/codespaces-start.sh                    # start the default profile (merchant-demo)
#   ./scripts/codespaces-start.sh start full         # start every portal incl. the admin back office
#   ./scripts/codespaces-start.sh start core --detach # start in the background and return (CI)
#   ./scripts/codespaces-start.sh status             # what is running + health
#   ./scripts/codespaces-start.sh urls               # forwarded URLs
#   ./scripts/codespaces-start.sh credentials        # print the generated development logins
#   ./scripts/codespaces-start.sh smoke              # real HTTP checks incl. a simulated payment + mTLS
#   ./scripts/codespaces-start.sh logs <service>     # tail one service log
#   ./scripts/codespaces-start.sh stop               # stop every service started by this script
#   ./scripts/codespaces-start.sh reset-db --yes-delete-dev-database
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STATE="$ROOT/.local/codespaces"
LOGS="$STATE/logs"
PIDS="$STATE/pids"
SECRETS_FILE="${CODESPACES_SECRETS_FILE:-$STATE/secrets.env}"
KMS_FINGERPRINT_FILE="$STATE/kms.fingerprint"
CERTS="$ROOT/.local/certs"
PGCTL_TOML="${PGCTL_CONFIG:-$STATE/pgctl.toml}"
umask 077
mkdir -p "$LOGS" "$PIDS" "$CERTS" "$STATE/fake-rails-data"
FAKE_RAILS_BACK_PORT="${FAKE_RAILS_BACK_PORT:-4104}"
FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH="${FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH:-$STATE/fake-rails-data/webhook-rsa-private-key.pem}"
export FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH

CORE_PORT="${CORE_PORT:-4000}"
ADMIN_BACK_PORT="${ADMIN_BACK_PORT:-4101}"
MERCHANT_BACK_PORT="${MERCHANT_BACK_PORT:-4102}"
CHECKOUT_BACK_PORT="${CHECKOUT_BACK_PORT:-4103}"
ADMIN_FRONT_PORT="${ADMIN_FRONT_PORT:-5101}"
MERCHANT_FRONT_PORT="${MERCHANT_FRONT_PORT:-5102}"
CHECKOUT_FRONT_PORT="${CHECKOUT_FRONT_PORT:-5103}"
FAKE_RAILS_FRONT_PORT="${FAKE_RAILS_FRONT_PORT:-5104}"
SANDBOX_CORE_PORT="${SANDBOX_CORE_PORT:-4005}"

DB_HOST="${DB_HOST:-127.0.0.1}"
DB_PORT="${DB_PORT:-5432}"
DB_USER="${DB_USER:-postgres}"
DB_NAME="${DB_NAME:-payment_gateway_monolith}"
DB_PASSWORD="${DB_PASSWORD:-}"
SANDBOX_DB_NAME="${SANDBOX_DB_NAME:-${DB_NAME}_sandbox}"
FAKE_RAILS_DB_NAME="${FAKE_RAILS_DB_NAME:-payment_gateway_fake_rails}"
FAKE_RAILS_DB_USER="${FAKE_RAILS_DB_USER:-gw_fake_rails}"

step() { printf '\n\033[1;36m== %s ==\033[0m\n' "$1"; }
info() { printf '   %s\n' "$1"; }
die() { printf '\033[1;31mERROR:\033[0m %s\n' "$1" >&2; exit 1; }
ensure_fake_rails_webhook_key() {
  local path="$FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH"
  if [[ -s "$path" ]]; then
    chmod 600 "$path"
    return 0
  fi
  command -v openssl >/dev/null 2>&1 || die "openssl is required to generate the Fake Rails webhook RSA key"
  install -d -m 0700 "$(dirname "$path")"
  openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out "$path"
  chmod 600 "$path"
}
validate_db_name() {
  [[ "$1" =~ ^[A-Za-z0-9_]+$ ]] || die "invalid database name '$1' (only letters, digits and underscore are allowed)"
}
validate_db_name "$DB_NAME"
validate_db_name "$SANDBOX_DB_NAME"
validate_db_name "$FAKE_RAILS_DB_NAME"
validate_db_name "$FAKE_RAILS_DB_USER"
usage() { sed -n '3,14p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; }
in_codespaces() { [[ -n "${CODESPACE_NAME:-}" && -n "${GITHUB_CODESPACES_PORT_FORWARDING_DOMAIN:-}" ]]; }

public_url() {
  if in_codespaces; then
    printf 'https://%s-%s.%s' "$CODESPACE_NAME" "$1" "$GITHUB_CODESPACES_PORT_FORWARDING_DOMAIN"
  else
    printf 'http://127.0.0.1:%s' "$1"
  fi
}
public_host() {
  if in_codespaces; then
    printf '%s-%s.%s' "$CODESPACE_NAME" "$1" "$GITHUB_CODESPACES_PORT_FORWARDING_DOMAIN"
  else
    printf '127.0.0.1'
  fi
}

profile_services() {
  case "$1" in
    core) echo "core-rs" ;;
    merchant-demo) echo "core-rs core-sandbox fake-rails-rs merchant-edge checkout-edge merchant-front checkout-front fake-rails-front" ;;
    full) echo "core-rs core-sandbox fake-rails-rs admin-edge merchant-edge checkout-edge admin-front merchant-front checkout-front fake-rails-front" ;;
    *) die "unknown profile '$1' (use: core, merchant-demo, full)" ;;
  esac
}
ALL_SERVICES="admin-front merchant-front checkout-front fake-rails-front"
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

kms_fingerprint() {
  printf '%s' "$1" | openssl dgst -sha256 | awk '{print $NF}'
}

init_secrets() {
  if [[ -f "$SECRETS_FILE" ]]; then
    chmod 600 "$SECRETS_FILE"
    # shellcheck disable=SC1090
    . "$SECRETS_FILE"
  fi
  gen_hex() { openssl rand -hex 24 | cut -c1-40; }
  gen_pwd() { printf 'Dp1-%s' "$(openssl rand -hex 16)"; }
  ensure() {
    local name="$1"
    if [[ -z "${!name:-}" ]]; then
      local val
      if [[ "$name" == "DEV_PASSWORD" || "$name" == "FAKE_RAILS_ADMIN_PASSWORD" ]]; then val="$(gen_pwd)"
      elif [[ "$name" == "OBJECT_STORAGE_KEK_KEYRING" ]]; then val="v1:$(openssl rand -hex 32)"
      elif [[ "$name" == "KMS_KEYS_JSON" ]]; then val="{\"credential-set\":\"$(openssl rand -base64 32 | tr -d '\n')\"}"
      elif [[ "$name" == "FAKE_RAILS_PROVIDER_API_KEY" ]]; then val="frk_$(gen_hex | cut -c1-24)"
      else val="$(gen_hex)"; fi
      printf -v "$name" '%s' "$val"
      if [[ "$name" == "KMS_KEYS_JSON" ]]; then
        # JSON contains double quotes: store it single-quoted so both `source` and pgctl's
        # NAME=value parser read the same value (no shell `%q` backslashes).
        printf "%s='%s'\n" "$name" "$val" >> "$SECRETS_FILE"
      else
        printf '%s=%q\n' "$name" "$val" >> "$SECRETS_FILE"
      fi
      chmod 600 "$SECRETS_FILE"
    fi
  }
  touch "$SECRETS_FILE"; chmod 600 "$SECRETS_FILE"
  for s in KMS_MASTER_KEY KMS_KEYS_JSON OBJECT_STORAGE_KEK_KEYRING DEV_PASSWORD FAKE_RAILS_ADMIN_PASSWORD FAKE_RAILS_JWT_SECRET FAKE_RAILS_SEEDER_TOKEN FAKE_RAILS_CONTROL_TOKEN FAKE_RAILS_DB_PASSWORD FAKE_RAILS_PROVIDER_API_KEY FAKE_RAILS_PROVIDER_API_SECRET; do
    ensure "$s"
  done
}

build_database_url() {
  if [[ -z "${DATABASE_URL:-}" ]]; then
    if [[ -n "$DB_PASSWORD" ]]; then
      DATABASE_URL="postgresql://${DB_USER}:${DB_PASSWORD}@${DB_HOST}:${DB_PORT}/${DB_NAME}"
    else
      DATABASE_URL="postgresql://${DB_USER}@${DB_HOST}:${DB_PORT}/${DB_NAME}"
    fi
  fi
  export DATABASE_URL
  grep -q '^DATABASE_URL=' "$SECRETS_FILE" || printf 'DATABASE_URL=%q\n' "$DATABASE_URL" >> "$SECRETS_FILE"
}

build_sandbox_database_url() {
  if [[ -z "${SANDBOX_DATABASE_URL:-}" ]]; then
    if [[ -n "$DB_PASSWORD" ]]; then
      SANDBOX_DATABASE_URL="postgresql://${DB_USER}:${DB_PASSWORD}@${DB_HOST}:${DB_PORT}/${SANDBOX_DB_NAME}"
    else
      SANDBOX_DATABASE_URL="postgresql://${DB_USER}@${DB_HOST}:${DB_PORT}/${SANDBOX_DB_NAME}"
    fi
  fi
  export SANDBOX_DATABASE_URL
  if [[ "$SANDBOX_DATABASE_URL" == *"options="* ]]; then
    SANDBOX_MIGRATE_URL="$SANDBOX_DATABASE_URL"
  elif [[ "$SANDBOX_DATABASE_URL" == *"?"* ]]; then
    SANDBOX_MIGRATE_URL="${SANDBOX_DATABASE_URL}&options=-c%20app.execution_plane%3DSANDBOX"
  else
    SANDBOX_MIGRATE_URL="${SANDBOX_DATABASE_URL}?options=-c%20app.execution_plane%3DSANDBOX"
  fi
}

psql_admin() { PGPASSWORD="$DB_PASSWORD" psql --host="$DB_HOST" --port="$DB_PORT" --username="$DB_USER" "$@"; }

resolve_bin() {
  local name="$1"
  if [[ -x "$ROOT/backend-rs/target/release/$name" ]]; then
    printf '%s' "$ROOT/backend-rs/target/release/$name"
  else
    printf '%s' "$ROOT/backend-rs/target/debug/$name"
  fi
}

pid_file() { printf '%s/%s.pid' "$PIDS" "$1"; }
start_front() {
  local name="$1" port="$2" api="$3"
  local pf="$(pid_file "$name")"
  if [[ -f "$pf" ]] && kill -0 "$(cat "$pf")" 2>/dev/null; then
    info "$name already running (pid $(cat "$pf"))"
    return 0
  fi
  (
    cd "$ROOT/$name"
    local env_args=(
      PATH="$PATH"
      HOME="$HOME"
      NODE_ENV=production
      VITE_API_URL="http://127.0.0.1:$api"
      VITE_FAKE_RAILS_API="http://127.0.0.1:$api"
      VITE_MY_TAILSCALE="$(public_host "$port")"
    )
    [[ -n "${TMPDIR:-}" ]] && env_args+=(TMPDIR="$TMPDIR")
    [[ -n "${BUN_INSTALL:-}" ]] && env_args+=(BUN_INSTALL="$BUN_INSTALL")
    [[ -n "${USER:-}" ]] && env_args+=(USER="$USER")
    [[ -n "${LANG:-}" ]] && env_args+=(LANG="$LANG")
    [[ -n "${LC_ALL:-}" ]] && env_args+=(LC_ALL="$LC_ALL")
    nohup env -i "${env_args[@]}" \
      bun run preview -- --port "$port" --strictPort --host 127.0.0.1 >> "$LOGS/$name.log" 2>&1 < /dev/null &
    echo $! > "$pf"
  )
  info "started $name (port $port)"
}

stop_front() {
  local pf="$(pid_file "$1")" pid
  [[ -f "$pf" ]] || return 0
  pid="$(cat "$pf" 2>/dev/null || true)"
  if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null; then
    kill -TERM "$pid" 2>/dev/null || true
    info "stopped $1"
  fi
  rm -f "$pf"
}

# ─── Background supervisor (--detach) ─────────────────────────────────────────
#
# `pgctl local up` is a foreground supervisor: it only returns on Ctrl-C/SIGTERM
# (or when a child dies). That is right for a terminal, but CI and other
# non-interactive callers need the command to return once the stack is healthy.
# `--detach` starts it with nohup, records its pid and waits for core's mTLS
# health endpoint before returning; `stop` sends SIGTERM so it stops its children.

supervisor_pid_file() { printf '%s/pgctl-local-up.pid' "$PIDS"; }

supervisor_alive() {
  local pf pid
  pf="$(supervisor_pid_file)"
  [[ -f "$pf" ]] || return 1
  pid="$(cat "$pf" 2>/dev/null || true)"
  [[ -n "$pid" ]] || return 1
  kill -0 "$pid" 2>/dev/null || return 1
  # Guard against a recycled pid: only a `pgctl local up` process may be treated
  # as our supervisor and signalled.
  ps -p "$pid" -o args= 2>/dev/null | grep -q 'pgctl local up'
}

stop_supervisor() {
  local pf pid deadline
  pf="$(supervisor_pid_file)"
  [[ -f "$pf" ]] || return 0
  pid="$(cat "$pf" 2>/dev/null || true)"
  if [[ -n "$pid" ]] && kill -0 "$pid" 2>/dev/null && ps -p "$pid" -o args= 2>/dev/null | grep -q 'pgctl local up'; then
    kill -TERM "$pid" 2>/dev/null || true
    deadline=$((SECONDS + 30))
    while (( SECONDS < deadline )) && kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
    if kill -0 "$pid" 2>/dev/null; then
      kill -KILL "$pid" 2>/dev/null || true
    fi
    info "stopped the pgctl supervisor (pid $pid)"
  fi
  rm -f "$pf"
}

wait_for_core_health() {
  local supervisor_pid="$1" timeout="${CODESPACES_READY_TIMEOUT:-180}"
  local cert="$CERTS/admin-back-client.crt" key="$CERTS/admin-back-client.key"
  local deadline
  [[ "$timeout" =~ ^[0-9]+$ ]] || timeout=180
  deadline=$((SECONDS + timeout))
  while (( SECONDS < deadline )); do
    if curl -ksf --max-time 3 --cert "$cert" --key "$key" "https://127.0.0.1:$CORE_PORT/health" >/dev/null 2>&1; then
      if kill -0 "$supervisor_pid" 2>/dev/null; then
        info "core-rs is healthy on https://127.0.0.1:$CORE_PORT (mTLS client certificate accepted)"
      else
        rm -f "$(supervisor_pid_file)"
        info "core-rs is healthy on https://127.0.0.1:$CORE_PORT (the supervisor had nothing left to supervise)"
      fi
      return 0
    fi
    if ! kill -0 "$supervisor_pid" 2>/dev/null; then
      stop_supervisor
      die "the pgctl supervisor exited before core-rs became healthy; see $LOGS/pgctl-local-up.log"
    fi
    sleep 1
  done
  stop_supervisor
  die "core-rs did not become healthy within ${timeout}s; see $LOGS/pgctl-local-up.log"
}

start_supervisor_detached() {
  local profile="$1" pgctl_bin="$2" pf pid
  pf="$(supervisor_pid_file)"
  if supervisor_alive; then
    pid="$(cat "$pf")"
    info "pgctl supervisor already running (pid $pid)"
    wait_for_core_health "$pid"
    return 0
  fi
  rm -f "$pf"
  nohup env PGCTL_SECRETS_FILE="$SECRETS_FILE" \
    FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH="$FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH" \
    "$pgctl_bin" local up --profile "$profile" --config "$PGCTL_TOML" \
    >> "$LOGS/pgctl-local-up.log" 2>&1 < /dev/null &
  pid=$!
  echo "$pid" > "$pf"
  info "pgctl supervisor started in the background (pid $pid; log $LOGS/pgctl-local-up.log)"
  wait_for_core_health "$pid"
}

cmd_start() {
  local profile="merchant-demo" rebuild=0 detach=0
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --rebuild) rebuild=1 ;;
      --detach) detach=1 ;;
      core|merchant-demo|full) profile="$1" ;;
      --profile) shift; profile="${1:-merchant-demo}" ;;
      *) die "unknown option '$1'" ;;
    esac
    shift
  done

  local services; services="$(profile_services "$profile")"
  want() { [[ " $services " == *" $1 "* ]]; }

  init_secrets
  ensure_fake_rails_webhook_key
  build_database_url
  build_sandbox_database_url

  step "Building Rust binaries (if needed)"
  if [[ "$rebuild" == "1" || ! -x "$(resolve_bin core-rs)" || ! -x "$(resolve_bin pgctl)" ]]; then
    (cd "$ROOT/backend-rs" && cargo build -p core-rs -p pgctl -p admin-edge -p merchant-edge -p checkout-edge -p fake-rails-rs -p object-storage-daemon-rs)
  fi
  local CORE_BIN PGCTL_BIN
  CORE_BIN="$(resolve_bin core-rs)"
  PGCTL_BIN="$(resolve_bin pgctl)"

  step "PostgreSQL 18 & Databases"
  pg_isready --host="$DB_HOST" --port="$DB_PORT" >/dev/null 2>&1 || die "PostgreSQL is not reachable at ${DB_HOST}:${DB_PORT}"
  psql_admin --dbname=postgres --no-password \
    -v ON_ERROR_STOP=1 \
    -v live_db="$DB_NAME" \
    -v sandbox_db="$SANDBOX_DB_NAME" \
    -v fake_role="$FAKE_RAILS_DB_USER" \
    -v fake_password="$FAKE_RAILS_DB_PASSWORD" \
    -v fake_db="$FAKE_RAILS_DB_NAME" >/dev/null <<'SQL'
SELECT format('CREATE DATABASE %I', :'live_db')
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = :'live_db')
\gexec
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

  step "mTLS Certificates & Migrations"
  [[ -f "$CERTS/core-back.crt" ]] || "$PGCTL_BIN" pki dev --dir "$CERTS"
  DATABASE_URL="$DATABASE_URL" "$CORE_BIN" migrate deploy >/dev/null
  DATABASE_URL="$SANDBOX_MIGRATE_URL" "$CORE_BIN" migrate deploy >/dev/null
  local FAKE_RAILS_BIN FAKE_RAILS_URL
  FAKE_RAILS_BIN="$(resolve_bin fake-rails-rs)"
  FAKE_RAILS_URL="postgresql://${FAKE_RAILS_DB_USER}:${FAKE_RAILS_DB_PASSWORD}@${DB_HOST}:${DB_PORT}/${FAKE_RAILS_DB_NAME}"
  NODE_ENV=production FAKE_RAILS_ENABLED=true FAKE_RAILS_STORE=postgres \
    FAKE_RAILS_DATABASE_URL="$FAKE_RAILS_URL" FAKE_RAILS_EXECUTION_PLANE=SANDBOX \
    FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true \
    FAKE_RAILS_PUBLIC_BASE_URL="$(public_url "$FAKE_RAILS_FRONT_PORT")" \
    FAKE_RAILS_ADMIN_USER="tester_admin" \
    FAKE_RAILS_ADMIN_PASSWORD="$FAKE_RAILS_ADMIN_PASSWORD" \
    FAKE_RAILS_JWT_SECRET="$FAKE_RAILS_JWT_SECRET" \
    FAKE_RAILS_SEEDER_TOKEN="$FAKE_RAILS_SEEDER_TOKEN" \
    FAKE_RAILS_CONTROL_TOKEN="$FAKE_RAILS_CONTROL_TOKEN" \
    FAKE_RAILS_PROVIDER_API_KEY="$FAKE_RAILS_PROVIDER_API_KEY" \
    FAKE_RAILS_PROVIDER_API_SECRET="$FAKE_RAILS_PROVIDER_API_SECRET" \
    FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH="$FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH" \
    "$FAKE_RAILS_BIN" db migrate >/dev/null

  step "Seed Base Data & Dev Users"
  if [[ ! -f "$STATE/seed.done" ]]; then
    MTLS_REQUIRED=false DATABASE_URL="$DATABASE_URL" KMS_MASTER_KEY="$KMS_MASTER_KEY" KMS_KEYS_JSON="$KMS_KEYS_JSON" "$CORE_BIN" seed base >/dev/null
    MTLS_REQUIRED=false DATABASE_URL="$SANDBOX_DATABASE_URL" KMS_MASTER_KEY="$KMS_MASTER_KEY" KMS_KEYS_JSON="$KMS_KEYS_JSON" "$CORE_BIN" seed base >/dev/null
    MTLS_REQUIRED=false KMS_KEYS_JSON="$KMS_KEYS_JSON" DEV_PASSWORD="$DEV_PASSWORD" DEV_MERCHANT_UNSCOPED=true "$CORE_BIN" admin dev-users >/dev/null
    : > "$STATE/seed.done"
  fi
  # The provider bootstrap issues real credentials through the Fake Rails control API. Start a
  # temporary Fake Rails process when the local stack is not already running, and stop it before
  # `pgctl local up` starts its supervised Fake Rails unit on the same port.
  if ! curl -fsS --max-time 2 "http://127.0.0.1:$FAKE_RAILS_BACK_PORT/health" >/dev/null 2>&1; then
    (
      NODE_ENV=production HOST=127.0.0.1 PORT="$FAKE_RAILS_BACK_PORT" \
        FAKE_RAILS_ENABLED=true FAKE_RAILS_STORE=postgres \
        FAKE_RAILS_DATABASE_URL="$FAKE_RAILS_URL" FAKE_RAILS_EXECUTION_PLANE=SANDBOX \
        FAKE_RAILS_REQUIRE_PROVIDER_AUTH=true \
        FAKE_RAILS_PUBLIC_BASE_URL="$(public_url "$FAKE_RAILS_FRONT_PORT")" \
        FAKE_RAILS_DATA_DIR="$STATE/fake-rails-data" \
        FAKE_RAILS_ADMIN_USER="tester_admin" \
        FAKE_RAILS_ADMIN_PASSWORD="$FAKE_RAILS_ADMIN_PASSWORD" \
        FAKE_RAILS_JWT_SECRET="$FAKE_RAILS_JWT_SECRET" \
        FAKE_RAILS_SEEDER_TOKEN="$FAKE_RAILS_SEEDER_TOKEN" \
        FAKE_RAILS_CONTROL_TOKEN="$FAKE_RAILS_CONTROL_TOKEN" \
        FAKE_RAILS_PROVIDER_API_KEY="$FAKE_RAILS_PROVIDER_API_KEY" \
        FAKE_RAILS_PROVIDER_API_SECRET="$FAKE_RAILS_PROVIDER_API_SECRET" \
        FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH="$FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH" \
        FAKE_RAILS_ALLOWED_HOSTS="127.0.0.1,localhost,$(public_host "$FAKE_RAILS_FRONT_PORT")" \
        "$FAKE_RAILS_BIN" serve >>"$LOGS/fake-rails-seed.log" 2>&1 &
      echo $! > "$PIDS/fake-rails-seed.pid"
    )
    SEED_FAKE_RAILS_PID="$(cat "$PIDS/fake-rails-seed.pid")"
    local __seed_i
    for __seed_i in $(seq 1 120); do
      curl -fsS --max-time 2 "http://127.0.0.1:$FAKE_RAILS_BACK_PORT/health" >/dev/null 2>&1 && break
      if ! kill -0 "$SEED_FAKE_RAILS_PID" 2>/dev/null; then
        tail -n 50 "$LOGS/fake-rails-seed.log" >&2 || true
        die "temporary Fake Rails failed to start for Sandbox provider seeding"
      fi
      sleep 0.25
    done
    curl -fsS --max-time 2 "http://127.0.0.1:$FAKE_RAILS_BACK_PORT/health" >/dev/null 2>&1 \
      || die "temporary Fake Rails did not become healthy for Sandbox provider seeding"
  fi
  if ! MTLS_REQUIRED=false DATABASE_URL="$SANDBOX_DATABASE_URL" EXECUTION_PLANE=SANDBOX \
    SANDBOX_DB_NAME="$SANDBOX_DB_NAME" \
    KMS_MASTER_KEY="$KMS_MASTER_KEY" KMS_KEYS_JSON="$KMS_KEYS_JSON" \
    FAKE_RAILS_CONTROL_URL="http://127.0.0.1:$FAKE_RAILS_BACK_PORT" \
    FAKE_RAILS_CONTROL_TOKEN="$FAKE_RAILS_CONTROL_TOKEN" \
    FAKE_RAILS_SEEDER_TOKEN="$FAKE_RAILS_SEEDER_TOKEN" \
    FAKE_RAILS_PUBLIC_BASE_URL="$(public_url "$FAKE_RAILS_FRONT_PORT")" \
    FAKE_RAILS_BROWSER_BASE_URL="$(public_url "$FAKE_RAILS_FRONT_PORT")" \
    FAKE_RAILS_PROVIDER_API_KEY="$FAKE_RAILS_PROVIDER_API_KEY" \
    FAKE_RAILS_PROVIDER_API_SECRET="$FAKE_RAILS_PROVIDER_API_SECRET" \
    FAKE_RAILS_ALLOWED_HOSTS="127.0.0.1,localhost,$(public_host "$FAKE_RAILS_FRONT_PORT")" \
    "$CORE_BIN" seed sandbox-providers >/dev/null; then
    cleanup_seed_fake_rails
    die "seed sandbox-providers failed"
  fi
  cleanup_seed_fake_rails

  step "Building & Starting Portals"
  for name in admin-front merchant-front checkout-front fake-rails-front; do
    want "$name" || continue
    [[ -d "$ROOT/$name/node_modules" ]] || (cd "$ROOT/$name" && bun install --frozen-lockfile >/dev/null)
    [[ -f "$ROOT/$name/.env" || ! -f "$ROOT/$name/.env.example" ]] || cp "$ROOT/$name/.env.example" "$ROOT/$name/.env"
    if [[ "$rebuild" == "1" || ! -d "$ROOT/$name/dist" ]]; then
      (cd "$ROOT/$name" && VITE_CHECKOUT_BASE_URL="$(public_url "$CHECKOUT_FRONT_PORT")" bun run build >> "$LOGS/build-$name.log" 2>&1)
    fi
  done
  want admin-front && start_front admin-front "$ADMIN_FRONT_PORT" "$ADMIN_BACK_PORT"
  want merchant-front && start_front merchant-front "$MERCHANT_FRONT_PORT" "$MERCHANT_BACK_PORT"
  want checkout-front && start_front checkout-front "$CHECKOUT_FRONT_PORT" "$CHECKOUT_BACK_PORT"
  want fake-rails-front && start_front fake-rails-front "$FAKE_RAILS_FRONT_PORT" "$FAKE_RAILS_BACK_PORT"

  if [[ ! -f "$PGCTL_TOML" ]]; then
    cp "$ROOT/backend-rs/pgctl.dev.toml.example" "$PGCTL_TOML"
    chmod 600 "$PGCTL_TOML"
  fi
  # The seed helpers seal gateway credentials with the dedicated credential-set key. The runtime
  # must receive the same KMS_KEYS_JSON or the first payment fails to decrypt its credentials.
  if ! grep -q '^kms_keys_json[[:space:]]*=' "$PGCTL_TOML"; then
    sed -i '/^kms_master_key[[:space:]]*=/a kms_keys_json = "secret:KMS_KEYS_JSON"' "$PGCTL_TOML"
  fi
  echo "$profile" > "$STATE/profile"
  print_urls "$profile"
  step "Supervising Rust services (pgctl local up --profile $profile)"
  if [[ "$detach" == "1" ]]; then
    start_supervisor_detached "$profile" "$PGCTL_BIN"
  else
    PGCTL_SECRETS_FILE="$SECRETS_FILE" \
      FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH="$FAKE_RAILS_WEBHOOK_RSA_PRIVATE_KEY_PATH" \
      "$PGCTL_BIN" local up --profile "$profile" --config "$PGCTL_TOML"
  fi
}

print_urls() {
  local profile="${1:-$(cat "$STATE/profile" 2>/dev/null || echo merchant-demo)}" services
  services="$(profile_services "$profile")"
  want() { [[ " $services " == *" $1 "* ]]; }
  echo "Profile: $profile"
  want merchant-front && printf '   Merchant portal   %s\n' "$(public_url $MERCHANT_FRONT_PORT)"
  want checkout-front && printf '   Checkout portal   %s/pay/<linkKey>\n' "$(public_url $CHECKOUT_FRONT_PORT)"
  want fake-rails-front && printf '   Fake Rails portal %s   (user tester_admin)\n' "$(public_url $FAKE_RAILS_FRONT_PORT)"
  want admin-front && printf '   Admin portal      %s\n' "$(public_url $ADMIN_FRONT_PORT)"
  return 0
}

cmd_stop() {
  step "Stopping services"
  stop_supervisor
  local PGCTL_BIN; PGCTL_BIN="$(resolve_bin pgctl)"
  if [[ -x "$PGCTL_BIN" ]]; then "$PGCTL_BIN" local down || true; fi
  for name in $ALL_SERVICES; do stop_front "$name"; done
  rm -f "$STATE/profile"
}

cmd_status() {
  local PGCTL_BIN; PGCTL_BIN="$(resolve_bin pgctl)"
  if [[ -x "$PGCTL_BIN" ]]; then "$PGCTL_BIN" local status --config "$PGCTL_TOML" || true; fi
  if supervisor_alive; then
    printf '%-18s running  pid %s\n' "pgctl supervisor" "$(cat "$(supervisor_pid_file)")"
  fi
  for name in $ALL_SERVICES; do
    if [[ -f "$(pid_file "$name")" ]] && kill -0 "$(cat "$(pid_file "$name")")" 2>/dev/null; then
      printf '%-18s running  pid %s\n' "$name" "$(cat "$(pid_file "$name")")"
    else
      printf '%-18s stopped\n' "$name"
    fi
  done
}

cmd_credentials() {
  [[ -f "$SECRETS_FILE" ]] || die "no secrets yet - run ./scripts/codespaces-start.sh first"
  # shellcheck disable=SC1090
  . "$SECRETS_FILE"
  echo "Merchant portal : dev-merchant@payment-gateway.local   password: ${DEV_PASSWORD:-?}"
  echo "Admin (maker)   : dev-admin@payment-gateway.local      password: ${DEV_PASSWORD:-?}"
  echo "Admin (checker) : dev-checker@payment-gateway.local    password: ${DEV_PASSWORD:-?}"
  echo "Fake Rails      : tester_admin                          password: ${FAKE_RAILS_ADMIN_PASSWORD:-?}"
}

cmd_smoke() {
  CODESPACES_SECRETS_FILE="$SECRETS_FILE" \
    CORE_PORT="$CORE_PORT" SANDBOX_CORE_PORT="$SANDBOX_CORE_PORT" \
    MERCHANT_BACK_PORT="$MERCHANT_BACK_PORT" CHECKOUT_BACK_PORT="$CHECKOUT_BACK_PORT" \
    FAKE_RAILS_BACK_PORT="$FAKE_RAILS_BACK_PORT" MERCHANT_FRONT_PORT="$MERCHANT_FRONT_PORT" \
    CHECKOUT_FRONT_PORT="$CHECKOUT_FRONT_PORT" FAKE_RAILS_FRONT_PORT="$FAKE_RAILS_FRONT_PORT" \
    bun "$ROOT/scripts/codespaces-smoke.ts"
}

cmd_logs() {
  local name="${1:-}"
  [[ -n "$name" && -f "$LOGS/$name.log" ]] || die "usage: $0 logs <portal>"
  tail -n 80 -f "$LOGS/$name.log"
}

cmd_reset_db() {
  [[ "${1:-}" == "--yes-delete-dev-database" ]] || die "re-run with --yes-delete-dev-database to confirm."
  cmd_stop
  psql_admin --dbname=postgres --no-password \
    -v ON_ERROR_STOP=1 \
    -v live_db="$DB_NAME" \
    -v sandbox_db="$SANDBOX_DB_NAME" \
    -v fake_db="$FAKE_RAILS_DB_NAME" >/dev/null <<'SQL'
SELECT format('DROP DATABASE IF EXISTS %I WITH (FORCE)', :'live_db')
\gexec
SELECT format('DROP DATABASE IF EXISTS %I WITH (FORCE)', :'sandbox_db')
\gexec
SELECT format('DROP DATABASE IF EXISTS %I WITH (FORCE)', :'fake_db')
\gexec
SQL
  rm -f "$SECRETS_FILE" "$KMS_FINGERPRINT_FILE" "$STATE"/*.stamp "$STATE"/seed*.done
  rm -rf "$STATE/object-storage" "$STATE/fake-rails-data"
}

main() {
  local cmd="${1:-start}"
  [[ $# -gt 0 ]] && shift
  case "$cmd" in
    start) cmd_start "$@" ;;
    core|merchant-demo|full) cmd_start "$cmd" "$@" ;;
    stop) cmd_stop ;;
    status) cmd_status ;;
    urls) print_urls "${1:-}" ;;
    credentials) cmd_credentials ;;
    logs) cmd_logs "${1:-}" ;;
    smoke) cmd_smoke ;;
    reset-db) cmd_reset_db "${1:-}" ;;
    help|-h|--help) usage ;;
    *) usage; die "unknown command '$cmd'" ;;
  esac
}
main "$@"
