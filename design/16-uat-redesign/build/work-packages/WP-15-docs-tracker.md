# WP-15 — Documentation, project-design, TRACKER, Guide/Companion and generated artifacts

**Goal:** update every active document for the new UAT, the product fixes, the new deploy keys and
the R8 removal, then regenerate all generated artifacts (including the 11 per-workspace
`blueprint.md` files listed by `scripts/project-design/build.ts` `blueprintGroups`) and record a
dated TRACKER entry. This package owns hand-edited documentation
and generated artifacts; WP-14 owned code/test cleanup.

**Requirements / coverage:** R8, I8; C-57, C-64; AGENTS documentation workflow. **Depends on:** WP-01..14, WP-17.

**Read first:** `project-design/INDEX.md`; `AGENTS.md` Documentation workflow;
`project-design/parts/08-testing/{00-strategy,01-suite-catalog,06-story-uat-studio}.md`;
`parts/07-deploy/{00-topology-and-config,04-pipeline}.md`; `parts/01-core-back/{01-api-surface,07-data-schema-and-migrations,11-tests-and-benchmarks}.md`;
`parts/02-edge-services/{01-admin-back,03-checkout-back}.md`; `parts/00-platform/{00-overview,01-service-topology,02-security-and-mtls,03-runtime-and-config,06-rust-ntex-port}.md`;
`project-design/TRACKER.md` (append only, never edit old rows); `DEPLOYMENT_GUIDE.md`;
`docs/runbooks/testserver-deployment.md`; `design/README.md`;
`scripts/project-design/build.ts` (generator map).

**Change (hand-edited sources only):**
- `project-design/parts/08-testing/06-story-uat-studio.md` — rewrite architecture and counts for the
  Part Wall UAT: new server session/CSRF/loopback, SQLite v2 tables, 3 Data Lab actions with
  preflight/redaction, verifier catalog/statuses, exact 42 routes, Arabic chrome scope, build
  commands, tests, no parity. Update frontmatter `code`/`tests`/`gaps`/`last_verified` (today's
  date plus implementation date) and accurate `verified_against` if used.
- `parts/08-testing/{00-strategy,01-suite-catalog}.md`: replace old UAT counts/commands; remove
  `resolver_parity.rs` references → `resolver_contract.rs`; remove deleted parity fixtures/test
  references; add new UAT tests/gates; keep money shard parity. Update test catalog with the new
  gate scripts and test names (unit, root, Playwright).
- `parts/01-core-back/11-tests-and-benchmarks.md`: remove PARITY/DEVIATIONS refs; update UAT counts;
  add new replacement test paths (`route_contract.rs`, `planner_expected_plan.rs`, SERVER_PDF
  tests, outbox read-model PG test with exact structured marker after SQL/rollback assertions,
  WP-17 named DB tests `attempt_detail_projects_enum_columns_as_text`,
  `transaction_list_filters_by_link_id`, `slot_commit_increments_attempt_group_success_count_once`).
- `parts/00-platform/{00-overview,01-service-topology,06-rust-ntex-port}.md`: remove
  `inventory_parity`/`PARITY.md`/TS-parity wording; describe `route_contract`; keep the Rust-ntex
  port part as implemented history without parity docs; update UAT description/link.
- `parts/00-platform/02-security-and-mtls.md`: note UAT session cookie/CSRF/loopback enforcement,
  verifier identity read-only authority set and LoadCredential names (keys only).
- `parts/00-platform/03-runtime-and-config.md`: add UAT credential/account env key names,
  `UAT_DB_PATH`/state SQLite default `/var/lib/pg-uat/uat-studio.sqlite` (and `createUatServer`/
  `main` `resolveDbPath` fallback order), the
  `DEV_PASSWORD` fallback resolution for local test UAT passwords, `CHECKOUT_PUBLIC_BASE_URL`
  (optional explicit override; when absent local dev/test plain HTTP derives the planned checkout
  listener `http://127.0.0.1:8083` and TLS/staging/production derives `checkout.public_host`),
  UAT allowed hosts/origin, and `core-rs admin seed-uat`.
- `parts/01-core-back/{01-api-surface,02-engine,04-governance-compliance,07-data-schema-and-migrations}.md`:
  remove `resolver_parity.rs`/`inventory_parity` refs; describe AML detail `ref_type::text` and
  case-ref search fix, checkout return `?format=json` + `CHECKOUT_FRONT_BASE_URL`, OTP initial-form
  behaviour, poll-race UNKNOWN fix, Fake Rails `/ready` proxy.
- `parts/02-edge-services/{00-shared-core-upstream-client,01-admin-back,03-checkout-back}.md`:
  remove dormant `pg-upstream::shadow` references and mark cutover removed; checkout return JSON
  contract + base URL; edge guards unchanged.
- `parts/07-deploy/{00-topology-and-config,01-host-planner,04-pipeline,07-health-rollback-and-recovery,09-engine-audit-and-optimization}.md`:
  remove `pgctl cutover`/parity ledger/route-table/workers handover docs; add UAT credentials
  (LoadCredential ids + root-owned 0400 files uploaded in `service_uat::deploy`, inline unit env),
  `seed-uat` always-run stage 13d with own marker and stdin-only env (13a–13e order), Fake Rails
  `/ready` proxy, shared checkout front base URL derivation (canonical rule: explicit
  `CHECKOUT_PUBLIC_BASE_URL` → public TLS/staging/production `checkout.public_host` → planned
  checkout service listener, local `http://127.0.0.1:8083`) and optional
  `CHECKOUT_PUBLIC_BASE_URL`; UAT SQLite state path default `/var/lib/pg-uat/uat-studio.sqlite`.
- `parts/09-future-and-unimplemented/03-deferred-features.md`: update R8/cutover/parity references
  and note the historical `design/14-rust-port` docs were removed; keep D-22 and other open
  deferred items. Remove any claim of parity UI/docs/tests remaining.
- Delete `design/14-rust-port/**` (WP-15 owns this directory deletion together with the source-map
  update; do not leave any `design/14-rust-port` `design_sources` entry in `project-design/parts/**`).
  Update `design/README.md` to remove the `14-rust-port` row and add/update the `uat-redesign` row
  (this Part Wall build plan + truth/concepts as historical design inputs).
- `project-design/appendices/design-source-map.md` is a **hand-maintained** appendix (not emitted by
  `scripts/project-design/build.ts`; confirm with the generator map). Edit it directly: remove the
  `design/14-rust-port/*` rows, and add one row for every `design/16-uat-redesign/**/*.md` file that
  `bun scripts/project-design/check.ts` reports as unmapped (map the build plan/screens/data/WPs to
  `parts/08-testing/06-story-uat-studio.md` and future testing notes, and mark explorations/truth
  notes `HISTORICAL`/`REFERENCE` with their canonical destination). `check.ts` requires each exact
  path string to appear in the map; generate the rows with a small loop and verify `check.ts` prints
  `project-design check passed`. Do not delete historical design files unless the owner explicitly
  requests it.
- `README.md` workspace table UAT description; `backend-rs/README.md` remove
  PARITY/DEVIATIONS/cutover/shadow sections and any `DEVIATIONS.md` dependency wording;
  `DEPLOYMENT_GUIDE.md` add `CHECKOUT_PUBLIC_BASE_URL` derivation/override and UAT credential
  keys/`seed-uat`/per-key explicit ref or `DEV_PASSWORD` resolution (a present unresolved explicit
  ref is an error, no fallback); `docs/runbooks/testserver-deployment.md` replace stale
  UAT counts/release with new UAT routes/Data Lab/deploy env; `docs/developer/rust-release.md`
  remove cutover refs; `docs/developer/platform-settings.md` only if it mentions UAT.
- All 11 generated `blueprint.md` files are produced by `bun scripts/project-design/build.ts`
  from the parts above and regenerated there — never hand-edit them:
  `backend-rs/bins/core-rs/blueprint.md`,
  `backend-rs/bins/{admin-edge,merchant-edge,checkout-edge,fake-rails-rs,pgctl,backup-daemon-rs}/blueprint.md`,
  `admin-front/blueprint.md`, `merchant-front/blueprint.md`, `checkout-front/blueprint.md`,
  `fake-rails-front/blueprint.md`. After updating the parts remove any remaining
  `PARITY.md`/`DEVIATIONS.md`/cutover/parity wording from the parts and run
  `bun scripts/project-design/build.ts` to rewrite all 11 blueprints.
- `design/07-guides-and-academy/guide_system_design_and_content.md` +
  `academy_system_design_and_content.md` (and `guide_content_fixes.md` if needed): update any
  article/lesson mentioning old UAT acts/Data Lab/parity/cutover to the new Part Wall and Data Lab
  (3 actions); regenerate snapshots via
  `cd admin-front && bun run content:guide && bun run content:academy`;
  `cd companion-app && bun run content:sync && bun run content:check && bun run typecheck && bun test`;
  `tests/unit/guide-*` update only if counts/structure changed.
- `uat-studio/README.md` (already WP-13) verify no stale counts; `package.json` description.
- `project-design/TRACKER.md`: append one dated section-2 row and section-6 verification row with
  exact commands/results from WP-01..17, the Arabic scope owner decision, R8 boundary, product
  fixes (including WP-17) and the Phase 3 attack-report 1 and 2 remediation; do not edit old rows.
- **Every-match sweep (gate-06 blocks on any match):** after the hand edits above, run
  `grep -RInE 'PARITY\.md|DEVIATIONS\.md|IMPLEMENTATION_TRACKER\.md|dev-cutover-to-rust|inventory_parity|planner_parity|resolver_parity|spec_hash_parity|schema_parity|transcript_parity|pg-upstream::shadow|commands_cutover|pgctl cutover|design/14-rust-port' docs project-design/parts --exclude-dir=node_modules`
  and fix every hit in the hand-edited source (`docs/**` including `docs/reports/round3/remediation-and-verification-2026-12-18.md`, and `project-design/parts/**` including frontmatter `code`/`design_sources` entries and body history in `00-platform`, `01-core-back`, `02-edge-services`, `04-merchant-front`, `06-fake-rails`, `07-deploy`, `08-testing`, `09-future-and-unimplemented`). Rewrite historical mentions to neutral wording (for example “the removed TypeScript migration-comparison harness”, “historical port plan”) without changing append-only `TRACKER.md` rows; do not leave a banned path in any part frontmatter because the generator copies it into the blueprints and generated appendices. Then run the same grep on `backend-rs` (excluding `target`, `reports`, `golden-vectors`, and the paths WP-14 deletes) for `DEVIATIONS\.md|PARITY\.md|IMPLEMENTATION_TRACKER\.md|design/14-rust-port` and clean any remaining crate README/comment missed by WP-14.
- Regenerate: `bun scripts/project-design/build.ts` (this rewrites all 11 `blueprint.md` files and the generated appendices/status/design master); run `bun scripts/project-design/build.ts --check`;
  `bun scripts/project-design/check.ts`; `git diff --check`.
**Must NOT touch:** historical `project-design/TRACKER.md` old rows, existing
`design/16-uat-redesign/build/**` planning artifacts other than recording Phase 4 rows in
`design/16-uat-redesign/build/tracker.md` and `questions.md`, frozen golden files. Deleting
`design/14-rust-port/**` and updating `project-design/appendices/design-source-map.md` and
`design/README.md` (as required above) are in scope.
**Gate commands / expected:**
```bash
cd /home/salem/payment-gateway-monolith
bun scripts/project-design/build.ts
bun scripts/project-design/build.ts --check
bun scripts/project-design/check.ts
cd admin-front && bun run content:guide && bun run content:academy && bun run type-check && bun run test:unit && bun run build
cd ../companion-app && bun run content:sync && bun run content:check && bun run typecheck && bun test && bun run build
cd ../tests && bun run test:unit
cd .. && git diff --check
bash design/16-uat-redesign/build/gates/gate-06-r8-parity.sh
```
Expected: generators clean/current, check.ts passes, guide/academy/companion tests pass, root
Vitest passes (updated UAT contract test), gate-06 PASS (banned paths/content absent across
`backend-rs` including generated blueprints, `docs`, `project-design/parts`; replacements present;
positive boundaries/MANIFEST intact), `git diff --check` clean.
**Browser steps:** none (docs), except spot-open Admin Guide search for `UAT` shows updated
description.
**Evidence:** generator/check outputs, test summaries, TRACKER row text.
**Stop and ask:** if `scripts/project-design/check.ts` fails due to a stale claim not listed here;
fix that part and record; do not disable checks. If a generated blueprint still contains banned
content, find the source part text and update it, never hand-edit the generated file.
