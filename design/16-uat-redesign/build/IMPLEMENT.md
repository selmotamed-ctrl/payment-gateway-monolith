# IMPLEMENT — Phase 4 execution protocol

**Who reads this:** the Phase 4 builder agent. **What it does:** executes the 17 work packages in
`work-packages/` in order, produces the code they specify, runs their gates, records real results
in `tracker.md`, and stops at the owner checkpoint after WP-09 and at any blocker. **What it must
never do:** change `plan.md`, `screens/**`, `data/**`, `coverage-matrix.md` or `gates/**`; write
user-facing copy of its own; edit `project-design/TRACKER.md` history; use production or any host
other than the local test server; bypass a missing credential/preflight/sudo; start Phase 5.

## 0. Preconditions before WP-01

1. The owner has approved Gate B of this Phase 3 build plan (approval recorded in the Phase 4
   session, not edited into this folder by the builder).
2. Read `plan.md`, `tracker.md`, `questions.md`, `coverage-matrix.md`, `data/**`, and the screens
   named by the package you are about to run. Treat `screens/**` and `data/**` as the exact text
   and fact source; the builder transcribes them verbatim into `uat-studio/catalog/l5/**`.
3. Confirm `deploy/deploy.local.env` exists (0600) and is the only deploy env you will pass to
   `./deploy/deploy.sh`. It already has `DEV_PASSWORD`; that resolves the four UAT fixture
   passwords in non-production unless explicit `UAT_*_PASSWORD` overrides are present. Never read
   its values into a file, terminal output, command line, commit or tracker entry. Never invoke
   `--fresh`, `--force-fresh`, `--rotate-certs`, `--skip-*`, `AUTO_GENERATE_MISSING_SECRETS`, or
   any production environment. If neither `DEV_PASSWORD` nor explicit overrides exist, print
   `[INPUT_REQUIRED]` and stop. `CHECKOUT_PUBLIC_BASE_URL` is optional; when absent the shared
   `checkout_front_base_url` rule uses `checkout.public_host` only when TLS is enabled or the
   environment is staging/production, otherwise the planned checkout service listener (local
   `http://127.0.0.1:8083` — never `checkout.pg.lan`/`:5103`); explicit override always wins; do
   not edit `deploy/deploy.local.env`.
4. Confirm tools: `bun`, `cargo`, `rustc`, `curl`, `python3`, `git`, `/usr/lib/postgresql/18/bin/{initdb,pg_ctl,createdb,psql}`
   or `initdb`/`pg_ctl` on PATH, `redis-server`/`redis-cli`. Browser checks use
   `/home/salem/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome` unless
   `PLAYWRIGHT_CHROMIUM_EXECUTABLE` points to another installed Chromium.
5. The gates were written and run on 2026-12-23 against the unmodified tree (revised for attack
   reports 1, 2, 3, 4 and 5); their real failure output is pasted in `tracker.md` under “Initial gate run”.
   A gate that fails after a package is implemented is a defect in that package, not in the gate.
   A gate that cannot run has failed. Gate-12's builder-authored outbox test/marker is procedural
   evidence, explicitly limited in C-62 and WP-16 (like gate-10, not independent SQL proof).

## 0.1 Test database and Redis bootstrap (shared by WP-05/WP-14/WP-16 and gates 05/12)

Run once per session:
```bash
bash design/16-uat-redesign/build/gates/test-env.sh setup
source /tmp/opencode/uat-test-env/env.sh
```
`test-env.sh` creates `/tmp/opencode/uat-test-env/pg` with `initdb -U postgres -A trust` (loopback
trust auth, no password on argv), picks free loopback ports, creates `uat_test`,
`uat_audit_test`, `uat_log_test`, starts a private `redis-server`, applies `migrate deploy`,
`migrate audit deploy`, `migrate log deploy`, and writes `/tmp/opencode/uat-test-env/env.sh`
exporting `DATABASE_URL`, `PG_TEST_DATABASE_URL`, `AUDIT_DATABASE_URL`, `LOG_DATABASE_URL`,
`STORAGE_TEST_REDIS_URL`, `REQUIRE_DB_TESTS=1`, `SCHEMA_GATE_DB_TESTS=1`, `EXECUTION_PLANE=LIVE`.
It never prints secrets. If PostgreSQL 18 binaries or Redis are unavailable, it exits with
`[INPUT_REQUIRED] test PostgreSQL 18 / Redis unavailable`; stop and record that in `questions.md`.
Never hardcode a cluster URL/port or set `REQUIRE_DB_TESTS` off. Teardown:
`bash design/16-uat-redesign/build/gates/test-env.sh teardown`.

## 1. Package loop (repeat for every WP in the table)

For WP-NN:

1. Open `work-packages/WP-NN-*.md`. Verify **Depends on** packages are marked `done` in
   `tracker.md`; if not, stop and record the dependency in `questions.md`. (WP-04 build depends on
   WP-01..03 only; WP-05..08 are needed only for its later live gate-04 checks.)
2. Read the files listed under **Read first** and open the current code you will change. Follow
   the exact file paths, types, names, endpoints, bodies, request orders and test names in the
   package.
3. Implement every **Create / Change / Delete** item. Do not touch anything in **Must NOT touch**.
   Do not add dependencies, flags, routes, labels or copy not named in the package.
4. Run the package’s gate commands from the repo root. Capture the actual stdout/stderr and exit
   code. Do not retype a pass; paste real output. For Rust filtered tests, require `1 passed` (or
   more) and no failed/ignored; `0 passed` is a failure. For `bun test`, require positive pass
   count and zero failures.
5. If any gate fails: fix the implementation (or the missing prerequisite if it is a permitted
   environment action), rerun the gate, and paste the real new output. If the failure is caused by
   a contradiction in `screens/**`, `data/**`, `plan.md` or a gate, or by a product endpoint shape
   not matching `data/verifiers.md`, STOP: append an exact entry to `questions.md` with file, line,
   command, observed text and proposed minimal question; do not edit the plan or weaken a check.
6. Update the WP row in `tracker.md` (status `done`, date, commit/diff, files changed, gate command
   and result, evidence paths) and append the verification entry with real command output. Run
   `git diff --check`. In Phase 4, make one focused local commit for the package only if the owner
   authorized commits for Phase 4; otherwise leave the tree for owner review and record the diff
   summary. Never commit secrets, `deploy/deploy.local.env`, or gate/SQLite runtime data.
7. Move to the next WP. Never batch two packages and never pre-implement a later package.

## 2. Order and stop points (truthful per-package gate expectation)

| Step | Package | Gate / evidence before proceeding |
|---|---|---|
| 1 | WP-01 UAT server core | `cd uat-studio && bun test test/l5-server.test.ts && bun run typecheck`; gate-01/gate-02 source/static checks pass but their live checks stay expected-red until WP-03 deploys the service; `tracker.md` updated |
| 2 | WP-02 Data Lab server actions | `cd uat-studio && bun test test/l5-datalab.test.ts && bun run typecheck`; live gate-03 waits for WP-04 deploy |
| 3 | WP-03 Deploy credentials + `seed-uat` | crate tests + local `--update` deploy (stages 13a–13e; `seed-uat` env only on stdin; credential files root-owned 0400; stage 13e UAT Studio + mail sink with no `/api/runs`/tracks and non-empty tracks rejected; three strict `seed_uat_db` tests with exact fixtures); live gate-01 and gate-02 pass; UAT health/schema and preflight live; gate-03 does NOT pass yet (verifier routes arrive in WP-04); `[INPUT_REQUIRED]` stops only if neither `DEV_PASSWORD` nor explicit UAT passwords exist |
| 4 | WP-04 Verifier engine | gate-11 passes; rebuild UAT + `--only=uat-studio` deploy; live gate-03 passes; gate-04 runs after WP-05..WP-08 + WP-17 deployed; gate-04 is expected to fail honestly until then |
| 5 | WP-05 AML detail/search | `test-env.sh setup` + source env; named AML DB tests and source checks pass; deploy core; full gate-05 stays red until WP-08 deploys all product fixes |
| 6 | WP-06 Checkout return/OTP/reference | named checkout tests and source checks; deploy core and checkout-edge; rebuild and type-check admin-front, merchant-front and checkout-front; run their unit/content tests; full gate-05 waits WP-08 |
| 7 | WP-07 Fake Rails `/ready` proxy | named nginx test, deploy, live `https://127.0.0.1:8447/ready` JSON; full gate-05 waits WP-08 |
| 8 | WP-08 Poll-race UNKNOWN | named poll-race Rust tests; deploy core; full gate-05 passes; gate-04 live after WP-17 includes Actions 1–7 + healthy PASS |
| 8b | WP-17 Attempt projection, group success counter, link filter | strict DB helpers (`REQUIRE_DB_TESTS=1` panics on unreachable DB); named DB tests (`attempt_detail_projects_enum_columns_as_text`, `transaction_list_filters_by_link_id`, `slot_commit_increments_attempt_group_success_count_once` incl. 409 `ATTEMPT_GROUP_ALREADY_SUCCEEDED`); deploy core with WP-05..WP-08; gate-04 live Actions 1–7 passes |
| 9 | WP-09 Home + Case A + Data Lab UI + all 18 areas + states/help/reset/notes → **OWNER CHECKPOINT** | build/typecheck/slice tests, gate-01, gate-02, live demo (gate-04 live needs WP-05..WP-08 + WP-17 deployed). gate-07 expected red until WP-13; gate-08 until WP-10; gate-09 until WP-12. **STOP. Do not start WP-10 until the owner reviews the deployed slice and explicitly approves continuing.** |
| 10 | WP-10 Case B screens + lookup | build/typecheck/tests; live gate-04 Case B checks; gate-08 passes |
| 11 | WP-11 Shared controls/copy/mobile/link audit | build/typecheck/tests; gate-08 remains PASS; gate-09 still waits WP-12 |
| 12 | WP-12 Arabic chrome + locale/RTL | build/typecheck/tests; deploy UAT; gate-09 passes including Arabic RTL; gate-08 remains PASS |
| 13 | WP-13 R8 cleanup UAT | build/typecheck/tests; `test/l5-no-parity.test.ts`; old UAT files absent; gate-07 passes |
| 14 | WP-14 R8 cleanup backend + Rust replacements | `source /tmp/opencode/uat-test-env/env.sh`; gate-12 passes (DB-backed SERVER_PDF 501 handlers + strict outbox test); workspace fmt/clippy/replacements; gate-06 final waits WP-15 |
| 15 | WP-15 Docs, project-design, TRACKER, blueprints, Guide/Companion | generators current (all 11 blueprints regenerated), `check.ts` passes, content and root tests pass; gate-06 passes; `git diff` clean |
| 16 | WP-16 Tests, Playwright config, local deploy, all live gates | all gates 01–09 and 11–12 pass; gate-10 remains failing (Phase 5 only); final workspace regression recorded |

## 3. Owner checkpoint protocol (after WP-09)

1. Deploy the WP-09 slice to the local test server only, using the WP-03/WP-16 local update
   commands. No `--fresh`.
2. Open `http://127.0.0.1:8448/` (basic auth `uat` + handed password) or loopback
   `http://127.0.0.1:5299/`. Present the complete slice: Home, Case A by hand, Data Lab quick
   preparation, read-only verifier results, A13, an area page A01, all states/help/reset/notes
   pages, the jump menu and progress line.
3. Record the owner’s verdict in `tracker.md` (approved / changes requested). If changes are
   requested, stop all work and write the exact requested change in `questions.md`; the owner
   must decide whether Phase 3 plan/screens/data need a revision. Do not edit authored text in
   Phase 4.
4. On explicit approval only, continue with WP-10.

## 4. Test-only local deployment (only after WP-03 creates the unit/env)

Use only `deploy/deploy.local.env`; run from the repo root; never pass secrets on the command line.

1. Verify `deploy/deploy.local.env` has `DEV_PASSWORD` (present) or explicit
   `UAT_DATA_LAB_PASSWORD`, `UAT_OPERATOR_PASSWORD`, `UAT_VERIFIER_PASSWORD`,
   `UAT_CASE_B_OWNER_PASSWORD`. Each effective password resolves per key from its explicit ref
   else `DEV_PASSWORD`; a present explicit ref that does not resolve is an error naming only the
   key/ref (do not fall back). If neither source exists for a key, print
   `[INPUT_REQUIRED] Missing DEV_PASSWORD (or explicit UAT_*_PASSWORD) in deploy/deploy.local.env; the operator must add it.`
   and stop. Never generate, guess, write or print secrets yourself. `CHECKOUT_PUBLIC_BASE_URL` is
   optional and derived by the shared checkout base rule (local development/test plain HTTP
   yields `http://127.0.0.1:8083`; public TLS/staging/production `checkout.public_host` or
   explicit override wins); do not require or edit it.
2. Build the UAT bundle: `cd uat-studio && bun install --frozen-lockfile && bun run build`.
3. Update deployment:
   `./deploy/deploy.sh deploy/deploy.local.env --update --yes --verbose`.
   `--only=uat-studio` is a supported alias for a UAT-only rebuild; `--only=core,checkout`,
   `--only=core`, `--only=fake-rails` are supported tier aliases; never add `--skip-*`, `--fresh`,
   `--force-fresh` or `--rotate-certs`. Stage 13d runs `core-rs admin seed-uat` with the password
   environment only on stdin; stage 13e installs/restarts UAT with the four root-owned 0400
   credential files under `/etc/pg/credentials/pg-uat-studio/` and inline non-secret env (there is
   no `/etc/pg/pg-uat-studio/config.env`). Record exit code, duration and fleet verify count.
4. Verify: `systemctl is-active pg-uat-studio`, `curl -s http://127.0.0.1:5299/api/health` (assert
   `dbPath` equals the unit's `UAT_DB_PATH`, `/var/lib/pg-uat/uat-studio.sqlite`, and never a
   relative/memory path), and run the gate(s) named for the package. Do not print credentials or
   cookies. Stage 13e makes no tracks API request; if `UAT_STUDIO_TRACKS` is non-empty the deploy
   must fail validation with the v2-unsupported message rather than call the removed endpoint.
   On a checkout return to a known SUCCEEDED attempt, assert the live 302 `Location` uses the
   authored local base `http://127.0.0.1:8083/pay/status?...` (never `checkout.pg.lan`/`:5103`).

## 5. Gate run order in WP-16

Run from the repo root, one after another, recording real output in `tracker.md`:

```bash
bash design/16-uat-redesign/build/gates/gate-01-server-contract.sh
bash design/16-uat-redesign/build/gates/gate-02-security-redaction.sh
bash design/16-uat-redesign/build/gates/gate-03-datalab-live.sh
bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh
bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh
bash design/16-uat-redesign/build/gates/gate-06-r8-parity.sh
bash design/16-uat-redesign/build/gates/gate-07-uat-build-tests.sh
bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh
bash design/16-uat-redesign/build/gates/gate-09-browser.sh
bash design/16-uat-redesign/build/gates/gate-11-verifier-contract.sh
bash design/16-uat-redesign/build/gates/test-env.sh setup && source /tmp/opencode/uat-test-env/env.sh
bash design/16-uat-redesign/build/gates/gate-12-r8-replacements.sh
```

`gate-10-doit-evidence.sh` is the Phase 5 entry gate. It must remain failed until two real fresh
readers produce `design/16-uat-redesign/phase5-evidence/reader-*.md` plus sibling
`reader-*.verifications.json` whose session-id and verification rows cross-check against the UAT
server SQLite (`uat_sessions`/`uat_verification_logs`); it is procedural beyond that (named
reader/facilitator attestation documented in plan §8). Phase 4 must not create that directory,
sample files or placeholder output. Do not run it as a Phase 4 pass requirement.

## 6. Final Phase 4 completion checklist

- Every WP-01..WP-17 row in `tracker.md` is `done` with real gate output and evidence paths, except
  gate-10 explicitly marked `Phase 5 — not run`.
- All gates 01–09 and 11–12 pass on the deployed local test server. Full command outputs are in
  `tracker.md` with date, release and test counts.
- `cd backend-rs && cargo fmt --all --check` and
  `cargo clippy --workspace --all-targets -- -D warnings` pass; named replacement tests pass;
  `source /tmp/opencode/uat-test-env/env.sh` then `cargo test --workspace --no-fail-fast` pass and
  every skipped suite named explicitly.
- UAT: `cd uat-studio && bun run build && bun run typecheck && bun test` pass; no old UAT/parity
  files remain; `packages/ui` untouched.
- Frontends touched by WP-06: `admin-front`, `merchant-front`, `checkout-front` type-check/build
  and their unit/content tests pass; repository UI gates (`ui:audit`, `ui:icons:check`,
  `ui:typecheck`, `ui:test`) pass if any `@pg/ui` file changed.
- Docs: `bun scripts/project-design/build.ts --check`, `bun scripts/project-design/check.ts`,
  Guide/Academy/Companion content checks, root Vitest and `git diff --check` pass.
- `questions.md` contains only answered/closed items or genuine stop questions; nothing unresolved
  was papered over.
- Stop and hand off to the Phase 4 review / Gate C; do not start Phase 5 or the fresh-reader
  evidence sessions yourself.
