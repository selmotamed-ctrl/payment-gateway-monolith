# L1 whole-system teaching — One shop, one week

Every area in `areas.md` (A01–A18) is a **room around the counter**. Home introduces each room in connected prose and the **Jump anywhere** fold links it. The five days in `script.md` carry the one carbon-copy slip; rooms are opened when the slip or the tester needs them, in any order. Each room page opens with a direct link and stands alone. The **first action** in every room below is a read-only inspection of real seeded test-server state (so it needs no preparation and no invented Data Lab action); the only Data Lab actions designed here are the two walked ones in `script.md` (Case A preparation, Case B case finder). Where an exercise needs new data or a fault, Phase 3/4 must provide both ways per section 4.4 before it can be required.

`Strain:` marks where "one shop, one week" is stretched or honestly weak.

---

## A01. Platform runtime, boot & deployment topology — room: Machine room

**Taught under L1.** Home's "building and its machines" paragraph and the Machine room show the shop's building: one **core service** (main Rust server that enforces all rules) on the Live plane and a separate Sandbox copy; three **edges** in front (admin, merchant, checkout); PostgreSQL 18 schema 54 with 83 migrations; 30 **background workers** (loops that retry and finish work outside requests; 29 run live) started only after the listener is bound; the **deploy engine (`pgctl`)** that provisions the machine, its **firewall plan** (host rules controlling which ports are reachable), **deployment state backup** (encrypted copy of deploy secrets and state) and **QA gate / verification** (automated checks that prove the stack is healthy). The slip never shows this, so the room uses the machine's own health panels as the "building inspection": the core boots only with the right schema and plane, and refuses the wrong plane or an invalid provider policy. The room names all 10 binaries and both loops: internal calls use **mTLS** (two-way certificate proof between internal services); edges translate and validate 450 admin, 126 merchant and 18 checkout routes to 672 core routes; the test server runs release `v0.1.0-e16019f1`, one commit behind repo HEAD `135f1570`. Production external TLS/ACME, multi-host deploy and state-backup/Drive restore were **NOT VERIFIED** in the truth pass; say so in the room's Proof fold.

**First action — read the machine summary.**  
**Where** — Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local`; menu/path **Jobs & Outbox** (`/system/jobs-outbox`).  
**Do** — Open the page and read the worker/outbox summary.  
**Enter** — Nothing.  
**See** — Live summary: `unpublishedOutbox` 0, `jobs24h` 0, `failedNotifications` 28, ledger shards 2,847, `shardsBehind` 0, `failedShards` 0; the read-only core health check (delivered server-side in Phase 4) shows 29 workers, no not-running workers, 10 leader keys held, queue not degraded.  
**Meaning** — The building's workers and queues are alive before you use them.  
**If not** — If the page is empty or errors, check you are signed in as staff with read authority and that the Admin portal on port 8080 answers; do not read `/health` from the browser (core is mTLS-only).

**Strain** — Strong. A small shop's day has no natural moment that shows deployment topology, systems boot order, certificates or firewall rules. The room metaphor carries them as "building inspection" but only the QA summary is an everyday shop image; the rest is honest back-office teaching.

**Capabilities:** C-01, C-02, C-39, C-46, C-62.

---

## A02. Payment catalog & provider configuration — room: Rail rack

**Taught under L1.** The "rail rack" behind the counter: 20 provider families (from `provider-contracts/*/v1/manifest.json`), each with a gateway, versions, environments, sealed provider credentials, a **flow** (bank conversation script for one gateway) of 10 flow phases and 6 step types (HTTP, compute, render, wait, assert, branch), rail fields, routes, confirmation channels, widgets, redirects, crypto and commission profiles, velocity rules and wire logs. The room shows the gateway lifecycle (`DRAFT → SANDBOX_VERIFIED → PENDING_APPROVAL → LIVE → SUSPENDED/RETIRED`), route visibility (whitelists, ranking, health/circuit breaker, limits, maintenance windows, exclusions), and **provider policy** (rules deciding which provider type may run where): four separate axes (deployment environment, execution plane, provider source, provider environment). On this testing server all 20 gateways are `EMULATED_FAKE_RAILS` / `EMULATOR` and allowed because the testing server is attested; production allows only official production providers; official sandbox on Live is off (`allowOfficialSandboxOnLive=false`, live). The slip's Day 1 choice of Edfali is the anchor; every other rail is shown on the rack, not exercised in the hard case.

**First action — inspect the rail rack.**  
**Where** — Admin portal → **Gateways** (`/gateways`), signed in as `dev-admin@payment-gateway.local`.  
**Do** — Open the gateway list and then the Edfali gateway row.  
**Enter** — Nothing.  
**See** — 20 gateways; provider source/environment fields show emulated/Fake Rails; the provider-policy read (`GET /api/v1/admin/provider-policy`) shows plane LIVE, development, `testingServer: true`, `testingServerAttested: true`, `allowOfficialSandboxOnLive: false`.  
**Meaning** — The gateway knows exactly which pretend banks it may call and where; the rail rack is not hardcoded in the checkout page.  
**If not** — If the list is empty or Edfali is missing, check the admin session's gateway read authority; the Live gateways API summary must report total 20 with all routes ACTIVE/HEALTHY.

**Strain** — Mild. A shopkeeper does not configure 20 gateways; the rack is a back-office room. Day 1 touches only one rail, so the room carries the catalog and policy as reference with folds.

**Capabilities:** C-03, C-04, C-43.

---

## A03. Merchant onboarding & KYB — room: Market office

**Taught under L1.** A flashback to "how your shop got its account before Monday". The Market office covers self-registration, email verification, password reset/change, Google OAuth, admin-assisted join requests and staff invitations; join-request states `DRAFT` to `APPROVED/REJECTED/WITHDRAWN/EXPIRED`; the nine **KYB document** types, document status and AV status, revalidation requests, beneficial-owner roles (`OWNER`, `DIRECTOR`, `SIGNATORY`, `CONTROLLER`), merchant status (`PENDING`, `ACTIVE`, `SUSPENDED`, `REJECTED`, `CLOSED`), KYB status and risk level; documents stored in the shared **object storage (vault)** under `KYB_DOCUMENTS` and scanned by the KYB scan worker (`eicar` or `clamd`; infected files quarantined and rejected with a P1 **operator case**); four-eyes on join approve/reject, KYB review and merchant edits; workers `JoinRequestExpiryWorker`, `KybExpiryWorker`, `KybScanWorker`, `PeriodicScreeningWorker`. Live point-in-time: 66 merchants (43 active, 5 pending, 6 suspended, 5 rejected, 7 closed), 54 verified / 7 pending / 5 rejected KYB, 448 documents.

**First action — read your own shop's onboarding record.**  
**Where** — Merchant portal `http://127.0.0.1:8085/portal/onboarding`, signed in by hand as `dev-merchant@payment-gateway.local` (`MERCHANT_ADMIN`).  
**Do** — Open Onboarding and read the profile and KYB document list.  
**Enter** — Nothing.  
**See** — Merchant `Development Test Merchant`, KYB status `VERIFIED`, application `Development Store` active, and its document rows.  
**Meaning** — Monday's counter is only possible because this office approved the shop and its documents earlier.  
**If not** — If the page redirects to login, the session expired; sign in by hand. If it is missing, confirm the merchant account is `dev-merchant@payment-gateway.local` (not another seeded merchant).

**Strain** — Mild-to-medium. Onboarding happened before the week, so it is a flashback room; it has no effect on the 125.0000 LYD slip except that the merchant is already active.

**Capabilities:** C-05, C-06, C-08, C-09.

---

## A04. Checkout, payment links, POS & payer flow — room: Counter and public page

**Taught under L1.** The counter itself. The buyer's **Checkout portal** reads `GET /api/v1/pay/<linkKey>` (edge) and renders the pay summary: visible rails, fields, fee breakdown, test-mode/inspector flags. A **payment link** has state `PENDING`, `COMPLETED`, `EXPIRED` or `CANCELLED`; its key and amount are public identifiers; the slot counter (`active_locked_count`) is audited by a worker. The 22-stage guard pipeline runs on initiate inside one transaction (link lock/state, application/wallet status, merchant posture, ceiling, self-payment, screening, velocity, AML rules, slot reserve, attempt group, attempt, hold substatus, audit). Confirm runs submit/verify steps, OTP resend and lockout, capture, cancel, client-events and finalization. The room also holds **POS terminals** (states `ACTIVE`, `INACTIVE`, `BLOCKED`), **POS screens** with live stream and cashier cancel, the nine collection modes (how the buyer completes payment: OTP typed on the page (`OTP_PULL`), redirect, embedded widget, push approval, QR display, pay code, deep link, manual, or hybrid), and the Checkout portal's **sandbox inspector** and test-mode badge. Live: 8,500 links, 14,915 attempts, 18 checkout-edge routes.

**First action — read the public pay summary.**  
**Where** — Public Checkout portal `http://127.0.0.1:8083/pay/<your Day 1 sbx_ link key>`, no sign-in.  
**Do** — Open the page and read the pay summary.  
**Enter** — Nothing.  
**See** — Merchant name, amount 125.0000 LYD, a test-mode/Sandbox badge and Edfali as a visible rail; on Sandbox links the sandbox inspector is available. The same summary comes from `GET /api/v1/pay/<linkKey>`.  
**Meaning** — The buyer sees only the shop's public payment page; rails and fees are computed for this link, not hardcoded.  
**If not** — A blank page means wrong host/port (use the Checkout portal on 8083); missing Edfali means the route is not visible or the link is no longer `PENDING`.

**Strain** — None. This is the centre of the week.

**Capabilities:** C-10, C-11, C-12, C-13, C-14, C-20, C-55.

---

## A05. Payment states, failure paths & recovery — room: Stamp shelf

**Taught under L1.** The stamps and clips on the slip. Home's "stamp shelf" fold shows all 14 attempt states and substatuses with the allowed moves and forbidden walls; the Day 2–4 actions make the important ones real (`CREATED`, `AWAITING_CUSTOMER`, `UNKNOWN`, `VERIFYING`, `SUCCEEDED`). The room explains the rest with seeded live examples and folds: timeout/5xx/missing required output on a money step becomes `UNKNOWN` and never auto-retries; the Poll worker escalates a stale `UNKNOWN` to a P1 **operator case** after the 24-hour default window and never auto-fails; expiry sweeper asks the gateway and refuses AML-held/terminal attempts, turning past point-of-no-return sessions into `UNKNOWN`; duplicate initiation replays by idempotency key; finalization uses a single-writer `FINALIZING` claim; one success per attempt group; duplicate inbound events dedupe; insufficient funds maps to `FAILED`/terminal decline; **circuit breaker** excludes open routes; late success posts to suspense with a P2 case (second priority); staff can inquire and resolve unknown attempts (`MARK_SUCCEEDED` / `MARK_FAILED`, substatus `OPERATOR_RESOLVED_*`). The success-rate denominator (successes = `SUCCEEDED`, `PARTIALLY_REFUNDED`, `REFUNDED`, `DISPUTED`; counted adds `FAILED`, `UNKNOWN`) is shown as a fold.

**First action — watch a green sale turn UNKNOWN on the slip.**  
**Where** — Checkout portal OTP screen on your Day 1 link, public buyer (Case A Day 2 Step 2).  
**Do** — Enter OTP `1234` and press **Verify & Pay** (or the documented confirm endpoint with your chosen idempotency key).  
**Enter** — `1234`.  
**See** — **Confirming your payment** for about 20 seconds, then `UNKNOWN` on the slip panel; no `Payment Complete`.  
**Meaning** — The money step timed out; the gateway records not-knowing instead of guessing.  
**If not** — `FAILED` is a definitive decline; `WRONG_OTP` asks for the OTP shown on the Fake Rails transaction; if the screen hangs, the status endpoint and read-only check are authoritative.

**Strain** — Mild. The slip naturally teaches the five key stamps; the other nine states, expiry sweeper, suspense and staff recovery are better as a "stamp reference shelf" than as a single shop day.

**Capabilities:** C-15, C-16, C-17, C-18, C-19, C-57, C-59, C-60.

---

## A06. Ledger & money engine — room: Money book

**Taught under L1.** The money-book carbon copy under the slip. When the payment succeeds, one **journal entry** (one balanced money event in the books) with 5 **journal lines** (debit/credit lines) and balanced debits = credits = 126.5000 (125.0000 + 1.5000 fee) appears. The room explains the double-entry ledger: 11 GL account types (treasury, gateway clearing, merchant wallet, platform income, provider fee expense, gateway fee expense, gateway fee accrual, commission receivable, AML hold, chargeback reserve, suspense), 8 journal reference types, Decimal/NUMERIC(18,4) money only, append-only database triggers, currency snapshots and strict context. Engineering depth is in folds: posting pipeline (entry → resolve accounts → route **shards** (parallel slices of one ledger account) by a simple hash of refId (`FNV-1a`) modulo width; wallet debits shard 0 → lock/update shards and reserve sequence → insert lines with `shard_seq` in one `unnest` → outbox in the caller's transaction); per-shard **checkpoints** (proof of a shard's balance at one sequence); **invariant check** (server test that books still balance); auto-repair for persistent parity (≤ 100.0000 after 3 failures) and manual repair via approval; daily projections `rm_ledger_daily_balances`, `rm_merchant_daily_stats`, `rm_route_daily_volumes`; **commission** profiles/tiers, **fee bearer** (who pays the service fee), **surcharge** (extra amount added for the payer), commission netting worker (dry run by default). Live point-in-time: 13,546 journal entries, 57,796 lines, 129 GL accounts, 2,847 shards and checkpoints, 0 unbalanced entries, 0 repairs.

**First action — open the 5-line journal entry for the slip.**  
**Where** — Admin portal → **Sandbox Journal Entries** (`/sandbox/mirror/finance/journal-entries`), signed in as `dev-admin@payment-gateway.local` (after Case A Day 3 Step 5).  
**Do** — Open the journal entry for your attempt and read its lines.  
**Enter** — Nothing (open the row for your attempt's reference/ID from the slip).  
**See** — 1 journal entry, 5 lines, debits = credits = 126.5000; the fee line of 1.5000 is the platform commission.  
**Meaning** — The successful payment left a balanced, append-only book record, not just a page badge.  
**If not** — Use the Live ledger page (`/finance/journal-entries`) with seeded entries to see the same shape; if the Sandbox entry is missing, verify the attempt is `SUCCEEDED` on the Sandbox plane. For the balance proof, open Admin finance → Invariant (`/finance/invariant`) and read `unbalanced 0` (read-only).

**Strain** — Medium for the core idea (the 5-line entry fits the slip beautifully); strong for shards, checkpoints, invariant repair, reconciliation projections and commission netting, which are engineering machinery a shopkeeper never sees.

**Capabilities:** C-21, C-22, C-23.

---

## A07. Payouts, refunds, disputes & reconciliation — room: Money out and back

**Taught under L1.** After the counter closes, money leaves and comes back. **Cash-outs** (`PENDING/REJECTED/PROCESSING/COMPLETE/SUBTRACTED`) withdraw wallet money through review and treasury legs in wallet currency. **Refunds** (full/partial) and **adjustments** (chargeback, refund, manual credit/debit, correction, cash-out subtraction; states from draft to executed/rejected) reverse postings proportionally, with approval and currency context. **Disputes / chargebacks** (sources WEBHOOK, STATEMENT, MANUAL; states OPENED → EVIDENCE_REQUESTED → EVIDENCE_SUBMITTED → WON/LOST/EXPIRED/WITHDRAWN) carry evidence JSON and attachments and a `CHARGEBACK_RESERVE` posting. The room teaches honestly that the **Sandbox dispute simulator** accepts only `WON` or `LOST` with notes (no evidence upload; LOST creates a capped chargeback adjustment and nets commission reversals; one open dispute per attempt). **Reconciliation** compares our records with a bank statement: statement sources (API/SFTP/UPLOAD, optional cron), runs, items and results MATCHED / AMOUNT_MISMATCH / MISSING_AT_GATEWAY / MISSING_LOCALLY / DUPLICATE; CSV, MT940 and CAMT.053 parse; **XLSX returns `XLSX_PARSER_UNAVAILABLE`**. Seeded live history gives examples: 160 cashouts, 657 adjustments, 203 disputes, 160 reconciliation runs (3,677 matched, 100 other items).

**First action — open a seeded reconciliation run.**  
**Where** — Admin portal → **Reconciliation** (`/reconciliation`), signed in as `dev-admin@payment-gateway.local`.  
**Do** — Open the runs list and one existing statement run; read its item results.  
**Enter** — Nothing.  
**See** — Run totals with MATCHED and other item results (seeded runs include AMOUNT_MISMATCH, MISSING_AT_GATEWAY, MISSING_LOCALLY, DUPLICATE); statement-source rows and format choices; an XLSX choice is refused with `XLSX_PARSER_UNAVAILABLE`.  
**Meaning** — The books only match the bank when every statement line is checked; missing or odd lines become work, not silent differences.  
**If not** — If no runs appear, the seed is absent; check the read-only summary for 160 runs. For cash-out, adjustment and dispute examples open `/cashouts`, `/adjustments`, `/disputes` from the room links.

**Strain** — Strong. These flows are not caused by the one 125.0000 LYD slip in the hard case; they are taught by reading real seeded history in the "after closing" room. Only the fee reversal idea links back to the slip's ledger copy.

**Capabilities:** C-24, C-25, C-26, C-27, C-60, C-63.

---

## A08. Governance, approvals & audit — room: Two-key cabinet

**Taught under L1.** The two-key cabinet and the permanent diary. Sensitive actions need an **approval** (permission slip that a second person must check): 33 subject types (join request, KYB document, merchant, application, wallet, POS terminal, adjustment, cash-out, commission profile, velocity rule, GL shard repair, AML case/rule, reporting rule/schema/report/filing adapter, operator case, worker control, gateway version/gateway/credential set, route health override, user, access role, backup policy, storage legal hold, platform setting, feature flag, config definition override, report AML bypass, beneficial owner). The states run `DRAFT`, `PENDING_REVIEW`, `APPROVED`, `EXECUTED`, `REJECTED`, `EXPIRED`; modes are standard or emergency ratification; **maker** and **checker** must differ and the checker must hold the domain role; a partial unique index enforces one open request per subject. Request expiry is handled by the housekeeping worker. **Checklists** (short confirmation lists required before sensitive actions) front critical writes and exports. Every action writes an append-only **audit log** (permanent record of who did what), shipped by the audit shipper worker to the audit database and chained by a daily signed **audit anchor** (daily signed proof of the audit chain); client exports are audited. Live point-in-time: 999 approvals (171 pending: 125 adjustments, 41 operator cases, 2 gateway versions, 2 merchants, 1 AML case), 3,819 audit rows.

**First action — open one pending approval.**  
**Where** — Admin portal → **Approvals** (`/approvals`), signed in as `dev-admin@payment-gateway.local`.  
**Do** — Open the pending list and one pending request; read the decision brief and current-versus-proposed change.  
**Enter** — Nothing.  
**See** — Pending approval rows with subject, what changes, requester, state and expiry; opening one shows the change details and the maker/checker state.  
**Meaning** — Sensitive changes wait for a second authorised person; the cabinet leaves a record even when nothing is approved.  
**If not** — If the list is empty, clear filters or confirm the seed's approvals summary (`GET /api/v1/admin/approvals/summary`); the read-only check reports 171 pending (point-in-time). Do not approve anything to continue.

**Strain** — Medium. A shopkeeper rarely sees maker-checker; the cabinet works as a back-office room. Case A's Day 1 checklist and Day 3 Fake Rails confirmation give small real touches.

**Capabilities:** C-06, C-28, C-29, C-30.

---

## A09. AML, compliance & confidentiality — room: Sealed back room (with Case B as Day 5)

**Taught under L1.** The sealed carbon copy. Day 5 (Case B) is the main teaching action: the confidential **AML case** `AML-00021565` for Zainab Al-Ghariani Foodstuffs - Misrata (`IN_REVIEW`, `HIGH`, rule `AML-SINGLE-LARGE-SYNTHV1`, `confidential: true`, linked payment `PA-MXVMDH1X-9D1A69552A`, 19,530.00 LYD). The room adds the surrounding facts: screening against sanctions/PEP/adverse-media/watchlist lists with dispositions; seven AML rule types (single amount, cumulative window, structuring, risk tier, counterparty country, rail, merchant-direct amount) with actions hold/flag/block/case-only; the 22-stage guard creates an `AML_HOLD` (compliance has paused this payment for review) substatus that keeps the slot and blocks finalize until release or void through governance; AML cases have evidence in the object vault (`AML_CASE_ATTACHMENTS`) and an AML case runs from open review (`OPEN`) through `IN_REVIEW` and `PENDING_CHECKER` to `RELEASED`, `REJECTED_VOID`, `FROZEN` or `ESCALATED_STR` (escalated suspicious-transaction report); daily monitoring worker sweeps; confidentiality is enforced in core and edge (COMPLIANCE/MLRO/`aml.read_confidential`; `403 CASE_CONFIDENTIAL`; operator cases hide AML cases; **tipping-off guard** blocks AML markers in merchant/customer messages and report templates flagged `requires_confidential_aml` are excluded from merchant catalogues). The **incident board** shares this room: incidents have severity, timeline, responders, actions, links, communications and a report; the live seed has zero incidents. Live: 133 AML cases, 5 rules, 5 reporting rules.

**First action — open the confidential queue in Case B Action 1.**  
**Where** — Admin portal `http://127.0.0.1:8080/aml/cases`, signed in as `dev-admin@payment-gateway.local` (`COMPLIANCE`).  
**Do** — Open the AML Cases queue and scan for `AML-00021565` without using the case-reference search (which returned 0 in the walk). Do not open the detail drawer today (known 500).  
**Enter** — Nothing; leave search blank.  
**See** — Header **AML Cases**, badge **AML-CONFIDENTIAL**, the restriction banner, and the `AML-00021565` row with `HIGH`, `IN_REVIEW`, rule `AML-SINGLE-LARGE-SYNTHV1`, `19,530.00 LYD`.  
**Meaning** — Only the authorised reviewer gets this sealed copy; the next actions prove the wrong role and the merchant do not.  
**If not** — If no row appears, clear filters and pick another **AML-CONFIDENTIAL** row; if redirected to Dashboard you are signed in with a non-AML account. If you opened the drawer and got 500, it is the known `ref_type::text` defect; record it, continue, Phase 4 fixes it.

**Strain** — Strong on "one shop": Case B needs another seeded merchant (Zainab) and three seats (compliance reviewer, operator, merchant owner), so Day 5 explicitly shifts to the market row's shared back office. Incidents have zero live records, so that part is reference teaching until Phase 4 adds a fixture/scenario.

**Capabilities:** C-31, C-32, C-33, C-34, C-58.

---

## A10. Regulatory reporting & report engine — room: Regulator's letter tray and report workshop

**Taught under L1.** Far from the counter, the shop still produces official letters and business reports. **Regulatory reporting** drafts returns (STR/LTR/PSP-M/AML-Q/AML-A/INC) from `reporting_rules` and schemas; the seven seeded Central Bank of Libya (`CBL`) baseline schemas are **provisional schemas** (regulatory schema not yet confirmed for filing), so filing is refused (`409 REPORT_SCHEMA_NOT_CONFIRMED`, `REPORTING_RULE_PROVISIONAL`, `REPORT_OUTPUTS_REQUIRED`) until a person confirms a schema. Outputs are generated as XML, XLSX or DOCX (markup, spreadsheet and Word document formats) with validation states; **filing adapters** (manual or HTTP, sealed secrets, maker-checker) record external submissions (`PENDING/SUBMITTED/FAILED/ACKNOWLEDGED/REJECTED`); approved output bytes are hash-bound and go stale if changed. The **report engine SDK** compiles a **report spec** (JSON definition of a report) into parameterised read-only SQL inside `REPEATABLE READ READ ONLY`, verifies three layers, applies decimal transforms (39 operations), infers PII/authority rules, supports merchant scope and AI **report transcript** (complete instructions for authoring), preview mock/live, and paginated browser preview/print with **chrome** (report header and footer design). Browser Paged.js (page-layout library) prints in the browser; asking the server for a PDF returns `501 SERVER_PDF_NOT_CONFIGURED` (**SERVER_PDF 501**, known product boundary). Live point-in-time: 6 regulatory reports (4 DRAFT, 2 SUBMITTED), 5 reporting rules; `report_definition_specs` 0, `report_chrome_specs` 2.

**First action — read a drafted regulatory report.**  
**Where** — Admin portal → **AML & Compliance → Reports** (`/aml/reports`), signed in as `dev-admin@payment-gateway.local`.  
**Do** — Open the reports list and one DRAFT report.  
**Enter** — Nothing.  
**See** — Draft regulatory returns for the seeded rules (PERIODIC_RETURN and SUSPICIOUS_ACTIVITY types) with provisional/locked filing state (`DRAFT` means prepared but not submitted; `SUBMITTED` means sent); reporting rules count 5. Opening Reporting Studio (`/aml/reporting-studio`) shows the provisional baseline schemas and the filing gate.  
**Meaning** — A draft is not a filing; the gateway refuses to send an unconfirmed schema or a stale output.  
**If not** — If the list is empty, the live reports summary must still show 6 reports; check the read-only summary. Do not file or confirm a schema to continue.

**Strain** — Strong. Nothing in a shopkeeper's week prepares regulatory XML/DOCX/SQL reports or report-chrome authoring. The room is a separate "regulator's letter tray and report workshop" with read-only inspection; the honest SERVER_PDF and provisional-schema limits are taught here.

**Capabilities:** C-35, C-36, C-37, C-63.

---

## A11. Operators, cases & monitoring — room: Ops desk

**Taught under L1.** Behind the curtain sits the ops desk where trouble becomes a ticket. **Operator cases** (staff work tickets) have seven kinds (`UNKNOWN`, `HELD`, `CONFLICT`, `MISMATCH`, `LATE_SUCCESS`, `MANUAL_REVIEW`, `UNMATCHED_STATEMENT`), a human reference (`CASE-YYYY-#####`), priority P1/P2/P3 with default SLAs 4/24/72 hours, resolution codes, states `OPEN/IN_PROGRESS/PENDING_CHECKER/RESOLVED`, code-owned **case types** (64 distinct codes) with confidentiality (normal/confidential/AML) and allowed actions, append-only events and links, assignment and bulk actions. The **case sink** dedupes keyed inserts and auto-resolves when the source clears. The **platform monitor** (60-second loop) runs standard and money-path checks (backup, workers, checkpoints, outbox age, KYB backlog, journal default rows, certificates, Redis, stale `UNKNOWN`, unscheduled refunds, object storage, communication unconfigured) and opens one keyed case per condition. The **deadline worker** (5-minute loop) handles seven SLA/deadline rules (operator, AML, join, dispute, cash-out, emergency ratification/lapse, report overdue). The Admin dashboard, `/stats/overview`, `/operations/metrics`, Jobs & Outbox, notifications and route health are the shop's instrument panel. Live point-in-time: 1,176 cases (417 open, 157 in progress, 41 pending checker, 561 resolved; P1 747/P2 386/P3 43; 835 unassigned, 546 overdue); failed notifications 28.

**First action — open one open operator case.**  
**Where** — Admin portal → **Operator Cases** (`/operator-cases`), signed in as `dev-admin@payment-gateway.local`.  
**Do** — Filter/open an open case and read its type, priority, timeline and links.  
**Enter** — Nothing.  
**See** — Case list with human references and priorities; opening a case shows its type, state, timeline events and linked source; summary counts match the live API (open > 0, point-in-time).  
**Meaning** — When a worker or monitor finds trouble, it does not vanish; it becomes a traced piece of work.  
**If not** — If filters hide everything, clear them; if the page errors, check the admin session and open `/api/v1/admin/operator-cases/summary` read-only.

**Strain** — Strong. A shop owner never sees operator cases; this is a staff back room. The only direct link to the slip is the stale `UNKNOWN` P1 case explained in Case A's fold.

**Capabilities:** C-38, C-40, C-46.

---

## A12. Fake Rails emulator & Sandbox execution plane — room: Practice counter

**Taught under L1.** The shop's practice counter at the back. The **Sandbox plane** is a separate core process on port 4005, database `payment_gateway_sandbox`, plane fence row `SANDBOX`, separate vault plane paths and KEKs; links start `sbx_`; rows never mix with Live. Sandbox exposes 30 merchant routes, 24 admin routes and 14 Fake Rails proxy routes with overview, demo/history seeding, reset, wallet/status, simulated cash-out, refund, dispute simulator, webhook test-ping, reconciliation import and Fake Rails account/clearing/scenario/webhook/statement operations; UI has merchant Sandbox Studio (`/portal/sandbox/*`, 26 routes) and admin Sandbox pages (`/sandbox/*`, 39 routes). `seed sandbox-providers` provisions 20 emulated provider families with separate credentials in the vault; `seed testing-live-providers` is Live-only under testing-server attestation. **Fake Rails** runs 20 provider families, 10 failure modes, 5 **chaos presets** (`healthy`, `clean`, `flaky`, `timeout_on_confirm`, `outage`), magic deterministic fault inputs, pretend accounts, holds, movements, clearing pools, statements, webhooks and refunds; it stores in PostgreSQL schema v5. Production limits: Sandbox dispute simulator takes WON/LOST notes only, some sandbox paths do not support partial refund (`PARTIAL_REFUND_NOT_SUPPORTED`), official-provider sandbox on Live flag is false, external official providers NOT VERIFIED. Live: 20 emulated providers/routes in both planes; Fake Rails 201 accounts, 14,264 transactions (mostly LIVE), 20 scenarios, 0 webhook deliveries.

**First action — open the provider rack of the pretend bank.**  
**Where** — Fake Rails portal `https://127.0.0.1:8447/providers` (accept the internal certificate), signed in as `tester_admin`.  
**Do** — Open the provider list and the Edfali provider page.  
**Enter** — Nothing.  
**See** — The 20 provider families with their documents; Edfali's page shows its OTP collection mode and endpoints; the live health check `/rails/edfali` returns 200 with `gateway: edfali`, collectionModes `["OTP_PULL"]` (the buyer types the code on the checkout page).  
**Meaning** — The pretend bank is a real multi-provider emulator; the timeout fault from Day 1 is one setting on one rail.  
**If not** — If login fails, confirm `https://` on port 8447 and accept the internal certificate; if `/ready` shows the web page use `/health` instead.

**Strain** — Mild. The practice counter supports Day 1 and Case A directly; the other 19 providers, clearing, statements and webhooks are reference features in folds, not required in the week.

**Capabilities:** C-41, C-42, C-43, C-55, C-57.

---

## A13. Object storage, backup & disaster recovery — room: Safety cabinet

**Taught under L1.** The shop's safety deposit cabinet. Evidence files become encrypted **storage objects** (one encrypted file's control record) in the **object storage (vault)** over mTLS port 4095: `pgos1`/`pgos2` sealed blobs with per-plane KEKs, namespace list (KYB documents, reconciliation statements, regulatory reports, report studio assets, merchant statements, dispute evidence, AML attachments, brand assets, backup artifacts), locks, legal hold, AV quarantine, retention and GC maintenance worker (60 s); production selects the vault fail-closed (never local disk fallback). The **backup daemon** (mTLS port 4090) uses the `pg-native` engine: full, delta and **WAL** (write-ahead log of database changes) archives in PGBKv3 chunked encrypted envelopes (PGBKv2 readable), signed manifests, catalog, policy, drills with object-storage manifest/escrow and drill decryption via `wal-fetch`. A **restore drill** (practice restore that proves backup is usable) restores the latest backup to a scratch database and checks ledger parity, audit and objects before decrypting a bounded sample. Honest live state: admin summary shows `REMOTE_MTLS` healthy, KEK version 1, 608 ACTIVE objects, 608 locks, 0 quarantine/scrub errors; backup overview healthy, WAL lag 0; today's scheduled delta failed with `delta backup needs summarize_wal = on ... (it is "off")` while the last full backup and restore drill PASSED. Remote S3/Drive state backup, two-host restore drill and direct mTLS health are NOT VERIFIED from the unprivileged truth session.

**First action — read the backup and drill status (including the honest failure).**  
**Where** — Admin portal → **System → Backups** (`/system/backups`), signed in as `dev-admin@payment-gateway.local`.  
**Do** — Open the overview and read the latest backup runs, drills and policy.  
**Enter** — Nothing.  
**See** — Engine `pg-native`, healthy true, WAL lag 0, targets local-repo/postgres-primary; a latest full backup and restore drill PASSED; a scheduled delta FAILED with the `summarize_wal = off` message. The Object Storage page (`/system/object-storage`) shows 608 ACTIVE objects, 608 active locks, KEK version 1, 0 quarantine pending, 0 scrub errors.  
**Meaning** — Evidence is encrypted and locked, and a backup only counts after a restore drill; the dashboard tells the truth about the failing delta.  
**If not** — If the page says daemon unreachable, check the admin session and read-only overview; do not try to read mTLS daemons from the browser.

**Strain** — Strong. Backups, KEKs, WAL and restore drills do not happen in a shopkeeper's day; the room is a staff-only safety cabinet. The failing delta is a real operational story the room teaches honestly.

**Capabilities:** C-44, C-45, C-61, C-63.

---

## A14. Evolution: dynamic config, workers, flags, policies & events — room: Switch panel

**Taught under L1.** The switch panel behind the counter: **Evolution (v2)** (runtime controls for config, flags, workers, policies) with `config_definitions` and versioned values/history/rollback, governed overrides requiring a `CONFIG_DEFINITION_OVERRIDE` approval, `feature_flags` with targeting rules (`rules_json`), `worker_controls` (enabled, interval, batch, concurrency, dry-run, paused-until), policies for Libya business calendar and retry, approval-driven execution for `WORKER_CONTROL`, `FEATURE_FLAG` and `CONFIG_DEFINITION_OVERRIDE`. The room also covers **sandbox sync** (`POST /internal/admin/sandbox/sync` running allowlisted reference/catalog tables LIVE → SANDBOX through staging COPY/upsert, blocking personal data (`PII`) and ledger rows, writing `sandbox_sync_audits` and bumping `live_sync_revision`), checkout `SSE` (server-sent events) replay (`Last-Event-ID`), merchant external events/schema/OpenAPI (machine-readable API description) and webhook delivery attempts. Built-in definitions/worker controls/flags seed lazily on first read (live tables were 0 rows until first use). Admin UI places these under Platform Settings' Evolution tabs and Jobs & Outbox's Runtime workers/Sandbox Sync; the live UI edit journey was **NOT VERIFIED** in the truth pass.

**First action — make the lazy switch list appear, then read it.**  
**Where** — Admin portal → **Platform Settings** (`/settings/platform`) → the Evolution sections, signed in as `dev-admin@payment-gateway.local`.  
**Do** — Open the Evolution config/flags/policies sections (read-only; do not save).  
**Enter** — Nothing.  
**See** — On first read, the built-in config definitions, worker controls, feature flags, retry and SLA policies seed themselves (0 rows before, populated after); definitions show type/default/scope and history/rollback controls.  
**Meaning** — Runtime behaviour is configurable with approvals and history, not only compiled code; lazy seeding means the table starts empty on a fresh install.  
**If not** — If the page still shows empty tables, reload once (the first GET seeds); if edit is unavailable, that matches the NOT VERIFIED live edit path; continue read-only.

**Strain** — Strong. A shopkeeper does not edit feature flags or worker controls; the switchboard is a back-office room. Only the Sandbox sync concept loosely connects to the practice counter.

**Capabilities:** C-47.

---

## A15. Security, identity, access & sessions — room: Staff badges and keys

**Taught under L1.** Who holds which key to which copy. Staff have seven roles (`GATEWAY_ADMIN`, `SECURITY_ADMIN`, `FINANCE`, `COMPLIANCE`, `MLRO`, `OPERATOR`, `SUPPORT`), 58 authority keys plus `*` in 11 groups (onboarding, operations, finance, compliance, reporting, gateways, governance, identity, security, settings, wildcard) and custom role-based access control (`RBAC`) roles; merchant roles are `MERCHANT_ADMIN`, `MERCHANT_STAFF`, `MERCHANT_CASHIER` with 17 authorities. Edge checks are advisory, core enforces. Sessions use Ed25519 EdDSA v2 signing with HS256 dual-accept, `kid`, JWKS and introspection endpoints, refresh token families with reuse detection, revocations in table + Redis; central MFA guard answers `403 MFA_REQUIRED`; cookie mode requires session-bound `x-pg-csrf`; API tokens are v1 (`pg_live_...`/`pg_test_...`) and v2 (`pg_<plane>_<publicId>_<secret>` HMAC) with scopes and IP allowlist and work only on `/internal/merchant/external/*`; internal transport is mTLS with public-key infrastructure (`PKI`) leaves and certificate revocation list (`CRL`) reload; secrets use a key management service (`KMS`) and Vault v2 bound AAD; logs redact and reject PAN/CVV; rate limiters use Redis sliding/fixed windows; row-level security (`RLS`) policies exist while core runtime runs cross-tenant with explicit merchant filters. Live: dev-admin COMPLIANCE login 200, dev-checker MLRO, dev-merchant login 200 then repeated login 429; 7 access roles, 82 role-authority rows. CRL reload, full role matrix live and external official mTLS remain NOT VERIFIED.

**First action — read one user's badge.**  
**Where** — Admin portal → **Users** (`/users`), signed in as `dev-admin@payment-gateway.local`; open `uat.operator@pg.dev`.  
**Do** — Open the Users list and the `uat.operator@pg.dev` detail; read role and authorities.  
**Enter** — Nothing.  
**See** — Role `OPERATOR` (maker, not checker), active, MFA off, eight non-AML authorities (`attempt:inquire, attempt:read, case:read, case:write, kyb:read, kyb:write, merchant:read, report_engine:run`) — no `aml:*` and no `aml.read_confidential`.  
**Meaning** — What a person may see is decided by explicit authorities, which is why the same operator is bounced from AML in Case B.  
**If not** — If `uat.operator@pg.dev` is missing after a reset, note the missing Phase 4 fixture; do not inspect `dev-admin` as an unprivileged example (it carries `*`).

**Strain** — Medium. Crypto details, refresh families and RLS are far from a shop's day and live in folds; Case B gives the roles a physical meaning (which copy a seat may see).

**Capabilities:** C-07, C-48, C-49, C-51, C-52.

---

## A16. Communication & external integrations — room: Post room

**Taught under L1.** The post room: email via SMTP transport (configured locally against Maildev at SMTP 1025 / web inbox 1080), SMS via signed webhook with `SmsMode` (`OFF/AUTH_ONLY/CRITICAL_ONLY/ALL`; default CRITICAL_ONLY; live disabled because webhook URL/secret missing), 62 notification templates (bilingual EN/AR, classes PUBLIC/MERCHANT/INTERNAL, tipping-off checks), queued notifications delivered by the 5 s outbox notification worker (4,470 live: 2,663 delivered, 1,760 suppressed, 28 failed, 19 sent), encrypted platform-setting secrets, admin communication status/test-email, merchant outbound **Standard Webhooks** (signed id/timestamp/signature, current + previous rotation secret, pinned public egress with no redirects, retries and disable-after-failures; 0 endpoints live), Google OAuth 2.0 PKCE flow (code complete, disabled live `GOOGLE_AUTH_ENABLED=false`), and gateway egress (mTLS client cert, 10 auth methods, token cache, 2 MiB cap, pinned DNS/allowlist, Fake Rails scoped headers). Auth maintenance gating shows a maintenance screen when communication is unconfigured; live email is configured so it is not shown.

**First action — open the local inbox and read a captured message.**  
**Where** — Maildev inbox `http://127.0.0.1:1080/` (no sign-in; loopback).  
**Do** — Open the inbox and click the latest message; read its subject, recipients and body.  
**Enter** — Nothing.  
**See** — Captured test emails in memory (18 at truth time; includes sign-in codes, invitations, resets); the admin communication status (`GET /api/v1/admin/settings/communication/status`) shows email enabled/configured via ENV_BOOTSTRAP with last delivery SENT, SMS disabled missing webhookUrl/webhookSecret.  
**Meaning** — Sign-in codes and notices are real messages sent through the gateway's communication layer; nothing leaves the test machine.  
**If not** — If the inbox is empty, the mail sink may have restarted; trigger a real message through a product login/forgot-password flow (Case B Action 3 does this). If the page is unreachable, check the test-server mail sink on port 1080.

**Strain** — Medium. The post room is a side room; it touches Case B (merchant MFA code) and onboarding notifications, not the 125.0000 LYD slip.

**Capabilities:** C-05, C-49, C-50, C-56.

---

## A17. Portal surfaces (Admin, Merchant, Checkout, Fake Rails) — room: Four shopfronts

**Taught under L1.** The four counters a person actually stands at: Admin portal (119 routes across 36 groups), Merchant portal (58 routes), Checkout portal (5 routes), Fake Rails tester portal (18 routes), all built on the shared `@pg/ui` design system (Vue 3.6 Vapor primitives, tokens, provider; consumed through an alias and guarded by UI audit/icon/typecheck/test gates). Home introduces each portal as the seat a participant uses: buyer → Checkout; shop → Merchant; staff → Admin; pretend-bank tester → Fake Rails; this guide → UAT Studio. The room shows the key screens by group (dashboard, merchants/merchant360, join requests, KYB, wallets, applications, transactions, approvals, users/roles, audit, AML, incidents, operator cases, disputes, adjustments, cashouts, reconciliation, finance, gateways/wizard, rails/routes, reports, settings, backups/jobs/object storage, sandbox; merchant onboarding, links, payments, disputes, cashouts, developers, reports, credentials, team, sandbox; checkout pay/status/certificate; Fake Rails providers/merchants/transactions/accounts/scenarios/chaos/webhooks/statements/diagnostics/help). All four portals returned HTTP 200 with expected titles; exhaustive browser click-through of every route was NOT VERIFIED in the truth pass.

**First action — open each shopfront's front door and read its title.**  
**Where** — Four browser tabs: Admin portal `http://127.0.0.1:8080/`, Merchant portal `http://127.0.0.1:8082/` (public) or `http://127.0.0.1:8085/` (LAN), Checkout portal `http://127.0.0.1:8083/pay/<your Day 1 link key>`, Fake Rails portal `https://127.0.0.1:8447/` (accept internal certificate).  
**Do** — Open each page; read its title and first heading.  
**Enter** — Nothing.  
**See** — Admin shows its login page (`Payment Gateway · Admin`); Merchant shows its public landing (`Payment Gateway · Collect on any rail. Reconcile every dinar.`); Checkout shows the pay page for the Sandbox link with the merchant name and 125.0000 LYD; Fake Rails shows its sign-in page (`Fake Payment Rails · Chaos Tester Portal`).  
**Meaning** — One system, four different front doors for four different people; no one portal is the whole gateway.  
**If not** — If Checkout at `/` shows a not-found page that is expected (the payer page lives at `/pay/<key>`); if Fake Rails warns about the certificate, accept the internal CA for this test site.

**Strain** — Low. The four portals are directly used in the week; only the @pg/ui internals stay in the Proof fold.

**Capabilities:** C-54, C-55.

---

## A18. Guide, Academy, Companion, UAT Studio & engineering tooling — room: Library and training room

**Taught under L1.** The back-room bookshelf: the Admin **Guide** (15 books, 148 articles in EN + AR, 173 glossary terms, 27 safeguard cards with 123 checklist items, 36 situations, 8 reading paths, 75 quick answers, 3 data blocks, 33 context-map screens, 19 error codes, 140 edge cases, search palettes, context help, reference popovers), the **Academy** (8 tracks, 12 modules, 58 lessons, 116 checks, 242 exam-pool questions, 18 labs, 104 lab tasks, 8 exams, 13 drills, 7 pages; server-graded exams, cooldowns, progress merge, opaque certificates verified through the Checkout public route `/api/v1/verify/certificate/:publicId`, team view/export), the **Companion app** (offline Android snapshot, same content, 2,499,791-byte bundle, schema 1), provider contracts (20 manifests, 321 docs), and engineering tooling (`pg-bench` load harness, verification gates). UAT Studio is the guide in the tester's hand: its Data Lab prepares test data (today old actions are broken; Phase 4 rebuilds them); its UAT runs record progress in SQLite.

**First action — open the Guide and look up a word from the slip.**  
**Where** — Admin portal → **Guide** (`/guide`), signed in as `dev-admin@payment-gateway.local`.  
**Do** — Open the Guide and search for `UNKNOWN` (or open a book article and a glossary term).  
**Enter** — `UNKNOWN` in the guide search.  
**See** — Matching guide articles and glossary entry for `UNKNOWN`, plus safeguard cards and context help links; the content counts in the guide meta match 148 articles / 173 glossary terms.  
**Meaning** — The product carries its own searchable handbook and training; you never have to guess a term or policy.  
**If not** — If search returns nothing, clear the query and browse books; if the Guide page fails to load, confirm the admin session and route `/guide`.

**Strain** — Strong. The library and training room is not a money event and has no effect on the slip; it is honest support content reached from Home and from the Guide/Academy menus. The inactive/test-only Companion on a real Android device remains unverified here (no device connected in truth pass).

**Capabilities:** C-53, C-62, C-64.

---

## Capability map (C-01 to C-64)

Each capability is taught in a room/section above and/or in `script.md`; "checked" means the read-only verifier or the action's pass line in Phase 4 reads real server state, or a named build gate checks it. No capability has a blank cell.

| ID | Area / room | Taught where | Checked where |
|---|---|---|---|
| C-01 | A01 Machine room | Home building paragraph + Machine room | First action Jobs & Outbox; read-only server check of core health/29 workers/leader keys in Phase 4; boot refusal explained in fold |
| C-02 | A01 Machine room | Home building; Machine room; test server facts | Build/ops gates and read-only release facts (`v0.1.0-e16019f1`, one commit behind HEAD); no browser mutation |
| C-03 | A02 Rail rack | Home scene/rail rack; Lesson Day 1 Edfali rail | First action Admin Gateways; read-only gateways total 20; Day 1 ready check visible Edfali rail |
| C-04 | A02/A04 | Home rail rack; Day 1 pay summary | Day 1 ready check reads visible rails; room read-only route health summary 20 HEALTHY/ACTIVE |
| C-05 | A03/A16 | Market office; Post room | Case B Action 3 real Forgot password + Maildev email code + Verification code; Google disabled noted |
| C-06 | A08 Two-key cabinet | Home permanent diary; Market office; Two-key cabinet | Read-only approvals summary + one-open unique index; `uat.operator` fixture note in Case B |
| C-07 | A15/A09 | Staff badges; Case B | Case B Actions 1–2 UI redirect + API 403; Action 3 merchant 401/404; Admin Users read of operator authorities |
| C-08 | A03 Market office | Market office | First action Onboarding; plus Admin Join requests list read-only; lifecycle/SLA explained in fold |
| C-09 | A03/A13 | Market office; Safety cabinet | Admin KYB list read-only (448 seed docs); vault namespace and quarantine explained; scan worker |
| C-10 | A04 Counter | Home counter; Day 1 workspace | Day 1 prep counts 1 wallet/1 application; merchant wallet list read-only scoped to own merchant |
| C-11 | A04 Counter | Home payment link; Day 1 prep 2 | Day 1 link `PENDING` and pay summary pass; cancel/QR/fee-bearer/expiry in room fold |
| C-12 | A04/A17 | Counter; first action pay summary | Day 1 ready check reads pay summary fields (merchant name, 125.0000, badge, Edfali) |
| C-13 | A04/A05/A09 | Home everyday payment; Rail rack | Case A Step 1 passes guard pipeline (attempt `AWAITING_CUSTOMER`); refusal path in C-59 |
| C-14 | A04 | Case A Steps 1–2 and 5 | Read-only status/success checks; OTP wrong/retry and other routes in folds |
| C-15 | A05 Stamp shelf | Home stamp shelf fold; Case A | Read-only attempts statuses along `AWAITING_CUSTOMER → UNKNOWN → VERIFYING → SUCCEEDED`; full map/illegal walls in room |
| C-16 | A05 Stamp shelf | Home everyday payment; Case A Step 2 + fold | Case A Step 2 proof step log 504 → `UNKNOWN`; fold stale P1 escalation; expiry sweeper explained |
| C-17 | A05 Stamp shelf | Case A Step 5; Stamp shelf | Case A Step 5 inquiry resolves `UNKNOWN → SUCCEEDED`; late-success/suspense in room fold |
| C-18 | A05 Stamp shelf | Case A Step 6 + How it works fold | Case A Step 6 exact replay: 1 attempt, 1 entry, 5 lines, debits=credits=126.5000; constraints checked |
| C-19 | A04/A05 | Case A Step 5 | Payer status page shows Payment Complete with receipt; `/return` redirect dead-host workaround in If not |
| C-20 | A04 Counter | Counter room | First action Merchant POS list read-only; POS states/stream/cancel explained in room fold (no mutation) |
| C-21 | A06 Money book | Day 3 slip ledger copy; Money book | Case A Step 5/6 ledger check 5 lines 126.5000; Admin Sandbox Journal Entries read; invariant unbalanced 0 |
| C-22 | A06 Money book | Home money book; Money book | Admin finance Invariant (`/finance/invariant`) read-only unbalanced 0; live 2,847 shards/checkpoints; repair in fold |
| C-23 | A06 Money book | Money book | Fee line 1.5000 in Case A ledger proves commission; pricing/commission read-only; netting in fold |
| C-24 | A07 Money out and back | Money out room | Admin Cash-outs list read-only (160 seed); approval/treasury legs explained |
| C-25 | A07 Money out and back | Money out room | Admin Adjustments list read-only (657 seed); proportional split/approval explained; maybe sample read |
| C-26 | A07 Money out and back | Money out room | Admin Disputes list read-only (203 seed); Sandbox notes-only limit stated honestly |
| C-27 | A07 Money out and back | Money out room | First action Admin Reconciliation run; read-only run/item results; XLSX refusal `XLSX_PARSER_UNAVAILABLE` shown |
| C-28 | A08 Two-key cabinet | Home promises; Two-key cabinet | First action Admin Approvals list read-only pending count; maker≠checker/one-open rule read in summary/index |
| C-29 | A08 Two-key cabinet | Permanent diary section | Admin Audit Logs (`/audit-logs`) read-only row; audit_log count/anchors read; client export audited explained |
| C-30 | A08 Two-key cabinet | Two-key cabinet; Case A prep/Step 4 | Case A "complete any checklist if shown" and Step 4 confirmation/checklist; checklists presence read; Guide safeguard cards |
| C-31 | A09 Sealed back room | Home; Case B; Sealed back room | Case B Action 1 confidential case row; Action 3 `AML_HOLD`; read-only AML rules 5/cases 133 |
| C-32 | A09/A15 | Home promise; Case B | Case B Actions 1–4: list visible, operator 403/redirect, merchant 401/404 and stripped keys, operator-case 404 |
| C-33 | A09 Sealed back room | Case B; Sealed back room | List API works; detail 500 documented as blocked with Phase 4 fix; lifecycle/evidence in room; Phase 5 recheck |
| C-34 | A09 Sealed back room | Incident board in Sealed back room | Admin Incidents (`/incidents`) read-only empty state; zero live incidents stated; timeline/report explained |
| C-35 | A10 Regulator's tray | Regulator's letter tray | First action Admin AML Reports read-only draft; 6 reports/5 rules read; provisional gate `409 REPORT_SCHEMA_NOT_CONFIRMED` |
| C-36 | A10 Report workshop | Report workshop | Reports Chrome (`/reports/chrome`) read-only 2 seed specs; Studio verifier/transcript read-only; report specs live 0 noted; build gates |
| C-37 | A10 Report workshop | Report workshop | Browser Paged.js preview/print read-only inspection; SERVER_PDF 501 boundary documented; no server PDF claimed |
| C-38 | A11 Ops desk | Home ops desk; Ops desk | First action Operator Cases list + one open case read-only; Case B operator-case 404 hiding; source-clear explained |
| C-39 | A01/A11 | Machine room; Jobs & Outbox | First action Jobs & Outbox summary; read-only core health shows 29 workers running, queue healthy |
| C-40 | A11 Ops desk | Ops desk | Operator cases summary read-only (1,176 total, open/P1 counts); monitor/deadline loops explained |
| C-41 | A12 Practice counter | Home practice counter; Case A prep 3 | First action Fake Rails Providers/Edfali; `/rails/edfali` 200; Case A timeout preset verified 100% failure |
| C-42 | A12 Practice counter | Home scene/practice; Case A prep 1 | Case A `plane: SANDBOX` overview + `sbx_` workspace; separate plane explained; no live mutation |
| C-43 | A12/A02 | Rail rack; Practice counter | Provider policy read-only `allowOfficialSandboxOnLive=false`, `testingServerAttested=true`; production rule explained |
| C-44 | A13 Safety cabinet | Safety cabinet | Admin Object Storage summary read-only: REMOTE_MTLS, 608 ACTIVE, KEK 1, 0 errors; vault namespaces/locks explained |
| C-45 | A13 Safety cabinet | Safety cabinet | First action Admin Backups read-only overview, PASSED drill, failing delta message; pg-native engine explained |
| C-46 | A01/A11 | Machine room; Ops desk | Jobs & Outbox summary read-only (outbox 0, failedNotifications 28, shards 2,847); health/metrics explained |
| C-47 | A14 Switch panel | Switch panel | Platform Settings Evolution read-only triggers lazy seed; definitions/history read; live edit path marked NOT VERIFIED |
| C-48 | A15 Staff badges | Staff badges; Case B | Admin Users read of `uat.operator` authorities; Case B sign-in + email code; 403/401 checks; session rules in fold |
| C-49 | A15/A16 | Staff badges; Post room | Admin Applications (`/applications`) token view read-only; external boundary/webhooks explained; 0 live webhook endpoints noted |
| C-50 | A16 Post room | Post room; Case B Action 3 | First action Maildev read (18 messages); read-only communication status email configured, SMS disabled |
| C-51 | A15/A13 | Staff badges; Safety cabinet | Admin Credential Sets (`/credential-sets`) masked rows read-only; vault KEK summary; PAN/CVV rejection explained |
| C-52 | A15/A17 | Home four shopfronts; Staff badges | Admin global search for `PA-MXZ4MKXE-6F84012524` or Arabic merchant name read-only; bounded 1–2 char recency explained; Phase 4 verifies |
| C-53 | A18 Library | Library | First action Admin Guide search `UNKNOWN`; read-only Guide/Academy meta counts; public certificate verification route explained |
| C-54 | A17 Four shopfronts | Four shopfronts | First action opens all four portal landing pages; HTTP 200/title checks; browser gate in Phase 4/5; @pg/ui in fold |
| C-55 | A04/A12 | Counter; Practice counter; Day 1 pay page | Day 1 pay page shows test-mode badge/rail; sandbox inspector available on Sandbox links; Phase 4 browser check |
| C-56 | A16 Post room | Post room | Admin communication status read-only (email configured, SMS disabled); maintenance gating explained; no maintenance live |
| C-57 | A05/A12 | Case A Days 2–4 | Case A Steps 1–6 pass read-only checks: UNKNOWN, no journal, PAID, SUCCEEDED, 1 charge |
| C-58 | A09 | Case B Day 5 | Case B Actions 1–4 pass read-only checks: authorised list, operator 403, merchant stripped, confidential true |
| C-59 | A04/A05/A09 | Home guard pipeline; Rail rack; Day 1 | Admin Transactions filter a seeded `BLOCKED` attempt read-only; seeded 519 blocked have clear reason/no junk ledger; rule types in fold |
| C-60 | A05/A07/A02 | Stamp shelf; Money out room; Rail rack | Admin Reconciliation opens non-matched seed item; Routes health summary read-only 20 healthy; late-success/suspense/breaker explained |
| C-61 | A13 Safety cabinet | Safety cabinet | Admin Backups overview read: scheduled delta FAILED `summarize_wal=off`, latest full/drill PASSED; drill parity checks explained |
| C-62 | A01/A18 | Machine room QA gate; Test server facts | Build gates: schema snapshot/codegen/SQL-only, migrate lint, routes check, golden manifest, project-design check; release facts read-only |
| C-63 | A07/A10/A12/A16/A13 | Pad margin strip; rooms named there | Read-only limits shown/verified: XLSX 400, SERVER_PDF 501, provisional 409, sandbox dispute notes-only, official sandbox off, Google/SMS disabled, delta `summarize_wal` failure, external labs NOT VERIFIED |
| C-64 | (build boundary) | Not shown to tester; parity screens absent per R8 | Build/CI gate checks removal of migration-parity UI/scripts/docs/tests; real money parity (ledger/backup/storage) stays under C-21/C-45/C-44 |

---

## Where L1 strains most (summary for Review 1)

1. **Case B breaks the single-shop unity on purpose.** It must use the seeded Live merchant Zainab Al-Ghariani Foodstuffs and three seats; Day 5 deliberately moves to "the market row's shared back office" and treats the sealed envelope as the neighbouring stall's copy.
2. **Back-office rooms with no money event.** A01, A07 (beyond the slip's fee), A10, A11, A13, A14 and A18 are rooms, not days; they rely on read-only seeded state and folds. A07/A11/A13 are the weakest fits for the "one shop's day" image.
3. **Long-running and scheduled behaviour** (stale `UNKNOWN` escalation after 24 h, scheduled delta backups, statement cron) cannot be waited through; the script shows existing state and explains the worker, never waits or fakes a result.
4. **Not all capabilities are hands-on in the two cases.** Most rooms teach and verify read-only; mutation-heavy paths (cash-out, dispute evidence, report authoring, incidents, Evolution edits, POS cancel) stay read-only or tested by Phase 4 build gates, not by invented UAT controls. Every such limit is stated honestly rather than faked.
