#!/usr/bin/env bash
# Gate 08 — content conformance: coverage matrix complete, catalog exports/facts/terms/chrome/exact copy.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/_lib.sh"

cd "$REPO_ROOT"

echo "== Gate 08: content conformance =="

for f in \
  design/16-uat-redesign/build/plan.md \
  design/16-uat-redesign/build/data/terms.md \
  design/16-uat-redesign/build/data/areas.md \
  design/16-uat-redesign/build/data/recipes.md \
  design/16-uat-redesign/build/data/steps.md \
  design/16-uat-redesign/build/data/verifiers.md \
  design/16-uat-redesign/build/data/expected-states.md \
  design/16-uat-redesign/build/coverage-matrix.md; do
  require_file "$f"
done

# Coverage matrix: exactly C-01..C-64, 7 non-empty cells per row, no placeholders/false gates.
cov_out="$(python3 - <<'PY'
import re
from pathlib import Path
p = Path("design/16-uat-redesign/build/coverage-matrix.md")
text = p.read_text()
rows = [l for l in text.splitlines() if l.startswith("| C-")]
ids, bad = [], []
for line in rows:
    cells = [c.strip() for c in line.strip().strip("|").split("|")]
    ids.append(cells[0] if cells else "")
    if len(cells) != 7 or any(not c for c in cells):
        bad.append(cells[0] if cells else "?")
expected = [f"C-{i:02d}" for i in range(1, 65)]
missing = [x for x in expected if x not in ids]
extra = [x for x in ids if x not in expected]
dupes = sorted({x for x in ids if ids.count(x) > 1})
problems = []
if len(rows) != 64 or bad or missing or extra or dupes:
    problems.append(f"rows={len(rows)} bad={bad} missing={missing} extra={extra} dupes={dupes}")
for line in rows:
    cells = [c.strip() for c in line.strip().strip("|").split("|")]
    if len(cells) != 7: continue
    auto = cells[4]
    if "?" in auto or "live?" in auto or "case-b-owner-ready" in auto:
        problems.append(f"{cells[0]} unresolved automated-test claim: {auto}")
    for m in re.finditer(r'gates/(gate-[0-9]{2})', auto):
        if not Path(f"design/16-uat-redesign/build/gates/{m.group(1)}-").exists():
            pass
    for m in re.finditer(r'gate-([0-9]{2})', auto):
        matches = list(Path("design/16-uat-redesign/build/gates").glob(f"gate-{m.group(1)}*"))
        if not matches:
            problems.append(f"{cells[0]} references missing gate-{m.group(1)}")
if "case-b-owner-ready" in text:
    problems.append("ghost verifier case-b-owner-ready still referenced")
if not problems:
    print("OK")
else:
    print("; ".join(problems[:8]))
PY
)"
if [ "$cov_out" = "OK" ]; then
  pass "coverage matrix has all 64 rows (C-01..C-64), no blank cells, valid gate references, no ?/ghost claims"
else
  fail "coverage matrix invalid: $cov_out"
fi

# No placeholder wording anywhere in the authored build instructions/screens/data/WPs.
placeholder_hits="$(grep -RInE 'TBD|TODO|as needed|similar to|to be determined' \
  design/16-uat-redesign/build/plan.md \
  design/16-uat-redesign/build/IMPLEMENT.md \
  design/16-uat-redesign/build/questions.md \
  design/16-uat-redesign/build/REVIEW.md \
  design/16-uat-redesign/build/coverage-matrix.md \
  design/16-uat-redesign/build/screens \
  design/16-uat-redesign/build/data \
  design/16-uat-redesign/build/work-packages 2>/dev/null | head -n 8 || true)"
if [ -z "$placeholder_hits" ]; then
  pass "authored plan/screens/data/work-packages contain no placeholder wording"
else
  fail "placeholder wording found in build instructions/screens/data/WPs"
  echo "$placeholder_hits" | sanitize
fi

# Terms doc short meanings 5-12 words.
terms_out="$(python3 - <<'PY'
from pathlib import Path
rows = []
for line in Path("design/16-uat-redesign/build/data/terms.md").read_text().splitlines():
    if not line.startswith("|"):
        continue
    cells = [c.strip() for c in line.strip().strip("|").split("|")]
    if len(cells) < 4 or cells[0] == "Term" or cells[0].startswith("---"):
        continue
    rows.append(cells)
bad = [(c[0], len(c[1].split())) for c in rows if not 5 <= len(c[1].split()) <= 12]
print("OK" if len(rows) >= 180 and not bad else f"rows={len(rows)} bad={bad[:6]}")
PY
)"
if [ "$terms_out" = "OK" ]; then
  pass "terms doc short meanings all 5-12 words"
else
  fail "terms doc invalid: $terms_out"
fi

if [ ! -f uat-studio/catalog/l5/index.ts ]; then
  fail "cannot run catalog content checks: uat-studio/catalog/l5/index.ts missing"
  finish
fi

out="$(cd "$REPO_ROOT" && bun "$GATES_DIR/gate-08-content-check.ts" "$REPO_ROOT/uat-studio" "$REPO_ROOT/design/16-uat-redesign/build/data/steps.md" 2>&1)"
rc=$?
echo "$out" | grep -E '^(FAIL:|CONTENT CHECK)' | head -n 60 || true
if [ "$rc" -eq 0 ] && echo "$out" | grep -q 'CONTENT CHECK PASSED'; then
  pass "catalog content conformance checks pass"
else
  fail "catalog content conformance failed (exit $rc)"
fi

finish
