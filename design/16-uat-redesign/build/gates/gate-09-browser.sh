#!/usr/bin/env bash
# Gate 09 — real Chromium against the UAT Studio: Home, direct links, controls, Arabic chrome, mobile, console.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/_lib.sh"

cd "$REPO_ROOT"

echo "== Gate 09: browser verification =="

if [ ! -x "$CHROME_BIN" ]; then
  fail "Chromium executable missing: $CHROME_BIN"
  finish
fi
if [ ! -d "$REPO_ROOT/tests/node_modules/playwright" ]; then
  fail "Playwright package missing under tests/node_modules"
  finish
fi
if [ ! -f uat-studio/catalog/l5/index.ts ]; then
  fail "new L5 catalog missing; browser check cannot pass (old UAT does not have The Part Wall)"
fi

out="$(UAT_BASE="$UAT_BASE" CHECKOUT_PORTAL_BASE="${CHECKOUT_PORTAL_BASE:-http://127.0.0.1:8083}" PLAYWRIGHT_CHROMIUM_EXECUTABLE="$CHROME_BIN" \
  bun "$GATES_DIR/gate-09-browser-check.ts" "$REPO_ROOT/tests" 2>&1)"
rc=$?
echo "$out" | head -n 120 | sanitize
if [ "$rc" -eq 0 ] && echo "$out" | grep -q 'BROWSER CHECK PASSED'; then
  pass "Chromium checks passed against $UAT_BASE"
else
  fail "Chromium checks failed (exit $rc)"
fi

finish
