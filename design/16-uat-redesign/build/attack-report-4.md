# Attack report 4 — Phase 3 UAT redesign build plan

**Date:** 2026-12-23
**Reviewer:** fresh adversarial review, round 4
**Scope:** self-contained review of `design/16-uat-redesign/build/**` only (plus repository source to
verify product-fix and gate-contract claims). No other `design/16-uat-redesign/**` files were read.
No product/UAT code was changed; this report is the only file written.

**Inputs checked:** `attack-report-3.md`, `attack-report-3-fixes.md`, `plan.md`, `IMPLEMENT.md`,
`REVIEW.md`, `questions.md`, `coverage-matrix.md`, `work-packages/WP-01`..`WP-17`,
`gates/*`, `screens/00`..`10`, `data/{areas,verifiers,terms,steps,recipes}.md`, and the repository
Rust/frontend/deploy sources cited below.

**Verdict: NOT ready for Gate B.** One blocker, eight majors and five material minors remain.
Round-3 findings (2 blockers, 6 majors, 5 minors) are verified fixed and are not re-reported.

---

## 1. Round-3 findings — verified fixed

All references are relative to `design/16-uat-redesign/build/` except product paths.

- **R3 BL-01 fixed:** `ProductClient` now has the per-identity session surface, private
  `request(plane, method, fullPath, opts)` with `/api/v1/` traversal validation, per-instance
  `edgeGet(plane, fullPath)` / `publicGet(url)` and four literal `readOnly: true` clients:
  `work-packages/WP-02-datalab-actions.md:34-89`; `work-packages/WP-04-readonly-verifiers.md:65-85`;
  gate-11 checks `edgeGet("admin"`/`edgeGet("merchant"` and the factory
  (`gates/gate-11-verifier-contract.sh:46-71,113-120`).
- **R3 BL-02 fixed:** `WP-14` specifies DB-backed admin and merchant `SERVER_PDF` 501 handler
  tests with strict `REQUIRE_DB_TESTS=1` helpers
  (`work-packages/WP-14-r8-backend-cleanup.md:24-64`); gate-12 checks the named tests/files and
  runs them against the scratch DB (`gates/gate-12-r8-replacements.sh:36-66,78-80,111-118`).
- **R3 MJ-01 fixed:** WP-17/WP-14 require strict DB-helper panics under `REQUIRE_DB_TESTS=1`
  (`work-packages/WP-17-product-attempt-projection-and-aggregates.md:50-65,99-105`;
  `work-packages/WP-14-r8-backend-cleanup.md:33-34,46,67-71`; `gates/gate-12-r8-replacements.sh:44-49,78-80`).
- **R3 MJ-02 fixed:** typed `AttemptGroupAlreadySucceeded` → 409 mapping and savepoint rollback
  test are specified (`work-packages/WP-17-product-attempt-projection-and-aggregates.md:81-121`).
- **R3 MJ-03 fixed:** `lab_merchant_id: String` default, `uuid.workspace = true` note, and
  `CoreConfig::deployment_environment.is_production()` are specified
  (`work-packages/WP-03-deploy-credentials.md:47-50,110-115`).
- **R3 MJ-04 fixed:** `CHECKOUT_FRONT_BASE_URL` precedence now uses explicit
  `public_base_url` → configured public host/port → local service fallback, with the named unit
  test (`work-packages/WP-06-product-checkout-return-otp.md:24-49,112`).
- **R3 MJ-05 fixed (in part; see R4-MJ-06 below):** gate-11 now checks `.request(` tokens,
  bracket/dynamic access, write/login helpers, factory construction count and literal
  `readOnly: true`, and requires verifier-context `READ_ONLY_VIOLATION` tests
  (`gates/gate-11-verifier-contract.sh:46-120`; `work-packages/WP-04-readonly-verifiers.md:205-227`).
- **R3 MJ-06 fixed:** gate-09 has the real Checkout `/pay/status?…` test that intercepts the return
  URL and requires `format=json` (`gates/gate-09-browser-check.ts:492-514`).
- **R3 m-01..m-05 fixed:** A01 Jobs & Outbox proof fields (`data/areas.md:35`), `a13-limits`
  failure/schema strings (`data/verifiers.md:203,222,310`), Case B card placement
  (`work-packages/WP-10-case-b-screens.md:21-22`), all 11 blueprint files
  (`work-packages/WP-14-r8-backend-cleanup.md:164-167`;
  `work-packages/WP-15-docs-tracker.md:77-84`), and the file-local pg-workers strict test pool
  (`work-packages/WP-14-r8-backend-cleanup.md:67-71`).

---

## 2. BLOCKER

### R4-BLK-01 — WP-01 redaction rules contradict gate-02 and cannot pass the mandated redaction matrix

**Category:** A (guess/ambiguity), B (gate failure), C (spec/source mismatch)
**Severity:** BLOCKER — gate-02 fails on two independent checks with the specified implementation.

**Evidence:**

1. **Over-redaction of `userId=1`.** gate-02 feeds a single-line string starting
   `Authorization: Bearer … password=… token=… cookie=… userId=1 key=…` and requires both that all
   secrets are removed **and** that `userId=1` survives
   (`design/16-uat-redesign/build/gates/gate-02-security-redaction.sh:28-30`).
   WP-01 rule 1 is `(?im)^(authorization|cookie|x-api-key|x-pg-csrf):\s*.*$` → `$1: [REDACTED]`
   (`design/16-uat-redesign/build/work-packages/WP-01-uat-server-core.md:19`). On a single line,
   `.*$` consumes everything after `Authorization:`, including `userId=1`, so the output collapses
   to `Authorization: [REDACTED]` and gate-02 throws `"over-redacted non-secret query value"`
   (`gate-02-security-redaction.sh:30`). The rule runs first, so it also masks the secondary leaks
   below during the gate run — but only by destroying the non-secret value the gate requires.
2. **`cookie=` and plain `key=` are not covered once the header rule is narrowed.** Rule 6
   (`WP-01:24`) lists `password|passwd|token|testToken|secret|csrfToken|authorization|x-api-key|x-pg-csrf|databaseUrl|DATABASE_URL`
   but omits `cookie`; rule 7 (`WP-01:25`) only matches `[?&]key=...`, while the gate input has a
   bare `key=0123…` after whitespace. A correct header-value fix without extending rule 6/7 leaks
   `sess-abc` and `0123…` → gate-02:29 fails.
3. **Static pattern cannot match the specified source.** `require_grep` uses `grep -qE`
   (`gates/_lib.sh:49-56`). gate-02 line 53 searches for `password\|token`; in GNU ERE `\|` is a
   literal `|`, so it requires the literal substring `password|token`. WP-01's regex alternative
   is `password|passwd|token` (line 24), which does **not** contain that literal substring. I
   verified `printf 'password|passwd|token' | grep -qE -- 'password\|token'` exits 1 (no match).
   `gate-02-security-redaction.sh:53` therefore fails independently of the runtime fix. (Line 52
   `sk_\(live\|test\)_` does match WP-01's literal `sk_(live|test)_`, so that one is fine.)

**Concrete fix (WP-01 only; gates are fixed acceptance tests):**
- Replace rule 1 with a value-only header redactor that stops at whitespace, e.g.
  `(?i)\b(authorization|cookie|x-api-key|x-pg-csrf):\s*(?:Bearer\s+)?\S+` (or handle
  `Authorization:` separately from `cookie:`), so `password=… userId=1 …` on the same line is left
  for the assignment rules.
- Add `cookie` to the assignment alternatives and allow bare `key=` (word boundary/whitespace) in
  addition to `[?&]key=`; e.g.
  `(?i)\b(password|token|passwd|secret|testToken|csrfToken|authorization|x-api-key|x-pg-csrf|databaseUrl|DATABASE_URL|cookie|key)=[^&\s"']+`.
- Put `password|token` first in the alternative order (or otherwise ensure the literal substring
  `password|token` appears in `redact.ts`) so `gate-02:53` matches without changing the gate.
- Add a WP-01 unit test that runs gate-02's exact input and asserts both no secrets and
  `userId=1` preserved, plus `cookie=sess-abc` and `key=0123456789abcdef…` redacted.

---

## 3. MAJOR

### R4-MJ-01 — WP-17 strict DB tests assume attempt/link fixtures that do not exist in the empty `test-env.sh` database and are not specified

**Category:** A (unowned implementation decision), E (deliverable completeness)
**Severity:** MAJOR — both named strict DB tests cannot be written as accepted without the builder
inventing an undocumented multi-table fixture; the plan also asserts fixture facts that are not
present on the scratch DB.

**Evidence:**
- `design/16-uat-redesign/build/gates/test-env.sh:79-108` creates `uat_test`/`uat_audit_test`/`uat_log_test`
  and runs only `migrate deploy` / `migrate audit deploy` / `migrate log deploy`. It never runs
  `seed base`, the synthetic seeder, or any test fixture; there are no merchants, gateways, rails,
  routes, links, attempts or commission profiles.
- `design/16-uat-redesign/build/work-packages/WP-17-product-attempt-projection-and-aggregates.md:50-65`
  requires `attempt_detail_projects_enum_columns_as_text` to "Seed or use an attempt row", expects
  an `AWAITING_CUSTOMER` Sandbox/Edafali-style attempt and `providerSource/providerEnvironment`
  `"EMULATED_FAKE_RAILS"/"EMULATOR"` "on the test-server fixture", and `attemptGroup` present.
  Lines 130-134 require `transaction_list_filters_by_link_id` with "two attempts on different
  links". The gate command at lines 143-154 runs these under `REQUIRE_DB_TESTS=1` against that
  same empty migrated DB.
- Existing `backend-rs/bins/core-rs/src/routes/admin_operations/tests.rs` has only
  `state_or_skip()` (lines 33-47), `insert_user()` (line 93) and an existing detail test that
  probes `SELECT id FROM payment_attempts LIMIT 1` (line 1102) and silently skips when absent. It
  contains no payment-attempt or link fixture helper.
- `payment_attempts` has ten NOT NULL FK columns (`link_id`, `attempt_group_id`, `application_id`,
  `merchant_id`, `rail_id`, `route_id`, `credential_set_id`, `gateway_version_id`,
  `commission_profile_id`, plus other NOT NULL columns; `backend-rs/db/schema-snapshot.sql:6538-6552`).
  Seeding one valid attempt means creating at least merchant, wallet/GL account, application,
  gateway/version, rail, route, credential set, commission profile, payment link and attempt
  group — none of which WP-17 enumerates.

**Concrete fix:** Add an exact fixture recipe to WP-17 (either an `insert_attempt_fixture()` SQL
helper in `admin_operations/tests.rs` listing every required table/column and the two different
`link_id`s, or instruct `gates/test-env.sh`/WP-17 gate step to seed a minimal fixture migration
before the tests). Remove the "test-server fixture" wording for the scratch test and make the
assertions derive from the inserted rows (`status`, `env`, `fee_bearer`, `settlement_target`,
`provider_source`, `provider_environment`, `attempt_group_id`, link ids). State that the test
must seed inside the test or a per-test transaction and clean up.

---

### R4-MJ-02 — WP-03 `seed-uat` strict DB test (`seed_uat_db.rs`) promises Case B merchant binding that cannot exist on the empty scratch DB

**Category:** A / E
**Severity:** MAJOR — the required strict DB test cannot assert Case B binding as written without
an unspecified fixture; the plan itself says the command emits `CASE_B_MERCHANT_NOT_FOUND` on a
fresh DB.

**Evidence:**
- `design/16-uat-redesign/build/work-packages/WP-03-deploy-credentials.md:86-99`: `seed-uat` resolves
  the Case B merchant from `aml_cases` joined to `payment_attempts` or falls back to canonical
  merchant UUID `10be6c18-…-0000000000e2`; "If neither the case nor the canonical merchant exists
  (for example a fresh DB before the synthetic seed), print `CASE_B_MERCHANT_NOT_FOUND` and exit 0
  without creating that user".
- `WP-03:100-105`: "Add unit tests … add DB test `backend-rs/bins/core-rs/tests/seed_uat_db.rs`
  (strict gate: `REQUIRE_DB_TESTS=1` with unreachable DB fails, unset skips) asserting
  operator/verifier/datalab effective authorities, direct/denied sets, Case B merchant binding and
  no unknown key."
- `WP-03:252-253`: the gate command is `REQUIRE_DB_TESTS=1 cargo test -p core-rs --test seed_uat_db`.
- `gates/test-env.sh:79-108` seeds nothing; so the canonical Case B merchant and AML case are
  absent. A test that calls `seed-uat` against this DB gets 3 staff users and
  `CASE_B_MERCHANT_NOT_FOUND`; asserting "Case B merchant binding" fails unless the test inserts
  merchant + attempt + AML case fixture rows, which WP-03 never specifies.
- `format=json` etc. are not involved here; the file `tests/seed_uat_db.rs` is new (no existing
  fixture helper to reuse).

**Concrete fix:** Specify the DB test fixture explicitly (merchant row, payment attempt/attempt
group/link or direct `aml_cases` row with `subject_type='PAYMENT_ATTEMPT'` and FK-valid rows, plus
the exact expected `role='MERCHANT_ADMIN'`, `merchant_id`, active state and `authorities_map`).
Alternatively define two tests: one on the empty DB asserting the three staff accounts and the
`CASE_B_MERCHANT_NOT_FOUND` fallback (no Case B user), and one with the inserted Case B fixture
asserting the binding; both under `REQUIRE_DB_TESTS=1` with cleanup.

---

### R4-MJ-03 — `ProductClient` writable `admin`/`merchant` identities have no defined credentials, email or deploy env contract

**Category:** A (guesswork), E
**Severity:** MAJOR — the builder cannot implement or test the writable Data Lab client identities
without inventing credentials/mappings; a wrong mapping could use the wrong account/role or fail
gate-03/04 live actions.

**Evidence:**
- `design/16-uat-redesign/build/work-packages/WP-02-datalab-actions.md:22-26` defines only four fixed
  emails (`uat.datalab@pg.dev`, `uat.verifier@pg.dev`, `uat.operator@pg.dev`,
  `uat.caseb.owner@uat.local`) and four password keys (`UAT_DATA_LAB_PASSWORD`,
  `UAT_VERIFIER_PASSWORD`, `UAT_OPERATOR_PASSWORD`, `UAT_CASE_B_OWNER_PASSWORD`).
- `WP-02:36-43` defines `new ProductClient({ identity: "verifier" | "datalab" | "operator" |
  "caseBOwner" | "admin" | "merchant", readOnly?: boolean })` and says "fixed email + password
  for that identity" via `credentials.ts` — but there are no `admin`/`merchant` entries in
  `credentials.ts` or WP-03.
- `WP-02:57-58` says "WP-02 Data Lab actions use writable clients", and the Data Lab actions call
  admin-edge write endpoints (`WP-02:136-177, 201-204`); the deployed local operator-role fixture
  (`uat.datalab@pg.dev`, role `OPERATOR`) and merchant fixture (`uat.caseb.owner@uat.local`, role
  `MERCHANT_ADMIN`) are the only accounts created by `seed-uat` (`WP-03:58-99`), yet nothing says
  whether `admin`/`merchant` identities map to those accounts, to seeded `dev-admin`/`dev-merchant`
  (`dev-admin@payment-gateway.local` etc. in `screens/02:29-30`), or to new env keys.
- `WP-03:106-135` only adds four password refs, four emails and URL/ID keys; no `UAT_ADMIN_*` or
  `UAT_MERCHANT_*` credential keys are defined, and `service_uat::uat_unit`
  (`WP-03:172-187`) renders only the four UAT fixture identities.
- `WP-02:63` lists `operatorGet(path)` alongside per-instance helpers (`adminGet`, `merchantGet`,
  `checkoutGet`) without saying whether `operatorGet` is a method on every client or only the
  operator client (contrast `publicGet`, explicitly "method on every ProductClient instance",
  `WP-02:72-73`).

**Concrete fix:** Add an explicit identity → credentials/base table to WP-02 and WP-03. State
the exact credentials for `admin` and `merchant` (recommended: Data Lab `admin` uses
`datalab` identity/`UAT_DATA_LAB_PASSWORD` against the admin edge; Data Lab `merchant` uses
`caseBOwner` identity/password against the merchant edge, or define `UAT_ADMIN_*`/
`UAT_MERCHANT_*` env + credential files in WP-03 if distinct accounts are required). Specify
which methods each identity instance exposes (especially `operatorGet`), and add gate-11/unit
assertions for the writable-client mapping (no `readOnly` write client used by verifiers).

---

### R4-MJ-04 — WP-08's timeout test fake cannot produce the asserted `MISSING_REQUIRED_OUTPUT: status, provider_reference`; test wording contradicts existing timeout behavior

**Category:** A / C
**Severity:** MAJOR — following WP-08 literally fails the new test assertion; the specified fake
and the expected canonical error belong to two different code paths.

**Evidence:**
- `design/16-uat-redesign/build/work-packages/WP-08-product-poll-race.md:69-81`:
  `submit_timeout_records_unknown_when_a_poll_moves_attempt_to_verifying`, "Configure a flow with
  a `SUBMIT` money HTTP step that times out using the existing test executor fake", assert
  `canonical_error == Some("MISSING_REQUIRED_OUTPUT: status, provider_reference")`, "Keep the
  existing timeout test passing."
- Existing in-memory engine tests use `TestFlow`/`TestEgress` in
  `backend-rs/crates/pg-flow-engine/src/engine.rs:2679-2735`: `TestFlow::get_steps` has arms only
  for `Capture`, `Cancel`, `SettlementFetch` — no `Submit` arm (so `run_confirm`'s
  `run_phase(FlowPhase::Submit, …)` at `engine.rs:962` would get no step); `TestEgress::send`
  always returns `Ok(EgressResponse { status: 200, data: {"status":"PAID"} })`.
- For an actual timeout (`Err(EgressError::timeout())` emitted by `ports.rs:817-825` with message
  `"Gateway request timed out"`), `step.rs:523-543` returns `failed_result(step, &error.message,
  …)`, setting `canonical_error = Some("Gateway request timed out")` — matching the existing
  tests `tests/step_executor.rs:220-238` and `tests/rails.rs:201-225`, not
  `MISSING_REQUIRED_OUTPUT: status, provider_reference`.
- `MISSING_REQUIRED_OUTPUT: <names>` is built only in `step.rs:637-648` when an HTTP response
  is **returned** and `step.outputs` declares required outputs that are absent; a `MovesMoney`
  step becomes `UNKNOWN`. To get both names `status` and `provider_reference`, the step must
  declare both as required outputs and the fake egress must return an HTTP response missing both
  (current `{"status":"PAID"}` contains `status`, so only `provider_reference` would be listed).

**Concrete fix:** Specify the test fake precisely in WP-08: extend `TestFlow` with a `Submit`
arm returning `FlowStep`s with `outputs = [status(required), provider_reference(required)]`, and
have the fake egress return a response missing both (e.g. HTTP 200 JSON `{"unexpected":true}` or
a 504 with empty outputs) so `finish_http` produces `UNKNOWN` and the exact canonical error; OR
if the intent is a true `EgressError::timeout()`, assert `"Gateway request timed out"` and adjust
`data/verifiers.md`/WP-04/WP-08 expectations consistently. Also specify how the fake store
emulates the `ATTEMPT_STATE_CONFLICT` race (which `update_attempt_in_place`/`update_attempt`
method and savepoint behavior) and confirm `TestStore` currently supports it.

---

### R4-MJ-05 — WP-03 keeps `service_uat::deploy`'s `/api/runs` "tracks" loop although the new WP-01 server removes `/api/runs` and the old UAT tables

**Category:** A / C (stale product/deploy contract), E
**Severity:** MAJOR — a kept deploy path calls an endpoint that no longer exists; any configured
`UAT_STUDIO_TRACKS` makes stage 13e fail after a successful deploy.

**Evidence:**
- `design/16-uat-redesign/build/work-packages/WP-03-deploy-credentials.md:225-229` explicitly keeps
  "Stage 13e (existing UAT Studio + mail sink + tracks)", "keep the existing condition and marker
  'uat' … Order: … 13e UAT Studio/mail/tracks".
- `backend-rs/bins/pgctl/src/service_uat.rs:492-528` still runs, for each non-empty
  `config.uat_studio.tracks`, `GET http://127.0.0.1:{port}/api/runs` and
  `POST …/api/runs` with `track_body` (defined at `service_uat.rs:235`; unit test at
  `service_uat.rs:577-579`). This is existing code the WP does not tell the builder to remove.
- WP-01's new server (`design/16-uat-redesign/build/work-packages/WP-01-uat-server-core.md:36-43`)
  defines only `/api/health`, `/api/bootstrap`, `/api/catalog`, `/api/progress*` and static SPA;
  line 34 explicitly says no old `uat_runs`/`step_results` tables are created (the old `uat_runs`
  is what `/api/runs` served).
- `deploy/deploy.local.env:224` currently has `UAT_STUDIO_TRACKS=""`, so the default local run
  hides the bug; any operator setting tracks or a later deployment using them fails stage 13e
  with non-JSON 404/html handled by `checked`, and the remaining `track_body` code/test describe a
  removed API.

**Concrete fix:** In WP-03, instruct removal of the tracks loop and `track_body` (and the
`UatStudioConfig.tracks` consumer/validation if no longer supported) from `service_uat.rs` and
replace with an explicit "tracks are not supported by the v2 UAT server" check/test; update the
WP-03 verification expectation to assert no `/api/runs` call exists. If tracks are still desired,
define their replacement server API in WP-01 first (none exists today).

---

### R4-MJ-06 — Gate-11 static read-only scan never scans `routes/datalab.ts` (or arbitrary process/fs bypasses) and overstates "Data Lab has no direct fetch/SQL"

**Category:** B (gate bypass/loophole), D (gate claim)
**Severity:** MAJOR — the route file that exposes the only mutating UAT endpoints is outside every
current static scan; verifier/Data Lab modules can also reach process/fs APIs not matched by the
scan.

**Evidence:**
- `design/16-uat-redesign/build/work-packages/WP-02-datalab-actions.md:205-211` places the Data Lab
  HTTP routes in `uat-studio/server/routes/datalab.ts` (separate from
  `uat-studio/server/datalab/`).
- `design/16-uat-redesign/build/gates/gate-11-verifier-contract.sh:83-101` scans only
  `uat-studio/server/verifiers/*.ts` + `uat-studio/server/routes/verify.ts` with the `forbidden`
  regex; lines 103-111 scan only `uat-studio/server/datalab/**/*.ts` (`bad_datalab`). Neither scan
  includes `server/routes/datalab.ts` (nor `server/index.ts` or other route files). A handler
  in `routes/datalab.ts` could call `fetch(`, `node:fs`, `bun:sqlite`, `writeFileSync`,
  `Bun.write`, `node:child_process`, etc., and gate-11 still prints "Data Lab has no direct
  fetch/SQL" (`gate-11:129-130`; plan claim `plan.md:450`).
- Even for scanned directories the regexes are denylist-by-literal: `forbidden`
  (`gate-11:85-93`) misses `node:child_process`, `Bun.spawn`, `Bun.write`, `node:fs`,
  `node:http`, `node:net`, dynamic `import(...)`, computed property access beyond exact literal
  `["request"|...]` (e.g. `client["ad"+"minPost"]`), and `readFileSync`; `bad_datalab`
  (`gate-11:105`) only matches `fetch(`, `bun:sqlite`, `node:fs`, `writeFile`, `INSERT INTO`,
  `UPDATE … SET`, `DELETE FROM` — missing `Bun.spawn`, `node:child_process`, `Bun.write`,
  `writeFileSync`, `appendFile`, `execSync`, `new Function`, dynamic import. The runtime
  `readOnly` guard only protects `ProductClient` methods, not direct OS/network primitives.
- The static checks for `routes/verify.ts` (`gate-11:73-81`) also don't require that the file
  imports the verifier registry/engine rather than implementing ad-hoc HTTP logic.

**Concrete fix:** Extend gate-11 to scan `uat-studio/server/routes/datalab.ts` (and assert the
route list in `WP-01`) plus any new server files outside the explicit allowlist
(`product-client.ts`, `credentials.ts`, `store.ts`, verifier helper modules); add
`node:child_process|child_process|Bun\.spawn|Bun\.write|node:fs|node:http|node:net|writeFileSync|appendFile|execSync|dynamic\s+import|import\s*\(` and computed-access checks to both denylists, and forbid `eval`/`new Function`. Keep the runtime `ProductClient` guard as the primary boundary and add a unit test that attempts a verifier write on each client; note that static regexes are defense-in-depth, not a proof.

---

### R4-MJ-07 — Coverage C-63 claims gate-08 validates exact limit strings, but gate-08 only checks shape and gate-09 samples four phrases

**Category:** B (gate loophole), D (coverage honesty)
**Severity:** MAJOR — the documented-limits coverage row can pass while the catalog omits or
paraphrases required limits, contrary to C-63 and R6 honesty claims.

**Evidence:**
- `design/16-uat-redesign/build/coverage-matrix.md:74` (C-63): "gate-08 typed
  `NOTES_CONTENT`/`HOME_CONTENT`/`STATES_CONTENT` exact limit strings; gate-09 `/notes` and
  `/states` rendered checks".
- `design/16-uat-redesign/build/gates/gate-08-content-check.ts:176-203` only validates structural
  fields/non-empty and minimum lengths for `HOME_CONTENT`, `STATES_CONTENT`, `HELP_CONTENT`,
  `NOTES_CONTENT` (for example `notes.sections.length >= 3`, lines non-empty; `states.wording.length >= 20`;
  `home.limits` non-empty; no comparison to the authored limit text in `screens/10`/`screens/01`).
  It does not parse the screen's exact limit list (unlike the verifier/terms/obstacle parsers).
- `design/16-uat-redesign/build/gates/gate-09-browser-check.ts:319-331` checks only three phrases on
  `/states` (`Passed. …`, `NOT VERIFIED. …`, `Money-defect stop rule`) and four tokens on
  `/notes` (`XLSX_PARSER_UNAVAILABLE`, `SERVER_PDF_NOT_CONFIGURED`, `REPORT_SCHEMA_NOT_CONFIRMED`,
  `NOT VERIFIED`); it does not check `/notes` sections/lines or Home limits at all.
- The only exact-limit enforcement left is builder-written `uat-studio/test/l5-catalog.test.ts`
  mentioned in `WP-11:27-35` ("`/notes` contains every honest limit line from Home …"), which is
  not run by gate-08/gate-09 and could be omitted or weakened while both gates pass.

**Concrete fix:** Add normalized exact-copy assertions to gate-08 for the authored
`/notes` sections/lines, the Home limits list, and the `/states` blocks/table from
`screens/10-reset-help-notes.md` and `screens/01-home.md` (the same way gate-08 already parses
`data/verifiers.md`, `data/terms.md`, and screen action blocks). If the gates are intentionally
not to be changed in Phase 3, change C-63/the claim to name the unit test as the enforcement
and require WP-16 to run it.

---

### R4-MJ-08 — Obstacle bullets are authored as flat case-level lists but WPs require distributing them across action blocks with no authored mapping or per-action gate

**Category:** A (unowned copy decision), D
**Severity:** MAJOR — 7 Case A + 7 Case B + 8 A13 bullets (22 total) must appear verbatim inside
individual action blocks; the screens give no mapping, and gate-08 only checks the flattened
aggregate.

**Evidence:**
- Flat authored lists: `screens/03-case-a-walk.md:169-177` ("Obstacles met in Case A", 7 bullets);
  `screens/05-case-b-walk.md:113-121` ("Obstacles met in Case B", 7 bullets);
  `screens/06-a13.md:167-176` ("A13.4 Obstacles and limits met in A13", 8 bullets).
- Requirements without a mapping: `work-packages/WP-09-home-case-a-slice.md:37` (`CASE_A_ACTIONS`
  `obstacles` exact from the case section), `WP-09:48` (A13 all 8 bullets "distributed verbatim
  across the actions"), `work-packages/WP-10-case-b-screens.md:19-20` (Case B all 7 bullets
  verbatim "across the actions").
- Gate behavior: `gates/gate-08-content-check.ts:500-510` `assertObstacles` flattens all
  `a.obstacles` across actions, sorts, and compares to the flattened source bullets; it does not
  require any particular action to carry any particular obstacle. So the builder can put all 7/8
  bullets on one action or spread them arbitrarily, and any UI assertion tied to a step's
  "If not" block has no authored expectation.

**Concrete fix:** Author the per-action obstacle mapping in the screens (e.g. place each bullet
under the step it belongs to, or add an explicit `data/steps.md` mapping table), and make
`assertObstacles` assert per-action membership/order (or state explicitly that the catalog should
render the case-level list once at the case intro and set per-action `obstacles: []` for all
actions; pick one and encode it).

---

## 4. MINOR (material, non-blocking)

### R4-m-01 — `screens/01-home.md` says Home controls include prediction radios + `Show answer`, but WP-09 and `HomeContent` exclude prediction on Home

- `screens/01-home.md:144-150` lists "Links … prediction radios + `Show answer`, `By hand` / `Data Lab (quick)` switches" on Home.
- `work-packages/WP-09-home-case-a-slice.md:110` explicitly says "`Show answer`/prediction not on Home"; `WP-09:25-29` enumerates `HOME_CONTENT` fields with no prediction; `gates/gate-08-content-check.ts:176-185` validates only those fields; gate-09 asserts prediction only on `/case-a`, `/case-b`, `/areas/A13` (`gate-09-browser-check.ts:250-260,272-279,303-315`).
- **Fix:** Correct `screens/01-home.md:146-148` to remove prediction from Home controls (or add prediction to `HomeContent`/gate-08/gate-09 and WP-09 if the owner wants it).

### R4-m-02 — `VerifierSpec`/`PARAMS_BY_CHECK` has no required-vs-optional encoding, while WP-04 requires "missing required param" behavior

- `data/verifiers.md:44-46,53-76` uses `?` on optional params (`linkKey?`) and no `?` on required ones, but `WP-04:58-60` defines `VERIFIER_SPECS` entries `{checkId, params, expected, failedReason, failedFixHint, …}` and `WP-04:68` defines `PARAMS_BY_CHECK: Record<string, string[]>` as just the list of allowed keys; neither carries the required/optional distinction, nor does the frozen `VerifierSpec` in `WP-01:59-60` include a required list. WP-04:86-91 nevertheless requires a missing required param to return 200 FAILED `Missing required parameter: <name>.`.
- **Fix:** Either add `requiredParams: string[]` to `VerifierSpec`/`PARAMS_BY_CHECK` (and gate-08 check it against the non-`?` rows), or state explicitly that the builder must derive `required` by parsing the `?` suffix in the WP-04 table and add a unit test for every check (`case-a-initiate` without `attemptId`, optional `reference` absent).

### R4-m-03 — Gate-09 mutation-control scan is a brittle English negative-label denylist and misses non-button controls / unlabeled buttons

- `gates/gate-09-browser-check.ts:112-139` scans only `button, input[type="submit"], input[type="button"], [role="button"]`; it skips buttons with empty text/`aria-label` (`if (txt) out.push(txt)`), does not inspect `<a href>`, `<form>`, `<select>`, checkbox/radio inputs, or arbitrary clickable elements, and accepts any label not matched by the finite `BANNED_BUTTON_RE`/word list (e.g. "Continue", "Go", or an unlabeled icon button would pass). The English allowlist is exact-string based (`ALLOWED_BUTTONS`), so a legitimate read-only control whose label happens to contain `seed`/`reset`/`run`/`open` etc. (the canonical term `Seed data` in `data/terms.md:178` matches `\bseed\b` at gate-09:134, though it is not currently rendered on a non-Data-Lab screen) would fail falsely if used as a glossary `<button>`.
- `plan.md:168` claims "gate-09 DOM scan on every non-Data-Lab route".
- **Fix:** scan every non-Data-Lab DOM interactive element (`a[href], button, form, [role=button], [role=link], [onclick], input, select`) and require either a positive `data-allowed-control` marker or an explicit allowlist per screen; fail on unlabeled buttons; skip elements tagged `data-term` (or clarify term chips must be `<span role="button">` and add that to the deny/allow logic). At minimum note the gate is best-effort UI hygiene, not a security boundary.

### R4-m-04 — Gate-06 checks only the 7 backend `blueprint.md` files, although WP-14/WP-15 require regenerating and cleaning all 11 (including 4 frontend portals)

- `gates/gate-06-r8-parity.sh:107-120` loops over 7 `backend-rs/bins/*/blueprint.md` files only. The `scan_absent_content` calls at lines 95-98 (`backend-rs`), 122-124 (`docs`), 126-128 (`project-design/parts`) do not scan top-level `admin-front/blueprint.md`, `merchant-front/blueprint.md`, `checkout-front/blueprint.md`, `fake-rails-front/blueprint.md`.
- `work-packages/WP-14-r8-backend-cleanup.md:164-167` and `WP-15:77-84` correctly require all 11 generated blueprints be regenerated/clean.
- **Fix:** add the four frontend blueprint paths to the gate-06 loop (or scan `*/blueprint.md`); keep the generated-file check non-vacuous.

### R4-m-05 — Gate-12/gate-04 evidence acceptance still allows self-authored pass strings; document as a procedural limit or add independent checks

- Gate-12 checks the exact marker line in test stdout (`gates/gate-12-r8-replacements.sh:58-59,117-120`), and `run_one` only requires the test name/exits plus "at least 1 passed and 0 failed/ignored" (`:83-95`). The test body is builder-authored (already noted as m-05 residual in `plan.md:579-580`/`REVIEW.md:175`), so the marker can be printed without the asserted SQL behavior; similarly gate-04's live Case A checks are driven by the builder's UAT verifier/Data Lab code. This is explicitly documented as procedural in the plan for gate-10 (`plan.md:449,579`), but the gate-12/m-05 residual appears only in REVIEW/plan notes, not in `coverage-matrix.md` C-62/C-37 or the WP-16 acceptance text.
- **Fix:** State the m-05 procedural limitation in C-62 (`coverage-matrix.md:73`) and WP-16 alongside gate-10's documented limit; optionally have gate-12 inspect the test body for the required assertions independent of the marker string.

---

## 5. Gate-B readiness summary

| Severity | Count | IDs |
|---|---:|---|
| BLOCKER | 1 | R4-BLK-01 (WP-01 redaction vs gate-02) |
| MAJOR | 8 | R4-MJ-01 (WP-17 fixtures), R4-MJ-02 (WP-03 seed-uat test fixture), R4-MJ-03 (WP-02 admin/merchant credentials), R4-MJ-04 (WP-08 timeout fake), R4-MJ-05 (stale `/api/runs` tracks), R4-MJ-06 (gate-11 scan scope), R4-MJ-07 (C-63 gate-08 overstatement), R4-MJ-08 (obstacle distribution) |
| MINOR | 5 | R4-m-01 (Home prediction), R4-m-02 (required param encoding), R4-m-03 (gate-09 scan), R4-m-04 (gate-06 blueprints), R4-m-05 (m-05 procedural note) |

**Blocking Gate B:** R4-BLK-01 must be fixed in WP-01 before gate-02 can pass. The eight majors
should be closed before Gate B because each either forces the builder to invent unstated behavior
(credentials, fixtures, fake responses, obstacle mapping), leaves a stale deploy API that fails
when configured, or allows a required claim (read-only architecture, C-63 limits) to pass without
the promised check. The five minors can be folded into the same WP edits without changing the
gate matrix.
