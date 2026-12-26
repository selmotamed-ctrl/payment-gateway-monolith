#!/usr/bin/env bash
# Shared helpers for the UAT redesign build gates. Gates never print cookies,
# passwords, CSRF tokens or raw response headers.
set -u -o pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../../../" && pwd)"
GATES_DIR="$REPO_ROOT/design/16-uat-redesign/build/gates"
UAT_BASE="${UAT_BASE:-http://127.0.0.1:5299}"
CHROME_BIN="${PLAYWRIGHT_CHROMIUM_EXECUTABLE:-/home/salem/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome}"

PASS_COUNT=0
FAIL_COUNT=0

pass() { PASS_COUNT=$((PASS_COUNT + 1)); echo "PASS: $*"; }
fail() { FAIL_COUNT=$((FAIL_COUNT + 1)); echo "FAIL: $*"; }

finish() {
  if [ "$FAIL_COUNT" -eq 0 ]; then
    echo "GATE PASSED ($PASS_COUNT checks)"
    exit 0
  fi
  echo "GATE FAILED ($FAIL_COUNT failed, $PASS_COUNT passed)"
  exit 1
}

sanitize() {
  sed -E \
    -e 's/(pg_(live|test|sbx)_[A-Za-z0-9_-]+)/[REDACTED]/g' \
    -e 's/(Bearer|bearer)[[:space:]]+[A-Za-z0-9._~-]+/\1 [REDACTED]/g' \
    -e 's/eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9._-]+/[JWT]/g'
}

require_file() {
  if [ -f "$1" ]; then
    pass "file exists: $1"
  else
    fail "missing file: $1"
  fi
}

require_absent() {
  if [ -e "$1" ]; then
    fail "path still present: $1"
  else
    pass "path absent: $1"
  fi
}

require_grep() {
  local pattern="$1" file="$2" label="${3:-pattern '$1' in $2}"
  if [ -f "$file" ] && grep -qE -- "$pattern" "$file" 2>/dev/null; then
    pass "$label"
  else
    fail "missing pattern in $file: $pattern"
  fi
}

# JSON field reader: json_get <file> <python-expression-on-d>
json_get() {
  python3 - "$1" "$2" <<'PY'
import json, sys
try:
    d = json.load(open(sys.argv[1]))
    print(eval(sys.argv[2], {"d": d}))
except Exception as exc:
    print("")
PY
}

# Start a UAT session: creates $UAT_TMP, cookie jar, headers and bootstrap JSON.
# Sets UAT_CSRF in the caller shell. Prints nothing secret.
UAT_TMP="${UAT_TMP:-}"
UAT_CSRF=""

cleanup_gate_tmp() {
  if [ -n "$UAT_TMP" ] && [ -d "$UAT_TMP" ]; then
    rm -rf "$UAT_TMP"
  fi
}
trap cleanup_gate_tmp EXIT

new_gate_tmp() {
  UAT_TMP="$(mktemp -d /tmp/opencode/uat-gate.XXXXXX)"
}

# do_bootstrap: performs GET /api/bootstrap, writes $UAT_TMP/boot.json + cookies.
# Sets UAT_BOOT_CODE and UAT_CSRF. Returns 0 always; caller inspects UAT_BOOT_CODE.
do_bootstrap() {
  if [ -z "$UAT_TMP" ] || [ ! -d "$UAT_TMP" ]; then new_gate_tmp; fi
  UAT_BOOT_CODE="$(curl -sS -m 10 -c "$UAT_TMP/cookies" -D "$UAT_TMP/boot.headers" \
    -o "$UAT_TMP/boot.json" -w '%{http_code}' "$UAT_BASE/api/bootstrap" 2>/dev/null || echo 000)"
  UAT_CSRF="$(json_get "$UAT_TMP/boot.json" 'd.get("csrfToken","")')"
}

# uat_curl <method> <path> <json-body-or-empty> <outfile> [extra curl arguments...]
# Uses the current cookie jar and CSRF header. Prints the HTTP status code.
uat_curl() {
  local method="$1" path="$2" body="$3" out="$4"
  shift 4
  local args=(-sS -m 25 -b "$UAT_TMP/cookies" -H "x-pg-uat-csrf: $UAT_CSRF"
    -X "$method" -o "$out" -w '%{http_code}')
  if [ -n "$body" ]; then
    args+=(-H 'content-type: application/json' --data "$body")
  fi
  curl "${args[@]}" "$@" "$UAT_BASE$path" 2>/dev/null || echo 000
}

# uat_post_check <method> <path> <body> <out> — prints status, no output of secrets.
json_contains_forbidden_secret() {
  # Reads stdin; returns 0 if it contains obvious secret patterns.
  grep -Eq 'pg_(live|test|sbx)_[A-Za-z0-9_-]{6,}|"testToken"[[:space:]]*:|Bearer[[:space:]]+[A-Za-z0-9._-]{8,}|eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9._-]+' || return 1
}
