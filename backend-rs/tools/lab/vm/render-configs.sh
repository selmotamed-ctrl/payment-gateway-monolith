#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"

usage() {
  cat <<'EOF'
Usage: ./render-configs.sh [--mode socket|bridge]

Writes .state/config/{lab.<mode>.json,pgctl.<mode>.toml,env.sh} and
.state/ssh/config from the committed lab.json/lab.toml.

  socket  host reaches the VMs through 127.0.0.11-13 (SSH ports 22011-22013)
  bridge  host reaches the VMs directly at 10.77.0.11-13 (SSH port 22)
EOF
}

MODE=""
while (($#)); do
  case "$1" in
    --mode) MODE="${2:?--mode needs a value}"; shift 2 ;;
    --mode=*) MODE="${1#*=}"; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "unknown option '$1' (see --help)" ;;
  esac
done
MODE="${MODE:-$(state_get transport "${LAB_TRANSPORT:-socket}")}"
[[ "$MODE" == "socket" || "$MODE" == "bridge" ]] || die "mode must be socket or bridge (got '$MODE')"

ensure_dirs
ensure_ssh_key
[[ -f "$LAB_VM_DIR/lab.json" ]] || die "missing $LAB_VM_DIR/lab.json"
[[ -f "$LAB_VM_DIR/lab.toml" ]] || die "missing $LAB_VM_DIR/lab.toml"

SCHEMA_PATH="$LAB_VM_DIR/machines.schema.json"
[[ -f "$SCHEMA_PATH" ]] || die "missing lab schema at $SCHEMA_PATH"
OUT_DIR="$LAB_STATE_DIR/config"
mkdir -p "$OUT_DIR"
chmod 700 "$OUT_DIR"

python3 "$LAB_VM_DIR/lib/render_configs.py" \
  --lab "$LAB_VM_DIR/lab.json" \
  --pgctl "$LAB_VM_DIR/lab.toml" \
  --mode "$MODE" \
  --out-dir "$OUT_DIR" \
  --ssh-key "$LAB_SSH_KEY" \
  --known-hosts "$LAB_KNOWN_HOSTS" \
  --port-base "$LAB_SSH_PORT_BASE" \
  --schema "$SCHEMA_PATH"

step "next commands"
cat <<EOF
  source $OUT_DIR/env.sh
  cargo run --manifest-path $REPO_ROOT/backend-rs/Cargo.toml -p pgctl -- --config "\$LAB_MATRIX_CONFIG" lab validate
  cargo run --manifest-path $REPO_ROOT/backend-rs/Cargo.toml -p pgctl -- config validate --file "\$LAB_PGCTL_CONFIG"
  cargo run --manifest-path $REPO_ROOT/backend-rs/Cargo.toml -p pgctl -- plan --file "\$LAB_PGCTL_CONFIG" --json
  ssh -F $LAB_SSH_CONFIG pg-lab-core
EOF
