#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
echo "== G1 build/typecheck/tests =="
missing=0
for f in \
  uat-studio/catalog/stations.ts \
  uat-studio/catalog/coverage.ts \
  uat-studio/catalog/glossary.ts \
  uat-studio/server/proofs.ts \
  uat-studio/server/coverage.ts \
  uat-studio/server/exports.ts \
  uat-studio/server/test_bench/actions.ts \
  uat-studio/web/src/views/TestBenchView.ts \
  uat-studio/web/src/router.ts; do
  if [ ! -f "$f" ]; then echo "MISSING: $f"; missing=1; fi
done
if [ "$missing" -ne 0 ]; then echo "GATE 1 FAIL: new Atlas implementation files are missing"; exit 1; fi
station_count=$(grep -rhoE 'S-(0[1-9]|1[0-9]|2[0-5])-[A-Z-]+' uat-studio/catalog 2>/dev/null | sort -u | wc -l | tr -d ' ')
if [ "$station_count" -ne 25 ]; then echo "GATE 1 FAIL: catalog has $station_count station ids, expected 25"; exit 1; fi
for f in uat-studio/catalog/stations/route-1.ts uat-studio/catalog/stations/route-2-extra.ts uat-studio/catalog/stations/route-3.ts uat-studio/catalog/stations/route-4.ts uat-studio/catalog/stations/route-5.ts uat-studio/catalog/stations/route-6.ts; do
  if [ ! -f "$f" ]; then echo "GATE 1 FAIL: missing station catalog file $f"; exit 1; fi
done
cd uat-studio
bun run typecheck
bun run test
bun run build
cd ..
bun run ui:audit
bun run ui:icons:check
bun run ui:typecheck
bun run ui:test
echo "GATE 1 PASS"
