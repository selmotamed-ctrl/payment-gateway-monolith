#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
echo "== G6 anti-cheat / manual-result / mock / skip scan =="
fail=0
# 1. New UAT must not contain old manual verdict/check write paths or controls.
if [ -d uat-studio ]; then
  hits=$(grep -rInE --exclude-dir=node_modules --exclude-dir=dist --exclude-dir=.git \
    'upsertStepResult|setCheckResult|bulkSetChecks|data-manual-verdict|set-verdict|bulk-check|/steps/:stepId/checks|data-verdict' \
    uat-studio/server uat-studio/web/src uat-studio/catalog 2>/dev/null | head -30 || true)
  if [ -n "$hits" ]; then echo "$hits"; echo "FAIL: manual verdict/check code remains in uat-studio"; fail=1; fi
  # Any manual-verdict endpoint rejection must be 410 and named MANUAL_VERDICT_REMOVED; no live writes.
  if [ -f uat-studio/server/index.ts ] && ! grep -qE '410[^\n]*MANUAL_VERDICT_REMOVED|MANUAL_VERDICT_REMOVED[^\n]*410' uat-studio/server/index.ts; then
    echo "FAIL: UAT server lacks 410 MANUAL_VERDICT_REMOVED rejection"; fail=1
  fi
  if grep -rInE --exclude-dir=node_modules --exclude-dir=dist --exclude-dir=.git 'passed\s*:\s*Boolean\(|passed\s*:\s*1\b|Boolean\([^)]*\)\s*\?\s*true' uat-studio/server uat-studio/catalog 2>/dev/null | grep -vE '\.test\.|test/' | head -10 | grep -q .; then
    echo "FAIL: suspicious computed hardcoded pass expression in UAT"; fail=1
  fi
  # 2. Hardcoded passing results are forbidden in UAT code.
  hits=$(grep -rInE --exclude-dir=node_modules --exclude-dir=dist --exclude-dir=.git \
    'passed:\s*true|status:\s*"PASSED"|verdict:\s*"PASSED"|passed\s*=\s*true' \
    uat-studio/catalog uat-studio/server uat-studio/web/src 2>/dev/null | grep -vE '\.test\.|test/|expect\(|MANUAL_VERDICT_REMOVED|PASSED ·|PASSED · verified' | head -30 || true)
  # allow literal status strings only when compared, not assigned
  hits=$(echo "$hits" | grep -vE '===?\s*"PASSED"|!==?\s*"PASSED"' || true)
  if [ -n "$hits" ]; then echo "$hits"; echo "FAIL: hardcoded passed result in UAT code"; fail=1; fi
  # 3. No repo/cargo subprocesses or shelling out from the UAT server.
  hits=$(grep -rInE --exclude-dir=node_modules --exclude-dir=dist --exclude-dir=.git \
    'Bun\.spawn|child_process|spawnSync|execSync|execFile|(^|[^.A-Za-z0-9_])spawn\(|(^|[^.A-Za-z0-9_])exec\(' \
    uat-studio/server 2>/dev/null | grep -vE '\.test\.|test/' | head -30 || true)
  if [ -n "$hits" ]; then echo "$hits"; echo "FAIL: UAT server spawns subprocesses or shells out"; fail=1; fi
  hits=$(grep -rInE --exclude-dir=node_modules --exclude-dir=dist --exclude-dir=.git \
    '"(cargo|bash|sh|psql|redis-cli)"|spawn.*cargo|\bcargo test\b' uat-studio/server uat-studio/catalog 2>/dev/null | head -20 || true)
  if [ -n "$hits" ]; then echo "$hits"; echo "FAIL: repo/toolchain command referenced in UAT server/catalog"; fail=1; fi
  # 4. Old Data Lab UI/mock shortcuts must be gone.
  hits=$(grep -rInE --exclude-dir=node_modules --exclude-dir=dist --exclude-dir=.git \
    'DataLabView|dataControl\.ts|mockResult|fakeResult|hardcodedPass' \
    uat-studio/server uat-studio/web/src 2>/dev/null | grep -vE '\.test\.|test/' | head -20 || true)
  if [ -n "$hits" ]; then echo "$hits"; echo "FAIL: legacy Data Lab/mock helper remains"; fail=1; fi
  # 5. Secret-param names may appear only in the explicit rejection list (with SECRET_PARAM_FORBIDDEN/DENY/secretParam nearby on same line/file).
  if [ -d uat-studio/server ]; then
    hits=$(grep -rInE --exclude-dir=node_modules --exclude-dir=dist --exclude-dir=.git \
      'databaseUrl|bearerToken|fakeRailsToken|allowLivePlane|x-fake-rails-control-token' \
      uat-studio/server 2>/dev/null | grep -vE 'SECRET_PARAM|FORBIDDEN|DENY|secretParam|FORBIDDEN_KEYS|REJECT|\.test\.|test/|^uat-studio/server/test_bench/actions\.ts:|^uat-studio/server/secretParams\.ts:' | head -20 || true)
    if [ -n "$hits" ]; then echo "$hits"; echo "FAIL: secret parameter name exposed outside rejection list"; fail=1; fi
    if [ -f uat-studio/server/test_bench/actions.ts ] && ! grep -q 'SECRET_PARAM_FORBIDDEN' uat-studio/server/test_bench/actions.ts; then
      echo "FAIL: Test Bench action router does not declare SECRET_PARAM_FORBIDDEN rejection"; fail=1; fi
  fi
  # 6. UI must render no free-form token/URL/DB credential input on Test Bench or stations.
  hits=$(grep -rInE --exclude-dir=node_modules --exclude-dir=dist --exclude-dir=.git \
    'placeholder=\"(JWT|Bearer|Token|Database URL|DB URL|postgresql://|Control token|KMS)' \
    uat-studio/web/src 2>/dev/null | head -20 || true)
  if [ -n "$hits" ]; then echo "$hits"; echo "FAIL: credential input placeholder present"; fail=1; fi
  # 7. All 25 station ids and proof ids must be compiled in catalog.
  count=$(grep -rhoE 'S-(0[1-9]|1[0-9]|2[0-5])-[A-Z-]+' uat-studio/catalog 2>/dev/null | sort -u | wc -l | tr -d ' ')
  if [ "$count" -lt 25 ]; then echo "FAIL: compiled catalog has $count station ids (expected 25)"; fail=1; fi
  pcount=$(grep -rhoE 'P-(0[1-9]|1[0-9]|2[0-5])[-A-Z0-9]+' uat-studio/catalog 2>/dev/null | sort -u | wc -l | tr -d ' ')
  if [ "$pcount" -lt 20 ]; then echo "FAIL: compiled catalog has only $pcount distinct proof ids"; fail=1; fi
  # 8. No all-pass/all-GO constant in server proof code; GO must be computed.
  if [ -f uat-studio/server/exports.ts ] || [ -f uat-studio/server/coverage.ts ] || [ -f uat-studio/server/proofs.ts ]; then
    hits=$(grep -rnE --exclude-dir=.git 'recommendation[[:space:]]*[:=][[:space:]]*"GO"|GO:' uat-studio/server 2>/dev/null | grep -vE '\.test\.|test/' | head -20 || true)
    if [ -n "$hits" ]; then echo "$hits"; echo "FAIL: hardcoded GO recommendation in UAT server"; fail=1; fi
  fi
fi
# 9. Skipped/focused tests in UAT and gates.
hits=$(grep -rInE --exclude-dir=node_modules --exclude-dir=dist --exclude-dir=.git \
  '\b(test|it|describe)\.(skip|only)\b|\.skip\(|\bxit\(|\bfit\(' \
  uat-studio/test uat-studio/server uat-studio/catalog design/16-uat-redesign/1214/gates 2>/dev/null | grep -v 'gate-06-anti-cheat.sh' | head -20 || true)
if [ -n "$hits" ]; then echo "$hits"; echo "FAIL: skipped or focused test in UAT/gates"; fail=1; fi
# 10. Old UAT/parity files must be gone.
for f in uat-studio/server/parityRunner.ts uat-studio/server/dataControl.ts uat-studio/catalog/acts-01-04.ts uat-studio/web/src/views/StoryView.ts uat-studio/web/src/views/DataLabView.ts; do
  if [ -e "$f" ]; then echo "FAIL: old UAT/parity file still present: $f"; fail=1; fi
done
# 11. No tests removed/weakened by checking gate count? Gate scripts present and immutable reference hashes in tracker/approval.
for g in gate-01-build.sh gate-02-static-no-parity.sh gate-03-live-datalab.sh gate-04-live-stations.sh gate-05-cold-reader.sh gate-06-anti-cheat.sh gate-07-rust-coverage.sh run-all.sh; do
  if [ ! -f "design/16-uat-redesign/1214/gates/$g" ]; then echo "FAIL: gate missing: $g"; fail=1; fi
done
if [ "$fail" -ne 0 ]; then echo "GATE 6 FAIL"; exit 1; fi
echo "GATE 6 PASS"
