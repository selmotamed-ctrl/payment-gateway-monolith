#!/usr/bin/env bash
# P0-T11 database fixture without Bun.
#
# Two fixture formats share one directory convention and one manifest (`compact.json`):
#
#   pg_dump-custom  db/compact.dump        the full COMPACT seed (CI artefact, not committed)
#   pg_dump-plain   db-smoke/compact.sql   the small committed schema-46 smoke image
#
#   tools/parity/db-fixture.sh dump
#   tools/parity/db-fixture.sh dump-plain
#   tools/parity/db-fixture.sh adopt
#   tools/parity/db-fixture.sh verify [--strict] [--json]
#   tools/parity/db-fixture.sh status
#   tools/parity/db-fixture.sh smoke [--json]
#   tools/parity/db-fixture.sh smoke-check
#   tools/parity/db-fixture.sh smoke-status
#   tools/parity/db-fixture.sh smoke-restore --verify
#   tools/parity/db-fixture.sh smoke-restore --yes [--assert]
#   tools/parity/db-fixture.sh smoke-ci
#   tools/parity/db-fixture.sh restore --verify
#   tools/parity/db-fixture.sh restore --yes
#   tools/parity/db-fixture.sh prepare --verify
#   tools/parity/db-fixture.sh prepare --yes
#
# Environment: DATABASE_URL (source), DATABASE_URL_A/DATABASE_URL_B (targets),
# PARITY_SMOKE_ADMIN_URL (smoke-ci maintenance URL), PARITY_DB_FIXTURE_DIR, PG_BIN_DIR,
# SYNTHETIC_SEED_PROFILE, PARITY_SEED_MARKER.

set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "$SCRIPT_DIR/../../.." && pwd)"
DEFAULT_DIR="$REPO_ROOT/backend-rs/tests/parity-fixtures/db"
SMOKE_DIR="$REPO_ROOT/backend-rs/tests/parity-fixtures/db-smoke"
FIXTURE_DIR="${PARITY_DB_FIXTURE_DIR:-$DEFAULT_DIR}"
SMOKE_FIXTURE_DIR="${PARITY_DB_FIXTURE_DIR:-$SMOKE_DIR}"
DUMP_NAME="compact.dump"
SMOKE_DUMP_NAME="compact.sql"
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

count_matches() {
  local pattern="$1" file="$2"
  grep -cE "$pattern" "$file" 2>/dev/null || true
}

dump_table_list() {
  local file="$1"
  grep -oE '^(INSERT INTO|COPY) public\.[a-z0-9_]+' "$file" 2>/dev/null \
    | sed -E 's/^(INSERT INTO|COPY) public\.//' \
    | sort -u || true
}

manifest_table_list() {
  sed -n '/"dataTables": \[/,/^  \]/p' "$FIXTURE_DIR/$MANIFEST_NAME" 2>/dev/null \
    | sed -n 's/^[[:space:]]*"\([a-z0-9_]*\)",\{0,1\}[[:space:]]*$/\1/p' \
    | sort -u || true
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
  local file_name="$1" format="$2"
  local schema_version="null" required_version="null" history_hash="null" migrations="0"
  local bytes sha created pg_version note seed_profile seed_marker listing_fields=""
  local url="${DATABASE_URL:-}"

  if [[ -n "$url" ]]; then
    local value
    value="$(query_scalar "$url" 'select max(version)::text from schema_versions')"
    if [[ -n "$value" ]]; then schema_version="$value"; fi
    value="$(query_scalar "$url" 'select version::text from schema_versions order by updated_at desc limit 1')"
    if [[ -n "$value" ]]; then required_version="$value"; fi
  fi
  read -r migrations history_hash < <(migration_info)

  bytes="$(file_bytes "$FIXTURE_DIR/$file_name")"
  sha="$(sha256_file "$FIXTURE_DIR/$file_name")"
  created="$(date -u +%Y-%m-%dT%H:%M:%S.000Z)"
  pg_version="$("$(bin pg_dump)" --version 2>/dev/null | tr -d '"\\')"
  seed_profile="${SYNTHETIC_SEED_PROFILE:-COMPACT}"
  seed_profile="$(printf '%s' "$seed_profile" | tr -cd 'A-Za-z0-9_.-')"
  if [[ -n "${PARITY_SEED_MARKER:-}" ]]; then
    seed_marker="\"$(printf '%s' "$PARITY_SEED_MARKER" | tr -cd 'A-Za-z0-9_.:@-')\""
  else
    seed_marker="null"
  fi
  if [[ "$format" == "pg_dump-plain" ]]; then
    local table_count view_count data_tables data_json
    table_count="$(count_matches '^CREATE TABLE ' "$FIXTURE_DIR/$file_name")"
    view_count="$(count_matches '^CREATE (OR REPLACE )?(MATERIALIZED )?VIEW ' "$FIXTURE_DIR/$file_name")"
    data_tables="$(dump_table_list "$FIXTURE_DIR/$file_name")"
    data_json="$(printf '%s\n' "$data_tables" | sed '/^$/d; s/^/    "/; s/$/",/' | sed '$ s/,$//')"
    listing_fields="$(printf ',\n  "tableCount": %s,\n  "viewCount": %s,\n  "dataTables": [\n%s\n  ]' \
      "$table_count" "$view_count" "$data_json")"
    note="Restore into a fresh database with db-fixture.sh smoke-restore --yes (or psql -v ON_ERROR_STOP=1 -f). The full COMPACT seed stays in db/compact.dump."
  else
    note="Restore with db-fixture.ts prepare --yes (or db-fixture.sh prepare --yes); compare with db-diff.ts."
  fi

  cat >"$FIXTURE_DIR/$MANIFEST_NAME" <<JSON
{
  "formatVersion": $FORMAT_VERSION,
  "name": "$file_name",
  "format": "$format",
  "bytes": $bytes,
  "sha256": "$sha",
  "createdAt": "$created",
  "schemaVersion": $schema_version,
  "requiredSchemaVersion": $required_version,
  "seededProfile": "$seed_profile",
  "seedMarker": $seed_marker,
  "pgDumpVersion": "$pg_version",
  "migrations": $migrations,
  "historySha256": $history_hash$listing_fields,
  "note": "$note"
}
JSON
}

manifest_value() {
  grep -m1 "\"$1\"" "$FIXTURE_DIR/$MANIFEST_NAME" \
    | sed -E 's/^[^:]*:[[:space:]]*//; s/,$//; s/^"//; s/"$//'
}

fail() {
  printf 'db-fixture: %s\n' "$1" >&2
  exit 2
}

verify_listing() {
  local file="$1"
  local table_count view_count actual_tables manifest_tables
  table_count="$(manifest_value tableCount)"
  view_count="$(manifest_value viewCount)"
  if [[ -n "$table_count" ]]; then
    local actual_tables_count
    actual_tables_count="$(count_matches '^CREATE TABLE ' "$file")"
    [[ "$actual_tables_count" == "$table_count" ]] \
      || fail "table count mismatch: manifest $table_count, dump $actual_tables_count"
  fi
  if [[ -n "$view_count" ]]; then
    local actual_view_count
    actual_view_count="$(count_matches '^CREATE (OR REPLACE )?(MATERIALIZED )?VIEW ' "$file")"
    [[ "$actual_view_count" == "$view_count" ]] \
      || fail "view count mismatch: manifest $view_count, dump $actual_view_count"
  fi
  if grep -q '"dataTables"' "$FIXTURE_DIR/$MANIFEST_NAME"; then
    manifest_tables="$(manifest_table_list)"
    actual_tables="$(dump_table_list "$file")"
    if [[ "$manifest_tables" != "$actual_tables" ]]; then
      printf 'db-fixture: data table list mismatch\n' >&2
      diff -u <(printf '%s\n' "$manifest_tables") <(printf '%s\n' "$actual_tables") >&2 || true
      exit 2
    fi
  fi
}

verify_fixture() {
  local strict="${1:-}"
  if [[ ! -f "$FIXTURE_DIR/$MANIFEST_NAME" ]]; then
    printf 'db-fixture: no %s in %s; run dump, dump-plain or adopt first\n' "$MANIFEST_NAME" "$FIXTURE_DIR" >&2
    exit 2
  fi
  local name bytes sha actual_bytes actual_sha format
  name="$(manifest_value name)"
  bytes="$(manifest_value bytes)"
  sha="$(manifest_value sha256)"
  format="$(manifest_value format)"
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
  case "$format" in
    pg_dump-custom)
      if [[ "$strict" == "--strict" ]]; then
        "$(bin pg_restore)" --list "$FIXTURE_DIR/$name" >/dev/null
      fi
      ;;
    pg_dump-plain)
      verify_listing "$FIXTURE_DIR/$name"
      ;;
    *)
      fail "unknown manifest format: ${format:-<missing>}"
      ;;
  esac
  printf 'OK %s (%s): %s bytes, sha256 %s\n' "$name" "$format" "$bytes" "$sha"
}

require_yes() {
  local flag
  for flag in "${@:2}"; do
    if [[ "$flag" == "--yes" ]]; then
      return 0
    fi
  done
  printf 'db-fixture: refusing a destructive %s without --yes\n' "${1:-operation}" >&2
  exit 2
}

has_flag() {
  local wanted="$1" flag
  shift
  for flag in "$@"; do
    if [[ "$flag" == "$wanted" ]]; then
      return 0
    fi
  done
  return 1
}

assert_smoke_restored() {
  local url="$1"
  local failed=0
  check() {
    local name="$1" expected="$2" sql="$3" actual
    actual="$(query_scalar "$url" "$sql")"
    if [[ "$expected" == ">="* ]]; then
      local floor="${expected#>=}" value
      value="$(printf '%s' "$actual" | tr -cd '0-9')"
      if [[ -z "$value" ]] || (( value < floor )); then
        printf 'db-fixture: assertion failed: %s expected %s, got %s\n' "$name" "$expected" "${actual:-<null>}" >&2
        failed=1
      else
        printf '   %s: %s (%s)\n' "$name" "$actual" "$expected"
      fi
      return
    fi
    if [[ "$actual" != "$expected" ]]; then
      printf 'db-fixture: assertion failed: %s expected %s, got %s\n' "$name" "$expected" "${actual:-<null>}" >&2
      failed=1
    else
      printf '   %s: %s (%s)\n' "$name" "$actual" "$expected"
    fi
  }
  check "schema version" "46" "select max(version)::text from schema_versions"
  check "execution plane" "LIVE" "select plane::text from system_execution_plane order by id limit 1"
  check "payment link" "LNKPARITY001" "select key from payment_links where key = 'LNKPARITY001'"
  check "merchant owner" "owner@parity.example" "select email from users where email = 'owner@parity.example'"
  check "gateway" "parity_edfali" "select code from gateways where code = 'parity_edfali'"
  check "rail" "edfali" "select code from rails where code = 'edfali'"
  check "table count" ">=150" "select count(*)::text from information_schema.tables where table_schema = 'public' and table_type = 'BASE TABLE'"
  if (( failed != 0 )); then
    exit 2
  fi
}

smoke_ci() {
  local admin_url="${PARITY_SMOKE_ADMIN_URL:-${DATABASE_URL_ADMIN:-}}"
  if [[ -z "$admin_url" ]]; then
    printf 'db-fixture: PARITY_SMOKE_ADMIN_URL (or DATABASE_URL_ADMIN) is required for smoke-ci\n' >&2
    exit 2
  fi
  local name="pgw_parity_smoke_$$_$(date +%s)"
  local target
  target="$(printf '%s' "$admin_url" | sed -E "s#^(postgres(ql)?://[^/]+)/.*#\\1/${name}#")"
  if [[ "$target" == "$admin_url" ]]; then
    printf 'db-fixture: could not derive a target URL from the admin URL\n' >&2
    exit 2
  fi
  SMOKE_CI_ADMIN_URL="$admin_url"
  SMOKE_CI_NAME="$name"
  "$(bin psql)" --no-psqlrc -q -v ON_ERROR_STOP=1 --dbname="$admin_url" \
    -c "DROP DATABASE IF EXISTS \"$name\" WITH (FORCE)" \
    -c "CREATE DATABASE \"$name\" TEMPLATE template0 ENCODING 'UTF8'"
  trap 'drop_smoke_ci "${SMOKE_CI_ADMIN_URL:-}" "${SMOKE_CI_NAME:-}"' EXIT
  FIXTURE_DIR="$SMOKE_FIXTURE_DIR"
  verify_fixture
  printf 'Restoring smoke fixture -> %s\n' "$(redact "$target")"
  restore_into "$target"
  assert_smoke_restored "$target"
  printf 'Smoke fixture restored and asserted; dropping the scratch database.\n'
  "$(bin psql)" --no-psqlrc -q -v ON_ERROR_STOP=1 --dbname="$admin_url" \
    -c "DROP DATABASE IF EXISTS \"$name\" WITH (FORCE)"
  trap - EXIT
}

drop_smoke_ci() {
  local admin_url="$1" name="$2"
  if [[ -z "$admin_url" || -z "$name" ]]; then
    return 0
  fi
  "$(bin psql)" --no-psqlrc -q -v ON_ERROR_STOP=1 --dbname="$admin_url" \
    -c "DROP DATABASE IF EXISTS \"$name\" WITH (FORCE)" >/dev/null 2>&1 || true
}

restore_into() {
  local url="$1"
  local format name
  format="$(manifest_value format)"
  name="$(manifest_value name)"
  if [[ "$format" == "pg_dump-plain" ]]; then
    "$(bin psql)" --no-psqlrc -q -v ON_ERROR_STOP=1 --single-transaction \
      --dbname="$url" --file="$FIXTURE_DIR/$name"
    return
  fi
  "$(bin pg_restore)" --clean --if-exists --no-owner --no-privileges --exit-on-error \
    --dbname="$url" "$FIXTURE_DIR/$name"
}

dump() {
  if [[ -z "${DATABASE_URL:-}" ]]; then
    printf 'db-fixture: DATABASE_URL is required for dump\n' >&2
    exit 2
  fi
  mkdir -p "$FIXTURE_DIR"
  printf 'Dumping %s -> %s\n' "$(redact "$DATABASE_URL")" "$FIXTURE_DIR/$DUMP_NAME"
  "$(bin pg_dump)" --format=custom --compress=9 --no-owner --no-privileges \
    --file="$FIXTURE_DIR/$DUMP_NAME" "$DATABASE_URL"
  write_manifest "$DUMP_NAME" "pg_dump-custom"
  printf 'Wrote %s\n' "$FIXTURE_DIR/$MANIFEST_NAME"
}

dump_plain() {
  if [[ -z "${DATABASE_URL:-}" ]]; then
    printf 'db-fixture: DATABASE_URL is required for dump-plain\n' >&2
    exit 2
  fi
  mkdir -p "$FIXTURE_DIR"
  local scratch="$FIXTURE_DIR/$SMOKE_DUMP_NAME.tmp"
  printf 'Dumping %s -> %s\n' "$(redact "$DATABASE_URL")" "$FIXTURE_DIR/$SMOKE_DUMP_NAME"
  PGTZ=UTC "$(bin pg_dump)" --format=plain --no-owner --no-privileges --inserts \
    --file="$scratch" "$DATABASE_URL"
  sed -E '/^\\restrict /d; /^\\unrestrict /d; /^-- Dumped from database version/d; /^-- Dumped by pg_dump version/d' \
    "$scratch" >"$FIXTURE_DIR/$SMOKE_DUMP_NAME"
  rm -f "$scratch"
  write_manifest "$SMOKE_DUMP_NAME" "pg_dump-plain"
  printf 'Wrote %s\n' "$FIXTURE_DIR/$MANIFEST_NAME"
}

command="${1:-}"
case "$command" in
  dump)
    dump
    ;;
  dump-plain)
    FIXTURE_DIR="$SMOKE_FIXTURE_DIR"
    dump_plain
    ;;
  adopt)
    mkdir -p "$FIXTURE_DIR"
    if [[ -f "$FIXTURE_DIR/$SMOKE_DUMP_NAME" && ! -f "$FIXTURE_DIR/$DUMP_NAME" ]]; then
      write_manifest "$SMOKE_DUMP_NAME" "pg_dump-plain"
    elif [[ -f "$FIXTURE_DIR/$DUMP_NAME" ]]; then
      write_manifest "$DUMP_NAME" "pg_dump-custom"
    else
      printf 'db-fixture: neither %s nor %s exists in %s\n' "$DUMP_NAME" "$SMOKE_DUMP_NAME" "$FIXTURE_DIR" >&2
      exit 2
    fi
    printf 'Adopted %s\n' "$FIXTURE_DIR/$MANIFEST_NAME"
    ;;
  verify)
    if has_flag --json "$@"; then
      if has_flag --strict "$@"; then
        verify_fixture --strict >/dev/null
      else
        verify_fixture >/dev/null
      fi
      cat "$FIXTURE_DIR/$MANIFEST_NAME"
    else
      if has_flag --strict "$@"; then
        verify_fixture --strict
      else
        verify_fixture
      fi
    fi
    ;;
  status)
    if [[ ! -f "$FIXTURE_DIR/$MANIFEST_NAME" ]]; then
      printf 'No fixture in %s\n' "$FIXTURE_DIR"
      exit 0
    fi
    cat "$FIXTURE_DIR/$MANIFEST_NAME"
    ;;
  smoke)
    FIXTURE_DIR="$SMOKE_FIXTURE_DIR"
    if has_flag --json "$@"; then
      verify_fixture --strict >/dev/null
      cat "$FIXTURE_DIR/$MANIFEST_NAME"
    else
      verify_fixture --strict
    fi
    ;;
  smoke-check)
    FIXTURE_DIR="$SMOKE_FIXTURE_DIR"
    verify_fixture
    printf 'Verified the db-smoke fixture; no database was touched (smoke-check).\n'
    ;;
  smoke-status)
    FIXTURE_DIR="$SMOKE_FIXTURE_DIR"
    if [[ ! -f "$FIXTURE_DIR/$MANIFEST_NAME" ]]; then
      printf 'No fixture in %s\n' "$FIXTURE_DIR"
      exit 2
    fi
    cat "$FIXTURE_DIR/$MANIFEST_NAME"
    ;;
  smoke-ci)
    smoke_ci
    ;;
  smoke-restore)
    FIXTURE_DIR="$SMOKE_FIXTURE_DIR"
    verify_fixture
    if has_flag --verify "$@"; then
      printf 'Verified the db-smoke fixture; no database was touched (--verify).\n'
      exit 0
    fi
    require_yes smoke-restore "$@"
    if [[ -z "${DATABASE_URL_B:-}" ]]; then
      printf 'db-fixture: DATABASE_URL_B is required for smoke-restore\n' >&2
      exit 2
    fi
    printf 'Restoring -> %s\n' "$(redact "$DATABASE_URL_B")"
    restore_into "$DATABASE_URL_B"
    if has_flag --assert "$@"; then
      assert_smoke_restored "$DATABASE_URL_B"
    fi
    ;;
  restore)
    verify_fixture
    if has_flag --verify "$@"; then
      printf 'Verified the fixture; no database was touched (--verify).\n'
      exit 0
    fi
    require_yes restore "$@"
    if [[ -z "${DATABASE_URL_B:-}" ]]; then
      printf 'db-fixture: DATABASE_URL_B is required for restore\n' >&2
      exit 2
    fi
    printf 'Restoring -> %s\n' "$(redact "$DATABASE_URL_B")"
    restore_into "$DATABASE_URL_B"
    ;;
  prepare)
    verify_fixture
    if has_flag --verify "$@"; then
      printf 'Verified the fixture; no database was touched (--verify).\n'
      exit 0
    fi
    require_yes prepare "$@"
    if [[ -z "${DATABASE_URL_A:-}" || -z "${DATABASE_URL_B:-}" ]]; then
      printf 'db-fixture: DATABASE_URL_A and DATABASE_URL_B are required for prepare\n' >&2
      exit 2
    fi
    printf 'Restoring A -> %s\n' "$(redact "$DATABASE_URL_A")"
    restore_into "$DATABASE_URL_A"
    printf 'Restoring B -> %s\n' "$(redact "$DATABASE_URL_B")"
    restore_into "$DATABASE_URL_B"
    ;;
  --help|-h|"")
    sed -n '2,/^set -euo pipefail$/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
    [[ -n "$command" ]] || exit 2
    ;;
  *)
    printf 'db-fixture: unknown command %s\n' "$command" >&2
    exit 2
    ;;
esac
