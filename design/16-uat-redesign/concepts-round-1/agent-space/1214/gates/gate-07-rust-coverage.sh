#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
echo "== G7 Rust re-coverage & workspace gates =="
missing=0
for f in \
  backend-rs/bins/core-rs/tests/route_inventory.rs \
  backend-rs/crates/pg-deploy-plan/tests/planner_projection.rs \
  backend-rs/crates/pg-guard/tests/resolver_behavior.rs \
  backend-rs/crates/pg-report-engine/tests/spec_hash_golden.rs \
  backend-rs/crates/pg-spec-importer/tests/schema_validation.rs \
  backend-rs/crates/pg-spec-importer/tests/transcript_golden.rs \
  companion-app/tests/crypto-behavior.test.ts \
  companion-app/tests/transform-behavior.test.ts; do
  if [ ! -f "$f" ]; then echo "MISSING rewritten Rust-owned test: $f"; missing=1; fi
done
for f in backend-rs/PARITY.md backend-rs/tests/parity backend-rs/tests/parity-fixtures \
  backend-rs/tools/parity \
  backend-rs/crates/pg-upstream/src/shadow.rs \
  backend-rs/crates/pg-deploy-plan/tests/planner_parity.rs \
  backend-rs/crates/pg-guard/tests/resolver_parity.rs \
  backend-rs/crates/pg-report-engine/tests/spec_hash_parity.rs \
  backend-rs/bins/core-rs/tests/inventory_parity.rs \
  companion-app/tests/crypto-parity.test.ts companion-app/tests/transform-parity.test.ts; do
  if [ -e "$f" ]; then echo "OLD parity file still exists: $f"; missing=1; fi
done
if [ "$missing" -ne 0 ]; then echo "GATE 7 FAIL: parity removal/rewritten cargo test files are not in place yet"; exit 1; fi
python3 - <<'PY'
import json, sys
from pathlib import Path
policy=json.load(open('backend-rs/bins/core-rs/routes-policy.json'))
if len(policy)!=679:
    print(f'FAIL: routes-policy.json has {len(policy)} routes, expected 679'); sys.exit(1)
if sum(1 for r in policy if str(r.get('path','')).startswith('/internal/uat/'))!=7:
    print('FAIL: routes-policy.json must contain 7 /internal/uat/ routes'); sys.exit(1)
if any('origin' not in r or not r.get('origin') or any(x in r['origin'] for x in ('core-back/','design/','deploy/','.ts:')) for r in policy):
    print('FAIL: routes-policy.json has missing or historical origins'); sys.exit(1)
routes=json.load(open('backend-rs/tests/golden-vectors/route-inventory/routes.json'))
if len(routes)!=679 or any(set(r.keys())!={'method','fullPath'} for r in routes):
    print(f'FAIL: route-inventory/routes.json must be 679 minimal {{method,fullPath}} rows, got {len(routes)}'); sys.exit(1)
edge=json.load(open('backend-rs/tests/golden-vectors/route-inventory/edge-routes.json'))
counts={'admin':0,'merchant':0,'checkout':0}
for r in edge:
    svc=str(r.get('service','')).lower()
    key='admin' if 'admin' in svc else 'merchant' if 'merchant' in svc else 'checkout' if 'checkout' in svc else None
    if key is None: print(f'FAIL: unexpected edge snapshot service {r.get("service")!r}'); sys.exit(1)
    counts[key]+=1
if counts!={'admin':456,'merchant':127,'checkout':18}:
    print(f'FAIL: edge route snapshot counts {counts}, expected admin=456 merchant=127 checkout=18'); sys.exit(1)
for f in ['backend-rs/bins/core-rs/tests/route_inventory.rs','backend-rs/crates/pg-deploy-plan/tests/planner_projection.rs','backend-rs/crates/pg-guard/tests/resolver_behavior.rs','backend-rs/crates/pg-report-engine/tests/spec_hash_golden.rs','backend-rs/crates/pg-spec-importer/tests/schema_validation.rs','backend-rs/crates/pg-spec-importer/tests/transcript_golden.rs']:
    text=Path(f).read_text()
    if len(text.splitlines())<8 or 'assert' not in text:
        print(f'FAIL: rewritten Rust test {f} looks trivial'); sys.exit(1)
for f in ['companion-app/tests/crypto-behavior.test.ts','companion-app/tests/transform-behavior.test.ts']:
    text=Path(f).read_text()
    if len(text.splitlines())<8 or not any(x in text for x in ('expect(','assert','test(')):
        print(f'FAIL: rewritten companion test {f} looks trivial'); sys.exit(1)
print('PASS: route policy/inventory snapshots and rewritten Rust tests are substantive')
PY
: "${DATABASE_URL:?DATABASE_URL is required for live DB tests in gate-07 (test server PostgreSQL 18)}"
export REQUIRE_DB_TESTS=1
export SCHEMA_GATE_DB_TESTS=1
export EXECUTION_PLANE="${EXECUTION_PLANE:-LIVE}"
cd backend-rs
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p core-rs --lib
cargo test -p core-rs --test route_inventory --test report_transcripts
cargo test -p pg-deploy-plan --test planner_projection
cargo test -p pg-guard --test resolver_behavior
cargo test -p pg-report-engine --test spec_hash_golden
cargo test -p pg-spec-importer
cargo test -p pg-upstream --lib
cargo run -q -p core-rs -- migrate lint
cargo run -q -p core-rs -- routes check
cargo run -q -p core-rs -- schema check-sql-objects --strict
cargo run -q -p core-rs -- schema snapshot --check
cargo run -q -p core-rs -- schema codegen --check
sha256sum -c tests/golden-vectors/MANIFEST.sha256
cd ..
(cd companion-app && bun run content:check && bun test)
bun scripts/project-design/build.ts --check
check_out=$(bun scripts/project-design/check.ts 2>&1 || true)
echo "$check_out" | grep -vE '^design source not mapped: design/16-uat-redesign/helium/|^project-design check failed$|^project-design check passed$|^project-design: generated files are up to date$' > /tmp/pg-check-filtered.$$ || true
if [ -s /tmp/pg-check-filtered.$$ ]; then
  cat /tmp/pg-check-filtered.$$
  rm -f /tmp/pg-check-filtered.$$
  echo "FAIL: project-design check reported issues outside the untouched helium namespace"; exit 1
fi
rm -f /tmp/pg-check-filtered.$$ || true
git diff --check
echo "GATE 7 PASS"
