#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"

usage() {
  cat <<'EOF'
Usage: ./ssh.sh <store|core|backup|all> [command ...]

Without a command an interactive shell opens. `all` requires a command and
runs it sequentially on every VM. Uses the generated .state/ssh/config with
StrictHostKeyChecking=accept-new and the lab-only known_hosts file.
EOF
}

[[ $# -ge 1 ]] || { usage; exit 2; }
target="$1"; shift
[[ -f "$LAB_SSH_CONFIG" ]] || die "missing $LAB_SSH_CONFIG; run ./render-configs.sh"

if [[ "$target" == "all" ]]; then
  [[ $# -ge 1 ]] || die "target 'all' needs a command"
  for idx in "${!VM_NAMES[@]}"; do
    printf '\n== %s ==\n' "${VM_NAMES[$idx]}"
    ssh_vm "$idx" "$@"
  done
  exit 0
fi

idx="$(vm_index_by_name "$target")" || die "unknown VM '$target' (store|core|backup|all)"
ssh_vm "$idx" "$@"
