# WP-16 — Test harness, Playwright/unit wiring, local test-server deploy and live gate run

**Goal:** wire the new UAT into repo tests/CI, deploy only to the local test server
(`deploy/deploy.local.env`) through the normal deploy engine, run every gate/live verifier and
record evidence; leave the local test server on the new build.

**Requirements / coverage:** R6, R7, I8; C-57, C-58, C-62, C-64. **Depends on:** WP-01..15 and WP-17.
**Read first:** `design/16-uat-redesign/build/plan.md` §8; WP-01..WP-15 and WP-17 files;
`deploy/deploy.local.env` (read-only, never print values); `DEPLOYMENT_GUIDE.md`;
`AGENTS.md` Deployment Safety section; `tests/README.md`; `.github/workflows/ci.yml`.

**Create/Change:**
- `tests/unit/uat-redesign-contracts.test.ts` — imports `uat-studio/catalog/l5/index.ts`; asserts:
  exact 42 screen paths/titles/wallCaptions/nextPath; 7 Case A actions, 5 Case B steps (B0
  `verifierIds=[]`), A13 6 actions, 18 areas; every action block six non-empty facts and two folds;
  verifier ids unique (40, no ghost); every step references existing ids; `VERIFIER_SPECS` has 40
  expected lists; terms include all canonical names with short meanings 5–12 words; Arabic chrome
  keys match EN keys and spot values; no banned strings (`RustParityStatus`,`RUST_501`,`DEV-`,
  joined AML/Compliance menu label, `localhost:5101-5104`, and the placeholder words checked by
  gate-08); Data Lab action ids exactly the three; Home contains all six promise sentences and 18
  outline links; `case-a-resolved` expected lines contain the five exact GL account
  names/directions/amounts; `case-a-healthy-scenario` expected contains `SUBMIT weight 40` and
  `timeout-hang weight 14`; every action's folds are exactly How it works + Proof and obstacles
  match the authored bullets; recipes R1–R8 match title + six facts; Areas firstAction obstacles
  are empty; `case-b` canonical merchantName is the Arabic trade name.
- `tests/e2e/uat-studio/part-wall.spec.ts` + `tests/playwright.uat.config.ts` (baseURL from
  `UAT_URL` default `http://127.0.0.1:5299`; no webServer; testDir `e2e/uat-studio`; project
  `chromium` using `PLAYWRIGHT_CHROMIUM_EXECUTABLE` or default); the spec mirrors gate-09 checks
  (all routes direct-load, six facts visible, no banned controls on step screens, Data Lab banner,
  healthy live preflight all-green line + Run enabled after exact phrase, separate mocked
  failed-preflight disabled presentation, Arabic chrome RTL, mobile overflow, prediction, jump
  menu). CI does not run it without a stack;
  document command in `tests/README.md`.
- `.github/workflows/ci.yml` exact edits: in the `uat-studio` job after `Install (frozen lockfile)`
  add `- name: Typecheck UAT Studio` / `working-directory: uat-studio` /
  `run: bun run typecheck`; the job's `Build & test` step runs `bun run build && bun test`
  (`test/l5-no-parity.test.ts` runs in `bun test`). In `tests-workspace`, `bun run test:unit`
  already runs `unit/uat-redesign-contracts.test.ts` and `unit/guide-academy-contracts.test.ts`;
  verify both are included in the test run output. Add `uat-studio` catalog typecheck dependency
  only if needed (no new runtime deps). Read and update only these steps; keep all other jobs
  intact.
- `uat-studio/package.json` scripts: `build` (`bun run web/build.ts`), `test`, `typecheck`. Keep
  `test` fast and deterministic: unit tests must not require product services except the local
  stub in WP-02/WP-04; live gates call the deployed server directly.
- Update `tests/README.md` UAT section with commands:
  `cd uat-studio && bun install --frozen-lockfile && bun run build && bun run typecheck && bun test`;
  `cd tests && bunx vitest run unit/uat-redesign-contracts.test.ts unit/guide-academy-contracts.test.ts`;
  `cd tests && UAT_URL=http://127.0.0.1:5299 PLAYWRIGHT_CHROMIUM_EXECUTABLE=/home/salem/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome npx playwright test -c playwright.uat.config.ts`.
**Test-only local deployment (exact; never production; never `--fresh`; never bypass flags):**
1. Preconditions (stop and ask if any fails): `deploy/deploy.local.env` exists mode 0600 and for
   each UAT key has either an explicit `UAT_*_PASSWORD` or `DEV_PASSWORD` (already present); an
   explicit ref present but unresolved is an error naming only key/ref and never falls back; no
   new operator secret is required. `CHECKOUT_PUBLIC_BASE_URL` is optional: absent on the local
   development/test env (`DEPLOY_ENV=development`, `CHECKOUT_DOMAIN=checkout.pg.lan`,
   `CHECKOUT_SSL=false`, `CHECKOUT_HTTP_PORT=8083`) the shared derivation uses the planned local
   checkout listener `http://127.0.0.1:8083`; explicit `CHECKOUT_PUBLIC_BASE_URL` always wins;
   public/staging/production or TLS `checkout.public_host` derives that public origin. Do not edit
   `deploy/deploy.local.env` to add a base URL. `pgctl`/cargo/bun installed; repo clean except expected changes; local
   host is the test server as in `DEPLOYMENT_GUIDE.md`. If neither source exists for a key, print
   `[INPUT_REQUIRED] Missing DEV_PASSWORD (or explicit UAT_*_PASSWORD) in deploy/deploy.local.env`
   and stop. Never generate or write secrets yourself.
2. Build UAT: `cd uat-studio && bun install --frozen-lockfile && bun run build && bun run typecheck`.
3. Deploy the changed tiers (update mode, never fresh):
   `./deploy/deploy.sh deploy/deploy.local.env --update --yes --verbose`
   `--only=uat-studio` is the accepted alias for UAT-only rebuilds; `--only=core,checkout` etc. are
   accepted as in WP-03/05/06/07/08; never add `--skip-*` unless the operator explicitly instructs
   that exact flag; never `--fresh`, `--force-fresh` or `--rotate-certs`. Record exit code,
   duration and fleet verify result; if `[INPUT_REQUIRED]` or `AGENT_BYPASS_FORBIDDEN` appears,
   stop and put it in `questions.md`.
4. Run live gates (from repo root):
   - `bash design/16-uat-redesign/build/gates/gate-01-server-contract.sh` (also asserts live `/api/health.dbPath` equals the deployed unit's `UAT_DB_PATH`, default `/var/lib/pg-uat/uat-studio.sqlite`)
   - `bash design/16-uat-redesign/build/gates/gate-02-security-redaction.sh`
   - `bash design/16-uat-redesign/build/gates/gate-03-datalab-live.sh` (including `service_uat.rs` source grep after dynamic-token test and exact full canonical missing-credential detail)
   - `bash design/16-uat-redesign/build/gates/gate-04-verifiers-live.sh`
   - `bash design/16-uat-redesign/build/gates/gate-05-product-fixes.sh` (including live 302 `Location: http://127.0.0.1:8083/pay/status?...` for a known SUCCEEDED attempt and local `deploy.local.env` loopback render regression)
   - `bash design/16-uat-redesign/build/gates/gate-06-r8-parity.sh`
   - `bash design/16-uat-redesign/build/gates/gate-07-uat-build-tests.sh`
   - `bash design/16-uat-redesign/build/gates/gate-08-content-conformance.sh` (includes exact area `wallName`/title vs `data/steps.md`, Home H1 vs `screens/01`, and canonical Data Lab copy)
   - `bash design/16-uat-redesign/build/gates/gate-09-browser.sh` (DOM scan permits only `[data-verify-card]` labelled text inputs and authored safe buttons `By hand`, `Data Lab (quick)`, `Use last lookup`; still bans forms/selects/textareas/other inputs/mutation controls)
   - `bash design/16-uat-redesign/build/gates/gate-11-verifier-contract.sh`
   - `bash design/16-uat-redesign/build/gates/test-env.sh setup && source /tmp/opencode/uat-test-env/env.sh && bash design/16-uat-redesign/build/gates/gate-12-r8-replacements.sh`
   (`gate-10` is Phase 5; record as pending, never fake.)
5. Full regression (minimum for touched crates):
   `source /tmp/opencode/uat-test-env/env.sh` then
   `cd backend-rs && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace --no-fail-fast`;
   `cd uat-studio && bun test`;
   `cd tests && bun run test:unit`;
   `cd admin-front && bun run type-check && bun run test:unit && bun run build`;
   `cd merchant-front && bun run type-check && bun run test:unit && bun run build`;
   `cd checkout-front && bun run type-check && bun run build`;
   `cd fake-rails-front && bun run type-check && bun run build`;
   `bun run ui:audit && bun run ui:icons:check && bun run ui:typecheck && bun run ui:test`
   (because checkout-front changed; `packages/ui` itself must remain untouched).
**Must NOT touch:** gates scripts, plan, screens/data text, production deploy files. No secret printing.
**Gate commands / expected:** above; all 11 gates (01–09, 11–12) PASS, workspace tests 0 failures
(DB suites with scratch PG18 + Redis from test-env.sh; report skipped env suites explicitly).
**Procedural evidence limits (documented, not hidden):** gate-10 is a Phase 5 gate and relies on
builder-authored evidence/procedure (already documented in `plan.md`). Gate-12's named replacement
tests and the exact structured `OUTBOX_READ_MODEL_PG_OK` marker are also builder-authored: gate-12
attests that the test ran against the scratch PostgreSQL and printed the exact marker after its
SQL/rollback assertions, and performs source scans, but self-authored assertions/markers are
procedural evidence — not an independent proof of SQL semantics. WP-16 records this limitation in
the evidence log and does not claim more than the gate actually verifies.
**Browser steps:** real browser against live local stack: the do-it test is Phase 5, but WP-16
runs the scripted browser gate plus a manual smoke of Home → Case A by hand + Data Lab → Case B
verifiers → A13; capture screenshots to `/tmp/opencode/`.
**Evidence:** paste real outputs into `tracker.md` per package; save deploy log path; final gate
outputs; test counts.
**Stop and ask:** any deploy preflight/credential/sudo failure; any gate fails and cause is not in
WP scope; never use `--fresh` or bypass. Record in `questions.md` and stop that sub-step.
