# System Finalization — Residual Execution Plan (2026-12-02)

**Parent:** [`00_full_system_finalization_plan.md`](./00_full_system_finalization_plan.md)
**Baseline:** `ts-retirement` working tree (post `4d4ae6ec`), schema 48, 647 mounted core routes.
**Purpose:** close every residual found by the parallel read-only audit; this is the executable work plan.

## 0. Baseline verification (before changes)

| Gate | Result |
| :--- | :--- |
| `cargo check --workspace --all-targets` | pass |
| `cargo fmt --all --check` | drift only (auto-fixable) |
| `cargo nextest run --workspace` (fresh PG18 + Redis) | **5,148 pass / 10 fail / 3 skip** |
| `ui:audit` | 0 violations (448 sources, 294 icons) |
| admin/merchant/checkout/fake-rails `vue-tsc` | pass |
| `tests` Vitest | 554 pass; 2 stale-content extractor tests + 1 timing flake |
| `project-design build.ts --check` | stale (4 generated files) |

Known baseline failures and their causes (all fixed by this plan):
1. `core-rs migrate::history` expects 57 migrations; actual 58.
2. `merchant-edge` route-count tests expect 123/121/13/80; new external PATCH webhook route makes 124/122/14/81.
3. `core-rs config::redis_falls_back_to_the_first_node` is non-hermetic when `REDIS_URL` is set.
4. `core-rs admin_operations detail routes`, `admin_report_engine autocomplete`, `checkout sse realtime` need investigation after the tree settles.
5. Three `migrate_pg` tests (scratch DB / Prisma rows) — verify against the final manifest.

## 1. Audit verdicts (all phases audited)

| Area | Verdict |
| :--- | :--- |
| F1 admin-edge translators/guards | mostly done. Remaining: join-request `dueAt`/`note`/`checklist`/`baseVersion`/`checkerUserId`, AML propose `severity`/`reportingRuleId`, route/rail create extra fields (store in `scope`/`metadata` without migration), approval decision `baseVersion`/`checkerUserId`, legal-hold guard too broad, beneficial-owner read guard, reconciliation source create drops `name`/`code`/`active`/`checklist`, config `proposeApproval` drops effective window, config history cursor bug, worker `pausedUntil` invalid silently resumes. |
| F1 merchant stack | **5 P0 defects**: token application-isolation leak, external refund by reference broken, inline SVG report download XSS, beneficial-owner create broken, team `appScopeIds` data loss. Plus DTO mismatches (payments/wallets/cashouts/credentials/team/POS), POS QR/countdown/cancel, event producers, plaintext payout details, signed-download rate limit/plane/nested keys. |
| F1 checkout/FakeRails | **P0** fake-rails `complete` rejected by the edge monetary guard; attempt-detail writes after commit can 500; embedded widget SDK `.configure()` missing. OTP resend check-then-act and unconfigurable cap; "Try Another Method" no reset; corrupted Arabic; wallet_id hard-coded; `/pay/status` missing. |
| F2 governance | cash-out executor pays while AML `IN_REVIEW`/`FROZEN`; decision `PROCESSING` hazard; commission/velocity create not approved (`catalog_create.rs` dead); config `requires_approval` ignored; `PLATFORM_SETTING` producer absent; string-keyed `subject_context` absent; WORKER_CONTROL reload missing; `check_blocked_reason` stale. |
| F2 workers | v2 inbox dedupe nonfunctional/no lease; webhook attempt 42P01 aborts tx; missing event producers; **Live dispute intake is a no-op**; `AmlMonitoringWorker` SQL is broken; worker-control names inert. |
| F2 runtime/security | session Ed25519, RLS, WORM, PII blind index are library-only; policy/SLA/calendar not consumed; flag `rules_json` not evaluated; template store default-off; capture/settlement routes missing. |
| F4 deploy/pgctl | `sandbox sync` still `TRUNCATE CASCADE` and has no plane/target validation; PgNative S3 credentials gated off; `KMS_KEYS_JSON` accepted but never delivered; RLS role attributes conflict; stress harness calls invalid flags; docs/CLI commands stale. |
| F5 guide/academy/companion | Evolution content missing; Arabic 62/137 and never loaded; Academy m11 missing; generated content stale; merchant guide stale; companion CryptoLab/TransformSandbox far from parity. |
| F5 UAT/tests/docs | UAT 16 vs 17 acts and stale run ids; no Evolution coverage UI; no new Playwright specs; 62/65 design parts stale. |

## 2. Workstreams

Wave 1 (parallel, disjoint file sets). Each agent edits only its listed files, does not run cargo/builds/tests.

### W1 — admin-edge translators, guards, contracts
Files: `backend-rs/bins/admin-edge/src/{contract.rs,schemas.rs,routes.rs,dispatch.rs,http_tests.rs}`
- Forward every field the plan lists for `user_*`, `join_request_*`, `aml_case_propose`, `route_create`, `rail_create`, `approval_decision`; accept them in the corresponding core handlers.
- `.relay()` on health override clear and report authority override.
- Guards: legal hold `system:storage:legal-hold` (per-action), beneficial owners `kyb:write`, audit export union.
- Remove dead `urlsMap` keys or add reference endpoints.
- Fix merchant-edge route-count tests is **not** here (W11).

### W2 — core admin acceptance + approvals routes
Files: `backend-rs/bins/core-rs/src/routes/admin_writes/{users.rs,ops.rs,catalog.rs}`, `admin_operations/{approvals.rs,approval_actions.rs,support.rs}`
- Accept forwarded fields; `base_version` on USER/APPLICATION; generic withdraw side effects.
- `subject_context` string-keyed branches (`WORKER_CONTROL`, `FEATURE_FLAG`, `CONFIG_DEFINITION_OVERRIDE`, `PLATFORM_SETTING`, `CASHOUT_REQUEST`, `BACKUP_POLICY`).
- `check_blocked_reason` derived from the domain-role table.
- Unify CASHOUT_REQUEST reject with the executor.
- `redirectDomainAllowlist` normalization on merchant/admin proposal and execute.

### W3 — governance executors
Files: `backend-rs/crates/pg-gov-exec/src/{evolution.rs,commerce.rs,lib.rs}`, `catalog_create.rs`, `backend-rs/crates/pg-domain-gov/src/{subject.rs,approval.rs}`
- AML hold statuses exactly `AML_OPEN_STATUSES`; refuse `PROCESSING` decision; align audit names; include rejection reason.
- Wire `catalog_create` module + dispatcher CREATE branch; commission/velocity create approvals.
- Enforce `ConfigDefinition.requires_approval`; platform-setting producer policy.
- `is_executable_by_dispatcher` taxonomy + test; `PLATFORM_SETTING` executable.
- Payload dates (`effectiveFrom/To`) through approvals; duplicate-pending checks.
- WORKER_CONTROL post-commit notification API (bus publish), names aligned with runtime.

### W4 — workers: queues, events, ledger, dispute intake, AML worker
Files: `backend-rs/crates/pg-workers/src/{inbox.rs,webhook_fanout.rs,lifecycle_workers/merchant_webhook.rs,platform_workers/ledger.rs,compliance_workers/aml_monitoring.rs,compliance_workers/mod.rs}`, `backend-rs/bins/core-rs/src/{worker_ports/production.rs,worker_ports/inbound.rs,worker_runtime.rs}` (worker registration only), `backend-rs/bins/core-rs/src/routes/{merchant/commerce_writes.rs (event producers only),checkout/initiate_writes.rs (event producer)}`
- v2 inbound: lease/reclaim on `claimed_at/claimed_by`, functional dedupe (dedupe table or hash partition), real verification result, surfaced errors + backoff, partition maintenance.
- Webhook attempts: preflight/savepoint for 42P01; add `request_id`/`error_message` via migration; uniqueness.
- Events: `link.created`, `link.cancelled`, `cashout.requested`, `payment.authorized`, `payment.captured`, reliable refunds; atomic `payment.initiated`; session app scope; draft catalogue alignment.
- Live dispute intake executor: create `disputes` row, set `DISPUTED`, reserve/ceiling checks, audit/outbox/event; or synchronous route.
- `AmlMonitoringWorker`: real schema, currency grouping, rule types, singleton key, disable alias, config, tests.
- Ledger projection: `rebuild-daily-balances` after seed (deploy/CLI hook), no dead consumer.

### W5 — runtime policies, flags, worker controls, WORM
Files: `backend-rs/crates/pg-workers/src/runtime.rs`, `backend-rs/crates/pg-config/src/{policies.rs,flags.rs,workers.rs}`, `backend-rs/crates/pg-workers/src/compliance_workers/audit_chain_anchor.rs`, `backend-rs/bins/core-rs/src/routes/admin_evolution.rs`, `backend-rs/bins/core-rs/src/worker_runtime.rs`
- Apply `batch_size`/`concurrency`/`dry_run`; alias/seed runtime names; seed all workers; money-critical names.
- Policy registry consumed by MerchantWebhook, InboundInbox, OutboxRelay, Deadline, RegulatoryReport.
- Feature-flag evaluator at runtime (`rules_json`).
- WORM publisher construction + env + ports.
- `configuration:worker:*` subscription (or polling + publish).

### W6 — security v2
Files: `backend-rs/crates/pg-domain-auth/src/{session_v2.rs,session.rs,lib.rs}`, `backend-rs/crates/pg-crypto/src/{vault.rs,vault_v2.rs,key_provider.rs,pii.rs}`, `backend-rs/crates/pg-db/src/{rls.rs,uow.rs}`, `backend-rs/bins/core-rs/src/{auth.rs,routes/merchant/{auth_writes.rs,account_writes.rs,account.rs,onboarding_writes.rs},routes/search/providers.rs}`
- `SESSION_SIGNING_V2_ENABLED` + Ed25519 seed/kid, JWKS population, EdDSA sign, `SessionVerifier` dual-accept, refresh-token family rotation endpoint.
- `VAULT_V2_*` config, `from_process_env`, bound AAD for settings/MFA/notifications, rewrap CLI.
- PII blind index: key loader, write `_bidx` on create/update, search by bidx, backfill command.
- `PG_RLS_ENABLED` + merchant tenant transaction helper + route wiring + tests.

### W7 — checkout/payment flow routes
Files: `backend-rs/crates/pg-flow-engine/src/engine.rs` (only if needed), `backend-rs/bins/core-rs/src/routes/checkout/{checkout.rs,confirm_writes.rs,initiate_writes.rs,inbound_writes.rs}`, `backend-rs/bins/checkout-edge/src/validation.rs`
- Cancel calls `cancel_at_gateway`; capture route; settlement-fetch route/worker; guards/audit/idempotency.
- SSE `id:` + clientAction/publicOutputs hydration in-transaction; OTP resend cap/cooldown.
- Flag enforcement at checkout/inbound (uses W5 helper).
- checkout-edge FakeRails events (verify).

### W8 — merchant backend
Files: `backend-rs/bins/merchant-edge/src/{routes.rs,schemas.rs,contract.rs,handlers.rs,app.rs,tests/*}`, `backend-rs/bins/core-rs/src/routes/merchant_evolution.rs`, `backend-rs/bins/core-rs/src/routes/merchant/{account.rs,account_writes.rs,commerce.rs,wallets.rs,report_catalog.rs,report_writes.rs,onboarding_writes.rs}`
- P0 token app isolation, external refund by reference + snapshot wallet + lock/idempotency/audit, report attachment/nosniff + rate limit + plane-aware + nested keys + encoding.
- DTO alignment (payments/wallets/cashouts/credentials/team/POS), `app_scope_ids`, full name, credential label.
- POS cancel route + frame fields (linkKey/expiresAt/railCode).
- Sandbox accounts summary.
- Beneficial-owner contract fix (frontend W12 + core here).
- Payout bank details encryption.
- Route-count tests.

### W9 — pgctl/deploy/daemons/CI/docs
Files: `backend-rs/bins/pgctl/**`, `backend-rs/crates/pg-deploy-{config,plan}/**`, `backend-rs/bins/backup-daemon-rs/src/engine/pg_native.rs`, `.github/workflows/release.yml`, `backend-rs/PARITY.md`, `backend-rs/DEVIATIONS.md`, `docs/**`, `README.md`, `scripts/{dev-cutover-to-rust.sh,prepare-databases.sh}`
- (per F4 audit) sandbox sync --execute, deploy --execute/--config, ImplKind defaults, KMS_KEYS_JSON, NOBYPASSRLS/runtime roles/PgBouncer, S3/WAL_FETCH, BUN_VERSION, docs.
- Post-seed `ledger rebuild-daily-balances` hook if W4 doesn't own it.

### W10 — admin UI A
Files: `admin-front/src/pages/{reconciliation,system/object-storage,system/backups,adjustments}/index.tsx`
- Statement source create/edit + checklist + drift rendering; KEK rewrap/AV scan/legal-hold safeguard; backup safeguards; reversal (verify complete); tests via W20.

### W11 — admin UI B
Files: `admin-front/src/pages/settings/platform/components/Evolution*.tsx`, `admin-front/src/pages/system/jobs-outbox/components/RuntimeWorkersOpsTab.tsx`, `admin-front/src/pages/approvals/index.tsx`, `admin-front/src/tables/tableRegistry.ts`, `admin-front/src/pages/users/{index.tsx,[id].tsx}`
- Policies/calendar/regulator tables; flag rule dates; override effective dates; inline errors; numeric zeroing; pausedUntil; approval subject routes/context; USER baseVersion.

### W12 — merchant UI A
Files: `merchant-front/src/pages/{onboarding,links,developers/tokens,sandbox/tokens,pos}/**`, `merchant-front/src/features/sandbox/SandboxBanner.tsx`
- beneficial owner identity fields, address persistence, bank detail reload; token manage gate; POS QR/countdown/cancel; links fallback; dead code.

### W13 — merchant UI B
Files: `merchant-front/src/pages/{reports,disputes,cashouts,payments,wallets,statements,developers/webhooks,developers/events,credentials,team}/**`, `merchant-front/src/pages/sandbox/accounts/index.tsx`, `merchant-front/src/layouts/sections.tsx`, `merchant-front/src/router/index.ts`
- DTO mapping to W8 responses, authority gates, team appScopeIds, sandbox summary, reports plane-aware.

### W14 — guide content (English + Evolution + counts)
Files: `design/07-guides-and-academy/guide_system_design_and_content.md`, `admin-front/scripts/extract-guide-content.ts`, `admin-front/src/content/guide/{booksPart1.ts,booksPart2.ts,glossaryData.ts,index.ts}`
- Fix every false claim from the audit; add Evolution articles/glossary/FAQ/playbook; correct count table; keep mTLS CN names.

### W15 — guide Arabic + reader wiring
Files: `admin-front/src/content/guide/ar/*.md`, `admin-front/src/pages/guide/*.tsx`, `admin-front/src/components/guide/{ContextHelpDrawer,MarkdownView}.tsx`, `admin-front/src/content/guide/index.ts`, extractor Arabic section
- Add missing overlays, wire pages to `loadArticles(lang)`, emit meta translations, commit.

### W16 — academy + companion content
Files: `design/07-guides-and-academy/academy_system_design_and_content.md`, `admin-front/scripts/extract-academy-content.ts`, `admin-front/src/content/academy/**`, `backend-rs/content/academy/**`, `companion-app/{src/features/tools/**,public/content/**,tests/**}`
- Fix stale claims; add module m11 + lessons/labs/drills/exams; counts; CryptoLab 10 modes/4 algorithms/UTF-16; TransformSandbox 39 ops + pipelines; Policy/Flag simulator; parity tests; sync.

### W17 — merchant guide content
Files: `merchant-front/src/content/guide/**`
- M-01/M-03/M-05/M-07/M-10, D-02/D-04/D-05.

### W18 — UAT Studio
Files: `uat-studio/**`
- Counts to 17/70/485/138/27/9; run ids; README/package/i18n; serve EVOLUTION_COVERAGE + Coverage tab; RUST-501 fix; act 17 tracking; tests.

### W19 — project-design + docs
Files: `project-design/parts/**`, `project-design/TRACKER.md`, `README.md`, `docs/**`, `tests/README.md`
- Rewrite stale parts to Rust architecture (groups: platform+core, edges+fake-rails, deploy, testing+future); move `05-rust-ntex-port.md` to `00-platform/06-rust-ntex-port.md` with id/links; counts; regenerate; TRACKER entry; fix links.
- Can run in Wave 2 after code/content settle.

### W20 — tests and verification
Files: `tests/unit/**`, `tests/e2e/{admin,merchant,checkout}/**`, `.github/workflows/ci.yml` if needed
- Unit contracts for evolution/merchant/admin; Playwright specs for the new flows; i18n baselines; update stale extractor tests to the regenerated content.

## 3. Ordering

1. Wave 1: W1–W8 (backend), W10–W18 (frontend/content) in parallel.
2. Owner runs fmt/clippy/compile/tests; fixes or dispatches failures.
3. Wave 2: W9, W19, W20 plus fix-ups from verification.
4. Regenerate project-design and content; run the full gate.

## 4. Final gate

```bash
cd backend-rs && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace --no-fail-fast           # REQUIRE_DB_TESTS=1, fresh PG18 + Redis
cargo test --workspace --doc
cargo run -p core-rs -- migrate lint
cargo run -p core-rs -- routes check
cargo run -p core-rs -- schema check-sql-objects --strict
cargo run -p core-rs -- schema snapshot --check
cargo run -p core-rs -- schema codegen --check
sha256sum -c tests/golden-vectors/MANIFEST.sha256
bun run ui:audit && bun run ui:icons:check && bun run ui:typecheck && bun run ui:test
(cd admin-front && bun run type-check && bun run build)
(cd merchant-front && bun run type-check && bun run build)
(cd checkout-front && bun run type-check && bun run build)
(cd fake-rails-front && bun run type-check && bun run build)
(cd tests && bun run test:unit)
(cd companion-app && bun run content:check && bun run typecheck && bun test && bun run build)
(cd uat-studio && bun test && bun run build)
bun scripts/project-design/build.ts && bun scripts/project-design/build.ts --check && bun scripts/project-design/check.ts
git diff --check
```

## 5. Completion status (2026-12-02)

All F1–F5 residuals in this plan were implemented in a single parallel wave (18 implementation
agents) followed by the owner-run verification cycle. Final counts:

- Backend: **5,301 tests passed / 3 skipped / 0 failed** on fresh PostgreSQL 18 + Redis; `cargo
  fmt`, `cargo clippy -D warnings`, `migrate lint` (59), `routes check` (653), schema
  snapshot/codegen/SQL-only gates and the golden manifest pass.
- Frontend: `ui:audit` 0 violations (449 sources, 294 icons), `ui:icons:check`, `ui:typecheck`,
  `ui:test` 437; all four portal typechecks and production builds; root Vitest 608.
- Content: Guide 15 books / 147 articles with **147/147 Arabic overlays**; Academy 12 modules /
  58 lessons / 116 checks / 242 exam questions / 18 labs / 104 tasks / 13 drills; Companion 72
  tests including CryptoLab/TransformSandbox parity and the Evolution Policy simulator; UAT Studio
  17 acts / 70 steps / 485 checks / 138 routes / 27 Data Lab actions / 9 Evolution features with a
  served Coverage Matrix.
- Schema: version 48, 59 migrations; the follow-up migration adds `inbound_event_dedupe`, the
  webhook-attempt `request_id`/`error_message` columns with uniqueness, the gateway wire-log index,
  and the refresh-family MFA/timestamp columns.

Remaining documented limitations (recorded in the affected parts, not silent):
- Admin-approved payout bank detail edits store the JSON in `payout_bank_details_json`; only the
  merchant onboarding path encrypts `payout_bank_details_enc` end to end.
- Proof-of-payment upload for push/transfer rails is UI-gated and disabled server-side
  (`proof_upload_allowed=false`); the payer page hides the control.
- The optional backup-daemon HTTP restore trigger was not added; restore remains CLI/daemon-driven.
- Runtime roles are provisioned as NOLOGIN groups; dedicated login roles/PgBouncer entries need
  password fields and URL wiring.
- WAL-G/Barman backup engines remain configured options but have no live two-host lab.
- The manual two-host/multi-machine labs and browser Playwright runs still require their documented
  credentials/live services.
