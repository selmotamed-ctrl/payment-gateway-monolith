# shellcheck shell=bash
# Shared helpers for the KVM lab. Source this file, never execute it.
# Every script that sources it must already have run `set -Eeuo pipefail`.

LAB_VM_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
LAB_ROOT="$(cd "$LAB_VM_DIR/.." && pwd)"
REPO_ROOT="$(cd "$LAB_ROOT/../../.." && pwd)"
LAB_STATE_DIR="${LAB_STATE_DIR:-$LAB_ROOT/.state}"
LAB_CACHE_DIR="${LAB_CACHE_DIR:-$LAB_ROOT/.cache}"
LAB_LOG_DIR="$LAB_STATE_DIR/logs"
LAB_RUN_DIR="$LAB_STATE_DIR/run"
LAB_SEED_DIR="$LAB_STATE_DIR/seeds"
LAB_DISK_DIR="$LAB_STATE_DIR/disks"
LAB_SNAPSHOT_DIR="$LAB_STATE_DIR/snapshots"
LAB_SSH_DIR="$LAB_STATE_DIR/ssh"
LAB_SSH_CONFIG="$LAB_SSH_DIR/config"
LAB_KNOWN_HOSTS="$LAB_SSH_DIR/known_hosts"
LAB_SECRETS_FILE="$LAB_STATE_DIR/secrets.env"
LAB_ENV_FILE="$LAB_STATE_DIR/lab.env"
LAB_IMAGE_DIR="$LAB_CACHE_DIR/images"

# shellcheck source=../lab.conf
source "$LAB_VM_DIR/lab.conf"

LAB_SSH_KEY="${LAB_SSH_KEY:-$LAB_SSH_DIR/id_ed25519}"

# ---------------------------------------------------------------------------
# logging
# ---------------------------------------------------------------------------
if [[ -t 2 ]]; then
  C_RESET=$'\033[0m'; C_BOLD=$'\033[1m'; C_RED=$'\033[31m'; C_GREEN=$'\033[32m'; C_YELLOW=$'\033[33m'; C_CYAN=$'\033[36m'
else
  C_RESET=""; C_BOLD=""; C_RED=""; C_GREEN=""; C_YELLOW=""; C_CYAN=""
fi

info()  { printf '%s[%s]%s %s\n' "$C_CYAN" "$(date -u +%H:%M:%S)" "$C_RESET" "$*" >&2; }
step()  { printf '\n%s==>%s %s\n' "$C_BOLD" "$C_RESET" "$*" >&2; }
ok()    { printf '  %sPASS%s  %s\n' "$C_GREEN" "$C_RESET" "$*"; }
warn()  { printf '  %sWARN%s  %s\n' "$C_YELLOW" "$C_RESET" "$*" >&2; }
die()   { printf '%sERROR%s %s\n' "$C_RED" "$C_RESET" "$*" >&2; exit 1; }

require_cmd() {
  local cmd="$1" hint="${2:-}"
  command -v "$cmd" >/dev/null 2>&1 || die "missing '$cmd'${hint:+ ($hint)}"
}

# Replace every generated secret value with [redacted:<name>] in stdin.
redact() {
  if [[ ! -f "$LAB_SECRETS_FILE" ]]; then
    cat
    return 0
  fi
  python3 - "$LAB_SECRETS_FILE" <<'PY'
import sys
secrets_path = sys.argv[1]
pairs = []
with open(secrets_path, encoding="utf-8") as handle:
    for line in handle:
        line = line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        name, value = line.split("=", 1)
        if len(value) >= 8:
            pairs.append((name, value))
text = sys.stdin.read()
for name, value in pairs:
    text = text.replace(value, "[redacted:%s]" % name)
sys.stdout.write(text)
PY
}

# ---------------------------------------------------------------------------
# directories, state and secrets
# ---------------------------------------------------------------------------
ensure_dirs() {
  umask 077
  mkdir -p "$LAB_STATE_DIR" "$LAB_SSH_DIR" "$LAB_RUN_DIR" "$LAB_LOG_DIR" \
    "$LAB_SEED_DIR" "$LAB_DISK_DIR" "$LAB_SNAPSHOT_DIR" "$LAB_IMAGE_DIR"
  chmod 700 "$LAB_STATE_DIR" "$LAB_SSH_DIR" "$LAB_RUN_DIR" "$LAB_LOG_DIR" \
    "$LAB_SNAPSHOT_DIR" "$LAB_DISK_DIR" 2>/dev/null || true
}

state_get() {
  local name="$1" default="${2:-}"
  if [[ -f "$LAB_STATE_DIR/$name" ]]; then
    cat "$LAB_STATE_DIR/$name"
  else
    printf '%s' "$default"
  fi
}

state_set() {
  local name="$1" value="$2"
  mkdir -p "$LAB_STATE_DIR"
  printf '%s\n' "$value" >"$LAB_STATE_DIR/$name"
  chmod 600 "$LAB_STATE_DIR/$name"
}

rand_secret() {
  local length="${1:-32}"
  python3 - "$length" <<'PY'
import secrets, sys
sys.stdout.write(secrets.token_urlsafe(int(sys.argv[1])))
PY
}

rand_hex() {
  local bytes="${1:-32}"
  python3 - "$bytes" <<'PY'
import secrets, sys
sys.stdout.write(secrets.token_hex(int(sys.argv[1])))
PY
}

ensure_lab_env() {
  [[ -f "$LAB_ENV_FILE" ]] && return 0
  umask 077
  {
    printf '# Non-secret lab metadata. Mode 0600, git-ignored.\n'
    printf 'LAB_NAME=%s\n' "$LAB_NAME"
    printf 'LAB_CREATED_AT=%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
    printf 'LAB_TRANSPORT=%s\n' "${LAB_TRANSPORT:-socket}"
  } >"$LAB_ENV_FILE"
  chmod 600 "$LAB_ENV_FILE"
}

ensure_secrets() {
  ensure_dirs
  if [[ -f "$LAB_SECRETS_FILE" ]]; then
    chmod 600 "$LAB_SECRETS_FILE"
    ensure_lab_env
    return 0
  fi
  umask 077
  local created
  created="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  {
    printf '# Generated per lab by tools/lab/vm. Mode 0600, git-ignored. Never commit.\n'
    printf 'LAB_GENERATED_AT=%s\n' "$created"
    printf 'LAB_DB_OWNER_PASSWORD=%s\n' "$(rand_secret 30)"
    printf 'LAB_DB_APP_PASSWORD=%s\n' "$(rand_secret 30)"
    printf 'LAB_DB_REPLICATION_PASSWORD=%s\n' "$(rand_secret 30)"
    printf 'LAB_REDIS_PASSWORD=%s\n' "$(rand_secret 30)"
    printf 'LAB_KMS_MASTER_KEY=%s\n' "$(rand_hex 32)"
    printf 'LAB_BACKUP_ENCRYPTION_KEY=%s\n' "$(rand_hex 32)"
    printf 'LAB_OBJECT_STORAGE_KEK=%s\n' "$(rand_hex 32)"
    printf 'LAB_FAKE_RAILS_API_KEY=%s\n' "$(rand_secret 30)"
    printf 'LAB_S3_ACCESS_KEY=%s\n' "$(python3 -c 'import secrets,string; print("LAB"+secrets.token_hex(8).upper())')"
    printf 'LAB_S3_SECRET_KEY=%s\n' "$(rand_secret 40)"
  } >"$LAB_SECRETS_FILE"
  chmod 600 "$LAB_SECRETS_FILE"

  ensure_lab_env
  info "generated per-lab secrets at $LAB_SECRETS_FILE (0600); values are never printed"
}

load_secrets() {
  ensure_secrets
  # shellcheck disable=SC1090
  source "$LAB_SECRETS_FILE"
}

ensure_ssh_key() {
  ensure_dirs
  if [[ ! -f "$LAB_SSH_KEY" ]]; then
    require_cmd ssh-keygen
    mkdir -p "$(dirname "$LAB_SSH_KEY")"
    ssh-keygen -q -t ed25519 -N "" -C "pg-lab-vm-$LAB_NAME" -f "$LAB_SSH_KEY"
    info "generated lab SSH key $LAB_SSH_KEY (0600)"
  fi
  chmod 600 "$LAB_SSH_KEY" 2>/dev/null || true
  if [[ ! -f "$LAB_SSH_KEY.pub" ]]; then
    ssh-keygen -y -f "$LAB_SSH_KEY" >"$LAB_SSH_KEY.pub"
    chmod 644 "$LAB_SSH_KEY.pub"
  fi
}

# ---------------------------------------------------------------------------
# VM identity helpers
# ---------------------------------------------------------------------------
vm_index_by_name() {
  local wanted="$1" i
  for i in "${!VM_NAMES[@]}"; do
    if [[ "$wanted" == "${VM_IDS[$i]}" || "$wanted" == "${VM_NAMES[$i]}" || "$wanted" == "$i" ]]; then
      printf '%s' "$i"
      return 0
    fi
  done
  return 1
}

vm_ports() {
  case "$1" in
    0) printf '%s\n' "${VM_PORTS_STORE[@]}" ;;
    1) printf '%s\n' "${VM_PORTS_CORE[@]}" ;;
    2) printf '%s\n' "${VM_PORTS_BACKUP[@]}" ;;
    *) return 1 ;;
  esac
}

vm_pid_file()   { printf '%s/%s.pid' "$LAB_RUN_DIR" "${VM_NAMES[$1]}"; }
vm_qmp_socket() { printf '%s/%s.qmp' "$LAB_RUN_DIR" "${VM_NAMES[$1]}"; }
vm_log_file()   { printf '%s/%s.log' "$LAB_LOG_DIR" "${VM_NAMES[$1]}"; }
vm_disk_file()  { printf '%s/%s.qcow2' "$LAB_DISK_DIR" "${VM_NAMES[$1]}"; }
vm_seed_dir()   { printf '%s/%s' "$LAB_SEED_DIR" "${VM_NAMES[$1]}"; }
vm_seed_iso()   { printf '%s/%s.iso' "$LAB_SEED_DIR" "${VM_NAMES[$1]}"; }
vm_tap_name()   { printf '%s%s' "$LAB_TAP_PREFIX" "$1"; }

pid_alive() { [[ -n "${1:-}" ]] && kill -0 "$1" 2>/dev/null; }

pid_is_qemu() {
  local pid="$1" name="$2" cmdline
  [[ -r "/proc/$pid/cmdline" ]] || return 1
  cmdline="$(tr '\0' ' ' <"/proc/$pid/cmdline")"
  [[ "$cmdline" == *"$name"* ]]
}

vm_running() {
  local idx="$1" pidfile pid
  pidfile="$(vm_pid_file "$idx")"
  [[ -f "$pidfile" ]] || return 1
  pid="$(cat "$pidfile" 2>/dev/null || true)"
  pid_alive "$pid" && pid_is_qemu "$pid" "${VM_NAMES[$idx]}"
}

vm_pid() {
  cat "$(vm_pid_file "$1")" 2>/dev/null || true
}

qmp_cmd() {
  local idx="$1"; shift
  local sock
  sock="$(vm_qmp_socket "$idx")"
  python3 "$LAB_VM_DIR/lib/qmp.py" "$sock" "$@"
}

# ---------------------------------------------------------------------------
# SSH
# ---------------------------------------------------------------------------
ssh_opts() {
  SSH_OPTS=(
    -F "$LAB_SSH_CONFIG"
    -o BatchMode=yes
    -o ConnectTimeout=5
    -o ServerAliveInterval=15
    -o ServerAliveCountMax=3
    -o StrictHostKeyChecking=accept-new
    -o UserKnownHostsFile="$LAB_KNOWN_HOSTS"
    -o LogLevel=ERROR
  )
}

ssh_vm() {
  local idx="$1"; shift
  [[ -f "$LAB_SSH_CONFIG" ]] || die "missing $LAB_SSH_CONFIG; run ./render-configs.sh"
  ssh_opts
  ssh "${SSH_OPTS[@]}" "${VM_NAMES[$idx]}" "$@"
}

ssh_vm_quiet() {
  local timeout_s="$1" idx="$2"; shift 2
  # `timeout` can only exec an external binary, not a shell function, so build the
  # SSH invocation directly instead of calling `ssh_vm`.
  [[ -f "$LAB_SSH_CONFIG" ]] || { warn "missing $LAB_SSH_CONFIG; run ./render-configs.sh"; return 1; }
  ssh_opts
  timeout "$timeout_s" ssh "${SSH_OPTS[@]}" "${VM_NAMES[$idx]}" "$@" 2>/dev/null || return $?
}

wait_ssh() {
  local idx="$1" timeout_s="${2:-$LAB_BOOT_TIMEOUT}" deadline
  deadline=$(( $(date +%s) + timeout_s ))
  while (( $(date +%s) < deadline )); do
    if ssh_vm_quiet 4 "$idx" true; then
      return 0
    fi
    sleep 3
  done
  return 1
}

wait_cloud_init() {
  local idx="$1" timeout_s="${2:-$LAB_CLOUD_INIT_TIMEOUT}" deadline out
  deadline=$(( $(date +%s) + timeout_s ))
  while (( $(date +%s) < deadline )); do
    out="$(ssh_vm_quiet 8 "$idx" 'cloud-init status --format=json 2>/dev/null' || true)"
    if grep -Eq '"status"[[:space:]]*:[[:space:]]*"done"' <<<"$out"; then
      return 0
    fi
    if grep -Eq '"status"[[:space:]]*:[[:space:]]*"error"' <<<"$out"; then
      warn "$(vm_name "$idx") cloud-init reported an error"
      return 2
    fi
    sleep 4
  done
  warn "$(vm_name "$idx") cloud-init did not finish within ${timeout_s}s"
  return 1
}

vm_name() { printf '%s' "${VM_NAMES[$1]}"; }

# ---------------------------------------------------------------------------
# Host ports
# ---------------------------------------------------------------------------
port_free() {
  local ip="$1" port="$2"
  python3 - "$ip" "$port" <<'PY' 2>/dev/null
import socket, sys
sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
try:
    sock.bind((sys.argv[1], int(sys.argv[2])))
except OSError:
    sys.exit(1)
finally:
    sock.close()
PY
}

check_forwarded_ports() {
  local idx="$1" ip port failed=0
  [[ "${LAB_TRANSPORT:-socket}" == "socket" ]] || return 0
  ip="${VM_LOOPBACK_IPS[$idx]}"
  for port in $(vm_ports "$idx") "${VM_SSH_PORTS[$idx]}"; do
    if ! port_free "$ip" "$port"; then
      warn "$ip:$port is already in use on the host"
      failed=1
    fi
  done
  return "$failed"
}

# ---------------------------------------------------------------------------
# QEMU prerequisites
# ---------------------------------------------------------------------------
ensure_qemu() {
  require_cmd qemu-system-x86_64 "install qemu-system-x86 (Arch: sudo pacman -S --needed qemu-system-x86 qemu-img libisoburn)"
  require_cmd qemu-img       "install qemu-img"
  require_cmd python3
  require_cmd curl
  require_cmd ssh
  require_cmd ssh-keygen
  [[ -e /dev/kvm ]] || die "/dev/kvm is missing: enable KVM in the kernel (Arch: modprobe kvm_intel|kvm_amd)"
  [[ -r /dev/kvm && -w /dev/kvm ]] || die "/dev/kvm is not readable/writable: sudo usermod -aG kvm \$USER and log in again"
  local version
  version="$(qemu-system-x86_64 --version | head -n1)"
  info "$version"
}

require_bridge_privileges() {
  [[ "${LAB_TRANSPORT:-socket}" == "bridge" ]] || return 0
  [[ "$(id -u)" -eq 0 ]] || die "bridge transport needs root for tap/bridge creation: sudo $0 $*"
}
