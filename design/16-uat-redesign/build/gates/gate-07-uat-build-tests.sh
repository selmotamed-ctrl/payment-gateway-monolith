#!/usr/bin/env bash
# Gate 07 — UAT build, typecheck, unit tests, required L5 files, dist contract, UI package untouched.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/_lib.sh"

cd "$REPO_ROOT"

echo "== Gate 07: UAT build, typecheck and tests =="

REQUIRED=(
  uat-studio/catalog/l5/index.ts
  uat-studio/catalog/l5/types.ts
  uat-studio/catalog/l5/terms.ts
  uat-studio/catalog/l5/chrome.ts
  uat-studio/catalog/l5/home.ts
  uat-studio/catalog/l5/caseA.ts
  uat-studio/catalog/l5/caseB.ts
  uat-studio/catalog/l5/areas.ts
  uat-studio/catalog/l5/a13.ts
  uat-studio/catalog/l5/datalab.ts
  uat-studio/catalog/l5/states.ts
  uat-studio/catalog/l5/help.ts
  uat-studio/catalog/l5/notes.ts
  uat-studio/catalog/l5/gloss.ts
  uat-studio/catalog/l5/recipes.ts
  uat-studio/catalog/l5/verifiers.ts
  uat-studio/server/http.ts
  uat-studio/server/session.ts
  uat-studio/server/store.ts
  uat-studio/server/redact.ts
  uat-studio/server/credentials.ts
  uat-studio/server/product-client.ts
  uat-studio/server/datalab/catalog.ts
  uat-studio/server/datalab/preflight.ts
  uat-studio/server/datalab/actions.ts
  uat-studio/server/routes/datalab.ts
  uat-studio/server/routes/verify.ts
  uat-studio/server/verifiers/registry.ts
  uat-studio/server/verifiers/case-a.ts
  uat-studio/server/verifiers/case-b.ts
  uat-studio/server/verifiers/a13.ts
  uat-studio/server/verifiers/areas.ts
  uat-studio/server/verifiers/datalab.ts
  uat-studio/web/index.html
  uat-studio/web/src/main.ts
  uat-studio/web/src/router.ts
  uat-studio/web/src/i18n.ts
  uat-studio/web/src/views/shell.ts
  uat-studio/web/src/views/home.ts
  uat-studio/web/src/views/caseA.ts
  uat-studio/web/src/views/caseB.ts
  uat-studio/web/src/views/area.ts
  uat-studio/web/src/views/dataLab.ts
  uat-studio/web/src/views/states.ts
  uat-studio/web/src/views/help.ts
  uat-studio/web/src/views/reset.ts
  uat-studio/web/src/views/notes.ts
  uat-studio/test/l5-server.test.ts
  uat-studio/test/l5-datalab.test.ts
  uat-studio/test/l5-verifiers.test.ts
  uat-studio/test/l5-catalog.test.ts
  uat-studio/test/l5-i18n.test.ts
  uat-studio/test/l5-no-parity.test.ts
)
for f in "${REQUIRED[@]}"; do
  require_file "$f"
done

pkg_version="$(python3 -c 'import json;print(json.load(open("uat-studio/package.json")).get("version",""))' 2>/dev/null)"
pkg_desc="$(python3 -c 'import json;print(json.load(open("uat-studio/package.json")).get("description",""))' 2>/dev/null)"
if [ "$pkg_version" = "2.0.0" ] && ! echo "$pkg_desc" | grep -qi 'parity'; then
  pass "uat-studio/package.json version 2.0.0 without parity wording"
else
  fail "uat-studio/package.json version/description wrong (version=$pkg_version)"
fi
deps="$(python3 -c 'import json;d=json.load(open("uat-studio/package.json"));print(len(d.get("dependencies") or {}))' 2>/dev/null)"
if [ "$deps" = "0" ]; then
  pass "uat-studio adds no runtime dependencies"
else
  fail "uat-studio package.json declares $deps runtime dependencies (expected 0)"
fi

if [ -z "$(git status --porcelain -- packages/ui 2>/dev/null)" ]; then
  pass "packages/ui has no working-tree changes"
else
  fail "packages/ui has working-tree changes"
fi

if [ -f uat-studio/catalog/l5/index.ts ]; then
  out="$(cd uat-studio && bun run build 2>&1)"; rc=$?
  echo "$out" | tail -n 10 | sanitize
  if [ "$rc" -eq 0 ]; then pass "bun run build succeeds"; else fail "bun run build failed (exit $rc)"; fi

  out="$(cd uat-studio && bun run typecheck 2>&1)"; rc=$?
  echo "$out" | tail -n 10 | sanitize
  if [ "$rc" -eq 0 ]; then pass "bun run typecheck succeeds"; else fail "bun run typecheck failed (exit $rc)"; fi

  out="$(cd uat-studio && bun test 2>&1)"; rc=$?
  echo "$out" | tail -n 15 | sanitize
  if [ "$rc" -eq 0 ] && echo "$out" | grep -Eq '[1-9][0-9]* pass' && ! echo "$out" | grep -Eq '[1-9][0-9]* fail'; then
    pass "bun test passes with new L5 tests"
  else
    fail "bun test failed (exit $rc)"
  fi
  for tf in l5-server l5-datalab l5-verifiers l5-catalog l5-i18n l5-no-parity; do
    if [ -f "uat-studio/test/$tf.test.ts" ] && [ "$(wc -l < "uat-studio/test/$tf.test.ts")" -gt 5 ]; then
      pass "required test file present and non-trivial: test/$tf.test.ts"
    else
      fail "required test file missing or empty: test/$tf.test.ts"
    fi
  done

  if [ -f uat-studio/dist/index.html ] && grep -q '<title>The Part Wall — UAT for the payment gateway</title>' uat-studio/dist/index.html && grep -q 'src="/app.js"' uat-studio/dist/index.html && [ -s uat-studio/dist/app.js ] && [ -s uat-studio/dist/app.css ]; then
    if grep -q 'The Part Wall' uat-studio/dist/app.js && grep -q '/api/bootstrap' uat-studio/dist/app.js && grep -q '/api/verify/' uat-studio/dist/app.js && grep -q '/api/datalab/' uat-studio/dist/app.js && [ "$(wc -c < uat-studio/dist/app.js)" -gt 12000 ]; then
      pass "dist/index.html has exact title, external /app.js + /app.css and real SPA bundle markers"
    else
      fail "dist/app.js lacks required SPA markers (/api/bootstrap, /api/verify/, /api/datalab/) or is a stub"
    fi
  else
    fail "dist output missing exact title or external app.js/app.css"
  fi
  if grep -qE 'https?://[^"'"'"']*(fonts|cdn|unpkg|jsdelivr)' uat-studio/web/index.html 2>/dev/null; then
    fail "UAT index.html references an external CDN/font"
  else
    pass "UAT index.html has no external CDN/font reference"
  fi
else
  fail "new L5 UAT cannot be built: catalog/l5/index.ts missing"
fi

finish
