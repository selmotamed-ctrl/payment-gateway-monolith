#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"

usage() {
  cat <<'EOF'
Usage: ./net.sh status|on|off

on   restart the lab with QEMU egress enabled (package installs, apt, git)
off  restart the lab with QEMU egress blocked (normal operation)

In bridge mode the host also installs/removes NAT. Restarting the guests is
required because QEMU's `restrict` is a boot-time option; expect ~20-40 s of
downtime. For a first boot the harness enables egress automatically and
restarts offline after cloud-init.
EOF
}

command="${1:-status}"
current="$(state_get net-mode offline)"
all_running() {
  local idx
  for idx in "${!VM_NAMES[@]}"; do
    vm_running "$idx" || return 1
  done
  return 0
}
case "$command" in
  status)
    printf 'egress: %s\n' "$current"
    printf 'transport: %s\n' "$(state_get transport "${LAB_TRANSPORT:-socket}")"
    ;;
  on)
    if [[ "$current" == "online" ]] && all_running; then
      info "egress is already online"
      exit 0
    fi
    info "restarting the lab with egress enabled (package installs)"
    "$LAB_VM_DIR/down.sh"
    exec "$LAB_VM_DIR/up.sh" --online --keep-online
    ;;
  off)
    if [[ "$current" == "offline" ]] && all_running; then
      info "egress is already offline"
      exit 0
    fi
    info "restarting the lab with egress blocked"
    "$LAB_VM_DIR/down.sh"
    exec "$LAB_VM_DIR/up.sh" --offline
    ;;
  -h|--help) usage ;;
  *) usage; exit 2 ;;
esac
