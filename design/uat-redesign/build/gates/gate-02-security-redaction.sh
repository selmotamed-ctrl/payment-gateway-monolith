#!/usr/bin/env bash
# Gate 02 — security and redaction: module tests, header/CORS rules, Host/Origin/CSRF matrix.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/_lib.sh"

cd "$REPO_ROOT"

echo "== Gate 02: security and redaction =="

for f in uat-studio/server/redact.ts uat-studio/server/session.ts uat-studio/server/http.ts; do
  require_file "$f"
done
require_grep 'redactString' uat-studio/server/redact.ts 'redact.ts exports redactString'
require_grep 'redactValue' uat-studio/server/redact.ts 'redact.ts exports redactValue'
require_grep 'REDACTED' uat-studio/server/redact.ts 'redact.ts REDACTED marker'
require_grep 'no-store' uat-studio/server/http.ts 'Cache-Control no-store on responses'
require_grep 'timingSafeEqual' uat-studio/server/session.ts 'constant-time CSRF comparison'
require_grep 'Sec-Fetch-Site|Origin' uat-studio/server/session.ts 'Origin/Sec-Fetch-Site check'
if grep -Rq 'Access-Control-Allow-Origin' uat-studio/server 2>/dev/null; then
  fail "server code emits an Access-Control-Allow-Origin header"
else
  pass "server emits no Access-Control-Allow-Origin header"
fi

if [ -f uat-studio/server/redact.ts ]; then
  out="$(cd uat-studio && bun -e '
import { redactString, redactValue } from "./server/redact.ts";
const s = redactString("Authorization: Bearer sk_live_SUPERSECRET123 password=hunter2 token=tok123 cookie=sess-abc userId=1 key=0123456789abcdef0123456789abcdef pg_test_ABCdef123 eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijklmnopqrstuvwxyz");
if (/sk_live_SUPERSECRET123|hunter2|tok123|sess-abc|0123456789abcdef|pg_test_ABCdef123|eyJhbGci/.test(s)) throw new Error("redaction leak in string");
if (!/userId=1/.test(s)) throw new Error("over-redacted non-secret query value");
for (const keep of ["PA-MXVMDH1X-9D1A69552A","AML-00021565","0192f6a0-1111-7111-8111-111111111111","sbx_KG4YmKILT2qFVzCW","/pay/sbx_KG4YmKILT2qFVzCW","125.0000"]) {
  if (!redactString(keep).includes(keep)) throw new Error("over-redacted public value " + keep);
}
const obj = redactValue({password:"pw-value", nested:{testToken:"pg_test_NESTED", authorization:"Bearer abcdefghijk", cookie:"sid-value", keep:"ok"}, csrfToken:"csrf-value", apiKey:"k-value"});
const j = JSON.stringify(obj);
if (/pw-value|pg_test_NESTED|abcdefghijk|csrf-value|sid-value|k-value/.test(j)) throw new Error("redaction leak in object");
if (!j.includes("ok")) throw new Error("over-redacted object field");
const cyc = {secret:"cycle-secret"}; cyc.self = cyc;
redactValue(cyc);
console.log("REDACTION_OK");
' 2>&1)"
  rc=$?
  echo "$out" | tail -n 8 | sanitize
  if [ "$rc" -eq 0 ] && echo "$out" | grep -q 'REDACTION_OK'; then
    pass "redaction unit matrix passes"
  else
    fail "redaction unit matrix failed (exit $rc)"
  fi
else
  fail "cannot run redaction matrix: redact.ts missing"
fi
require_grep 'sk_\(live\|test\)_' uat-studio/server/redact.ts 'redaction includes sk_live/sk_test prefixes'
require_grep 'password\|token' uat-studio/server/redact.ts 'redaction includes query password/token assignments'

# Live matrix
code="$(curl -sS -m 8 -o /tmp/opencode/uat-g02-nosession.json -w '%{http_code}' "$UAT_BASE/api/progress" 2>/dev/null || echo 000)"
if [ "$code" = "401" ] && [ "$(json_get /tmp/opencode/uat-g02-nosession.json 'd.get("code","")')" = "UAT_SESSION_REQUIRED" ]; then
  pass "no session -> 401 UAT_SESSION_REQUIRED"
else
  fail "no session check returned HTTP $code"
fi

new_gate_tmp
code="$(curl -sS -m 8 -H 'Host: evil.example' -o "$UAT_TMP/evilhost.json" -w '%{http_code}' "$UAT_BASE/api/bootstrap" 2>/dev/null || echo 000)"
if [ "$code" = "421" ] && [ "$(json_get "$UAT_TMP/evilhost.json" 'd.get("code","")')" = "UAT_HOST_NOT_ALLOWED" ]; then
  pass "Host evil.example -> 421 UAT_HOST_NOT_ALLOWED"
else
  fail "Host guard returned HTTP $code code=$(json_get "$UAT_TMP/evilhost.json" 'd.get("code","")')"
fi

do_bootstrap
if [ "$UAT_BOOT_CODE" != "200" ] || [ -z "$UAT_CSRF" ]; then
  fail "cannot bootstrap session for CSRF/Origin matrix (HTTP $UAT_BOOT_CODE)"
  finish
fi
if grep -qi '^access-control-allow-origin:' "$UAT_TMP/boot.headers"; then
  fail "bootstrap response contains Access-Control-Allow-Origin"
else
  pass "bootstrap response has no Access-Control-Allow-Origin"
fi

code="$(uat_curl POST /api/progress/reset '' "$UAT_TMP/origin.json" -H 'Origin: http://evil.example')"
if [ "$code" = "403" ] && [ "$(json_get "$UAT_TMP/origin.json" 'd.get("code","")')" = "UAT_ORIGIN_FORBIDDEN" ]; then
  pass "cross-site Origin -> 403 UAT_ORIGIN_FORBIDDEN"
else
  fail "cross-site Origin returned HTTP $code code=$(json_get "$UAT_TMP/origin.json" 'd.get("code","")')"
fi

code="$(curl -sS -m 8 -b "$UAT_TMP/cookies" -X POST -o "$UAT_TMP/nocsrf.json" -w '%{http_code}' "$UAT_BASE/api/progress/reset" 2>/dev/null || echo 000)"
if [ "$code" = "403" ] && [ "$(json_get "$UAT_TMP/nocsrf.json" 'd.get("code","")')" = "UAT_CSRF_INVALID" ]; then
  pass "missing CSRF -> 403 UAT_CSRF_INVALID"
else
  fail "missing CSRF returned HTTP $code code=$(json_get "$UAT_TMP/nocsrf.json" 'd.get("code","")')"
fi

code="$(curl -sS -m 8 -b "$UAT_TMP/cookies" -H 'x-pg-uat-csrf: wrong-csrf' -X POST -o "$UAT_TMP/badcsrf.json" -w '%{http_code}' "$UAT_BASE/api/progress/reset" 2>/dev/null || echo 000)"
if [ "$code" = "403" ] && [ "$(json_get "$UAT_TMP/badcsrf.json" 'd.get("code","")')" = "UAT_CSRF_INVALID" ]; then
  pass "wrong CSRF -> 403 UAT_CSRF_INVALID"
else
  fail "wrong CSRF returned HTTP $code code=$(json_get "$UAT_TMP/badcsrf.json" 'd.get("code","")')"
fi

code="$(uat_curl POST /api/progress/visit '{"screenId":"home"}' "$UAT_TMP/sameorigin.json" -H "Origin: $UAT_BASE")"
if [ "$code" = "200" ]; then
  pass "same-origin Origin with CSRF passes"
else
  fail "same-origin request returned HTTP $code"
fi

finish
