# L2 — The Break Bench — the whole system

All 18 areas (A01–A18) on the same bench. Every room has the same shape as Home and the two cases: one **Promise bar**, the **Harm that must not happen**, a **Your guess** slip (a prediction, never code), one **Attack** the tester performs first, the three **defender witnesses** (Record / Alert / Log), **Passed when**, and a frank **Where the idea strains**. Terms already explained in `script.md` keep their one name; new terms carry their short meaning in parentheses at first use here.

How to open a room: the room ids below are also the `#room-aNN` targets linked from Home's rooms list. Room pages are short single-purpose pages; they stand alone when opened by direct link, and each says which promise from Home it belongs to.

---

## A01 — Platform runtime, boot and deployment

- **Promise bar:** only the right stack starts — right schema, right execution plane, right certificates — and every service tells you which release is running. The **deploy engine (`pgctl`)** (tool that builds, provisions and verifies the deployment) proves the host before traffic arrives.
- **Harm that must not happen:** a Sandbox process touches Live data, a half-built stack takes money, or a host boots against the wrong database.
- **Your guess first:** if a Sandbox service were pointed at the Live database by mistake, what would a simple design do on boot — start anyway, or refuse? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local` (COMPLIANCE). Menu **Sandbox & Fake Rails → Sandbox Overview** (direct link `/sandbox/overview`); compare with **Dashboard** (`/dashboard`).
  - **Do:** open the Sandbox overview and look for the plane and the counts; compare them with the Live Dashboard's seeded totals. (Read-only API check: `GET /api/v1/admin/sandbox/overview` must answer 200 with `plane: SANDBOX`.)
  - **Enter:** nothing.
  - **See:** the Sandbox overview is its own small world (its own merchant/workspace counts) and reports plane `SANDBOX`; the Live Dashboard shows the large seeded Live history (dozens of merchants, thousands of attempts). Neither shows the other's rows.
  - **Meaning:** the two planes are separate databases and separate core processes, fenced at boot: a Sandbox process refuses a Live database and vice versa. If the fence were missing, a test reset would hit real product data.
  - **If not:** the Sandbox menu or page is missing = `sandboxEnabled` is off in the portal runtime config or the Sandbox core (`pg-core-sandbox`) is not running; the read-only overview answers non-200; if you are signed in without Sandbox authority you may see a 403 refusal — report the screen and do not retry with another person's account.
- **What defenders show:**
  - **Record:** separate databases `payment_gateway_monolith` (Live) and `payment_gateway_sandbox` (Sandbox); the `system_execution_plane` row says `LIVE` or `SANDBOX`; service release `v0.1.0-e16019f1` at capture.
  - **Alert:** a boot refusal is the alarm — the service exits instead of serving. **Not triggerable from a browser:** the UAT does not restart services; this alert is read from source and service logs, and marked NOT VERIFIED live.
  - **Log:** `/health` (readiness) per core and edge reports the release; the core health payload shows plane settings, provider policy and workers; Admin → **System → Jobs & Outbox** (`/system/jobs-outbox`) shows the running worker/queue summary.
- **Passed when:** Sandbox overview is `plane: SANDBOX` with its own counts, Live Dashboard shows Live counts, and both core readiness endpoints answer — while you record that boot-fence alarm itself could not be fired in the browser.
- **Where the idea strains:** boot refuses and deploy safety are server-side acts. A browser tester cannot safely *make* a wrong stack boot, so the bench turns into read-only evidence and source proof; the "attack" is honest observation, not a forceful break. Also learned here: deployment state backup, firewall and verification are operator-side `pgctl` stages, visible only as proofs, not as tester buttons.
- **Taught/checked:** C-01, C-02, C-46 (with A11), C-62.

## A02 — Payment catalog and provider configuration

- **Promise bar:** only a provider allowed in this environment, plane and source can be configured or offered; the **provider policy** (rules deciding which provider type may run where) has four separate axes — deployment environment, execution plane, provider source, provider environment.
- **Harm that must not happen:** a fake bank is treated as a real one, or a misconfigured rail sends buyers' money down the wrong pipe.
- **Your guess first:** when someone tries to add a pretend bank to the Live catalogue, what would a simple design check — nothing, the UI (screens) colour, or four separate facts? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal, signed in as `dev-admin@payment-gateway.local`. Menu **Gateways** (`/gateways`); read-only API `GET /api/v1/admin/provider-policy` (admin session).
  - **Do:** search `edfali` in the gateway list and open its row; then read the provider policy (the source/environment/classification fields on the row and the policy JSON (structured data text)).
  - **Enter:** `edfali` in the list search/filter.
  - **See:** one of the 20 emulated provider families is `edfali`, classified `EMULATED_FAKE_RAILS` / `EMULATOR`, with runtime environment(s) and a status (`VERIFIED`); the policy reports deployment environment `development`, plane `LIVE`, `testingServer: true`, `testingServerAttested: true`, `allowOfficialSandboxOnLive: false`. All 20 Live gateways here are emulated only because this is an attested test server; in production, emulated and official-sandbox providers are refused.
  - **Meaning:** the policy does not trust the UI or the record name; it checks four axes and refuses a provider that does not match. (In Phase 0 an API attempt to create a forbidden emulated provider on Live was refused `400 PROVIDER_POLICY_VIOLATION`; the exact gateway-create form labels were not walked — see strain.)
  - **If not:** if an official sandbox provider were allowed here, or an emulated gateway appeared in production mode, the policy is broken — record the gateway row and policy JSON and stop. If `edfali` is missing, the test server was not seeded with the 20 emulated families; check A12.
- **What defenders show:**
  - **Record:** `gateways`, `gateway_versions`, `gateway_environments`, `gateway_auth`, `credential_sets`, `rails`, `rail_routes` rows; each gateway carries provider source/classification; 20 gateways + 20 routes + 20 verified credential sets live.
  - **Alert:** a policy refusal response (error code `PROVIDER_POLICY_VIOLATION`) and its log; no operator case is expected for a single refused create.
  - **Log:** provider policy returned by admin API; audit entry for refused change if attempted; route health summaries for the routes.
- **Passed when:** `edfali` is present as emulated with a visible environment/classification, and the policy shows attested test server with official sandbox off; record that the in-UI forbidden-create attempt is NOT VERIFIED.
- **Where the idea strains:** the real attack needs a refused create (a write) and the wizard labels were not walked in Phase 0. Until Phase 3/4 walks the exact form, the tester can only inspect policy/record and read the recorded refusal; the bench's "pull the lever" is partly replaced by "read the guard's refusal".
- **Taught/checked:** C-03, C-43 (with A12), C-23 (catalog side).

## A03 — Merchant onboarding and KYB

- **Promise bar:** no merchant becomes active and no document becomes evidence until identity is checked: a **join request** (merchant's application to join the platform) goes through its states, **beneficial owners** (real people who own or control the merchant) are listed, **KYB documents** (evidence uploaded to prove business identity) are scanned, and approval needs two different people.
- **Harm that must not happen:** a criminal shop gets approved, or a malicious file is stored and served as clean evidence.
- **Your guess first:** if a shop uploads a file infected with a test virus, or an unverified shop tries to take payments, where would a simple design fail — at upload, at review, or never? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal as `dev-admin@payment-gateway.local`. Menu **Merchants** (`/merchants`) and **KYB** (`/kyb`); a merchant detail's KYB section. (Direct merchant ids change; use the list.)
  - **Do:** read the merchant summary (66 merchants at capture: ACTIVE 43, PENDING 5, SUSPENDED 6, REJECTED 5, CLOSED 7; KYB VERIFIED 54 / PENDING 7 / REJECTED 5); open an ACTIVE merchant's KYB section and look for an ACTIVE merchant whose KYB status is not VERIFIED; then open `/kyb` and look for a document whose scan/quarantine status is not CLEAN/ACCEPTED.
  - **Enter:** nothing (use list filters/search).
  - **See:** every ACTIVE merchant found carries KYB VERIFIED and approved onboarding; documents show their status (`UPLOADED / ACCEPTED / REJECTED / EXPIRED`) and AV/scan marking; infected documents are quarantined/rejected and never listed as clean evidence. At least one live merchant is REJECTED/PENDING rather than ACTIVE.
  - **Meaning:** onboarding and file scanning are gates before money intake: a shop without verified KYB is not ACTIVE and a rejected file is not clean.
  - **If not:** an ACTIVE merchant without VERIFIED KYB, or an infected file offered as clean, is a P1 (high-priority) onboarding defect — record the merchant/document id and stop. If `/kyb` has no rows you can read, check your admin session authority or filters.
- **What defenders show:**
  - **Record:** `merchants.status`/`kyb_status`, `join_requests` state, `kyb_documents` status + AV columns (`PENDING/CLEAN/INFECTED`), `beneficial_owners` roles (`OWNER/DIRECTOR/SIGNATORY/CONTROLLER`), `storage_objects` namespace `KYB_DOCUMENTS` (448 documents live, all referenced objects ACTIVE).
  - **Alert:** an infected document raises a quarantine/rejection and a P1 operator case; overdue join requests/SLA become cases/notifications; review/approval is a maker-checker approval.
  - **Log:** audit entries for upload, review, replacement/revalidation; checklist confirmation recorded on approval; document scan result.
- **Passed when:** no ACTIVE merchant lacks VERIFIED KYB, no infected document is shown as clean, and a rejected/pending merchant is visible; record that uploading a fresh infected file was NOT exercised live.
- **Where the idea strains:** actually uploading a test-infected file or driving a new join request by hand were not walked in Phase 0. The attack shown is a read-only sweep; the real upload attack is NOT VERIFIED until a Phase 4 preparation produces a safe EICAR (harmless standard test-virus string) test document through the merchant onboarding screens. The Coach/seed data supplies many states, so the room is more "prove the gate held" than "break it".
- **Taught/checked:** C-08, C-09, C-10 (onboarding side), C-05/C-06 (with A16/A08).

## A04 — Checkout, payment links, POS and the payer flow

- **Promise bar:** a **payment link** (reusable request for a fixed amount of money) pays its amount once, shows only healthy visible rails, and never exposes internal secrets to the payer.
- **Harm that must not happen:** a used link can be paid again, a hidden/unhealthy rail takes money, or the public page leaks data.
- **Your guess first:** after a link is paid and completed, what happens if someone opens the same pay page again in a simple design — a second payment form, or a refusal? One sentence.
- **Attack (first action):**
  - **Where:** Checkout portal `http://127.0.0.1:8083/pay/‹the 125.0000 LYD link used in Home's calm payment, now completed›`.
  - **Do:** open the same completed link again and try to start another payment.
  - **Enter:** nothing.
  - **See:** the pay page refuses to offer a fresh payment; it does not show a working rail form for the used link. (The API contract's refusal for a link that is not payable is `PAYMENT_LINK_NOT_AVAILABLE`; if the page words differ, quote the exact page words in your record.)
  - **Meaning:** the link has one slot; once a payment succeeds the link cannot be charged twice. (For a fresh pay page, you see the **visible rails** only — the rails whose route is allowed, healthy, in scope and within limits; secrets and internal fields never reach the payer.)
  - **If not:** if a completed link still offers a payable form, that is a P0 (highest-severity) money bug — record the link key and stop. If the page is blank, use the Checkout portal `:8083` address, not a dead port.
- **What defenders show:**
  - **Record:** `payment_links.state` (`PENDING/COMPLETED/EXPIRED/CANCELLED`) and the slot counter; `attempt_groups_single_success` (`success_count <= 1`) and the link's attempt list; the pay summary's visible-rail list.
  - **Alert:** none for a normal refusal; a limit/expiry/route-health problem can open cases/notifications. A used link does not alert.
  - **Log:** the refusal code (`PAYMENT_LINK_NOT_AVAILABLE`) and the request's step trail; link lifecycle audit.
- **Passed when:** opening the completed link produces no payable form/refusal, and a fresh link shows the allowed rails only; record what the exact page text was if it is not the contract code.
- **Where the idea strains:** POS terminals/screens and the OTP retry/lockout flows belong to this area but were not walked live in Phase 0; the Admin POS list route exists (`pos-terminals`), the POS screen stream/cancel routes exist, but exact labels and the lockout screen words are NOT VERIFIED. The bench's single-link attack here covers only the link-once promise.
- **Taught/checked:** C-11, C-12, C-14, C-19 (with Case A), C-20 (POS), C-55 (inspector with A12).

## A05 — Payment states, failure paths and recovery

- **Promise bar:** every attempt moves only along allowed state edges; an ambiguous money step is `UNKNOWN` and is never auto-failed or guessed; stuck `UNKNOWN` becomes visible work; late success and suspense settlement are booked safely.
- **Harm that must not happen:** an unknown payment silently fails or vanishes; an illegal transition moves money; a late bank success is lost.
- **Your guess first:** an attempt is stuck `UNKNOWN` for a day with no buyer action. Who notices — nobody, the buyer, or a worker with a case? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local`. Menu **Operator Cases** (`/operator-cases`).
  - **Do:** open the Operator Cases list; find a case of type `ATTEMPT_UNKNOWN` (use the list's search/filter); open it and read its timeline and current state. Read one `UNKNOWN` attempt from the **Sandbox Live Mirror → Sandbox Transactions** list if you want to see a live row.
  - **Enter:** filter/search for `ATTEMPT_UNKNOWN` (or scan the case list).
  - **See:** a typed operator case exists for an unresolved `UNKNOWN` payment, with its subject link, priority and events; the underlying attempt still reads `UNKNOWN` (never quietly `FAILED`). **Live example from the walked Case A:** the timeout attempt stayed `UNKNOWN` until the verified bank inquiry moved it `VERIFYING → SUCCEEDED`; the duplicate confirm was replayed, never re-charged.
  - **Meaning:** the state machine has 14 statuses with explicit allowed moves; `UNKNOWN` is non-terminal and has no automatic failure path. When it ages past the polling window (24 h default), the Poll worker opens a P1 operator case instead of guessing. Expiry sweeper asks the gateway when supported and refuses to touch AML-held/terminal attempts.
  - **If not:** no `ATTEMPT_UNKNOWN` case appears = check your filter is cleared; the seeded history has many case types, but if none exists, record that the live policy window might have no current stale case and read the source proof. A case whose attempt was auto-failed is a P1 defect — record ids and stop.
- **What defenders show:**
  - **Record:** attempt row (`status`, `substatus`, `canonical_error`, `provider_reference`, `point_of_no_return`), the typed case (`operator_cases` with `subject_key` dedupe) and its append-only events/links; legal transitions and terminal states.
  - **Alert:** `ATTEMPT_UNKNOWN` P1 case (24 h window); `SUSPENSE_SETTLEMENT` (money arrived after the slot was already used) and late-success cases; expiry/sla notifications. 1–2 of these only fire after time windows, so use seeded cases.
  - **Log:** attempt step log (`SUBMIT | UNKNOWN | 504 …`), gateway wire log, case timeline events, audit trail.
- **Passed when:** an `ATTEMPT_UNKNOWN` case exists with its `UNKNOWN` attempt un-failed, its timeline readable, and Case A's live sequence remains your evidence for timeout→inquiry→success→replay; record that a 24-hour live wait was not performed.
- **Where the idea strains:** the strongest attacks (timeout → UNKNOWN, replay, late success) take minutes or days; the case pages rely on seeded cases for the 24-hour escalation and on Case A for the live timeout. Suspense settlement and expiry-sweeper paths were source-verified, not triggered in the walk; say so.
- **Taught/checked:** C-15, C-16, C-17, C-18, C-59 (guard refusals with A04), C-60 (with A07/A11), C-57 (Case A).

## A06 — Ledger and money engine

- **Promise bar:** every **journal entry** (one balanced money event in the books) balances — total debits = total credits — every **journal line** (one debit or credit inside a journal entry) is append-only, amounts use exact decimals (`NUMERIC(18,4)`), and the **invariant check** (server test that the books still balance) passes shard by shard.
- **Harm that must not happen:** money appears or disappears in the records, history is edited, or a broken shard goes unnoticed.
- **Your guess first:** if one journal line were changed by 0.0001 LYD, how would a simple ledger notice — at insert, on a nightly check, or never? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal as `dev-admin@payment-gateway.local`. Menu **Sandbox Journal Entries** (`/sandbox/mirror/finance/journal-entries`); then Admin → **Finance** (`/finance`) for the invariant check (API: `GET /api/v1/admin/finance/invariant-check`).
  - **Do:** open the journal entry for your calm/Case A Sandbox payment; inspect its lines, amounts and direction; count entries/lines for the attempt; then call the invariant check read-only. Try to find an edit or delete control on a journal line.
  - **Enter:** your attempt reference or entry in the list search.
  - **See:** one journal entry with **5 journal lines**, debits = credits = **126.5000** (125.0000 captured + 1.5000 fee); no edit/delete control exists on the lines; the invariant check reports the books balanced (live database check at capture: 13,546 entries, 57,796 lines, 0 unbalanced entries, 2,847 shards/checkpoints, 0 repairs).
  - **Meaning:** each payment posts balanced lines inside the same transaction as finalization; append-only database triggers reject edits and deletes; each **shard** (parallel slice of one ledger account) keeps a sequence and balance with a **checkpoint** (proof of a shard's balance at one sequence). One-sided or edited books would be a P0 defect.
  - **If not:** two lines or unbalanced totals = P0 money bug, record ids and stop; if the invariant API refuses/403s, check your admin session authority and record the exact status; a repair count above 0 needs an explanation from the Finance room, not a shrug.
- **What defenders show:**
  - **Record:** `journal_entries`, `journal_lines` (partitioned monthly), `gl_accounts` (11 types: treasury, gateway clearing, merchant wallet, platform income, provider fee expense, gateway fee expense/accrual, commission receivable, AML hold, chargeback reserve, suspense), `gl_account_shards`, `gl_shard_checkpoints`, append-only `gl_shard_repairs`.
  - **Alert:** `LedgerInvariant` / checkpoint workers raise operator cases for unbalanced books, shard parity drift, or sequence gaps; auto-repair only for persistent parity ≤ 100.0000 with intact sequence, else manual approval.
  - **Log:** audit/repair rows (`GL_SHARD_REPAIRED`), invariant check result; the posting transaction writes its own entry + lines + shard changes together.
- **Passed when:** the Sandbox payment entry is 1/5 and balanced (126.5000), no edit/delete control exists, and the invariant check is clean; record what you actually saw (the invariant result and counts).
- **Where the idea strains:** the painful ledger attacks (shard corruption, sequence gaps, manual repair, hot-shard scaling) are engine/database events a browser tester cannot safely cause. The room shows read-only invariants and the append-only absence of controls; the "attack" is mostly "look for a way to make it unbalanced and fail to find one". Mark shard scaler/auto-repair live behaviour NOT VERIFIED from the UI (seeded 0 repairs).
- **Taught/checked:** C-21, C-22, C-23 (commission/fee), plus the money side of C-18.

## A07 — Payouts, refunds, disputes and reconciliation

- **Promise bar:** money leaves the platform only through approved, capped, currency-correct entries (cash-outs, refunds, adjustments, chargebacks), and **reconciliation** (comparing our records with a bank statement) flags every difference instead of hiding it.
- **Harm that must not happen:** an over-refund or double payout drains the wallet; a chargeback never books; a statement mismatch is swallowed.
- **Your guess first:** a bank statement line says 120.0000 but our attempt says 125.0000. What would a simple matcher do — match it by reference silently, or flag it? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal as `dev-admin@payment-gateway.local`. Menu **Reconciliation** (`/reconciliation`); open a statement run; then open **Cashouts** (`/cashouts`) or **Adjustments** (`/adjustments`) lists.
  - **Do:** open a reconciliation run that contains a non-matched item; read the item result and reason (`AMOUNT_MISMATCH`, `MISSING_AT_GATEWAY`, `MISSING_LOCALLY`, `DUPLICATE`; matched rows read `MATCHED`). Look at the counts (at capture: 160 runs; 3,677 MATCHED, 37 AMOUNT_MISMATCH, 33 MISSING_AT_GATEWAY, 18 DUPLICATE, 12 MISSING_LOCALLY). Then inspect one PENDING cash-out/adjustment to see its approval state.
  - **Enter:** open the run from the list (no special filter needed).
  - **See:** mismatches are visible rows with their result codes and amounts; matched and unmatched are never blurred. PENDING money-out requests show they still need approval/review (maker ≠ checker); executed ones show their ledger legs.
  - **Meaning:** differences are first-class results, not errors; payouts/refunds/adjustments/chargebacks pass through governance approvals, currency context and caps (chargeback capped at unrefunded principal, over-refund guarded); statement uploads accept CSV, MT940 and CAMT.053 only.
  - **If not:** every row is `MATCHED` while sums differ = matcher defect; a cash-out executes with no approval = P0 defect; XLSX cannot be parsed by design (product limit: statement parser answers `XLSX_PARSER_UNAVAILABLE`; use CSV/MT940/CAMT.053).
- **What defenders show:**
  - **Record:** `reconciliation_runs`/`reconciliation_items`, `statement_sources`, `cashout_requests` states (`PENDING/REJECTED/PROCESSING/COMPLETE/SUBTRACTED`), `adjustments` (`DRAFT/PENDING_REVIEW/APPROVED/EXECUTING/EXECUTED/REJECTED`, types CHARGEBACK/REFUND/MANUAL_CREDIT/MANUAL_DEBIT/CORRECTION/CASHOUT_SUBTRACTION), `disputes` (`OPENED/EVIDENCE_REQUESTED/EVIDENCE_SUBMITTED/WON/LOST/EXPIRED/WITHDRAWN`) with evidence and attachments.
  - **Alert:** missing-statement cases from the schedule worker (`STATEMENT_MISSING`), approval requests for payouts/adjustments, dispute deadline cases; Sandbox dispute simulator note: WON/LOST are notes-only and LOST books a capped chargeback adjustment.
  - **Log:** audit entries, reconciliation job results, statement-run hash per source file, approval history.
- **Passed when:** you can show at least one non-matched reconciliation item with its code, and a PENDING money-out request awaiting approval; record that creating a new refund/dispute was not walked live.
- **Where the idea strains:** creating a refund/dispute/cash-out by hand needs multi-step forms not walked in Phase 0; the Sandbox dispute simulator is deliberately simplified (notes only, no evidence upload) and partial refund is unsupported on some Sandbox paths (`PARTIAL_REFUND_NOT_SUPPORTED`); XLSX is honestly unavailable. The room mostly inspects seeded results rather than letting the tester invent a new payout attack.
- **Taught/checked:** C-24, C-25, C-26, C-27, C-60 (mismatch/suspense overlap), C-63 (XLSX limit).

## A08 — Governance, approvals and audit

- **Promise bar:** every guarded change needs a **maker** (proposer) and a different **checker** (approver) — maker ≠ checker — with one open approval per subject; the **audit log** (permanent record of who did what) is append-only, shipped to a dedicated audit database, and anchored daily.
- **Harm that must not happen:** one person approves their own power/money change; audit history is edited or erased; two competing open requests confuse a checker.
- **Your guess first:** one admin creates an approval request and then clicks approve on it. What would a simple implementation check? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal as `dev-admin@payment-gateway.local`. Menu **Approvals** (`/approvals`); then the audit log screen (`/audit-logs`).
  - **Do:** open the approvals list; open one pending request (at capture: 999 total, 171 pending — 125 ADJUSTMENT, 41 OPERATOR_CASE, 2 GATEWAY_VERSION, 2 MERCHANT, 1 AML_CASE); read the requester/maker and the subject. If your own account is the maker, try to approve it; otherwise note who may check it. Then open Audit Logs and try to find any edit or delete control on an entry.
  - **Enter:** nothing (use list filters).
  - **See:** the request shows its maker, subject, state and expiry; the server enforces maker ≠ checker and one open request per subject; audit rows show actor, action, timestamps and changes, with no edit/delete control.
  - **Meaning:** approvals are permission slips a second person must check; the audit log records every guarded change and cannot be rewritten by the app. Daily signed **audit anchors** (daily signed proof of the audit chain) freeze the chain's head.
  - **If not:** an Approve control on your own request succeeds = P0 governance defect; duplicate open requests for one subject = defect (single-open index); any edit/delete on audit rows = defect; record and stop.
- **What defenders show:**
  - **Record:** `approval_requests` (33 subject types; states DRAFT/PENDING_REVIEW/APPROVED/EXECUTED/REJECTED/EXPIRED; partial unique index one open subject), `audit_log` append-only trigger, `audit_outbox`, `audit_chain_anchors` append-only.
  - **Alert:** expiry/emergency ratification cases, approval notifications; expired requests; checklist confirmations on critical actions.
  - **Log:** audit entries, audit shipping to the audit database, hash-chain anchors, execution audit.
- **Passed when:** the approval row shows maker≠checker rules and no audit edit/delete exists; record that creating your own approval request was not walked live.
- **Where the idea strains:** to feel maker-checker fail you need to make a request as maker and try to approve it yourself; that flow uses form labels not walked in Phase 0. The room reads seeded 999 requests and the absence of edit controls; the self-approval attempt is only available if a pending request belongs to your signed-in account (the truth pack's dev-admin requests may already be executed/expired). The strongest proof is source + audit screen, not a new approval.
- **Taught/checked:** C-06 (staff invite/activation side), C-28, C-29, C-30.

## A09 — AML, compliance and confidentiality

- **Promise bar:** suspicious money stops: rules hold/flag payments; **confidential AML data** (sensitive AML case data limited to compliance roles) is readable only by COMPLIANCE/MLRO with the right authority; **AML cases** (confidential compliance investigation for one subject) are hidden from other staff and from the person concerned, with no tipping off; holds release or void only through governance.
- **Harm that must not happen:** a suspicious payment slips through; an operator or the merchant reads a confidential case; the suspect is tipped off; a hold is released without a verifier.
- **Your guess first:** an investigation holds a payment. The merchant sees its payment status; what would a simple design include in the merchant's own payment row — the case reference, the rule, or nothing? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal as `dev-admin@payment-gateway.local`. Menu **AML & Compliance → AML Cases** (`/aml/cases`); also open the AML rules screen (`/aml/rules`) read-only. The full three-seat leak test lives on Case B's bench; this room's first action is reading the restricted queue and a rule.
  - **Do:** open AML Cases; read the **AML-CONFIDENTIAL** banner and warning; open a confidential row (the seeded `AML-00021565`); then open AML Rules and read one rule (e.g. the single-large-amount rule that triggered it).
  - **Enter:** nothing (scan the queue; do not search by case reference — that search returned 0 in Phase 0).
  - **See:** header **AML Cases**, badge **AML-CONFIDENTIAL**, warning `AML-CONFIDENTIAL · This queue is restricted to Compliance, MLRO and authorised AML reviewers. Never disclose case details to the merchant or payer.`; row `AML-00021565`, subject `زينب الغرياني للمواد الغذائية - مصراتة`, HIGH, IN_REVIEW, rule `AML-SINGLE-LARGE-SYNTHV1`, 19,530.00 LYD; rules screen lists screening/AML rules such as single-large-amount thresholds with actions (`HOLD/FLAG/BLOCK/CASE_ONLY`).
  - **Meaning:** a rule holds or flags the payment before money moves; the confidential queue is only for authorised reviewers; merchants see only `AML_HOLD` on their own payment. (Known blocker: opening the case detail returns 500 today — `ref_type` text decode in `admin_aml.rs:1204,1214`; Phase 4 fixes it.)
  - **If not:** if the drawer 500s, the list still proves the authorised view — record the known defect and do not pretend the drawer opened; if you are redirected to Dashboard, you are not on a compliance account; if an unauthorised account opens `/aml/cases`, that is a P1 confidentiality defect — stop and record.
- **What defenders show:**
  - **Record:** `aml_rules` (7 rule types: SINGLE_AMOUNT, CUMULATIVE_WINDOW, STRUCTURING, RISK_TIER, COUNTERPARTY_COUNTRY, RAIL, MERCHANT_DIRECT_AMOUNT; actions HOLD/FLAG/BLOCK/CASE_ONLY), `aml_screenings` (statuses NOT_SCREENED/CLEAR/POTENTIAL_MATCH/CONFIRMED_MATCH), `aml_cases` (state, severity, confidential, trigger_reason, reviewer notes, evidence via `aml_case_evidence` + vault), attempt substatus `AML_HOLD`.
  - **Alert:** the confidential AML queue itself; daily monitoring sweep; screening matches; hold cases; release/void needs an approval; specified authorities `aml:read/aml:write/aml:review/aml:release` and `aml.read_confidential`.
  - **Log:** no AML payloads logged; edge/core refusal codes (`403 EDGE_AUTHORITY_DENIED` / `403 CASE_CONFIDENTIAL`); audit trail of case actions.
- **Passed when:** the restricted AML queue and rule are readable by the authorised reviewer, the detail-defect is recorded honestly, and the wrong-role/merchant refusals verified on Case B hold; record that release/void and evidence upload were not walked live.
- **Where the idea strains:** hold release/void and evidence upload workflows need multi-step approvals and were source-verified only; the detail-500 blocks the richest view. The confidentiality attack is fully demonstrated in Case B, so this room is mostly the authorised inspection and rule reading; say so rather than repeating Case B's steps.
- **Taught/checked:** C-31, C-32, C-33, C-34 (incidents with A09), plus C-58 (Case B).

## A10 — Regulatory reporting and the report engine

- **Promise bar:** reports read only — read-only SQL, never mutate the books; they stay inside the caller's shop scope, hide sensitive personal data, refuse unconfirmed official schemas, and refuse to pretend a server PDF exists.
- **Harm that must not happen:** a report changes data, leaks another merchant's or a person's data, files an official return on a provisional schema, or shows a fake PDF.
- **Your guess first:** a user asks a report to include every merchant's payments and to update one row "for testing". What would a simple report builder do with the update clause — run it, strip it, or reject it? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal as `dev-admin@payment-gateway.local`. Menu **Reports → Catalog** (`/reports/catalog`); then the Report Studio (`/reports/studio`); then the AML reports screen (`/aml/reports`).
  - **Do:** open a published report in Catalog and view its preview/run controls; open Studio and read the report transcript/spec limits; open a DRAFT regulatory report (6 live: 4 DRAFT, 2 SUBMITTED; 4 PERIODIC_RETURN, 2 SUSPICIOUS_ACTIVITY) and look for the filing state/schema status (`PROVISIONAL`).
  - **Enter:** nothing (browse the catalogue and drafts).
  - **See:** reports are catalogued and runnable read-only; the preview is a browser print/preview path; server-side PDF is **not implemented** (`SERVER_PDF` returns not-configured; the working mode is browser Paged.js print); regulatory drafts show their schema is provisional and filing is refused (`409 REPORT_SCHEMA_NOT_CONFIRMED` / `REPORTING_RULE_PROVISIONAL`) until a person confirms the schema; XML/XLSX/DOCX outputs are drafted/validated only after confirmation.
  - **Meaning:** the report engine compiles a **report spec** (a structured text file defining a report) into read-only SQL, verifies it in layers, enforces merchant scope and PII (personal data) redaction, and gates official filings behind confirmed schemas and approvals. Official schemas for this deployment are still `PROVISIONAL`.
  - **If not:** if a report spec can write/delete, or a merchant report returns another shop's rows, or a provisional report files successfully, that is a P1 reporting defect — record the spec/request and stop; if the Catalog is empty, check the Reports tabs.
- **What defenders show:**
  - **Record:** `report_definition_specs`, `report_chrome_specs`, `report_execution_audit`, `merchant_report_*` specs/rate/suspension tables; `regulatory_reports` (DRAFT/PROVISIONAL states), `regulatory_report_outputs` (NOT_GENERATED/PROVISIONAL_SCHEMA/VALIDATED/INVALID), `regulatory_report_schemas` (7 provisional baselines: STR/LTR XML, PSP-M/AML-Q/AML-A XLSX, INC DOCX), `external_filing_adapters`, `external_submissions`.
  - **Alert:** `REPORT_OVERDUE` cases from the deadline worker; report schedule reminders; pending `RegulatoryReport`/schema-binding/filing-adapter approvals; report AWAITING approval.
  - **Log:** report execution audit rows; verification layers PASSED/FAILED/SKIPPED; audit of client export; worker `RegulatoryReportWorker` drafts only, never files.
- **Passed when:** the preview/print path works without pretending a server PDF exists, and a provisional regulatory draft visibly cannot file; record that the Studio spec-verify and filing UI journeys were not walked in Phase 0.
- **Where the idea strains:** the report authoring Studio is rich; exact button labels and the spec-verify flow were not walked live in Phase 0, and the product limit (`SERVER_PDF` not configured, XLSX statement parser unavailable, provisional schemas cannot file) means some "attacks" are refusals by design. The room relies on catalogue/draft reading plus source proof; the spec-mutation attack is described from source/tests, not performed through the Studio UI.
- **Taught/checked:** C-35, C-36, C-37, C-63 (SERVER_PDF/XLSX/provisional limits).

## A11 — Operators, cases and monitoring

- **Promise bar:** every odd condition in the system becomes a typed, keyed **operator case** (staff work ticket for an operational problem) with a reason, timeline and SLA deadline; nothing silently disappears.
- **Harm that must not happen:** a stuck payment, failed backup, stale worker or missing statement goes unnoticed until money or trust is lost.
- **Your guess first:** the same monitor check fails twice in a row. Would a simple design open two identical tickets, one, or none? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal as `dev-admin@payment-gateway.local`. Menu **Operator Cases** (`/operator-cases`).
  - **Do:** read the case summary (at capture about 1,176 cases: 417 open, 157 in progress, 41 pending checker, 561 resolved; priorities P1 (most urgent) 747 / P2 386 / P3 43); open a typed case such as `ATTEMPT_UNKNOWN`, `BACKUP_FAILED`, `STATEMENT_MISSING`, `CHECKPOINT_STALE` or `ROUTE_HEALTH`; read its type, priority, events and resolution code. Look for two open cases with the same type and subject.
  - **Enter:** nothing (filter by case type if the list offers it; otherwise scan).
  - **See:** each case is a human-friendly reference (`CASE-YYYY-#####` style) with a **case type** (catalog name of the operator problem), priority, SLA, timeline events and links to its subject; the same condition is one keyed open case, not a pile of duplicates; resolved cases carry a resolution code.
  - **Meaning:** monitors and workers use a keyed upsert so repeated failures map to one open case; the timeline is append-only; when the source clears, the case can auto-resolve with `SOURCE_CLEARED`. 29 workers run behind this room, including the 60-second platform monitor and 5-minute deadline worker.
  - **If not:** duplicate open cases for one type+subject = dedupe defect; a case without a type or events = taxonomy defect; record the case ids and stop. If the list is slow/empty, clear filters and reload once.
- **What defenders show:**
  - **Record:** `operator_cases` (64 typed case codes; priorities P1/P2/P3; states OPEN/IN_PROGRESS/PENDING_CHECKER/RESOLVED; resolution codes), append-only `operator_case_events`/`operator_case_links`, `deadline_stages` exactly-once markers.
  - **Alert:** the case itself + notifications; SLAs per priority (default 4/24/72 h); emergency ratification/lapse; monitor checks for backup, workers, checkpoint age, outbox age, KYB backlog, certs, Redis, stale unknown, refund, object storage, communication; `ATTEMPT_UNKNOWN` P1 escalation.
  - **Log:** timeline events (including `SOURCE_CLEARED`), audit, monitor run records.
- **Passed when:** a typed case with timeline and resolution code is visible and one condition shows one open keyed case; record that waiting for a fresh monitor check was not performed.
- **Where the idea strains:** the system self-reports; a browser tester cannot easily create a new platform failure without breaking the test server. Seeded cases (1,176+) provide every type, and the attack is a dedupe/quality sweep rather than a fresh incident. Monitor timers (60 s, 24 h) are not waited.
- **Taught/checked:** C-38, C-39, C-40, C-46 (observability), C-60/C-61 (cases for failures).

## A12 — Fake Rails emulator and Sandbox execution plane

- **Promise bar:** testing is real enough to break promises and separated enough to be safe: the Sandbox plane has its own core, database and fence, and Fake Rails offers 20 provider families, five chaos presets and ten failure modes — none touching real money.
- **Harm that must not happen:** a Sandbox test or reset touches Live data, a fake bank is mistaken for a real provider, or real money moves through an emulator.
- **Your guess first:** the pretend bank can be told to "hang", "decline", "return 500" or "return garbage". Would a simple test double have one switch or ten named faults? One sentence.
- **Attack (first action):**
  - **Where:** Fake Rails portal `https://127.0.0.1:8447/` (accept the internal certificate), signed in as `tester_admin`. Menu **Providers** (`/providers`), then **Scenarios & chaos** (`/scenarios`).
  - **Do:** open the providers list and read the 20 provider families; open `edfali` and read its collection mode (**OTP_PULL**) and operations; then on **Scenarios & chaos** select **Edfali** and look at **Rail presets** (`Healthy`, `Flaky`, `Outage`, `Timeout on confirm` and the remaining preset shown there) and the failure weights/modes.
  - **Enter:** nothing.
  - **See:** 20 provider families with docs; Edfali is OTP_PULL; the Edfali scenario row shows the preset controls and the failure weights (Timeout on confirm sets **Failure 100%**, **Timeout hang above step TTL** weight 100; Healthy clears it). The Sandbox demo link starts `sbx_`; the Admin Sandbox overview reports `plane: SANDBOX`; Live data is not shown there.
  - **Meaning:** the tester can make the pretend bank fail in ten named ways to attack the gateway's promises without real money; the Sandbox link and data live in a separate database and core, fenced at boot. (Phase 0 confirmed a single Fake Rails process serves both plane namespaces; the plane separation is enforced at the data/paths level — see strain.)
  - **If not:** the page is the portal HTML at `/ready` = known web-proxy gap (the web server proxies `/health` but not `/ready`); use `/health` or `/rails/‹gateway›` for health; login fails = open `https://`, not `http://`; `sandbox:write` missing = Admin Sandbox actions refuse.
- **What defenders show:**
  - **Record:** plane rows LIVE/SANDBOX and separate databases; Fake Rails PostgreSQL store (schema 5) with `fake_transactions` (Live 14,263 / Sandbox 1 at capture), `fake_accounts` (~202), `fake_rail_scenarios` (20), `fake_merchant_clearing_pools` (20), `fake_refunds`, `fake_statements`, `fake_webhook_deliveries`; Sandbox core on its own database with 20 emulated providers/credentials.
  - **Alert:** provider-policy refusal / plane-fence boot refusal (source; not fired in browser); sandbox admin summary shows Fake Rails reachability; no alert for a normal fake-bank timeout.
  - **Log:** Fake Rails step events (6,020 at capture), gateway wire logs, Fake Rails health (`storeMode: postgres`, `schemaVersion: 5`, `executionPlane: SANDBOX` in this deployment while Live rows exist — recorded as a truth note), sandbox usage notes; never secrets.
- **Passed when:** the 20 families and Edfali's modes are visible, the scenario preset controls show the fault weights, and the Sandbox link/overview prove the `sbx_` plane; record that official-provider sandbox is off and not certified.
- **Where the idea strains:** Fake Rails is one process in this deployment; `/health` labels `executionPlane: SANDBOX` while the store holds both Live and Sandbox namespaces — so "Sandbox is a separate machine" is true at core/database level but not at the emulator process level here. External official providers and attested testing-server live certification are NOT VERIFIED. Presets apply to a shared portal scope; the bench must tell testers to restore Healthy after setting a fault.
- **Taught/checked:** C-41, C-42, C-43, C-55 (inspector), plus C-04/A02/A12 and C-63 (sandbox dispute limits).

## A13 — Object storage, backup and disaster recovery

- **Promise bar:** evidence files live sealed in an **object storage (vault)** (encrypted shared store for files and evidence) behind **per-plane keys**; **backups** are encrypted and proven by a **restore drill** (practice restore that proves the backup is usable) that checks books, audit and files together.
- **Harm that must not happen:** KYB/report/dispute evidence is lost, leaked or silently deleted; a backup cannot be restored when the database dies; a backup silently fails while looking healthy.
- **Your guess first:** a scheduled backup fails because a PostgreSQL switch is off. Would a simple design show green from the last successful full backup, or show the failed run? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal as `dev-admin@payment-gateway.local`. Menu **System → Backups** (`/system/backups`) and **System → Object Storage** (`/system/object-storage`).
  - **Do:** open the backups overview and catalog; find the latest scheduled delta backup and read its result; open the restore-drill list and read the latest drill result; then open object storage summary and read object counts/quarantine/scrub errors.
  - **Enter:** nothing.
  - **See:** the backup engine is `pg-native`, reachable and healthy, WAL streaming with 0 lag; last full backups and the latest restore drill are PASSED; **but** at capture the latest scheduled delta backup is FAILED with the message `delta backup needs summarize_wal = on on the postgres_core cluster (it is "off")`. Object storage: `REMOTE_MTLS`, 608 ACTIVE objects, 608 active locks, 0 quarantine, 0 scrub errors.
  - **Meaning:** the room's honest defect: a healthy-looking overview coexists with a failed delta — the failed run is visible, not hidden. The storage **KEK** (key-encryption-key that wraps file encryption keys) uses per-plane keyrings, objects are opaque `pgos1`/`pgos2` sealed blobs, and a restore drill checks double-entry books, audit rows and object manifest parity.
  - **If not:** a failed run shown as PASSED = P1 honesty defect; files listed ACTIVE while missing from the vault = storage integrity defect; if the backups overview says daemon not reachable, check whether `pg-backup-daemon` is running and record it.
- **What defenders show:**
  - **Record:** `backup_catalog_runs`, `backup_restore_drills`, backup policy; `storage_objects` (namespaces KYB_DOCUMENTS, RECON_STATEMENTS, REGULATORY_REPORTS, REPORT_STUDIO_ASSETS, MERCHANT_STATEMENTS, DISPUTE_EVIDENCE, AML_CASE_ATTACHMENTS, SYSTEM_BRAND_ASSETS, BACKUP_ARTIFACTS; statuses STAGING/QUARANTINE_PENDING_AV/QUARANTINE_REJECTED/ACTIVE/PURGED), `storage_object_locks` (legal hold/retention), append-only `storage_object_access_logs`.
  - **Alert:** backup monitor raises keyed operator cases for `backup-failed`, `backup-stale`, `drill-failed`, `drill-stale`, `wal-lag`, daemon/unhealthy (`BACKUP_FAILED` style cases); object storage maintenance opens cases for quarantine/scrub failures.
  - **Log:** backup run errors (the exact `summarize_wal` message), drill output, object access logs, audit; the **WAL** (write-ahead log of database changes) stream and `summarize_wal` (PostgreSQL switch needed for fast delta backups) are visible in the failure text and the backup policy.
- **Passed when:** you can show the passed full backup + passed restore drill AND the failed scheduled delta with its exact message, and the object storage summary is clean; record that a two-host restore drill and mTLS direct daemon health are NOT VERIFIED from a browser.
- **Where the idea strains:** object storage and backup daemons are mTLS-only internal services; direct health calls need client certificates the tester does not have (only Admin proxies show their state). The failed scheduled delta is an honest live defect the bench must present as an open finding (and its fix lives in provisioning, not in the tester's hands: `ALTER SYSTEM SET summarize_wal = on` / render it). A real two-host DR drill is outside a browser UAT and marked NOT VERIFIED.
- **Taught/checked:** C-44, C-45, C-51 (encryption side), C-61, C-63 (DR unverified).

## A14 — Evolution (v2): runtime configuration

- **Promise bar:** runtime controls — **config definitions** (schemas describing a runtime configuration key), **feature flags** (runtime switches with optional targeting rules), **worker controls** (runtime switches for a background worker: enabled/interval/batch/dry-run/pause), policies and events — change with visible history and approvals where required.
- **Harm that must not happen:** someone silently turns off a worker or flips a flag; an old value is lost; a config change skips approval.
- **Your guess first:** an operator turns a background worker off during an incident. What would a simple design record — nothing, the new value only, or the new value plus who/when/approval? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal as `dev-admin@payment-gateway.local`. Menu **Settings → Platform settings** (`/settings/platform`) — open the Evolution configuration/flag tabs; then **System → Jobs & Outbox** (`/system/jobs-outbox`) — open the runtime workers controls tab.
  - **Do:** open the config definitions/values view and one history; open the feature flags and worker controls; note whether the tables were empty before first read and become seeded on first read (lazy built-in seed). Do not change a value yet; look for what approval a governed change would need.
  - **Enter:** nothing.
  - **See:** built-in config definitions, default flags and worker controls appear on first read (they are seeded lazily; live tables were 0 rows before first use); each item shows current value, history/version and scope; worker rows show enabled/interval/batch/concurrency/dry-run/pause; governed changes are routed through approvals (subjects `CONFIG_DEFINITION_OVERRIDE`, `FEATURE_FLAG`, `WORKER_CONTROL`).
  - **Meaning:** Evolution makes runtime knobs visible and versioned instead of env-file roulette; edits are recorded and rollbackable, and governed keys need maker-checker. The cross-plane **sandbox sync** (`POST /internal/admin/sandbox/sync`) copies only allowlisted reference data from Live to Sandbox and audits it in `sandbox_sync_audits`.
  - **If not:** a worker/config history is missing or a change appears with no actor/version = defect; if the page fails to load, record the exact 4xx/5xx; do not assume the Edit journey works — it was not walked live in Phase 0 (see strain).
- **What defenders show:**
  - **Record:** `config_definitions`, config values/history; `feature_flags` (rules JSON, version); `worker_controls` (enabled, interval, batch, concurrency, dry_run, paused_until, version); `policies` (calendar, retry); `sandbox_sync_audits`; worker read-only summary.
  - **Alert:** approval request for governed change; `PlatformMonitor` checks worker health; expired/paused workers surface as cases.
  - **Log:** config history entries, audit of changes, approval execution, Sandbox sync ledger.
- **Passed when:** you can see the lazily seeded definitions/flags/workers and their history/approval rules; record that editing a value and its approval flow were NOT VERIFIED live.
- **Where the idea strains:** the truth pack explicitly records the Evolution UI edit journey as NOT VERIFIED and the tables empty until first read; the room's first action is inspection only. The real "make it change without approval" attack needs form labels and approval objects not walked in Phase 0; until then this bench is read-only with source proof, and the tester should report that honestly rather than pretend a change happened.
- **Taught/checked:** C-47.

## A15 — Security, identity and access

- **Promise bar:** only the right signed-in identity with the right authority acts; sessions can be revoked; tokens stay inside their allowed boundary; secrets never leak; repeated login attempts are throttled; card data is never handled.
- **Harm that must not happen:** a stolen/forged credential or API token reaches money or confidential data; a brute-force login succeeds; card numbers/CVVs land in logs.
- **Your guess first:** a merchant API token is pasted into an admin route. Would a simple design accept any valid token, or check audience/route/scope/IP? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal as `dev-admin@payment-gateway.local`: **Users** (`/users`) and **Roles** (`/roles`). Also a separate private browser window on the Merchant portal login at `http://127.0.0.1:8085/`.
  - **Do:** open Roles and read the authority catalogue (7 staff roles, 58 authorities; 7 live access roles / 82 role-authority rows); open `OPERATOR` and confirm it lacks `aml.read_confidential` and the AML authorities. Then in the merchant login try a made-up account `nobody@example.invalid` with a wrong password a few times and stop as soon as any refusal changes to a rate-limit answer (never use a real account identifier; do not hammer).
  - **Enter:** fake identifier `nobody@example.invalid` and a wrong password (never a real account's password).
  - **See:** the Roles screen shows the authority matrix and each role's authorities; `OPERATOR` has no AML confidential authorities. The login refuses the fake account; after repeated attempts the login throttle answers HTTP **429** with code `RATE_LIMITED` (observed in the Phase 0 truth pack on repeated merchant login), and the form does not sign in. (Sessions are signed Ed25519/HS256 dual-accept; refresh token families revoke on reuse; cookie sessions require a session-bound CSRF token; API tokens are accepted only on `/internal/merchant/external/*` with scopes and IP allowlist.)
  - **Meaning:** authority is enforced by the core, not the menu; the edge refuses before core for staff routes; logins/OTPs are throttled; tokens are audience- and route-scoped; secrets (Vault keys, credentials, KMS material) are sealed and redacted; card number/CVV patterns are rejected.
  - **If not:** a wrong password gets 200 or no limiter after repeated tries = P1 auth defect; `OPERATOR` shows AML confidential authority = defect; a token accepted on an admin route = defect. If your fake-email attempts are blocked earlier by another IP-level limiter, note the exact status and stop; do not brute-force real accounts.
- **What defenders show:**
  - **Record:** `users`, `access_roles`, `access_role_authorities`, `user_access_roles`, `session_revocations`, `refresh_token_families`, `access_tokens` + `access_token_ips`; Vault v2/sealed credentials metadata.
  - **Alert:** login/MFA throttles; rate limiter `429 RATE_LIMITED`; token expiry notices; lockout events; security audit entries (no secrets).
  - **Log:** auth logs/audit entries with redaction; failed login attempts; token use (last used at); JWKS/introspection endpoints for internal services; CSRF refusals.
- **Passed when:** the role matrix shows the operator's lack of AML authorities and no secret appears on screen; the fake-account login is refused (and `RATE_LIMITED` if the throttle triggers within your few tries — if the message stays generic, record the exact reply and do not hammer); record that API-token misuse and cookie-CSRF replay were not exercised through the UI.
- **Where the idea strains:** the most interesting token/CSRF/session-theft attacks need issuing a token or controlling cookies through flows not walked live in Phase 0; a wrong-role attack was walked in Case B (AML), and repeated merchant login was verified to 429. The room's new attack is a safe throwaway-identifier throttle probe; the rest is source proof. Full role-matrix live testing is NOT VERIFIED; Google/SMS auth are disabled locally.
- **Taught/checked:** C-07, C-48, C-49 (API-token side), C-51 (secrets), plus C-05/C-06 auth creation side with A03/A16.

## A16 — Communication and external integrations

- **Promise bar:** the right message reaches the right person through the right channel; outbound shop webhooks are signed (**Standard Webhooks**: signed webhook format used for shop callbacks), retried and pinned; notifications never tip off a suspect and never contain secrets.
- **Harm that must not happen:** sign-in/reset codes go astray or leak; a confidential AML investigation appears in a message to the merchant; an outbound webhook is tricked into calling an internal address; a failed send silently vanishes.
- **Your guess first:** a merchant has a confidential AML hold. What would a simple notice sender put in the merchant's email — the payment status and the case reason, or just a neutral notice? One sentence.
- **Attack (first action):**
  - **Where:** the **Maildev** (mail sink) inbox at `http://127.0.0.1:1080/`; and Admin portal as `dev-admin@payment-gateway.local`: **Settings → Platform settings** (`/settings/platform`) — the communication settings/status — and **System → Jobs & Outbox** (`/system/jobs-outbox`) for notification/outbox summaries.
  - **Do:** open Maildev and read the latest test messages (sign-in codes, invitations); search them for any confidential AML case reference, rule name, reviewer note or "under investigation" wording; open the communication status in settings (read-only API `GET /api/v1/admin/settings/communication/status`).
  - **Enter:** nothing (scan the inbox; use the browser find for `AML-` or the reference).
  - **See:** Maildev holds only ordinary test emails (sign-in codes like `Your sign-in code`, invitations); no message contains confidential AML case data or a tipping-off hint. Communication status: email enabled/configured via `ENV_BOOTSTRAP`, last delivery `SENT`; SMS enabled `false` (missing `webhookUrl`, `webhookSecret`); Google OAuth disabled (`GOOGLE_AUTH_ENABLED=false`); notifications live counters (4,470 rows: delivered 2,663, suppressed 1,760, failed 28, sent 19). Merchant webhook endpoints: 0 live.
  - **Meaning:** the outbox/template pipeline delivers neutral notices; the tipping-off guard blocks AML markers and case names to merchants/customers; email works through the local SMTP (mail-sending protocol) sink; SMS and Google sign-in are code-complete but disabled here; outbound webhooks are signed with rotation-safe secrets, pinned to public addresses, and never follow redirects (SSRF — tricking the server into calling internal addresses — protection).
  - **If not:** any Maildev message containing AML case detail or the reference is a P1 confidentiality/tipping-off defect — save the message id and stop; if an expected sign-in code never arrives, check Maildev is running and the email channel status; do not invent a code.
- **What defenders show:**
  - **Record:** `notifications` (statuses SENT/DELIVERED/SUPPRESSED/FAILED; 4,470 live), `notification_templates` (62 live; bilingual EN/AR; confidentiality classes PUBLIC/MERCHANT/INTERNAL), outbox rows; `merchant_webhook_endpoints`/`merchant_webhook_deliveries`/`webhook_delivery_attempts` (0 endpoints live).
  - **Alert:** `COMMUNICATION_UNCONFIGURED` monitor case; failed notifications counted (28); credential/token expiry notices; webhook worker backoff/disable after failures.
  - **Log:** delivery status/errors; Maildev local SMTP capture (1025/1080); audit of settings/test-email; webhook attempt log (signature headers, response capped, no redirects).
- **Passed when:** Maildev shows only neutral codes/notices with no AML leak, communication status matches (email on, SMS off, Google off), and 0 webhook endpoints are live; record that an outbound webhook delivery and SMS were NOT exercised.
- **Where the idea strains:** SMS and Google OAuth are disabled, so their failure/leak attacks cannot be performed live; outbound merchant webhooks have 0 endpoints in seed, so the delivery/signing attack cannot be run without first creating an endpoint (form labels not walked). The room's live attack is checking the inbox for leaks; the rest is status reading and source proof. Also demo data has no `payment.authorized`/`payment.captured` outbox producers (residual noted in truth pack audit) — don't claim those events.
- **Taught/checked:** C-05 (email/OTP side), C-50, C-49 (webhook/event side), C-56 (maintenance/auth gating; status read), C-04? no.

## A17 — Portals and design system

- **Promise bar:** every portal screen names what it shows and offers one next action; deep links and reloads stand alone; hiding a menu is convenience, never the lock — the server refuses the wrong role anyway.
- **Harm that must not happen:** an engineer misreads a screen or clicks the wrong irreversible action; a role bypasses a hidden page; a screen leaks data or breaks on a phone.
- **Your guess first:** a link to a restricted page is typed straight into the address bar by a role that cannot see the menu. What would a simple UI do — let the page render empty, or bounce with a refusal from the server? One sentence.
- **Attack (first action):**
  - **Where:** Admin portal `http://127.0.0.1:8080/` on the Login/Home screen; sign in as `dev-admin@payment-gateway.local`. Start at **Dashboard** (`/dashboard`), then open a deep link directly: **Merchants → one merchant detail** (`/merchants/‹id›`) and a Sandbox deep page (`/sandbox/overview`); then (second profile) sign in as `uat.operator@pg.dev` and type `http://127.0.0.1:8080/aml/cases` directly.
  - **Do:** navigate the Admin screens by menu and then by direct URL; reload once on a deep page; in the operator profile type the restricted AML URL directly.
  - **Enter:** the URLs above; for the merchant detail use a merchant id from `/merchants`.
  - **See:** deep pages load their own content after reload (no lost state) and detail sections load their tables; on the operator profile the direct `/aml/cases` link lands on **Dashboard** with no AML section and 0 page errors, and the API behind it answers 403 (Case B). All four portals share one look: Admin `http://127.0.0.1:8080/`, Merchant `http://127.0.0.1:8085/` (or `:8082/`), Checkout `http://127.0.0.1:8083/` (or `:8086/`), Fake Rails `https://127.0.0.1:8447/`.
  - **Meaning:** the menu hides what a role lacks, but the edge/core authority guard is the real door; every screen is a URL you can share or open directly, and the four portals consume one shared UI library (`@pg/ui`: shared tokens and components).
  - **If not:** a restricted page renders data for the wrong role = P1 authority/UI defect (the API is the final judge); a deep link shows "not found" after reload when the API returns data = defect; sideways scroll at 390 px = layout defect — record the route and viewport.
- **What defenders show:**
  - **Record:** route-authority map and core authority checks; session state; page data comes from the real admin/merchant/checkout APIs, not hard-coded.
  - **Alert:** no alert for a wrong-role redirect; a refused API returns 403/401.
  - **Log:** refusal code (`EDGE_AUTHORITY_DENIED`), page/console errors checked (0 in the Phase 0 walks), audit for actions.
- **Passed when:** deep links survive reload with real data and a hidden-route direct link is refused by server policy; record that the full 119+58+5+18-route visual/authority matrix and 390 px checks were NOT exhaustively clicked in Phase 0.
- **Where the idea strains:** UI/UX promises are not money harms; the bench's "attack" is bypass/inspection, not a satisfying break. UI design-system checks (tokens, accessibility, no raw controls) are engineering gates, not tester attacks; only the authority bypass and a few deep links were walked. Arabic/English and light/dark breadth is large and NOT VERIFIED page by page.
- **Taught/checked:** C-54, C-52 (global search via the Admin search API/screen — its shortcut/screen labels NOT VERIFIED here), C-53 (Guide/Academy surfaces with A18).

## A18 — Guide, Academy, Companion, UAT Studio and engineering tooling

- **Promise bar:** what the system teaches matches the running system: Guide articles, Academy lessons/exams, the offline Companion and the UAT itself tell the truth; certificates are opaque and their public verification is status-aware; the test harness never reports a pass without real evidence.
- **Harm that must not happen:** an engineer learns a false safety rule; a forged/revoked certificate verifies; offline content contradicts the server; a UAT tick says "passed" with nothing behind it.
- **Your guess first:** a certificate link is typed with a guessed or revoked public id. What would a simple verifier say — "valid" by pattern, or look up the real row and its status? One sentence.
- **Attack (first action):**
  - **Where:** Checkout portal public page `http://127.0.0.1:8083/verify/certificate/‹a made-up public id, for example uat-test-not-a-real-id›`; and Admin portal as `dev-admin@payment-gateway.local` → **Guide** (`/guide`) and **Academy** (`/academy`).
  - **Do:** open the certificate verification page with a made-up public id, then with any real certificate public id if one is available; separately open one Guide article and search a term; check that each Guide/Academy article names its subject and that live screens match instructions.
  - **Enter:** a made-up public id in the verify URL; a term in Guide search.
  - **See:** the public verify page answers that the certificate is not found/invalid for a made-up id (no "valid" by format); for a real certificate it shows its status (active/revoked/superseded/expired) from `academy_certificates`. Guide holds 15 books, 148 articles in English and Arabic, 173 glossary terms, 27 safeguard cards (123 checklist items), 36 situations, 75 quick answers, 33 context-map screens; Academy has 8 tracks, 12 modules, 58 lessons, 242 exam-pool questions, 18 labs; Companion snapshot mirrors the same counts offline; UAT counts at capture: 18 acts/80 steps/550 checks (the new UAT replaces this).
  - **Meaning:** certificates use an opaque public id and durable row, not a guessable token or user id; status is checked live; Guide/Academy are generated from the same content the server exposes; the UAT's job is honest evidence, not manual ticks (the Phase 0 audit confirmed the old UAT's ticks were manual and not linked to real state — the redesign replaces that).
  - **If not:** a made-up/revoked certificate shows valid = P1 defect — record the id/response and stop; Guide content contradicts a live screen = report the article id and screen; a UAT check passes with no server evidence = defect in the UAT itself.
- **What defenders show:**
  - **Record:** `academy_certificates` (opaque `publicId`, short `displayId`, status, issued/superseded/revoked), Academy progress/exam attempts; Guide generated content metadata counts; Companion manifest/bundle checksum; provider contracts/docs (20 provider contracts, 321 files under `docs/providers`).
  - **Alert:** certificate revocation/issuance audit records; no alert for a failed verify lookup (ordinary refusal).
  - **Log:** audit of certificate link creation/revocation; content checks/gates; public verify route response `GET /api/v1/verify/certificate/:publicId`.
- **Passed when:** a guessed certificate id is refused/not found and Guide/Academy open with matching content; record that Android Companion device install, the new UAT (not built until Phase 4) and every article's accuracy were not tested here.
- **Where the idea strains:** this room is support content, not money; harm is indirect ("misleads an engineer"), so "attack" is a verification errand. The new UAT Studio itself does not exist yet (Phase 4 builds Data Lab; 0/27 old actions work), so its own honesty promise is proven only by future gates. The Companion is built and snapshot-checked but no Android device was connected (per truth pack). Provider documentation is English-only (recorded residual).
- **Taught/checked:** C-53, C-62, C-64 (R8 removal — see table), plus C-30 checklist content.

---

## Coverage: every capability C-01..C-64 mapped

"Taught" names the screen(s) where the promise and mechanism are explained; "Checked" names what the tester does and which witness proves it. No blank cells.

| ID | Capability (short) | Taught on | Checked by (attack / read-only proof in this lane) |
|---|---|---|---|
| C-01 | Boot refuses wrong schema/plane; health exposes release/leader/workers | A01 + Home seats | Compare Sandbox overview (`plane: SANDBOX`) vs Live dashboard; read `/health` readiness in Proof; boot refusal itself NOT VERIFIED live (strain). |
| C-02 | Deploy/provision topology: services, nginx, TLS/mTLS, firewall, state backup, verify | A01 | Read-only proof only: release identity on health, admin/edge URLs; deploy stages and state backup shown in Proof; operator-side NOT VERIFIED. |
| C-03 | Provider catalog: 20 emulated providers, gateways/versions/credentials/rails/routes; policy | Home rooms A02, A12; A02 bench | Inspect `edfali` in `/gateways`; read `provider-policy`; 20 gateways/routes/credentials counts. |
| C-04 | Route visibility: whitelists, ranking, health/circuit breaker, limits, maintenance, exclusions | A02, A04, A05 | Read visible rails on Checkout pay page; read `/routes/summary` (20 healthy at capture); breaker override/health paths source-verified. |
| C-05 | Merchant self-signup email/Google auth, verification, reset/change, MFA via comms | A03, A15, A16 | Read communication status (email on, Google off); Maildev codes; merchant login/MFA email code in Case B; Google signup disabled NOT VERIFIED. |
| C-06 | Staff invitation + accept + maker-checker activation; single open approval | A03, A08, A15 | Approvals/Audit screens show maker/checker and single-open rule; `uat.operator` exists via invitation; creating a new user flow NOT walked. |
| C-07 | Roles/authorities catalogue (7 roles, 58 authorities, merchant roles) and enforcement | A15, Case B | Read `/roles` authority matrix; Case B operator 403/redirect and merchant 401/404 refusals. |
| C-08 | Merchant onboarding join request lifecycle + admin assistance + four-eyes + SLA | A03, A11 | Read merchant/KYB summary states; seeded join requests/cases; creating a join request live NOT walked. |
| C-09 | KYB documents upload/scan/quarantine, beneficial owners, revalidation, approval | A03, A13 | Inspect `/kyb` statuses and merchant KYB tab; scanner/quarantine source proof; fresh infected upload NOT VERIFIED. |
| C-10 | Wallet/application creation and scoping; account status gates payment intake | A04, Case A prep | Seeded Sandbox demo workspace creates wallet/application; pay summary scoped; refusing frozen wallet live NOT exercised. |
| C-11 | Payment link create/cancel/QR/attempts; key/env/amount/fee/whitelist/expiry | A04, Home calm | Open Sandbox demo links (`sbx_`), pay once; completed-link refusal attack in A04. |
| C-12 | Checkout pay summary renders visible rails, fields, fee breakdown, test-mode/inspector flags | Home calm, A04 | Open pay page: merchant, amount, test-mode badge, Edfali rail, masked phone; fee 1.5000 appears in ledger. |
| C-13 | Guard pipeline before money moves: link/app/wallet/merchant status, self-payment, screening, velocity, AML rules, slot reserve | A04, A05, A09, Case A | Observe guards pass on calm payment (status AWAITING_CUSTOMER); Case A unknown flow; blocked/velocity refusals not triggered live. |
| C-14 | Initiate/confirm/resend/cancel/capture/settlement-fetch, OTP retry/lockout | Home calm, Case A, A04 | Run initiate/confirm via pay page; wrong OTP/ max attempts 3 shown in Case A proof; resend/cancel/retry-lockout screens NOT walked. |
| C-15 | Payment state machine (14 states), illegal/terminal refusals | A05, Case A | Case A: AWAITING_CUSTOMER → UNKNOWN → VERIFYING → SUCCEEDED; repeat confirm stays SUCCEEDED; seeded status counts; illegal transition not forced live. |
| C-16 | Timeout/ambiguous money step → UNKNOWN; never auto-retry; stale escalation; expiry | A05, Case A | Case A Step A2 timeout → UNKNOWN; Operator Cases `ATTEMPT_UNKNOWN` + source; 24h wait not performed. |
| C-17 | Resolve UNKNOWN by verified inquiry; late success/suspense | A05, Case A | Case A Steps A4–A5 approve + inquiry → SUCCEEDED (1 entry/5 lines); late success/suspense source-verified only. |
| C-18 | Idempotency and single-charge: replay, single-winner group, single finalize | A05, Case A | Case A Step A6 reply repeats, still 1 attempt/1 entry; unique index/constraint source proof. |
| C-19 | Checkout status page and return redirect behaviour | Case A, A04 | Open `/pay/status?...` → Payment Complete; `/return` 302 observed; dead `localhost:5103` redirect recorded as known defect. |
| C-20 | POS terminals/screens, stream, cashier cancel | A04 (strain) | Read-only evidence only: POS routes/pages exist, seeded terminals; live POS screen/cancel NOT VERIFIED (strain). |
| C-21 | Double-entry ledger: balanced entries/lines, Decimal only, append-only triggers | Home calm, A06 | Calm/Case A: 1 entry, 5 balanced lines, 126.5000; A06 invariant API; no edit/delete control; trigger source proof. |
| C-22 | Per-shard balances/sequences, checkpoints, invariant check, auto-repair | A06 | Invariant check read-only clean; 2,847 shards/checkpoints, 0 repairs at capture; shard corruption/repair NOT exercised live. |
| C-23 | Commission profiles/tiers, fee bearer/surcharge, platform income, netting | A02, A06, Home calm | 1.5000 fee in ledger lines; commission profiles list exists; fee-bearer/surcharge/netting not triggered live. |
| C-24 | Cash-out request/review/payout state, treasury legs wallet currency | A07 | Read `/cashouts` seeded states (160 requests); executing a new cash-out NOT walked. |
| C-25 | Refunds (full/partial) and adjustments with proportional split, currency, approvals | A07 | Read `/adjustments` (657) and states; creating/approving a refund live NOT walked; Sandbox partial refund limitation noted. |
| C-26 | Disputes/chargebacks: intake, evidence/attachments, deadlines, reserve, WON/LOST; sandbox simulator | A07 | Read `/disputes` (203); sandbox simulator documented (notes-only, capped LOST); live simulate-dispute form labels NOT VERIFIED. |
| C-27 | Reconciliation: sources/schedules, CSV/MT940/CAMT.053, matches/mismatches, export; XLSX unavailable | A07, A10 | Open `/reconciliation` run with mismatch results (counts quoted); XLSX unavailable limit stated; upload path not walked. |
| C-28 | Approval workflow: 33 subjects, maker≠checker, one open, expiry/emergency, execution | A08, Case B (AML) | Read `/approvals` summary/pending row; maker/checker rule and single-open index source; self-approval attack only if account owns a pending row. |
| C-29 | Audit log append-only + outbox shipper + daily signed anchor; client export audited | A08 | Read `/audit-logs` (no edit/delete control); append-only trigger + anchors source proof; live anchor creation not triggered. |
| C-30 | Checklist/confirmation/safeguard requirements on sensitive actions/exports | A08, A18, Case A prep/preset checks | Checklist on Seed demo workspace / Approve actions; safeguard content count in Guide (27 cards/123 items); export audit source. |
| C-31 | AML rules (7 types), holds, case creation, screening/dispositions, daily monitoring | A09, Case A? (no: A09) | Case B queue/rule read; seeded cases (133) and 5 AML rules; hold enforcement not newly triggered live. |
| C-32 | Confidential AML access gate + operator-case hiding + no tipping-off | Case B, A09, A16 | Case B operator 403/redirect, operator-case 404, merchant 401/404 + no confidential keys; Maildev scan for AML leaks (A16). |
| C-33 | AML case lifecycle propose/release/void with approvals, evidence, list/detail; detail bug fixed | A09, Case B | List works; detail 500 blocker recorded (Phase 4 fix `ref_type::text`); release/void/evidence not walked live. |
| C-34 | Incidents lifecycle/timeline/responders/actions/communications + report generation | A09 | Read-only: incidents pages/routes exist; 0 live incidents at capture; live incident creation/report NOT VERIFIED. |
| C-35 | Regulatory reporting: rules → drafts; provisional gate; XML/XLSX/DOCX; filing adapters | A10 | Read `/aml/reports`: 6 drafts/submitted; provisional schema refusal (source + status); filing workflow not walked. |
| C-36 | Dynamic report engine SDK: normalize/verify/read-only/transforms/transcripts/chrome/scope/PII/AML | A10, A17 | Read Reports Catalog/Studio; browser preview; 168 merchant/admin routes exist; spec-mutation attack not executed via Studio UI. |
| C-37 | Report preview/print in browser and truthful SERVER_PDF limit | A10 | Open report preview/print path; server PDF honestly not implemented (`SERVER_PDF`); no fake PDF. |
| C-38 | Operator cases: typed catalogue, ref, events/links, resolve/ack, source-clear, hiding AML | A11, Case B | Open `/operator-cases`: typed cases, timeline, resolution; operator-case 404 for confidential AML; resolve action labels not walked. |
| C-39 | Background workers (30 started with core): outbox, poll, inbox, expiry, ledger, screens, webhooks, monitors | A11, A01 | Read `/system/jobs-outbox` summary; core `/health` reports 29 workers; workers live behavior observed via Case A UNKNOWN handling; per-worker kill tests not done. |
| C-40 | Platform monitor & deadline worker: keyed cases, SLA timers, emergency, source-clear | A11 | Read seeded cases from monitors; source-clear case verified in Phase 0 (CASE-2026-00003 auto-resolved after backup); waiting a fresh cycle not done. |
| C-41 | Fake Rails emulator: 20 families, 5 presets, 10 failure modes, accounts/holds/refunds/clearing/statements/webhooks | A12, Case A | Fake Rails portal `/providers` 20 families; `/scenarios` Edfali timeout preset; Case A timeout/approve; clearing/statements/webhooks not exercised live. |
| C-42 | Sandbox plane isolation: separate database/core, `sbx_`, plane fence, seed-demo/reset/mirror | A01, A12, Case A prep | Sandbox overview `plane: SANDBOX`; `sbx_` links; separate counts; reset/seed-demo; plane fence source; cross-plane query not possible in UI. |
| C-43 | Sandbox providers vs official-provider policy/attestation; no official sandbox on Live by default | A02, A12 | Provider policy read: attested test server true, allowOfficialSandboxOnLive false; Live emulated refused create verified Phase 0 (API, not UI). |
| C-44 | Object storage vault: mTLS, pgos1/pgos2, per-plane KEK, namespaces, locks/retention/held/quarantine/GC | A13 | Read `/system/object-storage` summary (608 ACTIVE, 0 quarantine); vault daemon mTLS not directly callable; keys/locks source proof. |
| C-45 | Backup daemon pg-native: full/delta/WAL, PGBKv3, catalog, policy, drills, object manifest/decrypt | A13 | Read `/system/backups` overview/catalog: full + drill PASSED, scheduled delta FAILED with summarize_wal message; two-host drill NOT VERIFIED. |
| C-46 | Health/monitoring/observability: route health samples, metrics, logs redaction, jobs/outbox | A01, A11, A02 | Read `/routes/summary` (20 healthy), `/system/jobs-outbox` summary, core `/health` via Proof; Prometheus metrics not browser-reachable; no secret on screen. |
| C-47 | Evolution v2 dynamic config/flags/worker controls/policies with approvals, SSE replay, events/OpenAPI | A14 | Read Platform Settings Evolution tabs and Jobs & Outbox worker controls; lazy seed on first read; live edit/approval flow NOT VERIFIED. |
| C-48 | Sessions/security: Ed25519 v2 + dual verify, refresh families/revocation, MFA guard, CSRF cookie, rate limits | A15, Case B | Read `/roles`; fake-account login throttle `429 RATE_LIMITED`; MFA email code in Case B; token/CSRF replay not exercised. |
| C-49 | API tokens v1/v2 with scopes/IP allowlist, external API boundary, webhook delivery/signing | A15, A16 | Read-only: token routes/authority; no token issued live; merchant webhook endpoints 0 live; scope/IP/signing source proof. |
| C-50 | Communication: SMTP email, SMS webhook policy, encrypted settings, templates/outbox/Maildev | A16, Case B | Maildev inbox shows codes/notices; communication status email on/SMS off; templates 62; SMS never sent (disabled). |
| C-51 | Secrets/KMS: Vault v2 bound AAD, pgos KEK, credentials sealed, PAN/CVV rejection & redaction | A15, A13 | Read-only: no secret ever shown; sealed credential metadata; source proof of Vault/KMS/PAN guard; no live key extraction attempt. |
| C-52 | Search (global) across merchants/attempts/cases etc. with bounded recency and Arabic FTS | A17 (strain) | Read-only evidence: Admin search route/API exists; Arabic subject shown in Case B queue; global search screen/shortcut NOT VERIFIED in Phase 0. |
| C-53 | Guide v2 content/search/context help/safeguards; Academy lessons/labs/exams/certificates; Companion offline | A18, Home rooms | Open `/guide`, `/academy`; counts; public certificate verify guessed id refused; device Companion NOT VERIFIED. |
| C-54 | Portals UX/design system: Admin/Merchant/Checkout/Fake Rails routes, shared @pg/ui tokens/Vapor | A17, Home seats | Open all four portals; deep-link Admin pages + operator direct URL refused; visual/authority matrix not exhaustive (strain). |
| C-55 | Sandbox inspector/test-mode UX in checkout and provider badges/test notice | A04, A12 | Read pay summary: test-mode badge, emulated provider label; sandbox inspector flows not walked live. |
| C-56 | Auth maintenance/communication status gating on merchant/admin login | A16, A15 | Read communication status (email configured/last SENT; SMS missing config); live maintenance screen NOT triggered (honest NOT VERIFIED). |
| C-57 | Failure path: bank timeout → UNKNOWN → approve → inquiry → SUCCEEDED → replay no double charge | Case A | Full walked Case A Steps A1–A6 with witnesses; P0 checks 1 entry/5 lines, still 1 attempt. |
| C-58 | Failure path: confidential AML hidden from wrong role and merchant owner | Case B, A09 | Full walked Case B Steps B-1..B-4: authorized list, operator 403/redirect/404, merchant AML_HOLD only + 401/404, database confidential=true. |
| C-59 | Failure path: guard refusals (velocity, screening, AML rules, limits, frozen merchant/wallet) give clear reason and no junk ledger | A04, A05, A09, Case B (AML_HOLD) | Read merchant `AML_HOLD` refusal/absence of charge; refusal codes documented; velocity/limit/frozen-wallet refusals not triggered live. |
| C-60 | Failure path: statement mismatch/ambiguity, late success, suspense, breaker exclusion + operator cases | A07, A05, A11, Case A (related) | Read reconciliation mismatches (37/33/etc.), route health summary, seeded cases; late/suspense not triggered live. |
| C-61 | Failure path: backup/drill failure raises case; drill checks ledger/audit/object parity | A13 | Read failed scheduled delta message + latest passed drill result; operator case for backup failure seeded/observed; two-host drill NOT VERIFIED. |
| C-62 | Testing/verification gates: schema snapshot/codegen/SQL-only, migrate lint, routes check, golden manifest, project-design check | A01, A18 | Proof-only: gates run by engineers/CI, not browser-attackable; training says so; no fake pass shown in UAT. |
| C-63 | Honest documented limits: XLSX unavailable, SERVER_PDF, provisional schemas cannot file, sandbox dispute notes-only, external DR unverified | A07, A10, A12, A13 | Each limit stated on its room's surface; provisional draft/read-only preview paths inspected; XLSX/server-PDF/dispute-limit refusal codes cited from truth. |
| C-64 | Removal of obsolete migration-parity tooling (R8); keep real money/backup/storage parity | Lane rule / review gate (not a tester screen) | This lane carries no migration-parity UI, wording, scripts or tests; the real money/backup/storage parity products stay taught in A06 and A13. Checked by review of these three files. |

---

## Idea-strain summary across the system

1. **Rooms where a browser cannot push the lever (A01, A13, A14 partially, A18, C-20/C-52):** the bench keeps its promise→harm→attack shape but the attack becomes a read-only check plus source proof, labelled NOT VERIFIED for the un-firable part. Better to say so than to pretend a restart or two-host drill happened.
2. **Rooms where the strongest attack is prevented by design or product limit (A02 in-UI create, A03 upload, A05 24 h stale, A06 corruption, A07 new refund, A08 self-approval, A10 spec mutation, A16 webhooks/SMS, A17 breadth):** the tester can inspect the gate and the seeded evidence but not always create the trigger from scratch; Phase 3/4 must either walk exact labels and fixture-ready inputs or keep the honest read-only proof.
3. **Support rooms (A18, A17, A09 reading):** harms are indirect; the bench is a verification errand, not a red-team strike. Acceptable because the lane's promise test still catches a lie (forged certificate, menu-only hiding), but these rooms feel quieter than Case A/B.
4. **Shared test infrastructure (A12):** a single Fake Rails process serving two plane namespaces, disabled SMS/Google, and blocked external official-provider certification mean some "proofs" are structure and truth files, not attacker actions.
5. **The bench's three witnesses can be silent:** refusals often leave only Log (the error code), with no Record change and no Alert. The screens must show "No alert expected — and why" as a first-class result, or testers will think a witness is missing.
