# UAT Studio v3.2 — Complete System Gate & Narrative Plan (For OpenCode)

**Target Repository:** `payment-gateway-monolith` (on top of `edb5bbaf`+, Rust/ntex + PostgreSQL 18 + Bun/Vue Vapor)
**Mission:** Deliver a clear, logical, newcomer-friendly UAT gate covering **100% of the Payment Gateway Monolith** — every binary, CLI command, worker, watcher, engine, page, form, dialog, table, metric, statistic, provider protocol, and failure path — where an engineer on Day 1 sees one real payment work in the first 15 minutes and then builds mastery step by step all the way to Production Go-Live Sign-Off.

---

## 1. Core Principles

1. **Explain first, cover everything.** Each step says what the thing is, why it exists and what happens out of sight, in plain words, before asking for a click. Assume nothing and repeat nothing. Concise means no wasted words, never fewer facts.
2. **Cause and effect.** One real payment comes first. Each later chapter answers the question the previous one raised. Features are grouped by what they do, never by release history (Evolution v2 is only a filter tag).
3. **No fixed recipe.** A money trace, a form walkthrough, a fault drill, a dashboard audit or a command runbook are examples of shapes, not a closed list. Hidden events stay visible in plain words; code paths, SQL, payloads and logs fold away.
4. **Never act for the tester.** No auto-action buttons. Every needed case has a by-hand route (or reuses an earlier one), with an optional Data Lab shortcut for setup and reset only. Test suites and benchmarks live in the separate Verification Runner.
5. **Honest verification.** Read-only system check where the server can see the result, tester checkbox where only eyes can, command output otherwise. No step or check quotas; split dense steps freely.
6. **Owner approval early.** Chapter 1 and one hard drill are built first, then work stops until the owner approves.
7. **No term before it is explained** in path order.

---

## 2. Keep vs. Replace Boundary (Do NOT Revert `edb5bbaf`)

Work strictly on top of `edb5bbaf` (or latest `HEAD`). **Do NOT revert the repository to `135f1570`.**

### KEEP 100% Intact from `edb5bbaf`
- **Product Fixes:** `WP-05` (AML detail/search), `WP-06` (checkout return/OTP), `WP-07` (Fake Rails ready), `WP-08` (poll race), `WP-17` (attempt projection & aggregates).
- **R8 Parity Cleanup:** Obsolete TS-to-Rust migration parity docs/tests/UI remain deleted (`DEVIATIONS.md`, `PARITY.md`, `IMPLEMENTATION_TRACKER.md`, `commands_cutover.rs`, `inventory_parity.rs`, `planner_parity.rs`). Real ledger/backup/storage integrity checks stay.
- **Hardened Server & Deploy Pipeline:** Loopback binding (`127.0.0.1:5299`), nginx basic auth (`:8448`), session cookie + `x-pg-uat-csrf`, CSP/nosniff/frame-deny, `redact.ts`, `credentials.ts` (`systemd LoadCredential` via `$CREDENTIALS_DIRECTORY` — zero browser-pasted secrets), `pg-deploy-config/src/uat.rs`, `pgctl/src/service_uat.rs`, deployed port map (`:8080`, `:8085/:8082`, `:8083/:8086`, `:8447`), Arabic RTL chrome (`i18n.ts`), and the read-only verifier engine (`server/verifiers/*`).

### REPLACE in `uat-studio/`
- Delete the truncated L5 "Part Wall" (`catalog/l5/*` and L5 views) that collapsed the system into Case A + Case B + 18 one-action stubs and reduced Data Lab to 3 actions.
- Rebuild `uat-studio/` with the chaptered path in §5, separated Data Lab (23 setup/reset actions) + Verification Runner (9 read-only gates), live Coverage Matrix, and clean 6-view UI. Use `git show 135f1570:uat-studio/catalog/...` solely as a historical checklist so zero original workflows are forgotten.

---

## 3. Complete Verified System Surface Inventory (`edb5bbaf`)

Every single item below MUST appear in `uat-studio/catalog/coverage.ts` and be mapped to at least one step (`gate-coverage-100.test.ts` fails if any item is unmapped).

### 3.1 All 10 Rust Binaries (`backend-rs/bins/`)
`core-rs` (Live `:24000` mTLS + Sandbox `:24005` mTLS) · `admin-edge` (`:8080`) · `merchant-edge` (`:8085`/`:8082`) · `checkout-edge` (`:8083`/`:8086`) · `fake-rails-rs` (`:8447` + `fake-rails-load`) · `backup-daemon-rs` (`:4090`) · `object-storage-daemon-rs` (`pgos2` vault) · `wal-fetch` · `pgctl` · `pg-bench`

### 3.2 All 22 CLI Command Groups (18 `pgctl` + 4 `core-rs`)
- **`pgctl` (18 groups):** `version` · `config (validate|import|schema)` · `env (init)` · `provision (plan|apply)` · `db (switchover|failover)` · `firewall (plan|apply|verify)` · `release (build|sign|verify)` · `hosts (enrol)` · `service (install)` · `workers (handover)` · `pki (init|issue|renew|revoke|inventory|verify|dev|storage)` · `local (up [--fast])` · `secrets (init|encrypt|decrypt|list|set|get|rotate|check|status|verify)` · `lab (validate|plan|bootstrap|run|teardown)` · `stress (run)` · `sandbox (sync)` · `ops (vault-rewrap)` · `state (gdrive-auth|backup|drill|list|restore)`
- **`core-rs` (4 groups):** `serve` · `config (validate)` · `routes (export)` · `seed (base|sandbox-providers|testing-live-providers|fake-rails|synthetic)`

### 3.3 All 31 Rust Crates / Engines (`backend-rs/crates/`)
`pg-compliance` · `pg-config` · `pg-crypto` · `pg-db` · `pg-deploy-config` · `pg-deploy-plan` · `pg-domain-academy` · `pg-domain-auth` · `pg-domain-comms` · `pg-domain-flow` · `pg-domain-gov` · `pg-domain-ledger` · `pg-domain-recon` · `pg-edge` · `pg-egress` · `pg-flow-engine` · `pg-gov-exec` · `pg-guard` · `pg-http` · `pg-ledger` · `pg-mtls` · `pg-objstore` · `pg-office` · `pg-provider-policy` · `pg-redis` · `pg-report-engine` · `pg-search` · `pg-spec-importer` · `pg-types` · `pg-upstream` · `pg-workers`

### 3.4 All 33 Background Workers, Watchers & Loops
- **Lifecycle & Payment (12):** `OutboxRelayWorker`, `ExpirySweeperWorker`, `PollWorker`, `InboundInboxWorker`, `OutboxNotificationWorker`, `MerchantWebhookWorker`, `BackgroundJobWorker`, `ExpiryNoticeWorker`, `DeadlineWorker`, `ExpiryHousekeepingWorker`, `JoinRequestExpiryWorker`, `GatewayHealthWorker`
- **Ledger, Audit & Storage (8):** `LedgerInvariantWorker`, `LedgerCheckpointWorker`, `LedgerShardScalerWorker`, `JournalPartitionWorker`, `AuditShipperWorker`, `AuditChainAnchorWorker`, `ObjectStorageMaintenanceWorker`, `RetentionWorker` *(default-off; UAT documents inspecting & toggling)*
- **Compliance, Recon & Monitoring (8):** `PeriodicScreeningWorker`, `KybExpiryWorker`, `KybScanWorker`, `RegulatoryReportWorker`, `CommissionNettingWorker`, `StatementScheduleWorker`, `ConsistencyAuditWorker`, `PlatformMonitorWorker` (14 autonomous checks)
- **Runtime Stores & Fake Rails Loops (5):** `DedicatedPostgresLogSink`, `PostgresReplicaReadStore`, `AutoApprovalScheduler`, `holdSweeper`, `WebhookDispatcher`

### 3.5 All 5 Frontend Apps, Pages & Dialogs
- **`admin-front` (84 page files + 28 dialogs/drawers/modals/wizards):**
  - *Auth, Dashboard & RBAC:* `/public/auth/login`, `/accept-invitation`, `/forgot-password`, `/reset-password`, `/dashboard`, `/users`, `/users/:id`, `/roles`, `/roles/new`, `/roles/:id`
  - *Settings & Ops:* `/settings/platform` (`NewSettingDrawer`, `SettingDetailDrawer`, `PlatformSettingTypedEditor`), `/settings/checkout-help`, `/system/jobs-outbox`, `/system/backups`, `/system/object-storage`, `/incidents`, `/approvals` (`AuthorityApprovalDiff`), `/audit-logs`
  - *Catalog & Providers:* `/gateways`, `/gateways/:id`, `/gateways/wizard/:id`, `/gateways/ai-import`, `/credential-sets`, `/rails`, `/routes` (`GatewayHealthDrawer`, `RouteHealthDrawer`)
  - *Merchants & Onboarding:* `/join-requests`, `/join-requests/new`, `/join-requests/:id`, `/kyb`, `/kyb/:id` (`KybActionDialog`, `KybReviewDialog`), `/merchants`, `/merchants/:id` (`MerchantActionDialog`, `MerchantEditDialog`, `MerchantTransactionDialog`, `ApplicationDetailDrawer`, `ApplicationPolicyModal`, `ReasonModal`, `RevalidationModal`), `/wallets`, `/wallets/:id`, `/applications`
  - *Transactions, Cases & Sandbox:* `/transactions` (`InboundEventDrawer`), `/operator-cases`, `/operator-cases/:id`, `/operator-cases/inquiries`, `/sandbox/overview`, `/sandbox/fake-rails`, `/sandbox/merchants`, `/sandbox/merchants/:id`, plus all 14 Sandbox Live Mirror routes
  - *Finance & Ledger:* `/finance/pricing`, `/finance/journal-entries` (`GlAccountDrawer`, `JournalEntryDrawer`), `/finance/invariant` (`ShardRepairModal`), `/finance/liquidity`, `/finance/profitability`, `/reconciliation`, `/cashouts`, `/adjustments`, `/disputes`
  - *AML & Regulatory:* `/aml/screenings`, `/aml/cases`, `/aml/rules`, `/aml/reporting-studio`, `/aml/reports`, `/filing-adapters`
  - *Dynamic Report Engine:* `/reports/catalog`, `/reports/studio` (`AuthorityOverrideModal`, `ReportInputForm`, `ReportLanguagePromptDialog`), `/reports/chrome`, `/reports/chrome/needs-migration`, `/reports/needs-migration`, `/reports/merchant-reports`
  - *Guide & Academy:* `/guide` (`book`, `article`, `cards`, `edge-cases`, `glossary`, `playbook`, `tools`; includes both `ContextHelpDrawer.tsx` and `ContextualHelpDrawer.tsx` plus `SafeguardDialog`, `GlobalGuideSearchModal`, `TransformSandbox`), `/academy` (`tracks`, `track`, `module`, `lesson`, `lab`, `exam`, `certificate`, `team`, `help`)
- **`merchant-front` (46 page files + 4 dialogs):** Public Landing (`HeroDemo`, `FeePreview`, `LedgerTicker`, `DeveloperSection`), Auth (`register`, `verify-email`, `login`, `google-finish`, `forgot-password`, `reset-password`), 5-Step KYB `/onboarding`, Live Workspace (`/dashboard`, `/wallets`, `/applications`, `/credentials`, `/team`, `/links`, `/pos`, `/pos/screen/:code`, `/payments`, `/statements`, `/cashouts`, `/disputes`), Developers (`/developers/tokens`, `/developers/webhooks`, `/developers/events`), Reports (`/reports`, `/reports/studio`, `/reports/chrome`, `/reports/needs-migration`, `/reports/chrome/needs-migration`), **All 11 Sandbox Studio Pages** (`/sandbox/overview`, `/sandbox/accounts`, `/sandbox/wallets`, `/sandbox/wallets/:id`, `/sandbox/applications`, `/sandbox/applications/:id`, `/sandbox/links`, `/sandbox/links/:id`, `/sandbox/payments`, `/sandbox/payments/:id`, `/sandbox/tokens`), Guides (`/guide`, `/guide/developers`).
- **`checkout-front` (4 pages + 2 dialogs + 5 renderers):** `/pay/:linkKey`, `/pay/status`, `/public/verify-certificate`, `/public/not-found`; dialogs: `CheckoutHelpDrawer`, `OtpFormRenderer`; **All 5 Renderers:** `OtpFormRenderer`, `RedirectRenderer`, `EmbeddedWidgetRenderer`, `QrOrCodeRenderer`, `PushOrTransferRenderer`.
- **`fake-rails-front` (14 pages + 1 dialog):** `/login`, `/dashboard`, `/providers`, `/providers/:code`, `/accounts`, `/merchants`, `/transactions`, `/scenarios`, `/statements`, `/webhooks` (`WebhookDialog`), `/diagnostics`, `/help`, `/hosted/redirect/:sessionId`, `/hosted/widget-frame`.
- **`companion-app` (35 Vue views):** Today, Guide (7 views), Academy (9 views), Saved, Search, Settings, and **all 6 Offline Simulators** (`AttemptStateExplorer`, `CryptoLab`, `EvolutionPolicyLab`, `LedgerExplorer`, `TransformSandbox`, `VisibleRailsExplainer`).

### 3.6 All 20 Providers, 9 Collection Modes, 9 Evolution v2 Capabilities & Honest Boundaries
- **All 20 Seeded Providers (`provider-contracts/` + shared `schema/`):** `cbl_lypay`, `dpay`, `edfali`, `evo_pay`, `gpay_libya`, `hawelli`, `libyana`, `masrefy`, `moamalat`, `mobicash`, `mpgs`, `mypay`, `neompay`, `numo_pay`, `onepay`, `plutu`, `sadad`, `sahara`, `tlync`, `yussor`.
- **All 9 Exact Collection Modes (`pg-spec-importer/src/transcript_template.txt`):** `OTP_PULL`, `REDIRECT`, `EMBEDDED`, `PUSH_APPROVAL`, `QR_DISPLAY`, `PAY_CODE`, `DEEP_LINK`, `MANUAL`, `HYBRID`.
- **All 9 Evolution v2 Capabilities (tagged in the Coverage Matrix):** `EVO-SANDBOX-SYNC` (Ch 2) · `EVO-V2-TOKENS`, `EVO-EVENT-FEED` (Ch 6) · `EVO-WORKERS-OPS` (Ch 7) · `EVO-STATEMENT-FORMATS` (Ch 8) · `EVO-FLAGS`, `EVO-POLICIES` (Ch 9) · `EVO-CONFIG-V1` (Ch 10) · `EVO-JWKS` (Ch 13).
- **Honest Real Product Boundaries (Taught Directly, Never Fake-Passed):** `SERVER_PDF` returns `501 SERVER_PDF_NOT_CONFIGURED`; `XLSX_PARSER_UNAVAILABLE` where applicable; CBL `PROVISIONAL` schemas (`REPORT_SCHEMA_NOT_CONFIRMED`); `gateway-versions/:vid/run-suite` offline mock behavior; `RetentionWorker` default-off; Admin AML Sandbox mirror absence; unified `LYD` precision (3 decimals on UI vs `NUMERIC(18,4)` in PostgreSQL). Exact Rust enum counts (operator cases, maker-checker subjects, payment states, `routes-policy.json` routes) are extracted in `WP-00`.

---

## 4. Worked Examples (the clarity bar)

These show voice and depth, not layout. Every value, label, route and behaviour in them must be confirmed in WP-00.

### Example A — Your first payment (`act07-s02` + `act07-s08`)
> **What this is:** You are the customer. A shop asks you for **25.000 LYD** and you pay with **Edfali**, a Libyan mobile payment service that confirms a payment with a one-time code. No real money moves: **Fake Rails** is a stand-in bank we run ourselves, playing the part of Edfali.
> **Why it matters:** Everything else in this system exists to protect, record or settle what you are about to do.
>
> **Get something to pay**
> - **By hand:** in the Merchant Portal (`:8085`), signed in with the practice shop from the sign-in step, go to **Sandbox → Payment Links → New Payment Link**, enter `25.000` and the description `First UAT Test`, and copy the link.
> - **Data Lab (optional):** `dl-sbx-seed-demo` prepares a practice shop and an unpaid link. It does not pay it.
>
> **Pay**
> 1. Open the link, choose **Edfali**, enter `0912345678`, press **Pay Now**. A screen asks for a code.
> 2. Enter `1234`, press **Verify & Pay**. You see **Payment Complete** and a reference starting `PA-`. Keep it.
>
> **Now find the same payment in three other places**
> 3. **The bank:** Fake Rails (`:8447/transactions`), your `PA-` row, **Settled**, 25.000.
> 4. **The shop:** Merchant Portal → **Sandbox → Wallets**. The balance rose by the amount, less any fee shown.
> 5. **The books:** Admin (`:8080`) → **Sandbox Live Mirror → Transactions** → your row → its ledger entry. The gateway writes every movement twice, where the money came from and who is now owed it. The two sides must be equal.
>
> **What happened that you could not see**
> - On **Pay Now** the gateway ran its safety checks (is the link still valid, is the amount within limits, and so on) and asked the bank to send you a code. No money moved.
> - On **Verify & Pay** the bank took the money and the gateway wrote it in its books. It then left a note to tell the shop, which a background program delivers (`OutboxRelayWorker`, then `MerchantWebhookWorker`) if the shop asked to be told.
>
> **If something went wrong:** link expired → make a new one. No Edfali choice → in Admin → Routes, check Edfali is active and healthy.
> **Check:** `[Check Now]` payment settled and books balanced · `[ ]` I saw Payment Complete and the shop balance rise.
> ▶ *Engineering Reference (collapsed):* initiate and confirm endpoints, `attempt_step_logs`, `journal_entries`.
>
> *WP-00: confirm which dashboard shows Sandbox figures. If Sandbox is isolated, the main dashboard must **not** move.*

### Example B — When the bank goes silent (`act09-s02`)
> **When the Bank Goes Silent Mid-Payment (`UNKNOWN` & Safe Recovery)** *(Shape: Fault & Chaos Drill)*
> **What this is:** A real bank network can drop the connection *after* you send a confirm request — so the gateway does not know whether the bank took the buyer's money or not. Here you simulate that exact outage and prove the gateway never guesses and never double-charges.
> **Setup (choose one):**
> - **By Hand:** Open **Fake Rails → Scenarios & Chaos** (`:8447/scenarios`), click **Edit scenario** on **Edfali**, choose **Timeout hang above step TTL**, and save. Create a fresh `125.000 LYD` Sandbox payment link.
> - **Quick Setup via Data Lab (optional):** Run `dl-prep-edfali-timeout` → *"Creates a fresh 125.000 LYD link and sets Edfali to timeout mode; you still run the checkout and recovery yourself."*
>
> **Walkthrough:**
> 1. Initiate and confirm the payment on Checkout with OTP `1234` with an **idempotency key**, a ticket number sent with a request so that sending it twice counts once. ‹WP-00: give the exact screen or copy-paste command for this; the checkout page alone may not allow it.› Wait ~20 seconds.
> 2. Observe: Checkout does **not** say Payment Complete; the attempt status in **Sandbox Mirror → Transactions** is **`UNKNOWN`**, and **Ledger Entry** is empty (`—`). In Fake Rails, the transaction sits in **Awaiting action** holding `125.0000 LYD`.
> 3. Restore Edfali to **Healthy baseline** in Fake Rails → **Scenarios & Chaos**, then approve the held transaction in Fake Rails.
> 4. Trigger inquiry on the payer status page (`/pay/status`) and watch the attempt settle cleanly (`SUCCEEDED`) with exactly **one** journal entry.
> 5. Replay the exact same confirm request with the same idempotency key (same command as step 1) and prove the gateway returns the original result with **zero** second charge.
>
> **What happens behind the scenes (always visible):** Money-moving steps (`SUBMIT`) are **never** automatically retried on a timeout or 5xx because retrying could charge the customer twice. Instead, the flow engine marks the attempt `UNKNOWN`, posts nothing to the ledger, and hands it to `PollWorker` to ask the bank safely later. If it stays `UNKNOWN` past the SLA window, `PlatformMonitorWorker` opens a P1 Operator Case.
> **Verify & Confirm:** `[Check Now: v-a09-unknown-no-charge]` (before recovery) · `[Check Now: v-a09-unknown-resolved-once]` (after recovery & replay) · `[ ] Confirmed Fake Rails held funds before settlement`
> ▶ *Engineering Reference (collapsed):* `pg-flow-engine/src/step.rs`, `pg-workers/src/poll.rs`, `gateway_wire_logs` HTTP 504.

---

## 5. The Path (15 chapters, 86 starting steps)

These lines are **coverage notes for the author**, never UI text. IDs are stable; reading order is the order listed. Split or merge freely while every item stays covered.

### Chapter 1 — What does this system actually do?
*Pay once as a customer, then find that payment everywhere it left a trace.*

- **`act01-s01` · Startup Safety Gates, Schema/Plane Fence, mTLS & 10-Binary Health:** Verify `core-rs` Live/Sandbox startup sequence, schema gate, `system_execution_plane` fence, Edge mTLS client-CN isolation, and live probe across all deployed daemons. **Split:** here only "is everything switched on?"; schema gate, plane fence and mTLS isolation move to Chapter 13.
- **`act01-s02` · Admin Sign-In, 6-Digit MFA, Invitations, Password Reset & Logout Revocation:** Walk `/public/auth/login`, TOTP MFA, `/accept-invitation`, forgot/reset password, and prove revoked tokens return `401`. **Split:** here, all three sign-ins (Admin with MFA, practice shop, Fake Rails) and where a first-day tester gets those accounts; invitations, password reset and revocation move to Chapter 3.
- **`act03-s01` · Admin Sandbox Control, Demo Seeding, Reset Guards & Fail-Closed Isolation:** Walk `/sandbox/overview`, seed demo data (By Hand or Data Lab), and prove Sandbox writes never touch Live. Also covers `/sandbox/merchants` and `/sandbox/merchants/:id`.
- **`act07-s02` · Sell One Baseline 25.000 LYD Order Through Seeded Edfali:** Create Sandbox link, pay via Edfali OTP, confirm settlement.
- **`act07-s08` · Four-Way Investigation — Merchant, Admin, Fake Rails Bank & Ledger Books:** Cross-check the exact same sale across Merchant Payments, Admin Sandbox Mirror, Fake Rails Transactions, and Double-Entry Journal Entries.
- **`act01-s03` · Admin Dashboard KPIs, Ledger Solvency Pill, Global Search, Context Help & Arabic RTL:** Inspect every KPI card, chart, and Ledger Solvency Pill on `/dashboard`, run global search (`pg-search`), open `ContextHelpDrawer.tsx` and `ContextualHelpDrawer.tsx`, and toggle Arabic RTL chrome.

### Chapter 2 — Who was pretending to be the bank?
*You just paid a stand-in bank. Now learn to control it.*

- **`act03-s02` · Fake Bank Wallets, Clearing Pools, Chaos Faults, Txns & Webhooks (Admin Control):** Walk `/sandbox/fake-rails` — inspect balances, clearing pools, chaos presets, transactions, and outbound webhooks.
- **`act03-s03` · Standalone Fake Rails Tester Portal (`:8447`), All 20 Providers & 5 Payer Personas:** Walk all 14 pages of `fake-rails-front` (`/dashboard`, `/providers`, `/providers/:code`, `/accounts`, `/merchants`, `/transactions`, `/scenarios`, `/statements`, `/webhooks` + `WebhookDialog`, `/diagnostics`, `/help`, `/hosted/redirect/:sessionId`, `/hosted/widget-frame`) and verify all 20 providers. Each of the 20 providers is named and ticked on its own. Providers: `cbl_lypay`, `dpay`, `edfali`, `evo_pay`, `gpay_libya`, `hawelli`, `libyana`, `masrefy`, `moamalat`, `mobicash`, `mpgs`, `mypay`, `neompay`, `numo_pay`, `onepay`, `plutu`, `sadad`, `sahara`, `tlync`, `yussor`.
- **`act03-s04` · Amber-Bannered Admin Sandbox Live Mirror & Clean Return to Live:** Enter Sandbox Live Mirror, verify amber banner isolation across all 14 mirrored routes, and exit cleanly back to Live.
- **`act16-s04` · LIVE → SANDBOX Reference-Data Sync (`EVO-SANDBOX-SYNC`, `pgctl sandbox sync`):** Run read-only plan mode, filter `--tables`, execute into Sandbox, prove PII/ledger/audit exclusion.

### Chapter 3 — Before you change anything: who is allowed to?
*Changes need two people, so you need a second one.*

- **`act02-s02` · Email, SMS & OAuth Channels + Bilingual Notification Templates:** Configure SMTP/mail-sink, SMS gateway, and Google OAuth; preview and edit English/Arabic templates.
- **`act01-s04` · Staff Directory, Invite-Only Onboarding, Escalation Guard & Maker-Checker Approval:** Walk `/users` and `/users/:id`, invite a new staff user, prove self-escalation is blocked, and approve with Checker.
- **`act01-s05` · Role & Authority Management Workbench (`/roles`, `/roles/new`, `/roles/:id`):** Create a custom least-privilege role, inspect `AuthorityApprovalDiff`, verify wildcard-authority protection, and complete four-eyes role assignment.
- **`act12-s01` · Approvals Queue, Diff Review & Three-Layer Maker ≠ Checker Proof (`/approvals`):** Inspect pending approvals, open `AuthorityApprovalDiff`, prove self-approval is blocked at UI/API/DB, approve via Checker.

### Chapter 4 — How did the gateway know how to talk to that bank?
*Open up the connection your payment used, then build your own.*

- **`act07-s01` · Inspect the Edfali Contract & Trace the Seeded 8-Layer Chain:** Trace Gateway → Version → Environment → Auth → Flow → Rail → Route → Credential Set.
- **`act04-s01` · Gateway Registry, Health Telemetry Drawer, Version Rollback & AI Spec Importer:** Walk `/gateways`, `/gateways/:id`, `GatewayHealthDrawer`, lifecycle states, and `/gateways/ai-import` (`pg-spec-importer` 8 transcripts).
- **`act04-s02` · 8-Step Gateway Wizard, 15-Scenario Suite & 12 Go-Live Gates:** Walk every section of `/gateways/wizard/:id` (identity, versions, environments, auth, flows/steps, status rules, error maps, confirmation channels, poll policies), run the 15-scenario suite (noting its offline mock behavior honestly), and inspect all 12 go-live gates.
- **`act04-s03` · Write-Only Encrypted Credential Sets, Payment Rails & Brand Logo Assets:** Walk `/credential-sets` (KMS write-only masking) and `/rails` (rail definitions, dynamic customer fields, `pgos2` logos).
- **`act04-s04` · Payment Routes, Provider Policy Matrix, Live Probes & Asymmetric Circuit-Breaker Overrides:** Walk `/routes` and `RouteHealthDrawer`; verify all 20 seeded routes, 4-axis `pg-provider-policy` enforcement, `GatewayHealthWorker` probes, and circuit-breaker overrides.
- **`act07-s03` · Build a Custom Connector by Hand Through the 8-Step Wizard:** Author a brand-new provider connector from scratch, configuring every flow step, error map, and poll policy.
- **`act07-s04` · Generate, Verify, Repair & Import an AI-Drafted Connector:** Run `/gateways/ai-import`, inspect validation findings, repair, and import cleanly.
- **`act07-s05` · Issue a Fresh Fake Rails API Key, Bind Write-Only Vault Credentials & Polish the Rail:** Mint key in Fake Rails, bind in `/credential-sets`, attach logo and form fields on `/rails`.
- **`act07-s06` · Clone v1 → v2 for Rollback, Pass All 12 Go-Live Gates & Four-Eyes Approve:** Clone version, pass all 12 gates, approve via Maker/Checker, verify live route.
- **`act07-s07` · Make a Real Sandbox Sale Through Your New Custom Connector:** Execute live checkout end-to-end through the new custom connector.

### Chapter 5 — How does a shop get in the door?
*You sold through a ready-made shop. Now create one.*

- **`act05-s01` · Merchant Public Landing, Registration, Email Verification, Login & Google OAuth:** Tour `merchant-front` landing (`HeroDemo`, `FeePreview`, `LedgerTicker`, `DeveloperSection`), register a merchant, verify email via mail-sink, sign in, and verify Google OAuth finish route.
- **`act05-s02` · Merchant Self-Service 5-Step KYB Onboarding Wizard (`/onboarding`):** Complete all 5 KYB wizard steps (business identity, beneficial owners, settlement bank, documents, declaration & submit).
- **`act05-s03` · Admin-Assisted Onboarding (`/join-requests/new`) & Join Request Four-Eyes Review:** Walk `/join-requests` and `/join-requests/:id`, verify `JoinRequestExpiryWorker` SLA tracking, and complete Maker + Checker activation. **Case production needed (§6).**
- **`act05-s04` · Global KYB Document Queue, EICAR AV Quarantine & Expiry Automation:** Walk `/kyb` and `/kyb/:id`, use `KybReviewDialog` and `KybActionDialog`, upload EICAR test file to prove `KybScanWorker` quarantine, and verify `KybExpiryWorker` expiry alerts. **Case production needed (§6).**
- **`act06-s01` · Merchant Live Portal — Dashboard, Wallets, Applications, Credentials & Team:** Walk `/dashboard`, `/wallets`, `/applications`, `/credentials`, and `/team`; inspect KPIs, create an app, invite a team member.
- **`act06-s04` · Admin Commerce Oversight — Merchant 360, Wallets & Applications/Channels:** Walk `/merchants`, `/merchants/:id`, `/wallets`, `/wallets/:id`, `/applications` and exercise all 7 dialogs/drawers (`MerchantEditDialog`, `MerchantActionDialog`, `MerchantTransactionDialog`, `ApplicationDetailDrawer`, `ApplicationPolicyModal`, `ReasonModal`, `RevalidationModal`).

### Chapter 6 — In what other ways can a customer pay?
*One method worked. Here are the rest, and the rules that hide some of them.*

- **`act08-s01` · Payment Links, QR Generation & Real-Time POS SSE Screens (`/links`, `/pos`, `/pos/screen/:code`):** Create fixed, open-amount, reusable, and expiring links; watch real-time POS SSE updates (`checkout/sse.rs`, `merchant/pos_stream.rs`).
- **`act08-s02` · Hosted Checkout 22-Stage Guard Pipeline, Visible Rails Resolver & Fee Bearers:** Test `pg-guard`, `visible_rails.rs` exclusion reasons (limits, caps, maintenance, whitelists), and merchant-vs-customer fee bearers.
- **`act08-s03` · All 5 Client-Action Renderers Across All 9 Collection Modes:** Walk OTP (`OtpFormRenderer`), Redirect (`/hosted/redirect/:sessionId`), Iframe/Widget (`/hosted/widget-frame`), QR/Push-to-Pay (`cbl_lypay`), and Voucher/Direct modes. Modes: `OTP_PULL`, `REDIRECT`, `EMBEDDED`, `PUSH_APPROVAL`, `QR_DISPLAY`, `PAY_CODE`, `DEEP_LINK`, `MANUAL`, `HYBRID`. Renderers: `OtpFormRenderer`, `RedirectRenderer`, `EmbeddedWidgetRenderer`, `QrOrCodeRenderer`, `PushOrTransferRenderer`.
- **`act08-s04` · Sandbox Checkout Inspector, Live Plane Fence & Checkout Help Center:** Verify `/pay/status`, return-cooldown & OTP fix (`WP-06`), `CheckoutHelpDrawer`, and Sandbox-on-Live rejection.
- **`act06-s03` · Merchant Sandbox Studio (All 11 Pages) & Plane Isolation:** Walk every page under `/sandbox/*` (`overview`, `accounts`, `wallets`, `applications`, `links`, `payments`, `tokens`) and confirm strict isolation from Live. All 11: `/sandbox/overview`, `/sandbox/accounts`, `/sandbox/wallets`, `/sandbox/wallets/:id`, `/sandbox/applications`, `/sandbox/applications/:id`, `/sandbox/links`, `/sandbox/links/:id`, `/sandbox/payments`, `/sandbox/payments/:id`, `/sandbox/tokens`.
- **`act06-s02` · Merchant Developer API Tokens, Outbound Webhooks & External Server-to-Server API:** Walk `/developers/tokens` and `/developers/webhooks`, issue an API key, register a signed webhook, and verify `MerchantWebhookWorker` HMAC delivery.
- **`act16-s05` · Scoped v2 API Tokens & Cursor-Paginated Payment Event Feed (`EVO-V2-TOKENS`, `EVO-EVENT-FEED`):** Issue least-privilege v2 token on `/developers/tokens`, pull `/developers/events` with cursor pagination, prove out-of-scope returns `403`.

### Chapter 7 — The bank did not answer. Now what?
*Break what has worked so far and watch the system protect the money.*

- **`act09-s01` · Cross-Merchant Transactions, Step Logs, Wire Logs & Inbound Webhooks (`/transactions`):** Filter `/transactions`, inspect `attempt_step_logs` & `gateway_wire_logs`, and open `InboundEventDrawer` (`InboundInboxWorker`).
- **`act09-s02` · Triggering `UNKNOWN` on Timeout, Proving Zero Premature Charge, Inquiry Resolution & Idempotent Replay:** Inject Edfali `TIMEOUT_HANG_ABOVE_STEP_TTL` → initiate → confirm (prove `UNKNOWN`, zero journal entries, zero money-step auto-retry) → restore Healthy → approve in Fake Rails → resolve via inquiry → prove idempotent replay never double-charges (`WP-08`, `WP-17`).
- **`act09-s03` · Type-Aware Operator Cases Workbench (`/operator-cases`, `/operator-cases/:id`, `/inquiries`):** Walk every operator case category verified in Rust and inspect `PollWorker` inquiry schedules.
- **`act09-s04` · Late Success, Amount Mismatch, Outbox Relay & Housekeeping Workers:** Trigger late-success and amount-mismatch scenarios, and verify `ExpirySweeperWorker`, `ExpiryNoticeWorker`, `DeadlineWorker`, `ExpiryHousekeepingWorker`, `AutoApprovalScheduler`, and `holdSweeper`.
- **`act07-s09` · Inject Fake Rails Faults, Prove Recovery, Replay a Webhook & Test Async LYPay:** Inject timeout/5xx faults, recover cleanly, replay inbound webhook (`WebhookDialog`), and run async `cbl_lypay`. Also covers `WebhookDispatcher`. The webhook replay here is done by hand.
- **`act02-s04` · Jobs & Outbox Monitor, Audit Stream & Failed Notification Recovery:** Inspect every table and metric on `/system/jobs-outbox` (`unpublishedOutbox`, `auditOutboxQueued`, `jobs24h`, `failedNotifications`, `ledger shards`), retry failed items, and observe `OutboxRelayWorker`, `BackgroundJobWorker`, `OutboxNotificationWorker`, and `AuditShipperWorker`.
- **`act16-s03` · Worker Pause/Resume Controls & Operations Health Metrics (`EVO-WORKERS-OPS`):** Pause a worker until a deadline, inspect ops health metrics, resume cleanly.

### Chapter 8 — Where did the money go, and do the books agree?
*Follow every payment you made into the accounts.*

- **`act10-s01` · Pricing Controls — Commission Profiles, Fee Hierarchy & Velocity Rules (`/finance/pricing`):** Configure tiered commission profiles and velocity limits; prove enforcement on live checkout.
- **`act10-s02` · Double-Entry Journal Entries & Append-Only Ledger Proofs (`/finance/journal-entries`):** Inspect balanced debit=credit postings in `JournalEntryDrawer` and `GlAccountDrawer`, and prove DB triggers block `UPDATE`/`DELETE`.
- **`act10-s03` · Ledger Invariant, 16-Way Shards, Checkpoint Rollup, Scaling & Shard Repair (`/finance/invariant`):** Inspect `LedgerInvariantWorker`, `LedgerCheckpointWorker`, `LedgerShardScalerWorker`, `JournalPartitionWorker`, `CommissionNettingWorker`, and `ShardRepairModal`. **Case production needed (§6).**
- **`act10-s04` · Treasury Liquidity & Platform Profitability Dashboards (`/finance/liquidity`, `/finance/profitability`):** Inspect every liquidity pool table, float/settlement exposure metric, and rail/merchant margin breakdown, cross-checking against journal entries.
- **`act10-s05` · Statement Reconciliation Pipeline & Schedule Monitoring (`/reconciliation`):** Import provider statements, inspect matched vs. discrepancy rows, resolve variances, and verify `StatementScheduleWorker` + `ConsistencyAuditWorker`. **Case production needed (§6).**
- **`act16-s06` · MT940 & ISO 20022 `camt.053` Statement Reconciliation (`EVO-STATEMENT-FORMATS`):** Create statement source, preview MT940 and `camt.053` XML, run reconciliation.

### Chapter 9 — How does money leave again?
*Refunds, cash-outs, corrections and disputes.*

- **`act07-s10` · Refund 5.000 LYD, Refuse an Over-Refund, Reconcile Fake Rails Statements & Close Lab:** Issue partial refund, prove over-refund is blocked, generate statement, and reconcile.
- **`act16-s02` · Feature Flags, Retry Backoff Policies & Libyan Holiday Calendar (`EVO-FLAGS`, `EVO-POLICIES`):** Toggle feature flag, tune retry backoff policy, register a Libyan public holiday.
- **`act11-s01` · Merchant Monthly Statements & Idempotent Cash-Out Requests (`/statements`, `/cashouts`):** Download statement, submit idempotent cash-out, prove duplicate request does not double-debit.
- **`act11-s02` · Admin Cash-Out Processing & Libyan Business-Hours SLA (`/cashouts`):** Process pending cash-out in Admin, inspect Libyan business-hours/holiday SLA countdown, verify settlement journal entries.
- **`act11-s03` · Manual Adjustments, Maker-Checker Refunds & Refund Inquiry Workers (`/adjustments`):** Create balance adjustment, execute Maker-Checker refund, verify `refund_execution` / `refund_scheduler` / `sandbox_refund_recovery`.
- **`act11-s04` · Disputes & Chargebacks — Merchant & Admin Encrypted Vault Evidence (`/disputes`):** Open dispute, upload encrypted `pgos2` evidence from Merchant, resolve in Admin, verify ledger hold/release.

### Chapter 10 — Who can change the rules, and who would know?
*You have changed many things. See what guarded and recorded each change.*

- **`act02-s01` · Platform Settings Workbench, Typed Editor, Secret Masking & Two-Phase Backup/Restore:** Exercise `/settings/platform`, `NewSettingDrawer`, `SettingDetailDrawer`, `PlatformSettingTypedEditor`, secret masking, and two-phase snapshot/restore.
- **`act02-s03` · Checkout Help Contacts, Bilingual FAQs & Version Rollback:** Update `/settings/checkout-help`, confirm live reflection in `CheckoutHelpDrawer`, and roll back to previous version.
- **`act16-s01` · Scoped Config Registry v1 (`EVO-CONFIG-V1`):** Resolve, override at scope, validate schema, and roll back a runtime setting without restarting `core-rs`.
- **`act12-s02` · Governance Execution Engine Across All Approval Subjects (`pg-gov-exec`):** Verify end-to-end execution across gateways, merchants, staff/roles, refunds, adjustments, pricing, and settings.
- **`act12-s03` · Emergency Asymmetry, Ratification Extension & +48h Auto-Lift Safeguard:** Trigger 1-person emergency freeze, inspect ratification timer, prove automatic lift if unratified at +48h. **Case production needed (§6).**
- **`act12-s04` · Immutable Audit Log, Hash-Chained Audit DB, Anchors & Retention (`/audit-logs`):** Search `/audit-logs`, verify hash-chain continuity (`AuditChainAnchorWorker`), `DedicatedPostgresLogSink`, and `RetentionWorker` config.

### Chapter 11 — Is someone abusing it?
*Money laundering controls, regulator filings and incidents.*

- **`act13-s01` · Confidentiality Boundary, Anti-Tipping-Off & AML Screenings (`/aml/screenings`):** Prove non-AML roles get `403`, prove merchant sees neutral status (anti-tipping-off), inspect `PeriodicScreeningWorker` hits.
- **`act13-s02` · AML Cases, `AML_HOLD` Escrow, Encrypted Evidence & AML Rules (`/aml/cases`, `/aml/rules`):** Exercise `WP-05` AML case detail & search, place/release `AML_HOLD` escrow, attach encrypted evidence, edit rule thresholds.
- **`act13-s03` · CBL Regulatory Reporting Studio — All 7 Baseline Schemas (`/aml/reporting-studio`):** Inspect, validate, and dry-run all 7 CBL schemas (`XML`/`goAML`, `XLSX`, `DOCX` via `pg-compliance` & `pg-office`, noting `PROVISIONAL` boundaries honestly).
- **`act13-s04` · Regulatory Reports Filing, External Adapters & Security Incidents (`/aml/reports`, `/filing-adapters`, `/incidents`):** Generate filing (`RegulatoryReportWorker`), inspect adapter dispatch logs, log/triage/close a security incident.

### Chapter 12 — How do you prove what happened?
*Turn everything you did into reports.*

- **`act14-s01` · Admin Report Catalog, A4 Vector Preview, Multi-Worksheet Excel & Print (`/reports/catalog`):** Run catalog reports via `ReportInputForm` + `ReportLanguagePromptDialog`, verify A4 preview, `.xlsx` export, and document `SERVER_PDF` 501 boundary.
- **`act14-s02` · Admin Report Studio — AI Transcripts, 5-Layer Security Checks, Authority Overrides & AML Bypass Prevention (`/reports/studio`):** Import/run AI transcripts (`pg-report-engine`), verify read-only SQL sandbox, test `AuthorityOverrideModal`, prove AML tables cannot be bypassed.
- **`act14-s03` · Institutional Chrome, Needs-Migration Queues & Merchant Report Oversight (`/reports/chrome`, `/needs-migration`, `/merchant-reports`):** Edit institutional headers/footers, inspect migration queues (6 prompt fixtures), audit merchant reports.
- **`act14-s04` · Merchant Report Runner, Merchant Studio Isolation & 31 Frozen Transcript Checks:** Run reports in `merchant-front` `/reports` & `/reports/studio`, prove zero cross-merchant leakage, run transcript verification suite.

### Chapter 13 — What keeps it alive at 3 a.m.?
*Backups, storage, monitoring and the machinery underneath.*

- **`act15-s01` · Backups, WAL Lag & 4-Invariant Scratch PITR Restore Drills (`/system/backups`, `backup-daemon-rs`):** Inspect backup catalog & WAL lag, trigger scratch PITR drill, verify all 4 restore invariants.
- **`act15-s02` · `wal-fetch` Binary, `pgctl state` & `pgctl db` Switchover/Failover Verification:** Verify `wal-fetch` contract, `pgctl state list|backup|drill`, and `pgctl db switchover|failover` preflight guards.
- **`act15-s03` · Object & Asset Storage Vault (`object-storage-daemon-rs`, `/system/object-storage`):** Verify `pgos2` plane isolation & cryptographic framing, inspect all 6 `ObjectStorageMaintenanceWorker` jobs, test legal holds, verify `pgctl ops vault-rewrap`.
- **`act15-s04` · Platform Monitor Worker — All 14 Autonomous Checks & Self-Healing Operator Cases:** Inspect every one of `PlatformMonitorWorker`'s 14 checks and prove threshold breaches auto-open operator cases. **Case production needed (§6).**
- **`act15-s05` · Multi-Year Synthetic Seeder & 5-Layer Production Safety Gate:** Run `core-rs seed synthetic --profile compact` on Sandbox, verify multi-month telemetry, and prove all 5 safety gates refuse `LIVE`.
- **`act16-s07` · Internal Ed25519 JWKS Over mTLS (`EVO-JWKS`):** Fetch internal Ed25519 JWKS over mTLS and cryptographically verify an active session signature.
- **`act18-s04` · `PostgresReplicaReadStore`, Worker Handover & Release Live-Shadow Smoke:** Verify replica read-path health, `pgctl workers handover` status, and execute live-shadow smoke check.

### Chapter 14 — How do other people learn it?
*Guide, simulators, academy and companion app.*

- **`act17-s01` · Admin Interactive Guide v2 (`/guide`) & All 27 Safeguard Cards (`sg-*`):** Walk Book, Article, Cards (`SafeguardDialog`), Edge Cases, Glossary, Playbook, and `GlobalGuideSearchModal`.
- **`act17-s02` · All 6 Exact-Decimal Browser Simulators (Including `EvolutionPolicyLab`):** Exercise `AttemptStateExplorer`, `CryptoLab`, `LedgerExplorer`, `TransformSandbox`, `VisibleRailsExplainer`, and `EvolutionPolicyLab`.
- **`act17-s03` · Employee Academy — Tracks, Lessons, 16 Browser-Graded Labs & Server-Graded Exams (`/academy`):** Complete a lesson check, pass a browser-graded lab, sit a server-graded exam, earn a certificate.
- **`act17-s04` · Public Certificate Verification (`/public/verify-certificate`) & Team Governance (`/academy/team`):** Verify issued certificate on public `checkout-front` and inspect team completion matrix in Admin.
- **`act17-s05` · Merchant Guide, Developer API Studio & Offline Android Companion (`companion-app`):** Verify `merchant-front` `/guide` + `/guide/developers` and confirm `companion-app` offline build & parity across all 35 Vue views.

### Chapter 15 — Can we ship it?
*Final automated gates and your sign-off.*

- **`act18-s01` · Automated Codegen, Route Contract, Migration Lint & 55 Golden Vectors:** Run `core-rs routes export`, route contract tests, migration linter, and golden vector suite.
- **`act18-s02` · `pgctl` Full Lifecycle CLI Audit (PKI, Secrets, Firewall, Provision, Release Sign/Verify, `--fast` Guard):** Run non-destructive `plan`/`verify`/`status`/`inventory` across all `pgctl` groups and prove `--fast` refuses production.
- **`act18-s03` · `pg-bench` & `fake-rails-load` Performance/Stress Gate (`pgctl stress run`):** Run bounded smoke benchmark against Sandbox and verify latency, error rate, and zero ledger invariant drift.
- **`act18-s05` · Complete Coverage Matrix Audit, Defect Triage & Formal Production Go-Live Sign-Off Export:** Inspect 100% Coverage Matrix, compare `LOCAL` vs `STAGING/PRE-PROD` runs, triage defects, and export Markdown Sign-Off Report + JSON Snapshot + Defects CSV.

---

## 6. How Hard-to-Produce States Are Honestly Reproducible

No step may ask the tester to test a time-dependent or corruption-recovery state without a concrete, real reproduction path:

| Hard State | Honest Reproduction Path in UAT Studio v3 |
| :--- | :--- |
| **+48h Emergency Auto-Lift (`act12-s03`)** | Tester triggers emergency freeze **by hand** in Admin, then runs Sandbox-only Data Lab action `dl-pg-backdate-emergency-ratification` (backdates `ratification_deadline` by 49h in Sandbox DB only) and watches `DeadlineWorker` lift it live. |
| **KYB / Join-Request / Payment Link Expiries (`act05-s03`, `act05-s04`, `act08-s01`)** | Tester creates the item **by hand**, then runs Sandbox-only Data Lab action `dl-pg-backdate-expiry` (sets `expires_at = now() - 1m` on the target Sandbox record) and watches `KybExpiryWorker` / `JoinRequestExpiryWorker` / `ExpirySweeperWorker` process it live. |
| **Broken Ledger Shard (`ShardRepairModal`, `act10-s03`)** | Because append-only triggers intentionally block corrupting ledger rows via UI/API, UAT verifies `ShardRepairModal` UI readiness on `/finance/invariant` AND runs the automated Rust shard-repair integration test via the Verification Runner (`vr-ledger-shard-repair`) to prove real repair mechanics without faking DB corruption. |
| **EICAR Malware Quarantine (`act05-s04`)** | Tester uploads the standard benign EICAR test string file (provided as a copyable snippet/downloadable test fixture) in the KYB upload dialog and watches `KybScanWorker` quarantine it live. |
| **Platform Monitor checks (`act15-s04`)** | For each of the 14, WP-00 records how to cross the threshold on the test server, or names the automated test. |
| **Statement schedules, retention (`act10-s05`, `act12-s04`)** | An existing setting that shortens the wait if there is one, otherwise the named automated test. |

**Before building any time-shift action,** WP-00 confirms which plane holds the record and that the app's guards allow the change. Join requests, KYB and approvals may exist only on the Live plane, which a Sandbox-only action cannot reach. If so, or if product code must change, stop and ask the owner. A case covered only by an automated test is shown as such, never as passed by hand.

---

## 7. Data Lab Diagnosis, 27-Action Accounting & Strict Separation

### Why Data Lab Failed Before (`135f1570`) vs. Now (`edb5bbaf`)
In `135f1570`, `0/27` Data Lab actions worked on the test server because it targeted dead local dev ports (`5101–5104`), required pasting raw bearer tokens into the browser, and lacked server-side `systemd LoadCredential` auth. `edb5bbaf` fixed the transport, credential, and deploy layers (`server/credentials.ts`, `pg-deploy-config/src/uat.rs`) and proved 3 actions live. In v3, **every single Data Lab action MUST pass a real end-to-end execution + cleanup test against the test server** (preflight alone is NOT accepted as proof).

**Server rules for every action:** `LoadCredential` identity, live preflight, dry-run preview, confirmation phrase for mutations, audit log, and a hard LIVE fence: any reset, seed or time shift requires `system_execution_plane = 'SANDBOX'`.

The diagnosis above and the mapping below are claims: WP-00 confirms them on the test server and against `git show 135f1570`.

### Complete Accounting of All 27 Original Actions (`135f1570`) → v3
- **Data Lab — Setup & Reset Only (23 Actions):**
  - *Migrated from `edb5bbaf` (3):* `dl-prep-edfali-timeout` (`prepare-case-a`), `dl-reset-edfali-timeout` (`reset-case-a`), `dl-find-kyb-aml-merchant` (`find-case-b`).
  - *Restored Sandbox & Fake Rails Setup (8):* `dl-sbx-seed-demo`, `dl-sbx-seed-history`, `dl-sbx-reset-merchant`, `dl-sbx-reset-global`, `dl-fr-reset-accounts`, `dl-fr-chaos-preset`, `dl-fr-generate-statement`, `dl-fr-settle-clearing`.
  - *Restored CLI Seeders & Sync (5):* `dl-cli-db-seed`, `dl-cli-seed-sandbox-providers`, `dl-cli-seed-case-showcase`, `dl-cli-seed-synthetic-compact`, `dl-cli-pgctl-sandbox-sync` *(all Sandbox-fenced)*.
  - *Restored Scoped Resets + Time-Shift Helpers (7):* `dl-pg-reset-onboarding`, `dl-pg-reset-links-pos`, `dl-pg-reset-webhooks-notifs`, `dl-pg-reset-jobs-inquiries`, `dl-pg-reset-academy-progress`, plus 2 new Sandbox-only time-shift helpers (`dl-pg-backdate-expiry`, `dl-pg-backdate-emergency-ratification`).
  - *(Intentionally retired from `135f1570` with reason: `cli-dev-users` is now handled automatically by deploy stage 13d; `pg-reset-full-sandbox-db` is replaced by scoped resets + `pgctl` to protect append-only audit integrity; Webhook Replay stays strictly By Hand in Fake Rails `WebhookDialog`.)*
- **Verification & CLI Runner — Read-Only Gates (9 Actions, Separate Panel — NOT Data Lab):**
  - `vr-verify-transcripts` (from `cli-verify-transcripts`), `vr-verify-route-contract` (replaces `cli-verify-route-inventory`), `vr-verify-golden` (from `cli-verify-golden`), `vr-verify-codegen` (from `cli-verify-codegen`), `vr-verify-companion` (from `cli-verify-companion`), `vr-live-shadow-smoke` (from `cli-live-shadow-smoke`), `vr-evolution-e2e` (from `cli-evolution-e2e`), `vr-bench-smoke` (`pg-bench` 10s Sandbox smoke) + `vr-ledger-shard-repair`.

---

## 8. Clean 6-View UI & Coverage Matrix Tabs

1. **Journey Home (`/`):** Run selector (`LOCAL` / `STAGING` / `PRE-PROD-RC`), live 10-Binary health strip, 1-screen plain-English Gateway Orientation, 15-chapter progress rail with Resume, and Go-Live Gate Banner.
2. **Story Walkthrough (`/chapters/:chapterId/:stepId`):** Collapsible outline + clean main reader with dynamic step layout, inline Glossary terms, Dual-Path Setup (By Hand / optional Data Lab), visible **"What happens behind the scenes"**, collapsible **Engineering Reference**, live **`Check Now` Verifiers** + **Tester Confirmation Checkboxes**, `+ Log Defect`, and `Next Step →`.
3. **Live Coverage Matrix (`/coverage`):** Searchable 12-tab matrix — **Pages & Routes (145+)**, **Dialogs & Forms (35)**, **Binaries (10)**, **CLI Groups (22)**, **Crates/Engines (31)**, **Workers & Loops (33)**, **Providers (20) & Modes (9)**, **Transcripts & CBL (26)**, **Evolution v2 (9)**, **Data Lab (Setup)**, **Verification Runners (9)**, and **Failure Paths**.
4. **Data Lab (`/data-lab`):** Setup & Reset actions only, with Dry-Run Preview, LIVE-Plane Safety Badge, confirmation phrase, live output, and SQLite audit log.
5. **Verification Runners & Go-Live Sign-Off (`/signoff`):** Read-only CLI/Suite Runner panel, side-by-side Run Comparator (`LOCAL` vs `STAGING/PRE-PROD`), Defects log with **Copy OpenCode Bug Prompt**, and Markdown / JSON / CSV Go-Live Sign-Off exports.
6. **Glossary & Environment (`/glossary`):** Searchable `terms.ts`, Reusable Setup Recipes, Run Reset, and live environment URL diagnostics.

---

## 9. Work Packages

Run in order. One commit per WP, real gate output in `uat-studio/BUILD_TRACKER.md`.

| WP | Deliverable | Gate |
| :--- | :--- | :--- |
| **00** | Parallel audit: `ui-surface-manifest.json` (routes, labels, metrics, names behind every count); where the current UAT assumes knowledge; Data Lab root cause and action list; first-day sign-ins; which plane holds each record; how every case is produced, including the idempotent replay | `uat-studio/AUDIT.md` answers all of these |
| **01** | `catalog/types.ts`, store v3 (keep `credentials.ts`, `session.ts`, `redact.ts`), `coverage.ts`, `terms.ts`, `recipes.ts` | `bun test`, `tsc --noEmit` |
| **02** | Data Lab and Verification Runner backends | Every Data Lab action executed and cleaned up on the test server; preflight is not proof |
| **03** | Frontend shell and all views, Arabic RTL kept | Build, typecheck, headless render with no console errors |
| **04** | **Chapter 1 and `act09-s02`** (one easy, one hard), with checks, deployed | Content gate (term order for `act09-s02` rechecked in WP-07) |
| **STOP** | **Owner reads both on the test server** | Explicit approval; corrections become writing rules |
| **05** | Chapters 2–4 | Content gate |
| **06** | Chapters 5–6 | Content gate |
| **07** | Chapters 7–8 | Content gate |
| **08** | Chapters 9–11 | Content gate |
| **09** | Chapters 12–15 | Content gate |
| **10** | Delete `catalog/l5/*` and dead tests; completeness gate | Every inventory and manifest item is mapped **and named in its step's visible text**; no parity strings, `5101–5104` ports or `TBD` |
| **11** | Deploy with `./deploy/deploy.sh deploy/deploy.local.env --update --only=uat-studio --yes --verbose`; full smoke | `/api/health` reports `3.2.0`; every chapter, Data Lab action and runner exercised |

**Content gate**
1. Labels match the manifest.
2. Every covered item is named in the visible text.
3. No term appears before it is explained.
4. Each system check passed with the case present **and failed with it absent**.
5. **Newcomer Clarity Check:** a fresh agent session, given only what is on screen (no code, no plan), does each step on the test server and logs every guess or dead end. The log must end empty. This never replaces the owner's reading.

---

## 10. OpenCode Prompt

Save this file to `design/16-uat-redesign/UAT_STUDIO_V3_2_PLAN.md`, then run:

```text
Read design/16-uat-redesign/UAT_STUDIO_V3_2_PLAN.md in full. Execute WP-00 to WP-04 in order, then STOP for owner approval.
1. Do not revert to 135f1570. Keep the product fixes, parity removals and hardened server in section 2.
2. Never guess a label, field, endpoint or count; section 4 values are unverified until WP-00 confirms them.
3. Section 5 lines are coverage notes, never UI text. Write every explanation fresh, at the bar of section 4.
4. Never drop or summarize away a coverage item. No mocked checks, skipped tests or TBD.
5. Data Lab only sets up and resets, behind the LIVE fence. Stop and ask if a case needs a product code change or a Live-plane write.
6. One commit per WP with real gate output in uat-studio/BUILD_TRACKER.md.
```
