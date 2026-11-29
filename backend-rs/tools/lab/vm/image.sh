#!/usr/bin/env bash
set -Eeuo pipefail
# shellcheck source=lib/common.sh
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/lib/common.sh"
# shellcheck source=lib/image.sh
source "$LAB_VM_DIR/lib/image.sh"

usage() {
  cat <<'EOF'
Usage: ./image.sh fetch|info|clean

Downloads the Debian 13 genericcloud qcow2 image into tools/lab/.cache/images,
verifies the published SHA512SUMS, and pins the checksum beside the image.
Set LAB_BASE_IMAGE to use a pre-downloaded image, with LAB_IMAGE_SHA512 or
LAB_IMAGE_SHA256. The cache is git-ignored and never committed.
EOF
}

case "${1:-fetch}" in
  -h|--help) usage ;;
  *) image_cli "${1:-fetch}" ;;
esac
