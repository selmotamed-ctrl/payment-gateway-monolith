# System Atlas UAT Redesign — planner handoff summary

**Namespace:** `design/16-uat-redesign/1214/` (planner model DeepSeek V4.1 Flash 1214)
**Date:** 2026-12-22
**Status:** Step 1–4 complete, Step 5 handoff files complete, Step 6 adversarial review rounds 1 and 2 completed and resolved (`reviews/adversarial-01.md`, `reviews/adversarial-02.md`); **Gate A (concept choice) and Gate B (plan approval + approval commit) are PENDING USER**. No implementation code written; no commit made.

## What is here

| File/dir | Purpose |
| :--- | :--- |
| `../planner-prompt.md` | Original task prompt, at `design/16-uat-redesign/planner-prompt.md` (shared root, not inside the 1214 namespace). |
| `audit.md` | Parallel audit: verified test-server facts, system map, old UAT/newcomer findings, Data Lab 27-action root-cause/fix matrix, parity inventory, unverified items. |
| `concepts/` | Three genuinely different clickable prototypes (`prototype-{a,b,c}/index.html`), cold-reader results (round 1 fixes, round 2 fresh-reader PASS), comparison vs R2–R6, recommendation **A — System Atlas**, and R1 reuse disclosure. |
| `coverage-matrix.md` | Exactly 47 capability rows `CAP-001..CAP-047` with code location, station, proof/test, work package, baseline status; no blank cells; CAP-046 is `blocked-external` with reason. |
| `plan.md` | Master design for System Atlas: entry/navigation/progress/reset, handoff, server proof engine (`?since=<station started_at>`), proof catalogue, failure paths, exact Test Bench/Data Lab fixes, parity removal scope, fixture/data policy, glossary, WP order, decisions. |
| `action-registry.md` | Canonical 52-action Test Bench registry (27 legacy + 25 fixtures): exact labels, descriptions, scope, plane, risk, confirm phrases, paramsSchema, defaultParams, timeoutMs and stationId for core/Atlas/gates. |
| `screens/` | Shared screen contract (exact EN/AR chrome keys, station block/state rules, DOM hooks, 25 fixtures + exact sample files, station index) and all 6 route files with verbatim copy/folds/proofs for S-01..S-25. |
| `work-packages/WP-01..WP-11-*.md` | Ordered implementation packages with goal, requirement/coverage IDs, dependencies, read-first files, exact files/contracts, do-not-touch list, gates, evidence and stop-and-ask conditions. |
| `gates/` | 7 executable acceptance gates + runner (`run-all.sh`) written by planner; coding agent may not edit them. |
| `IMPLEMENT.md` | Coding-agent protocol: one WP at a time, one commit per package, real gate output into `tracker.md`, never edit plan/gates, never weaken tests, stop at RC-1..RC-4, cold-reader protocol. |
| `REVIEW.md` | Fresh-reviewer protocol: verify approval manifest/diff, rerun all gates, audit each commit/file list, walk live UAT, cold-read every step, check all 47 matrix rows, search mocks/hardcoded/skips/parity, verdict per R1–R9. |
| `tracker.md` | Append-only package/checkpoint/review log (currently planner baseline plus PENDING rows). |
| `questions.md` | Gate decisions (Q-001..Q-003), unresolved/unverified items (U-001..U-010), implementation stop-and-ask log. |
| `reviews/baseline-gates.txt` | Real output of `bash design/16-uat-redesign/1214/gates/run-all.sh` against today's code after round-2 fixes: all 7 gates fail for the expected reasons; Gate 3 performs no mutations. |
| `reviews/adversarial-01.md` | Fresh adversarial subagent findings (50) and their resolutions in the revised plan/screens/WPs/gates, plus residual risks. |\n| `reviews/adversarial-02.md` | Second fresh adversarial subagent findings (12) and resolutions (real rewrap/av-scan counts, S-13 attribute identities, UI labels/switch names, gate-04/07 hardening) and residual risks. |
| `reviews/README.md` | Evidence layout for RC/WP/cold-reader/final. |

## Recommended design in one paragraph

**System Atlas** replaces the 18-act story/card wall with a map-first guide of 6 routes and 25 standalone stations. Each station opens by direct URL, prepares its own fixture, shows six plain blocks (What this is · Why it matters · Do this · What should happen · How you know it passed · If it did not pass), one primary action, one closed **For engineers** fold (endpoint, request/response, state change, code path, logs), and a server-evaluated result box; there is no manual pass/fail. The test server proves results from real state through a test-server-only mTLS lab bridge (`/internal/uat/*`), 25 scoped fixtures, and a Test Bench that replaces the broken Data Lab with all 52 actions (27 legacy + 25 fixtures) server-side from `action-registry.md` (no cargo/repo/pasted tokens). All TS→Rust parity UI/scripts/docs/tests are removed, with behaviour re-covered by Rust-owned tests; only genuine domain parity terms remain.

## Baseline gate evidence (today's code)

`bash design/16-uat-redesign/1214/gates/run-all.sh` → exit 1; 7/7 gates FAIL as expected:
- G1: new Atlas files missing.
- G2: 13 legacy parity files/dirs present, old UAT parity code/tokens and old act/Data Lab files present.
- G3: `GET /api/test-bench/actions` returns 404; no mutations attempted.
- G4: real Chromium at `http://127.0.0.1:5299/s/S-01-TRUST` finds no new station root (all 25), coverage 0 rows, Test Bench 0 rows.
- G5: no `reviews/cold-reader/manifest.json`.
- G6: old manual verdict/check code and old Data Lab subprocess/cargo/secret-paste code present.
- G7: rewritten Rust-owned test files missing and old parity files present.

Full output: `reviews/baseline-gates.txt`.

## Unresolved / unverified items (reported before decisions)

1. **Gate A concept choice pending** — A System Atlas recommended; B Field Manual and C Follow the Money available.
2. **Gate B approval/commit pending** — no plan commit exists yet; `reviews/approval.json` will record it.
3. **Arabic body-copy scope** — chrome/buttons/errors/system messages are bilingual EN/AR; station body copy is English-only. Confirm or authorize more Arabic copy (Q-003).
4. **Test-server prerequisites** — local test server is `deploy/deploy.local.env`; needs operator confirmation and WP-01 fixes: Fake Rails `/ready` + `/providers` nginx proxy, `summarize_wal=on` on managed PostgreSQL + fresh backup/drill, clean core leader/29-enabled-worker health (30 names only if retention enabled), local mail sink kept active, and acceptance of discarding old obsolete UAT runs. See `questions.md` U-001..U-007.
5. **External certification** — CAP-046 official-provider/attested testing-server certification is `BLOCKED_EXTERNAL` (no external credentials/hosts); it is never counted as passed. Confirm acceptance (U-008).
6. **Product behaviour limits taught honestly** — XLSX statement parsing is unavailable (upload job fails with `XLSX_PARSER_UNAVAILABLE`); manual object-storage `rewrap`/`av-scan` are implemented maintenance jobs returning real counts with audit rows; 7 regulatory baselines stay `PROVISIONAL` and filing is refused; `SERVER_PDF` returns 501 (strict field `renderMode`); gateway `/run-suite` is the built-in offline mock suite (not Fake Rails), while credential verify/route probe call real Sandbox Fake Rails; velocity rules have no per-merchant scope value and the Code/Name form labels are not stored (S-13 uses a fresh disposable merchant; proof identifies created rows by deterministic attributes; fixture cleanup deactivates matching rule); no direct producer for `payment.authorized`/`payment.captured`; Sandbox dispute UI exposes only WON (hence `fx-dispute-resolve-lost`); Live AML fixture needed because Admin AML has no Sandbox mirror. Confirm taught as failure paths/limitations (U-009).
7. **R1 reuse list** — legacy action IDs, factual provider/test identifiers, Rust endpoints and test-server stack; no old story/copy/cards retained. Approve at Gate A (U-010).
8. **Project-design mapping** — `scripts/project-design/check.ts` reports `design/16-uat-redesign/planner-prompt.md`, new `1214/**` docs, plus pre-existing unmapped `design/16-uat-redesign/helium/**` docs. Planner kept all output under `1214/` (the input prompt lives at `design/16-uat-redesign/planner-prompt.md`); WP-05/WP-11 map the prompt and `1214/**` docs at implementation and gate-07 filters only helium-unmapped lines (U-011).

## Decisions needed

- **Gate A:** choose **A**, **B** or **C** (recommend **A**) and approve the reuse disclosure.
- **Gate B:** approve the plan and authorize committing the frozen planner tree; then record the commit hash + frozen-file SHA-256 manifest in `reviews/approval.json` for the independent reviewer.
- Confirm Q-003 Arabic scope and U-008/U-009 handling (and have the operator confirm/apply the U-002/U-003/U-005 test-server prerequisites).
