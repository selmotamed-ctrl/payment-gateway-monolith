#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"
# shellcheck source=lib/network.sh
source "$LAB_VM_DIR/lib/network.sh"
# shellcheck source=lib/vm.sh
source "$LAB_VM_DIR/lib/vm.sh"

usage() {
  cat <<'EOF'
Usage: ./down.sh [--destroy] [--force] [--keep-disks]

Stops the three VMs gracefully (ACPI powerdown, then QEMU quit, then SIGTERM).
  --destroy      delete the VM disks, seeds, snapshots, keys and secrets
  --keep-disks   with --destroy, keep the qcow2 overlays
  --force        skip the graceful ACPI wait

The cached base image in tools/lab/.cache/images is always kept; remove it
with ./image.sh clean when no overlays reference it.
EOF
}

DESTROY=0
FORCE=0
KEEP_DISKS=0
while (($#)); do
  case "$1" in
    --destroy) DESTROY=1; shift ;;
    --force) FORCE=1; shift ;;
    --keep-disks) KEEP_DISKS=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown option '$1' (see --help)" ;;
  esac
done

TRANSPORT="$(state_get transport "${LAB_TRANSPORT:-socket}")"
LAB_TRANSPORT="$TRANSPORT"
if [[ "$LAB_TRANSPORT" == "bridge" && "$(id -u)" -ne 0 ]]; then
  die "the bridge transport was created as root; stop it with sudo $0 $*"
fi

step "stopping the lab"
stop_all "$FORCE"

step "network"
network_down

if [[ "$DESTROY" == "1" ]]; then
  step "destroying lab state"
  for idx in "${!VM_NAMES[@]}"; do
    rm -rf "$(vm_seed_dir "$idx")"
    rm -f "$(vm_seed_iso "$idx")"
    if [[ "$KEEP_DISKS" != "1" ]]; then
      disk_remove "$idx"
    fi
  done
  rm -rf "$LAB_SNAPSHOT_DIR" "$LAB_RUN_DIR" "$LAB_LOG_DIR" "$LAB_SEED_DIR" "$LAB_STATE_DIR/config"
  rm -f "$LAB_STATE_DIR/net-mode" "$LAB_STATE_DIR/transport" "$LAB_STATE_DIR/ip-forward-original"
  if [[ "$KEEP_DISKS" == "1" ]]; then
    info "kept $LAB_SSH_DIR and $LAB_SECRETS_FILE because --keep-disks preserves the guests"
  else
    rm -rf "$LAB_SSH_DIR"
    rm -f "$LAB_SECRETS_FILE" "$LAB_ENV_FILE"
  fi
  if [[ "$KEEP_DISKS" != "1" ]]; then
    rmdir "$LAB_DISK_DIR" 2>/dev/null || true
  fi
  info "removed disks, seeds, snapshots, SSH keys, secrets and network state"
  info "cached base image kept under $LAB_IMAGE_DIR"
else
  rm -f "$LAB_RUN_DIR"/*.pid "$LAB_RUN_DIR"/*.qmp 2>/dev/null || true
  state_set net-mode offline
  info "VMs stopped; disks and state kept (use ./down.sh --destroy to remove them)"
fi
