#!/usr/bin/env bash
#
# Dev cutover: stop the TypeScript backends and serve the same database from the Rust binaries.
# No data migration, no progressive rollout, no 30-day window. Portals stay on their Vite previews.
#
#   ./scripts/dev-cutover-to-rust.sh preflight
#   ./scripts/dev-cutover-to-rust.sh switch --execute
#   ./scripts/dev-cutover-to-rust.sh verify
#   ./scripts/dev-cutover-to-rust.sh rollback
#   ./scripts/dev-cutover-to-rust.sh status
#   ./scripts/dev-cutover-to-rust.sh certs
#
# The script is deliberately thin: `pgctl local up` owns the Rust processes, the existing
# `.local/codespaces` launcher owns the TS processes/secrets/certificates, and both use the same
# PostgreSQL database. The only irreversible step (deleting TS) is printed, never executed.
set -euo pipefail
umask 077

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STATE="${RUST_CUTOVER_STATE:-$ROOT/.local/rust-cutover}"
CONFIG="$STATE/pgctl.toml"
SECRETS="$STATE/secrets.env"
LOG="$STATE/pgctl.log"
TS_STATE="$ROOT/.local/codespaces"
PGCTL="${PGCTL_BIN:-$ROOT/backend-rs/target/release/pgctl}"
BIN_DIR="${PGCTL_LOCAL_BIN_DIR:-$ROOT/backend-rs/target/release}"
PROFILE="${RUST_CUTOVER_PROFILE:-full}"
BACKENDS=(core-back core-sandbox fake-rails-back admin-back merchant-back checkout-back)
PORTS=(4000 4005 4101 4102 4103 4104 4095)

step() { printf '\n\033[1;36m== %s ==\033[0m\n' "$1"; }
info() { printf '   %s\n' "$1"; }
warn() { printf '\033[1;33mWARN:\033[0m %s\n' "$1" >&2; }
die() { printf '\033[1;31mERROR:\033[0m %s\n' "$1" >&2; exit 1; }
usage() { sed -n '3,20p' "${BASH_SOURCE[0]}" | sed -n 's/^# \{0,1\}//p'; }

port_open() { (exec 3<>"/dev/tcp/127.0.0.1/$1") >/dev/null 2>&1; }

pgctl_supervisor() {
  [[ -r "/proc/$1/cmdline" ]] || return 1
  tr '\0' ' ' < "/proc/$1/cmdline" | grep -q 'pgctl.*local'
}

prepare_config() {
  mkdir -p "$STATE"
  chmod 700 "$STATE"
  if [[ ! -f "$CONFIG" ]]; then
    cp "$ROOT/backend-rs/pgctl.dev.toml.example" "$CONFIG"
    info "created $CONFIG (edit it if your database name/port differs)"
  fi
  chmod 600 "$CONFIG"
}

prepare_secrets() {
  [[ -f "$TS_STATE/secrets.env" ]] || die "no $TS_STATE/secrets.env - start the TS stack once with ./scripts/codespaces-start.sh"
  cp "$TS_STATE/secrets.env" "$SECRETS"
  chmod 600 "$SECRETS"
  local url="${DATABASE_URL:-}"
  if [[ -z "$url" ]]; then
    local auth="${DB_USER:-postgres}"
    if [[ -n "${DB_PASSWORD:-}" ]]; then
      local encoded
      encoded="$(printf '%s' "$DB_PASSWORD" | node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>process.stdout.write(encodeURIComponent(s)))')"
      auth="$auth:$encoded"
    fi
    url="postgresql://${auth}@${DB_HOST:-127.0.0.1}:${DB_PORT:-5432}/${DB_NAME:-payment_gateway_monolith}"
  fi
  grep -q '^DATABASE_URL=' "$SECRETS" || printf 'DATABASE_URL=%s\n' "$url" >> "$SECRETS"
}

preflight() {
  step "Preflight"
  command -v git >/dev/null || die "git is required"
  command -v node >/dev/null || die "node is required"
  command -v bun >/dev/null || die "bun is required"
  command -v psql >/dev/null || die "psql is required"
  [[ -x "$PGCTL" ]] || die "missing $PGCTL - run: cd backend-rs && cargo build --release --workspace"
  local binary
  for binary in core-rs admin-edge merchant-edge checkout-edge fake-rails-rs object-storage-daemon-rs; do
    [[ -x "$BIN_DIR/$binary" ]] || die "missing $BIN_DIR/$binary - run: cd backend-rs && cargo build --release --workspace"
  done
  local certs_dir="$ROOT/.local/certs"
  if [[ ! -f "$certs_dir/internal-ca.crt" && -f "$ROOT/core-back/certs/internal-ca.crt" ]]; then
    certs_dir="$ROOT/core-back/certs"
  fi
  if [[ ! -f "$certs_dir/internal-ca.crt" ]]; then
    info "generating dev mTLS PKI via pgctl pki dev"
    "$PGCTL" pki dev --dir "$certs_dir"
  fi
  prepare_config
  prepare_secrets
  "$PGCTL" config validate --file "$CONFIG" >/dev/null || die "pgctl config validate failed for $CONFIG"
  local url
  url="$(sed -n 's/^DATABASE_URL=//p' "$SECRETS" | head -1)"
  [[ -n "$url" ]] || die "no DATABASE_URL in $SECRETS"
  PGCONNECT_TIMEOUT=5 psql "$url" -w -Atc "SELECT to_regclass('public.payment_attempts') IS NOT NULL" 2>/dev/null | grep -qx t \
    || die "cannot reach the migrated dev database with DATABASE_URL (set it explicitly if it needs a password)"
  local port
  for port in "${PORTS[@]}"; do
    if port_open "$port"; then
      info "port $port is in use (expected while the TS stack is running)"
    fi
  done
  if [[ -n "$(git -C "$ROOT" status --porcelain)" ]]; then
    warn "working tree is not clean; the tag will still point at HEAD"
  fi
  info "preflight OK"
}

ensure_certs() {
  local dir="$ROOT/.local/certs"
  if [[ ! -f "$dir/internal-ca.crt" && -f "$ROOT/core-back/certs/internal-ca.crt" ]]; then
    dir="$ROOT/core-back/certs"
  fi
  [[ -f "$dir/internal-ca.crt" ]] || "$PGCTL" pki dev --dir "$dir"
}

stop_ts_backends() {
  step "Stopping TS backends (portals stay up)"
  local svc pidfile pid cwd expected
  for svc in "${BACKENDS[@]}"; do
    pidfile="$TS_STATE/pids/$svc.pid"
    [[ -f "$pidfile" ]] || { info "$svc: not running"; continue; }
    pid="$(cat "$pidfile" 2>/dev/null || true)"
    if [[ "$pid" =~ ^[0-9]+$ ]] && kill -0 "$pid" 2>/dev/null; then
      cwd="$(readlink -f "/proc/$pid/cwd" 2>/dev/null || true)"
      case "$svc" in
        core-back|core-sandbox) expected="$ROOT/core-back" ;;
        *) expected="$ROOT/$svc" ;;
      esac
      if [[ "$cwd" == "$expected" ]]; then
        kill -TERM -- "-$pid" 2>/dev/null || kill -TERM "$pid" 2>/dev/null || true
        for _ in $(seq 1 20); do kill -0 "$pid" 2>/dev/null || break; sleep 0.25; done
        kill -KILL -- "-$pid" 2>/dev/null || kill -KILL "$pid" 2>/dev/null || true
        info "stopped $svc"
      else
        warn "$svc: pid $pid is not this checkout ($cwd); left alone"
      fi
    fi
    rm -f "$pidfile"
  done
}

start_rust() {
  step "Starting the Rust stack"
  local link
  for link in object-storage fake-rails-data; do
    if [[ -d "$TS_STATE/$link" ]]; then
      if [[ -d "$STATE/$link" && -z "$(ls -A "$STATE/$link" 2>/dev/null)" ]]; then rmdir "$STATE/$link"; fi
      if [[ ! -e "$STATE/$link" ]]; then
        ln -s "../codespaces/$link" "$STATE/$link"
        info "reusing TS state: $STATE/$link -> ../codespaces/$link"
      fi
    fi
  done
  : > "$LOG"
  (
    cd "$ROOT"
    PGCTL_LOCAL_STATE_DIR="$STATE" PGCTL_SECRETS_FILE="$SECRETS" \
      nohup "$PGCTL" --config "$CONFIG" local up --profile "$PROFILE" >>"$LOG" 2>&1 &
    echo $! > "$STATE/supervisor.pid"
  )
  info "supervisor pid $(cat "$STATE/supervisor.pid"), log ${LOG#"$ROOT"/}"
}

stop_rust() {
  step "Stopping the Rust stack"
  local pidfile="$STATE/supervisor.pid" pid
  if [[ -f "$pidfile" ]]; then
    pid="$(cat "$pidfile" 2>/dev/null || true)"
    if [[ "$pid" =~ ^[0-9]+$ ]] && kill -0 "$pid" 2>/dev/null && pgctl_supervisor "$pid"; then
      kill -TERM "$pid" 2>/dev/null || true
      for _ in $(seq 1 40); do kill -0 "$pid" 2>/dev/null || break; sleep 0.25; done
      kill -KILL "$pid" 2>/dev/null || true
    fi
    rm -f "$pidfile"
  fi
  if [[ -f "$STATE/run.json" ]]; then
    pid="$(sed -n 's/.*"supervisor_pid": *\([0-9]*\).*/\1/p' "$STATE/run.json" | head -1)"
    if [[ "$pid" =~ ^[0-9]+$ && "$pid" != "0" ]] && pgctl_supervisor "$pid"; then
      kill -TERM "$pid" 2>/dev/null || true
    fi
  fi
  info "stopped"
}

wait_ports() {
  local port deadline=$((SECONDS + 120)) supervisor
  supervisor="$(cat "$STATE/supervisor.pid" 2>/dev/null || true)"
  for port in "${PORTS[@]}"; do
    while ! port_open "$port"; do
      if [[ "$supervisor" =~ ^[0-9]+$ ]] && ! kill -0 "$supervisor" 2>/dev/null; then
        tail -n 40 "$LOG" 2>/dev/null || true
        warn "pgctl exited before port $port opened (see ${LOG#"$ROOT"/})"
        return 1
      fi
      if ((SECONDS >= deadline)); then
        tail -n 40 "$LOG" 2>/dev/null || true
        warn "port $port did not open within 120 s (see ${LOG#"$ROOT"/})"
        return 1
      fi
      sleep 1
    done
  done
  info "all Rust listeners are up"
}

verify() {
  step "Verifying"
  wait_ports
  if port_open 5102 && port_open 5103; then
    CODESPACES_SECRETS_FILE="$TS_STATE/secrets.env" \
      CORE_PORT=4000 SANDBOX_CORE_PORT=4005 MERCHANT_BACK_PORT=4102 CHECKOUT_BACK_PORT=4103 \
      FAKE_RAILS_BACK_PORT=4104 MERCHANT_FRONT_PORT=5102 CHECKOUT_FRONT_PORT=5103 \
      FAKE_RAILS_FRONT_PORT=5104 bun "$ROOT/scripts/codespaces-smoke.ts"
  else
    warn "portals 5102/5103 are not running; skipped the payer smoke test"
    warn "start them with: ./scripts/codespaces-start.sh start $PROFILE"
  fi
}

switch_stack() {
  [[ "${1:-}" == "--execute" ]] || { usage; echo; info "dry run: pass --execute to switch"; return 0; }
  preflight
  ensure_certs
  local tag="ts-dev-final-$(date -u +%Y%m%d%H%M%S)"
  git -C "$ROOT" tag "$tag"
  info "tagged TS: $tag"
  stop_ts_backends
  start_rust
  if ! verify; then
    warn "verification failed; restoring TypeScript"
    stop_rust
    "$ROOT/scripts/codespaces-start.sh" start "$PROFILE" || true
    die "rollback complete; see ${LOG#"$ROOT"/}"
  fi
  step "Done"
  echo "  Rust is serving the same database on the same ports."
  echo "  TS tag:   $tag"
  echo "  Rollback: $0 rollback"
  echo "  Delete:   decouple tests/CI/docs first (R4-R6), then: git tag ts-backend-final && git rm -r core-back admin-back merchant-back checkout-back fake-rails-back deploy"
}

rollback() {
  stop_rust
  "$ROOT/scripts/codespaces-start.sh" start "$PROFILE"
}

status() {
  step "Rust supervised state"
  PGCTL_LOCAL_STATE_DIR="$STATE" "$PGCTL" --config "$CONFIG" local status --file "$CONFIG" --timeout-ms 1000 || true
  step "TypeScript launcher"
  "$ROOT/scripts/codespaces-start.sh" status || true
  step "Listeners"
  local port
  for port in "${PORTS[@]}"; do
    if port_open "$port"; then printf '   %-5s open\n' "$port"; else printf '   %-5s closed\n' "$port"; fi
  done
}

main() {
  local command="${1:-preflight}"
  shift || true
  case "$command" in
    preflight) preflight ;;
    switch) switch_stack "${1:-}" ;;
    verify) verify ;;
    rollback) rollback ;;
    status) status ;;
    certs) ensure_certs ;;
    -h|--help|help) usage ;;
    *) usage; exit 1 ;;
  esac
}

main "$@"
