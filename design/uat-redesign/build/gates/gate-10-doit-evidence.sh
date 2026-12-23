#!/usr/bin/env bash
# Gate 10 — Phase 5 entry gate: fresh reader evidence exists, is complete, and its captured
# VerificationResult rows cross-check against the UAT server's own persisted session and
# verification log rows (SQLite), with a named reader and facilitator attestation.
# This is not a Phase 4 completion gate; it must stay failing until real Phase 5 readers produce it.
# It is a procedural gate: a named human reader + facilitator attestation and SQLite row matching
# deter fabricated files, but cannot cryptographically prove human authorship against a root-level
# builder who forges both files and the database. The operator owns the outside attestation.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$SCRIPT_DIR/_lib.sh"

cd "$REPO_ROOT"

echo "== Gate 10: Phase 5 fresh-reader evidence =="

EVID_DIR="design/uat-redesign/phase5-evidence"
if [ ! -d "$EVID_DIR" ]; then
  fail "Phase 5 evidence directory missing: $EVID_DIR (created only by real fresh-reader sessions in Phase 5)"
  finish
fi

SQLITE_DB="${UAT_STUDIO_SQLITE:-${UAT_DB_PATH:-/var/lib/pg-uat/uat-studio.sqlite}}"
if [ ! -r "$SQLITE_DB" ]; then
  fail "UAT server SQLite database not readable at $SQLITE_DB (set UAT_STUDIO_SQLITE to the local UAT DB path; evidence must cross-check server-persisted session/verification rows)"
  finish
fi

mapfile -t files < <(find "$EVID_DIR" -maxdepth 1 -type f -name 'reader-*.md' | sort)
if [ "${#files[@]}" -ge 2 ]; then
  pass "at least two reader-*.md evidence files exist (${#files[@]})"
else
  fail "need at least two reader-*.md files, found ${#files[@]}"
fi

declare -A SEEN_SESSIONS=()
for f in "${files[@]}"; do
  base="$(basename "$f")"
  for label in "reader:" "session-id:" "attestation:" "captured-at:" "deleted-step:" "by-hand-case-a:" "datalab-case-a:" "teach-back:" "failures:" "verifier-results:"; do
    if grep -qE "^${label}[[:space:]]*[^[:space:]].*" "$f"; then
      pass "$base has $label"
    else
      fail "$base missing non-empty '$label'"
    fi
  done
  if grep -qE '^no-secrets:[[:space:]]*[^[:space:]]' "$f"; then
    pass "$base has non-empty 'no-secrets:'"
  else
    fail "$base missing non-empty 'no-secrets:'"
  fi
  if grep -qiE '^[^#]*\b(TBD|TODO|PENDING|placeholder)\b' "$f"; then
    fail "$base contains placeholder wording"
  else
    pass "$base has no placeholder wording"
  fi
  if grep -qE '^reader:[[:space:]]*(none|anonymous|bot|agent|builder)\b' "$f"; then
    fail "$base reader line is not a named human reader"
  else
    pass "$base names a reader"
  fi
  if grep -qE '^attestation:[[:space:]]*(none|anonymous|bot|agent|builder)\b' "$f"; then
    fail "$base attestation is not a named facilitator attestation"
  else
    pass "$base names a facilitator attestation"
  fi
  if grep -qE '^session-id:[[:space:]]*[A-Za-z0-9_-]{12,64}[[:space:]]*$' "$f"; then
    sid="$(sed -nE 's/^session-id:[[:space:]]*([^[:space:]]+)[[:space:]]*$/\1/p' "$f" | head -n1 | tr -d '\r')"
    if [ -n "${SEEN_SESSIONS[$sid]:-}" ]; then
      fail "$base reuses session-id from ${SEEN_SESSIONS[$sid]} (two readers need distinct sessions)"
    else
      SEEN_SESSIONS["$sid"]="$base"
      pass "$base has a syntactically valid unique session id"
    fi
  else
    fail "$base session-id is missing or malformed"
  fi
  if json_contains_forbidden_secret < "$f"; then
    fail "$base contains a secret-like value"
  else
    pass "$base contains no secret-like value"
  fi
  captured="$(sed -nE 's/^captured-at:[[:space:]]*(.+)$/\1/p' "$f" | head -n1 | tr -d '\r')"
  sid="$(sed -nE 's/^session-id:[[:space:]]*([^[:space:]]+)[[:space:]]*$/\1/p' "$f" | head -n1 | tr -d '\r')"
  jsonf="${EVID_DIR}/${base%.md}.verifications.json"
  if [ ! -f "$jsonf" ]; then
    fail "$base missing cross-check evidence file ${base%.md}.verifications.json"
    continue
  fi
  verdict="$(python3 - "$f" "$jsonf" "$captured" "$SQLITE_DB" "$sid" <<'PY'
import json, sys, re, datetime, sqlite3, pathlib
md_path, json_path, captured, sqlite_path, sid = sys.argv[1], sys.argv[2], sys.argv[3].strip(), sys.argv[4], sys.argv[5]
ids = set("""a13-backup-overview a13-delta-status a13-limits a13-restore-drill a13-vault-controls a13-vault-summary area-a01-jobs-outbox area-a02-routes area-a03-merchants area-a04-pay-summary area-a05-transactions area-a06-journal-entry area-a07-cashouts area-a08-approvals area-a09-aml-queue area-a10-aml-reports area-a11-operator-cases area-a12-fake-rails area-a14-platform-settings area-a15-users area-a16-communication area-a17-portals area-a18-guide case-a-bank-approve case-a-healthy-scenario case-a-initiate case-a-no-charge case-a-ready case-a-replay case-a-resolved case-a-timeout case-b-lookup case-b-merchant-row case-b-operator-denied case-b-reviewer-detail case-b-reviewer-list case-b-same-record datalab-case-a-ready datalab-case-b-ready datalab-credentials""".split())
try:
    cap = datetime.datetime.fromisoformat(captured.replace("Z", "+00:00"))
except Exception:
    print("captured-at is not ISO-8601")
    raise SystemExit(0)
try:
    arr = json.load(open(json_path))
except Exception as exc:
    print(f"invalid verifications JSON: {exc}")
    raise SystemExit(0)
if not isinstance(arr, list) or len(arr) < 5:
    print("verifications JSON needs at least 5 captured VerificationResult objects")
    raise SystemExit(0)
statuses = set()
parsed_rows = []
for i, d in enumerate(arr):
    if not isinstance(d, dict): print(f"row {i} not object"); break
    req = ["checkId","status","observed","expected","reason","fixHint","checkedAt","evidence"]
    if not all(k in d for k in req): print(f"row {i} missing keys"); break
    if d["checkId"] not in ids: print(f"row {i} unknown checkId {d['checkId']}"); break
    if d["status"] not in ("PASSED","FAILED","BLOCKED","NOT_VERIFIED"): print(f"row {i} bad status"); break
    for k in ("observed","expected","evidence"):
        if not isinstance(d[k], list) or not d[k]: print(f"row {i} empty {k}"); break
    if not all(isinstance(x, str) and x.strip() for x in d["observed"] + d["expected"]): print(f"row {i} bad observed/expected"); break
    try:
        ts = datetime.datetime.fromisoformat(str(d["checkedAt"]).replace("Z", "+00:00"))
    except Exception:
        print(f"row {i} bad checkedAt"); break
    if abs((ts - cap).total_seconds()) > 86400:
        print(f"row {i} checkedAt not within 24h of captured-at"); break
    if ts > cap + datetime.timedelta(minutes=5):
        print(f"row {i} checkedAt is after captured-at"); break
    if d["status"] == "PASSED" and (d.get("reason") is not None or d.get("fixHint") is not None):
        print(f"row {i} PASSED with reason"); break
    statuses.add(d["status"])
    parsed_rows.append((d["checkId"], d["status"], ts))
else:
    if "PASSED" not in statuses:
        print("verifications JSON has no PASSED result")
    else:
        raw = json.dumps(arr)
        if re.search(r'AML_RULE:|Bearer\s+\S+|pg_(live|test|sbx)_[A-Za-z0-9_-]{6,}|eyJ[A-Za-z0-9_-]+\.', raw):
            print("verifications JSON contains a secret/confidential value")
        else:
            # Cross-check the UAT server's own SQLite session + verification rows. The session id
            # must exist and at least 5 evidence rows must match a persisted row for that session
            # by checkId, status and checkedAt timestamp (within 2 s; WP-01 stores checkedAt).
            try:
                conn = sqlite3.connect(f"file:{sqlite_path}?mode=ro", uri=True)
                conn.row_factory = sqlite3.Row
                sess = conn.execute("SELECT id, created_at FROM uat_sessions WHERE id = ?", (sid,)).fetchone()
                if sess is None:
                    print(f"session-id {sid} was not found in UAT server SQLite uat_sessions")
                    raise SystemExit(0)
                rows = conn.execute(
                    "SELECT check_id, status, created_at FROM uat_verification_logs WHERE session_id = ? ORDER BY created_at",
                    (sid,),
                ).fetchall()
                conn.close()
            except Exception as exc:
                print(f"cannot read UAT SQLite {sqlite_path}: {exc}")
                raise SystemExit(0)
            used = set()
            matched = 0
            for cid, st, ts in parsed_rows:
                found = None
                for idx, r in enumerate(rows):
                    if idx in used or r["check_id"] != cid or r["status"] != st:
                        continue
                    try:
                        rts = datetime.datetime.fromisoformat(str(r["created_at"]).replace("Z", "+00:00"))
                    except Exception:
                        continue
                    if abs((rts - ts).total_seconds()) <= 2.0:
                        found = idx
                        break
                if found is not None:
                    used.add(found)
                    matched += 1
            if matched < 5:
                print(f"only {matched} verification rows matched UAT SQLite uat_verification_logs for session {sid} (need at least 5 identical checkId/status/checkedAt rows)")
            else:
                md = open(md_path).read()
                if not any(s in md for s in statuses):
                    print("reader verifier-results line does not mention any captured status")
                else:
                    print("OK")
PY
)"
  if [ "$verdict" = "OK" ]; then
    pass "$base cross-check verifications JSON valid, fresh, and matches UAT SQLite session/log rows"
  else
    fail "$base cross-check failed: $verdict"
  fi
done

finish
