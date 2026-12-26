#!/usr/bin/env bash
# Gate 03 — live Data Lab: exact 3 actions, real preflight, confirmation, redaction, reset, lookup.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/_lib.sh"

cd "$REPO_ROOT"

echo "== Gate 03: live Data Lab =="

# Coordination with WP-01 v2 server: service_uat must not call removed /api/runs or keep track_body.
# This scan is intentionally over active source including tests/comments (WP-03's negative test
# constructs its needles with concat! so the source remains clean after removal).
if [ -f backend-rs/bins/pgctl/src/service_uat.rs ] && grep -qE '["'\'']/api/runs|fn track_body\b|track_body\s*\(' backend-rs/bins/pgctl/src/service_uat.rs; then
  fail "service_uat.rs still contains removed /api/runs tracks loop or track_body"
else
  pass "service_uat.rs has no removed /api/runs tracks loop or track_body"
fi

# Unit tests for server-side action logic/preflight/redaction. The live negative-preflight
# behaviour is exercised against an isolated live UAT process below (not by grepping test text).
if [ -f uat-studio/test/l5-datalab.test.ts ]; then
  out="$(cd uat-studio && bun test test/l5-datalab.test.ts 2>&1)"
  rc=$?
  echo "$out" | tail -n 12 | sanitize
  if [ "$rc" -eq 0 ] && echo "$out" | grep -Eq '[1-9][0-9]* pass' && ! echo "$out" | grep -Eq '[1-9][0-9]* fail'; then
    pass "l5-datalab.test.ts passes"
  else
    fail "l5-datalab.test.ts failed (exit $rc)"
  fi
else
  fail "uat-studio/test/l5-datalab.test.ts missing"
fi

do_bootstrap
if [ "$UAT_BOOT_CODE" != "200" ] || [ -z "$UAT_CSRF" ]; then
  fail "cannot bootstrap UAT session (bootstrap HTTP $UAT_BOOT_CODE)"
  finish
fi

code="$(uat_curl GET /api/datalab/actions '' "$UAT_TMP/actions.json")"
if [ "$code" = "200" ] && [ "$(json_get "$UAT_TMP/actions.json" 'sorted(a.get("id") for a in d.get("actions", [])) == ["find-case-b","prepare-case-a","reset-case-a"]')" = "True" ]; then
  pass "GET /api/datalab/actions lists exactly prepare-case-a, reset-case-a, find-case-b"
else
  echo "actions response HTTP $code: $(head -c 240 "$UAT_TMP/actions.json" 2>/dev/null | sanitize)"
  fail "GET /api/datalab/actions must return exactly three actions"
  finish
fi

# Old action ids are absent.
code="$(uat_curl POST /api/datalab/actions/prepare-databases/run '{"confirmPhrase":"PREPARE CASE A"}' "$UAT_TMP/old_action.json")"
if [ "$code" = "404" ] && [ "$(json_get "$UAT_TMP/old_action.json" 'd.get("code","")')" = "ACTION_NOT_FOUND" ]; then
  pass "removed old Data Lab action returns 404 ACTION_NOT_FOUND"
else
  fail "old action route returned HTTP $code code=$(json_get "$UAT_TMP/old_action.json" 'd.get("code","")')"
fi

preflight_ok() {
  local id="$1" out="$2" expected="$3"
  local code
  code="$(uat_curl POST "/api/datalab/actions/$id/preflight" '{}' "$out")"
  if [ "$code" != "200" ]; then
    echo "  preflight $id HTTP $code"
    return 1
  fi
  local res
  res="$(python3 - "$out" "$expected" <<'PY'
import json, sys
d = json.load(open(sys.argv[1]))
exp = set(sys.argv[2].split(","))
checks = d.get("checks") or []
got = {c.get("code") for c in checks}
ok = d.get("ok") is True and got == exp and len(checks) == len(exp) and all(c.get("ok") is True for c in checks)
print("OK" if ok else "BAD")
if not ok:
    print("  ok=", d.get("ok"))
    for c in checks:
        print("  %s ok=%s detail=%s" % (c.get("code"), c.get("ok"), str(c.get("detail", ""))[:240]))
PY
)"
  if [ "$res" = "OK" ]; then
    return 0
  fi
  echo "$res" | sanitize
  return 1
}

verify_status() {
  local cid="$1" body="$2" out="$3"
  local code
  code="$(uat_curl POST "/api/verify/$cid" "$body" "$out")"
  if [ "$code" != "200" ]; then
    echo "  verify $cid HTTP $code"
    return 1
  fi
  local st
  st="$(json_get "$out" 'd.get("status","")')"
  echo "$st"
  return 0
}

check_result_shape() {
  local out="$1"
  python3 - "$out" <<'PY'
import json, sys, datetime
d = json.load(open(sys.argv[1]))
required = ["checkId","status","observed","expected","reason","fixHint","checkedAt","evidence"]
if not all(k in d for k in required): raise SystemExit(1)
if d["status"] not in ("PASSED","FAILED","BLOCKED","NOT_VERIFIED"): raise SystemExit(1)
if not isinstance(d["observed"], list) or not len(d["observed"]): raise SystemExit(1)
if not isinstance(d["expected"], list) or not len(d["expected"]): raise SystemExit(1)
if not isinstance(d["evidence"], list) or not len(d["evidence"]): raise SystemExit(1)
datetime.datetime.fromisoformat(d["checkedAt"].replace("Z","+00:00"))
if d["status"] == "PASSED" and (d.get("reason") is not None or d.get("fixHint") is not None): raise SystemExit(1)
PY
}

# A fresh session must not inherit another session's preflight cache.
UAT_TMP_B="$UAT_TMP/b"
mkdir -p "$UAT_TMP_B"
code="$(curl -sS -m 10 -c "$UAT_TMP_B/cookies" -o "$UAT_TMP_B/boot.json" -w '%{http_code}' "$UAT_BASE/api/bootstrap" 2>/dev/null || echo 000)"
CSRF_B="$(json_get "$UAT_TMP_B/boot.json" 'd.get("csrfToken","")')"
if [ "$code" = "200" ] && [ -n "$CSRF_B" ]; then
  code="$(curl -sS -m 25 -b "$UAT_TMP_B/cookies" -H "x-pg-uat-csrf: $CSRF_B" -H 'content-type: application/json' -X POST --data '{"confirmPhrase":"PREPARE CASE A"}' -o "$UAT_TMP_B/run.json" -w '%{http_code}' "$UAT_BASE/api/datalab/actions/prepare-case-a/run" 2>/dev/null || echo 000)"
  if [ "$code" = "400" ] && [ "$(json_get "$UAT_TMP_B/run.json" 'd.get("code","")')" = "PREFLIGHT_REQUIRED" ]; then
    pass "run without per-session preflight -> 400 PREFLIGHT_REQUIRED"
  else
    fail "run without preflight returned HTTP $code code=$(json_get "$UAT_TMP_B/run.json" 'd.get("code","")')"
  fi
else
  fail "could not bootstrap second session for preflight isolation check"
fi

# --- Deterministic live negative preflight: isolated UAT process without any UAT password env
#     or CREDENTIALS_DIRECTORY. The same server code must answer ok:false with the exact missing
#     credential detail, cache that failure for this session, and refuse run with 409
#     PREFLIGHT_FAILED. This exercises the real preflight path, not a marker string in a test.
echo "-- negative preflight (isolated live UAT process) --"
ISO_DIR="$UAT_TMP/iso"
mkdir -p "$ISO_DIR"
ISO_PORT="$(python3 - <<'PY'
import socket
s = socket.socket()
s.bind(("127.0.0.1", 0))
print(s.getsockname()[1])
s.close()
PY
)"
cat > "$ISO_DIR/isolated-server.ts" <<EOF
import { createUatServer } from "$REPO_ROOT/uat-studio/server/index.ts";
const server = createUatServer({ port: $ISO_PORT, dbPath: "$ISO_DIR/uat-studio.sqlite", distDir: "$REPO_ROOT/uat-studio/dist" });
console.log(server.url);
EOF
ISO_PID=""
cleanup_iso() {
  if [ -n "${ISO_PID:-}" ]; then
    kill "$ISO_PID" 2>/dev/null || true
    wait "$ISO_PID" 2>/dev/null || true
  fi
}
trap 'cleanup_iso; cleanup_gate_tmp' EXIT
(
  cd "$REPO_ROOT"
  exec env -u CREDENTIALS_DIRECTORY \
    -u UAT_DATA_LAB_PASSWORD -u UAT_OPERATOR_PASSWORD \
    -u UAT_VERIFIER_PASSWORD -u UAT_CASE_B_OWNER_PASSWORD -u DEV_PASSWORD \
    UAT_HOST=127.0.0.1 UAT_ADMIN_API=http://127.0.0.1:4101 \
    bun run "$ISO_DIR/isolated-server.ts" >"$ISO_DIR/server.log" 2>&1
) &
ISO_PID=$!
ISO_READY=0
for _ in $(seq 1 50); do
  if curl -sS -m 1 -o /dev/null "http://127.0.0.1:$ISO_PORT/api/health" 2>/dev/null; then ISO_READY=1; break; fi
  sleep 0.2
done
if [ "$ISO_READY" -ne 1 ]; then
  fail "isolated UAT server did not become ready on 127.0.0.1:$ISO_PORT"
  echo "  isolated server log: $(tail -n 3 "$ISO_DIR/server.log" 2>/dev/null | sanitize)"
else
  code="$(curl -sS -m 10 -c "$ISO_DIR/cookies" -o "$ISO_DIR/boot.json" -w '%{http_code}' "http://127.0.0.1:$ISO_PORT/api/bootstrap" 2>/dev/null || echo 000)"
  ISO_CSRF="$(json_get "$ISO_DIR/boot.json" 'd.get("csrfToken","")')"
  if [ "$code" = "200" ] && [ -n "$ISO_CSRF" ]; then
    code="$(curl -sS -m 15 -b "$ISO_DIR/cookies" -H "x-pg-uat-csrf: $ISO_CSRF" -H 'content-type: application/json' -X POST --data '{}' -o "$ISO_DIR/pf.json" -w '%{http_code}' "http://127.0.0.1:$ISO_PORT/api/datalab/actions/prepare-case-a/preflight" 2>/dev/null || echo 000)"
    negative_ok="$(python3 - "$ISO_DIR/pf.json" <<'PY'
import json, sys
try:
    d = json.load(open(sys.argv[1]))
except Exception as exc:
    print(f"BAD invalid-json {exc}")
    raise SystemExit
checks = d.get("checks") or []
c = next((x for x in checks if x.get("code") == "CREDENTIALS_PRESENT"), None)
want = "Missing server credential: UAT_DATA_LAB_PASSWORD (systemd LoadCredential uat_data_lab_password). Ask the operator to redeploy the UAT service with the credential."
ok = d.get("ok") is False and isinstance(c, dict) and c.get("ok") is False and c.get("detail") == want
print("OK" if ok else f"BAD ok={d.get('ok')} detail={c.get('detail') if c else None!r}")
PY
)"
    if [ "$code" = "200" ] && [ "$negative_ok" = "OK" ]; then
      pass "isolated live preflight fails honestly with exact missing credential detail"
    else
      fail "isolated live preflight expected 200 ok:false with exact UAT_DATA_LAB_PASSWORD detail (HTTP $code, $negative_ok)"
    fi
    code="$(curl -sS -m 15 -b "$ISO_DIR/cookies" -H "x-pg-uat-csrf: $ISO_CSRF" -H 'content-type: application/json' -X POST --data '{"confirmPhrase":"PREPARE CASE A"}' -o "$ISO_DIR/run.json" -w '%{http_code}' "http://127.0.0.1:$ISO_PORT/api/datalab/actions/prepare-case-a/run" 2>/dev/null || echo 000)"
    if [ "$code" = "409" ] && [ "$(json_get "$ISO_DIR/run.json" 'd.get("code","")')" = "PREFLIGHT_FAILED" ]; then
      pass "isolated live run after failed preflight -> 409 PREFLIGHT_FAILED"
    else
      fail "isolated live run after failed preflight expected 409 PREFLIGHT_FAILED, got HTTP $code code=$(json_get "$ISO_DIR/run.json" 'd.get("code","")')"
    fi
  else
    fail "isolated live UAT bootstrap failed (HTTP $code)"
  fi
  cleanup_iso
  ISO_PID=""
fi

echo "-- prepare-case-a --"
if preflight_ok prepare-case-a "$UAT_TMP/pf_prepare.json" "CREDENTIALS_PRESENT,ADMIN_LOGIN,SANDBOX_PLANE,FAKE_RAILS_REACHABLE,API_CONTRACT"; then
  pass "prepare-case-a preflight 5/5 checks pass"
  PREP_OK=1
else
  fail "prepare-case-a preflight failed"
  PREP_OK=0
fi

extract_prepared() {
  local infile="$1"
  python3 - "$infile" <<'PY'
import json, sys, re
raw = open(sys.argv[1]).read()
d = json.loads(raw)
r = d.get("result") or {}
v = d.get("verification") or {}
checks = [
    d.get("ok") is True,
    str(r.get("linkKey", "")).startswith("sbx_"),
    r.get("checkoutUrl", "") == "http://127.0.0.1:8083/pay/" + str(r.get("linkKey", "")),
    r.get("amount") == "125.0000",
    r.get("currency") == "LYD",
    r.get("rail") == "edfali",
    r.get("ready") is True,
    r.get("workspace") == {"wallets": 1, "applications": 1, "links": 3, "payments": 0},
    isinstance(d.get("didForYou"), list) and d["didForYou"] == [
        "Reset the fixed Sandbox lab merchant workspace and seeded a fresh 125.0000 LYD payment link.",
        "Applied timeout_on_confirm to edfali on the Sandbox plane.",
        "Returned the link key and rail so the shared ready check can prove both facts.",
    ],
    isinstance(r.get("scenario"), dict) and r["scenario"].get("preset") == "timeout_on_confirm" and r["scenario"].get("overallFailureChancePercent") == 100 and r["scenario"].get("submitFailWeight") == 100 and r["scenario"].get("timeoutHangWeight") == 100,
    isinstance(v, dict) and v.get("checkId") == "case-a-ready" and v.get("status") == "PASSED",
    "testToken" not in raw and "testTokenWarning" not in raw,
    not re.search(r'pg_test_[A-Za-z0-9_-]{4,}', raw),
]
print("OK" if all(checks) else "BAD " + ",".join(str(i) for i, ok in enumerate(checks) if not ok))
if all(checks): print(r.get("linkKey"))
PY
}

if [ "$PREP_OK" = "1" ]; then
  # no-prewrite: run with phrase before preflight would be PREFLIGHT_REQUIRED, but prepare has preflight now;
  # confirmation phrase checks on this same session:
  code="$(uat_curl POST /api/datalab/actions/prepare-case-a/run '{}' "$UAT_TMP/run_nophrase.json")"
  if [ "$code" = "400" ] && [ "$(json_get "$UAT_TMP/run_nophrase.json" 'd.get("code","")')" = "CONFIRMATION_REQUIRED" ]; then
    pass "prepare run without confirmation phrase -> 400 CONFIRMATION_REQUIRED"
  else
    fail "prepare run without phrase returned HTTP $code code=$(json_get "$UAT_TMP/run_nophrase.json" 'd.get("code","")')"
  fi
  code="$(uat_curl POST /api/datalab/actions/prepare-case-a/run '{"confirmPhrase":"WRONG PHRASE"}' "$UAT_TMP/run_wrongphrase.json")"
  if [ "$code" = "400" ] && [ "$(json_get "$UAT_TMP/run_wrongphrase.json" 'd.get("code","")')" = "CONFIRMATION_REQUIRED" ]; then
    pass "prepare run with wrong phrase -> 400 CONFIRMATION_REQUIRED"
  else
    fail "prepare run with wrong phrase returned HTTP $code"
  fi
  code="$(uat_curl POST /api/datalab/actions/prepare-case-a/run '{"confirmPhrase":"PREPARE CASE A"}' "$UAT_TMP/run_prepare.json")"
  if [ "$code" = "200" ]; then
    res="$(extract_prepared "$UAT_TMP/run_prepare.json")"
    first="$(echo "$res" | head -n1)"
    if [ "$first" = "OK" ]; then
      LINK_KEY="$(echo "$res" | tail -n1)"
      pass "prepare-case-a passes preflight+confirmation and returns ready Sandbox link ${LINK_KEY:0:4}… without testToken"
      # Repeat prepare: fresh link key and same contract (RC-SBX).
      code2="$(uat_curl POST /api/datalab/actions/prepare-case-a/run '{"confirmPhrase":"PREPARE CASE A"}' "$UAT_TMP/run_prepare2.json")"
      if [ "$code2" = "200" ]; then
        res2="$(extract_prepared "$UAT_TMP/run_prepare2.json")"
        first2="$(echo "$res2" | head -n1)"
        LINK_KEY2="$(echo "$res2" | tail -n1)"
        if [ "$first2" = "OK" ] && [ "$LINK_KEY2" != "$LINK_KEY" ]; then
          LINK_KEY="$LINK_KEY2"
          pass "repeat prepare-case-a returns a new sbx_ link key"
        else
          fail "repeat prepare-case-a did not return a new valid link (flags=$first2 same=$([ "$LINK_KEY2" = "$LINK_KEY" ] && echo yes || echo no))"
        fi
      else
        fail "repeat prepare-case-a returned HTTP $code2"
      fi
    else
      echo "  prepare result flags: $first"
      echo "  response: $(head -c 500 "$UAT_TMP/run_prepare.json" | sanitize)"
      fail "prepare-case-a result failed contract checks"
    fi
  else
    fail "prepare-case-a run returned HTTP $code"
  fi
fi

if [ -n "${LINK_KEY:-}" ]; then
  for cid in datalab-credentials datalab-case-a-ready; do
    st="$(verify_status "$cid" '{}' "$UAT_TMP/v_$cid.json")"
    if [ "$st" = "PASSED" ] && check_result_shape "$UAT_TMP/v_$cid.json"; then
      pass "verify $cid PASSED"
    else
      echo "  $cid status=$st response=$(head -c 400 "$UAT_TMP/v_$cid.json" 2>/dev/null | sanitize)"
      fail "verify $cid expected PASSED"
    fi
  done
  body="{\"params\":{\"linkKey\":\"$LINK_KEY\"}}"
  st="$(verify_status case-a-ready "$body" "$UAT_TMP/v_case_a_ready.json")"
  if [ "$st" = "PASSED" ] && check_result_shape "$UAT_TMP/v_case_a_ready.json"; then
    pass "verify case-a-ready PASSED for prepared link"
  else
    echo "  case-a-ready status=$st response=$(head -c 500 "$UAT_TMP/v_case_a_ready.json" 2>/dev/null | sanitize)"
    fail "verify case-a-ready expected PASSED"
  fi
fi

echo "-- reset-case-a --"
if preflight_ok reset-case-a "$UAT_TMP/pf_reset.json" "CREDENTIALS_PRESENT,ADMIN_LOGIN,SANDBOX_PLANE,FAKE_RAILS_REACHABLE,API_CONTRACT"; then
  pass "reset-case-a preflight 5/5 checks pass"
  code="$(uat_curl POST /api/datalab/actions/reset-case-a/run '{}' "$UAT_TMP/reset_nophrase.json")"
  if [ "$code" = "400" ] && [ "$(json_get "$UAT_TMP/reset_nophrase.json" 'd.get("code","")')" = "CONFIRMATION_REQUIRED" ]; then
    pass "reset run without confirmation phrase -> 400 CONFIRMATION_REQUIRED"
  else
    fail "reset run without phrase returned HTTP $code"
  fi
  code="$(uat_curl POST /api/datalab/actions/reset-case-a/run '{"confirmPhrase":"RESET CASE A"}' "$UAT_TMP/run_reset.json")"
  if [ "$code" = "200" ]; then
    r="$(python3 - "$UAT_TMP/run_reset.json" <<'PY'
import json, sys
raw = open(sys.argv[1]).read()
d = json.loads(raw)
r = d.get("result") or {}
v = d.get("verification") or {}
sc = r.get("scenario") or {}
rs = r.get("reset") or {}
ok = (d.get("ok") is True and isinstance(rs, dict) and all(k in rs for k in ("links","applications","attempts","disputes"))
      and sc.get("preset") == "healthy" and sc.get("overallFailureChancePercent") == 0 and sc.get("submitFailWeight") == 40 and sc.get("timeoutHangWeight") == 14
      and r.get("ready") is True
      and isinstance(v, dict) and v.get("checkId") == "case-a-healthy-scenario" and v.get("status") == "PASSED"
      and isinstance(d.get("didForYou"), list) and d["didForYou"] == [
          "Reset the fixed Sandbox lab merchant workspace.",
          "Restored Edfali to Healthy baseline on the Sandbox plane.",
      ]
      and "testToken" not in raw)
print("OK" if ok else "BAD")
PY
)"
    if [ "$r" = "OK" ]; then
      pass "reset-case-a resets workspace and restores Edfali healthy baseline"
    else
      echo "  reset response: $(head -c 400 "$UAT_TMP/run_reset.json" | sanitize)"
      fail "reset-case-a result failed contract checks"
    fi
    if [ -n "${LINK_KEY:-}" ]; then
      st="$(verify_status case-a-ready "{\"params\":{\"linkKey\":\"$LINK_KEY\"}}" "$UAT_TMP/v_after_reset.json")"
      if [ "$st" = "FAILED" ] && check_result_shape "$UAT_TMP/v_after_reset.json"; then
        pass "case-a-ready honestly FAILED after reset (stale link, Healthy scenario)"
      else
        fail "case-a-ready after reset expected FAILED, got $st"
      fi
      st="$(verify_status datalab-case-a-ready '{}' "$UAT_TMP/v_dl_after_reset.json")"
      if [ "$st" = "BLOCKED" ] && check_result_shape "$UAT_TMP/v_dl_after_reset.json"; then
        pass "datalab-case-a-ready honestly BLOCKED after reset cleared lastPreparedLinkKey"
      else
        fail "datalab-case-a-ready after reset expected BLOCKED, got $st"
      fi
    fi
  else
    fail "reset-case-a run returned HTTP $code"
  fi
else
  fail "reset-case-a preflight failed"
fi

echo "-- find-case-b --"
if preflight_ok find-case-b "$UAT_TMP/pf_findb.json" "CREDENTIALS_PRESENT,AML_READ,OPERATOR_ACCOUNT,MERCHANT_ACCOUNT"; then
  pass "find-case-b preflight 4/4 checks pass"
  code="$(uat_curl POST /api/datalab/actions/find-case-b/run '{}' "$UAT_TMP/run_findb.json")"
  if [ "$code" = "200" ]; then
    r="$(python3 - "$UAT_TMP/run_findb.json" <<'PY'
import json, sys
raw = open(sys.argv[1]).read()
d = json.loads(raw)
r = d.get("result") or {}
v = d.get("verification") or {}
allowed = {"caseId","caseRef","subjectReference","merchantEmail","confidential","allowedRole","deniedRole","accounts","verification"}
forbidden_sub = ["triggerReason","reviewerNotes","trigger_reason","reviewer_notes","subjectName","AML_RULE:"]
result_without_verification = {k: val for k, val in r.items() if k != "verification"}
ok = (d.get("ok") is True
      and set(r.keys()) == allowed
      and r.get("caseId") == "10be6c18-d37b-747e-8889-000000021565"
      and r.get("caseRef") == "AML-00021565"
      and r.get("subjectReference") == "PA-MXVMDH1X-9D1A69552A"
      and r.get("merchantEmail") == "zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly"
      and r.get("confidential") is True
      and r.get("deniedRole") == "OPERATOR"
      and r.get("allowedRole") == ["COMPLIANCE","MLRO"]
      and isinstance(r.get("accounts"), dict) and r["accounts"].get("operator") == "uat.operator@pg.dev" and r["accounts"].get("merchantOwner") == "uat.caseb.owner@uat.local"
      and isinstance(v, dict) and v.get("checkId") == "datalab-case-b-ready" and v.get("status") == "PASSED"
      and all(k not in raw for k in forbidden_sub)
      and "evidence" not in result_without_verification
      and "amount" not in result_without_verification and "severity" not in result_without_verification)
print("OK" if ok else "BAD keys=" + ",".join(sorted(r.keys())))
PY
)"
    if [ "$r" = "OK" ]; then
      pass "find-case-b returns only non-confidential identifiers with expected role facts"
    else
      echo "  find-case-b: $r"
      echo "  response: $(head -c 400 "$UAT_TMP/run_findb.json" | sanitize)"
      fail "find-case-b result failed contract checks"
    fi
  else
    fail "find-case-b run returned HTTP $code"
  fi
  st="$(verify_status datalab-case-b-ready '{}' "$UAT_TMP/v_case_b_ready.json")"
  if [ "$st" = "PASSED" ] && check_result_shape "$UAT_TMP/v_case_b_ready.json"; then
    pass "verify datalab-case-b-ready PASSED"
  else
    fail "verify datalab-case-b-ready expected PASSED, got $st"
  fi
else
  fail "find-case-b preflight failed"
fi

echo "-- logs and CSRF --"
code="$(uat_curl GET '/api/datalab/logs?limit=100' '' "$UAT_TMP/logs.json")"
if [ "$code" = "200" ]; then
  r="$(python3 - "$UAT_TMP/logs.json" <<'PY'
import json, sys, re
raw = open(sys.argv[1]).read()
d = json.loads(raw)
logs = d.get("logs")
ok = (isinstance(logs, list) and len(logs) >= 3
      and all(all(k in l and l.get(k) not in (None, "") for k in ("id","actionId","result","durationMs","createdAt","summary")) for l in logs)
      and any(l.get("actionId") == "prepare-case-a" for l in logs)
      and any(l.get("actionId") == "reset-case-a" for l in logs)
      and any(l.get("actionId") == "find-case-b" for l in logs))
leak = re.search(r'pg_(live|test|sbx)_[A-Za-z0-9_-]{6,}|"testToken"\s*:|testTokenWarning|Bearer\s+[A-Za-z0-9._-]{8,}|eyJ[A-Za-z0-9_-]+\.|AML_RULE:|"triggerReason"\s*:|"reviewerNotes"\s*:', raw)
print("OK" if ok and not leak else ("LEAK" if leak else "BAD"))
PY
)"
  if [ "$r" = "OK" ]; then
    pass "Data Lab logs contain redacted entries for all three actions and no secret/confidential value"
  else
    echo "  logs check: $r"
    fail "Data Lab logs check failed"
  fi
else
  fail "GET /api/datalab/logs returned HTTP $code"
fi

code="$(curl -sS -m 8 -b "$UAT_TMP/cookies" -H 'content-type: application/json' -X POST --data '{"confirmPhrase":"PREPARE CASE A"}' -o "$UAT_TMP/nocsrf_run.json" -w '%{http_code}' "$UAT_BASE/api/datalab/actions/prepare-case-a/run" 2>/dev/null || echo 000)"
if [ "$code" = "403" ] && [ "$(json_get "$UAT_TMP/nocsrf_run.json" 'd.get("code","")')" = "UAT_CSRF_INVALID" ]; then
  pass "Data Lab run without CSRF -> 403 UAT_CSRF_INVALID"
else
  fail "Data Lab run without CSRF returned HTTP $code"
fi

finish
