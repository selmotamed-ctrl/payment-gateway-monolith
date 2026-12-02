#!/usr/bin/env bash
#
# Inspect the Rust/ntex development stack (read-only).
#
# The TypeScript backends, their PM2 supervisor and the `deploy/` tree have been retired. There is
# no second stack to cut over from; this historical script now only validates the checkout and
# prints the exact `pgctl local` command to run. It never starts, stops or tags a process.
#
#   ./scripts/dev-cutover-to-rust.sh preflight   # binaries, config, PKI and database reachability
#   ./scripts/dev-cutover-to-rust.sh status      # loopback listener table (read-only)
#   ./scripts/dev-cutover-to-rust.sh verify      # pgctl local smoke against the running stack
#   ./scripts/dev-cutover-to-rust.sh start       # print the `pgctl local up` command
#   ./scripts/dev-cutover-to-rust.sh stop        # print the `pgctl local down` command
#   ./scripts/dev-cutover-to-rust.sh certs       # check the dev PKI (prints `pgctl pki dev` if absent)
#   ./scripts/dev-cutover-to-rust.sh switch      # compatibility alias of start
#   ./scripts/dev-cutover-to-rust.sh rollback    # compatibility alias of stop
#
# `pgctl local` owns the processes, the state directory and the certificates; see
# `docs/runbooks/dev-cutover-to-rust.md`.
set -euo pipefail
umask 077

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STATE="${PGCTL_LOCAL_STATE_DIR:-$ROOT/.local/pgctl-local}"
CONFIG="${PGCTL_LOCAL_CONFIG:-$STATE/pgctl.toml}"
SECRETS="${PGCTL_SECRETS_FILE:-$STATE/secrets.env}"
PGCTL="${PGCTL_BIN:-$ROOT/backend-rs/target/release/pgctl}"
BIN_DIR="${PGCTL_LOCAL_BIN_DIR:-$ROOT/backend-rs/target/release}"
PROFILE="${PGCTL_LOCAL_PROFILE:-full}"
CERT_DIR="${PGCTL_LOCAL_CERT_DIR:-$ROOT/.local/certs}"
PORTS=(4000 4005 4101 4102 4103 4104 4090 4095)

step() { printf '\n\033[1;36m== %s ==\033[0m\n' "$1"; }
info() { printf '   %s\n' "$1"; }
warn() { printf '\033[1;33mWARN:\033[0m %s\n' "$1" >&2; }
die() { printf '\033[1;31mERROR:\033[0m %s\n' "$1" >&2; exit 1; }
usage() { sed -n '3,19p' "${BASH_SOURCE[0]}" | sed -n 's/^# \{0,1\}//p'; }

port_open() { (exec 3<>"/dev/tcp/127.0.0.1/$1") >/dev/null 2>&1; }

config_hint() {
  info "cp $ROOT/backend-rs/pgctl.dev.toml.example $CONFIG && chmod 600 $CONFIG"
}

preflight() {
  step "Preflight (read-only)"
  command -v psql >/dev/null || die "psql is required"
  [[ -x "$PGCTL" ]] || die "missing $PGCTL - run: cd backend-rs && cargo build --release --workspace"
  local binary
  for binary in core-rs admin-edge merchant-edge checkout-edge fake-rails-rs backup-daemon-rs \
    object-storage-daemon-rs wal-fetch; do
    [[ -x "$BIN_DIR/$binary" ]] || die "missing $BIN_DIR/$binary - run: cd backend-rs && cargo build --release --workspace"
  done
  if [[ ! -f "$CONFIG" ]]; then
    warn "no desired-state document at $CONFIG; create it with:"
    config_hint
  else
    "$PGCTL" config validate --file "$CONFIG" >/dev/null || die "pgctl config validate failed for $CONFIG"
  fi
  if [[ ! -f "$CERT_DIR/internal-ca.crt" ]]; then
    warn "no development PKI in $CERT_DIR; run: $PGCTL pki dev --dir $CERT_DIR"
  fi
  if [[ ! -f "$SECRETS" ]]; then
    warn "no secret store at $SECRETS (set PGCTL_SECRETS_FILE or create it with: $PGCTL secrets init --store $SECRETS)"
  fi
  local url
  url="${DATABASE_URL:-$(sed -n 's/^DATABASE_URL=//p' "$SECRETS" 2>/dev/null | head -1)}"
  if [[ -n "$url" ]]; then
    PGCONNECT_TIMEOUT=5 psql "$url" -w -Atc "SELECT to_regclass('public.payment_attempts') IS NOT NULL" 2>/dev/null | grep -qx t \
      || die "cannot reach the migrated database (schema v48); run: cd backend-rs && cargo run -p core-rs -- migrate deploy"
    info "database reachable (schema v48)"
  else
    warn "no DATABASE_URL or secret store database URL; skipped the database probe"
  fi
  info "preflight OK (config $CONFIG, profile $PROFILE)"
  info "start it with: $PGCTL --config $CONFIG local up --profile $PROFILE"
}

status() {
  step "Local listener table"
  if [[ -f "$STATE/run.json" ]]; then
    PGCTL_LOCAL_STATE_DIR="$STATE" "$PGCTL" --config "$CONFIG" local status --file "$CONFIG" || true
  else
    info "no state at $STATE/run.json; the stack is not running through pgctl local"
  fi
  step "Ports"
  local port
  for port in "${PORTS[@]}"; do
    if port_open "$port"; then printf '   %-5s open\n' "$port"; else printf '   %-5s closed\n' "$port"; fi
  done
}

verify() {
  step "Smoke (running stack)"
  [[ -f "$CONFIG" ]] || die "missing $CONFIG; run preflight first"
  "$PGCTL" --config "$CONFIG" local smoke --file "$CONFIG"
}

start_hint() {
  step "Rust stack (run the printed command)"
  if [[ ! -f "$CONFIG" ]]; then
    info "create the desired-state document first:"
    config_hint
  fi
  info "PGCTL_LOCAL_STATE_DIR=$STATE PGCTL_SECRETS_FILE=$SECRETS $PGCTL --config $CONFIG local up --profile $PROFILE"
  info "the supervisor writes $STATE/run.json and keeps serving until '$PGCTL local down'"
  if [[ -f "$STATE/run.json" ]]; then
    warn "a run state already exists; check 'status' before starting a second supervisor"
  fi
}

stop_hint() {
  step "Stop the Rust stack"
  info "PGCTL_LOCAL_STATE_DIR=$STATE $PGCTL --config $CONFIG local down"
}

certs() {
  step "Development PKI"
  if [[ -f "$CERT_DIR/internal-ca.crt" ]]; then
    info "present: $CERT_DIR/internal-ca.crt"
    info "inspect with: $PGCTL pki inventory --dir $CERT_DIR"
  else
    warn "absent; issue it with: $PGCTL pki dev --dir $CERT_DIR"
  fi
}

main() {
  local command="${1:-preflight}"
  [[ $# -gt 0 ]] && shift
  case "$command" in
    preflight) preflight ;;
    status) status ;;
    verify|smoke) verify ;;
    start|up|switch) start_hint ;;
    stop|down|rollback) stop_hint ;;
    certs) certs ;;
    -h|--help|help) usage ;;
    *) usage; exit 1 ;;
  esac
}

main "$@"
