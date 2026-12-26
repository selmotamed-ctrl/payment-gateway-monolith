# IMPLEMENT.md — coding agent instructions (System Atlas UAT redesign)

You are the implementation agent. The approved plan and all planner-authored text live under `design/16-uat-redesign/1214/`. Read `plan.md`, `screens/README.md`, the route screen files, `coverage-matrix.md`, `work-packages/WP-01..WP-11`, and `gates/README.md` before changing code.

## Hard rules

1. **Work one work package at a time, in order:** WP-01 → WP-02 → WP-03 → WP-04 → WP-05 → WP-06 → WP-07 → WP-08 → WP-09 → WP-10 → WP-11. Do not merge packages. Do not start a package until the previous package's gate is PASS and its evidence is recorded.
2. **One commit per package.** Commit only that package's code, tests and documentation updates (including the `project-design/` updates it requires). Record the full commit hash and the gate output in `design/16-uat-redesign/1214/tracker.md` in that commit (add the tracker entry in the same package commit; if a hash cannot be known before commit, amend the package commit immediately to record it — never leave an unrecorded package commit). Do not commit unrelated user changes. Never commit secrets, `.env` values, certificates or evidence containing credentials.
3. **Never edit the plan or gates.** `design/16-uat-redesign/planner-prompt.md`, `audit.md`, `concepts/**`, `coverage-matrix.md`, `plan.md`, `screens/**`, `work-packages/**`, `gates/**` are frozen after Gate B approval. The implementation may edit `tracker.md` (append only), `questions.md` (append questions and answers), and add files under `reviews/**` (evidence only). If a plan detail is wrong, unclear, contradicts Rust code/live behavior, or needs a product change, write the exact blocker in `design/16-uat-redesign/1214/questions.md` and stop that package. Do not guess and do not silently reinterpret the copy.
4. **Never weaken a test or gate.** Do not delete/disable assertions, add `.skip`/`.only`, mock a proof result, hardcode `passed`, relax a secret scan, or change a gate script. If a gate fails, fix the product/UAT code and rerun it. If a gate cannot run in the environment, it is a failure: state the environment limitation in `tracker.md` and stop for review.
5. **Planner owns all user-facing copy.** Copy station text, chrome labels, error messages and button labels verbatim from `screens/**` and `plan.md`; interpolate only the documented tokens. Do not invent labels. A missing label is a `questions.md` blocker.
6. **Test server only.** Use the local test server from `deploy/deploy.local.env` and its deployed URLs. Never production, real cards, real money, real customer data, or a second environment. Never paste or print secret values in UI, logs, tests, docs, screenshots, tracker or chat. Read secret names only; access secret values through the deploy-provisioned credential paths.
7. **WIP commits / checkpoint stops.** Stop after WP-02 (RC-1), WP-04 (RC-2), WP-05 (RC-3) and WP-07 (RC-4) for planner/reviewer inspection. Do not start the next package until the checkpoint review PASS is appended to `tracker.md` under `RC-1`/`RC-2`/`RC-3`/`RC-4`.

## Per-package workflow

1. Read the WP, the relevant `screens/` station specs, `plan.md` sections it names, and the Rust code/tests it lists. Remember `backend-rs/` is the only source of truth; old UAT and `design/**` historical docs are not authority.
2. Implement all code, tests, UI, deploy and `project-design/parts/**` changes named in the WP. Update `project-design/parts/**` and append a dated row in `project-design/TRACKER.md` when behavior/API/schema/env/deploy/UI/tests change; run `bun scripts/project-design/build.ts` (never hand-edit generated files).
3. Run the gate commands listed in the WP **once after all edits are complete**. Save raw real command output, test counts, proof JSON, browser screenshots, network statuses and gate output under `reviews/<WP>/` (and `reviews/cold-reader/` for station cold reads; `reviews/RC-N/` for checkpoints).
4. Paste the actual commands and concise real results into `tracker.md` under the package row. A failed command or skipped suite must be recorded as FAIL, not summarized as pass.
5. Commit that package's files (and `tracker.md` update) with message `uat-atlas WP-NN: <summary>`.
6. For every station implemented in the package, run the cold-reader protocol before claiming the package gate:
   - Spawn a **fresh** reader who sees only the rendered station screen or a full-page screenshot/printed text of that one station — no repo, no plan, no history, no prior station. Keep the reader's raw response/session extract as `reviews/cold-reader/<stationId>-reader-session.txt` (the attestation file).
   - Record its written answers to: *What this step is for*, *What it will do*, *What should happen*, *How you will know you passed*. A wrong answer or guess is FAIL: fix the screen and retest with a new fresh reader.
   - The author/implementer never grades a station. Store each answer at `design/16-uat-redesign/1214/reviews/cold-reader/<stationId>-answers.md`, screenshots at `design/16-uat-redesign/1214/reviews/cold-reader/<stationId>-desktop.png` and `<stationId>-mobile.png`, and append one record per station to `design/16-uat-redesign/1214/reviews/cold-reader/manifest.json`:
     manifest top level: `{"authorId":"deepseek-v4.1-flash-1214","implementerId":"<your implementer id>","stations":[...]}`; per station: `{"stationId":"S-01-TRUST","readerId":"<fresh unique id>","authorId":"deepseek-v4.1-flash-1214","implementerId":"<your implementer id>","verdict":"PASS","answers":"design/16-uat-redesign/1214/reviews/cold-reader/S-01-TRUST-answers.md","readerAttestation":"design/16-uat-redesign/1214/reviews/cold-reader/S-01-TRUST-reader-session.txt","screenshots":["design/16-uat-redesign/1214/reviews/cold-reader/S-01-TRUST-desktop.png","design/16-uat-redesign/1214/reviews/cold-reader/S-01-TRUST-mobile.png"],"reviewedAt":"<ISO timestamp>"}`. The attestation file is the raw reader session/output (at least 200 bytes) containing the reader id and station id; never fabricate one.
   - `readerId` must be unique per station and differ from both `authorId` and `implementerId`. `gate-05` validates the full set at the end; partial records are allowed while working and must be real.
7. Run the package's listed gates plus `bash design/16-uat-redesign/1214/gates/gate-06-anti-cheat.sh` when the WP lists it. Never claim a gate PASS from a partial subshell.

## Gate map (run from repo root; final command)

- Gate 1: `bash design/16-uat-redesign/1214/gates/gate-01-build.sh` — required new files, `uat-studio` typecheck/test/build, `@pg/ui` audit/icons/typecheck/test.
- Gate 2: `bash design/16-uat-redesign/1214/gates/gate-02-static-no-parity.sh` — parity artifacts and active TS-parity tokens gone; old UAT story/Data Lab/parity files gone.
- Gate 3: `bash design/16-uat-redesign/1214/gates/gate-03-live-datalab.sh` — live Test Bench server contract: all 52 action descriptors match `action-registry.md` (labels/description/plane/risk/defaultParams/stationId), every secret-param key refused before mutation on preview/run, previews return real non-mutating plans, all 27 legacy actions and all 25 fixture actions are live-run (async polled; `fx-dispute-resolve-lost` allowed real `DISPUTE_NOT_FOUND` with no dispute), `cli-verify-route-inventory` returns the real 679 route count, logs are complete and secret-free. It uses only `/api/test-bench/*` and does not depend on WP-04.
- Gate 4: `bash design/16-uat-redesign/1214/gates/gate-04-live-stations.sh` (filters: `--route route-N-...` or `--station S-xx-...`) — real Chromium direct-URL walkthrough; **walk the station(s) first** because every checked station must be proof state `passed` with non-empty evidence; full station copy/sections/fold fields, `data-proof-id` equals first proof, Prepare present and enabled on fixture stations, no manual controls/checkbox, reload, 360 px on every station, coverage 47 rows with non-blank statuses, Test Bench 52 labeled rows matching `action-registry.md` with one Preview/Run each, settings 5 handoff buttons + Test connections + reset-progress, S-09 prepare fails closed and proof cannot pass before payment, manual verdict API `410`, `?lang=ar` RTL chrome; global shell checks run even with route/station filters, and the unfiltered full run ends with reset-progress clearing covered proofs.
- Gate 5: `bash design/16-uat-redesign/1214/gates/gate-05-cold-reader.sh` — 25 fresh distinct reader records, manifest `{authorId:"deepseek-v4.1-flash-1214",implementerId,stations:[...]}`, author/implementer separation, per-station `readerAttestation` file (≥200 bytes, binds readerId + stationId), four substantive answers (≥500 chars total, ≥30 chars each), two real PNG screenshots, ISO `reviewedAt`, no parity/uncertainty.
- Gate 6: `bash design/16-uat-redesign/1214/gates/gate-06-anti-cheat.sh` — no manual verdict paths/controls, no hardcoded pass, no subprocess/cargo in UAT server, no secret inputs, no skipped tests, no old UAT files, all 25 station ids compiled.
- Gate 7: `bash design/16-uat-redesign/1214/gates/gate-07-rust-coverage.sh` — rewritten Rust-owned tests exist with substantive assertions and old parity files absent; `routes-policy.json` has 679 routes (7 `/internal/uat/` routes, Rust-owned origins); minimal `routes.json` 679 rows and `edge-routes.json` counts admin 456 / merchant 127 / checkout 18; `DATABASE_URL` is required and `REQUIRE_DB_TESTS=1`/`SCHEMA_GATE_DB_TESTS=1`/`EXECUTION_PLANE=LIVE` are exported for live DB tests; fmt, clippy, tests, migration/route/schema/golden gates, companion, project-design build/check (pre-existing unmapped `design/16-uat-redesign/helium/**` is the only allowed exemption), `git diff --check`. Update `project-design/appendices/design-source-map.md`/`design/README.md` for `design/16-uat-redesign/planner-prompt.md` and the `1214/**` files in WP-05/11; never edit helium.
- All gates: `bash design/16-uat-redesign/1214/gates/run-all.sh`.

## Package order and checkpoints

| Package | Scope | Checkpoint |
| :--- | :--- | :--- |
| WP-01 | Lab bridge, 27 legacy actions + 25 fixtures, proofs, handoff core/Fake Rails, roles, deploy credentials/run config, `/ready`, preconditions | — |
| WP-02 | Test Bench UI + server contract for all 52 actions, RC-1 evidence | **RC-1** |
| WP-03 | Admin/Merchant/Fake Rails handoff exchange and portal `/uat-handoff`, five Run-settings buttons | — |
| WP-04 | Atlas shell/routing/proof UI/coverage/export/settings, S-09 anchor | **RC-2** |
| WP-05 | Parity removal and Rust-owned re-coverage | **RC-3** |
| WP-06 | Stations S-01..S-06 | — |
| WP-07 | Stations S-07, S-08, S-10, S-11 | **RC-4** |
| WP-08 | Stations S-12..S-17 | — |
| WP-09 | Stations S-18..S-20 | — |
| WP-10 | Stations S-21..S-23 | — |
| WP-11 | Stations S-24, S-25, final coverage/export/docs/full live evidence | Final gate |

## Definition of done for the implementation

- All 7 gates PASS on the test server with saved raw evidence; all 25 stations PASS in one fresh `run-test-server` run; coverage has 47 rows with 46 `covered` + CAP-046 `blocked-external` reason, zero blanks; Markdown and JSON exports carry schema version 2 with real proof evidence and pass secret/parity scans; all 25 cold-reader records pass; every parity artifact/test is removed or rewritten as Rust-owned; `project-design` and `TRACKER.md` are updated; `git diff --check` is clean.
- `tracker.md` has one row per package with commit hash, exact commands and real results, checkpoint review rows, and any blocked/stopped items.
- `questions.md` contains every stop-and-ask blocker in the exact format: package, file/screen, what was observed, expected plan reference, and question for the planner/user.

## Stop and ask (write in `questions.md`, do not guess)

- Any missing/ambiguous plan detail, copy label, route path, error message, proof assertion or fixture field.
- Any required product change outside the UAT/lab/deploy files named in the WP (schema migration, money rule, auth behavior, portal feature not in the WP).
- Any test-server prerequisite that is missing or fails (Fake Rails `/ready` proxy, backup daemon/summarize_wal, mail sink, core worker health, external-managed PostgreSQL permissions).
- Any secret exposure risk or a fixture that cannot be scoped safely to fixture records.
- Any live failure that contradicts the station expected result: record the actual observed values and stop; never edit expected amounts or copy to match.
