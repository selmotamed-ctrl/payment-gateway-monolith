# Gate B — owner approval of the Phase 3 build plan

Date: 2026-12-23. Owner decision recorded after:
- Gate A selection of **L5 — Grow the Machine — The Part Wall** (concept plus selective teaching grafts).
- Phase 3 deliverables under `design/16-uat-redesign/build/`: `plan.md`, `IMPLEMENT.md`, `REVIEW.md`, `tracker.md`, `questions.md`, `coverage-matrix.md`, `screens/00`–`10`, `data/{terms,areas,recipes,steps,verifiers,expected-states}.md`, 17 work packages (`WP-01`..`WP-17`), 12 executable gates, and small polish to four attack-6 observations.
- Six fresh adversarial attack rounds (`attack-report-1`..`6` plus fix maps); round 6 returned **NO BLOCKERS OR MAJORS**.

## Approval

**The Phase 3 build plan is approved.** `design/16-uat-redesign/build/` is frozen for Phase 4: the builder must not edit `plan.md`, `screens/**`, `data/**`, `coverage-matrix.md` or `gates/**`; any necessary change stops the package and goes to `questions.md`/owner.

## Authorizations and limits for Phase 4

- **Commits:** the Phase 4 builder is authorized to make one focused local commit per work package, in WP order (WP-01..WP-17), recording each package's real gate output in `tracker.md`. No pushes, no production, no deploys outside `deploy/deploy.local.env` (local test server only).
- **Owner checkpoint:** after WP-09 the builder must stop and present the deployed Home/Case A/Data Lab/verifier/A13/all-area slice for owner review before WP-10.
- **Deployment:** only `deploy/deploy.local.env`; `--update` on the local test server using the plan's exact commands; never `--fresh`, `--force-fresh`, `--skip-*`, `--rotate-certs`, production or missing-prerequisite bypass. If an input is genuinely missing, stop with `[INPUT_REQUIRED]`.
- **Verification:** gates 01–09 and 11–12 must pass on the deployed local test server at Phase 4 completion; gate-10 is the Phase 5 entry gate and must remain red/absent until fresh Phase 5 reader evidence is produced.
- **Scope:** all 17 work packages including product fixes, Data Lab rebuild, verifier engine, L5 UI, Arabic chrome, R8 cleanup with Rust replacements, docs/project-design/TRACKER updates, and local test-server deployment.

The approved commit hash is recorded in `design/16-uat-redesign/round-3/reviews/gate-b-approved-commit.txt`.
