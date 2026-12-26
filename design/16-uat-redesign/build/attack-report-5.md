# Attack report 5 — Phase 3 UAT redesign build plan

**Date:** 2026-12-23
**Reviewer:** fresh adversarial review, round 5
**Scope:** self-contained review of `design/16-uat-redesign/build/**` only (plus repository source to
verify product-fix and gate-contract claims). No other `design/16-uat-redesign/**` files were read.
No product/UAT code or other plan files were changed; this report is the only file written.

**Inputs checked:** `attack-report-4.md`, `attack-report-4-fixes.md`, `plan.md`, `IMPLEMENT.md`,
`REVIEW.md`, `questions.md`, `tracker.md`, `coverage-matrix.md`, `work-packages/WP-01`..`WP-17`,
`gates/*`, `screens/00`..`10`, `data/{areas,verifiers,terms,steps,recipes,expected-states}.md`,
and the repository Rust/frontend/deploy sources cited below.

**Verdict: NOT ready for Gate B.** Two blockers and four majors remain. All 14 round-4 findings
are verified fixed and are not re-reported, but two round-4 changes introduced new gate
contradictions.

---

## 1. Round-4 findings — verified fixed

All references are relative to `design/16-uat-redesign/build/` except product paths.

- **R4-BLK-01 fixed:** WP-01 redaction rules now use value-only header matching, cover
  `cookie=`/bare `key=`, preserve `userId=1`, keep the literal `password|token` static-grep
  substring, and cover object keys/cycles (`work-packages/WP-01-uat-server-core.md:18-26`);
  gate-02's runtime matrix and static greps are satisfied (`gates/gate-02-security-redaction.sh:28-53`).
- **R4-MJ-01 fixed:** WP-17 defines the complete FK-valid `insert_attempt_fixture`/cleanup and
  derives assertions from inserted/selected rows (`work-packages/WP-17-product-attempt-projection-and-aggregates.md:50-123`);
  `commit_on`/`StoreError`/`FlowError::attempt_group_already_succeeded` targets exist in source.
- **R4-MJ-02 fixed:** WP-03 specifies three strict `seed_uat_db.rs` fixtures matching the
  empty-DB, canonical-merchant and AML-case join paths (`work-packages/WP-03-deploy-credentials.md:86-210`);
  `role_authorities("OPERATOR")` and `sync_user_access_roles` match the expected direct/denied
  sets (`backend-rs/bins/core-rs/src/cli/admin.rs:160-170,735-879`).
- **R4-MJ-03 fixed:** WP-02/03 define exactly four identities and credentials, with
  `operatorGet` on every client and no admin/merchant identity (`work-packages/WP-02-datalab-actions.md:22-107`;
  `work-packages/WP-03-deploy-credentials.md:290-310`); gate-11 enforces the mapping.
- **R4-MJ-04 fixed:** WP-08's HTTP 504 missing-output fake matches the real engine path
  (`work-packages/WP-08-product-poll-race.md:69-122`; `core-rs/src/routes/checkout/service.rs:354-371,431-449`
  sets the 30 s step timeout, above Fake Rails' 20 s hang, and `pg-flow-engine/src/step.rs:637-648`
  formats `MISSING_REQUIRED_OUTPUT: status, provider_reference`).
- **R4-MJ-05 fixed (introduces R5-MJ-03 below):** WP-03 removes the tracks loop/`track_body` and
  rejects non-empty tracks (`work-packages/WP-03-deploy-credentials.md:330-348`); gate-03 checks
  the removal (`gates/gate-03-datalab-live.sh:10-15`).
- **R4-MJ-06 fixed:** gate-11 scans `routes/datalab.ts`, `server/datalab/**`, verifier modules/route
  and any new non-allowlisted server file with process/fs/dynamic-import/computed checks; requires
  the four fixed literal readOnly clients and `edgeGet` cross-edge calls
  (`gates/gate-11-verifier-contract.sh:40-165`).
- **R4-MJ-07 fixed:** gate-08 now asserts exact Home limits (6), `/notes` sections/lines/purpose,
  `/states` statusLines/table/wording/moneyDefectRule, verifier params/requiredParams and all
  failure copies against authored files (`gates/gate-08-content-check.ts:290-620`).
- **R4-MJ-08 fixed:** every action has its own authored `**Obstacles for this action:**` block in
  `screens/03/05/06` with 7/7/8 bullets; gate-08 compares each action's ordered list
  (`gates/gate-08-content-check.ts:454-530,544,560,576`).
- **R4-m-01..m-05 fixed:** Home control copy (`screens/01-home.md` Home controls section), `requiredParams`
  (`WP-01:61`, `WP-04:59-62`, `gate-08:119,688-728`, `gate-11:108-109`), gate-09 DOM scan
  (`gate-09:124-204`), all 11 blueprint checks (`gate-06:107-122`), and C-62/WP-16 procedural-marker
  limit (`coverage-matrix.md:62`; `WP-16:68-74`).

---

## 2. BLOCKERS

### R5-BLK-01 — gate-09 forbids the required verification inputs (and safe controls) on every non-Data-Lab screen

**Category:** B (gate contradiction), A/E (spec/gate conflict)
**Severity:** BLOCKER — gate-09 cannot pass for a compliant WP-09/WP-10 implementation.

**Evidence:**

1. `gates/gate-09-browser-check.ts:127-179` scans `a[href], button, input, select, textarea, form,
   summary, ...` on every route and rejects:
   - any `<select>` or `<textarea>` (line 171);
   - any `<input>` unless `type` is `radio`/`checkbox` **and** it is inside `[data-prediction]`
     (lines 172-179).
   There is no `data-allowed-control` escape for inputs; the route loop calls this on every path
   not starting with `/data-lab` (`gates/gate-09-browser-check.ts:296-312`).
2. WP-09 requires visible text inputs in every verify card: `verify card component calls
   POST /api/verify/:checkId with {params} from inputs (linkKey/attemptId/reference)` and
   `Check now with empty inputs must still call the server` (`work-packages/WP-09-home-case-a-slice.md:128-132`).
   WP-10 requires an optional `caseId` input (`work-packages/WP-10-case-b-screens.md:37-39`).
   The authored walkthroughs explicitly tell the tester to type values into those cards
   (`screens/03-case-a-walk.md:30,55,77,148`; `screens/06-a13.md`; `screens/09-states.md`).
   Those inputs are on `/case-a`, `/case-a/1..7`, `/case-b/1..4`, `/areas/A01..A18` and
   `/areas/A13` — all visited by the gate-09 route loop.
3. The same allowlist rejects other authored safe controls outside Data Lab:
   `ALLOWED_BUTTONS` (`gates/gate-09-browser-check.ts:112-119`) lacks `By hand` and
   `Data Lab (quick)` (chrome keys `switchByHand`/`switchQuick`,
   `screens/00-shell-navigation.md:114-115`; switches authored at
   `screens/02-case-a-prep.md:36`, `screens/04-case-b-prep.md:38`, required by WP-09:125-126 and
   WP-10:37-38) and `Use last lookup` (`work-packages/WP-10-case-b-screens.md:38-39`). The
   **only** way gate-09 accepts these is an unmentioned `data-allowed-control` attribute
   (lines 192-202), which appears in no work package or screen instruction. For the switch,
   gate-09's own interaction test looks for it as button/tab/radio
   (`gates/gate-09-browser-check.ts:327-330`), so it is an interactive control that the route
   scan rejects unless the unplanned attribute is added.

**Impact:** A builder either implements the authored verification cards and fails gate-09 on
nearly every route, or removes the inputs/switches and violates the authored UAT contract. There
is no compliant path through gate-09 as written.

**Fix required:** Exempt authored verification-card fields (e.g. allow labelled
`input`/`textarea` inside `[data-verification]`, or honour `data-allowed-control` for them),
and add `By hand`, `Data Lab (quick)` and `Use last lookup` to `ALLOWED_BUTTONS` (or explicitly
require `data-allowed-control` on them in WP-09/WP-10). Keep the non-Data-Lab prohibition on
`form`/`select`/non-prediction mutation controls. Re-run gate-09 parsing/tests after the change.

### R5-BLK-02 — `wallName` instruction contradicts `data/steps.md`/gate-09 area H1s

**Category:** A (ambiguity/contradiction), B (gate failure), E (content completeness)
**Severity:** BLOCKER — literal WP-09 implementation passes gate-08 but fails gate-09 on all 18 area routes.

**Evidence:**

- WP-09 says `AREAS` comes from `data/areas.md` with exact `wallName`, and `title` is
  `A01 — <wallName>` (`work-packages/WP-09-home-case-a-slice.md:42-44`).
- `data/areas.md` headings include parenthetical scope descriptors, e.g.
  `## A01 — Engine block & status board (platform runtime, boot & deployment topology)`
  (`data/areas.md:21`, and every A02..A18 heading at `:41-364`), whereas
  `data/steps.md` gives the exact screen titles without parentheses
  (`data/steps.md:35-53`) and `screens/07-areas.md:16` shows the wall name example without the
  parenthetical.
- gate-09's exact H1 table expects the no-parenthetical titles for all 18 area routes
  (`gates/gate-09-browser-check.ts:55-72`).
- gate-08 only checks that `wallName` is non-empty and `title === id — wallName`
  (`gates/gate-08-content-check.ts:146-149`); it never compares `wallName` to
  `data/steps.md`. Thus a literal transcription from `data/areas.md` passes gate-08 and fails
  gate-09 for `/areas/A01..A18`.
- Related title-source ambiguity in the same contract: `data/steps.md:19` gives Home's exact
  `SCREENS.title` as `The Part Wall`, while `screens/00-shell-navigation.md:54` says the page
  `H1` is the screen title, yet `screens/01-home.md:14` and gate-09
  (`gates/gate-09-browser-check.ts:213`) require the rendered Home H1 to be
  `Grow the Machine — The Part Wall`. Clarify that `SCREENS.title` is metadata and the Home H1
  comes only from `screens/01`, or harmonise the title contract.

**Impact:** A literal Phase-4 implementation of WP-09 fails the 18 area H1 assertions in
gate-09; the plan's "exact" instruction and the fixed gate disagree.

**Fix required:** Define `wallName` explicitly as the heading name with the trailing parenthetical
removed (matching `data/steps.md` titles) and add a gate-08 assertion comparing every
`AREAS.title` to the exact `steps.md` `area-AXX` title. Clarify the Home H1 source the same way.

---

## 3. MAJORS

### R5-MJ-01 — WP-01 omits the required `UAT_DB_PATH` default for `createUatServer`/`main`

**Category:** A (guesswork/missing contract), E (delivery/deploy), B (hidden gate gap)
**Severity:** MAJOR — deployed service can fail to start or persist to the wrong database; gates do not catch it.

**Evidence:**

- WP-01 specifies `class UatStore` with a required `constructor(dbPath: string)` (`WP-01:27`) and
  `createUatServer(options?: {port?,hostname?,dbPath?,distDir?})` (`WP-01:36`). For `index.ts`, it
  specifies env resolution for host/port only (`UAT_HOST`, `UAT_PORT`, `PORT` — `WP-01:36`) and
  never says how `main()` resolves `dbPath` when the option is omitted.
- WP-03's unit sets `Environment=UAT_DB_PATH=/var/lib/pg-uat/uat-studio.sqlite`
  (`work-packages/WP-03-deploy-credentials.md:282`), and the plan's runtime contract says state
  SQLite is `/var/lib/pg-uat/uat-studio.sqlite` (`plan.md:181`); gate-10 also assumes that
  default (`gates/gate-10-doit-evidence.sh:22-24`). The current server reads
  `process.env.UAT_DB_PATH` (`uat-studio/server/db.ts:409-415`), but WP-01 tells the builder to
  rewrite `server/index.ts` without preserving that instruction.
- The deployed unit runs from `/opt/pg-uat/current/uat-studio` with
  `ProtectSystem=strict`, `ProtectHome=true`, and only `ReadWritePaths=/var/lib/pg-uat`
  (`backend-rs/bins/pgctl/src/service_uat.rs:105-120`). A default such as `:memory:`,
  `./uat-studio.sqlite` or `data/uat-studio.sqlite` fails EACCES/EROFS or loses sessions/logs.
- gate-03 only exercises `createUatServer({dbPath: "$ISO_DIR/uat-studio.sqlite"})` explicitly
  (`gates/gate-03-datalab-live.sh:148-150`), so no gate catches a wrong default. gate-01/02/04
  only curl the deployed server; a startup failure blocks all of them, and gate-10 fails its
  SQLite cross-check.

**Fix required:** Specify in WP-01 that `main()`/`createUatServer` resolves `options.dbPath ??
process.env.UAT_DB_PATH ?? "/var/lib/pg-uat/uat-studio.sqlite"` (or the chosen absolute state
path), with a unit test for env fallback and a live assertion in gate-01/WP-16 that
`/api/health.dbPath` equals the unit's `UAT_DB_PATH`.

### R5-MJ-02 — `CHECKOUT_FRONT_BASE_URL` derivation renders the wrong local base and contradicts the authored Case A redirect

**Category:** A (contradictory spec), C (product/source mismatch), D (content/UX), B (gate blind spot)
**Severity:** MAJOR — the real browser return redirect points to an unexpected/non-resolving host,
while the plan's gate commands claim `http://127.0.0.1:8083`.

**Evidence:**

- WP-06 derives `CHECKOUT_FRONT_BASE_URL` as explicit `public_base_url`, otherwise from
  `checkout.public_host` with `ssl`/`nginx_port`/`http_port`, otherwise the planned checkout
  service host, and states both "Local env renders `CHECKOUT_FRONT_BASE_URL=http://127.0.0.1:8083`
  with no env edit" and the gate check expecting that value
  (`work-packages/WP-06-product-checkout-return-otp.md:24-42,121`).
- `deploy/deploy.local.env:80` sets `CHECKOUT_DOMAIN="checkout.pg.lan"` (with `CHECKOUT_SSL=false`,
  `CHECKOUT_HTTP_PORT=8083` at `:75,78`). `import_env.rs:1732-1734` maps `CHECKOUT_DOMAIN`
  unconditionally to `services.edges.checkout.public_host`. Therefore the WP-06 algorithm
  evaluates `public_host = Some("checkout.pg.lan")`, `ssl=false`, `http_port=8083` and renders
  **`CHECKOUT_FRONT_BASE_URL=http://checkout.pg.lan:8083`**, not `http://127.0.0.1:8083`.
- `screens/03-case-a-walk.md:141,153` requires the browser redirect to
  `http://127.0.0.1:8083/pay/status?...`, and `data/expected-states.md:16` repeats that exact
  Location; `checkout.pg.lan` is not in `/etc/hosts` on this local stack. Actions 1–7's browser
  flow and the Case A "See/Proof" copy would break.
- The WP-06 unit test constructs a "local test config" with checkout host `127.0.0.1` and never
  imports `deploy/deploy.local.env` or maps `CHECKOUT_DOMAIN`, so it passes while the real local
  config fails (`WP-06:45-53`). Gate-04/05 use `?format=json` for return success
  (`gates/gate-04-verifiers-live.sh:423-442`; `gates/gate-05-product-fixes.sh:183-190`) and
  gate-09 uses a mocked status page (`gates/gate-09-browser-check.ts:557-595`), so no automated
  gate asserts the actual local `Location` header or config value.

**Fix required:** Reconcile the local source of truth. Either (a) direct the operator/local env to
set `CHECKOUT_PUBLIC_BASE_URL="http://127.0.0.1:8083"` (currently WP-06 says do not edit
`deploy/deploy.local.env`, so the plan must change that instruction), or (b) define a local/test
derivation that does not treat the non-routable `.pg.lan` `CHECKOUT_DOMAIN` as the payer URL
(e.g. use loopback when `deploy.environment` is development/test unless TLS/public host is
actually public, or derive from `checkout.public_host` only when `checkout.ssl` is true). Add a
test that imports the actual `deploy/deploy.local.env` and asserts the rendered value, and assert
the live 302 `Location` in gate-04/05 or WP-16.

### R5-MJ-03 — WP-03's required `v2_deploy_has_no_tracks_api_calls` test self-matches gate-03's source grep

**Category:** A/B/E (plan/gate contradiction)
**Severity:** MAJOR — a literal implementation of the required unit test makes gate-03 fail even after the product code is correct.

**Evidence:**

- WP-03 instructs adding a `service_uat.rs` unit test `v2_deploy_has_no_tracks_api_calls`
  asserting `service_uat.rs` contains no `/api/runs` and no `track_body` function
  (`(for example via include_str!)`) (`work-packages/WP-03-deploy-credentials.md:343-348`).
- gate-03 greps the entire `service_uat.rs` file — including any `#[cfg(test)]` module — for
  `["']/api/runs` and `fn track_body\b`/`track_body\s*\(`
  (`gates/gate-03-datalab-live.sh:10-15`). A natural test written in that file as
  `assert!(!source.contains("/api/runs"));` or `assert!(!source.contains("fn track_body"));`
  contains the banned literal and fails the grep, even though the production function/loop is
  gone. The existing old file indeed contains `track_body` at
  `backend-rs/bins/pgctl/src/service_uat.rs:235,516,577`.
- The plan also does not say to place this test outside `service_uat.rs`; WP-03 explicitly calls
  it a `service_uat.rs` unit test, while moving it to `backend-rs/bins/pgctl/tests/` would avoid
  the grep but contradicts that wording.

**Fix required:** Either specify dynamic token construction in the in-file test (e.g.
`concat!("/api/", "runs")`, `concat!("track", "_body")`) or move the negative-scan test to a
separate integration test file outside the file gate-03 scans, and align WP-03/gate-03 wording.
If keeping the literal assertion, gate-03 must exclude the test module from its grep; since gates
are fixed, the plan should use one of the former two options.

### R5-MJ-04 — Data Lab preflight failure copy is contradictory between `screens/08`, WP-02 and gate-03

**Category:** A/C/E (authored-copy/spec/gate contradiction)
**Severity:** MAJOR — follow-the-screen implementation fails gate-03's exact-equality assertion; follow-WP-02 implementation lacks an authored UI fix line with no specified mapping.

**Evidence:**

- `screens/08-data-lab.md:74-79` says the failure card shows "the first failing check's `detail`
  and fix text" and lists **exact** failure/fix lines including:
  - missing credential: `Missing server credential: UAT_DATA_LAB_PASSWORD (systemd LoadCredential uat_data_lab_password). Ask the operator to redeploy the UAT service with the credential.` (`:76`);
  - login failure: `Admin login failed for uat.datalab@pg.dev. Check the credential value and that the Admin edge is reachable on 127.0.0.1:4101.` (`:77`).
- WP-02 instead requires the preflight response `detail` to be exactly the shorter string
  `Missing server credential: <KEY> (systemd LoadCredential <lower_file>).`
  (`work-packages/WP-02-datalab-actions.md:119-121,144-145`) and requires login failure detail
  `Login failed for <email>: HTTP <status> <code>` (`:144`), not the screens/08 text.
- gate-03 asserts exact equality `c.detail == "Missing server credential: UAT_DATA_LAB_PASSWORD
  (systemd LoadCredential uat_data_lab_password)."` (`gates/gate-03-datalab-live.sh:188-192`).
  gate-09's mocked negative preflight uses the short detail and checks only that the page
  contains that short string (`gates/gate-09-browser-check.ts:445-482`); it does not require or
  reconcile the screens/08 suffix or login-failure line.
- `screens/08`'s API contract has only `{code,label,ok,detail}` (`screens/08:150-151`), with no
  separate `fix` field, so a builder cannot render both the short API detail and the authored
  "Ask the operator..." / "Admin login failed..." text without inventing a client-side mapping
  that no WP specifies.

**Fix required:** Define the exact split explicitly for every preflight failure: either make the
API `detail` include the authored fix sentence (and change gate-03's expected string/gate-09
mock accordingly), or add an explicit `fix` field/client mapping with exact copy and test it in
gate-08/gate-09. Do not leave WP-02 and `screens/08` with different "exact" strings.

---

## 4. Verification notes

- Verified against repository source: `CHECKOUT_DOMAIN -> PublicEdge.public_host` mapping
  (`backend-rs/crates/pg-deploy-config/src/import_env.rs:1732-1734`);
  `public_base_url`/HTTP port semantics (`backend-rs/crates/pg-deploy-config/src/model.rs:799-820`);
  UAT unit env/read-only paths (`backend-rs/bins/pgctl/src/service_uat.rs:105-120`);
  current `UAT_DB_PATH` reader (`uat-studio/server/db.ts:409-415`);
  step timeout 30 s vs Fake Rails 20 s (`core-rs/src/routes/checkout/service.rs:354-371,431-449`;
  `fake-rails-rs/src/rails.rs:4004-4021`);
  existing service_uat forbidden strings (`service_uat.rs:235,516,577`).
- All cited gate scripts are runnable as written; gate-09's Chromium gate cannot pass against a
  compliant WP-09/10 UI under the current DOM scan, and gate-03's `service_uat.rs` grep conflicts
  with the required WP-03 test as noted.
