# System areas — draft facts/fragments (Phase 0, round 3)

Facts only; short fragments, not narrative prose. Every bullet traces to `file:line` or to the "Checked live" section in `_system-map.md`. `[src]` = Rust source inspection, not all source paths were executed live. Full counts, route groups and live evidence: `_system-map.md`.

Legend: **CORE** = product system; **SUPPORT** = tooling/content around the product.

---

## A01. Platform runtime, boot & deployment topology — CORE + SUPPORT (`pgctl` deploy engine)

- 10 binaries: core-rs (Live+Sandbox), admin/merchant/checkout edges, fake-rails-rs, backup-daemon-rs, object-storage-daemon-rs, wal-fetch, pgctl, pg-bench. Crates 29. [src `backend-rs/bins/`, `backend-rs/Cargo.toml`]
- Core boot: CLI dispatch → config/attestation/plane fence → schema gate → pools → mTLS listener → workers after listen. [src `core-rs/src/main.rs:183-251,500-624`; `config.rs:66-157`; `pg-db/src/schema_gate.rs`; `security/plane_fence.rs`]
- Config: env + systemd `LoadCredential`/`EnvironmentFile`; schema 54; 83 migrations. [src `pg-types/src/generated/meta.rs:24`; live `systemctl cat pg-core-back`]
- Topology: Live core 4000, Sandbox core 4005, edges 4101/4102/4103, Fake Rails 4104 (Nginx 8447), backup 4090, object vault 4095, UAT 5299, Maildev 1080/1025. [live `ss -ltn`, systemd active]
- Edge BFF route tables: admin 450, merchant 126, checkout 18; core route policy 672 routes. [src `admin-edge/src/routes.rs:2496`; `merchant-edge/src/routes.rs:1911`; `checkout-edge/src/routes.rs:726`; `core-rs/routes-policy.json`]
- Deploy engine: `.env`-first `deploy/deploy.sh` → `pgctl up`; stages 1–16 incl. preflight, PKI, package/upload, firewall, storage provision, migrations/seeds, nginx/TLS, verify/watch; `--fast` dev path. [src `deploy/deploy.sh`; `pgctl/src/orchestrate.rs:1348-3195`; `fast_deploy.rs`; `fast_scope.rs`]
- Supporting binaries: `pgctl` (provision/verify/state/googledrive backup/deploy/sandbox sync/PKI), `pg-bench` (checkout/ledger benchmark). [src `pgctl/src/`, `pg-bench/src/`]
- Failure paths: boot refuses schema mismatch, wrong plane, invalid provider policy/attestation, missing mTLS certs, unreachable storage/backup configured. [src paths above; `pg-deploy-config`]
- Limits/unverified: production external TLS/ACME, multi-host deploy, state-backup/Drive restore not exercised this pass. [NOT VERIFIED]

## A02. Payment catalog & provider configuration — CORE

- Entities: gateways, versions, environments, auth, settings, credential sets, rails, rail fields, routes, flows (10 phases), steps (6 types), status rules, error maps, confirmation channels, poll policies, widgets, redirects, crypto profiles, commission profiles, velocity rules. [src `db/schema-snapshot.sql`; `pg-types/src/generated/enums.rs`; `pg-types/src/generated/meta.rs`]
- Gateway lifecycle: `DRAFT → SANDBOX_VERIFIED → PENDING_APPROVAL → LIVE → SUSPENDED/RETIRED`; version states incl. `SUPERSEDED/ROLLED_BACK`; status/health/risk fields. [src `enums.rs:1128-1317`]
- 20 provider families seeded/provisioned: `cbl_lypay, dpay, edfali, evo_pay, gpay_libya, hawelli, libyana, masrefy, moamalat, mobicash, mpgs, mypay, neompay, numo_pay, onepay, plutu, sadad, sahara, tlync, yussor`; manifests v1 under `provider-contracts/*/v1/manifest.json`; 321 docs under `docs/providers`. [src manifest JSON; live 20 gateways/routes/credentials]
- Provider policy: four separate axes deployment env / execution plane / provider source / provider env; `EMULATED_FAKE_RAILS` pairs `EMULATOR`; production Live only official production; attested testing-server Live allows emulated, official sandbox only with flag. [src `pg-provider-policy/src/lib.rs:1-17,228-268,377-427`; live `providerPolicy`]
- Routes/status resolution: visible-rails resolver applies whitelists, commission hierarchy, credential policy, health/canary, limits/daily cap, maintenance windows, scope, ranking, exclusion reasons. [src `checkout/visible_rails.rs:1-45,809-1104`; `pg-flow-engine/src/selector.rs`]
- Admin API: `/internal/admin/gateways` (20), `gateway-versions` (14), `credential-sets` (6), `rails` (8), `routes` (12), `provider-policy` (1), `commission-profiles` (5), `velocity-rules` (5), plus `options/:kind`. [src `routes-policy.json`]
- Flow engine: declarative steps HTTP/COMPUTE/RENDER/WAIT/ASSERT/BRANCH; 39 transform ops; canonical status rules; provider wire logging `gateway_wire_logs`. [src `pg-flow-engine/src/lib.rs:1-60`; `step.rs`; `gateway_wire_logs`]
- Limits: official-provider sandbox on Live flag=false; external official provider not tested; credential secrets encrypted/masked, never logged. [src `pg-provider-policy`; live providerPolicy]

## A03. Merchant onboarding & KYB — CORE

- Entry: merchant self-register/email verify/login/Google OAuth/password reset; admin-assisted join request; invitation acceptance. [src `merchant/auth_writes.rs`; `routes-policy.json` merchant auth 17, admin join-requests 19; `admin_writes/merchants.rs`]
- Onboarding: join request states `DRAFT, SUBMITTED, IN_REVIEW, INFO_REQUESTED, PENDING_CHECKER, APPROVED, REJECTED, WITHDRAWN, EXPIRED`; onboarding channels `SELF_SERVICE, ADMIN_ASSISTED`. [src `enums.rs:3457-3551`]
- KYB: document types 9 (`COMMERCIAL_REGISTRY, TAX_CERTIFICATE, ARTICLES_OF_ASSOCIATION, OWNER_ID, SIGNATORY_ID, PROOF_OF_ADDRESS, BANK_LETTER, SECTOR_LICENSE, OTHER`); doc status `UPLOADED, ACCEPTED, REJECTED, EXPIRED`; AV status `PENDING, CLEAN, INFECTED`; revalidation `OPEN, FULFILLED, CANCELLED, EXPIRED`. [src `enums.rs:3582-3781`]
- Beneficial owners roles `OWNER, DIRECTOR, SIGNATORY, CONTROLLER`; merchant status PENDING/ACTIVE/SUSPENDED/REJECTED/CLOSED; KYB status UNVERIFIED/PENDING/VERIFIED/REJECTED; risk LOW/STANDARD/HIGH. [src `enums.rs:13-132,3762-3801`]
- Documents stored in shared object vault `KYB_DOCUMENTS`; scanned by `KybScanWorker` (eicar/clamd), infected → quarantine/reject/P1 case. [src `objectStorage` namespaces; `compliance_workers/kyb_scan.rs:1-8`; live 448 KYB docs]
- Maker-checker: join approve/reject, KYB review/replacement/revalidation, merchant edits/lifecycle use approval subjects; four-eyes policy setting; guard prevents second open approval. [src `pg-domain-gov/src/subject.rs:119-162`; `core-rs/src/routes/admin_writes/users.rs:433-476`; live 999 approvals]
- Workers: `JoinRequestExpiryWorker` (5 s), `KybExpiryWorker` (6 h), `KybScanWorker` (60 s), `PeriodicScreeningWorker` (60 s). [src worker files; live core health]
- Live: 66 merchants (ACTIVE 43, PENDING 5, SUSPENDED 6, REJECTED 5, CLOSED 7); KYB VERIFIED 54/PENDING 7/REJECTED 5; 448 docs. [live admin merchants summary + DB]

## A04. Checkout, payment links, POS & payer flow — CORE

- Public pay read: `GET /internal/checkout/pay/:linkKey` (edge `/api/v1/pay/:linkKey`) returns visible rails/pay summary; `GET/POST /return/:attemptToken`; inbound `POST /inbound/:gateway/:env/:pathToken`; SSE status/log stream; sandbox inspector endpoints. [src `routes-policy.json` checkout pay 15 + return 2; `checkout/service.rs`; `checkout/sse.rs`]
- Link lifecycle: `payment_links.state` PENDING/COMPLETED/EXPIRED/CANCELLED; merchant link create/detail/attempts/cancel; admin link state; slot counter reservation (`active_locked_count`) audited by worker. [src `enums.rs:363-402`; routes-policy; `remaining_workers/consistency_audit.rs:1-10`]
- Initiate guard: 22 stages in one transaction — idempotent replay → link lock/state → app/wallet status → merchant resolution → pinned route → amounts → settlement target → merchant posture/ceiling → link slot → self-payment → watch list → screening fail-closed → confirmed match → velocity → AML rules → slot reserve → attempt group → attempt create + outbox → AML case → hold substatus → audit. [src `pg-guard/src/pipeline.rs:1-45`]
- Confirm path: submit/verify steps, OTP resend/lockout, capture/settlement-fetch, cancel, client-event; finalize single transaction with slot commit/posting/status; duplicate confirm idempotent; webhook replay duplicate detection. [src `checkout/confirm_writes.rs`; `pg-flow-engine/src/finalize.rs:1-25`; routes-policy checkout pay]
- POS: terminals ACTIVE/INACTIVE/BLOCKED; screens; screen SSE stream and cancel; merchant edge POS routes. [src `enums.rs:403-437`; routes-policy `/internal/merchant/pos` 7; `merchant-front` routes `/portal/pos`, `pos/screen/:code`]
- Collection modes: OTP_PULL, REDIRECT, EMBEDDED, PUSH_APPROVAL, QR_DISPLAY, PAY_CODE, DEEP_LINK, MANUAL, HYBRID; 20 provider manifests all expose 12 operations. [src manifests; `enums.rs:1558-1622`]
- UI: checkout-front routes `/pay/:linkKey`, `/pay/status`, `/verify/certificate/:publicId`; sandbox test assistant in checkout page. [src `checkout-front/src/router/index.ts`; live `/pay/:linkKey` 200]
- Live: 8,500 links; 14,915 attempts; 7 CREATED; checkout edge 18 routes; pay summaries 200. [live DB + HTTP]

## A05. Payment states, failure paths & recovery — CORE

- 14 statuses; full transition table in `_system-map.md` §3; governance adds CREATED→SUCCEEDED/FAILED; self-edge idempotent; terminal refuses movement. [src `pg-domain-flow/src/transition.rs:34-181`; `status.rs:20-35,102-113`]
- Substatuses: `AML_HOLD, AML_VOID, SUSPENSE_SETTLEMENT, FINALIZING, OPERATOR_RESOLVED_SUCCEEDED, OPERATOR_RESOLVED_FAILED`. [src `status.rs:293-345`]
- Success-rate denominator: success = SUCCEEDED/PARTIALLY_REFUNDED/REFUNDED/DISPUTED; counted adds FAILED/UNKNOWN; others excluded. [src `status.rs:218-260`; live stats endpoint]
- Timeout/5xx/missing output on money step → `UNKNOWN`, never retried; poll worker escalates stale UNKNOWN to P1 case after window (24 h default), never auto-fails. [src `pg-flow-engine/src/step.rs:9-12`; `pg-workers/src/poll.rs:8-10,46-47,667`]
- Expiry sweeper: asks gateway when supported; refuses AML-held/terminal; past point-of-no-return → UNKNOWN; conditional terminal writes. [src `expiry.rs:1-8`]
- Duplicate prevention: checkout idempotencyKey replay; unique `(link,idempotency_key)` + P2002 replay; `attempt_groups_single_success`; inbound dedupe; finalize single-writer claim. [src `initiate_writes.rs:16,223-225,1782`; `schema-snapshot.sql:3030,10432-10435`; `finalize.rs:1-25`; `inbound_writes.rs:370,508`]
- Insufficient funds: Fake Rails failure mode + magic inputs → provider outcome `TERMINAL_DECLINE`/`FAILED`; limit exceeded similar. [src `fake-rails-rs/src/chaos.rs:17-38`; `contracts_data.rs:437`; `pg-flow-engine/src/step.rs:1623-1637`]
- Circuit breaker: route/gateway health HEALTHY/DEGRADED/OPEN_BREAKER; excluded from visible rails; DEGRADED canary; worker every 60 s; override maker-checker. [src `gateway_health.rs:16,475-500`; `visible_rails.rs:1092-1104`]
- Late success/suspense: failed/expired then success is booked + P2 late-success case; slot already used → `SUSPENSE_SETTLEMENT` + refund draft + P1 case. [src `finalize.rs:1-25,169-175`]
- Operator recovery: attempt inquiry `POST /internal/admin/attempts/:id/inquire`; operator case actions `MARK_SUCCEEDED/MARK_FAILED/CLOSE_CASE`; substatus operator-resolved. [src routes-policy; `operator_cases.rs` actions; `status.rs:297-320`]

## A06. Ledger & money engine — CORE

- Double-entry ledger: `journal_entries` + `journal_lines` (monthly partitions + v2 partitions, 75 partitions live); `gl_accounts` 11 types (`TREASURY, GATEWAY_CLEARING, MERCHANT_WALLET, PLATFORM_INCOME, PROVIDER_FEE_EXPENSE, GATEWAY_FEE_EXPENSE, GATEWAY_FEE_ACCRUAL, COMMISSION_RECEIVABLE, AML_HOLD, CHARGEBACK_RESERVE, SUSPENSE`); 8 journal ref types. [src `enums.rs:438-603`; `schema-snapshot.sql`; live 75 partitions]
- Posting pipeline: entry → resolve accounts → route shards (`fnv1a(refId) % width`; wallet debits shard 0) → lock/update shards + reserve sequence → insert lines with shard_seq in one `unnest` → outbox; all in caller's transaction; Decimal only. [src `pg-ledger/src/poster.rs:1-18,107-128`; `lib.rs:1-40`]
- Shards/checkpoints: `gl_account_shards` (line_seq, balance), per-shard `gl_shard_checkpoints`, append-only `gl_shard_repairs`; invariant worker + checkpoint worker; scaler widens hot accounts; auto-repair PARITY ≤ 100.0000 after 3 failures. [src `platform_workers/ledger.rs`; `checkpoint.rs`; `remaining`; `worker_runtime.rs:842-876`; live 129 GL accounts, 2,847 shards, 2,847 checkpoints]
- Currency/context: `LEDGER_STRICT_CONTEXT`; currency snapshots on attempts/wallet; currency mismatch report command; all money `Decimal`/`NUMERIC(18,4)`; append-only triggers on journal/audit. [src config keys; `pg-ledger`; `migrations/20261105090000_append_only_ledger_guards/migration.sql:92-124`; `core-rs/src/...`; live unbalanced entries 0]
- Daily projections: `rm_ledger_daily_balances`, `rm_merchant_daily_stats`, `rm_route_daily_volumes`; `apply_entry_to_daily_balances`. [src `meta.rs`; `pg-ledger/src/projection.rs`]
- Review surfaces: admin `/internal/admin/finance` 18 routes (journal entries, GL accounts/lines/shards/repair, profitability, liquidity, invariant check); UI admin `/finance/*`, `/wallets/:id`, `/transactions`. [src `routes-policy.json`; `admin-front/src/router/index.ts`]
- Live: 13,546 journal entries, 57,796 lines, 0 unbalanced, 2,847 shards/checkpoints, 0 repairs, 129 GL accounts. [live DB]

## A07. Payouts, refunds, disputes & reconciliation — CORE

- Cash-outs: `cashout_requests` states PENDING/REJECTED/PROCESSING/COMPLETE/SUBTRACTED; merchant create/list; admin list/process via approval; treasury legs carry wallet currency. [src `enums.rs:963-1007`; routes-policy cashouts; live 160 cashouts]
- Adjustments/refunds: `AdjustmentType` CHARGEBACK/REFUND/MANUAL_CREDIT/MANUAL_DEBIT/CORRECTION/CASHOUT_SUBTRACTION; states DRAFT/PENDING_REVIEW/APPROVED/EXECUTING/EXECUTED/REJECTED; admin create/reverse; merchant external refund; flow phases REFUND/VOID; sandbox refund three-phase ops recovered every 10 s. [src `enums.rs:863-962`; routes-policy; `pg-flow-engine/src/engine.rs:1397-1460`; `worker_ports/sandbox_refund_recovery.rs:24-43`; live 657 adjustments]
- Disputes/chargebacks: sources WEBHOOK/STATEMENT/MANUAL; statuses OPENED/EVIDENCE_REQUESTED/EVIDENCE_SUBMITTED/WON/LOST/EXPIRED/WITHDRAWN; evidence JSON + `dispute_attachments`; admin intake/evidence/attachments; merchant respond/attachments; chargeback adjustment + reserve GL account. [src `enums.rs:4842-4931`; `schema-snapshot.sql:3556-3574`; routes-policy disputes 11 admin/7 merchant; live 203 disputes]
- Sandbox dispute simulator: simulate-dispute creates open dispute for SUCCEEDED/PARTIALLY_REFUNDED/DISPUTED; resolve WON/LOST (notes only, no evidence upload); LOST chargeback capped at remaining unrefunded principal and nets commission reversals; WON restores status. [src `sandbox/writes.rs:5449-5615,5938-5970`]
- Reconciliation: statement sources (API/SFTP/UPLOAD) with optional cron; runs/items; results MATCHED/AMOUNT_MISMATCH/MISSING_AT_GATEWAY/MISSING_LOCALLY/DUPLICATE; upload + parse CSV/MT940/CAMT.053 via background job; `auto_post`; export/statement. [src `enums.rs:2928-2962,3177-3220`; `pg-domain-recon/src/lib.rs`; `remaining_workers/statement_schedule.rs:1-10`; routes-policy reconciliation 10; live 160 runs, 3,677 matched / 100 other items]
- Limits: XLSX statements rejected `XLSX_PARSER_UNAVAILABLE`; only CSV/MT940/CAMT.053. [src `background_jobs.rs:66,712,1127`]
- Workers: `BackgroundJobWorker` (2 s), `StatementScheduleWorker` (5 m), `CommissionNettingWorker` (dry-run default true), `SandboxRefundRecoveryWorker` (10 s). [src worker files; live health]

## A08. Governance, approvals & audit — CORE

- Approval requests: 33 subject types; states DRAFT/PENDING_REVIEW/APPROVED/EXECUTED/REJECTED/EXPIRED; modes STANDARD/EMERGENCY_RATIFICATION; maker≠checker enforced; checker domain roles; one open request per subject partial unique index; expiration worker; approve/reject/withdraw/extend-emergency. [src `pg-domain-gov/src/subject.rs:119-162`; `approval.rs:224-330`; `schema-snapshot.sql:10378-10387`; routes-policy approvals 9; `expiry_housekeeping.rs`]
- Execution dispatch: `pg-gov-exec` subjects commerce, finance, compliance, gateway, evolution, access roles, storage, support; execution sits in one transaction with ledger/outbox/audit. [src `crates/pg-gov-exec/src/{commerce,finance,compliance,gateway,evolution,access_roles,storage}.rs`]
- Audit trail: `audit_log` append-only; `audit_outbox` shipped to dedicated audit DB (`AuditShipperWorker` 500 ms); daily signed hash-chain anchors (`AuditChainAnchorWorker` 24 h); `audit_chain_anchors` append-only; client export route audited; route `audit` metadata and checklist reasons. [src migrations `20261105090000`, `20261109180000`; `lifecycle_workers/audit_shipper.rs`; `compliance_workers/audit_chain_anchor.rs`; routes-policy `/internal/admin/audit/client-export`; live audit_log 3,819; audit_outbox 33]
- Checklist/safeguards: approval/export/critical actions carry checklist; Guide has 27 safeguard cards/123 items; admin setting `ADMIN_SHOW_CHECKLISTS`/`ADMIN_SHOW_HELP_PANELS`. [src `admin-front` guide meta; `deploy/deploy.local.env` flags true; live]
- Live: 999 approvals (171 pending, 741 executed, 60 expired, 21 rejected, 6 approved); pending by subject: ADJUSTMENT 125, OPERATOR_CASE 41, GATEWAY_VERSION 2, MERCHANT 2, AML_CASE 1. [live API + DB]

## A09. AML, compliance & confidentiality — CORE

- Screening: statuses NOT_SCREENED/CLEAR/POTENTIAL_MATCH/CONFIRMED_MATCH; subjects MERCHANT/BENEFICIAL_OWNER/END_CLIENT/PAYMENT_ATTEMPT; triggers ONBOARDING/PERIODIC/LIST_UPDATE/OWNER_CHANGE/TRANSACTION/MANUAL; result CLEAR/POTENTIAL_MATCH/CONFIRMED_MATCH/ERROR; lists SANCTIONS/PEP/ADVERSE_MEDIA/INTERNAL_WATCHLIST; disposition UNREVIEWED/FALSE_POSITIVE/TRUE_MATCH/ESCALATED. [src `enums.rs:3802-4051`]
- AML rules: 7 rule types (SINGLE_AMOUNT, CUMULATIVE_WINDOW, STRUCTURING, RISK_TIER, COUNTERPARTY_COUNTRY, RAIL, MERCHANT_DIRECT_AMOUNT); actions HOLD/FLAG/BLOCK/CASE_ONLY; severities LOW–CRITICAL; guard evaluator ordered first hit. [src `pg-guard/src/aml.rs:1-10,83-111`; `enums.rs:4052-4186`]
- AML cases: states OPEN/IN_REVIEW/PENDING_CHECKER/RELEASED/REJECTED_VOID/FROZEN/ESCALATED_STR; evidence via `aml_case_evidence` + object vault `AML_CASE_ATTACHMENTS`; admin propose/evidence/review; `AmlMonitoringWorker` daily sweep. [src `enums.rs:808-862`; `compliance_workers/aml_monitoring.rs`; routes-policy admin/aml 67; live 133 cases, 5 rules]
- Hold/release flow: guard `substatus=AML_HOLD` keeps slot, no escrow before capture; release/void via governance `finalize_aml_attempt` (CREATED→SUCCEEDED/FAILED; AML_VOID substatus); release requires escrow; ledger templates AML_RELEASE/AML_VOID. [src `pipeline.rs:33-45,1130`; `pg-gov-exec/src/finance.rs:2406-2490,2567-2778`; `templates.rs:17,397`]
- Confidentiality: admin AML reads require COMPLIANCE/MLRO or `aml:read`/`aml:write`/`*`; operator cases hide AML-confidential cases and return `403 CASE_CONFIDENTIAL`; no-tipping-off guard blocks AML markers/case confidentiality to merchant/customer; no AML logging of payloads. [src `admin_aml.rs:1-15`; `admin_operations/support.rs:214`; `operator_cases.rs:8,969`; `pg-domain-comms/src/tipping_off.rs:66-84,146-205`]
- Incidents: severity SEV1–4; status DETECTED→TRIAGED→DECLARED→CONTAINED→MONITORING→RESOLVED→POSTMORTEM→CLOSED; categories; timeline/responders/actions/links/communications; report endpoint; admin 16 routes. [src `enums.rs:4432-4841`; routes-policy admin/incidents 16]
- Regulatory reports: see A10. Live: 6 reports, 5 reporting rules, 5 AML rules. [live API/DB]

## A10. Regulatory reporting & report engine — CORE

- Report studio SDK: `pg-report-engine` spec model/normalisation/limits/hash/decimal transforms/SQL compiler/read-only executor/transform pipeline/database-free preview/compatibility/PII-authority inference/Layer 1–3 verifier/transcripts/chrome/assets. [src `crates/pg-report-engine/src/lib.rs`; `design/22...` not used; source modules]
- Admin report routes 31; merchant report routes 23; merchant reporting governed by `merchant_reports.policy` setting (enabled/assetsEnabled) and per-merchant rate/suspension/execution audit tables. [src routes-policy; `merchant_report_*` tables; `admin_report_engine`, `merchant/report_writes.rs`]
- Read-only execution: parameterised SELECT per dataset; `REPEATABLE READ READ ONLY`; blocks mutation/DDL; layer verification PASSED/FAILED/SKIPPED; preview mock vs live; opaque sandboxed Paged.js client preview/print. [src `pg-report-engine/src/lib.rs`; `admin_report_engine/writes.rs`; admin UI `/reports/*`]
- Regulatory schemas: 7 provisional CBL baselines (STR/LTR XML, PSP-M/AML-Q/AML-A XLSX, INC DOCX); schema states DRAFT/PROVISIONAL/PENDING_APPROVAL/CONFIRMED/SUPERSEDED/ARCHIVED; XML compile/validate; XLSX template upload/analyze/bind; DOCX narrative; output validation status NOT_GENERATED/PROVISIONAL_SCHEMA/VALIDATED/INVALID; filing adapters MANUAL/HTTP; external submissions PENDING/SUBMITTED/FAILED/ACKNOWLEDGED/REJECTED. [src `pg-compliance/src/{baseline_schemas,baseline,gate,generator,xml}.rs`; `pg-office/src/lib.rs`; `enums.rs:4187-4431,5207-5311`]
- Filing gate: only CONFIRMED schema can file; provisional → `409 REPORT_SCHEMA_NOT_CONFIRMED`/`REPORTING_RULE_PROVISIONAL`; approved bytes hash must match else `OUTPUT_STALE`; `RegulatoryReportWorker` drafts only, never files. [src `pg-compliance/src/gate.rs:1-13,160-260`; `regulatory_report.rs:1-6`]
- Limits: `SERVER_PDF` → `501 SERVER_PDF_NOT_CONFIGURED` (client Paged.js only); provisional baselines cannot file until confirmed; report engine 501 parity only for SERVER_PDF. [src `admin_report_engine/writes.rs:30-33,2724-2727`; `PARITY.md:58-59`]
- Live: 6 regulatory reports (4 DRAFT, 2 SUBMITTED; types PERIODIC_RETURN 4, SUSPICIOUS_ACTIVITY 2); 5 reporting rules; 31 admin + 23 merchant report routes. [live API/DB + routes-policy]

## A11. Operators, cases & monitoring — CORE

- Operator cases: 7 `OperatorCaseKind` values (UNKNOWN, HELD, CONFLICT, MISMATCH, LATE_SUCCESS, MANUAL_REVIEW, UNMATCHED_STATEMENT); states OPEN/IN_PROGRESS/PENDING_CHECKER/RESOLVED; priorities P1/P2/P3 (SLA defaults 4/24/72 h); resolution codes 8; code-owned catalog 64 distinct `def!` codes (source doc says 66) with confidentiality NORMAL/CONFIDENTIAL/AML and action sets. [src `enums.rs:3053-3176`; `admin_operations/operator_cases.rs:5-11,100-180`; `pg-workers/src/cases.rs:144-188`]
- Case sink: keyed insert dedupe, source-clear auto-resolution, events/links append-only, details/title, assignment, bulk actions, CSV export. [src `operator_cases.rs`; `pg-workers/src/cases.rs`; `operator_case_events`/`links`; migration guards]
- Platform monitor: 60 s standard + money-path checks create one keyed case per condition and record clearing; checks include backup, workers, checkpoint age, outbox age, KYB backlog, journal default rows, certs, redis, stale unknown, refund unscheduled, object storage, communication unconfigured. [src `pg-workers/src/monitor.rs:1-8`; `monitor_checks.rs`; dashboard live counts]
- Deadlines: `DeadlineWorker` 5 m rules for operator/AML/join/dispute/cash-out SLAs, emergency ratification/lapse, report overdue; `deadline_stages` ensures exactly-once. [src `lifecycle_workers/deadline.rs:1-12`; `deadline_stages`]
- Admin dashboard/ops: `/stats/overview`, `/operations/metrics`, `/system/jobs-outbox/*`, `/system/notifications`, `/routes/health`, `/approvals`, `/operator-cases`; UI `/dashboard`, `/operator-cases`, `/system/jobs-outbox`. [src routes-policy; `admin-front/src/router/index.ts`; live 1,176 cases]
- Live: 1,176 cases (417 open, 157 in progress, 41 pending checker, 561 resolved; P1 747/P2 386/P3 43; 835 unassigned, 546 overdue); jobs/outbox summary healthy (outbox 0, jobs24h 0, failed notifications 28, 2,847 shards behind 0). [live API + DB]

## A12. Fake Rails emulator & Sandbox execution plane — CORE

- Sandbox plane: separate core process :4005 + separate DB `payment_gateway_sandbox` + plane fence `system_execution_plane=SANDBOX`; separate object vault plane paths and KEKs; core Live plane row `LIVE`. [src `pg-provider-policy`; `security/plane_fence.rs`; `pg-objstore/src/plane.rs`; live DBs]
- Sandbox routes: 30 merchant routes, 24 admin routes, 14 fake-rails proxy routes: overview/studio summaries, seed-demo, seed-history, reset, wallet balance/status/simulate-cashout, payment refund, simulate/resolve dispute, webhook test-ping, reconciliation import, Fake Rails account/clearing/scenario/transaction/webhook/statement operations, global reset. [src routes-policy `/internal/sandbox/*`; `sandbox/writes.rs`]
- Sandbox UI: merchant `/portal/sandbox/*` (26 routes) and `/portal/sandbox/mirror/*` aliases to Live screens; admin `/sandbox/*` (39 routes incl. fake-rails + mirror). [src `merchant-front/src/router/index.ts`; `admin-front/src/router/index.ts`]
- Sandbox provider seeding: `seed sandbox-providers` provisions 20 emulated provider families with independent credentials sealed in Vault, credential check verified, idempotent, plane-guarded; Live testing-server seed `seed testing-live-providers` requires testing server + valid signed attestation and DB plane LIVE. [src `core-rs/src/seed/sandbox_providers.rs:1-66`; `main.rs:342`; live 20 providers both DBs]
- Fake Rails emulator: 20 provider families, 10 failure modes (terminal decline insufficient funds, limit exceeded, wrong OTP retryable, HTTP 500 gateway fault, timeout hang, socket reset, malformed 200, HTTP 429, amount rounding mismatch, conflicting webhook vs inquiry), magic inputs for deterministic faults, chaos/scenario/preset APIs, accounts/holds/movements/clearing/statements/webhooks/refunds, tester portal. [src `fake-rails-rs/src/{chaos,contracts_data,rails,accounts,statements,webhook,refunds}.rs`; `provider-contracts`; live 201 accounts, 14,264 transactions, 20 scenarios]
- Confirmed limits: Sandbox dispute simulator WON/LOST notes only, no evidence upload; partial-refund unsupported for some sandbox paths (`PARTIAL_REFUND_NOT_SUPPORTED`); official provider sandbox on Live flag false; external official-provider certification NOT VERIFIED. [src `sandbox/writes.rs:5938,3100-3108`; live providerPolicy]
- Live: Sandbox DB 20 gateways/20 routes/1 merchant/1 attempt/10 users/1 wallet (concurrent activity); Live DB 20 gateways all EMULATED_FAKE_RAILS/EMULATOR, 56 gateway_auth, 60 confirmation channels, 20 credential sets. [live DB]

## A13. Object storage, backup & disaster recovery — CORE + SUPPORT daemons

- Object vault: `object-storage-daemon-rs` mTLS :4095; routes `/v1/health`, `/v1/blobs/*`, `/v1/planes/{plane}/blobs/*`, `/v1/trash/*`, `/v1/purge-trash`, `/v1/list/*`; `pgos1`/`pgos2` sealed blobs; per-plane KEK; plane ACL; fail-closed selection in production. [src `object-storage-daemon-rs/src/main.rs:719-936`; `pg-objstore/src/{lib,plane,pgos1}.rs`]
- Control plane: `storage_objects`, `storage_object_locks`, `storage_object_access_logs` (append-only), 9 namespaces (KYB_DOCUMENTS, RECON_STATEMENTS, REGULATORY_REPORTS, REPORT_STUDIO_ASSETS, MERCHANT_STATEMENTS, DISPUTE_EVIDENCE, AML_CASE_ATTACHMENTS, SYSTEM_BRAND_ASSETS, BACKUP_ARTIFACTS), statuses STAGING/QUARANTINE_PENDING_AV/QUARANTINE_REJECTED/ACTIVE/PURGED, AV scan statuses, retention/legal hold; maintenance worker 60 s; admin 7 routes. [src `enums.rs:5447-5636`; routes-policy object-storage 7; `platform_workers/object_storage.rs`; live 608 ACTIVE objects]
- Backup daemon: mTLS :4090 `pg-native` engine; PGBKv3 chunked encrypted envelope (PGBKv2 readable); full/delta/WAL archive, catalog, policy, jobs/drills, object-storage manifest/escrow `restore-objects`; `wal-fetch` restore command. [src `backup-daemon-rs/src/{main,crypto,server,object_storage}.rs`; routes `/v1/{overview,backups/trigger,runs,drills,drills/run,policy,wal/*}`]
- Admin surfaces: `/system/backups/{overview,catalog,trigger,policy,drill}`, `/object-storage/{summary,objects,access-logs,legal-hold,maintenance}`; UI `/system/backups`, `/system/object-storage`. [src routes-policy; `admin-front/src/router/index.ts`]
- Live: object storage REMOTE_MTLS healthy, KEK v1, 608 ACTIVE objects, 608 locks, 0 quarantine/scrub errors; backup engine pg-native healthy, WAL archive lag 0, targets healthy. [live APIs]
- Unverified: remote S3/Drive state backup, two-host restore drill, `SERVER_PDF`-like external? no; cross-host DR NOT VERIFIED. [see map §10/#12]

## A14. Evolution: dynamic config, workers, flags, policies & events — CORE

- Dynamic config: `config_definitions`, `config/v1/{definitions,values,history,rollback}`, overrides require `CONFIG_DEFINITION_OVERRIDE` approval for governed keys; feature flags `feature_flags` GET/PUT `:key` (rules_json evaluator); worker controls `worker_controls` GET/PUT `:name` (enabled, interval, batch, concurrency, dry_run, paused_until, version), approval execution `WORKER_CONTROL`/`FEATURE_FLAG`/`CONFIG_DEFINITION_OVERRIDE`; policies calendar + retry. [src `core-rs/src/routes/admin_evolution.rs:1-15,210-245,402-439`; `pg-gov-exec/src/evolution.rs`; `routes-policy` config 5, flags 2, workers 2, policies 3; `pg-domain-gov/src/subject.rs`]
- Lazy built-in seed: `ensure_evolution_seeded` inserts config defs/worker controls/default flags/retry/SLA policies on first read; live tables 0 rows until first use. [src `admin_evolution.rs:402-439,653`; live 0 rows]
- Sandbox sync: `POST /internal/admin/sandbox/sync` → `pgctl sandbox sync` allowlisted reference/catalog tables, blocks PII/ledger, validates LIVE→SANDBOX, streams COPY into staging and upserts, writes `sandbox_sync_audits`, bumps `live_sync_revision`. [src `pg-config/src/sandbox_sync.rs:13,55-58`; `pgctl/src/sandbox_sync.rs:17,250,418`; `migrations/20261113120000_v38_sandbox_execution_plane/migration.sql:26`; routes-policy]
- Events/SSE v2: checkout SSE ring buffer with `Last-Event-ID` replay (`checkout/sse.rs`); merchant external `/external/events`, `/events/schema`, `/openapi.json`; webhook delivery attempts; `core-rs/src/routes/merchant_evolution.rs`. [src routes-policy merchant external 16; `checkout/sse.rs`; `merchant_evolution.rs`]
- Admin UI: Platform Settings (EvolutionConfigTab, EvolutionFlagsPoliciesTab), Jobs & Outbox (RuntimeWorkersOpsTab, Sandbox Sync), Reconciliation MT940/CAMT preview; merchant DeveloperEvents. [src `admin-front`/`merchant-front` pages; live portals]
- Limit: live seeding state 0 rows; live UI edit journey NOT VERIFIED in this pass. [live DB; NOT VERIFIED]

## A15. Security, identity, access & sessions — CORE

- Admin roles 7 + 58 authority keys + custom access_roles; merchant roles 3 + 17 authorities; UI projection; maker/checker flags; role/authority assignment guarded by `role:assign`, admin users approval flow single-open; authorities enforced by core, edge advisory. [src `cli/admin.rs:65-188`; `admin_authorities.rs:66-149`; `authorities.rs:28-150`; `core-rs/src/routes/admin_writes/users.rs:26-27,433-476`; `pg-domain-auth/src/admin_authorities.rs:1-13`]
- Sessions: Ed25519 EdDSA v2 signing + HS256 dual-accept, JWKS `/internal/auth/jwks.json`, introspect `/internal/auth/introspect`, refresh families/reuse detection, revocation table/Redis; TTLs `SESSION_REFRESH_TTL_SECONDS`; MFA guard `403 MFA_REQUIRED`, pre-MFA allowlist; sensitive merchant prefixes. [src `session_v2.rs:1-7,38-92`; `core-rs/src/security/mfa.rs:61-193`; routes-policy internal/auth 2, admin auth 10, merchant auth 17]
- Cookie/CSRF: cookie sessions require session-bound `x-pg-csrf` (SHA-256 of token) for unsafe methods; static marker rejected. [src `pg-domain-auth/src/cookie.rs:11-29,139-172`]
- API tokens: v1 `pg_live_`/`pg_test_`; v2 `pg_<plane>_<publicId>_<secret>` HMAC; scopes v1/v2; IP allowlist; only `/internal/merchant/external/*` is token-reachable; token expiry notices worker; live access-token admin summary/global list routes. [src `api_token.rs:8,27,269-384`; `merchant.rs:1174-1187`; `authorities.rs:51-66`; routes-policy access-tokens 2]
- Transport/secrets: internal mTLS (core/edges/daemons, PKI ECDSA CA/leaves/CRL reload), mTLS peer CN/SAN checks; KMS master key + Vault v2 bound AAD; credentials sealed; log redaction/PAN/CVV rejection; rate limiters (Redis sliding/fixed windows, login/MFA throttles, edge limits); RLS policies/tenant roles exist (core runtime `BYPASSRLS` cross-tenant with explicit `merchant_id` filters). [src `pg-mtls`, `pg-crypto`, `pg-redis`, `pg-domain-auth/src/throttle.rs`, `pg-db/src/rls.rs`, `core-rs/src/security`; live 7 access roles/82 rows]
- Live: dev-admin@payment-gateway.local role COMPLIANCE login 200; dev-checker@payment-gateway.local MLRO and dev-merchant@payment-gateway.local MERCHANT_ADMIN are the dev-user plan defaults (`cli/admin.rs:301-315,705-717`); dev-merchant login 200 once then repeated login 429 rate limiter. No secret values recorded. [src + live]
- Unverified: full role matrix live tests, CRL reload, external official mTLS; NOT VERIFIED beyond source + partial live.

## A16. Communication & external integrations — CORE

- Email: SMTP transport (TLS/STARTTLS/NONE, timeout, allow-insecure), notification templates (62 live), queued notifications in `notifications` (4,470 live: delivered 2,663, suppressed 1,760, failed 28, sent 19), 5 s outbox-notification worker; admin test-email route. [src `lifecycle_workers/notification.rs:18-20,820-884`; `outbox_notification.rs`; `routes-policy` settings communication test-email; live communication status email enabled ENV_BOOTSTRAP last SENT]
- SMS: signed webhook transport + `SmsMode` OFF/AUTH_ONLY/CRITICAL_ONLY/ALL (default CRITICAL_ONLY), default template codes 6; not configured live (missing webhookUrl/webhookSecret). [src `pg-domain-comms/src/lib.rs:79-138`; `sms.rs`; live status]
- In-app/notifications: bilingual EN/AR templates, confidentiality class PUBLIC/MERCHANT/INTERNAL, no-tipping-off guard, notification retry/requeue admin routes; preference `communication.policy`. [src `pg-domain-comms/src/{lib,template,tipping_off}.rs`; `admin/settings` routes]
- Merchant outbound webhooks: endpoints + deliveries + attempts, Standard Webhooks signing (current+previous secret during rotation), pinned public egress/no redirects, retry backoff, disable after failures, `MerchantWebhookWorker` 2 s; API + external endpoints; live 0 endpoints. [src `lifecycle_workers/merchant_webhook.rs:1-8`; `webhook_fanout.rs`; routes-policy merchant webhooks 9 + external 5; live DB 0]
- Google OAuth: PKCE state/exchange/callback, one-time login ticket, identity table; live disabled (`GOOGLE_AUTH_ENABLED=false`). [src `merchant/auth_writes.rs:3811-4254,4889-5054`; live config + `/auth/me`]
- Gateway egress: mTLS client cert, auth methods 10 (API key, tokens, signature, OAuth2 client credentials, mTLS...), token cache, 2 MiB cap, pinned DNS/allowlist, Fake Rails scoped headers. [src `pg-flow-engine/src/adapters/egress.rs`; `pg-egress/src`; `enums.rs:1318-1422`]
- Live: Maildev 1080 18 messages, SMTP 1025 active; email status configured; SMS disabled; Google disabled. [live]

## A17. Portal surfaces (Admin, Merchant, Checkout, Fake Rails) — CORE UI

- Shared design system: `@pg/ui` (package `packages/ui`) Vue 3.6 Vapor primitives/tokens/provider; all four portals consume via Vite/TS alias; UI governance tests (`ui:audit`, `ui:icons:check`, `ui:typecheck`, `ui:test`). [src `packages/ui/`, `AGENTS.md` UI governance; `*/vite.config.ts`]
- Admin (`admin-front`): 119 routes, 36 top-level route groups; key product screens: dashboard, merchants/merchant360, join-requests, KYB, wallets, applications, transactions, approvals, users/roles, audit, AML cases/screenings/rules/reports/reporting-studio, incidents, filing-adapters, operator-cases, disputes, adjustments, cashouts, reconciliation, finance/pricing/profitability/liquidity/journal/invariant, credential-sets, gateways/wizard/ai-import, rails, routes, reports catalog/studio/chrome/migrations/merchant-reports, settings/platform/checkout-help, system/backups/jobs-outbox/object-storage, guide, academy, 39 sandbox routes. [src `admin-front/src/router/index.ts`; route authorities map `utils/routeAuthorities.ts`]
- Merchant (`merchant-front`): 58 routes — public landing/auth/verify/reset, portal dashboard, onboarding, guide/developers, wallets, statements, applications, links, POS + screen, payments, disputes, cashouts, developers tokens/webhooks/events, reports (+studio/chrome/migrations), credentials, team, 26 sandbox routes. [src `merchant-front/src/router/index.ts`]
- Checkout (`checkout-front`): 5 routes — payer pay page, pay status, verify certificate page; sandbox inspector embedded in pay page. [src `checkout-front/src/router/index.ts`; `components/sandbox/SandboxCheckoutInspector.tsx`]
- Fake Rails tester portal (`fake-rails-front`): 18 routes — login, dashboard, providers list/detail docs, merchants, transactions, accounts, scenarios, chaos-matrix, webhooks, statements, diagnostics, help, hosted redirect/widget frames. [src `fake-rails-front/src/router/index.ts`]
- Live: all four portals return 200 with expected titles; UAT and Maildev 200; API/DB-backed admin/merchant checks pass; browser UI journeys not exhaustively clicked (NOT VERIFIED). [live]

## A18. Guide, Academy, Companion, UAT Studio & engineering tooling — SUPPORT

- Admin Guide: generated deterministic content; 15 books, 148 articles (EN + AR), 173 glossary terms, 27 safeguard cards/123 checklist items, 36 situations, 8 reading paths, 75 quick answers, 3 data blocks, 33 context-map screens, 19 error codes, 140 edge cases; in-app search palettes, context help drawer, reference popovers, encrypted/report reader. [src `admin-front/src/content/guide/generated/meta.json`, `admin-front/src/components/guide/`, `admin-front/src/pages/guide/`]
- Academy: 8 tracks, 12 modules, 58 lessons, 116 checks, 242 exam-pool questions (49 critical), 18 labs, 104 lab tasks, 8 exams, 13 drills, 7 pages; server-graded exams, cooldown/eligibility, progress merge, certificates (opaque public IDs, revoke/verify via checkout public route `/api/v1/verify/certificate/:publicId`), team view/export. [src `academy meta.json`; `routes-policy` admin/academy 9, checkout academy 1; `core-rs` academy handlers; live `academy_certificates` table]
- Companion (`companion-app`): offline Android Guide+Academy snapshot bundle 2,499,791 bytes, manifest schema 1 appId `ly.paymentgateway.companion`; same content counts; self-contained markdown/search/progress/labs/simulators/practice exam; content check/typecheck/tests/build commands per `AGENTS.md`. [src `companion-app/public/content/manifest.json`; `companion-app/README.md`]
- UAT Studio (`uat-studio`): standalone Bun server + SPA; 18 acts, 80 steps, 550 sub-checks, 33 workers, 26 transcripts, 27 safeguards, 145 routes, 9 known bugs, 10 Rust deviations, 27 Data Lab actions, 9 Evolution features; API `/api/health`, `/api/catalog`, `/api/runs*`, probes; Data Lab server actions via `dataControl.ts`; live 5299 (no auth) and nginx 8448 basic auth. [src `uat-studio/catalog/*`, `uat-studio/server/index.ts`, `server/dataControl.ts`; live `/api/health`]
- Provider contracts/documentation: 20 manifests, schema, 321 files under `docs/providers`; generator/check under `scripts/provider-contracts/`. [src paths; live contract files]
- Engineering tooling: `pgctl` deploy/verify/state/sandbox/backup ops, `pg-bench` load/capacity benchmarks, Rust workspace tests (944 source files, 820 test-bearing), golden vectors + route inventory + schema snapshot/codegen gates. [src `backend-rs/tools/`, `backend-rs/tests/golden-vectors/`, `backend-rs/README.md`; `AGENTS.md` verification list]
- Live: UAT `/api/health` 200 summary above; portal 200; no Data Lab action executed in this pass (NOT VERIFIED; Phase 0 Data Lab investigator scope). [live]

---

## Supporting vs product summary

- **CORE product:** A01 runtime (product services; `pgctl` deploy engine is supporting), A02–A17.
- **SUPPORTING tooling/content:** `pgctl` deploy engine, `pg-bench`, provider-contract generator/docs, Guide/Academy content generation, Companion app, UAT Studio (A18), test/benchmark tooling.
- **Test-only plane (shipped feature):** A12 Sandbox plane + Fake Rails emulator (core product feature used for UAT/Sandbox; not real money).

## Gaps / NOT VERIFIED (this pass)

- All 27 UAT Studio Data Lab actions runtime behaviour → NOT VERIFIED here.
- Full browser walk/click of Admin/Merchant/Checkout/Fake Rails pages and authority gating → only HTTP/auth/API/DB checks performed.
- External official-provider sandbox/live certification, real Google OAuth, real SMS delivery → NOT VERIFIED (disabled/unconfigured locally).
- Live two-host backup/object-storage restore drill, production TLS → NOT VERIFIED.
- Source-inspected paths (worker internals, breakers, filing gate, sandbox dispute) not each exercised live; code evidence given.
