#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
echo "== G2 static no-parity scan =="
fail=0
for p in \
  backend-rs/PARITY.md \
  backend-rs/tests/parity \
  backend-rs/tests/parity-fixtures \
  backend-rs/tools/parity \
  uat-studio/server/parityRunner.ts \
  companion-app/tests/crypto-parity.test.ts \
  companion-app/tests/transform-parity.test.ts \
  backend-rs/crates/pg-deploy-plan/tests/planner_parity.rs \
  backend-rs/crates/pg-guard/tests/resolver_parity.rs \
  backend-rs/crates/pg-report-engine/tests/spec_hash_parity.rs \
  backend-rs/crates/pg-spec-importer/tests/schema_parity.rs \
  backend-rs/crates/pg-spec-importer/tests/transcript_parity.rs \
  backend-rs/bins/core-rs/tests/inventory_parity.rs \
  backend-rs/crates/pg-upstream/src/shadow.rs; do
  if [ -e "$p" ]; then echo "FAIL: parity artifact still exists: $p"; fail=1; fi
done
# Active TS-parity tokens must be gone outside design history, generated artifacts, reports and tests' domain terms.
hits=$(grep -rInE --exclude-dir=.git --exclude-dir=node_modules --exclude-dir=target --exclude-dir=dist \
  --exclude-dir=1214 --exclude-dir=helium --exclude-dir=human-thoughts-ignore-not-for-ai-agent \
  --exclude-dir=reports --exclude-dir=blueprint.md \
  'RustParity|rustParity|RUST_501|RUST_DEVIATIONS|totalRustDeviations|rustParityBadge|tools/parity|PARITY\.md|compareRunsParity|ParityClassification|--parity-ledger|ParitySummary|tsOrigin|ts_origin|KNOWN_DEVIATION|KNOWN DEV|expectedRustParity|rustParityStatus|parityRunner|parity-fixtures|DataLab|dataControl\.ts' \
  . 2>/dev/null | grep -vE 'project-design/(TRACKER|status)|design/14-rust-port|docs/reports/|backend-rs/db/schema-snapshot|backend-rs/crates/pg-types/src/generated|backend-rs/db/report-schema-catalog|backend-rs/blueprint.md' | head -60 || true)
if [ -n "$hits" ]; then echo "$hits"; echo "FAIL: active TS parity tokens remain"; fail=1; fi
# No old UAT story/act/card/parity files may remain.
if [ -d uat-studio/catalog ]; then
  old=$(find uat-studio/catalog -maxdepth 1 -type f \( -name 'acts-*.ts' -o -name 'act-07-integration.ts' -o -name 'act-16-evolution.ts' -o -name 'types.ts' \) 2>/dev/null || true)
  if [ -n "$old" ]; then echo "FAIL: old UAT catalog files remain:"; echo "$old"; fail=1; fi
fi
for f in uat-studio/server/parityRunner.ts uat-studio/server/dataControl.ts uat-studio/web/src/views/DataLabView.ts uat-studio/web/src/views/StoryView.ts; do
  if [ -e "$f" ]; then echo "FAIL: old UAT file still present: $f"; fail=1; fi
done
# The new UAT tree must contain no parity/known-deviation/501 terminology at all.
if [ -d uat-studio ]; then
  old2=$(grep -rInEi --exclude-dir=node_modules --exclude-dir=dist --exclude-dir=coverage \
    'rust.?parity|typescript.?parity|parity.?ledger|parity.?summary|parity.?classification|parity.?status|known.?deviation|known.?dev\b|rust.?501|rust.?deviation|expectedrust|lest? parity|datalabview|datacontrol\.ts' \
    uat-studio 2>/dev/null | grep -vE 'design-source-map|README\.md' | head -40 || true)
  if [ -n "$old2" ]; then echo "$old2"; echo "FAIL: parity wording/old Data Lab remains in uat-studio"; fail=1; fi
fi
# Route policy must be Rust-owned: origin (not tsOrigin), non-empty, and no historical TS/design paths.
if [ -f backend-rs/bins/core-rs/routes-policy.json ]; then
  if ! python3 - <<'PY'
import json, sys
rows=json.load(open('backend-rs/bins/core-rs/routes-policy.json'))
bad=[]
for r in rows:
    if 'tsOrigin' in r or 'ts_origin' in r:
        bad.append(('ts-key', r.get('method'), r.get('path')))
        continue
    o=r.get('origin')
    if not isinstance(o,str) or not o.strip():
        bad.append(('missing-origin', r.get('method'), r.get('path')))
    elif any(x in o for x in ('core-back/', 'design/', 'deploy/', '.ts:')):
        bad.append(('historical-origin', o))
if bad:
    print('FAIL: route policy origin violations:', bad[:10]); sys.exit(1)
PY
  then fail=1; fi
fi
if [ "$fail" -ne 0 ]; then echo "GATE 2 FAIL: parity leftovers found"; exit 1; fi
echo "GATE 2 PASS"
