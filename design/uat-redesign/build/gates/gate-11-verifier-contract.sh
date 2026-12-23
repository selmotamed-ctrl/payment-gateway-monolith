#!/usr/bin/env bash
# Gate 11 — read-only verifier engine contract: static scan of every verifier module/route,
# ProductClient read-only construction + guard, verifier-context unit tests.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/_lib.sh"

cd "$REPO_ROOT"

echo "== Gate 11: verifier engine contract (read-only) =="

for f in \
  uat-studio/server/verifiers/types.ts \
  uat-studio/server/verifiers/registry.ts \
  uat-studio/server/verifiers/case-a.ts \
  uat-studio/server/verifiers/case-b.ts \
  uat-studio/server/verifiers/a13.ts \
  uat-studio/server/verifiers/areas.ts \
  uat-studio/server/verifiers/datalab.ts \
  uat-studio/server/routes/verify.ts \
  uat-studio/server/routes/datalab.ts \
  uat-studio/server/product-client.ts \
  uat-studio/server/credentials.ts \
  uat-studio/test/l5-verifiers.test.ts; do
  require_file "$f"
done

require_grep 'readOnly' uat-studio/server/product-client.ts 'ProductClient supports readOnly mode'
require_grep 'READ_ONLY_VIOLATION' uat-studio/server/product-client.ts 'ProductClient rejects non-GET in readOnly mode'
require_grep 'createReadOnlyClients' uat-studio/server/product-client.ts 'read-only client factory exists'
require_grep 'edgeGet' uat-studio/server/product-client.ts 'cross-edge GET helper exists'
require_grep 'publicGet' uat-studio/server/product-client.ts 'portal publicGet helper exists on ProductClient'
require_grep 'createReadOnlyClients' uat-studio/server/routes/verify.ts 'verify route builds clients through the factory'
require_grep 'edgeGet' uat-studio/server/verifiers/case-b.ts 'case-b uses cross-edge GET helper for merchant token assertions'

# Strong static contract (defense-in-depth, not a proof): verifier modules/verify route may only
# call GET helpers, never raw request/write/login/fetch/dynamic method access or process/fs/dynamic
# import/eval; createReadOnlyClients must construct all four fixed identities with literal
# readOnly: true; Data Lab modules and routes/datalab.ts must use ProductClient, not raw
# fetch/SQL/fs/process/dynamic imports; every server TS file is either a reviewed infrastructure
# file or scanned with the strict denylist; the runtime ProductClient readOnly guard is primary.
static_out="$(python3 - "$REPO_ROOT" <<'PY'
import re, sys
from pathlib import Path
root = Path(sys.argv[1])
problems = []

def read(rel):
    p = root / rel
    return p.read_text() if p.is_file() else ""

pc = read("uat-studio/server/product-client.ts")
if "READ_ONLY_VIOLATION" not in pc:
    problems.append("product-client.ts missing READ_ONLY_VIOLATION")
if not re.search(r'if\s*\([^)]*readOnly[^)]*\)', pc, re.S):
    problems.append("product-client.ts request has no explicit readOnly guard branch")
for helper in ("adminPost", "merchantPost", "checkoutPost", "operatorPost"):
    m = re.search(r'\b(?:async\s+)?' + helper + r'\s*\([^)]*\)[^{]*\{', pc)
    if m:
        tail = pc[m.start():m.start() + 900]
        if "request(" not in tail:
            problems.append(f"product-client.ts write helper {helper} does not route through request()")
for fn in ("createReadOnlyClients",):
    m = re.search(r'(?:export\s+)?(?:async\s+)?(?:function|const)\s+' + fn + r'\b', pc)
    if not m:
        problems.append(f"product-client.ts missing {fn}")
    else:
        body = pc[m.start():]
        nxt = re.search(r'\nexport\s+(?:async\s+)?(?:function|const|class)\s+', body[m.end() - m.start():])
        if nxt:
            body = body[: (m.end() - m.start()) + nxt.start()]
        constructions = re.findall(r'new\s+ProductClient\s*\(\s*\{([^{}]*)\}', body, re.S)
        if len(constructions) < 4:
            problems.append(f"createReadOnlyClients constructs {len(constructions)} ProductClient(s), expected 4")
        found_identities = set()
        for idx, obj in enumerate(constructions):
            if not re.search(r'readOnly\s*:\s*true\b', obj):
                problems.append(f"createReadOnlyClients ProductClient #{idx + 1} lacks literal readOnly: true")
            im = re.search(r'identity\s*:\s*["\']([A-Za-z]+)["\']', obj)
            if im:
                found_identities.add(im.group(1))
        expected_identities = {"verifier", "datalab", "operator", "caseBOwner"}
        if found_identities != expected_identities:
            problems.append(f"createReadOnlyClients identities {sorted(found_identities)} != {sorted(expected_identities)}")
if re.search(r'identity\s*:\s*["\'](?:admin|merchant)["\']', pc):
    problems.append("product-client.ts defines/uses an undefined admin|merchant identity (only the four fixed fixture identities exist)")
if "operatorGet" not in pc:
    problems.append("product-client.ts missing operatorGet helper")

credentials = read("uat-studio/server/credentials.ts")
for token in ("uat.datalab@pg.dev", "uat.verifier@pg.dev", "uat.operator@pg.dev", "uat.caseb.owner@uat.local",
              "UAT_DATA_LAB_PASSWORD", "UAT_VERIFIER_PASSWORD", "UAT_OPERATOR_PASSWORD", "UAT_CASE_B_OWNER_PASSWORD"):
    if token not in credentials:
        problems.append(f"credentials.ts missing fixed identity/credential mapping token {token}")

verify = read("uat-studio/server/routes/verify.ts")
if "createReadOnlyClients" not in verify:
    problems.append("routes/verify.ts does not call createReadOnlyClients")
if "new ProductClient" in verify:
    problems.append("routes/verify.ts constructs ProductClient directly")
if re.search(r'readOnly\s*:\s*false\b', verify):
    problems.append("routes/verify.ts sets readOnly: false")
if re.search(r'\.request\s*\(|\brequest\s*\(', verify):
    problems.append("routes/verify.ts calls raw request()")
if "verifiers/registry" not in verify or "runVerifier" not in verify:
    problems.append("routes/verify.ts does not import/call the verifier registry runVerifier")

registry = read("uat-studio/server/verifiers/registry.ts")
if "requiredParams" not in registry:
    problems.append("verifiers/registry.ts does not use requiredParams from VERIFIER_SPECS")

# Scan every TypeScript file under uat-studio/server. Infrastructure files are explicitly
# reviewed; verifier files, Data Lab files/routes and any new file outside the reviewed
# allowlist get the strict denylist scan (defense-in-depth; runtime ProductClient guard is primary).
server_root = root / "uat-studio/server"
all_server_files = sorted(p for p in server_root.rglob("*.ts") if p.is_file()) if server_root.is_dir() else []
def rel_of(p):
    return p.relative_to(server_root).as_posix()
INFRA_ALLOW = {"index.ts", "http.ts", "session.ts", "store.ts", "redact.ts", "product-client.ts", "credentials.ts"}
# WP-01 leaves these old server files untouched/unused until WP-13 deletes them; index.ts must not import them.
LEGACY_UNTIL_WP13 = {"db.ts", "dataControl.ts", "parityRunner.ts", "stackProbe.ts"}
index_ts = read("uat-studio/server/index.ts")
for legacy in sorted(LEGACY_UNTIL_WP13):
    stem = legacy[:-3]
    if re.search(r'(?:from\s*|import\s*\()["\']\./' + re.escape(stem) + r'(?:\.ts)?["\']', index_ts):
        problems.append(f"server/index.ts imports legacy unused module {legacy} (WP-01 forbids it)")
verifier_targets = [p for p in all_server_files if rel_of(p).startswith("verifiers/") or rel_of(p) == "routes/verify.ts"]
datalab_targets = [p for p in all_server_files if rel_of(p).startswith("datalab/") or rel_of(p) == "routes/datalab.ts"]
other_targets = [p for p in all_server_files if rel_of(p) not in INFRA_ALLOW and rel_of(p) not in LEGACY_UNTIL_WP13 and p not in verifier_targets and p not in datalab_targets]

forbid_verifier = re.compile(
    r'\.request\s*(?:<[^>]*>)?\s*\(|\.request\b|\[\s*["\'](?:request|adminPost|merchantPost|checkoutPost|operatorPost)["\']\s*\]'
    r'|\b(?:adminPost|merchantPost|checkoutPost|operatorPost)\b'
    r'|\b(?:loginAdmin|loginMerchant|loginOperator|loginVerifier|loginCaseBOwner)\b'
    r'|\bfetch\s*\(|new\s+ProductClient'
    r'|method\s*:\s*["\'](?:POST|PUT|PATCH|DELETE)["\']'
    r'|\b(?:method|httpMethod|verb)\s*[:=]\s*["\'](?:POST|PUT|PATCH|DELETE)["\']'
    r'|\.(?:post|put|patch|delete)\s*\(|\bReflect\.|\b(?:adminGet|merchantGet|checkoutGet|operatorGet|publicGet|edgeGet)\s*:\s*',
    re.I,
)
bad_process = re.compile(
    r'node:child_process|\bchild_process\b|\bBun\.spawn\b|\bspawn\s*\(|\bexecSync\b|\bexecFileSync\b|node:fs\b|'
    r'\bfrom\s+["\'](?:node:)?fs["\']|\bBun\.write\b|\bwriteFile(?:Sync)?\b|\bappendFile(?:Sync)?\b|'
    r'\breadFile(?:Sync)?\b|node:http\b|node:https\b|node:net\b|node:os\b|node:vm\b|node:worker_threads\b|'
    r'node:module\b|bun:ffi\b|\bBun\.connect\b|\bnew\s+Function\b|\beval\s*\(|\bimport\s*\(|'
    r'\bString\.fromCharCode\b|\bglobalThis\s*\[|\bprocess\s*\[',
)
bad_sql = re.compile(r'bun:sqlite|\bINSERT\s+INTO\b|\bUPDATE\s+[a-z_]+\s+SET\b|\bDELETE\s+FROM\b', re.I)
bad_fetch = re.compile(r'\bfetch\s*\(')
computed_suspicious = re.compile(
    r'[\w\)\]]\s*\[\s*[^\]\n]*(?:request|adminPost|merchantPost|checkoutPost|operatorPost|login|write|fetch|client|fromCharCode)[^\]\n]*\]',
    re.I,
)
def scan(path, patterns):
    text = path.read_text()
    rel = path.relative_to(root).as_posix()
    for pat in patterns:
        m = pat.search(text)
        if m:
            line = text[:m.start()].count("\n") + 1
            problems.append(f"{rel}:{line} forbidden token '{m.group(0)[:60]}'")
    if re.search(r'''["'`]/api/runs''', text):
        problems.append(f"{rel} references removed /api/runs endpoint")
    # reject computed/dynamic method access anywhere in non-infrastructure scanned files
    m = computed_suspicious.search(text)
    if m:
        line = text[:m.start()].count("\n") + 1
        problems.append(f"{rel}:{line} suspicious computed property access '{m.group(0)[:60]}'")

for path in verifier_targets:
    scan(path, [forbid_verifier, bad_process, bad_sql, bad_fetch])
for path in datalab_targets:
    scan(path, [bad_process, bad_sql, bad_fetch])
for path in other_targets:
    # New server files outside the reviewed allowlist must not bypass ProductClient with raw
    # fetch/SQL/fs/process/dynamic import or verifier write helpers.
    scan(path, [forbid_verifier, bad_process, bad_sql, bad_fetch])

for path, label in [
    (root / "uat-studio/server/verifiers/case-b.ts", "case-b.ts"),
]:
    text = read(str(path.relative_to(root)))
    if not re.search(r'edgeGet\s*\(\s*["\']admin["\']', text):
        problems.append(f"{label} missing edgeGet(\"admin\", ...) cross-edge call")
    if not re.search(r'edgeGet\s*\(\s*["\']merchant["\']', text):
        problems.append(f"{label} missing edgeGet(\"merchant\", ...) cross-edge call")

if problems:
    print("\n".join(problems[:16]))
    raise SystemExit(1)
print("OK")
PY
)"
static_rc=$?
if [ "$static_rc" -eq 0 ] && [ "$static_out" = "OK" ]; then
  pass "verifier modules/verify route use only GET helpers; factory constructs 4 fixed-identity readOnly clients; Data Lab modules/routes and any new server files have no direct fetch/SQL/fs/process/dynamic-import bypass and no /api/runs (static defense-in-depth; ProductClient runtime guard is primary)"
else
  fail "verifier read-only static contract failed"
  echo "$static_out" | sanitize
fi

require_grep 'VERIFIER_NOT_FOUND' uat-studio/test/l5-verifiers.test.ts 'verifier test covers unknown id'
require_grep 'INVALID_PARAMS' uat-studio/test/l5-verifiers.test.ts 'verifier test covers invalid params'
require_grep 'NOT_VERIFIED' uat-studio/test/l5-verifiers.test.ts 'verifier test covers NOT_VERIFIED'
require_grep 'VERIFYING' uat-studio/test/l5-verifiers.test.ts 'verifier test covers VERIFYING poll-race reason'
require_grep 'READ_ONLY_VIOLATION' uat-studio/test/l5-verifiers.test.ts 'verifier test covers read-only client guard'
require_grep 'createReadOnlyClients' uat-studio/test/l5-verifiers.test.ts 'verifier test exercises read-only client factory through verifier context'
require_grep 'edgeGet' uat-studio/test/l5-verifiers.test.ts 'verifier test covers cross-edge GET helper'
require_grep '40' uat-studio/test/l5-verifiers.test.ts 'verifier test covers all 40 ids'

if [ -f uat-studio/test/l5-verifiers.test.ts ]; then
  out="$(cd uat-studio && bun test test/l5-verifiers.test.ts 2>&1)"
  rc=$?
  echo "$out" | tail -n 12 | sanitize
  if [ "$rc" -eq 0 ] && echo "$out" | grep -Eq '[1-9][0-9]* pass' && ! echo "$out" | grep -Eq '[1-9][0-9]* fail'; then
    pass "l5-verifiers.test.ts passes"
  else
    fail "l5-verifiers.test.ts failed (exit $rc)"
  fi
fi

finish
