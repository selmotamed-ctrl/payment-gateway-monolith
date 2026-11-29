#!/usr/bin/env bash
# P0-T11 database fixture without Bun.
#
# Same fixture directory and manifest as db-fixture.ts, for CI images that have PostgreSQL
# client tools but no Bun. The manifest is plain JSON; db-fixture.ts can verify a dump produced
# here and this script can verify one produced by db-fixture.ts.
#
#   tools/parity/db-fixture.sh dump
#   tools/parity/db-fixture.sh adopt
#   tools/parity/db-fixture.sh verify [--strict]
#   tools/parity/db-fixture.sh status
#   tools/parity/db-fixture.sh restore --yes
#   tools/parity/db-fixture.sh prepare --yes
#
# Environment: DATABASE_URL (source), DATABASE_URL_A/DATABASE_URL_B (targets),
# PARITY_DB_FIXTURE_DIR, PG_BIN_DIR, SYNTHETIC_SEED_PROFILE, PARITY_SEED_MARKER.

set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "$SCRIPT_DIR/../../.." && pwd)"
DEFAULT_DIR="$REPO_ROOT/backend-rs/tests/parity-fixtures/db"
FIXTURE_DIR="${PARITY_DB_FIXTURE_DIR:-$DEFAULT_DIR}"
DUMP_NAME="compact.dump"
MANIFEST_NAME="compact.json"
FORMAT_VERSION=2

bin() {
  local name="$1"
  if [[ -n "${PG_BIN_DIR:-}" && -x "$PG_BIN_DIR/$name" ]]; then
    printf '%s\n' "$PG_BIN_DIR/$name"
    return
  fi
  command -v "$name" || {
    printf 'db-fixture: %s not found on PATH and PG_BIN_DIR is unset\n' "$name" >&2
    exit 2
  }
}

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    printf 'db-fixture: sha256sum or shasum is required\n' >&2
    exit 2
  fi
}

file_bytes() {
  if stat -c%s "$1" >/dev/null 2>&1; then
    stat -c%s "$1"
  else
    wc -c <"$1" | tr -d ' '
  fi
}

redact() {
  local url="$1"
  printf '%s\n' "$url" | sed -E 's#(://[^:/@]+):[^@]*@#\1:***@#'
}

migration_info() {
  local dir="$REPO_ROOT/backend-rs/db/migrations"
  local count=0
  if [[ -d "$dir" ]]; then
    count="$(find "$dir" -mindepth 1 -maxdepth 1 -type d -exec test -f '{}/migration.sql' \; -print | wc -l | tr -d ' ')"
  fi
  local history_hash="null"
  if [[ -f "$REPO_ROOT/backend-rs/db/migrations.sha256" ]]; then
    history_hash="\"$(sha256_file "$REPO_ROOT/backend-rs/db/migrations.sha256")\""
  fi
  printf '%s %s\n' "$count" "$history_hash"
}

query_scalar() {
  local url="$1" sql="$2"
  "$(bin psql)" --no-psqlrc -At -v ON_ERROR_STOP=1 --dbname="$url" -c "$sql" 2>/dev/null \
    | sed -n '1p' | tr -d '[:space:]' || true
}

write_manifest() {
  local schema_version="null" required_version="null" history_hash="null" migrations="0"
  local bytes sha created pg_version note seed_profile seed_marker
  local url="${DATABASE_URL:-}"

  if [[ -n "$url" ]]; then
    local value
    value="$(query_scalar "$url" 'select max(version)::text from schema_versions')"
    [[ -n "$value" ]] && schema_version="$value"
    value="$(query_scalar "$url" 'select version::text from schema_versions order by updated_at desc limit 1')"
    [[ -n "$value" ]] && required_version="$value"
  fi
  read -r migrations history_hash < <(migration_info)

  bytes="$(file_bytes "$FIXTURE_DIR/$DUMP_NAME")"
  sha="$(sha256_file "$FIXTURE_DIR/$DUMP_NAME")"
  created="$(date -u +%Y-%m-%dT%H:%M:%S.000Z)"
  pg_version="$("$(bin pg_dump)" --version 2>/dev/null | tr -d '"\\')"
  seed_profile="${SYNTHETIC_SEED_PROFILE:-COMPACT}"
  seed_profile="$(printf '%s' "$seed_profile" | tr -cd 'A-Za-z0-9_.-')"
  if [[ -n "${PARITY_SEED_MARKER:-}" ]]; then
    seed_marker="\"$(printf '%s' "$PARITY_SEED_MARKER" | tr -cd 'A-Za-z0-9_.:@-')"\"
  else
    seed_marker="null"
  fi
  note="Restore with db-fixture.sh prepare --yes (or db-fixture.ts); compare with db-diff.ts."

  cat >"$FIXTURE_DIR/$MANIFEST_NAME" <<JSON
{
  "formatVersion": $FORMAT_VERSION,
  "name": "$DUMP_NAME",
  "format": "pg_dump-custom",
  "bytes": $bytes,
  "sha256": "$sha",
  "createdAt": "$created",
  "schemaVersion": $schema_version,
  "requiredSchemaVersion": $required_version,
  "seededProfile": "$seed_profile",
  "seedMarker": $seed_marker,
  "pgDumpVersion": "$pg_version",
  "migrations": $migrations,
  "historySha256": $history_hash,
  "note": "$note"
}
JSON
}

manifest_value() {
  # manifest_value <key>: first string or number value on a pretty-printed line.
  grep -m1 "\"$1\"" "$FIXTURE_DIR/$MANIFEST_NAME" \
    | sed -E 's/^[^:]*:[[:space:]]*//; s/,$//; s/^"//; s/"$//'
}

verify_fixture() {
  local strict="${1:-}"
  if [[ ! -f "$FIXTURE_DIR/$MANIFEST_NAME" ]]; then
    printf 'db-fixture: no %s in %s; run dump or adopt first\n' "$MANIFEST_NAME" "$FIXTURE_DIR" >&2
    exit 2
  fi
  local name bytes sha actual_bytes actual_sha
  name="$(manifest_value name)"
  bytes="$(manifest_value bytes)"
  sha="$(manifest_value sha256)"
  if [[ ! -f "$FIXTURE_DIR/$name" ]]; then
    printf 'db-fixture: manifest names %s but the file is missing\n' "$name" >&2
    exit 2
  fi
  actual_bytes="$(file_bytes "$FIXTURE_DIR/$name")"
  actual_sha="$(sha256_file "$FIXTURE_DIR/$name")"
  if [[ "$actual_bytes" != "$bytes" ]]; then
    printf 'db-fixture: size mismatch: manifest %s, file %s\n' "$bytes" "$actual_bytes" >&2
    exit 2
  fi
  if [[ "$actual_sha" != "$sha" ]]; then
    printf 'db-fixture: sha256 mismatch: manifest %s, file %s\n' "$sha" "$actual_sha" >&2
    exit 2
  fi
  if [[ "$strict" == "--strict" ]]; then
    "$(bin pg_restore)" --list "$FIXTURE_DIR/$name" >/dev/null
  fi
  printf 'OK %s: %s bytes, sha256 %s\n' "$name" "$bytes" "$sha"
}

require_yes() {
  if [[ "${1:-}" != "--yes" ]]; then
    printf 'db-fixture: refusing a destructive %s without --yes\n' "${2:-operation}" >&2
    exit 2
  fi
}

restore_into() {
  local url="$1"
  "$(bin pg_restore)" --clean --if-exists --no-owner --no-privileges --exit-on-error \
    --dbname="$url" "$FIXTURE_DIR/$(manifest_value name)"
}

command="${1:-}"
case "$command" in
  dump)
    if [[ -z "${DATABASE_URL:-}" ]]; then
      printf 'db-fixture: DATABASE_URL is required for dump\n' >&2
      exit 2
    fi
    mkdir -p "$FIXTURE_DIR"
    printf 'Dumping %s -> %s\n' "$(redact "$DATABASE_URL")" "$FIXTURE_DIR/$DUMP_NAME"
    "$(bin pg_dump)" --format=custom --compress=9 --no-owner --no-privileges \
      --file="$FIXTURE_DIR/$DUMP_NAME" "$DATABASE_URL"
    write_manifest
    printf 'Wrote %s\n' "$FIXTURE_DIR/$MANIFEST_NAME"
    ;;
  adopt)
    if [[ ! -f "$FIXTURE_DIR/$DUMP_NAME" ]]; then
      printf 'db-fixture: %s does not exist\n' "$FIXTURE_DIR/$DUMP_NAME" >&2
      exit 2
    fi
    write_manifest
    printf 'Adopted %s\n' "$FIXTURE_DIR/$MANIFEST_NAME"
    ;;
  verify)
    verify_fixture "${2:-}"
    ;;
  status)
    if [[ ! -f "$FIXTURE_DIR/$MANIFEST_NAME" ]]; then
      printf 'No fixture in %s\n' "$FIXTURE_DIR"
      exit 0
    fi
    cat "$FIXTURE_DIR/$MANIFEST_NAME"
    ;;
  restore)
    require_yes "${2:-}" restore
    if [[ -z "${DATABASE_URL_B:-}" ]]; then
      printf 'db-fixture: DATABASE_URL_B is required for restore\n' >&2
      exit 2
    fi
    verify_fixture
    printf 'Restoring -> %s\n' "$(redact "$DATABASE_URL_B")"
    restore_into "$DATABASE_URL_B"
    ;;
  prepare)
    require_yes "${2:-}" prepare
    if [[ -z "${DATABASE_URL_A:-}" || -z "${DATABASE_URL_B:-}" ]]; then
      printf 'db-fixture: DATABASE_URL_A and DATABASE_URL_B are required for prepare\n' >&2
      exit 2
    fi
    verify_fixture
    printf 'Restoring A -> %s\n' "$(redact "$DATABASE_URL_A")"
    restore_into "$DATABASE_URL_A"
    printf 'Restoring B -> %s\n' "$(redact "$DATABASE_URL_B")"
    restore_into "$DATABASE_URL_B"
    ;;
  --help|-h|"")
    sed -n '2,24p' "$0" | sed 's/^# \{0,1\}//'
    [[ -n "$command" ]] || exit 2
    ;;
  *)
    printf 'db-fixture: unknown command %s\n' "$command" >&2
    exit 2
    ;;
esac
