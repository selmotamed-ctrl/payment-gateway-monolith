# Tracker — System Atlas UAT redesign

This file is append-only. The planner records baseline state; the implementation agent appends one row per package/checkpoint with the commit hash, exact commands and real output; the reviewer appends review rows. Never overwrite previous rows.

## 1. Planner state (Gate A/B)

| Date | Item | State | Evidence / note |
| :--- | :--- | :--- | :--- |
| 2026-12-22 | Concept selection (Gate A) | **PENDING USER** | Recommended Concept A — System Atlas; alternatives B Field Manual and C Follow the Money. See `concepts/README.md` and three clickable prototypes. Step 3 design written for A; do not implement until Gate A and Gate B approvals. |
| 2026-12-22 | Plan approval + approval commit (Gate B) | **PENDING USER** | No commit made; `reviews/approval.json` does not exist yet. After explicit approval, commit the frozen planner tree and write the commit hash + frozen-file SHA-256 manifest to `reviews/approval.json`. |
| 2026-12-22 | Round-1 adversarial review | `reviews/adversarial-01.md` | Fresh explore subagent attacked plan/screens/WPs/gates; 50 findings grouped and resolved in the frozen planner files: action-registry added, handoff CN/auth exceptions aligned, station UI labels/paths corrected to real portals/Rust, worker count 29, health fields fixed, `since` boundary added, per-core log routing fixed, fixtures/proofs made implementable, gates strengthened, coverage station index regenerated, CAP-046 stored reason, handoff/reset probes added. Residual risks listed in the report. |
| 2026-12-22 | Round-2 adversarial review | `reviews/adversarial-02.md` | Fresh explore subagent found 12 remaining issues (rewrap/av-scan real counts, S-13 name/code columns, WP-03 451→456, Automatic switch, Mark as read/Certificates labels, Logout label, operator-case filter/default inputs, S-22 labels, gateway version states, gate-04 passed-station/prepare/global checks, gate-07 DB-test env + project-design filter, Test Bench DOM hook/stations path). All 12 resolved; gate-03/04/05/07 further hardened; residual risks recorded. |
| 2026-12-22 | Baseline gates against today's code (after round-2 fixes) | `design/16-uat-redesign/1214/reviews/baseline-gates.txt` | Run with `bash design/16-uat-redesign/1214/gates/run-all.sh` (exit 1). All 7 gates FAIL for expected reasons: G1 missing new Atlas/station files; G2 old parity files/tokens/old UAT/route origins; G3 `/api/test-bench/actions` 404 with **no mutations attempted**; G4 all 25 station roots absent, coverage/Test Bench 0 rows, missing settings/handoff/reset and AR RTL; G5 no cold-reader manifest; G6 old manual verdict/Data Lab subprocess code; G7 rewritten Rust tests missing and parity files present. |

## 2. Implementation package log

| WP | Status | Commit | Exact commands run | Real result (summary + evidence path) | Checkpoint / reviewer initials |
| :--- | :--- | :--- | :--- | :--- | :--- |
| WP-01 Lab bridge | NOT STARTED | — | — | — | — |
| WP-02 Test Bench UI | NOT STARTED | — | — | — | RC-1 PENDING |
| WP-03 Handoff | NOT STARTED | — | — | — | — |
| WP-04 Atlas shell + S-09 | NOT STARTED | — | — | — | RC-2 PENDING |
| WP-05 Parity removal | NOT STARTED | — | — | — | RC-3 PENDING |
| WP-06 Foundations stations | NOT STARTED | — | — | — | — |
| WP-07 Payments stations | NOT STARTED | — | — | — | RC-4 PENDING |
| WP-08 Money/Rules stations | NOT STARTED | — | — | — | — |
| WP-09 Sandbox/Evolution stations | NOT STARTED | — | — | — | — |
| WP-10 Operations stations | NOT STARTED | — | — | — | — |
| WP-11 Learn/Sign-off + final run | NOT STARTED | — | — | — | Final gate PENDING |

## 3. Review log

| Date | Reviewer | Scope | Verdict | Report path |
| :--- | :--- | :--- | :--- | :--- |
| — | — | Awaiting implementation | — | — |
