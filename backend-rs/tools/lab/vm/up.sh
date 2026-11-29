#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"
# shellcheck source=lib/image.sh
source "$LAB_VM_DIR/lib/image.sh"
# shellcheck source=lib/cloud-init.sh
source "$LAB_VM_DIR/lib/cloud-init.sh"
# shellcheck source=lib/network.sh
source "$LAB_VM_DIR/lib/network.sh"
# shellcheck source=lib/vm.sh
source "$LAB_VM_DIR/lib/vm.sh"
# shellcheck source=lib/smoke.sh
source "$LAB_VM_DIR/lib/smoke.sh"

usage() {
  cat <<'EOF'
Usage: ./up.sh [options]

Boots pg-lab-store, pg-lab-core and pg-lab-backup. On the first boot the lab
starts with egress enabled so cloud-init can install its packages, then it is
restarted with egress blocked (unless --keep-online).

Options:
  --online            boot with guest egress enabled (package installs)
  --offline           boot with guest egress blocked
  --keep-online       do not auto-restart offline after a first online boot
  --recreate          delete the three overlays and cloud-init seeds first
  --smoke             run the SSH/network/egress smoke checks after boot
  --no-smoke          skip the automatic smoke run on a first boot
  --no-wait           return immediately after QEMU starts (no SSH wait)
  --socket            use QEMU multicast L2 + loopback forwards (default)
  --bridge            use a host bridge at 10.77.0.1 (requires root)
  --transport MODE    socket or bridge
  --destroy           stop and delete every disk/seed/network (keep image)
  -h, --help          this help

Examples:
  ./up.sh --smoke
  ./up.sh --online            # then ./packages.sh store --pgdg; ./net.sh off
  sudo ./up.sh --bridge --smoke
  ./up.sh --destroy
EOF
}

ONLINE=""
KEEP_ONLINE=0
RECREATE=0
SMOKE=0
SMOKE_ON_FRESH=1
NO_WAIT=0
TRANSPORT=""

while (($#)); do
  case "$1" in
    --online) ONLINE=1; shift ;;
    --offline) ONLINE=0; shift ;;
    --keep-online) KEEP_ONLINE=1; shift ;;
    --recreate) RECREATE=1; shift ;;
    --smoke) SMOKE=1; shift ;;
    --no-smoke) SMOKE=0; SMOKE_ON_FRESH=0; shift ;;
    --no-wait) NO_WAIT=1; shift ;;
    --socket) TRANSPORT="socket"; shift ;;
    --bridge) TRANSPORT="bridge"; shift ;;
    --transport) TRANSPORT="${2:?--transport needs socket|bridge}"; shift 2 ;;
    --transport=*) TRANSPORT="${1#*=}"; shift ;;
    --destroy) shift; exec "$LAB_VM_DIR/down.sh" --destroy "$@" ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown option '$1' (see --help)" ;;
  esac
done

TRANSPORT="${TRANSPORT:-$(state_get transport "${LAB_TRANSPORT:-socket}")}"
[[ "$TRANSPORT" == "socket" || "$TRANSPORT" == "bridge" ]] || die "transport must be socket or bridge (got '$TRANSPORT')"
LAB_TRANSPORT="$TRANSPORT"

if [[ "$LAB_TRANSPORT" == "bridge" ]]; then
  [[ "$(id -u)" -eq 0 ]] || die "bridge transport needs root: sudo $0 --bridge"
fi

ensure_qemu
ensure_dirs
ensure_ssh_key
ensure_secrets

step "base image"
BASE_IMAGE="$(image_fetch)"

if [[ "$RECREATE" == "1" ]]; then
  for idx in "${!VM_NAMES[@]}"; do
    if vm_running "$idx"; then
      die "$(vm_name "$idx") is running; run ./down.sh before --recreate"
    fi
  done
  for idx in "${!VM_NAMES[@]}"; do
    disk_remove "$idx"
    rm -rf "$(vm_seed_dir "$idx")"
    rm -f "$(vm_seed_iso "$idx")"
  done
  rm -f "$LAB_KNOWN_HOSTS"
  info "removed the old known_hosts entries (the recreated guests get new host keys)"
  info "matrix/deploy SSH uses ~/.ssh/known_hosts; if it complains, run:"
  info "  ssh-keygen -R '[127.0.0.11]:22011'; ssh-keygen -R '[127.0.0.12]:22012'; ssh-keygen -R '[127.0.0.13]:22013'"
fi

FRESH=0
for idx in "${!VM_NAMES[@]}"; do
  [[ -f "$(vm_disk_file "$idx")" ]] || FRESH=1
done

RUNNING=0
for idx in "${!VM_NAMES[@]}"; do
  if vm_running "$idx"; then
    RUNNING=$((RUNNING + 1))
  fi
done
if [[ "$RUNNING" -gt 0 && "$FRESH" -eq 1 ]]; then
  die "the lab is partially booted (some disks missing); run ./down.sh first"
fi
if [[ "$FRESH" -eq 1 ]]; then
  rm -f "$LAB_KNOWN_HOSTS"
fi

step "cloud-init seeds"
render_all_cloud_init

step "ssh and lab configuration"
"$LAB_VM_DIR/render-configs.sh" --mode "$LAB_TRANSPORT" >/dev/null
ensure_disks "$BASE_IMAGE"

AUTO_OFFLINE=0
CURRENT_MODE="$(state_get net-mode offline)"
DESIRED_MODE="$([[ "${ONLINE:-0}" == "1" ]] && echo online || echo offline)"
RESTART=0

if [[ "$RUNNING" -gt 0 ]]; then
  if [[ -n "$ONLINE" && "$DESIRED_MODE" != "$CURRENT_MODE" ]]; then
    info "requested egress mode differs from the running lab; restarting the guests"
    RESTART=1
  else
    ONLINE="$([[ "$CURRENT_MODE" == "online" ]] && echo 1 || echo 0)"
    info "reusing the running lab ($CURRENT_MODE egress)"
  fi
else
  if [[ -z "$ONLINE" ]]; then
    if [[ "$FRESH" -eq 1 ]]; then
      ONLINE=1
      AUTO_OFFLINE=1
      info "first boot: egress enabled for cloud-init package installation"
    else
      ONLINE=0
    fi
  fi
fi

LAB_NET_ONLINE="${ONLINE:-0}"
network_up
if [[ "$LAB_TRANSPORT" == "bridge" && "$LAB_NET_ONLINE" != "1" ]]; then
  bridge_nat_off
fi

if [[ "$RESTART" == "1" ]]; then
  stop_all 0
  start_all "${ONLINE:-0}"
else
  for idx in "${!VM_NAMES[@]}"; do
    if ! vm_running "$idx"; then
      start_vm "$idx" "${ONLINE:-0}"
    fi
  done
fi

state_set transport "$LAB_TRANSPORT"
state_set net-mode "$([[ "${ONLINE:-0}" == "1" ]] && echo online || echo offline)"

if [[ "$NO_WAIT" == "1" ]]; then
  warn "returning without waiting (--no-wait); SSH may not be ready yet"
  if [[ "$AUTO_OFFLINE" == "1" && "$KEEP_ONLINE" != "1" ]]; then
    warn "first boot stays online until you run ./net.sh off (after cloud-init finishes)"
  fi
  exit 0
fi

step "waiting for SSH"
wait_all_ssh "$LAB_BOOT_TIMEOUT"

if [[ "$FRESH" -eq 1 ]]; then
  step "waiting for cloud-init (package installation)"
  wait_all_cloud_init "$LAB_CLOUD_INIT_TIMEOUT"
fi

if [[ "$AUTO_OFFLINE" == "1" && "$KEEP_ONLINE" != "1" ]]; then
  step "cloud-init finished; restarting with egress blocked"
  stop_all 0
  ONLINE=0
  LAB_NET_ONLINE=0
  [[ "$LAB_TRANSPORT" == "bridge" ]] && bridge_nat_off
  start_all 0
  state_set net-mode offline
  wait_all_ssh "$LAB_BOOT_TIMEOUT"
fi

step "lab ready"
printf '  %-16s %-18s %s\n' "VM" "SSH" "LAN"
for idx in "${!VM_NAMES[@]}"; do
  printf '  %-16s %-18s %s\n' "${VM_NAMES[$idx]}" "$(ssh_target_label "$idx")" "${VM_IPS[$idx]}/24"
done
printf '  transport: %s   egress: %s\n' "$LAB_TRANSPORT" "$(state_get net-mode offline)"
printf '  ssh config: %s\n' "$LAB_SSH_CONFIG"
printf '  next: ./status.sh   ./render-configs.sh --mode %s\n' "$LAB_TRANSPORT"

if [[ "$SMOKE" == "1" || ( "$SMOKE_ON_FRESH" == "1" && "$FRESH" -eq 1 ) ]]; then
  smoke_run
fi
