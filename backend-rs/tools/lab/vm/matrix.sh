#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"

usage() {
  cat <<'EOF'
Usage: ./matrix.sh <validate|plan|bootstrap|run|teardown>

Thin wrapper around `pgctl lab` using the rendered socket/bridge lab config.
`validate` and `plan` are read-only; `bootstrap` verifies SSH, sudo, peer keys
and the lab marker; `run` performs a real deploy and is gated behind
LAB_ALLOW_MATRIX_RUN=1.

Examples:
  ./matrix.sh validate
  PGCTL_LAB_TOPOLOGIES=mesh ./matrix.sh plan
  ./matrix.sh bootstrap
  LAB_ALLOW_MATRIX_RUN=1 PGCTL_LAB_INTENSITY=smoke ./matrix.sh run
  ./matrix.sh teardown
EOF
}

command="${1:-validate}"; shift || true
case "$command" in
  validate|plan|bootstrap|run|teardown) ;;
  -h|--help) usage; exit 0 ;;
  *) usage; exit 2 ;;
esac
if [[ "$command" == "run" && "${LAB_ALLOW_MATRIX_RUN:-0}" != "1" ]]; then
  die "refusing a real deploy; set LAB_ALLOW_MATRIX_RUN=1 to run the matrix deploy"
fi
require_cmd cargo

mode="$(state_get transport "${LAB_TRANSPORT:-socket}")"
config="${LAB_MATRIX_CONFIG:-$LAB_STATE_DIR/config/lab.$mode.json}"
if [[ ! -f "$config" ]]; then
  info "config $config is missing; rendering it"
  "$LAB_VM_DIR/render-configs.sh" --mode "$mode" >/dev/null
fi

cd "$REPO_ROOT/backend-rs"
exec cargo run -p pgctl -- --config "$config" lab "$command" "$@"
