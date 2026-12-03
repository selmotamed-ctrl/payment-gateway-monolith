#!/usr/bin/env bash
# Install the local test systemd units with this checkout's absolute paths.
# Usage: sudo ./scripts/local-deploy/install-units.sh [--start]
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
USER_NAME="${SUDO_USER:-${USER}}"
BUN_BIN="$(command -v bun)"
PYTHON_BIN="$(command -v python3)"
UNITS=(pg-local-stack pg-local-mail-sink pg-local-admin-front pg-local-merchant-front pg-local-checkout-front pg-local-fake-rails-front pg-local-uat-studio)

if [[ "${EUID}" -ne 0 ]]; then
  echo "run as root: sudo $0 $*" >&2
  exit 1
fi
if [[ ! -f "${ROOT}/.local/pgctl-local/pgctl.toml" ]]; then
  echo "missing ${ROOT}/.local/pgctl-local/pgctl.toml; run the configuration import first" >&2
  exit 1
fi
if [[ ! -f "${ROOT}/.local/pgctl-local/uat.env" ]]; then
  sed "s|@REPO@|${ROOT}|g" "${ROOT}/scripts/local-deploy/uat.env.example" > "${ROOT}/.local/pgctl-local/uat.env"
  chmod 600 "${ROOT}/.local/pgctl-local/uat.env"
  chown "${USER_NAME}:${USER_NAME}" "${ROOT}/.local/pgctl-local/uat.env"
  echo "wrote ${ROOT}/.local/pgctl-local/uat.env (edit the database passwords)"
fi
for unit in "${UNITS[@]}"; do
  sed -e "s|@REPO@|${ROOT}|g" -e "s|@USER@|${USER_NAME}|g" \
      -e "s|@BUN@|${BUN_BIN}|g" -e "s|@PYTHON@|${PYTHON_BIN}|g" \
      "${ROOT}/scripts/local-deploy/systemd/${unit}.service" > "/etc/systemd/system/${unit}.service"
done
systemctl daemon-reload
systemctl enable "${UNITS[@]}"
if [[ "${1:-}" == "--start" ]]; then
  systemctl start "${UNITS[@]}"
fi
echo "installed: ${UNITS[*]}"
