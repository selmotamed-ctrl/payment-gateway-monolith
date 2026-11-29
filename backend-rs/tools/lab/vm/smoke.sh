#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"
# shellcheck source=lib/vm.sh
source "$LAB_VM_DIR/lib/vm.sh"
# shellcheck source=lib/smoke.sh
source "$LAB_VM_DIR/lib/smoke.sh"

smoke_run
