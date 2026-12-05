#!/usr/bin/env bash
# Single-command .env-driven Payment Gateway Deployment Engine v3 entrypoint.
# Usage: ./deploy/deploy.sh [path/to/deploy.env|pgctl.toml] [pgctl up flags...]
#
# The file is the single source of truth: targets, SSH material, secrets, topology, storage,
# portals, seeds and post-deploy verification all come from it. Extra flags are passed through
# to `pgctl up` unchanged.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

# Size rustc by the current machine's available memory. Fat LTO + one codegen unit can OOM a
# small WSL/CI host; this exports CARGO_BUILD_JOBS and a low-memory thin-LTO profile.
if [ -f "${REPO_ROOT}/scripts/adaptive-cargo-env.sh" ]; then
  eval "$(bash "${REPO_ROOT}/scripts/adaptive-cargo-env.sh")"
fi

ENV_FILE="${SCRIPT_DIR}/deploy.env"
FILE_FLAG="--env"
if [ "${#}" -gt 0 ] && [ "${1#-}" = "${1}" ]; then
  if [ ! -f "$1" ]; then
    echo "error: deployment file not found: $1" >&2
    echo "hint: generate one via: pgctl env init --preset single-server --out deploy/deploy.env" >&2
    exit 2
  fi
  ENV_FILE="$1"
  shift
  case "${ENV_FILE}" in
    *.toml) FILE_FLAG="--file" ;;
  esac
fi

if [ ! -f "${ENV_FILE}" ]; then
  echo "error: deployment file not found: ${ENV_FILE}" >&2
  echo "hint: generate one via: pgctl env init --preset single-server --out ${ENV_FILE}" >&2
  exit 2
fi

# The file usually contains secrets. Refuse to continue silently when it is world/group readable.
MODE="$(stat -c '%a' "${ENV_FILE}" 2>/dev/null || echo '')"
if [ -n "${MODE}" ] && [ $(( 0${MODE} & 077 )) -ne 0 ]; then
  echo "warning: ${ENV_FILE} is mode ${MODE}; secrets in it should be 0600 (chmod 600)" >&2
fi

PGCTL_BIN="${PGCTL_BIN:-}"
if [ -z "${PGCTL_BIN}" ]; then
  if [ "${PGCTL_SKIP_BOOTSTRAP:-0}" != "1" ] && command -v cargo >/dev/null 2>&1; then
    echo "building pgctl release binary..." >&2
    # Keep the launcher output focused: only errors matter here (the orchestrator reports stages).
    (cd "${REPO_ROOT}/backend-rs" && cargo build --quiet --release -p pgctl) >&2
    PGCTL_BIN="${REPO_ROOT}/backend-rs/target/release/pgctl"
  elif [ -x "${REPO_ROOT}/backend-rs/target/release/pgctl" ]; then
    PGCTL_BIN="${REPO_ROOT}/backend-rs/target/release/pgctl"
  elif command -v pgctl >/dev/null 2>&1; then
    PGCTL_BIN="$(command -v pgctl)"
  else
    echo "error: neither pgctl binary nor cargo toolchain found" >&2
    exit 3
  fi
fi

exec "${PGCTL_BIN}" up "${FILE_FLAG}" "${ENV_FILE}" --repo-root "${REPO_ROOT}" "$@"
