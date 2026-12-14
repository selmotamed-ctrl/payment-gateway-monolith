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
# (`pgctl` sizes its own --profile fast-deploy builds separately; this launcher only builds the
# release control binary.)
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

# The file usually contains secrets. Refuse to continue when another account can read it; the
# check is portable between GNU (`stat -c`) and BSD/macOS (`stat -f`) userlands.
MODE=""
if stat -Lc '%a' "${ENV_FILE}" >/dev/null 2>&1; then
  MODE="$(stat -Lc '%a' "${ENV_FILE}")"
elif stat -L -f '%Lp' "${ENV_FILE}" >/dev/null 2>&1; then
  MODE="$(stat -L -f '%Lp' "${ENV_FILE}")"
fi
if [ -n "${MODE}" ] && [ $(( 0${MODE} & 077 )) -ne 0 ]; then
  echo "error: ${ENV_FILE} is mode ${MODE}; it contains deployment secrets and must be 0600" >&2
  echo "hint: chmod 600 ${ENV_FILE}" >&2
  exit 4
fi

PGCTL_BIN="${PGCTL_BIN:-}"
if [ -z "${PGCTL_BIN}" ]; then
  CANDIDATE="${REPO_ROOT}/backend-rs/target/release/pgctl"
  if [ "${PGCTL_SKIP_BOOTSTRAP:-0}" = "1" ]; then
    # The caller promised a prebuilt release; do not silently fall back to an older PATH binary.
    PGCTL_BIN="${CANDIDATE}"
    if [ ! -x "${PGCTL_BIN}" ]; then
      echo "error: PGCTL_SKIP_BOOTSTRAP=1 but ${PGCTL_BIN} is missing" >&2
      exit 3
    fi
  elif command -v cargo >/dev/null 2>&1; then
    # Skip a needless release compile when the binary is newer than every control-plane source
    # (pgctl, pg-deploy-config, pg-deploy-plan, the workspace manifest/lockfile and toolchain).
    # `PGCTL_REBUILD_CLI=1` forces a rebuild.
    NEED_REBUILD=0
    if [ "${PGCTL_REBUILD_CLI:-0}" = "1" ] || [ ! -x "${CANDIDATE}" ]; then
      NEED_REBUILD=1
    else
      for watch in \
        "${REPO_ROOT}/backend-rs/bins/pgctl" \
        "${REPO_ROOT}/backend-rs/crates/pg-deploy-config" \
        "${REPO_ROOT}/backend-rs/crates/pg-deploy-plan" \
        "${REPO_ROOT}/backend-rs/Cargo.toml" \
        "${REPO_ROOT}/backend-rs/Cargo.lock" \
        "${REPO_ROOT}/backend-rs/rust-toolchain.toml"; do
        if [ -e "${watch}" ] && [ -n "$(find "${watch}" -newer "${CANDIDATE}" -print -quit 2>/dev/null)" ]; then
          NEED_REBUILD=1
          break
        fi
      done
    fi
    if [ "${NEED_REBUILD}" = "1" ]; then
      echo "building pgctl release binary..." >&2
      # Keep the launcher output focused: only errors matter here (the orchestrator reports stages).
      (cd "${REPO_ROOT}/backend-rs" && cargo build --quiet --release --locked -p pgctl) >&2
    fi
    PGCTL_BIN="${CANDIDATE}"
  elif [ -x "${REPO_ROOT}/backend-rs/target/release/pgctl" ]; then
    PGCTL_BIN="${REPO_ROOT}/backend-rs/target/release/pgctl"
  elif command -v pgctl >/dev/null 2>&1; then
    PGCTL_BIN="$(command -v pgctl)"
  else
    echo "error: neither pgctl binary nor cargo toolchain found" >&2
    exit 3
  fi
fi

# A deployment file may disable the nftables stage for hosts whose kernel lacks conntrack
# support (`FIREWALL_ENABLED="false"`). Translate that single-file setting into the pgctl flag;
# an explicit --skip-firewall on the command line wins.
FIREWALL_ARG=()
HAS_SKIP_FIREWALL=0
for _arg in "$@"; do
  if [ "${_arg}" = "--skip-firewall" ]; then HAS_SKIP_FIREWALL=1; fi
done
FIREWALL_SETTING="$(sed -nE 's/^FIREWALL_ENABLED="?([A-Za-z0-9]+)"?.*$/\1/p' "${ENV_FILE}" | tail -n 1)"
case "$(printf '%s' "${FIREWALL_SETTING}" | tr '[:upper:]' '[:lower:]')" in
  0|false|no|off)
    if [ "${HAS_SKIP_FIREWALL}" -eq 0 ]; then
      FIREWALL_ARG+=(--skip-firewall)
    fi
    ;;
esac

exec "${PGCTL_BIN}" up "${FILE_FLAG}" "${ENV_FILE}" --repo-root "${REPO_ROOT}" "$@" "${FIREWALL_ARG[@]}"
