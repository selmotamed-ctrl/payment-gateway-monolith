#!/usr/bin/env bash
# Single-command .env-driven Payment Gateway Deployment Engine v3 entrypoint.
# Usage: ./deploy/deploy.sh [path/to/deploy.env] [pgctl up flags...]
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

ENV_FILE="${SCRIPT_DIR}/deploy.env"
if [ "${#}" -gt 0 ] && [ "${1#-}" = "${1}" ] && [ -f "$1" ]; then
  ENV_FILE="$1"
  shift
fi

if [ ! -f "${ENV_FILE}" ]; then
  echo "error: env file not found: ${ENV_FILE}" >&2
  echo "hint: generate one via: pgctl env init --preset single-server --out ${ENV_FILE}" >&2
  exit 2
fi

PGCTL_BIN="${PGCTL_BIN:-}"
if [ -z "${PGCTL_BIN}" ]; then
  if [ -x "${REPO_ROOT}/backend-rs/target/release/pgctl" ]; then
    PGCTL_BIN="${REPO_ROOT}/backend-rs/target/release/pgctl"
  elif command -v cargo >/dev/null 2>&1; then
    echo "bootstrapping pgctl release binary..." >&2
    (cd "${REPO_ROOT}/backend-rs" && cargo build --release -p pgctl)
    PGCTL_BIN="${REPO_ROOT}/backend-rs/target/release/pgctl"
  elif command -v pgctl >/dev/null 2>&1; then
    PGCTL_BIN="$(command -v pgctl)"
  else
    echo "error: neither pgctl binary nor cargo toolchain found" >&2
    exit 3
  fi
fi

exec "${PGCTL_BIN}" up --env "${ENV_FILE}" --repo-root "${REPO_ROOT}" "$@"
