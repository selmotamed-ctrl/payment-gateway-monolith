#!/usr/bin/env bash
# Gate 05 — product fixes WP-05..WP-08: source assertions, named Rust tests (incl. real PG),
# live Fake Rails /ready JSON and checkout return JSON branch.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/_lib.sh"

cd "$REPO_ROOT"

echo "== Gate 05: product fixes (AML detail/search, checkout return/OTP, Fake Rails /ready, poll race) =="

# --- WP-05 AML detail + case-ref search ---
require_grep 'ref_type::text' backend-rs/bins/core-rs/src/routes/admin_aml.rs 'AML detail selects ref_type::text'
if grep -qF 'SELECT id, ref_type, ref_id, description FROM journal_entries WHERE id = $1' backend-rs/bins/core-rs/src/routes/admin_aml.rs 2>/dev/null; then
  fail "AML detail still has the old ref_type query without ::text"
else
  pass "old AML ref_type query removed"
fi
require_grep 'split_case_ref_search' backend-rs/bins/core-rs/src/routes/admin_aml/list.rs 'case-ref search splitter exists'
require_grep 'push_case_ref_condition' backend-rs/bins/core-rs/src/routes/admin_aml/list.rs 'case-ref SQL condition helper exists'
require_grep "replace\(c\.id::text" backend-rs/bins/core-rs/src/routes/admin_aml/list.rs 'case-ref SQL filters UUID suffix'
require_grep 'aml_case_detail_reads_hold_journal_entry_ref_type' backend-rs/bins/core-rs/src/routes/admin_aml/tests.rs 'AML detail regression test exists'
require_grep 'aml_case_search_by_case_ref_returns_the_case' backend-rs/bins/core-rs/src/routes/admin_aml/tests.rs 'AML case-ref DB regression test exists'

# --- WP-06 checkout front base URL, JSON return, OTP initial field, reference ---
require_grep 'CHECKOUT_FRONT_BASE_URL' backend-rs/crates/pg-deploy-plan/src/service_env.rs 'deploy renders CHECKOUT_FRONT_BASE_URL'
require_grep 'checkout_front_base_url' backend-rs/crates/pg-deploy-plan/src/service_env.rs 'shared checkout_front_base_url derivation exists'
require_grep 'service_env::checkout_front_base_url' backend-rs/bins/pgctl/src/commands_local.rs 'local launcher uses shared checkout_front_base_url derivation'
if [ -f backend-rs/bins/pgctl/src/commands_local.rs ] && grep -q 'LOCAL_CHECKOUT_FRONT_PORT' backend-rs/bins/pgctl/src/commands_local.rs; then
  fail "commands_local.rs still has stale LOCAL_CHECKOUT_FRONT_PORT helper (:5103)"
else
  pass "commands_local.rs stale LOCAL_CHECKOUT_FRONT_PORT helper removed"
fi
require_grep 'checkout_edge_env_renders_front_base_url_from_the_local_port' backend-rs/crates/pg-deploy-plan/src/service_env.rs 'checkout base URL unit test exists'
require_grep 'local_deploy_env_renders_loopback_checkout_front_base_url' backend-rs/crates/pg-deploy-plan/src/service_env.rs 'local deploy env loopback base URL regression test exists'
require_grep 'local_edge_env_uses_the_shared_checkout_front_base_url' backend-rs/bins/pgctl/src/commands_local.rs 'local edge env checkout base URL uses shared derivation test exists'
require_grep 'return_format_json_returns_the_core_payload_without_redirect' backend-rs/bins/checkout-edge/tests/certificate_and_return.rs 'return JSON branch test exists'
require_grep 'return_redirect_uses_configured_front_base' backend-rs/bins/checkout-edge/tests/certificate_and_return.rs 'redirect configured base test exists'
if grep -qE 'format.*json|json.*format' backend-rs/bins/checkout-edge/src/service.rs 2>/dev/null; then
  pass "checkout-edge service has a JSON format branch marker"
else
  fail "checkout-edge service missing JSON format branch near handle_return"
fi
require_grep 'format=json' checkout-front/src/pages/pay/status/index.tsx 'status page requests return JSON with ?format=json'
require_grep 'eq_ignore_ascii_case\("OTP"\)' backend-rs/bins/core-rs/src/routes/checkout/pay.rs 'visible rail fields skip OTP entries'
require_grep 'eq_ignore_ascii_case\("OTP"\)' backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs 'initiate validation skips OTP fields'
require_grep 'otp_fields_are_not_required_on_initiate' backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs 'OTP initiate regression test exists'
if python3 - <<'PY'
from pathlib import Path
p = Path('checkout-front/src/pages/pay/[linkKey]/index.tsx').read_text()
start = p.find('phase.value === "ACTION" && (')
end = p.find('phase.value === "CONFIRMING" && (', start)
ok = (
    start != -1 and end != -1 and end > start
    and 'SurfaceCard' in p[start:end]
    and 'renderAction()' in p[start:end]
    and 'renderReference()' in p[start:end]
)
raise SystemExit(0 if ok else 1)
PY
then
  pass "checkout ACTION SurfaceCard renders Payment Reference"
else
  fail "checkout ACTION SurfaceCard does not call renderReference()"
fi

# --- WP-07 Fake Rails /ready Nginx proxy ---
require_grep 'location = /ready' backend-rs/crates/pg-deploy-plan/src/nginx.rs 'Nginx vhost has exact /ready location'
require_grep 'fake_rails_vhost_proxies_ready_and_health' backend-rs/crates/pg-deploy-plan/src/nginx.rs 'Fake Rails /ready nginx test exists'

# --- WP-08 poll-race UNKNOWN fix ---
require_grep 'submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying' backend-rs/crates/pg-flow-engine/src/engine.rs 'poll-race regression test exists'
require_grep 'verifying_can_become_unknown_on_ambiguous_submit' backend-rs/crates/pg-domain-flow/src/transition.rs 'VERIFYING -> UNKNOWN transition test exists'
require_grep 'PaymentStatus::Verifying \| PaymentStatus::Authorizing' backend-rs/crates/pg-flow-engine/src/engine.rs 'run_confirm handles Verifying|Authorizing conflict'

run_cargo_one() {
  local label="$1" marker_file="$2" marker_pattern="$3"; shift 3
  if [ ! -f "$marker_file" ] || ! grep -qE -- "$marker_pattern" "$marker_file"; then
    fail "rust test: $label (test marker missing in $marker_file; test not run)"
    return
  fi
  local out rc
  out="$(cd "$REPO_ROOT/backend-rs" && "$@" 2>&1)"
  rc=$?
  if [ "$rc" -eq 0 ] && echo "$out" | grep -Eq '[1-9][0-9]* passed' && ! echo "$out" | grep -Eq '[1-9][0-9]* (failed|ignored)'; then
    pass "rust test: $label"
  else
    fail "rust test: $label (exit $rc; expected at least 1 passed and 0 failed/ignored)"
    echo "$out" | tail -n 12 | sanitize
  fi
}

run_cargo_one "checkout_edge_env_renders_front_base_url_from_the_local_port" \
  backend-rs/crates/pg-deploy-plan/src/service_env.rs checkout_edge_env_renders_front_base_url_from_the_local_port \
  cargo test -q -p pg-deploy-plan --lib checkout_edge_env_renders_front_base_url_from_the_local_port
run_cargo_one "local_deploy_env_renders_loopback_checkout_front_base_url" \
  backend-rs/crates/pg-deploy-plan/src/service_env.rs local_deploy_env_renders_loopback_checkout_front_base_url \
  cargo test -q -p pg-deploy-plan --lib local_deploy_env_renders_loopback_checkout_front_base_url
run_cargo_one "local_edge_env_uses_the_shared_checkout_front_base_url" \
  backend-rs/bins/pgctl/src/commands_local.rs local_edge_env_uses_the_shared_checkout_front_base_url \
  cargo test -q -p pgctl --bin pgctl local_edge_env_uses_the_shared_checkout_front_base_url
run_cargo_one "fake_rails_vhost_proxies_ready_and_health" \
  backend-rs/crates/pg-deploy-plan/src/nginx.rs fake_rails_vhost_proxies_ready_and_health \
  cargo test -q -p pg-deploy-plan --lib nginx::tests::fake_rails_vhost_proxies_ready_and_health
run_cargo_one "submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying" \
  backend-rs/crates/pg-flow-engine/src/engine.rs submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying \
  cargo test -q -p pg-flow-engine --lib submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying
run_cargo_one "verifying_can_become_unknown_on_ambiguous_submit" \
  backend-rs/crates/pg-domain-flow/src/transition.rs verifying_can_become_unknown_on_ambiguous_submit \
  cargo test -q -p pg-domain-flow --lib verifying_can_become_unknown_on_ambiguous_submit
run_cargo_one "otp_fields_are_not_required_on_initiate" \
  backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs otp_fields_are_not_required_on_initiate \
  cargo test -q -p core-rs --lib otp_fields_are_not_required_on_initiate
run_cargo_one "case_ref_search_filters_by_uuid_suffix" \
  backend-rs/bins/core-rs/src/routes/admin_aml/list.rs case_ref_search_filters_by_uuid_suffix \
  cargo test -q -p core-rs --lib case_ref_search_filters_by_uuid_suffix
run_cargo_one "return_format_json_returns_the_core_payload_without_redirect" \
  backend-rs/bins/checkout-edge/tests/certificate_and_return.rs return_format_json_returns_the_core_payload_without_redirect \
  cargo test -q -p checkout-edge --test certificate_and_return return_format_json_returns_the_core_payload_without_redirect

# DB-backed AML tests run with the isolated scratch PostgreSQL from test-env.sh.
if grep -qE 'aml_case_detail_reads_hold_journal_entry_ref_type' backend-rs/bins/core-rs/src/routes/admin_aml/tests.rs 2>/dev/null \
   && grep -qE 'aml_case_search_by_case_ref_returns_the_case' backend-rs/bins/core-rs/src/routes/admin_aml/tests.rs 2>/dev/null; then
  if bash "$GATES_DIR/test-env.sh" setup; then
    # shellcheck disable=SC1091
    source /tmp/opencode/uat-test-env/env.sh
    run_cargo_one "aml_case_detail_reads_hold_journal_entry_ref_type" \
      backend-rs/bins/core-rs/src/routes/admin_aml/tests.rs aml_case_detail_reads_hold_journal_entry_ref_type \
      cargo test -q -p core-rs --lib aml_case_detail_reads_hold_journal_entry_ref_type
    run_cargo_one "aml_case_search_by_case_ref_returns_the_case" \
      backend-rs/bins/core-rs/src/routes/admin_aml/tests.rs aml_case_search_by_case_ref_returns_the_case \
      cargo test -q -p core-rs --lib aml_case_search_by_case_ref_returns_the_case
  else
    fail "rust tests: AML DB tests unable to provision scratch PostgreSQL/Redis"
  fi
else
  fail "rust test: AML DB tests not run (markers missing)"
fi

# --- live Fake Rails /ready through the generated Nginx vhost ---
new_gate_tmp
code="$(curl -sk -m 8 -D "$UAT_TMP/fr.headers" -o "$UAT_TMP/fr.json" -w '%{http_code}' https://127.0.0.1:8447/ready 2>/dev/null || echo 000)"
ctype="$(grep -i '^content-type:' "$UAT_TMP/fr.headers" 2>/dev/null | head -n1 | tr -d '\r' | cut -d' ' -f2-)"
if [ "$code" = "200" ] && echo "$ctype" | grep -qi 'application/json' && [ "$(json_get "$UAT_TMP/fr.json" 'd.get("ready") is True')" = "True" ]; then
  pass "live https://127.0.0.1:8447/ready returns 200 JSON ready:true"
else
  fail "live https://127.0.0.1:8447/ready returned HTTP $code content-type='${ctype:-none}' jsonReady=$(json_get "$UAT_TMP/fr.json" 'd.get("ready")')"
fi

# --- live checkout return JSON branch: 404 error path and real known-attempt success path ---
code="$(curl -sS -m 8 -D "$UAT_TMP/ret.headers" -o "$UAT_TMP/ret.json" -w '%{http_code}' 'http://127.0.0.1:8083/api/v1/return/PA-NOTREAL?format=json' 2>/dev/null || echo 000)"
rctype="$(grep -i '^content-type:' "$UAT_TMP/ret.headers" 2>/dev/null | head -n1 | tr -d '\r' | cut -d' ' -f2-)"
if [ "$code" = "404" ] && echo "$rctype" | grep -qi 'application/json' && ! grep -qi '^location:' "$UAT_TMP/ret.headers" 2>/dev/null; then
  pass "live checkout return ?format=json answers JSON 404 without redirect"
else
  fail "live checkout return ?format=json returned HTTP $code content-type='${rctype:-none}' location=$(grep -ic '^location:' "$UAT_TMP/ret.headers" 2>/dev/null || echo 0)"
fi

# Real success branch: obtain one known SUCCEEDED Live attempt reference via the admin edge
# (uses DEV_PASSWORD from deploy/deploy.local.env / UAT_ADMIN_PASSWORD; never prints it/token).
ADMIN_API="${UAT_ADMIN_API:-http://127.0.0.1:4101}"
ADMIN_EMAIL="${UAT_ADMIN_EMAIL:-dev-admin@payment-gateway.local}"
REF_OUT="$(python3 - "$UAT_TMP" "$ADMIN_EMAIL" "$ADMIN_API" <<'PY'
import json, os, pathlib, sys, urllib.request, urllib.error
tmp = pathlib.Path(sys.argv[1]); email = sys.argv[2]; admin_api = sys.argv[3].rstrip("/")
password = os.environ.get("UAT_ADMIN_PASSWORD") or os.environ.get("DEV_PASSWORD") or ""
if not password:
    p = pathlib.Path("deploy/deploy.local.env")
    if p.is_file():
        for line in p.read_text().splitlines():
            s = line.strip()
            if s.startswith("DEV_PASSWORD="):
                v = s.split("=", 1)[1].strip()
                if len(v) >= 2 and v[0] in "\"'" and v[-1] == v[0]: v = v[1:-1]
                password = v; break
if not password:
    print("NO_DEV_PASSWORD"); raise SystemExit(0)
def call(req):
    try:
        with urllib.request.urlopen(req, timeout=15) as resp: return resp.status, json.loads(resp.read().decode())
    except urllib.error.HTTPError as exc: return exc.code, {}
body = json.dumps({"identifier": email, "password": password}).encode()
st, d = call(urllib.request.Request(admin_api + "/api/v1/admin/auth/login", data=body, headers={"content-type": "application/json"}, method="POST"))
token = ((d.get("data") or {}).get("token") or d.get("token") or "") if isinstance(d, dict) else ""
if st != 200 or not token:
    print(f"ADMIN_LOGIN_FAILED_{st}"); raise SystemExit(0)
req = urllib.request.Request(admin_api + "/api/v1/admin/transactions?status=SUCCEEDED&page=1&pageSize=1", headers={"authorization": "Bearer " + token})
st, d = call(req)
rows = d.get("transactions") or [] if isinstance(d, dict) else []
ref = rows[0].get("reference") if rows else ""
if st != 200 or not isinstance(ref, str) or not ref.startswith("PA-"):
    print(f"NO_SUCCEEDED_ATTEMPT_{st}"); raise SystemExit(0)
pathlib.Path(tmp / "ret_ref").write_text(ref)
print("OK")
PY
)"
if [ "$REF_OUT" = "OK" ] && [ -s "$UAT_TMP/ret_ref" ]; then
  REF="$(cat "$UAT_TMP/ret_ref")"
  code="$(curl -sS -m 15 -D "$UAT_TMP/retok.headers" -H 'Accept: application/json' -o "$UAT_TMP/retok.json" -w '%{http_code}' "http://127.0.0.1:8083/api/v1/return/$REF?format=json" 2>/dev/null || echo 000)"
  rctype="$(grep -i '^content-type:' "$UAT_TMP/retok.headers" 2>/dev/null | head -n1 | tr -d '\r' | cut -d' ' -f2-)"
  if [ "$code" = "200" ] && echo "$rctype" | grep -qi 'application/json' && ! grep -qi '^location:' "$UAT_TMP/retok.headers" 2>/dev/null \
     && [ "$(json_get "$UAT_TMP/retok.json" 'd.get("status","")')" = "SUCCEEDED" ] \
     && [ "$(json_get "$UAT_TMP/retok.json" 'd.get("reference","")')" = "$REF" ]; then
    pass "live checkout return ?format=json for known SUCCEEDED attempt returns 200 JSON without redirect"
  else
    fail "live checkout return ?format=json success path returned HTTP $code content-type='${rctype:-none}' location=$(grep -ic '^location:' "$UAT_TMP/retok.headers" 2>/dev/null || echo 0) status=$(json_get "$UAT_TMP/retok.json" 'd.get("status","")')"
  fi
  # Non-JSON browser navigation must 302 to the configured local Checkout portal base (WP-06 local rule).
  lcode="$(curl -sS -m 15 -D "$UAT_TMP/retloc.headers" -o /dev/null -w '%{http_code}' "http://127.0.0.1:8083/api/v1/return/$REF" 2>/dev/null || echo 000)"
  location="$(grep -i '^location:' "$UAT_TMP/retloc.headers" 2>/dev/null | head -n1 | tr -d '\r' | cut -d' ' -f2-)"
  expected_loc="http://127.0.0.1:8083/pay/status?attempt_token=$REF&reference=$REF"
  if [ "$lcode" = "302" ] && [ "$location" = "$expected_loc" ]; then
    pass "live checkout return 302 Location is the authored local status page ($expected_loc)"
  else
    fail "live checkout return 302 Location mismatch (HTTP $lcode location='${location:-none}' expected='$expected_loc')"
  fi
else
  fail "live checkout return success-path check could not establish admin session or find a SUCCEEDED attempt ($REF_OUT)"
fi

finish
