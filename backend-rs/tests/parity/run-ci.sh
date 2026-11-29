#!/usr/bin/env bash
# P0-T10 / P0-T11 parity CI entrypoint. See README.md for the environment contract.
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "$SCRIPT_DIR/../.." && pwd)"
TOOLS="$REPO_ROOT/backend-rs/tools/parity"
WORK="${PARITY_WORK_DIR:-/tmp/opencode/parity}"
SURFACE="${PARITY_SURFACE:-core}"
SCENARIO="${PARITY_SCENARIO:-$REPO_ROOT/backend-rs/tests/parity-fixtures/writes/checkout-otp.json}"
PREFIX="${PARITY_PREFIX:-checkout}"
FIXTURE_DIR="${PARITY_DB_FIXTURE_DIR:-$REPO_ROOT/backend-rs/tests/parity-fixtures/db}"

for variable in PARITY_TS_BASE_URL PARITY_RS_BASE_URL PARITY_TS_DATABASE_URL PARITY_RS_DATABASE_URL; do
  if [[ -z "${!variable:-}" ]]; then
    printf 'parity-ci: %s is required\n' "$variable" >&2
    exit 2
  fi
done

mkdir -p "$WORK"

export DATABASE_URL_A="$PARITY_TS_DATABASE_URL"
export DATABASE_URL_B="$PARITY_RS_DATABASE_URL"
export DATABASE_URL="$PARITY_TS_DATABASE_URL"
export PARITY_DB_FIXTURE_DIR="$FIXTURE_DIR"

printf '== fixture ==\n'
"$TOOLS/db-fixture.sh" verify --strict
"$TOOLS/db-fixture.sh" prepare --yes

printf '== read replay (%s) ==\n' "$SURFACE"
bun "$TOOLS/read-replay.ts" \
  --surface "$SURFACE" \
  --json "$WORK/read.json" \
  --markdown "$WORK/read.md"

printf '== write replay ==\n'
bun "$TOOLS/write-replay.ts" \
  --scenario "$SCENARIO" \
  --confirm-writes \
  --json "$WORK/write.json" \
  --markdown "$WORK/write.md"

printf '== database diff ==\n'
bun "$TOOLS/db-diff.ts" \
  --json "$WORK/db.json"

printf '== report / cutover gate ==\n'
report_args=(
  --read "$WORK/read.json"
  --write "$WORK/write.json"
  --db "$WORK/db.json"
  --json "$WORK/report.json"
  --markdown "$WORK/REPORT.md"
  --check
)
if [[ -n "${PARITY_MIGRATE_STATUS:-}" ]]; then
  report_args+=(--migrate "$PARITY_MIGRATE_STATUS")
fi
if [[ "${PARITY_CUTOVER:-0}" == "1" ]]; then
  report_args+=(--cutover --prefix "$PREFIX")
fi
bun "$TOOLS/report.ts" "${report_args[@]}"

printf 'Evidence: %s\n' "$WORK"
