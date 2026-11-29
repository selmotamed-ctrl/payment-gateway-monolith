#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"

usage() {
  cat <<'EOF'
Usage: ./hostkeys.sh

Prints each VM's ED25519 host-key fingerprint and a ready-to-run
`pgctl hosts enrol` command. pgctl pins host keys in ~/.config/pgctl/known_hosts;
the TypeScript matrix/deploy engine accepts new keys on first use.
EOF
}

[[ "${1:-}" == "-h" || "${1:-}" == "--help" ]] && { usage; exit 0; }

mode="$(state_get transport "${LAB_TRANSPORT:-socket}")"
config="${LAB_PGCTL_CONFIG:-$LAB_STATE_DIR/config/pgctl.$mode.toml}"
[[ -f "$config" ]] || die "missing $config; run ./render-configs.sh --mode $mode"
require_cmd ssh-keyscan
require_cmd ssh-keygen

for idx in "${!VM_NAMES[@]}"; do
  if [[ "$mode" == "socket" ]]; then
    host="${VM_LOOPBACK_IPS[$idx]}"
    port="${VM_SSH_PORTS[$idx]}"
  else
    host="${VM_IPS[$idx]}"
    port=22
  fi
  keyscan="$(ssh-keyscan -T 5 -t ed25519 -p "$port" "$host" 2>/dev/null || true)"
  if [[ -z "$keyscan" ]]; then
    warn "${VM_NAMES[$idx]}: no host key at $host:$port (is the VM running?)"
    continue
  fi
  fingerprint="$(printf '%s\n' "$keyscan" | ssh-keygen -lf /dev/stdin 2>/dev/null | awk 'NR==1 {print $2}')"
  printf '%s  %s\n' "${VM_NAMES[$idx]}" "${fingerprint:-unknown}"
  printf '  pgctl hosts enrol --file %q --host %q --fingerprint %q\n' "$config" "${VM_NAMES[$idx]}" "$fingerprint"
done
