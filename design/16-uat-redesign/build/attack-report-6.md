# Attack report 6 — Phase 3 UAT redesign build plan

**Date:** 2026-12-23
**Reviewer:** fresh adversarial review, round 6
**Scope:** self-contained review of `design/16-uat-redesign/build/**` only (plus repository source to
verify product-fix and gate-contract claims). No other `design/16-uat-redesign/**` files were read.
No product/UAT code or other plan files were changed; this report is the only file written.

**Inputs checked:** `attack-report-5.md`, `attack-report-5-fixes.md`, `plan.md`, `IMPLEMENT.md`,
`REVIEW.md`, `questions.md`, `tracker.md`, `coverage-matrix.md`, `work-packages/WP-01`..`WP-17`,
`gates/*`, `screens/00`..`10`, `data/{areas,verifiers,terms,steps,recipes,expected-states}.md`,
and the repository Rust/frontend/deploy sources cited below.

**Verdict: NO BLOCKERS OR MAJORS.** All six round-5 findings are verified fixed against the
current files and product source. No remaining contradiction prevents a compliant Phase 4 build
from passing gates 01–09, 11–12, and no gate can be satisfied without the required live work.
Phase 3 deliverables are complete and self-contained enough for Gate B.

---

## 1. Round-5 findings — verified fixed

All references are relative to `design/16-uat-redesign/build/` except product paths.

- **R5-BLK-01 fixed:** `gates/gate-09-browser-check.ts:112-120,155-160,173-205,328-335,366-370`
  now allows labelled `input[type=text]` only inside `[data-verify-card]`, allowlists the
  `By hand` / `Data Lab (quick)` / `Use last lookup` switch controls, rejects `Use last lookup`
  outside `[data-verify-card]`, and removes the old blanket `data-allowed-control` escape.
  `screens/00-controls-and-copy.md` (`verify-card` / switch contract) and
  `work-packages/WP-09-home-case-a-slice.md` / `WP-10` match. The helper parses under
  `bun build` and the Data Lab route exemption is unchanged.
- **R5-BLK-02 fixed:** `data/steps.md:9-17` is the single canonical title/wallName rule (Home H1
  and 18 area titles); `data/areas.md:30-391` headings strip their editorial parentheticals
  cleanly. `gates/gate-08-content-check.ts:142-167,593-616,812-821` compares all 18 area
  `title`/`wallName` values and the Home H1 to `steps.md`; I re-derived all 42 `data/steps.md`
  titles against the `gate-09` ROUTES H1 list and all 18 `areas.md` headings against
  `area-A01..A18` — all match exactly.
- **R5-MJ-01 fixed:** `work-packages/WP-01-uat-server-core.md:36,46` defines
  `resolveDbPath(explicit)` priority (`explicit` → `UAT_DB_PATH` → `/var/lib/pg-uat/uat-studio.sqlite`),
  `/api/health.dbPath`, and tests; `gates/gate-01-server-contract.sh:23-25,75-81` checks the
  static markers and the live resolved `dbPath` against the deployed `UAT_DB_PATH`.
- **R5-MJ-02 fixed:** `work-packages/WP-06-product-checkout-return-otp.md:29-88,155-169` defines
  the shared `checkout_front_base_url(config, plan)` in `pg-deploy-plan/src/service_env.rs`
  (explicit override → public host under TLS/staging/production → local loopback fallback
  `http://127.0.0.1:8083`), replaces the private `commands_local.rs` helper, and updates
  `deploy/deploy.env.example`. `gates/gate-05-product-fixes.sh:25-35,95-96,207-215` checks the
  source markers, runs both named regression tests, and asserts the live 302 `Location` starts
  with `http://127.0.0.1:8083/pay/status?attempt_token=…&reference=…`. Product source
  `backend-rs/bins/checkout-edge/src/service.rs:1066-1084` already emits `attempt_token` before
  `reference`; `deploy/deploy.local.env` has `CHECKOUT_HTTP_PORT=8083`, `CHECKOUT_SSL=false`,
  `CHECKOUT_DOMAIN=checkout.pg.lan`.
- **R5-MJ-03 fixed:** `work-packages/WP-03-deploy-credentials.md:344-364` builds the negative
  needles via `concat!("/api/", "runs")` and `concat!("track", "_body")`, so the whole-file
  `require_grep` in `gates/gate-03-datalab-live.sh` passes for a compliant `service_uat.rs` and
  still fails on the current stale file.
- **R5-MJ-04 fixed:** the canonical preflight `detail` templates are identical across
  `screens/08-data-lab.md:76-81,129`, `work-packages/WP-02-datalab-actions.md:120-140`,
  `gates/gate-03-datalab-live.sh`, and `gates/gate-09-browser-check.ts` (the latter asserts the
  rendered detail verbatim on the live Data Lab failure paths).

---

## 2. Round-6 re-verification (no new blockers or majors)

- **Category A (builder guesswork):** WP-01..WP-17 now pin file paths, exported names,
  signatures, request/response shapes, ordering, stage numbers, stop rules, and test commands.
  Cross-checked WP-06/WP-08/WP-17 fixtures and expected values against the current Rust source
  (`checkout-edge/src/service.rs`, `pg-deploy-plan/src/service_env.rs`,
  `pg-flow-engine/src/{engine,step}.rs`, `core-rs/src/routes/{admin_aml,admin_operations,
  checkout,sandbox,merchant}/**`, `db/schema-snapshot.sql`). Product assertions in
  `data/verifiers.md` (including `case-b-merchant-row` fields `status`/`substatus`/`customerLabel`/
  `merchantId` and confidential-key absence) match the current merchant payments projection
  (`core-rs/src/routes/merchant/commerce.rs:1139-1181` and `ATTEMPT_FIELDS` in
  `merchant.rs:627+`).
- **Category B (gate bypass):** gate scripts require live product effects, non-zero real
  evidence, and strict DB helpers (`REQUIRE_DB_TESTS=1`), not file-presence alone:
  gate-03 executes prepare/reset actions and checks live Sandbox effects and logs; gate-04
  exercises all 40 verifiers live plus the Case A Actions 1–7 chain and negative probes; gate-05
  runs live product targets and source checks for WP-05..WP-08/WP-17; gate-07/gate-09 run the
  real build, unit tests and Chromium assertions including the `?format=json` return path; gate-11
  statically enforces the fixed verifier/ProductClient contract; gate-12 enforces structured
  outbox markers and Rust replacement tests. All 12 shell gates pass `bash -n`; embedded Python
  compiles; gate-08/gate-09 TS helpers parse under `bun build`.
- **Category C (product claims):** re-checked the source claims for WP-05 (AML detail/search),
  WP-06 (checkout return redirect/JSON, status page, OTP initial field/reference), WP-07 (Fake
  Rails `/ready` and Nginx vhost), WP-08 (poll-race `VERIFYING → UNKNOWN`, Fake Rails
  `timeout_hang_ms` 20 s vs 30 s step timeout, `MISSING_REQUIRED_OUTPUT` formatting), WP-17
  (attempt detail enum casts, attempt-group success counter, `/transactions?linkId`), and WP-14
  (`apply_attempt_read_model_deltas`, `SERVER_PDF_NOT_CONFIGURED` real-handler tests). Each cites
  the existing file/function with accurate behaviour and has named DB/source tests.
- **Category D (coverage):** `coverage-matrix.md` has 64 rows x 7 cells with real gate refs and
  no `?` placeholders; every R1–R9, I1–I8, Data Lab root cause, the 18 areas/A13 and Arabic
  chrome/R8 boundary are assigned an owner and a gate or Phase 4 test. The R8 boundary matches
  the recorded decision (delete TS-to-Rust parity UI/docs/tests/scripts, keep real money/backup/
  storage parity, frozen golden fixtures and append-only historical TRACKER rows).
- **Category E (Phase 3 deliverables):** `plan.md`, `IMPLEMENT.md`, `REVIEW.md`, `questions.md`,
  `coverage-matrix.md`, `tracker.md`, 17 work packages, 12 gates, 11 screen specs and 6 data files
  are present, cross-referenced and consistent. `tracker.md` records the five prior remediation
  rounds, the unmodified-tree gate results, and Phase 4 evidence/owner-checkpoint sections.

---

## 3. Non-blocking observations (not findings; no action required for Gate B)

These are wording/documentation polish only and do not block a compliant Phase 4 build or gate
pass:

- `tracker.md:114-615` embeds the original attack-2 raw gate logs under a header that says
  "after attack-report-2 gate revisions"; the later rerun sections at `tracker.md:616-676`
  supersede them with attack-3/4/5 counts. A reader should use the latest rerun section, but the
  logs are explicitly dated and do not define any gate contract.
- `work-packages/WP-06-product-checkout-return-otp.md:49-54` calls step 3 the "planned checkout
  service listener" and names `pg-checkout-back` for `host_addr`; the port comes from
  `checkout.http_port`/`nginx_port` ("same scheme/port omission rule"), and the same page's
  expected result and tests explicitly require `http://127.0.0.1:8083`. The parenthetical only
  sources `host_addr` from the planned service, so no ambiguity survives the explicit assertions.
- `work-packages/WP-02-datalab-actions.md:126` reads the fallback `<reason>` from
  `fakeRails.reason`, while the current Sandbox overview failure object emits
  `fakeRails.message` (`backend-rs/bins/core-rs/src/routes/sandbox/admin.rs:173`); the WP-02
  `blocked` fallback is explicit and matches the authored template, so failure copy still
  renders and gates pass. Using `message` (then `blocked`) would be slightly more informative.
- `coverage-matrix.md:53` (C-42) cites "gate-07/gate-12 tests" for Sandbox isolation; the
  stronger live proofs are in gate-03 (prepare/reset) and gate-04 (`case-a-ready`), which are
  also cited in the same cell. No coverage gap.
