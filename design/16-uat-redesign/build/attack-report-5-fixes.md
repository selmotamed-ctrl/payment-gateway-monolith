# Attack report 5 — remediation map

**Date:** 2026-12-23. **Scope:** every blocker and major in
`design/16-uat-redesign/build/attack-report-5.md` was verified against the repository source and
fixed under `design/16-uat-redesign/build/` only. No product/UAT code, schema, deploy file or commit
was changed; Phase 4 was not started. Summary: **2 blockers, 4 majors — 6/6 closed**, plus the
cross-file coherence sweep recorded in §3.

## 1. Blockers

| ID | Finding | Fix | Where fixed | Gate/check holding it |
| --- | --- | --- | --- | --- |
| R5-BLK-01 | gate-09 forbade required verify-card text inputs and safe controls (`By hand`, `Data Lab (quick)`, `Use last lookup`) on every non-Data-Lab route. | `gates/gate-09-browser-check.ts` now allows only labelled `input[type=text]` inside `[data-verify-card]` (never inside `<form>`), adds `By hand`, `Data Lab (quick)` and `Use last lookup` to `ALLOWED_BUTTONS`, requires `Use last lookup` inside `[data-verify-card]`, and removes the undocumented `data-allowed-control` escape; forms, selects, textareas, non-prediction radios/checkboxes, other input types, inline `onclick` and mutation controls still fail. `screens/00-shell-navigation.md` authors the shared verification-card hook/labels (`Link key`, `Attempt id`, `Reference`, `Case id`), `Use last lookup` disabled-until-lookup behavior, and the two-button prep switch; screens/02/03/04/05/06/07 match. WP-09/WP-10 specify `[data-verify-card]`, `data-check-id`, labels, disabled lookup button and `<button aria-pressed>` switches (only `/case-a`, `/case-b`; none on action pages/A13); WP-11 references the hook; plan §4/§8/§9, questions, REVIEW, coverage updated. gate-09 adds assertions for `/case-a` labelled input + `By hand` and `/case-b/1` two `Case id` inputs + disabled `Use last lookup`. | `gates/gate-09-browser-check.ts`, `screens/00-shell-navigation.md`, `screens/02-case-a-prep.md`, `screens/03-case-a-walk.md`, `screens/04-case-b-prep.md`, `screens/05-case-b-walk.md`, `screens/06-a13.md`, `screens/07-areas.md`, `work-packages/WP-09-home-case-a-slice.md`, `work-packages/WP-10-case-b-screens.md`, `work-packages/WP-11-states-help-reset-notes.md`, `work-packages/WP-16-tests-deploy-gates.md`, `plan.md`, `questions.md`, `REVIEW.md`, `tracker.md` | gate-09 DOM scan + new browser assertions; TS helper parses with `bun build` |
| R5-BLK-02 | `wallName` instruction contradicted `data/steps.md`/gate-09 area H1s (scope parenthetical), and Home H1 vs `SCREENS.title` was ambiguous. | `data/steps.md` is the single canonical title/H1 source: Home title = `Grow the Machine — The Part Wall`; for every `area-AXX`, `title` is `AXX — <wallName>` and `wallName` is the heading text with the trailing parenthetical scope descriptor removed. `data/areas.md` documents the rule; `screens/00` states H1 = exact `data/steps.md` title; `screens/01` Home H1 unchanged and matches; `screens/02/04/06/07`, WP-01 contract comments, WP-09 `areas.ts` instructions and WP-15 docs bullet agree. `gate-08` adds Home H1 vs `screens/01` + steps title comparison, and compares all 18 `AREAS.title`/`wallName` against `data/steps.md` `area-AXX` titles and all 18 `data/areas.md` headings. | `data/steps.md`, `data/areas.md`, `screens/00-shell-navigation.md`, `screens/07-areas.md`, `work-packages/WP-01-uat-server-core.md`, `work-packages/WP-09-home-case-a-slice.md`, `work-packages/WP-15-docs-tracker.md`, `gates/gate-08-content-check.ts`, `plan.md`, `questions.md`, `REVIEW.md`, `tracker.md` | gate-08 exact Home/area comparisons; gate-09 ROUTES H1s already use the canonical values; parser logic validated against all 42 rows/18 headings |

## 2. Majors

| ID | Finding | Fix | Where fixed | Gate/check holding it |
| --- | --- | --- | --- | --- |
| R5-MJ-01 | WP-01 omitted the required `UAT_DB_PATH` default for `createUatServer`/`main`. | WP-01 specifies `resolveDbPath(explicit)` = first trimmed non-empty of `explicit` → `process.env.UAT_DB_PATH` → `/var/lib/pg-uat/uat-studio.sqlite`; `createUatServer` calls it before constructing `UatStore`, `main()` calls `createUatServer()` with no hardcoded/memory/relative path, and `/api/health.dbPath` reports the resolved value. Unit tests in `l5-server.test.ts` cover explicit precedence, env fallback, default value and a live server health `dbPath` via temp env DB. `gate-01` adds static `resolveDbPath`/`UAT_DB_PATH`/path greps and a live `/api/health.dbPath` equality check (with `UAT_EXPECTED_DB_PATH`/`UAT_DB_PATH` override). Plan/IMPLEMENT/WP-15/WP-16 updated. | `work-packages/WP-01-uat-server-core.md`, `gates/gate-01-server-contract.sh`, `plan.md`, `IMPLEMENT.md`, `work-packages/WP-15-docs-tracker.md`, `work-packages/WP-16-tests-deploy-gates.md`, `questions.md`, `REVIEW.md`, `tracker.md` | gate-01 static + live health `dbPath`; WP-01 unit tests |
| R5-MJ-02 | `CHECKOUT_FRONT_BASE_URL` derivation rendered `http://checkout.pg.lan:8083` from the real local env, contradicting authored `http://127.0.0.1:8083`, and `commands_local.rs` had the same stale `:5103` bug. | WP-06 defines one exported `checkout_front_base_url(config, plan)` in `service_env.rs`: (1) trimmed explicit `checkout.public_base_url` (`CHECKOUT_PUBLIC_BASE_URL`, trailing `/` removed); (2) `checkout.public_host` only when `checkout.ssl == true` or environment is `Staging`/`Production`, with scheme/port and 443/80 omission; (3) planned `pg-checkout-back` service listener (local `http://127.0.0.1:8083`). `service_env.rs` renders it and `commands_local.rs` replaces its private helper/stale `LOCAL_CHECKOUT_FRONT_PORT = 5103` with the shared function. Tests: `local_deploy_env_renders_loopback_checkout_front_base_url` imports actual `deploy/deploy.local.env` (with minimal inline fallback only when the git-ignored file is absent) and asserts loopback/never `checkout.pg.lan`; local/public/explicit/staging-port cases; local edge env test. `gate-05` requires the shared source/test markers, rejects stale `LOCAL_CHECKOUT_FRONT_PORT`, and asserts the live 302 `Location` exactly equals `http://127.0.0.1:8083/pay/status?attempt_token=$REF&reference=$REF`. Plan/IMPLEMENT/questions/REVIEW/coverage C-17/C-19/WP-15/WP-16 updated. | `work-packages/WP-06-product-checkout-return-otp.md`, `gates/gate-05-product-fixes.sh`, `plan.md`, `IMPLEMENT.md`, `questions.md`, `coverage-matrix.md`, `work-packages/WP-15-docs-tracker.md`, `work-packages/WP-16-tests-deploy-gates.md`, `REVIEW.md`, `tracker.md` | gate-05 source checks, named Rust tests, live 302 `Location` and local-env derivation test |
| R5-MJ-03 | WP-03's required `v2_deploy_has_no_tracks_api_calls` test would contain literal `/api/runs` or `track_body` and self-match gate-03's whole-file grep. | WP-03 specifies the exact in-file test using `include_str!("service_uat.rs")` and dynamic needles via `concat!("/api/", "runs")`, `concat!("track", "_body")`, `format!("{track_helper}(")`/`format!("fn {track_helper}")`, explicitly forbidding banned lexemes in the test/comments; gate-03's strict whole-file grep remains unchanged (no weakening) and its comment documents the dynamic-token requirement. Verified the exact snippet is clean against gate-03's ERE (`SNIPPET_CLEAN`) while the current old `service_uat.rs` still fails (`CURRENT_FAILS_EXPECTED`). WP-03 verification command updated. | `work-packages/WP-03-deploy-credentials.md`, `gates/gate-03-datalab-live.sh`, `plan.md`, `questions.md`, `REVIEW.md`, `tracker.md` | gate-03 whole-file tracks grep; WP-03 `v2_deploy_has_no_tracks_api_calls` |
| R5-MJ-04 | Data Lab preflight failure copy contradicted between `screens/08`, WP-02 and gate-03/gate-09; API has no separate fix field. | Canonical full `detail` strings include the fix sentence in `detail` (no separate `fix` field or client mapping): missing credential `Missing server credential: <KEY> (systemd LoadCredential <lower_file>). Ask the operator to redeploy the UAT service with the credential.`; admin login `Admin login failed for <email> (HTTP <status> <code>). Check the credential value and that the Admin edge is reachable on <host:port>.`; merchant login analog; wrong-plane/Fake-Rails/API-contract/find-case-b account/case lines exact. Screens/08/09 author them; WP-02 specifies templates, deterministic multi-key join and `l5-datalab.test.ts` exact assertions; gate-03 isolated negative expects the full missing-credential detail; gate-09 mock/details/assertions use the full canonical strings (including admin login and merchant login shown on `/states`). | `screens/08-data-lab.md`, `screens/09-states.md`, `work-packages/WP-02-datalab-actions.md`, `gates/gate-03-datalab-live.sh`, `gates/gate-09-browser-check.ts`, `plan.md`, `questions.md`, `REVIEW.md`, `tracker.md` | gate-03 isolated-live exact detail; gate-09 mocked negative exact detail assertions; WP-02 unit tests |

## 3. Cross-file coherence sweep (material minors)

- **`CHECKOUT_FRONT_BASE_URL` duplicate implementation:** the old private
  `commands_local.rs::checkout_front_base_url` helper (unconditional `public_host`, `:5103`
  fallback) contradicted the same rule; WP-06 now replaces it with the shared
  `pg_deploy_plan::service_env::checkout_front_base_url`, removes `LOCAL_CHECKOUT_FRONT_PORT`,
  and gate-05 checks the shared call and stale-helper removal.
- **`/states` wording table:** old lines 26–27 matched neither the verifier blocked reason nor a
  canonical preflight detail; updated to the canonical Data Lab full-detail examples and added the
  merchant-login detail (24 wording rows; questions updated). gate-08 parses them verbatim.
- **Verify cards on area pages:** `screens/07` now explicitly allows the only authored
  `[data-verify-card]` input on areas (A04 optional `Link key`), so its controls list matches the
  gate-09 DOM policy; A13 has no inputs because all six `a13-*` checks take no params.
- **Switch wording:** screens/02/04/00/WP-09/10 clarify both switch buttons remain visible and
  only the branch content toggles; A13's note is explicitly static, not a switch.
- **Stale plan/questions/REVIEW/tracker wording:** replaced the old checkout derivation summary
  and old wording counts; attack-report-5 closure recorded in plan §9, REVIEW §2/4, tracker §3.
- **`gate-05` new check initially passed the old private helper name:** tightened to require
  `service_env::checkout_front_base_url` and fail on stale `LOCAL_CHECKOUT_FRONT_PORT`; gate-05
  now fails the old tree for the right reason (40 failed/1 passed instead of 38/3).
- **Coverage-matrix automated cells:** avoided `?` in automated-test cells when adding the 302/Location
  and base-derivation citations (gate-08 rejects unresolved `?` claims); coverage check passes.

## 4. Verification and gate rerun (2026-12-23, after fixes)

All edits are under `design/16-uat-redesign/build/`; no product or UAT code was modified; no commit
was made, and Phase 4 was not started.

- `bash -n design/16-uat-redesign/build/gates/*.sh` — pass; every embedded Python block compiles;
  both TS gate helpers parse with `bun build --target bun`.
- Gate-08 parser checks: all 42 `data/steps.md` rows and all 18 `data/areas.md` headings parse;
  headings strip exactly to the 18 wall names; 24 `/states` wording rows match the parser regex.
- WP-03 dynamic-token snippet checked against gate-03 ERE: `SNIPPET_CLEAN`; current old
  `service_uat.rs`: `CURRENT_FAILS_EXPECTED`.
- All 12 gates re-run; logs in `/tmp/opencode/attack5-gates/gate-*.log`:

| Gate | Result today (expected unmodified-tree failure) |
| --- | --- |
| gate-01 | exit 1 — 38 failed / 4 passed (old server files/live contract/static `resolveDbPath`/`UAT_DB_PATH`/default-path greps fail; old live health happens to expose the matching `dbPath`) |
| gate-02 | exit 1 — 16 failed / 0 passed (`redact.ts`/`session.ts`/`http.ts` missing; live old server 404/CORS) |
| gate-03 | exit 1 — 3 failed / 0 passed (old `l5-datalab.test.ts` missing; old `service_uat.rs` still has removed tracks code; live old UAT 404) |
| gate-04 | exit 1 — 1 failed / 0 passed (live bootstrap 404 on old UAT) |
| gate-05 | exit 1 — 40 failed / 1 passed (old product fixes/tests missing; shared local base markers/test missing; stale `LOCAL_CHECKOUT_FRONT_PORT` present; live `/ready` HTML; live `?format=json` success 302; live 302 Location is old `http://localhost:5103/...`; 404 JSON passes) |
| gate-06 | exit 1 — 70 failed / 11 passed (parity/old UAT paths, replacement files missing; 11 blueprints + MANIFEST + project-design build --check pass; check.ts pending WP-15) |
| gate-07 | exit 1 — 52 failed / 5 passed (new L5 files/tests/package version missing) |
| gate-08 | exit 1 — 1 failed / 11 passed (coverage/placeholder/terms pass; `catalog/l5/index.ts` missing so TS exact-copy/new Home/area checks do not run) |
| gate-09 | exit 1 — wrapper 2 failed / 0 passed; Chromium 20 failures on old UAT (old title/H1/chrome/prediction/Data Lab/checkout `format=json`; old UAT fails before the new `[data-verify-card]` checks, which parse with `bun build`) |
| gate-10 | exit 1 — 1 failed / 0 passed (Phase 5 evidence absent; correct) |
| gate-11 | exit 1 — 28 failed / 0 passed (verifier/ProductClient/credentials/routes files missing; static contract reports them) |
| gate-12 | exit 1 — 9 failed / 2 passed (replacement files missing; frozen MANIFEST passes) |

No failure today is caused by an unfixed contradiction; every exit matches the unmodified tree’s
expected missing-implementation state.
