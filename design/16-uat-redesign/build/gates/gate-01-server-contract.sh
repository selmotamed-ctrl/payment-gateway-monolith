#!/usr/bin/env bash
# Gate 01 — new UAT server contract: files, SQLite v2 store, session/CSRF, progress, live endpoints.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/_lib.sh"

cd "$REPO_ROOT"

echo "== Gate 01: UAT server core contract =="

for f in \
  uat-studio/server/http.ts \
  uat-studio/server/session.ts \
  uat-studio/server/store.ts \
  uat-studio/server/redact.ts \
  uat-studio/server/index.ts \
  uat-studio/catalog/l5/types.ts \
  uat-studio/catalog/l5/index.ts \
  uat-studio/test/l5-server.test.ts; do
  require_file "$f"
done

require_grep 'createUatServer' uat-studio/server/index.ts 'index.ts exports createUatServer'
require_grep 'resolveDbPath' uat-studio/server/index.ts 'index.ts resolves DB path explicitly (resolveDbPath)'
require_grep 'UAT_DB_PATH' uat-studio/server/index.ts 'index.ts honors env UAT_DB_PATH default'
require_grep '/var/lib/pg-uat/uat-studio\.sqlite' uat-studio/server/index.ts 'index.ts defaults to /var/lib/pg-uat/uat-studio.sqlite'
require_grep 'uat_sid' uat-studio/server/session.ts 'session cookie name uat_sid'
require_grep 'x-pg-uat-csrf' uat-studio/server/session.ts 'CSRF header check x-pg-uat-csrf'
require_grep 'timingSafeEqual' uat-studio/server/session.ts 'constant-time CSRF compare'
require_grep 'UAT_ALLOW_NON_LOOPBACK' uat-studio/server/session.ts 'non-loopback bind guard in session.ts'
require_grep 'UAT_ALLOWED_HOSTS' uat-studio/server/session.ts 'Host allowlist env'
require_grep 'SameSite=Strict' uat-studio/server/session.ts 'session cookie SameSite=Strict'
require_grep 'HttpOnly' uat-studio/server/session.ts 'session cookie HttpOnly'
for t in uat_schema_meta uat_sessions uat_progress uat_session_state uat_verification_logs uat_action_logs; do
  require_grep "$t" uat-studio/server/store.ts "SQLite table declared: $t"
done
require_grep 'user_version' uat-studio/server/store.ts 'SQLite user_version=2 marker'
if [ -f uat-studio/server/store.ts ] && grep -qE 'CREATE TABLE( IF NOT EXISTS)? (uat_runs|step_results|check_results|defects)' uat-studio/server/store.ts; then
  fail "store.ts still creates old verdict tables"
else
  pass "store.ts creates no old run/verdict tables"
fi
if [ -f uat-studio/server/index.ts ] && grep -qE '["'\'']/api/runs|track_body\s*\(' uat-studio/server/index.ts; then
  fail "index.ts still wires removed /api/runs or track_body"
else
  pass "index.ts wires no removed /api/runs or track_body route"
fi
require_grep "frame-ancestors 'none'" uat-studio/server/http.ts 'CSP frame-ancestors none'
require_grep 'X-Content-Type-Options' uat-studio/server/http.ts 'nosniff header'
require_grep 'Referrer-Policy' uat-studio/server/http.ts 'Referrer-Policy header'

if [ -f uat-studio/test/l5-server.test.ts ]; then
  out="$(cd uat-studio && bun test test/l5-server.test.ts 2>&1)"
  rc=$?
  echo "$out" | tail -n 12 | sanitize
  if [ "$rc" -eq 0 ] && echo "$out" | grep -Eq '[1-9][0-9]* pass' && ! echo "$out" | grep -Eq '[1-9][0-9]* fail'; then
    pass "l5-server.test.ts passes"
  else
    fail "l5-server.test.ts failed (exit $rc)"
  fi
else
  fail "cannot run l5-server.test.ts: file missing"
fi

new_gate_tmp
code="$(curl -sS -m 8 -o "$UAT_TMP/health.json" -w '%{http_code}' "$UAT_BASE/api/health" 2>/dev/null || echo 000)"
if [ "$code" = "200" ]; then
  ver="$(json_get "$UAT_TMP/health.json" 'd.get("version","")')"
  schema="$(json_get "$UAT_TMP/health.json" 'd.get("schemaVersion","")')"
  summary_ok="$(json_get "$UAT_TMP/health.json" 'isinstance(d.get("summary"),dict) and all(k in d["summary"] for k in ("screens","steps","areas","actions","verifiers"))')"
  if [ "$ver" = "2.0.0" ] && [ "$schema" = "2" ] && [ "$summary_ok" = "True" ]; then
    pass "live /api/health reports version 2.0.0 schemaVersion 2 summary"
  else
    fail "live /api/health wrong contract: version=$ver schemaVersion=$schema summaryKeysOk=$summary_ok"
  fi
  live_dbpath="$(json_get "$UAT_TMP/health.json" 'd.get("dbPath","")')"
  expected_dbpath="${UAT_EXPECTED_DB_PATH:-${UAT_DB_PATH:-/var/lib/pg-uat/uat-studio.sqlite}}"
  if [ "$live_dbpath" = "$expected_dbpath" ]; then
    pass "live /api/health dbPath equals deployed UAT_DB_PATH ($expected_dbpath)"
  else
    fail "live /api/health dbPath='$live_dbpath' expected deployed UAT_DB_PATH='$expected_dbpath'"
  fi
else
  fail "live /api/health returned HTTP $code (expected 200)"
fi

do_bootstrap
echo "bootstrap status: $UAT_BOOT_CODE"
if [ "$UAT_BOOT_CODE" = "200" ] && [ -n "$UAT_CSRF" ]; then
  pass "live /api/bootstrap returns 200 with a CSRF token"
  if grep -qi 'set-cookie:.*uat_sid=' "$UAT_TMP/boot.headers" && grep -qi 'set-cookie:.*httponly' "$UAT_TMP/boot.headers" && grep -qi 'set-cookie:.*samesite=strict' "$UAT_TMP/boot.headers"; then
    pass "bootstrap sets HttpOnly SameSite=Strict uat_sid cookie"
  else
    fail "bootstrap Set-Cookie lacks HttpOnly/SameSite=Strict uat_sid"
  fi
  if grep -qi '^content-security-policy:.*frame-ancestors' "$UAT_TMP/boot.headers" && grep -qi '^x-content-type-options: nosniff' "$UAT_TMP/boot.headers" && grep -qi '^referrer-policy: no-referrer' "$UAT_TMP/boot.headers" && grep -qi '^cache-control:.*no-store' "$UAT_TMP/boot.headers"; then
    pass "security headers present on bootstrap response"
  else
    fail "security headers missing on bootstrap response"
  fi
else
  fail "live /api/bootstrap returned HTTP $UAT_BOOT_CODE or empty csrf"
fi

code="$(curl -sS -m 8 -o "$UAT_TMP/nosession.json" -w '%{http_code}' "$UAT_BASE/api/progress" 2>/dev/null || echo 000)"
if [ "$code" = "401" ] && [ "$(json_get "$UAT_TMP/nosession.json" 'd.get("code","")')" = "UAT_SESSION_REQUIRED" ]; then
  pass "GET /api/progress without session returns 401 UAT_SESSION_REQUIRED"
else
  fail "GET /api/progress without session returned HTTP $code code=$(json_get "$UAT_TMP/nosession.json" 'd.get("code","")')"
fi

# Unsafe request without CSRF must be refused (session present).
code="$(curl -sS -m 8 -b "$UAT_TMP/cookies" -X POST -o "$UAT_TMP/nocsrf.json" -w '%{http_code}' "$UAT_BASE/api/progress/reset" 2>/dev/null || echo 000)"
if [ "$code" = "403" ] && [ "$(json_get "$UAT_TMP/nocsrf.json" 'd.get("code","")')" = "UAT_CSRF_INVALID" ]; then
  pass "POST /api/progress/reset without CSRF returns 403 UAT_CSRF_INVALID"
else
  fail "POST without CSRF returned HTTP $code code=$(json_get "$UAT_TMP/nocsrf.json" 'd.get("code","")')"
fi

code="$(uat_curl GET /api/catalog '' "$UAT_TMP/catalog.json")"
if [ "$code" = "200" ] && [ "$(json_get "$UAT_TMP/catalog.json" 'isinstance(d.get("screens"),list) and isinstance(d.get("areas"),list)')" = "True" ]; then
  pass "GET /api/catalog returns screens and areas with session"
else
  fail "GET /api/catalog returned HTTP $code"
fi

code="$(uat_curl POST /api/progress/visit '{"screenId":"home"}' "$UAT_TMP/visit.json")"
if [ "$code" = "200" ] && [ "$(json_get "$UAT_TMP/visit.json" 'd.get("ok")')" = "True" ]; then
  pass "POST /api/progress/visit records a visit"
else
  fail "POST /api/progress/visit returned HTTP $code"
fi
code="$(uat_curl GET /api/progress '' "$UAT_TMP/progress.json")"
visited="$(json_get "$UAT_TMP/progress.json" '"home" in d.get("visited",[])')"
if [ "$code" = "200" ] && [ "$visited" = "True" ]; then
  pass "GET /api/progress contains visited home"
else
  fail "progress after visit missing home (HTTP $code visited=$visited)"
fi

# A second session must not see the first session's visit marks.
UAT_TMP_A="$UAT_TMP"
UAT_CSRF_A="$UAT_CSRF"
UAT_TMP_B="$UAT_TMP/../uat-gate-b-$$"
mkdir -p "$UAT_TMP_B"
UAT_TMP="$UAT_TMP_B"
do_bootstrap
code="$(uat_curl GET /api/progress '' "$UAT_TMP/progress.json")"
iso="$(json_get "$UAT_TMP/progress.json" 'd.get("visited") == []')"
if [ "$code" = "200" ] && [ "$iso" = "True" ]; then
  pass "second session has isolated empty progress"
else
  fail "progress leaked between sessions (HTTP $code visited=$(json_get "$UAT_TMP/progress.json" 'str(d.get("visited"))'))"
fi
rm -rf "$UAT_TMP_B"
UAT_TMP="$UAT_TMP_A"
UAT_CSRF="$UAT_CSRF_A"

code="$(uat_curl POST /api/progress/reset '' "$UAT_TMP/reset.json")"
code2="$(uat_curl GET /api/progress '' "$UAT_TMP/progress2.json")"
empty="$(json_get "$UAT_TMP/progress2.json" 'd.get("visited") == [] and d.get("lastScreen") is None')"
if [ "$code" = "200" ] && [ "$code2" = "200" ] && [ "$empty" = "True" ]; then
  pass "POST /api/progress/reset clears visit marks only"
else
  fail "progress reset failed (post=$code get=$code2 cleared=$empty)"
fi

finish
