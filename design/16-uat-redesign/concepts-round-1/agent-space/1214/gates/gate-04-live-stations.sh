#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../../../.."
echo "== G4 live browser stations against test server =="
UAT_BASE_URL="${UAT_BASE_URL:-http://127.0.0.1:5299}"
CHROME="${PLAYWRIGHT_CHROME_PATH:-/home/salem/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome}"
EVIDENCE_DIR="${EVIDENCE_DIR:-/tmp/opencode/atlas-gate4}"
mkdir -p "$EVIDENCE_DIR"
if [ ! -x "$CHROME" ]; then echo "GATE 4 FAIL: Playwright Chromium not found at $CHROME"; exit 1; fi
if ! node design/16-uat-redesign/1214/gates/gate-04-live-stations.mjs "$UAT_BASE_URL" "$CHROME" "$EVIDENCE_DIR" "$@"; then
  echo "GATE 4 FAIL"; exit 1
fi
echo "GATE 4 PASS"
