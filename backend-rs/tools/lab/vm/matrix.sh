#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"

usage() {
  cat <<'EOF'
Usage: ./matrix.sh <validate|plan|bootstrap|run|teardown|schema> [args ...]

Thin wrapper around deploy/test-matrix/cli.ts using the rendered socket/bridge
lab config. `plan` and `validate` are read-only; `bootstrap` verifies SSH,
sudo, peer keys and the lab marker; `run` performs a real deploy and is
therefore gated behind LAB_ALLOW_MATRIX_RUN=1.

Examples:
  ./matrix.sh validate
  ./matrix.sh plan --topologies=mesh
  ./matrix.sh bootstrap
  LAB_ALLOW_MATRIX_RUN=1 ./matrix.sh run --topologies=mesh --intensity=smoke
  ./matrix.sh teardown
EOF
}

command="${1:-validate}"; shift || true
case "$command" in
  validate|plan|bootstrap|run|teardown|schema) ;;
  -h|--help) usage; exit 0 ;;
  *) usage; exit 2 ;;
esac
if [[ "$command" == "run" && "${LAB_ALLOW_MATRIX_RUN:-0}" != "1" ]]; then
  die "refusing a real deploy; set LAB_ALLOW_MATRIX_RUN=1 to run the matrix deploy"
fi
require_cmd bun

mode="$(state_get transport "${LAB_TRANSPORT:-socket}")"
config="${LAB_MATRIX_CONFIG:-$LAB_STATE_DIR/config/lab.$mode.json}"
if [[ "$command" != "schema" && ! -f "$config" ]]; then
  info "config $config is missing; rendering it"
  "$LAB_VM_DIR/render-configs.sh" --mode "$mode" >/dev/null
fi

script="test-matrix:$command"
[[ "$command" == "run" ]] && script="test-matrix"

cd "$REPO_ROOT/deploy"
if [[ "$command" == "schema" ]]; then
  exec bun run "$script" "$@"
fi
exec bun run "$script" --config="$config" "$@"
