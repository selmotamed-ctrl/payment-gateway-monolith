# Phase 5 independent review — UAT redesign (The Part Wall / L5)

**Reviewer:** fresh independent Phase 5 reviewer session (did not build the UAT).
**Date:** 2026-12-23.
**Protocol:** `design/16-uat-redesign/build/REVIEW.md` §6 (binding) and `design/16-uat-redesign/final-plan.md` Phase 5.
**Writes:** only `design/16-uat-redesign/build/reviews/phase5-review.md`. No product/UAT code, plan, screen, data,
coverage, gate, tracker, question or reader-evidence file was modified. Scratch test evidence is under
`/tmp/opencode/phase5-review/` (not in the repository).

## 0. Verdict

**FAIL — Phase 5 is not approved; repeat after the new work packages in §10.**

- **Gates 01–12:** 10 pass, **2 fail** — `gate-06` (80 passed / 1 failed: `project-design check.ts` reports the
  new Phase 5 evidence files are not mapped in `design-source-map.md`) and `gate-08` (11 passed / 1 failed:
  the owner's new `questions.md:382` note contains the literal `TBD|TODO`, which triggers gate-08's own
  placeholder scan). Per REVIEW §6.3 a gate failure is a failure.
- **Regression:** fmt and clippy pass; UAT 76 tests pass; all four portals type-check/unit/build pass; UI gates
  pass; project-design `build --check` passes; `git diff --check` passes. The serial Rust workspace suite has
  **5,940 passed / 1 failed / 10 ignored**: the single failure is environment-only
  (`merchant_export_counts_once_across_pages` requires `pg_stat_statements` in
  `shared_preload_libraries`, which `gates/test-env.sh setup` does not enable). `project-design check.ts`
  fails for unmapped Phase 5 evidence. Root Vitest initially failed one load-sensitive timing test under
  concurrent Cargo load and passed 695/695 when rerun alone.
- **Do-it evidence:** two fresh AI readers were truthfully isolated and their raw verification rows match the
  UAT SQLite exactly (9/9 and 16/16), but the reader evidence does not cover all 18 areas or the reset-progress
  action, and both readers logged real text/UI mismatches and guesses. The strict §4.8 do-it pass ("zero guesses,
  correct answers, no mismatch") is not met.
- **Data Lab:** independently exercised live; all three actions, preflight, typed phrases, repeat/reset,
  read-only verifier, redaction, second-session isolation, CSRF/origin and host refusal pass. R7 itself is PASS.
- **Coverage:** 64 rows, 7 non-empty cells each, no ghost verifier ids, all 40 verifiers pass live; but 11 rows
  contain stale/non-existent code-location paths (false claims), so the coverage evidence is not yet truthful.
- **Requirement verdicts:** R1 PASS, **R2 FAIL**, **R3 FAIL**, R4 PASS, R5 PASS, **R6 FAIL**, R7 PASS, R8 PASS
  (removal criterion; gate-06 red separately), R9 PASS; I1 FAIL, I2 PASS, I3 PASS, **I4 FAIL**, I5 PASS,
  I6 PASS, I7 PASS, I8 PASS.

## 1. Gate execution (all 12 rerun live, local test server only)

Commands were run from the repository root; gates 04–12 with `source /tmp/opencode/uat-test-env/env.sh` where
needed. Full logs: `/tmp/opencode/phase5-review/gates/<script>.log`.

| Gate | Result | Exact summary | Failure cause (evidence) |
| :--- | :--- | :--- | :--- |
| `gate-01-server-contract.sh` | **PASS** (exit 0) | `GATE PASSED (44 checks)` | — |
| `gate-02-security-redaction.sh` | **PASS** (exit 0) | `GATE PASSED (20 checks)` | — |
| `gate-03-datalab-live.sh` | **PASS** (exit 0) | `GATE PASSED (25 checks)` | — |
| `gate-04-verifiers-live.sh` | **PASS** (exit 0) | `GATE PASSED (73 checks)` | all 40 verifiers + full live Case A Actions 1–7 + healthy scenario |
| `gate-05-product-fixes.sh` | **PASS** (exit 0) | `GATE PASSED (42 checks)` | — |
| `gate-06-r8-parity.sh` | **FAIL** (exit 1) | `GATE FAILED (1 failed, 80 passed)` | `bun scripts/project-design/check.ts` → `design source not mapped: design/16-uat-redesign/phase5-evidence/reader-a.md` and `reader-b.md` (project-design check scans every `design/**/*.md`; new evidence is post-WP-15). Confirmed after writing this review: check.ts now also reports `design/16-uat-redesign/build/reviews/phase5-review.md` as a third unmapped file. |
| `gate-07-uat-build-tests.sh` | **PASS** (exit 0) | `GATE PASSED (67 checks)` | — |
| `gate-08-content-conformance.sh` | **FAIL** (exit 1) | `GATE FAILED (1 failed, 11 passed)`; inner content helper: `CONTENT CHECK PASSED` | Placeholder scan (`gate-08-content-conformance.sh:70`, regex `TBD|TODO|as needed|similar to|to be determined`) matches `design/16-uat-redesign/build/questions.md:382` (the text `TBD|TODO|placeholder`). This owner-revision note itself breaks the gate. |
| `gate-09-browser.sh` | **PASS** (exit 0) | `BROWSER CHECK PASSED`; `GATE PASSED (1 checks)` (21 PASS lines incl. wrapper) | — |
| `gate-10-doit-evidence.sh` | **PASS** (exit 0) | `GATE PASSED (35 checks)` | Ran with `UAT_STUDIO_SQLITE=/tmp/opencode/uat-sqlite-snapshot/uat-studio.sqlite` |
| `gate-11-verifier-contract.sh` | **PASS** (exit 0) | `GATE PASSED (29 checks)` | — |
| `gate-12-r8-replacements.sh` | **PASS** (exit 0) | `GATE PASSED (44 checks)` | — |

Live environment verified: `/api/health` HTTP 200, `version:"2.0.0"`, `schemaVersion:2`,
`dbPath:"/var/lib/pg-uat/uat-studio.sqlite"`, summary `42/18/18/3/40`; deployed UAT release
`/opt/pg-uat/releases/v0.1.0-a24e40dd`; `git diff a24e40dd..HEAD -- uat-studio backend-rs admin-front merchant-front
checkout-front fake-rails-front deploy` is empty (deployed code matches current source for those trees). All nine
services (`pg-uat-studio`, `pg-core-back`, `pg-core-sandbox`, `pg-admin-back`, `pg-merchant-back`, `pg-checkout-back`,
`pg-fake-rails-back`, `pg-object-storage-daemon`, `pg-backup-daemon`) are active.

## 2. Diff against approved Gate B commit `b296e9597d146bf05ca3899b0ded8287d55f546b`

Only five files changed in the protected set (`plan.md`, `screens/**`, `data/**`, `coverage-matrix.md`, `gates/**`):
`plan.md`, `screens/**` and `coverage-matrix.md` are byte-identical to Gate B.

| File | Change | Authorized record |
| :--- | :--- | :--- |
| `data/verifiers.md` | Verifier session gains 14th read-only authority `compliance:read`; `case-a-replay` uses `/admin/sandbox/mirror/transactions?linkId=` instead of Live `/transactions`; `case-a-bank-approve` treats `held_amount_lyd` as display-only on PAID. | `questions.md` §4 (WP-04 `area-a03-merchants` owner reconciliation 2026-12-23; WP-17 owner reconciliation 2026-12-23) and `tracker.md`. |
| `gates/gate-01-server-contract.sh` | Save `UAT_CSRF_A` before the second-session probe and restore `UAT_CSRF` afterwards. | `questions.md` §4 WP-03 owner-approved gate-01 CSRF-restore fix. |
| `gates/gate-04-verifiers-live.sh` | Live link-list assertion calls `/api/v1/admin/sandbox/mirror/transactions?linkId=` and wording updated. | `questions.md` §4 WP-17 owner reconciliation. |
| `gates/gate-08-content-check.ts` | `sections.length === caseA` → `sections.length === caseA.length`. (The other two comparisons already used `.length` at Gate B.) | `questions.md` §4 WP-09 owner resolution. |
| `gates/gate-10-doit-evidence.sh` | Placeholder regex narrowed from including `PENDING` to `TBD|TODO|placeholder`. | `questions.md` §4 Phase 5 owner revision. |

Every change is recorded in `questions.md`/`tracker.md` as an owner-approved revision; **no unauthorized
plan/screen/data/gate change found**. `REVIEW.md` §6 and the questions entries were added by owner revision
commits `48b18fbe` and `498ecf3e`.

## 3. Commit / file-list audit (`b296e959..HEAD` = 19 commits)

`git log --oneline b296e959..HEAD` (newest first): `498ecf3e` docs owner revision, `48b18fbe` docs owner
revision, `82cff6d0` WP-16 tests/config/deploy/tracker, `a24e40dd` WP-15 docs/project-design/blueprints,
`6968ffea` WP-14 R8 backend cleanup + Rust replacements, `ca0118ba` WP-13 R8 UAT cleanup, `9468d202` WP-12
Arabic/RTL, `f3dc320a` WP-11 shared controls, `8335fcd9` WP-10 Case B, `23880d7e` WP-09 Home/Case A/Data Lab UI,
`de2cdfe1` WP-17 attempt projection/group counter/link filter, `bd32507f` WP-08 poll race, `ec7bae08` WP-07
Fake Rails `/ready`, `1c3191ec` WP-06 checkout return/OTP/base URL, `150b1949` WP-05 AML detail/search,
`ba278dac` WP-04 verifiers, `b9141500` WP-03 deploy credentials/seed-uat, `9fd568b3` WP-02 Data Lab server
actions, `9366cbed` WP-01 server core.

Findings:
- All 17 package commits match their package scopes; required files exist (UAT server/catalog/web modules,
  Data Lab server actions/preflight, credentials/product client, 40-verifier registry tests, Rust product
  tests, R8 replacement tests `route_contract.rs`, `planner_expected_plan.rs`, `resolver_contract.rs`,
  `spec_hash_contract.rs`, `schema_issue_contract.rs`, `transcript_golden.rs`, `outbox_read_model_pg.rs`,
  SERVER_PDF 501 tests, WP-16 unit/e2e tests/config/CI).
- Owner-reconciled edits inside WP commits are all recorded in `questions.md` §4: WP-03 (`gate-01`, same WP-03
  commit), WP-04 (`data/verifiers.md` `compliance:read`, core `cli/admin.rs`/tests), WP-09 (`gate-08` `.length`
  and temporary UI files), WP-17 (`gate-04`, `data/verifiers.md`, UAT `case-a.ts` + test), WP-08 (held-attempt
  poll guard + fixture reset). No unauthorized protected-file edits.
- Minor scope note (no final effect): WP-09 commit `23880d7e` added `uat-studio/web/src/api.legacy.ts` (1003
  lines, not named in WP-09) and a 3-line `/favicon.ico` 204 handler in `server/index.ts`; WP-13 deleted
  `api.legacy.ts`. Final tree has neither the legacy file nor parity content.
- WP-15 correctly deleted `design/14-rust-port/**`, regenerated all 11 blueprints and project-design outputs;
  WP-16 changed only tests/CI/README/inventory/tracker; owner revisions changed only protocol/questions/gate-10.

## 4. Full regression results

Logs: `/tmp/opencode/phase5-review/{backend-regression,uat-regression,root-vitest,root-vitest-rerun,frontends-regression,ui-docs}.log`.

| Check | Command / scope | Result |
| :--- | :--- | :--- |
| Rust format | `cd backend-rs && cargo fmt --all --check` | exit 0 |
| Rust clippy | `cargo clippy --workspace --all-targets -- -D warnings` | exit 0 |
| Rust tests (serial, scratch PG18+Redis) | `source /tmp/opencode/uat-test-env/env.sh && cargo test --workspace --no-fail-fast -- --test-threads=1` | exit 101: **183 summaries — 5,940 passed, 1 failed, 10 ignored** |
| UAT build / typecheck / tests | `cd uat-studio && bun run build && bun run typecheck && bun test` | build exit 0; typecheck exit 0; **76 pass / 0 fail / 5,784 expect() / 6 files** |
| Root Vitest | `cd tests && bun run test:unit` (first run concurrent with cargo; rerun alone) | First: 1 failed / 694 passed (62/63 files) — `guide-search.test.ts` index build 5444.3 ms vs <3000 ms threshold under CPU contention. Rerun alone: **63 files / 695 tests pass**, exit 0. |
| Admin portal | type-check, test:unit, build | exit 0; 3 bun content + 15 Vitest files / 71 tests; build OK |
| Merchant portal | type-check, test:unit, build | exit 0; 23 content tests; build OK |
| Checkout portal | type-check, build | exit 0 |
| Fake Rails portal | type-check, test:unit, build | exit 0; 26 unit tests; build OK |
| UI governance | `bun run ui:audit && bun run ui:icons:check && bun run ui:typecheck && bun run ui:test` | all exit 0; audit 0 violations (467 sources, 302 icons); icons current; `ui:test` 29 files / 459 tests |
| Project design | `bun scripts/project-design/build.ts --check`; `bun scripts/project-design/check.ts` | build --check exit 0; **check.ts exit 1** — unmapped `design/16-uat-redesign/phase5-evidence/reader-a.md`, `reader-b.md` (and this review file once created) |
| Clarity / contracts | `bun scripts/overhaul-guide-and-academy-clarity.ts --check`; `bun scripts/provider-contracts/build.ts --check` | both exit 0 (20 manifests / 321 files current) |
| Whitespace | `git diff --check` | exit 0 |

**Rust failure (environment-only, but bootstrap defect):** `core-rs` lib test
`routes::admin_merchant360::db_tests::merchant_export_counts_once_across_pages` (1,404 passed / 1 failed /
1 ignored in that binary) panics at `backend-rs/bins/core-rs/src/routes/admin_merchant360/db_tests.rs:828`:
`reset stats: error returned from database: pg_stat_statements must be loaded via "shared_preload_libraries"`.
`psql` confirms the scratch cluster has `shared_preload_libraries = ''` while extension `pg_stat_statements`
exists (created by migration `20261103180000_storage_hardening`; `db_tests.rs:781` tests only `pg_extension`).
WP-16's tracker says it passed by manually adding `shared_preload_libraries=pg_stat_statements` to a fresh
scratch env; `gates/test-env.sh setup` does not do this, so the documented regression is not reproducible
out of the box. Ignored (10): 2 manual backup PITR labs, 1 `live_introspection_covers_every_prisma_model`,
and 7 doc-snippet ignores (all expected/documented).

## 5. Do-it evidence audit and reader issue triage

### 5.1 Evidence authenticity and coverage

- `design/16-uat-redesign/phase5-evidence/reader-a.md` and `reader-b.md` truthfully identify themselves as
  fresh isolated AI readers (no human disguise), carry facilitator attestation, distinct session ids
  (`f8f3f383-51b5-4a12-ad56-1c7b810e71fe`, `7c3d9f4a-6aa2-4163-8aef-2afc0723fbdb`), captured-at timestamps,
  deleted-step observations, by-hand/Data-Lab/teach-back/failures/verifier results/no-secrets fields.
- `reader-a.verifications.json`: 9 entries, all PASSED, **9/9 exact matches** to
  `uat_verification_logs (session, check_id, status, created_at)` in the readable snapshot SQLite.
  `reader-b.verifications.json`: 16 entries (15 PASSED + 1 NOT_VERIFIED), **16/16 exact matches**.
  Secret-pattern scan of all four evidence files: 0 hits. `gate-10` passes 35/35.
- **Coverage gap (fails §6.5):** UAT progress rows show Reader A visited 16 screens: Home, Case A prep + 7
  steps, Data Lab + prepare/reset actions, states/help/notes/reset — **no Case B, no A13, no area pages**.
  Reader B visited 19 screens: Home, Case B prep + 5 steps, Data Lab + find-case-b, A13, A05/A06/A09/A11,
  `/areas` index, states/help/notes/reset — **no Case A, and only 5 of 18 area pages**. Neither reader pressed
  the `/reset` "Reset my progress" action (both visited `/reset` and recorded reading only). `reader-a.md`
  explicitly lists Case B and reset as not exercised; `reader-b.md` says Case A is covered by reader-a.
  Combined evidence still does not cover all 18 areas or the reset action, and Case A/Case B were split
  across readers rather than each fresh reader walking both cases. Teach-back prose was provided for each
  case; deleted-step validity is proven in `round-3/reviews/review-2.md` (Phase 5 protocol accepts that).

### 5.2 Reader-reported issues verified live

Live inspection logs: `/tmp/opencode/phase5-review/{uat-live-inspect,admin-live-inspect}.txt` (Playwright,
read-only except normal admin/merchant sign-in; no secrets written).

| Reader issue | Live/source verification | Classification | Requirement / WP |
| :--- | :--- | :--- | :--- |
| Merchant `/portal/dashboard` shows "Something went wrong / unexpected error occurred" after dev-merchant login; `GET /api/v1/merchant/stats/overview?period=last_30d&currency=LYD` 403. | Reproduced live: dev-merchant login lands on `/portal/dashboard`, shows error, network `403 /api/v1/merchant/stats/overview`; code `backend-rs/bins/core-rs/src/routes/merchant/wallets.rs:794-800` denies app-scoped users (`APP_SCOPE_RESTRICTED`); dev merchant is app-scoped by default (`cli/admin.rs:992-998`). Sandbox menus still load. | **Major product/seed UX defect** (first landing page errors; not blocking Sandbox nav) | I1/R3 → WP-21 |
| `/case-a` (and `/case-b`) Data Lab (quick) says `Preflight (optional)` and `Enter nothing`, while action page requires passing preflight and typing `PREPARE CASE A` / `RESET CASE A`; "and the exact list:" ends with no immediate list. | Live DOM confirms exact text in `#prep-quick`; the 3-item list exists only later under `Data Lab just did these for you:` (so not literally absent, but misplaced/misleading). Catalog `caseA.ts:295-297`, `caseB.ts:108-110`; views render static past-tense list before any run (`caseA.ts:139`, `caseB.ts:183-186`). | **Major UAT copy/UI defect** (contradicts action page; fails §4.4/quick path; causes guesses) | R3/I4 → WP-20 |
| Admin `/sandbox/mirror/transactions` row provider badge says `Live plane` on Sandbox page. | Source `admin-front/src/pages/transactions/index.tsx:280` hardcodes `executionPlane="LIVE"`; router maps `/sandbox/mirror/transactions` to that same page with `meta.sandboxMirror: true` (`router/index.ts:123-126`). | **Major product UI defect** (misrepresents plane) | R3/I1 → WP-21 |
| `case-a-resolved` PASSED but observed line includes residual `canonicalError=MISSING_REQUIRED_OUTPUT: status, provider_reference` alongside `SUCCEEDED`. | Source `finalize.rs` success patch sets `clear_substatus: true` but never clears `canonical_error`; API `attempts.rs:643` exposes it; Admin UI does not render it; verifier ignores it (`case-a.ts:762-768`). | **Minor product data hygiene / confusing observation** (no money defect; no UI claim contradicted) | optional cleanup → WP-21 |
| Glossary breaks emails/URLs/paths: `dev-admin@payment-gateway.local` renders as `dev-admin@payment-<button data-term="Gateway">gateway (definition)</button>.local`; `/aml/cases` path chipped. | Live `/case-b/1` DOM confirms broken email; `catalog/l5/gloss.ts` matches terms at ASCII-letter/digit boundaries only, so `-`, `.`, `/`, `@` permit matches inside identifiers; `dev-admin@` text is split and definition injected. | **Major/blocking UAT UI defect** (corrupts exact values/instructions across screens) | R2/I1 → WP-19 |
| `/case-b/0` says merchant portal has "no Sandbox menu"; owning merchant dashboard shows Sandbox Studio and Sandbox Live Mirror. | Live dev-merchant page shows both sections; `merchant-front/src/layouts/sections.tsx:172` renders Sandbox Studio when `isSandboxEnabled()` and authorities match; owning merchant has same `MERCHANT_ADMIN` role. `caseB.ts:144` / `screens/05:17` false. | **Major UAT copy defect** (false fact in required step) | R3/I1 → WP-20 |
| B1 (and B4) says Review drawer shows `confidential: true` and a reviewer notes field; API keys exist but UI renders neither labeled field. | Live admin drawer opened for `AML-00021565`: sections Case context/Investigation context/Confidential evidence present; trigger reason appears in drawer subtitle; regex for `confidential: true` and `Reviewer notes` both false. `admin-front/src/pages/aml/cases/index.tsx` has `reviewerNotes` only in types, never rendered. | **Major UAT/UI mismatch** (or missing product fields; required B1/B4 observation false) | R3 → WP-20 (owner decision: render fields in product UI, preferred, or correct screens/catalog) |
| A13 Action 1 says page summary shows vault mode `REMOTE_MTLS`; page shows `Storage mode: Healthy / Shared mTLS daemon`. | Live `/system/object-storage`: has `Storage mode`, `Shared mTLS daemon`, **no literal `REMOTE_MTLS`**; API `health.mode` is `"REMOTE_MTLS"`; `admin-front/src/pages/system/object-storage/index.tsx:421-422` maps it to `Shared mTLS daemon`; `screens/06:54` / `a13.ts:24` claim literal REMOTE_MTLS. | **Major UAT copy mismatch** (A13 expected observation not visible) | R3 → WP-20 |
| A11 (and A05) static snapshot counts stale: A11 says 1,176 cases / 417 open; verifier observed 1,529 / 438; A05 says about 14,915 vs observed 14,916. | Live `/areas/A11` text contains `1,176` and no point-in-time/snapshot caveat; verifier `area-a11-operator-cases` observed `total=1529 open=438`; A05 text has "about ... seeded snapshot" (14,915) but live verifier total=14,916. | **Minor/medium UAT copy drift** (marked snapshot on A05, not A11; logged mismatch) | R3 → WP-20 |
| Failed scheduled delta rows are not on page 1 of Admin `/system/backups` Scheduled backups; A13 Actions 3–4 say find newest scheduled delta row. | Live default Scheduled backups page shows only `Full` rows (`Failed`/`Delta` false in section; `Passed` rows); typing `delta` in the search box reveals 2 `Failed` rows with the exact `summarize_wal` text. Backend `admin_extras/backups.rs:170` returns 30 runs ordered `started_at DESC`; frontend `backups/index.tsx:957` shows 10 per page. | **Major UAT copy/step omission** (required A13 delta step cannot be followed without guessing a search) | R3 → WP-20 |
| Data Lab (quick) tab selection resets to By hand on reload. | Not persisted by design; plan §1 says "By hand opens first"; no persistence requirement. | **Harmless observation** (no defect) | — |
| Home/notes minor copy (`/notes` purpose begins lowercase `records what...`; wall metaphors guessed before Help). | `notes.ts:6` purpose starts lowercase; reader B guessed metaphors before Help; missing key technical terms logged by reader A (`OTP_PULL`, phase names, `TIMEOUT_HANG_ABOVE_STEP_TTL`, GL account names). | **Minor copy / term-coverage gaps** | R2/I1 → WP-20 |

## 6. Coverage-matrix audit (64 rows)

- Structural: 64 rows `C-01..C-64`, 7 non-empty cells each, no duplicates/extra ids; verifier tokens in the
  matrix all resolve to real IDs (40 IDs in catalog/registry); gate-04 ran all 40 live verifiers (73/73).
  Gate-08 inner `CONTENT CHECK PASSED`.
- **False code-location claims (stale/non-existent files):** 11 rows point at paths that do not exist in
  the Rust tree (left over from TypeScript-era names/old layout):
  - C-08 `admin_writes/join_requests.rs` (actual join-request/onboarding routes are under
    `core-rs/src/routes/admin_operations/onboarding.rs`; `join_request_expiry.rs` and `deadline.rs` exist).
  - C-09 `admin_writes/kyb.rs` (actual KYB routes under `admin_operations/onboarding.rs` / admin writes; no
    `admin_writes/kyb.rs`).
  - C-16 `pg-workers/src/remaining_workers/expiry.rs` (actual `pg-workers/src/expiry.rs`; remaining worker
    has `expiry_housekeeping.rs`).
  - C-22 `pg-workers/src/platform_workers/checkpoint.rs` (actual `pg-workers/src/checkpoint.rs`).
  - C-24 `core-rs/src/routes/admin_cashouts.rs` (actual `admin_operations/finance.rs`).
  - C-25 `admin_adjustments.rs` (actual `admin_operations/finance.rs`; evidence cell also says
    "described from source + full suite" with no named test — weak).
  - C-26 `admin_disputes.rs` (actual `admin_operations/disputes.rs`).
  - C-27 `admin_reconciliation.rs` (actual `admin_operations/reconciliation.rs`).
  - C-36 `test/report_transcripts.rs` (actual `backend-rs/bins/core-rs/tests/report_transcripts.rs`).
  - C-53 `core-rs/src/engine/academy/*` (actual `backend-rs/crates/pg-domain-academy/src/*`,
    `routes/admin_academy*`, `routes/checkout/academy.rs`).
  - C-61 `pg-workers/src/backup_monitor*` (actual `pg-workers/src/monitor_checks.rs`).
- Additional evidence weakness: C-18's named test `transaction_list_filters_by_link_id` exercises the Live
  `/internal/admin/transactions` route, while gate-04's live link check (after owner revision) uses
  `/sandbox/mirror/transactions`; the row's wording should make that distinction explicit. Many cells rely on
  generic "full suite (WP-16, not a gate)" citations; those tests do exist in the workspace but individual
  named-test evidence is stronger. (No ghost verifier id; no blank cell.)
- All 40 live verifiers currently PASS/NOT_VERIFIED with concrete observed/expected/evidence (gate-04 log).

## 7. Data Lab live evidence (independent reviewer exercise)

Script: `/tmp/opencode/phase5-review/datalab_live.py`; log: `/tmp/opencode/phase5-review/datalab-live.txt`.
Two fresh UAT sessions were bootstrapped; the live server was exercised against the real local stack.
Before state: `datalab-case-a-ready` BLOCKED (`No prepared link from prepare-case-a exists in this session.`).
Mutation state recorded as link-key prefixes/workspace counts/scenario values only; no tokens/passwords printed.

- `GET /api/datalab/actions`: exactly `prepare-case-a`, `reset-case-a`, `find-case-b`; confirmation phrases
  `PREPARE CASE A` / `RESET CASE A` / `null` (read-only).
- Second-session isolation: Session B `run prepare-case-a` with phrase before its own preflight → HTTP 400
  `PREFLIGHT_REQUIRED`; after Session A's passing preflight, Session B still → 400 `PREFLIGHT_REQUIRED`.
- Preflight: prepare 200 `ok:true`, all 5 checks true (`CREDENTIALS_PRESENT`, `ADMIN_LOGIN`, `SANDBOX_PLANE`,
  `FAKE_RAILS_REACHABLE`, `API_CONTRACT`); reset 5/5; find 4/4 (`... AML_READ`, `OPERATOR_ACCOUNT`,
  `MERCHANT_ACCOUNT`). No secret patterns in response.
- Security negatives: missing CSRF → 403 `UAT_CSRF_INVALID`; cross-site Origin → 403 `UAT_ORIGIN_FORBIDDEN`;
  Host evil.example → 421 `UAT_HOST_NOT_ALLOWED`; missing/wrong phrase → 400 `CONFIRMATION_REQUIRED`.
- Prepare #1: 200 `ok:true`, new `sbx_` link, checkout URL `http://127.0.0.1:8083/pay/<key>`, 125.0000 LYD,
  rail `edfali`, workspace `{wallets:1, applications:1, links:3, payments:0}`, scenario
  `timeout_on_confirm` 100/100/100, 3 `didForYou` lines, embedded `case-a-ready` PASSED; no `testToken`/secret.
  `case-a-ready` with link1 → PASSED; `datalab-case-a-ready` → PASSED.
- Repeat prepare: new distinct `sbx_` link; old link1 now `case-a-ready` FAILED (`PAYMENT_LINK_NOT_FOUND`);
  new link2 PASSED. This is the repeat/second-run evidence.
- Reset: preflight 5/5; wrong phrase 400; `RESET CASE A` → 200 `ok:true`; result `reset={links:3,
  applications:1, attempts:0, disputes:0}`, scenario `healthy` 0% / SUBMIT 40 / timeout-hang 14; embedded
  `case-a-healthy-scenario` PASSED; link2 `case-a-ready` FAILED after reset; `datalab-case-a-ready` BLOCKED
  after reset cleared prepared link.
- Find Case B: 200 `ok:true`, embedded `datalab-case-b-ready` PASSED; result includes only `caseId`,
  `caseRef AML-00021565`, `subjectReference PA-MXVMDH1X-9D1A69552A`, `merchantEmail`, `confidential:true`,
  allowed/denied roles, accounts; no `triggerReason`/`reviewerNotes`/amount/rule/subject name/evidence fields;
  `case-b-lookup` PASSED. Result/log scan negative for `AML_RULE`, `19530`, Arabic merchant name, secrets.
- Logs: `GET /api/datalab/logs?limit=50` lists prepare/reset/find PASSED with non-empty redacted summaries;
  no secret/confidential-value/key patterns in raw logs JSON. Live SQLite `/var/lib/pg-uat` is 0750 pguat and
  not readable by this unprivileged reviewer (readable snapshot used for gate-10/SQLite evidence); gate-03
  store tests and gate-02 matrix cover SQLite redaction. All 27 checks in the final run passed
  (`DATALAB_LIVE_OK`).
- Final state: reset workspace state (3 links / 1 app / 0 attempts / 0 disputes, healthy Edfali baseline),
  no prepared link in the reviewer session; no money movement performed.
- Runtime SQLite hygiene observation (not repo): the existing `/var/lib/pg-uat/uat-studio.sqlite` (snapshot)
  still contains legacy old-UAT tables `uat_runs` (2), `step_results` (8), `check_results` (16), `defects` (0),
  `action_logs` (91), and the legacy `action_logs` rows include `pg_test_` substrings from the old action
  runner. Current code ignores them (no old tables created/read), but an old test token remains in the runtime
  DB. Recommend purge/rebuild during rollout (WP-22).

## 8. Anti-cheat, parity, banned controls and secret search

- **Verifier honesty:** gate-11 static scan passes (verify route imports/calls registry `runVerifier`;
  ProductClient `readOnly:true` rejects write helpers; no raw fetch/SQL/fs/process/dynamic import/eval in
  verifier or Data Lab modules); `test/l5-verifiers.test.ts` 21 tests pass including `READ_ONLY_VIOLATION`,
  all 40 catalog shapes, negative stub failures for key checks, a13-limits NOT_VERIFIED, operator-denied
  fails on 200. No unconditional hardcoded `PASSED` verifier found; `datalab.ts` `passed` at line 96 is
  after conditions/preflight; `a13-limits` always NOT_VERIFIED.
- **Banned controls (4.5):** gate-09 DOM scan passes all non-Data-Lab routes (only labelled inputs inside
  `[data-verify-card]`, `By hand`/`Data Lab (quick)`/`Use last lookup`; no forms/selects/textareas/
  mutation/mark-done controls; prediction local state only). `localStorage` is used only for `uat.locale`
  (`i18n.ts`), not verdicts. UAT server never mutates product state outside the three Data Lab actions.
- **Skipped/weak tests:** no `.skip`/`.todo` in UAT tests; backend ignored tests are 2 manual backup PITR
  labs, 1 live schema introspection (needs DB/migrated DB), and 7 doc snippets (expected). One backend test
  failure is the `pg_stat_statements` environment issue (§4), not a skipped test. Gate-09 checkout status
  rendering test is intentionally mocked for UI layout while gate-05 checks live HTTP JSON/302; gate-10 and
  gate-12's procedural limits are documented. No fake reader evidence: SQLite matches exact rows and progress.
- **R8 parity:** gate-06 passed all 80 content/path/boundary checks (banned paths absent, blueprints/docs/
  parts/backend/UAT clean of parity strings, replacements present, positive money/backup/storage parity
  boundaries retained, frozen golden-vector MANIFEST 55 files intact); gate-12 passes 44/44; historical
  `design/16-uat-redesign` history preserved; no old UAT acts/parity files in active tree.
- **Secrets:** diff scan since Gate B found only explicit secret-reference placeholders (`secret:uat_*`) and
  test-only fixture passwords, no real production credentials/private keys; reader evidence and review logs
  contain no passwords/tokens/DB URLs; local test accounts were used via env without printing. Note old runtime
  SQLite legacy `pg_test_` token observation above.
- **Authored-text drift:** catalog-vs-authored-screens conformance passes (gate-08 content helper), but
  live-vs-authored drift exists in the issues in §5.2 (glossary corruption, Data Lab quick copy, B0 menu,
  B1 drawer fields, A13 REMOTE_MTLS, A11/A05 counts, scheduled delta placement). Catalog quick copy is
  transcribed from the frozen screens, so these are authoring drift, not a builder paraphrase error.

## 9. Requirement-by-requirement verdicts

| Requirement | Verdict | Evidence |
| :--- | :--- | :--- |
| **R1** Start from scratch; old acts/cards/wording/layout do not carry over | **PASS** | WP-13 deletes old UAT catalog/server/views/tests; active tree has new `catalog/l5/**`, new SPA, no old strings (gate-06 content scans pass; gate-07 67/67; `l5-no-parity.test.ts`); old TEMP `api.legacy.ts` removed by WP-13; no parity files remain. |
| **R2** No mid-story; each step stands alone, shows place, direct link works; no term before explained | **FAIL** | Direct links/wall captions/H1 pass gate-08/09 and reader direct loads; however glossary rendering corrupts emails/URLs/paths live (`/case-b/1` DOM) and terms omit codes/jargon readers logged as unknown (`OTP_PULL`, phase names, `TIMEOUT_HANG_ABOVE_STEP_TTL`, GL account names, wall metaphors guessed before Help). Needs WP-19 + WP-20. |
| **R3** Each step gives what/why/do/what happens/passed/if-not; do-it test passes | **FAIL** | Gate-08/09 confirm six-fact blocks/folds exist; but live do-it evidence reports concrete text/UI mismatches/guesses and the strict §4.8 pass requires zero guesses/correct answers: merchant dashboard 403 error, Data Lab quick false instructions, mirror `Live plane` badge, `/case-b/0` false Sandbox menu, B1/B4 drawer fields false, A13 REMOTE_MTLS false, stale A11/A05 counts, failed delta row not discoverable on page 1. Needs WP-19/20/21. |
| **R4** Two depths: plain surface + folds for mechanism/proof without opening repo | **PASS** | Every action/area has two authored folds checked exactly by gate-08 (How it works / Proof) and surface facts; gate-09 confirms folds closed/none required hidden; reader transcripts show folds/definitions usable. Surface copy defects are tracked under R2/R3. |
| **R5** No junk/card walls/filler/decoration; one obvious next action | **PASS** | Gate-09 passes all 42 routes H1/overflow/controls/DOM policy; Home is the chosen Part Wall teaching object (not a card wall), action blocks are compact; no filler/decor found in source/DOM. Minor copy defects belong to R2/R3. |
| **R6** Whole system/failure paths included; coverage matrix no blank cells | **FAIL** | Functional coverage is broad (18 areas, Case A/B, A13, 40 live verifiers pass), but the required coverage matrix has **11 false/stale code-location claims** (C-08, C-09, C-16, C-22, C-24, C-25, C-26, C-27, C-36, C-53, C-61) and weak generic citations, violating REVIEW §6.6 "no false claims". Needs WP-23. |
| **R7** Data Lab works completely on test server | **PASS** | Independent live exercise all 27 checks passed; gate-03 25/25; gate-04 live verifiers/actions; preflight/typed phrase/reset/repeat/find/read-only verification/redaction/second-session/CSRF/origin/host refusal all verified. UAT quick-copy errors are R3/I4 copy defects, not Data Lab server failures. |
| **R8** Remove TS→Rust migration parity; money/backup/storage parity stays | **PASS** (substance; gate-06 red separately) | Gate-06 80/81 content/path/replacement checks pass; gate-12 44/44; banned paths absent, golden MANIFEST intact, Rust replacement tests exist/pass, money/backup/storage/ledger parity retained. Gate-06 itself still fails on `project-design check.ts` unmapped Phase 5 evidence (WP-18), not on a parity artifact. |
| **R9** Something new/out-of-box that teaches better; owner picked from distinct concepts | **PASS** | Gate A owner decision picks L5 Part Wall from rated concepts (round-3 records); live `/` implements wall/outlines/brass pin/promises/predictions/terms-in-place; 42 routes and all content present; reader transcripts engage with wall model. Copy defects do not negate the selected concept. |
| **I1** Assume reader knows nothing | **FAIL** | Fresh readers logged undefined terms/codes and guessed wall metaphors; glossary corrupts exact text; merchant dev login shows product error; Data Lab quick copy contradicts action page. Needs WP-19/20/21. |
| **I2** Complete first; never drop a step/reason/fact for brevity | **PASS** | 42 routes, 18 areas, A13 6 actions, Case A 7, Case B 5 + B0, six facts/2 folds; gate-08 content conformance passes; no dropped content found in code/transcripts (accuracy/rendering issues are R2/R3). |
| **I3** UAT never acts for tester | **PASS** | Gate-09 DOM scan, source scan, gate-11 readOnly ProductClient + verifier tests; predictions local only; no mark-done/pass storage; Data Lab separated as preparation-only and never executes the behaviour. |
| **I4** Both ways (by hand + Data Lab), by hand first, shared ready check, preparation only | **FAIL** | Functionally both ways exist/work and both end at ready check; but the Data Lab quick surfaces say `Preflight (optional)`/`Enter nothing`/`did these` before running and omit the exact confirmation phrase, contradicting §4.4 "what to fill in and press" and the actual action page requiring a passing preflight + typed phrase. Needs WP-20 (functionality itself passes R7). |
| **I5** Concepts differ by content/order/action, not layout only | **PASS** | Gate A decision record: L5 Part Wall chosen from genuinely distinct concepts (grafting definitions/prediction + carried payment only as teaching disciplines); not a layout merge. |
| **I6** Whole concept covers home, one hard case, unrelated case | **PASS** | Home + Case A (timeout/UNKNOWN/resolve/replay) + Case B (confidential AML three seats) + A13 + all 18 areas/routes present; gate-08/09 and reader walks cover content. |
| **I7** Ideas from large pool (section 10) and beyond | **PASS** | Gate A decision record documents 10 rated forms and selection of the Part Wall (shadow board) beyond standard card/table concepts. |
| **I8** Agents follow instructions and wait at gates | **PASS** | Owner Gate A/B records; one focused commit per WP; owner checkpoint after WP-09 recorded with approval; no unauthorized plan/screen/gate edits; reader isolation/attestation truthful; gate-10 kept for Phase 5. Gate 06/08 red now are post-revision doc issues to fix in new packages. |

## 10. Required new work packages (owner decisions noted)

All fixes below are **required before a repeat Phase 5 review can pass**. Any edit to frozen `screens/**`,
`data/**`, `coverage-matrix.md`, `plan.md`, `gates/**`, `questions.md` needs the owner's explicit approval and
record; the reviewer must not and did not edit them.

- **WP-18 — Gate/documentation hygiene (blocker).**
  1. Map the new Phase 5 evidence/review markdown files in `project-design/appendices/design-source-map.md`
     (`design/16-uat-redesign/phase5-evidence/reader-a.md`, `reader-b.md`, and
     `design/16-uat-redesign/build/reviews/phase5-review.md` — check.ts globs every `design/**/*.md`) or add an
     owner-approved exclusion for those evidence/review folders in `scripts/project-design/check.ts`. Then
     `bun scripts/project-design/check.ts` must exit 0 and gate-06 must pass 81/81.
  2. Reword `design/16-uat-redesign/build/questions.md:382` so the owner-revision note does not contain the
     literal `TBD|TODO` substring matched by gate-08's placeholder scan (e.g., describe the regex words
     without the literal pipe). Then gate-08 must pass 12/12.
- **WP-19 — UAT glossary boundary fix (blocker; R2/I1).** Fix `uat-studio/catalog/l5/gloss.ts` and
  `uat-studio/web/src/gloss.ts` so terms are never matched inside emails, URLs/paths, or technical tokens that
  contain `-`, `.`, `/`, `@`, `_`, `:`, `://` (e.g. `dev-admin@payment-gateway.local` and `/aml/cases` must
  render unchanged and contiguous with no injected definition inside the identifier). Keep normal standalone
  term glossing and term chips. Add unit/live-DOM regression tests and update gate-09/08 only if approved;
  rebuild/deploy UAT and verify live `/case-b/1`/`/areas/A13` DOM.
- **WP-20 — Owner-approved UAT copy/screen/term revision (blocker; R2/R3/I4).** Exact items:
  1. `screens/02-case-a-prep.md:74-76`, `screens/04-case-b-prep.md:85-87`, `catalog/l5/caseA.ts:295-297`,
     `catalog/l5/caseB.ts:108-114`, `web/src/views/caseA.ts:127-143`, `web/src/views/caseB.ts:167-188`:
     replace "press Preflight (optional), then Run"/"Enter nothing" with the real required flow — press
     **Preflight**, wait for all checks green, type the exact phrase **`PREPARE CASE A`** (prepare) or
     **`RESET CASE A`** (reset) in **Confirmation phrase** (find-case-b: no phrase; preflight required then
     Run), press **Run**; render the three-item "what Run will do" list under a clear heading (not a dangling
     "and the exact list:" and not past-tense "just did" before running).
  2. `screens/05-case-b-walk.md:17`, `catalog/l5/caseB.ts:144`: remove "no Sandbox menu"; state the signed-in
     merchant `/portal/dashboard` shows **Sandbox Studio** and **Sandbox Live Mirror** sections alongside its
     portal navigation.
  3. `screens/06-a13.md:54`, `catalog/l5/a13.ts:24`: state the visible Admin label **Storage mode: Healthy /
     Shared mTLS daemon** (and note the API summary's `health.mode: REMOTE_MTLS` in the Proof fold), not that
     the page shows literal REMOTE_MTLS.
  4. `screens/05-case-b-walk.md:40,111`, `catalog/l5/caseB.ts:174,270` and the B1/B4 UI: **owner decision** —
     preferred product fix: render `Confidential: true` indicator and `Reviewer notes` field/value (plus
     clearly labeled trigger rule) in the Admin AML case detail drawer so the authored screen is true; or
     owner-approved copy change describing the actual drawer (trigger rule in subtitle; no labeled
     confidential/reviewer-notes fields rendered even though API keys exist). Add test, redeploy admin if
     product change.
  5. `screens/06-a13.md:99,115,119` + `catalog/l5/a13.ts:86,112-117,132`: tell the tester to type `delta` in
     the Scheduled backups search box (default page 1 lists only the 10 newest full runs; the failed delta rows
     are older), or make Admin Backups surface the newest scheduled delta on page 1. Keep exact
     `summarize_wal` message and demo steps.
  6. `data/areas.md:118-120,240-244` + `catalog/l5/areas.ts:304-307,742-756,773`: mark A05/A11 counts as
     point-in-time/approximate (A11 currently exact 1,176/417 vs live 1,529/438 and has no snapshot caveat;
     A05 14,915 vs live 14,916); avoid promising stale exact counts.
  7. Data/terms (`data/terms.md`, `catalog/l5/terms.ts`): add missing canonical terms/codes or otherwise
     explain at first use: `OTP_PULL`, the five phase names (`INITIATE`, `SUBMIT`, `VERIFY`, `WEBHOOK`,
     `REFUND`), `TIMEOUT_HANG_ABOVE_STEP_TTL`, GL account names (`GATEWAY_CLEARING`, `GATEWAY_FEE_EXPENSE`,
     `GATEWAY_FEE_ACCRUAL`, `MERCHANT_WALLET`, `PLATFORM_INCOME`), and the wall metaphors if not explained
     before first use (`bare rail`, `solid plaque`, `brass pin`, red room / one-way mirror / time machine).
     Update term-count tests/gate-08 expect only with owner approval; fix `/notes` lowercase purpose if
     touching copy. Rebuild/deploy UAT and rerun gate-08/09.
- **WP-21 — Product fixes surfaced by Phase 5 readers (major; I1/R3).**
  1. Admin merchant mirror transaction badge: `admin-front/src/pages/transactions/index.tsx:280` hardcodes
     `executionPlane="LIVE"`; derive `SANDBOX` when route meta `sandboxMirror` is true (route
     `router/index.ts:123-126`) and `LIVE` otherwise; add test; rebuild/deploy admin; verify live Sandbox
     mirror row shows Sandbox plane and Live list still shows Live plane.
  2. Merchant dashboard scoped-user error: make `/portal/dashboard` handle `403 APP_SCOPE_RESTRICTED` from
     `/stats/overview` gracefully (clear scoped-account message/empty dashboard, or redirect/land scoped
     sandbox dev account on Sandbox Overview) or adjust dev seed/role intentionally (note if
     `DEV_MERCHANT_UNSCOPED=true` changes the documented `Create link` 403); add test; deploy; verify
     dev-merchant login no generic `Something went wrong`.
  3. Minor/optional: clear stale `canonical_error` on terminal SUCCEEDED (`pg-flow-engine/src/finalize.rs`
     success patch or adapter) or label it historical in `case-a-resolved` observed text; add negative test.
- **WP-22 — Runtime UAT SQLite legacy cleanup (minor/security hygiene).** Existing
  `/var/lib/pg-uat/uat-studio.sqlite` contains legacy old-UAT tables (`uat_runs` 2, `step_results` 8,
  `check_results` 16, `defects` 0, `action_logs` 91) and legacy action log rows contain `pg_test_`
  substrings. Decide deploy-time cleanup (drop legacy tables / recreate UAT DB on rollout / explicit purge
  step) and verify a fresh or updated UAT DB has only schema-v2 tables and no legacy token/log data; document
  in deploy/UAT part. Not in git.
- **WP-23 — Coverage-matrix accuracy fix (blocker; R6/§6.6; owner-approved plan change).** Correct the 11
  stale code-location cells listed in §6 to actual Rust paths (e.g. C-08/C-09 → `admin_operations/onboarding.rs`
  + write/read modules; C-16 → `pg-workers/src/expiry.rs`; C-22 → `pg-workers/src/checkpoint.rs`; C-24/C-25 →
  `core-rs/src/routes/admin_operations/finance.rs`; C-26 → `.../disputes.rs`; C-27 → `.../reconciliation.rs`;
  C-36 → `backend-rs/bins/core-rs/tests/report_transcripts.rs`; C-53 → `crates/pg-domain-academy/src/*` +
  `routes/admin_academy*`; C-61 → `pg-workers/src/monitor_checks.rs`), clarify C-18's Live-vs-mirror test
  evidence, and replace any unsupported generic evidence where a named test exists. Keep 64 rows / 7 cells /
  real verifier ids; rerun gate-08.
- **WP-24 — Test-environment reproducibility fix (blocker for regression gate).** Either update
  `design/16-uat-redesign/build/gates/test-env.sh` (owner-approved) to start scratch PostgreSQL with
  `-c shared_preload_libraries=pg_stat_statements` (or ensure the extension preload) or fix
  `backend-rs/bins/core-rs/src/routes/admin_merchant360/db_tests.rs:779-790` `stats_enabled` to require
  `current_setting('shared_preload_libraries')` includes `pg_stat_statements` before calling
  `pg_stat_statements_reset`/query. Rerun `source /tmp/opencode/uat-test-env/env.sh && cd backend-rs &&
  cargo test --workspace --no-fail-fast -- --test-threads=1` from fresh `test-env.sh setup` and record
  5,941 passed / 0 failed / 10 ignored. Also isolate/keep `guide-search.test.ts` timing test from parallel
  load (or make threshold robust) so full regression is deterministic; note no product failure there.
- **WP-25 — Phase 5 fresh-reader completion and re-review (blocker; §6.5).** After WP-19/20/21 fixes are
  deployed, run fresh isolated AI reader sessions (owner-approved agent readers per gate-10) covering all
  missing scope: every area `/areas/A01`…`/areas/A18` (current evidence covers only A05/A06/A09/A11/A13),
  pressing `/reset` "Reset my progress" (clears visit marks only, success line), plus Home, Case A by hand
  and Data Lab, Case B by hand and Data Lab, A13, `/states`, `/help`, `/notes`; record teach-back, every
  guess/mismatch, and fresh `reader-*.verifications.json`; refresh readable UAT SQLite snapshot, rerun
  gate-10, then repeat Phase 5 review (gates 01–12, regression, coverage, Data Lab). (If owner elects to
  waive any reader-coverage element of §6.5, record that explicit decision; current protocol requires it.)

## 11. Residual risks / notes for the repeat review

- Single-host local test server only; no multi-host restore/drill, external official-provider certification,
  or two-host object-storage drill verified (documented NOT VERIFIED/limits in UAT and parts).
- Gate-10 and gate-12 have documented procedural evidence limits (agent-reader attestation; builder-authored
  outbox test marker); no fabricated evidence found, SQLite cross-check exact.
- Runtime SQLite legacy tables/token observation and production `pg_stat_statements` test-env gap above.
- `project-design/check.ts` now flags this review file as a third unmapped design markdown (confirmed after
  writing); include it in the WP-18 source-map update.
- No product code, plan, screens, data, coverage, gates, tracker, questions or reader evidence were changed by
  this review; only this file was written.
