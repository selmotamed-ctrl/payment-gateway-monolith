#!/usr/bin/env bash
# Gate 04 — live read-only verifiers: full catalog, expected/observed/evidence content, honesty,
# negative mutation probes, and a full live Case A Actions 1–7 run after WP-05..WP-08 + WP-17
# (initiate, timeout, no-charge, healthy baseline, bank approve, status/return inquiry, resolved,
# replay, attempt projection/group/link assertions) plus Healthy restore after reset.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/_lib.sh"

cd "$REPO_ROOT"
CHECKOUT_BASE="${UAT_CHECKOUT_BASE:-http://127.0.0.1:8083}"
ADMIN_API="${UAT_ADMIN_API:-http://127.0.0.1:4101}"
ADMIN_EMAIL="${UAT_ADMIN_EMAIL:-dev-admin@payment-gateway.local}"

echo "== Gate 04: live read-only verifiers =="

do_bootstrap
if [ "$UAT_BOOT_CODE" != "200" ] || [ -z "$UAT_CSRF" ]; then
  fail "cannot bootstrap UAT session (bootstrap HTTP $UAT_BOOT_CODE)"
  finish
fi

EXPECTED_IDS="a13-backup-overview a13-delta-status a13-limits a13-restore-drill a13-vault-controls a13-vault-summary area-a01-jobs-outbox area-a02-routes area-a03-merchants area-a04-pay-summary area-a05-transactions area-a06-journal-entry area-a07-cashouts area-a08-approvals area-a09-aml-queue area-a10-aml-reports area-a11-operator-cases area-a12-fake-rails area-a14-platform-settings area-a15-users area-a16-communication area-a17-portals area-a18-guide case-a-bank-approve case-a-healthy-scenario case-a-initiate case-a-no-charge case-a-ready case-a-replay case-a-resolved case-a-timeout case-b-lookup case-b-merchant-row case-b-operator-denied case-b-reviewer-detail case-b-reviewer-list case-b-same-record datalab-case-a-ready datalab-case-b-ready datalab-credentials"

code="$(uat_curl GET /api/verify/catalog '' "$UAT_TMP/catalog.json")"
if [ "$code" = "200" ]; then
  got="$(json_get "$UAT_TMP/catalog.json" ' " ".join(sorted(c.get("checkId","") for c in d.get("checks",[])))')"
  cat_ok="$(json_get "$UAT_TMP/catalog.json" 'isinstance(d.get("checks"),list) and len(d["checks"])==40 and all(isinstance(c.get("expected"),list) and len(c["expected"])>0 and all(isinstance(x,str) and x.strip() for x in c["expected"]) for c in d["checks"])')"
  if [ "$got" = "$EXPECTED_IDS" ] && [ "$cat_ok" = "True" ]; then
    pass "GET /api/verify/catalog lists all 40 verifier ids with non-empty expected arrays"
  else
    fail "verifier catalog mismatch or missing expected lines (got: $(echo "$got" | cut -c1-240); ok=$cat_ok)"
  fi
else
  echo "catalog HTTP $code: $(head -c 240 "$UAT_TMP/catalog.json" 2>/dev/null | sanitize)"
  fail "GET /api/verify/catalog returned HTTP $code"
  finish
fi

# Prepare Case A through the real Data Lab action.
LINK_KEY=""
code="$(uat_curl POST /api/datalab/actions/prepare-case-a/preflight '{}' "$UAT_TMP/pf_prepare.json")"
if [ "$code" = "200" ] && [ "$(json_get "$UAT_TMP/pf_prepare.json" 'd.get("ok") is True')" = "True" ]; then
  code="$(uat_curl POST /api/datalab/actions/prepare-case-a/run '{"confirmPhrase":"PREPARE CASE A"}' "$UAT_TMP/run_prepare.json")"
  if [ "$code" = "200" ] && [ "$(json_get "$UAT_TMP/run_prepare.json" 'd.get("ok") is True')" = "True" ]; then
    LINK_KEY="$(json_get "$UAT_TMP/run_prepare.json" 'd.get("result",{}).get("linkKey","")')"
  fi
fi
if [ -n "$LINK_KEY" ]; then
  pass "Data Lab prepare-case-a set up a fresh Sandbox link ${LINK_KEY:0:4}…"
else
  fail "Data Lab prepare-case-a did not produce a link (verifier setup failed)"
fi

# Find Case B caseId through read-only Data Lab action.
CASE_ID=""
CASE_REF=""
code="$(uat_curl POST /api/datalab/actions/find-case-b/preflight '{}' "$UAT_TMP/pf_findb.json")"
if [ "$code" = "200" ] && [ "$(json_get "$UAT_TMP/pf_findb.json" 'd.get("ok") is True')" = "True" ]; then
  code="$(uat_curl POST /api/datalab/actions/find-case-b/run '{}' "$UAT_TMP/run_findb.json")"
  if [ "$code" = "200" ] && [ "$(json_get "$UAT_TMP/run_findb.json" 'd.get("ok") is True')" = "True" ]; then
    CASE_ID="$(json_get "$UAT_TMP/run_findb.json" 'd.get("result",{}).get("caseId","")')"
    CASE_REF="$(json_get "$UAT_TMP/run_findb.json" 'd.get("result",{}).get("caseRef","")')"
  fi
fi
if [ "$CASE_ID" = "10be6c18-d37b-747e-8889-000000021565" ] && [ "$CASE_REF" = "AML-00021565" ]; then
  pass "Data Lab find-case-b resolved canonical case AML-00021565"
else
  fail "Data Lab find-case-b did not resolve canonical case (id='$CASE_ID' ref='$CASE_REF')"
  CASE_ID=""
fi

# Admin session for the live Case A test harness (DEV_PASSWORD from env file; never printed).
# Writes a curl config (0600) with the Authorization header so the token is never in argv/logs.
admin_login() {
  python3 - "$UAT_TMP" "$ADMIN_EMAIL" "$ADMIN_API" <<'PY'
import json, os, pathlib, sys, urllib.request, urllib.error
tmp = pathlib.Path(sys.argv[1]); email = sys.argv[2]; admin_api = sys.argv[3]
password = os.environ.get("UAT_ADMIN_PASSWORD") or os.environ.get("DEV_PASSWORD") or ""
if not password:
    env_path = pathlib.Path("deploy/deploy.local.env")
    if env_path.is_file():
        for line in env_path.read_text().splitlines():
            s = line.strip()
            if s.startswith("DEV_PASSWORD="):
                value = s.split("=", 1)[1].strip()
                if len(value) >= 2 and value[0] in "\"'" and value[-1] == value[0]:
                    value = value[1:-1]
                password = value
                break
if not password:
    print("NO_DEV_PASSWORD")
    raise SystemExit(3)
body = json.dumps({"identifier": email, "password": password}).encode()
req = urllib.request.Request(admin_api.rstrip("/") + "/api/v1/admin/auth/login", data=body, headers={"content-type": "application/json"}, method="POST")
try:
    with urllib.request.urlopen(req, timeout=15) as resp:
        payload = json.loads(resp.read().decode())
except urllib.error.HTTPError as exc:
    print(f"LOGIN_HTTP_{exc.code}")
    raise SystemExit(4)
except Exception as exc:
    print("LOGIN_TRANSPORT_ERROR")
    raise SystemExit(5)
token = (payload.get("data") or {}).get("token") or payload.get("token") or ""
if not isinstance(token, str) or not token:
    print("NO_TOKEN")
    raise SystemExit(6)
cfg = tmp / "admin_curl.conf"
cfg.write_text('header = "Authorization: Bearer ' + token + '"\n')
os.chmod(cfg, 0o600)
print("OK")
PY
}

admin_curl() {
  local method="$1" path="$2" body="${3:-}" out="$4"
  if [ -n "$body" ]; then
    curl -sS -m 30 -K "$UAT_TMP/admin_curl.conf" -H 'content-type: application/json' -X "$method" --data "$body" -o "$out" -w '%{http_code}' "$ADMIN_API$path" 2>/dev/null || echo 000
  else
    curl -sS -m 30 -K "$UAT_TMP/admin_curl.conf" -X "$method" -o "$out" -w '%{http_code}' "$ADMIN_API$path" 2>/dev/null || echo 000
  fi
}

ADMIN_OK=0
if [ "$(admin_login)" = "OK" ]; then
  ADMIN_OK=1
  pass "admin session established for live Case A harness (token not logged)"
else
  fail "admin login failed: set DEV_PASSWORD in deploy/deploy.local.env or UAT_ADMIN_PASSWORD (never printed)"
fi

result_shape_ok() {
  local file="$1" cid="$2"
  python3 - "$file" "$cid" "$UAT_TMP/catalog.json" <<'PY'
import json, sys, datetime
d = json.load(open(sys.argv[1]))
cid = sys.argv[2]
cat = {c["checkId"]: c["expected"] for c in json.load(open(sys.argv[3])).get("checks", [])}
required = ["checkId","status","observed","expected","reason","fixHint","checkedAt","evidence"]
if not all(k in d for k in required): raise SystemExit("missing keys")
if d["checkId"] != cid: raise SystemExit("checkId mismatch")
if d["status"] not in ("PASSED","FAILED","BLOCKED","NOT_VERIFIED"): raise SystemExit("bad status")
for key in ("observed","expected","evidence"):
    if not isinstance(d[key], list) or len(d[key]) == 0: raise SystemExit(f"empty {key}")
if cid in cat and d["expected"] != cat[cid]: raise SystemExit("expected differs from catalog")
for ev in d["evidence"]:
    if not isinstance(ev, dict): raise SystemExit("bad evidence row")
    for k in ("label","target","summary"):
        if not isinstance(ev.get(k), str) or not ev[k].strip(): raise SystemExit(f"empty evidence {k}")
    if not (ev.get("httpStatus") is None or isinstance(ev.get("httpStatus"), int)): raise SystemExit("bad httpStatus")
datetime.datetime.fromisoformat(d["checkedAt"].replace("Z","+00:00"))
if d["status"] == "PASSED":
    if d.get("reason") is not None or d.get("fixHint") is not None: raise SystemExit("PASSED with reason/fixHint")
else:
    if not isinstance(d.get("reason"), str) or not d["reason"].strip(): raise SystemExit("missing reason")
    if not isinstance(d.get("fixHint"), str) or not d["fixHint"].strip(): raise SystemExit("missing fixHint")
raw = json.dumps(d)
import re
if re.search(r'AML_RULE:|Bearer\s+\S+|pg_(live|test|sbx)_[A-Za-z0-9_-]{6,}|eyJ[A-Za-z0-9_-]+\.', raw):
    raise SystemExit("redaction leak in verification result")
PY
}

status_of() { json_get "$1" 'd.get("status","")'; }
observed_of() { json_get "$1" ' " ".join(str(x) for x in d.get("observed",[]))'; }

expect_passed() {
  local cid="$1" body="$2" out="$UAT_TMP/v_$1.json" code st
  code="$(uat_curl POST "/api/verify/$cid" "$body" "$out")"
  if [ "$code" != "200" ]; then
    echo "  HTTP $code body=$(head -c 220 "$out" 2>/dev/null | sanitize)"
    fail "$cid returned HTTP $code"
    return
  fi
  local shape
  if ! shape="$(result_shape_ok "$out" "$cid" 2>&1)"; then
    fail "$cid invalid VerificationResult: $shape"
    return
  fi
  st="$(status_of "$out")"
  if [ "$st" = "PASSED" ]; then
    pass "$cid PASSED"
  else
    echo "  observed: $(observed_of "$out" | cut -c1-320 | sanitize)"
    echo "  reason: $(json_get "$out" 'str(d.get("reason",""))[:260]' | sanitize)"
    fail "$cid expected PASSED, got $st"
  fi
}

expect_not_passed() {
  local cid="$1" body="$2" out="$UAT_TMP/neg_$1_$$.json" code st
  code="$(uat_curl POST "/api/verify/$cid" "$body" "$out")"
  if [ "$code" != "200" ]; then
    fail "$cid negative probe returned HTTP $code"
    return
  fi
  local shape
  if ! shape="$(result_shape_ok "$out" "$cid" 2>&1)"; then
    fail "$cid negative probe invalid shape: $shape"
    return
  fi
  st="$(status_of "$out")"
  if [ "$st" = "FAILED" ] || [ "$st" = "BLOCKED" ]; then
    pass "$cid negative probe honestly $st"
  else
    fail "$cid negative probe returned $st"
  fi
}

case_a_body() {
  if [ -n "$LINK_KEY" ]; then
    printf '{"params":{"linkKey":"%s"}}' "$LINK_KEY"
  else
    printf '{}'
  fi
}

expect_passed case-a-ready "$(case_a_body)"
if [ -f "$UAT_TMP/v_case-a-ready.json" ]; then
  obs="$(observed_of "$UAT_TMP/v_case-a-ready.json")"
  if echo "$obs" | grep -q '125.0000' && echo "$obs" | grep -qi 'edfali'; then
    pass "case-a-ready observed names 125.0000 and edfali"
  else
    fail "case-a-ready observed lacks concrete facts: $(echo "$obs" | cut -c1-200)"
  fi
fi

expect_passed case-b-lookup '{}'
if [ -n "$CASE_ID" ]; then
  CB="{\"params\":{\"caseId\":\"$CASE_ID\"}}"
  expect_passed case-b-reviewer-list "$CB"
  if [ -f "$UAT_TMP/v_case-b-reviewer-list.json" ]; then
    obs="$(observed_of "$UAT_TMP/v_case-b-reviewer-list.json")"
    if echo "$obs" | grep -q 'AML-00021565' && echo "$obs" | grep -qi '19530' && echo "$obs" | grep -qi 'IN_REVIEW' && echo "$obs" | grep -q 'AML-SINGLE-LARGE-SYNTHV1'; then
      pass "case-b-reviewer-list observed reflects the live list row"
    else
      fail "case-b-reviewer-list observed lacks live case facts: $(echo "$obs" | cut -c1-260)"
    fi
  fi
  expect_passed case-b-reviewer-detail "$CB"
  if [ -f "$UAT_TMP/v_case-b-reviewer-detail.json" ]; then
    low="$(observed_of "$UAT_TMP/v_case-b-reviewer-detail.json" | tr '[:upper:]' '[:lower:]')"
    if echo "$low" | grep -q 'confidential' && echo "$low" | grep -q 'in_review' && echo "$low" | grep -q 'triggerreason' && echo "$low" | grep -q 'reviewernotes'; then
      pass "case-b-reviewer-detail observed reports presence without confidential values"
    else
      fail "case-b-reviewer-detail observed lacks key-presence facts: $(echo "$low" | cut -c1-260)"
    fi
  fi
  expect_passed case-b-operator-denied "$CB"
  expect_passed case-b-merchant-row "$CB"
  expect_passed case-b-same-record "$CB"
else
  fail "case-b reviewer/operator/merchant verifiers skipped: no canonical caseId"
fi
expect_passed datalab-credentials '{}'
expect_passed datalab-case-a-ready '{}'
expect_passed datalab-case-b-ready '{}'

for cid in a13-vault-summary a13-vault-controls a13-backup-overview a13-delta-status a13-restore-drill; do
  expect_passed "$cid" '{}'
done
if [ -f "$UAT_TMP/v_a13-vault-summary.json" ]; then
  obs="$(observed_of "$UAT_TMP/v_a13-vault-summary.json")"
  echo "$obs" | grep -q 'REMOTE_MTLS' && echo "$obs" | grep -qE '[0-9]+' && pass "a13-vault-summary observed carries live mode/counts" || fail "a13-vault-summary observed lacks live facts"
fi
if [ -f "$UAT_TMP/v_a13-backup-overview.json" ]; then
  obs="$(observed_of "$UAT_TMP/v_a13-backup-overview.json")"
  lag_ok="$(python3 - "$obs" <<'PY'
import re, sys
s = sys.argv[1]
def zero(name):
    return re.search(re.escape(name) + r"[^0-9A-Za-z]{0,6}0(?!\d)", s) is not None
ok = ("pg-native" in s and "passed" in s.lower() and zero("lagBytes")
      and zero("archiveLagSeconds") and re.search(r"walArchiveHealthy[^A-Za-z]{0,6}true", s, re.I))
print("OK" if ok else "BAD")
PY
)"
  if [ "$lag_ok" = "OK" ]; then
    pass "a13-backup-overview observed carries pg-native, PASSED status and exact numeric WAL fields (lagBytes=0, archiveLagSeconds=0, walArchiveHealthy=true)"
  else
    fail "a13-backup-overview observed lacks exact live WAL fields: $(echo "$obs" | cut -c1-260)"
  fi
fi

code="$(uat_curl POST /api/verify/a13-limits '{}' "$UAT_TMP/v_a13_limits.json")"
if [ "$code" = "200" ] && result_shape_ok "$UAT_TMP/v_a13_limits.json" a13-limits 2>/dev/null; then
  st="$(status_of "$UAT_TMP/v_a13_limits.json")"
  reason="$(json_get "$UAT_TMP/v_a13_limits.json" 'str(d.get("reason",""))')"
  expected_limits_reason="Deploy control-host state backup (including its configured Google Drive mirror) is not exposed by any product API receipt; a two-host restore drill, cross-host recovery and a separate Sandbox-plane backup/restore drill are not available on this single test host."
  expected_limits_fixhint="Review the single-host limits on /notes and in A13 Action 6; do not claim two-host recovery from this one host."
  limits_fixhint="$(json_get "$UAT_TMP/v_a13_limits.json" 'str(d.get("fixHint",""))')"
  if [ "$st" = "NOT_VERIFIED" ] && [ "$reason" = "$expected_limits_reason" ] && [ "$limits_fixhint" = "$expected_limits_fixhint" ]; then
    pass "a13-limits is NOT_VERIFIED with the exact accurate single-host limit reason and fixHint"
  else
    fail "a13-limits expected NOT_VERIFIED with exact limit reason/fixHint, got $st reason='$reason' fixHint='$limits_fixhint'"
  fi
else
  fail "a13-limits returned HTTP $code or invalid shape"
fi

for cid in area-a01-jobs-outbox area-a02-routes area-a03-merchants area-a04-pay-summary area-a05-transactions area-a06-journal-entry area-a07-cashouts area-a08-approvals area-a09-aml-queue area-a10-aml-reports area-a11-operator-cases area-a12-fake-rails area-a14-platform-settings area-a15-users area-a16-communication area-a17-portals area-a18-guide; do
  expect_passed "$cid" '{}'
done

# Honesty: prepared state has timeout scenario, so Healthy scenario check must FAIL.
out="$UAT_TMP/v_healthy.json"
code="$(uat_curl POST /api/verify/case-a-healthy-scenario '{}' "$out")"
if [ "$code" = "200" ] && result_shape_ok "$out" case-a-healthy-scenario 2>/dev/null; then
  st="$(status_of "$out")"
  if [ "$st" = "FAILED" ]; then
    pass "case-a-healthy-scenario honestly FAILED while timeout scenario is active"
  else
    fail "case-a-healthy-scenario expected FAILED in prepared state, got $st"
  fi
else
  fail "case-a-healthy-scenario returned HTTP $code"
fi

# Negative mutation probes: a fake/unknown target must never PASS.
expect_not_passed case-a-initiate '{"params":{"linkKey":"sbx_doesnotexist000000000000","attemptId":"00000000-0000-4000-8000-000000000000","reference":"PA-NOTREAL"}}'
expect_not_passed case-a-timeout '{"params":{"linkKey":"sbx_doesnotexist000000000000","attemptId":"00000000-0000-4000-8000-000000000000","reference":"PA-NOTREAL"}}'
expect_not_passed case-a-no-charge '{"params":{"linkKey":"sbx_doesnotexist000000000000","attemptId":"00000000-0000-4000-8000-000000000000","reference":"PA-NOTREAL"}}'
expect_not_passed case-a-bank-approve '{"params":{"attemptId":"00000000-0000-4000-8000-000000000000","reference":"PA-NOTREAL"}}'
expect_not_passed case-a-resolved '{"params":{"attemptId":"00000000-0000-4000-8000-000000000000"}}'
expect_not_passed case-a-replay '{"params":{"attemptId":"00000000-0000-4000-8000-000000000000","reference":"PA-NOTREAL"}}'
expect_not_passed case-a-ready '{"params":{"linkKey":"sbx_doesnotexist000000000000"}}'
expect_not_passed case-b-reviewer-detail '{"params":{"caseId":"00000000-0000-4000-8000-000000000000"}}'
expect_not_passed case-b-same-record '{"params":{"caseId":"00000000-0000-4000-8000-000000000000"}}'

out="$UAT_TMP/v_unknown.json"
code="$(uat_curl POST /api/verify/not-a-real-check '{}' "$out")"
if [ "$code" = "404" ] && [ "$(json_get "$out" 'd.get("code","")')" = "VERIFIER_NOT_FOUND" ]; then
  pass "unknown checkId -> 404 VERIFIER_NOT_FOUND"
else
  fail "unknown checkId returned HTTP $code code=$(json_get "$out" 'd.get("code","")')"
fi

out="$UAT_TMP/v_badparam.json"
code="$(uat_curl POST /api/verify/case-a-ready '{"params":{"url":"http://evil.example"}}' "$out")"
if [ "$code" = "400" ] && [ "$(json_get "$out" 'd.get("code","")')" = "INVALID_PARAMS" ]; then
  pass "disallowed verifier param -> 400 INVALID_PARAMS"
else
  fail "disallowed verifier param returned HTTP $code code=$(json_get "$out" 'd.get("code","")')"
fi

out="$UAT_TMP/v_topparam.json"
code="$(uat_curl POST /api/verify/case-a-ready '{"linkKey":"sbx_whatever"}' "$out")"
if [ "$code" = "400" ] && [ "$(json_get "$out" 'd.get("code","")')" = "INVALID_PARAMS" ]; then
  pass "top-level param outside params object -> 400 INVALID_PARAMS"
else
  fail "top-level param returned HTTP $code code=$(json_get "$out" 'd.get("code","")')"
fi

# --- Live Case A Actions 1–7 after WP-05..WP-08 + WP-17 ---
if [ -n "$LINK_KEY" ] && [ "$ADMIN_OK" = "1" ]; then
  nonce="$(date +%s)-$$"
  INIT_KEY="gate04-init-$nonce"
  CONFIRM_KEY="gate04-confirm-$nonce"
  init_body="{\"railCode\":\"edfali\",\"formData\":{\"customer_mobile\":\"0912345678\"},\"idempotencyKey\":\"$INIT_KEY\"}"
  code="$(curl -sS -m 30 -H 'content-type: application/json' -X POST --data "$init_body" -o "$UAT_TMP/initiate.json" -w '%{http_code}' "$CHECKOUT_BASE/api/v1/pay/$LINK_KEY/initiate" 2>/dev/null || echo 000)"
  ATTEMPT_ID="$(json_get "$UAT_TMP/initiate.json" 'd.get("attemptId","")')"
  REFERENCE="$(json_get "$UAT_TMP/initiate.json" 'd.get("reference","")')"
  if [ "$code" = "201" ] && [ -n "$ATTEMPT_ID" ] && [ "${REFERENCE#PA-}" != "$REFERENCE" ]; then
    pass "live Case A Action 1 initiate returned 201 with attemptId/reference"
    # WP-17 direct live assertion: enum projections are non-empty and status is AWAITING_CUSTOMER.
    acode="$(admin_curl GET "/api/v1/admin/sandbox/mirror/attempts/$ATTEMPT_ID" '' "$UAT_TMP/admin_attempt1.json")"
    attempt1_ok="$(python3 - "$UAT_TMP/admin_attempt1.json" <<'PY'
import json, sys
try: d = json.load(open(sys.argv[1]))
except Exception: print("BAD_JSON"); raise SystemExit
a = d.get("attempt") or {}
fields = ["status","env","feeBearer","settlementTarget","providerSource","providerEnvironment"]
ok = a.get("status") == "AWAITING_CUSTOMER" and all(isinstance(a.get(f), str) and a.get(f) != "" for f in fields) and a.get("ledgerEntryId") is None
print("OK" if ok else "BAD fields=" + ",".join(f + "=" + repr(a.get(f)) for f in fields))
PY
)"
    if [ "$acode" = "200" ] && [ "$attempt1_ok" = "OK" ]; then
      pass "live attempt detail projects status/env/feeBearer/settlementTarget/providerSource/providerEnvironment (AWAITING_CUSTOMER)"
    else
      fail "live attempt detail projection failed (HTTP $acode, $attempt1_ok)"
    fi
    expect_passed case-a-initiate "{\"params\":{\"linkKey\":\"$LINK_KEY\",\"attemptId\":\"$ATTEMPT_ID\",\"reference\":\"$REFERENCE\"}}"

    confirm_body="{\"otp\":\"1234\",\"idempotencyKey\":\"$CONFIRM_KEY\"}"
    code="$(curl -sS -m 45 -H 'content-type: application/json' -X POST --data "$confirm_body" -o "$UAT_TMP/confirm.json" -w '%{http_code}' "$CHECKOUT_BASE/api/v1/pay/$LINK_KEY/logs/$ATTEMPT_ID/confirm" 2>/dev/null || echo 000)"
    st="$(json_get "$UAT_TMP/confirm.json" 'd.get("status","")')"
    ce="$(json_get "$UAT_TMP/confirm.json" 'str(d.get("canonicalError",""))')"
    if [ "$code" = "200" ] && [ "$st" = "UNKNOWN" ] && echo "$ce" | grep -q '^MISSING_REQUIRED_OUTPUT'; then
      pass "live Case A Action 2 confirm returned UNKNOWN with MISSING_REQUIRED_OUTPUT"
      expect_passed case-a-timeout "{\"params\":{\"linkKey\":\"$LINK_KEY\",\"attemptId\":\"$ATTEMPT_ID\",\"reference\":\"$REFERENCE\"}}"
      expect_passed case-a-no-charge "{\"params\":{\"linkKey\":\"$LINK_KEY\",\"attemptId\":\"$ATTEMPT_ID\",\"reference\":\"$REFERENCE\"}}"

      # Action 4: apply Healthy baseline while the held transaction stays AWAITING_ACTION.
      hcode="$(admin_curl POST '/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy' '{}' "$UAT_TMP/healthy_preset.json")"
      if [ "$hcode" = "200" ]; then
        expect_passed case-a-healthy-scenario '{}'
      else
        fail "live Healthy baseline preset returned HTTP $hcode"
      fi

      # Action 5: approve the held Fake Rails transaction through the admin action API.
      fcode="$(admin_curl GET "/api/v1/admin/sandbox/fake-rails/transactions?reference=$REFERENCE&limit=20" '' "$UAT_TMP/fr_tx.json")"
      TX_ID="$(python3 - "$UAT_TMP/fr_tx.json" "$REFERENCE" <<'PY'
import json, sys
try: d = json.load(open(sys.argv[1]))
except Exception: print(""); raise SystemExit
rows = d.get("rows") or []
m = [r for r in rows if sys.argv[2] in str(r.get("our_reference",""))]
print(m[0].get("id","") if m else "")
PY
)"
      if [ "$fcode" = "200" ] && [ -n "$TX_ID" ]; then
        acode="$(admin_curl POST "/api/v1/admin/sandbox/fake-rails/transactions/$TX_ID/action" '{"action":"APPROVE","checklist":["TRANSACTION_SCOPE_VERIFIED","ACTION_IMPACT_ACKNOWLEDGED","SANDBOX_ONLY_CONFIRMED"]}' "$UAT_TMP/fr_approve.json")"
        if [ "$acode" = "200" ]; then
          expect_passed case-a-bank-approve "{\"params\":{\"attemptId\":\"$ATTEMPT_ID\",\"reference\":\"$REFERENCE\"}}"
        else
          fail "live Fake Rails approve action returned HTTP $acode"
        fi
      else
        fail "live Fake Rails transaction lookup failed for reference (HTTP $fcode)"
      fi

      # Action 6: real return JSON inquiry (format=json), assert JSON 200 with SUCCEEDED and no redirect.
      # A background poll can briefly hold the inquiry cooldown as VERIFYING; retry a few times with
      # the same format=json contract before declaring failure.
      ret_ok=0
      rcode=000
      rctype=""
      for retry in 1 2 3 4 5 6; do
        rcode="$(curl -sS -m 30 -D "$UAT_TMP/ret.headers" -H 'Accept: application/json' -o "$UAT_TMP/ret.json" -w '%{http_code}' "$CHECKOUT_BASE/api/v1/return/$REFERENCE?format=json" 2>/dev/null || echo 000)"
        rctype="$(grep -i '^content-type:' "$UAT_TMP/ret.headers" 2>/dev/null | head -n1 | tr -d '\r' | cut -d' ' -f2-)"
        if [ "$rcode" = "200" ] && echo "$rctype" | grep -qi 'application/json' && ! grep -qi '^location:' "$UAT_TMP/ret.headers" 2>/dev/null && [ "$(json_get "$UAT_TMP/ret.json" 'd.get("status","")')" = "SUCCEEDED" ] && [ "$(json_get "$UAT_TMP/ret.json" 'd.get("attemptId","")')" = "$ATTEMPT_ID" ] && [ "$(json_get "$UAT_TMP/ret.json" 'd.get("reference","")')" = "$REFERENCE" ]; then
          ret_ok=1
          break
        fi
        sleep 2
      done
      if [ "$ret_ok" = "1" ]; then
        pass "live Action 6 return ?format=json returns 200 JSON SUCCEEDED without redirect"
        expect_passed case-a-resolved "{\"params\":{\"attemptId\":\"$ATTEMPT_ID\"}}"
      else
        fail "live Action 6 return ?format=json expected 200 JSON SUCCEEDED without Location, got HTTP $rcode content-type='${rctype:-none}' body=$(head -c 220 "$UAT_TMP/ret.json" 2>/dev/null | sanitize)"
      fi

      # Action 7: repeat the exact same confirm request/key.
      rcode="$(curl -sS -m 15 -H 'content-type: application/json' -X POST --data "$confirm_body" -o "$UAT_TMP/replay.json" -w '%{http_code}' "$CHECKOUT_BASE/api/v1/pay/$LINK_KEY/logs/$ATTEMPT_ID/confirm" 2>/dev/null || echo 000)"
      if [ "$rcode" = "200" ] && [ "$(json_get "$UAT_TMP/replay.json" 'd.get("attemptId","")')" = "$ATTEMPT_ID" ] && [ "$(json_get "$UAT_TMP/replay.json" 'd.get("status","")')" = "SUCCEEDED" ]; then
        pass "live Action 7 replay returned 200 same attemptId SUCCEEDED"
        expect_passed case-a-replay "{\"params\":{\"attemptId\":\"$ATTEMPT_ID\",\"reference\":\"$REFERENCE\"}}"
        # Direct live assertions for attempt projection/group success/link filter (WP-17).
        acode="$(admin_curl GET "/api/v1/admin/sandbox/mirror/attempts/$ATTEMPT_ID" '' "$UAT_TMP/admin_attempt_final.json")"
        final_ok="$(python3 - "$UAT_TMP/admin_attempt_final.json" <<'PY'
import json, sys
try: d = json.load(open(sys.argv[1]))
except Exception: print("BAD_JSON"); raise SystemExit
a = d.get("attempt") or {}; g = d.get("attemptGroup") or {}
fields = ["status","env","feeBearer","settlementTarget","providerSource","providerEnvironment"]
ok = (a.get("status") == "SUCCEEDED" and all(isinstance(a.get(f), str) and a.get(f) != "" for f in fields)
      and a.get("ledgerEntryId") and g.get("successCount") == 1)
print("OK" if ok else f"BAD status={a.get('status')!r} successCount={g.get('successCount')!r} fields=" + ",".join(f + "=" + repr(a.get(f)) for f in fields))
PY
)"
        if [ "$acode" = "200" ] && [ "$final_ok" = "OK" ]; then
          pass "live final attempt detail is SUCCEEDED with non-empty enum fields and attemptGroup.successCount=1"
        else
          fail "live final attempt detail assertion failed (HTTP $acode, $final_ok)"
        fi
        LINK_ID="$(json_get "$UAT_TMP/admin_attempt_final.json" 'd.get("attempt",{}).get("linkId","")')"
        if [ -n "$LINK_ID" ]; then
          lcode="$(admin_curl GET "/api/v1/admin/sandbox/mirror/transactions?linkId=$LINK_ID&page=1&pageSize=20" '' "$UAT_TMP/admin_link_tx.json")"
          link_ok="$(python3 - "$UAT_TMP/admin_link_tx.json" "$ATTEMPT_ID" <<'PY'
import json, sys
try: d = json.load(open(sys.argv[1]))
except Exception: print("BAD_JSON"); raise SystemExit
rows = d.get("transactions") or []
ok = d.get("total") == 1 and len(rows) == 1 and rows[0].get("id") == sys.argv[2]
print("OK" if ok else f"BAD total={d.get('total')!r} rows={len(rows)}")
PY
)"
          if [ "$lcode" = "200" ] && [ "$link_ok" = "OK" ]; then
            pass "live /sandbox/mirror/transactions?linkId returns exactly the one attempt on the link"
          else
            fail "live /sandbox/mirror/transactions?linkId filter failed (HTTP $lcode, $link_ok)"
          fi
        else
          fail "live final attempt detail lacks linkId"
        fi
      else
        fail "live Action 7 replay expected 200 same attemptId SUCCEEDED, got HTTP $rcode"
      fi
    else
      fail "live Case A Action 2 confirm expected 200/UNKNOWN/MISSING_REQUIRED_OUTPUT, got HTTP $code status='$st' canonicalError='$ce'"
    fi
  else
    fail "live Case A Action 1 initiate failed (HTTP $code)"
  fi
else
  fail "live Case A Actions 1–7 skipped: no prepared link or admin session"
fi

# Restore Healthy baseline via Data Lab reset and require healthy verifier PASSED.
if [ -n "$LINK_KEY" ]; then
  code="$(uat_curl POST /api/datalab/actions/reset-case-a/preflight '{}' "$UAT_TMP/pf_reset.json")"
  if [ "$code" = "200" ] && [ "$(json_get "$UAT_TMP/pf_reset.json" 'd.get("ok") is True')" = "True" ]; then
    code="$(uat_curl POST /api/datalab/actions/reset-case-a/run '{"confirmPhrase":"RESET CASE A"}' "$UAT_TMP/run_reset.json")"
    if [ "$code" = "200" ] && [ "$(json_get "$UAT_TMP/run_reset.json" 'd.get("ok") is True')" = "True" ]; then
      expect_passed case-a-healthy-scenario '{}'
      if [ -f "$UAT_TMP/v_case-a-healthy-scenario.json" ]; then
        obs="$(observed_of "$UAT_TMP/v_case-a-healthy-scenario.json")"
        if echo "$obs" | grep -q '40' && echo "$obs" | grep -q '14'; then
          pass "case-a-healthy-scenario observed default SUBMIT weight 40 and timeout weight 14"
        else
          fail "case-a-healthy-scenario observed missing default weights: $(echo "$obs" | cut -c1-220)"
        fi
      fi
      old_out="$UAT_TMP/v_old_link_after_reset.json"
      code="$(uat_curl POST /api/verify/case-a-ready "{\"params\":{\"linkKey\":\"$LINK_KEY\"}}" "$old_out")"
      if [ "$code" = "200" ] && [ "$(status_of "$old_out")" = "FAILED" ]; then
        pass "case-a-ready for old link honestly FAILED after reset"
      else
        fail "case-a-ready old link after reset expected FAILED, got HTTP $code status=$(status_of "$old_out")"
      fi
      dl_out="$UAT_TMP/v_dl_after_reset.json"
      code="$(uat_curl POST /api/verify/datalab-case-a-ready '{}' "$dl_out")"
      if [ "$code" = "200" ] && result_shape_ok "$dl_out" datalab-case-a-ready 2>/dev/null && [ "$(status_of "$dl_out")" = "BLOCKED" ]; then
        pass "datalab-case-a-ready honestly BLOCKED after reset cleared lastPreparedLinkKey"
      else
        fail "datalab-case-a-ready after reset expected HTTP 200 BLOCKED, got HTTP $code status=$(status_of "$dl_out")"
      fi
    else
      fail "live reset-case-a failed (HTTP $code)"
    fi
  else
    fail "reset-case-a preflight failed after live Case A run"
  fi
fi

finish
