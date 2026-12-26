# Whole system — L3 "Four desks, one tray" (Seat Stencil)

This file teaches every area **A01–A18** from `areas.md` through the L3 apparatus: one seat's stencil over one shared record, a **Through your holes** view, a **Solid plate** saying what this seat cannot see and why, and a **Hatch slip** naming what crosses to the next desk. Every area has its own first action with the six facts. Strain notes are honest: where the "person at a desk" metaphor thins out (machine-to-machine or back-room work), the desk is a back-room seat and the plate becomes a "who is trusted with this and who is not" statement.

**Term rule.** Every product word, role, state, code, app name and abbreviation carries the same automatic first-use gloss as in `script.md` (`terms.md` is the single term source). This file adds a gloss only for a word first met here, for example **PII** *(personal data that identifies a person)*, **SSE** *(server-sent live event stream)*, **KMS** *(key management service)*, **RLS** *(row-level security in the database)*, **PAN/CVV** *(card number/security code — rejected and redacted, never stored or logged)*, **SMTP** *(the email-sending protocol)*, **SMS** *(text message)*, **fee bearer** *(who pays the service fee)*, **surcharge** *(extra amount added for the payer)* and **chrome** *(report header and footer design)*.

The spine of the whole tray: **A01** runs the house → **A02** wires the banks → **A03–A04** bring shops and buyers in → **A05** carries one payment → **A06–A07** move and match money → **A08–A11** approve, watch, report and fix → **A12** is the practice twin → **A13** stores evidence and backups → **A14–A15** change and protect the rules → **A16** talks to people → **A17** is the four desks' apps → **A18** teaches and checks the system.

---

## A01 — Platform runtime, boot & deployment (back-room desks: Deployer → Gateway staff → everyone)

**Handover & seats.** The Deployer sits at the machine-room desk; gateway staff hold only the app surface; buyers, shops and the bank never reach this room. The Deployer hands a verified running release and health report to the staff desks; what crosses is one release id, schema number and health line — no business data crosses back.

**Through your holes (Deployer / operator desk).** Ten binaries: core service Live + Sandbox, admin/merchant/checkout edges, Fake Rails, backup daemon, object-storage daemon, `wal-fetch`, `pgctl`, `pg-bench`; 29 crates. Core boot order: CLI → config/attestation/plane fence → schema gate → connection pools → mTLS listener → background workers only after the listener is bound. Config lives in env + systemd credentials; schema version 54, 83 migrations. Ports: core Live 4000, core Sandbox 4005, edges 4101/4102/4103, Fake Rails 4104 (web 8447), backup 4090, object vault 4095, UAT Studio 5299, Maildev 1080/1025; portals 8080 / 8082+8085 / 8083+8086 / 8447. Edge route tables: admin 450, merchant 126, checkout 18; core route policy 672 routes. Deploy engine (`pgctl` driven by `.env`): stages 1–16 covering preflight, PKI, package/upload, firewall, storage, migrations/seeds, Nginx/TLS, verify/watch; `--fast` dev path.

**Solid plate.** "The buyer, shop and bank desks cannot see the release id, schema gate, mTLS certificates, ports or worker boot state; **why:** the machine room is not part of any payment conversation, and exposing topology or credential paths would weaken it. The Deployer cannot see confidential AML cases or buyer codes unless separately authorised; **why:** keeping a service alive is not the same as being allowed to read its data."

**First action — read the core's boot health from the back-room desk.**
- **Where:** Browser on the test server, `http://127.0.0.1:24000/health` (loopback readiness probe for the Live core; the mTLS service on 4000 is not browser-openable). Signed in as nobody.
- **Do:** open the address; read the JSON line.
- **Enter:** nothing.
- **See:** `{"status":"ok","release":"v0.1.0-e16019f1"}` (at the Phase 0 snapshot; your release id may differ).
- **Meaning:** the core service passed its boot gates (schema and plane) and is serving; every edge and daemon depends on it.
- **If not:** no answer means the core is not running — there is no fake PASS here; ask the Deployer to check the `pg-core-back` service. A refusal with a certificate message on 4000 is expected from a browser (mTLS requires a client certificate).

**Strain: HIGH.** Boot and deploy have no natural two-person handover. Mitigation: the Deployer is a back-room seat and the plate states who is kept out; the boot details live mostly in folds.

---

## A02 — Payment catalog & provider configuration (Gateway admin → Buyer)

**Handover & seats.** A gateway admin prepares gateway connections, rails, flows and credentials; what crosses the hatch to the Buyer is only a rail name and its form fields on the pay page. The Bank sits on the other side of the rail call and sees neither the catalogue nor the routing rules.

**Through your holes (Gateway admin / staff desk, Admin portal).** 20 provider families (`cbl_lypay, dpay, edfali, evo_pay, gpay_libya, hawelli, libyana, masrefy, moamalat, mobicash, mpgs, mypay, neompay, numo_pay, onepay, plutu, sadad, sahara, tlync, yussor`) each with contracts under `provider-contracts/*/v1/manifest.json`; gateway lifecycle `DRAFT → SANDBOX_VERIFIED → PENDING_APPROVAL → LIVE → SUSPENDED/RETIRED`; rails, rail fields, routes, flows (10 phases; step types HTTP/COMPUTE/RENDER/WAIT/ASSERT/BRANCH; 39 transform ops), status rules, error maps, confirmation channels, poll policies, widgets, redirects, crypto profiles, commission profiles, velocity rules. **Provider policy** has four separate axes: deployment env, execution plane, provider source, provider environment. The visible-rails resolver applies whitelists, commission hierarchy, credential policy, health/canary, limits/daily caps, maintenance windows, scope, ranking and exclusion reasons. Live at Phase 0: 20 gateways/rails/routes, 56 gateway environments, 20 credential sets, 60 confirmation channels.

**Solid plate.** "The Buyer sees only the rail names and fields you allow on the pay page — never credentials, flow steps, route health scores or the reason a rail was excluded. **Why:** routing, health and credential configuration belong to the gateway; exposing them would leak provider secrets and invite gaming of limits and risk rules. The Bank sees only its own rail conversation, not the catalogue or the other rails."

**First action — look at the catalogue as the gateway admin.**
- **Where:** Admin portal `http://127.0.0.1:8080/gateways`, signed in by hand as `dev-admin@payment-gateway.local`.
- **Do:** open the direct link; scan the gateways list (search or filter if shown).
- **Enter:** nothing (optionally type `edfali` in the list filter if one is present).
- **See:** a list of the configured gateway connections including `edfali` and `sadad`, with status/environment/verification markers and a link into each gateway's versions, credentials, rails and routes (the list is 20 families on this test server).
- **Meaning:** this is the shelf of configured payment methods the buyer's rail list is built from.
- **If not:** redirected to login → you are not signed in; sign in as `dev-admin@payment-gateway.local`. Redirected to Dashboard or a 403 → your session lacks `gateway:read`. Empty list → the testing-server provider seed did not run.

**Strain: LOW.** A clean catalogue-to-pay-page handover.

---

## A03 — Merchant onboarding & KYB (Shop applicant → Checker → Buyer sees only shop name)

**Handover & seats.** The shop owner sits at the **Merchant portal** onboarding desk and hands over an application and **KYB documents**; the gateway's reviewer/checker sits at the **Admin portal** join-requests and KYB desk and approves, rejects or asks for more; what crosses to the **Buyer** is only the shop's name on the pay page. Beneficial owners and screening are declared by the shop, checked by the staff desk, and never shown to the buyer.

**Through your holes.** Join request states `DRAFT, SUBMITTED, IN_REVIEW, INFO_REQUESTED, PENDING_CHECKER, APPROVED, REJECTED, WITHDRAWN, EXPIRED`; channels `SELF_SERVICE, ADMIN_ASSISTED`. KYB has 9 document types (`COMMERCIAL_REGISTRY, TAX_CERTIFICATE, ARTICLES_OF_ASSOCIATION, OWNER_ID, SIGNATORY_ID, PROOF_OF_ADDRESS, BANK_LETTER, SECTOR_LICENSE, OTHER`), document states `UPLOADED, ACCEPTED, REJECTED, EXPIRED`, AV states `PENDING, CLEAN, INFECTED`; revalidations `OPEN, FULFILLED, CANCELLED, EXPIRED`. Beneficial-owner roles `OWNER, DIRECTOR, SIGNATORY, CONTROLLER`. Merchant statuses `PENDING/ACTIVE/SUSPENDED/REJECTED/CLOSED`; risk `LOW/STANDARD/HIGH`. Documents go into the shared object vault namespace `KYB_DOCUMENTS`; the **KYB scan worker** scans them and quarantine-rejects infected files with a P1 case. Join-request approve/reject and KYB review/replacement/revalidation run through maker-checker (one open approval per subject). Workers: join-request expiry (5 s), KYB expiry (6 h), KYB scan (60 s), periodic screening (60 s). Live snapshot: 66 merchants (43 ACTIVE, 5 PENDING, 6 SUSPENDED, 5 REJECTED, 7 CLOSED), 448 KYB documents.

**Solid plate.** "The Buyer cannot see the shop's KYB documents, risk band or screening results; **why:** they are private business evidence and showing them would expose the shop. The Shop cannot see internal reviewer notes, screening matches or the compliance side of its case; **why:** internal risk reasoning must not leak back. The Reviewer sees documents and owners but not the buyer's payment code; **why:** onboarding does not grant payment-secret access."

**First action — open the join-request desk.**
- **Where:** Admin portal `http://127.0.0.1:8080/join-requests`, signed in by hand as `dev-admin@payment-gateway.local`.
- **Do:** open the direct link; read the list of join requests and their states.
- **Enter:** nothing.
- **See:** a join-request table with status chips spanning the lifecycle above, merchant/applicant names and an action into each request (with the seeded test server showing existing requests; seeded merchants all show as already onboarded).
- **Meaning:** this is the desk where a shop's application is reviewed and handed on for a second-person decision.
- **If not:** login redirect or 403 → wrong account or missing `merchant:read`/`kyb:read`. Empty list → filters set or seed missing; clear filters.

**Strain: LOW–MEDIUM.** Joining sits naturally at two desks; the four-eyes checker step overlaps A08 and is linked there.

---

## A04 — Checkout, payment links, POS & payer flow (Shop → Buyer → Gateway guard → Bank)

**Handover & seats.** The **Shop** creates a payment link or a POS terminal screen; the **Buyer** occupies the public Checkout portal; the gateway's guard pipeline runs before anything reaches the **Bank**; the **Operator** only enters when something needs recovery. The POS terminal is the shop's physical counter desk, its screen is a small payer view, and the cashier can cancel from the shop side.

**Through your holes.** Pay read `GET /internal/checkout/pay/:linkKey` → edge `/api/v1/pay/:linkKey` returns the pay summary: shop name, amount, visible rails, fields, fee breakdown, test-mode/inspector flags. Link lifecycle `PENDING/COMPLETED/EXPIRED/CANCELLED`; slot counter `active_locked_count`. The 22-stage guard transaction runs link lock/state, app/wallet status, merchant resolution, pinned route, amounts, settlement target, merchant posture/ceiling, slot, self-payment, watch list, screening fail-closed, confirmed match, velocity, AML rules, slot reserve, attempt group, attempt create, outbox, AML case, `AML_HOLD` substatus, audit. Confirm path: submit/verify, OTP resend/lockout, capture/settlement-fetch, cancel, client-event; finalize in one transaction with slot commit/posting/status. POS: terminals `ACTIVE/INACTIVE/BLOCKED`, screens, screen stream and cancel. 9 collection modes: `OTP_PULL, REDIRECT, EMBEDDED, PUSH_APPROVAL, QR_DISPLAY, PAY_CODE, DEEP_LINK, MANUAL, HYBRID`. Checkout portal routes: `/pay/:linkKey`, `/pay/status`, `/verify/certificate/:publicId` (5 routes with catch-all).

**Solid plate.** "The Buyer cannot see the shop's wallet, commission, guard checks, which other rails exist, or why a rail was hidden; **why:** only safe payment choices are shown, and internal risk/limit data is not the payer's business. The Shop cannot see the buyer's one-time code or the bank's transaction; **why:** payer authentication belongs to the payer and bank. The Bank sees one rail request, not the pay page or other rails."

**First action — open the shop's link desk.**
- **Where:** Merchant portal `http://127.0.0.1:8085/portal/links`, signed in by hand as `dev-merchant@payment-gateway.local` (or open the Sandbox links desk at `http://127.0.0.1:8085/portal/sandbox/links`).
- **Do:** open the link; read the link table and the actions on a row.
- **Enter:** nothing.
- **See:** the shop's payment links with state chips (`PENDING`, `COMPLETED`, `EXPIRED`, `CANCELLED`), amounts in `LYD`, a public key per link (`pl_…` on Live, `sbx_…` on the Sandbox plane) and a path into each link's attempts.
- **Meaning:** this is where the shop creates and cancels the request that opens the buyer's Checkout portal page.
- **If not:** login redirect → sign in as the merchant account; missing Sandbox menu → `sandboxEnabled` false or missing `sandbox:read`; 403 on overview for a scoped app user is expected unless the application scope allows it.

**Strain: LOW.** Four clear seats; POS adds a counter handover (shop→customer) that fits.

---

## A05 — Payment states, failure paths & recovery (Buyer/Shop see a label; Operator sees the machine; Bank sees its own answer)

**Handover & seats.** The Buyer and Shop hold the public status label; the **Gateway operator** holds the internal state machine and the recovery bench; the **Bank** holds its own transaction state. When a money answer is missing, the tray stops at the operator's desk.

**Through your holes (Operator desk).** 14 attempt statuses: `CREATED, INITIATING, AWAITING_CUSTOMER, AUTHORIZING, VERIFYING, UNKNOWN, SUCCEEDED, FAILED, EXPIRED, CANCELLED, BLOCKED, PARTIALLY_REFUNDED, REFUNDED, DISPUTED`; substatuses `AML_HOLD, AML_VOID, SUSPENSE_SETTLEMENT, FINALIZING, OPERATOR_RESOLVED_SUCCEEDED, OPERATOR_RESOLVED_FAILED`. Legal moves are a closed table; self-edges are idempotent; terminal attempts refuse movement (`ATTEMPT_TERMINAL`; other illegal moves `INVALID_ATTEMPT_TRANSITION`). Success rule: success = `SUCCEEDED/PARTIALLY_REFUNDED/REFUNDED/DISPUTED`; counted adds `FAILED/UNKNOWN`; the rest are excluded. Timeout/5xx/missing output on a money step → `UNKNOWN`, never auto-retried; poll worker escalates stale `UNKNOWN` to a P1 operator case (default window 24 h), never auto-fails. Expiry sweeper asks the gateway when supported, refuses AML-held/terminal attempts, turns past-point-of-no-return into `UNKNOWN`. Duplicate protection: initiate replay by idempotency key; unique `(link_id, idempotency_key)`; `attempt_groups_single_success` allows one success; finalize single-writer claim; inbound dedupe. Insufficient funds maps from Fake Rails failure mode `TERMINAL_DECLINE_INSUFFICIENT_FUNDS` to `FAILED`. Circuit breaker uses route health `HEALTHY/DEGRADED/OPEN_BREAKER` and canary traffic; late success/suspense settlement handled in finalize. Operator recovery: `POST /internal/admin/attempts/:id/inquire` (Live attempts), operator case actions `MARK_SUCCEEDED`/`MARK_FAILED`/`CLOSE_CASE`.

**Solid plate.** "The Buyer and Shop see one public status label, not the internal step log, canonical errors, poll timers or the operator case; **why:** they need a clear outcome, not a moving internal machine. The Operator sees states, attempts and cases but cannot see confidential AML data behind an AML-confidential case (403 `CASE_CONFIDENTIAL`) and cannot release money alone; **why:** least privilege and maker-checker. The Bank sees only its own transaction, not the gateway's attempt state."

**First action — open the operator's transaction list.**
- **Where:** Admin portal `http://127.0.0.1:8080/transactions`, signed in by hand as `dev-admin@payment-gateway.local` (Live transactions).
- **Do:** open the direct link; read the list and filter by status if filters are shown.
- **Enter:** nothing (optionally search a reference like `PA-…`).
- **See:** Live payment attempts with status labels including `SUCCEEDED`, `UNKNOWN`, `FAILED`, `EXPIRED`, `CANCELLED`, `BLOCKED`, `DISPUTED`, amounts in `LYD`, and (for Sandbox attempts) nothing — Sandbox is separate and lives under the Sandbox Live Mirror.
- **Meaning:** this is the operator's view of the 14-state machine across all merchants; one row here is one attempt.
- **If not:** 403 → missing `attempt:read`; no Sandbox rows → use Admin → **Sandbox Live Mirror → Sandbox Transactions** (`/sandbox/mirror/transactions`); empty list → check filters.

**Strain: LOW–MEDIUM.** 14 states are too many for one glance; the seat idea handles this by showing each seat its own label and pushing the full transition table into the operator fold. Case A teaches the UNKNOWN path in full.

---

## A06 — Ledger & money engine (Shop wallet desk, Finance desk, Buyer receipt, Bank outside)

**Handover & seats.** The payment's money answer enters the **Finance desk** (gateway staff) and is written into balanced books; the **Shop** receives only its wallet balance/statement line and **Buyer** only a receipt; the **Bank** never touches the gateway's ledger. Shards and checkpoints are the Finance desk's back-room instruments.

**Through your holes (Finance desk).** Double-entry `journal_entries` + `journal_lines` (monthly partitions, 75 partitions live); 11 GL account types (`TREASURY, GATEWAY_CLEARING, MERCHANT_WALLET, PLATFORM_INCOME, PROVIDER_FEE_EXPENSE, GATEWAY_FEE_EXPENSE, GATEWAY_FEE_ACCRUAL, COMMISSION_RECEIVABLE, AML_HOLD, CHARGEBACK_RESERVE, SUSPENSE`); 8 journal ref types. Posting pipeline: entry → resolve accounts → route shards (`fnv1a(refId) % width`; wallet debits shard 0) → lock/update shards and reserve sequence → insert lines with `shard_seq` in one `unnest` → outbox, all in the caller's transaction; currency `Decimal`/`NUMERIC(18,4)` only; `LEDGER_STRICT_CONTEXT`; append-only triggers on journal and audit. Per-shard `gl_shard_checkpoints`; invariant worker checks balances/parity; checkpoint worker runs every 30 s; shard scaler widens hot GL accounts (dry-run off by default, max default 64); auto-repair of a parity drift after 3 failures (≤100.0000). Daily projections `rm_ledger_daily_balances`, `rm_merchant_daily_stats`, `rm_route_daily_volumes`. Commission profiles/tiers, fee bearer (merchant absorbs or buyer surcharge), platform income posting; commission netting worker (`CommissionNettingWorker`, dry-run true default). Live: 129 GL accounts, 2,847 shards/checkpoints, 13,546 journal entries, 57,796 lines, 0 unbalanced, 0 repairs.

**Solid plate.** "The Buyer cannot see the journal at all, and the Shop sees only its own wallet/statement — not the chart of accounts, other merchants or internal fee accounts; **why:** a receipt and a wallet line are the slices each seat needs; the whole book is finance-only and confidential to other tenants. Nobody at any desk can edit or delete a posted entry; **why:** the books are append-only evidence. The Bank never sees the gateway's ledger; **why:** separate institutions, separate books."

**First action — open the journal entries as finance.**
- **Where:** Admin portal `http://127.0.0.1:8080/finance/journal-entries`, signed in by hand as `dev-admin@payment-gateway.local`.
- **Do:** open the direct link; read the journal entry list.
- **Enter:** nothing.
- **See:** a paginated list of journal entries with references (`PA-…` etc.), descriptions and amounts; opening one shows balanced debit and credit lines; the finance area also links to the invariant check, GL accounts/shard details and profitability/liquidity.
- **Meaning:** every paid payment leaves exactly one balanced trace here; money never appears from nowhere.
- **If not:** login redirect or 403 → your role lacks finance read; use the handed-over finance/`dev-admin` account. Empty list → filters or seed missing. A Sandbox payment's entries are in the Sandbox mirror (`/sandbox/mirror/finance/journal-entries`), not here.

**Strain: LOW for the desk; MEDIUM for shard/checkpoint detail.** Shards are an engineering instrument, so their mechanism sits in a fold and the plate carries the confidentiality/append-only lesson.

---

## A07 — Payouts, refunds, disputes & reconciliation (Shop request → Finance/Checker → Bank statement)

**Handover & seats.** Each money-out request is its own tray pass: **Shop** asks for a cash-out or refund or submits dispute evidence; **Finance/Checker** decides; **Bank**'s statement arrives in reconciliation; the **Buyer** only sees the refund or the payment outcome. The Sandbox dispute simulator is a separate practice desk (notes only).

**Through your holes.** Cash-outs `PENDING/REJECTED/PROCESSING/COMPLETE/SUBTRACTED`; merchant create/list, admin process with approval; treasury legs carry the wallet currency. `AdjustmentType`: `CHARGEBACK, REFUND, MANUAL_CREDIT, MANUAL_DEBIT, CORRECTION, CASHOUT_SUBTRACTION`; states `DRAFT/PENDING_REVIEW/APPROVED/EXECUTING/EXECUTED/REJECTED`; admin create/reverse, merchant external refund, flow phases `REFUND`/`VOID`; three-phase Sandbox refund operations recovered by `SandboxRefundRecoveryWorker` every 10 s. Disputes: sources `WEBHOOK, STATEMENT, MANUAL`; states `OPENED, EVIDENCE_REQUESTED, EVIDENCE_SUBMITTED, WON, LOST, EXPIRED, WITHDRAWN`; evidence JSON + attachments in the vault; reserve GL account `CHARGEBACK_RESERVE`; admin intake/evidence/attachments, merchant respond/attachments. Sandbox simulator: simulate-dispute on `SUCCEEDED/PARTIALLY_REFUNDED/DISPUTED`; resolve `WON|LOST` with notes only, no evidence upload; `LOST` posts a chargeback capped at remaining unrefunded principal and nets commission reversals. Reconciliation: statement sources `API/SFTP/UPLOAD` with optional cron in `Africa/Tripoli`; runs/items; results `MATCHED, AMOUNT_MISMATCH, MISSING_AT_GATEWAY, MISSING_LOCALLY, DUPLICATE`; upload parses CSV, MT940, CAMT.053; XLSX is refused (`XLSX_PARSER_UNAVAILABLE`); missing statements raise cases via `StatementScheduleWorker`. Live: 160 cash-outs, 657 adjustments, 203 disputes, 160 reconciliation runs, 3,677 matched + 100 other items.

**Solid plate.** "The Shop cannot approve its own cash-out or adjustment and cannot see another shop's disputes or statements; **why:** maker-checker on money out and keeping each shop's data separate. The Buyer sees only their own refund/payment status, never dispute evidence or internal reserve postings; **why:** chargeback files and reserve accounting are merchant/gateway-only. Finance cannot edit uploaded statement files, and the Sandbox simulator cannot upload evidence; **why:** statements are evidence and the simulator is deliberately limited."

**First action — open the cash-out queue.**
- **Where:** Admin portal `http://127.0.0.1:8080/cashouts`, signed in by hand as `dev-admin@payment-gateway.local`.
- **Do:** open the direct link; read the cash-out requests and their statuses.
- **Enter:** nothing.
- **See:** cash-out requests with status chips (`PENDING`, `PROCESSING`, `COMPLETE`, `REJECTED`, `SUBTRACTED`), merchant names, amounts in `LYD`, and an action into a request where approval applies.
- **Meaning:** a request leaves the shop's desk and waits at the finance/checker desk; nobody skips that handover.
- **If not:** 403 → missing `cashout:read`/`finance:read`; empty list → filters or seed. For reconciliation sources and runs use `/reconciliation`; for disputes use `/disputes`; for adjustments use `/adjustments`.

**Strain: MEDIUM.** Four different request types live here; each is taught as its own hatch slip (cash-out pass, refund pass, chargeback pass, statement pass) so the tray does not blur them together.

---

## A08 — Governance, approvals & audit (Maker → Checker → Execution; Auditor reads)

**Handover & seats.** The **Maker** makes a proposal; a different **Checker** with the matching domain role approves or rejects; execution happens once; the **Audit log** is written by the system and read read-only by authorised staff. Checklist/confirmation cards are the maker's own handover pledge on sensitive actions.

**Through your holes.** 33 approval subject types (JoinRequest, KybDocument, Merchant, Application, Wallet, PosTerminal, Adjustment, CashoutRequest, CommissionProfile, VelocityRule, GlShardRepair, AmlCase, AmlRule, ReportingRule, ReportingRuleSchemaBinding, RegulatoryReport, RegulatoryReportSchema, FilingAdapter, OperatorCase, WorkerControl, GatewayVersion, Gateway, CredentialSet, RouteHealthOverride, User, AccessRole, BackupPolicy, StorageLegalHold, PlatformSetting, FeatureFlag, ConfigDefinitionOverride, ReportAmlBypass, BeneficialOwner). States `DRAFT/PENDING_REVIEW/APPROVED/EXECUTED/REJECTED/EXPIRED`; modes `STANDARD/EMERGENCY_RATIFICATION`; maker ≠ checker enforced; checker must hold the domain role; one open request per subject via partial unique index `approval_requests_one_open_subject_idx`; expiry worker. Execution dispatcher covers commerce, finance, compliance, gateway, evolution, access roles, storage, support. The approvals UI shows request, what changes, requested by, state/expiry, subject context, before/after diffs and checklist. Audit: `audit_log` append-only; `audit_outbox` shipped to the dedicated audit DB (shipper 500 ms); daily signed `audit_chain_anchors`; client export audited; checklists on sensitive actions. Live: 1,000 approvals (171 pending etc.), audit log 3,828 rows; audit anchors 4.

**Solid plate.** "The Maker cannot approve their own proposal and cannot see the Checker's credentials; **why:** four-eyes. The Checker sees the request and context but cannot silently edit what was proposed; **why:** what is checked is what executes. Nobody — including an administrator — can edit or delete an audit row from the app; **why:** the record of who did what must be tamper-evident. Checklist items are the proposer's confirmation, not a substitute for the second person."

**First action — open the approvals queue.**
- **Where:** Admin portal `http://127.0.0.1:8080/approvals`, signed in by hand as `dev-admin@payment-gateway.local`.
- **Do:** open the direct link; read the queue; open one pending request.
- **Enter:** nothing.
- **See:** a list of approval requests with request type, "what changes" summary, requester, state and expiry; opening one shows the subject context and a before/after change view, with approve/reject actions (a maker sees no approve control on their own request).
- **Meaning:** every governed change waits here for a second, different person before anything executes.
- **If not:** login redirect or 403 → missing `approval:read`; a pending request cannot be found → clear filters; an approve action returns maker-checker/authority error → you are the maker or lack the checker role for that subject.

**Strain: LOW.** The cleanest seat handover in the system.

---

## A09 — AML, compliance & confidentiality (Rule/Screening → Compliance desk; Operator refused; Merchant sees only AML_HOLD; Buyer sees nothing)

**Handover & seats.** The system's screening and AML rules raise a confidential case at the **Compliance** desk; the **Ordinary operator** is refused; the **Merchant owner** (the person concerned) sees only a substatus on its payment; the **Buyer** sees nothing; the **MLRO** checker releases or voids with money approval. Incidents sit at the compliance desk as a separate incident tray.

**Through your holes (Compliance desk).** Screening statuses `NOT_SCREENED/CLEAR/POTENTIAL_MATCH/CONFIRMED_MATCH`; subjects `MERCHANT/BENEFICIAL_OWNER/END_CLIENT/PAYMENT_ATTEMPT`; triggers `ONBOARDING/PERIODIC/LIST_UPDATE/OWNER_CHANGE/TRANSACTION/MANUAL`; lists `SANCTIONS/PEP/ADVERSE_MEDIA/INTERNAL_WATCHLIST`; dispositions `UNREVIEWED/FALSE_POSITIVE/TRUE_MATCH/ESCALATED`. AML rules: 7 types (`SINGLE_AMOUNT, CUMULATIVE_WINDOW, STRUCTURING, RISK_TIER, COUNTERPARTY_COUNTRY, RAIL, MERCHANT_DIRECT_AMOUNT`), actions `HOLD/FLAG/BLOCK/CASE_ONLY`, severities LOW–CRITICAL, first-hit evaluation. Cases: states `OPEN/IN_REVIEW/PENDING_CHECKER/RELEASED/REJECTED_VOID/FROZEN/ESCALATED_STR`; evidence in `aml_case_evidence` + vault `AML_CASE_ATTACHMENTS`; hold sets substatus `AML_HOLD` (slot kept, no escrow before capture); release/void through governance finalize (`AML_RELEASE`/`AML_VOID`), release requires escrow. Confidentiality: admin AML reads require COMPLIANCE/MLRO or `aml:read`/`aml:write`/`*`; operator cases refuse AML-confidential cases with `403 CASE_CONFIDENTIAL`; no-tipping-off guard blocks AML markers/confidentiality to merchants/customers (`pg-domain-comms/src/tipping_off.rs:66-84,146-205`); no AML payload logging. `AmlMonitoringWorker` daily sweep. Incidents: severity SEV1–4; statuses `DETECTED→TRIAGED→DECLARED→CONTAINED→MONITORING→RESOLVED→POSTMORTEM→CLOSED`; timeline/responders/actions/links/communications; report endpoint; 16 admin routes. Live: 133 AML cases, 5 rules.

**Solid plate.** "The Ordinary operator cannot see any of this even by typing the URL; **why:** need-to-know — the operator role lacks every AML authority, and the server's edge and core refuse it (403). The Merchant owner cannot see the confidential case reference, trigger reason, reviewer notes, severity inputs or `confidential` flag — only `AML_HOLD` on its own payment; **why:** no-tipping-off: telling the subject can defeat the investigation. The Buyer sees nothing; the Compliance reviewer sees the case but cannot release or void alone; **why:** four-eyes on money."

**First action — open the confidential AML queue as a compliance reviewer.**
- **Where:** Admin portal `http://127.0.0.1:8080/aml/cases`, signed in by hand as `dev-admin@payment-gateway.local` (COMPLIANCE, carries `aml.read_confidential`).
- **Do:** open the direct link; read the header, banner and queue.
- **Enter:** nothing.
- **See:** **AML Cases** header with **AML-CONFIDENTIAL** badge; the restricted-access warning; the **AML case queue** with columns Case, Subject, Severity, Status, Rule, Amount, SLA due, Reviewer, Review; rows carry computed references like `AML-00021565` and the **AML-CONFIDENTIAL** badge. (Detail drawer can be opened but currently returns 500 `ref_type` decode bug; list works — known, Phase 4 fix.)
- **Meaning:** the compliance seat is the only seat that sees the confidential case; the list alone proves the authorised view while the detail bug is tracked honestly.
- **If not:** redirected to Dashboard → signed in as a non-AML account; use `dev-admin`; empty queue → clear filters; typing a case reference into the search box returns 0 → known search-mapping defect, scan the list instead.

**Strain: LOW.** The strongest fit in the whole system: the walls *are* the subject.

---

## A10 — Regulatory reporting & report engine (Report author → Verifier → Approver → Reader; Compliance analyst → Confirmed schema → Filing adapter)

**Handover & seats.** The report author's **spec** is handed to the verifier layers, then to a report approver/checker, then to the reader (preview/print in the browser); the compliance analyst hands a drafted regulatory report to the schema confirmation and approval desks, and only then to the filing adapter. The merchant runs only its own scoped merchant reports; no one sees another merchant's output.

**Through your holes (Report/Compliance desks).** **Report engine SDK**: spec model/normalisation/limits/hash/decimal transforms, read-only SQL compiler (`REPEATABLE READ READ ONLY`, blocks mutation/DDL), execute, transform pipeline, database-free preview, compatibility, PII/authority inference, verifier layers (PASSED/FAILED/SKIPPED), transcripts, chrome and assets. Admin report routes 31; merchant report routes 23; `merchant_reports.policy` platform setting governs merchant reporting (`enabled`, `assetsEnabled`) plus per-merchant rate/suspension/execution audit. Regulatory baselines: 7 **provisional** schemas (STR/LTR XML, PSP-M/AML-Q/AML-A XLSX, INC DOCX); schema states `DRAFT/PROVISIONAL/PENDING_APPROVAL/CONFIRMED/SUPERSEDED/ARCHIVED`; outputs `NOT_GENERATED/PROVISIONAL_SCHEMA/VALIDATED/INVALID`; XML compile/validate, XLSX template upload/analyze, DOCX narrative; filing adapters MANUAL/HTTP with sealed secrets and maker-checker; submissions `PENDING/SUBMITTED/FAILED/ACKNOWLEDGED/REJECTED`. Filing gate: only `CONFIRMED` schema can file; provisional → `409 REPORT_SCHEMA_NOT_CONFIRMED` / `REPORTING_RULE_PROVISIONAL`; approved output hash must match else `OUTPUT_STALE`; `RegulatoryReportWorker` drafts only, never files. **Honest limit:** no server-side PDF — `SERVER_PDF` answers `501 SERVER_PDF_NOT_CONFIGURED`; PDFs print from the browser Paged.js preview (`CLIENT_PAGED_VECTOR`). Live: 6 regulatory reports (4 DRAFT, 2 SUBMITTED), 5 reporting rules, 2 chrome specs.

**Solid plate.** "The Merchant reporter cannot see another merchant's data or confidential AML-flagged templates; **why:** the executor injects and enforces merchant scope and excludes `requires_confidential_aml` templates. The report executor cannot write, update or delete any row; **why:** reports are read-only observations, never a back door into the database. The analyst cannot file a report from a provisional schema; **why:** the CBL baseline schemas have not been confirmed; filing would send an invalid return. The reader cannot ask the server for a PDF; **why:** no server-side PDF is configured — the browser preview prints the pages instead."

**First action — open the report catalogue as a report staff user.**
- **Where:** Admin portal `http://127.0.0.1:8080/reports`, signed in by hand as `dev-admin@payment-gateway.local`.
- **Do:** open the direct link; read the reporting workspace entry and its catalogue/studio/chrome sections.
- **Enter:** nothing.
- **See:** the reporting workspace with entries into the Report Catalog, Report Studio and **chrome** *(report header and footer design)*, plus migration/merchant-report views in the navigation; the catalogue lists published report definitions and the server-side PDF boundary is stated in the run card.
- **Meaning:** reports are drafted, verified and approved in this staff seat; the browser turns approved pages into print/PDF.
- **If not:** login redirect or 403 → missing report authorities; use `dev-admin` or a report reviewer role. Empty catalog → no published specs yet; the regulatory side lives under `/aml/reports` and `/aml/reporting-studio`.

**Strain: HIGH.** Report authoring is not a person-to-person handover. Frame: the **spec** is the tray passed author → verifier → approver → reader; the plate works, but the "seat" is a role on the report pipeline rather than a single desk.

---

## A11 — Operators, cases & monitoring (Monitor → Operator → Checker; Search desk)

**Handover & seats.** Background workers and the platform monitor (the night clerk) raise typed **operator cases** at the operator's desk; the operator acknowledges, investigates and resolves (some through a checker); source-clear auto-resolves when the condition clears; deadlines escalate. Global search is the operator's index drawer that only returns what the seat may see.

**Through your holes (Operator desk).** 7 `OperatorCaseKind` values (`UNKNOWN, HELD, CONFLICT, MISMATCH, LATE_SUCCESS, MANUAL_REVIEW, UNMATCHED_STATEMENT`); 64 code-owned case types in the taxonomy (e.g. `ATTEMPT_UNKNOWN`, `BACKUP_FAILED`, `ROUTE_HEALTH`, `CHECKPOINT_STALE`, `STATEMENT_MISSING`, `CASHOUT_SLA`, `AML_SLA_BREACH`), with confidentiality NORMAL/CONFIDENTIAL/AML and allowed actions; case refs `CASE-YYYY-#####`; states `OPEN/IN_PROGRESS/PENDING_CHECKER/RESOLVED`; priorities P1/P2/P3 with default SLAs 4/24/72 h; 8 resolution codes; append-only events/links; source-clear auto-resolution; deadlines worker 5 min; platform monitor checks every 60 s (backup, workers, checkpoint age, outbox age, KYB backlog, certs, Redis, stale UNKNOWN, refund, object storage, communication). Jobs/outbox dashboard; route health; metrics. Live: 1,178 cases (417 open etc., 747 P1), 2,847 shards behind 0, 28 failed notifications. Global search across merchants/attempts/cases etc., bounded 1–2 char recency window and Arabic FTS; results respect authorities.

**Solid plate.** "The Buyer and Shop see no operator cases at all; **why:** cases are internal operations work. An Operator cannot open an AML-confidential case or find it through operator cases (404 `OPERATOR_CASE_NOT_FOUND` / 403 `CASE_CONFIDENTIAL`); **why:** confidentiality overrides the operator desk. The monitor sees server state but speaks only through typed cases; **why:** it must never touch business records directly. Search returns only rows your seat's authorities allow; **why:** a search box must not become a side door around the wall."

**First action — open the operator case queue.**
- **Where:** Admin portal `http://127.0.0.1:8080/operator-cases`, signed in by hand as `dev-admin@payment-gateway.local`.
- **Do:** open the direct link; read the case list and open one case.
- **Enter:** nothing.
- **See:** a typed case queue with references like `CASE-2026-…`, case-type chips (e.g. `ATTEMPT_UNKNOWN`, `BACKUP_FAILED`, `ROUTE_HEALTH`), priority P1/P2/P3, state chips and SLA/age hints; opening a case shows its timeline, subject links and allowed actions (acknowledge/resolve) where permitted.
- **Meaning:** every operational alarm becomes one written ticket at this desk and cannot vanish silently.
- **If not:** 403 → missing `case:read`; an AML-confidential case shows not found or refused for a non-compliance account — that is correct (use `dev-admin` to see only non-AML cases via operator-cases; confidential cases appear only in the compliance AML queue).

**Strain: LOW–MEDIUM.** Typed cases fit the desk well; global search is a side drawer, marked as such.

---

## A12 — Fake Rails emulator & Sandbox execution plane (Tester/Bank desk → Sandbox Shop & Buyer; Live wall)

**Handover & seats.** The **Tester/Bank** at the Fake Rails portal sets scenarios and drives bank actions; the **Sandbox Shop** and **Sandbox Buyer** sit in the Sandbox copy of the Merchant/Checkout portals (`sbx_` links, test badge, Sandbox inspector); everything is written to the Sandbox database and Fake Rails Sandbox namespace. **Live** customers and staff cannot see Sandbox rows, and Sandbox cannot see Live rows.

**Through your holes (Tester & Sandbox desks).** Sandbox plane: separate core process (4005) and separate database `payment_gateway_sandbox`, plane fence `system_execution_plane = SANDBOX`, separate vault paths/KEKs. Sandbox routes: 30 merchant, 24 admin, 14 fake-rails proxy — overview/studio summaries, seed-demo, seed-history, reset, wallet balance/status/simulate-cashout, refund, simulate/resolve dispute, webhook test-ping, reconciliation import, Fake Rails accounts/clearing/scenarios/transactions/webhooks/statements, global reset. UI: merchant `/portal/sandbox/*` (26 routes) + Live-mirror aliases; admin `/sandbox/*` (39 routes) + mirror. `seed sandbox-providers` provisions 20 emulated provider families on the Sandbox plane only, credentials sealed in the Vault; `seed testing-live-providers` is explicit opt-in for the attested testing-server Live plane. Fake Rails: 20 provider families, 5 **chaos presets** (`healthy, clean, flaky, timeout_on_confirm, outage`), 10 **failure modes** (insufficient funds, limit exceeded, wrong OTP, HTTP 500, timeout hang, socket reset, malformed 200, HTTP 429, rounding mismatch, conflicting webhook), magic inputs for deterministic faults (e.g. insufficient-funds code `999999`, phone suffix `9901`), accounts/holds/movements/clearing/statements/webhooks/refunds; live snapshot 202 accounts (202 Sandbox), 20 scenarios, 20 clearing pools. Provider policy: production Live only official production; testing-server Live allows emulated providers; official sandbox on Live is switched off (`allow_official_sandbox_on_live = false`). Known limits: Sandbox dispute simulator `WON|LOST` notes only, no evidence upload; partial-refund unsupported on some Sandbox paths (`PARTIAL_REFUND_NOT_SUPPORTED`); external official-provider certification not verified.

**Solid plate.** "Sandbox customers and staff cannot see Live rows, and Live cannot see Sandbox links/attempts in its normal lists; **why:** experiment money must never mix with Live books — the plane fence refuses a mismatched database/flag. The Buyer cannot see the bank's scenario knobs; **why:** the buyer only sees a pay page with a Sandbox test badge and the Sandbox inspector, not the test harness. The Bank cannot see the gateway's ledger; **why:** the pretend bank only keeps its own rail transactions. Real official providers cannot be emulated on a production Live plane; **why:** provider policy refuses it."

**First action — open the Sandbox overview as an admin.**
- **Where:** Admin portal `http://127.0.0.1:8080/sandbox/overview`, signed in by hand as `dev-admin@payment-gateway.local`.
- **Do:** open the direct link; read the Sandbox counts and status.
- **Enter:** nothing.
- **See:** the Sandbox overview showing `plane: SANDBOX` with Sandbox counts (wallets, applications, links, attempts), Fake Rails health/ok and the **Seed demo workspace** action (the button you will use in Case A).
- **Meaning:** this is the safe practice copy of the gateway, visibly separate from Live.
- **If not:** no Sandbox menu → `sandboxEnabled` false in the runtime config; 403 → missing `sandbox:read`; Sandbox counts empty before seeding → use Case A preparation A-P1.

**Strain: LOW.** Fake Rails and Sandbox are natural tester/player seats.

---

## A13 — Object storage, backup & disaster recovery (Uploader → Vault keeper → Backup operator → Restore drill)

**Handover & seats.** The **Uploader** (shop or reviewer) hands evidence bytes to the **Vault keeper** (object-storage daemon), which seals and records them; the **Backup operator** backs up the database plus the vault's active manifest; the **Restore drill** brings a scratch copy back and hands a verification report to the operator. These are back-room desks; no buyer or shop sits here.

**Through your holes (Storage/Backup operator desk).** Object vault (`object-storage-daemon-rs`, mTLS 4095): `pgos1`/`pgos2` sealed blobs, per-plane KEK, plane ACLs; 9 namespaces (`KYB_DOCUMENTS, RECON_STATEMENTS, REGULATORY_REPORTS, REPORT_STUDIO_ASSETS, MERCHANT_STATEMENTS, DISPUTE_EVIDENCE, AML_CASE_ATTACHMENTS, SYSTEM_BRAND_ASSETS, BACKUP_ARTIFACTS`); statuses `STAGING/QUARANTINE_PENDING_AV/QUARANTINE_REJECTED/ACTIVE/PURGED`; app-level states `ACTIVE` etc.; locks, retention, legal hold; `ObjectStorageMaintenanceWorker` 60 s (GC/quarantine/scrub/trash/orphan sweep; orphan sweep disabled when Sandbox shares the vault). Backup daemon (`backup-daemon-rs`, mTLS 4090): `pg-native` engine, full/delta/WAL archive, PGBKv3 chunked encrypted envelope (PGBKv2 readable), catalog, policy, jobs, restore drills, object-storage manifest/escrow `restore-objects`, `wal-fetch` helper. Live: 608 ACTIVE objects, KEK v1, 0 quarantine/scrub errors, backup healthy, `pg-native`, WAL lag 0, last full backup + drill PASSED on 2026-12-20. **Known failure taught honestly:** latest scheduled delta failed with `delta backup needs summarize_wal = on` because PostgreSQL `summarize_wal` is off; the backup monitor raises a case; the fix is an operator setting `summarize_wal = on` (it is not automatically provisioned). Cross-host DR and two-host drills are NOT VERIFIED.

**Solid plate.** "The Shop and Buyer cannot see vault paths, keys or other merchants' objects; **why:** evidence files are encrypted, plane-scoped and private to their owners and staff. The Vault keeper cannot read plaintext or decrypt for a caller from the wrong plane; **why:** KEKs are per plane and the daemon only checks seals/ACLs. The Backup operator sees summaries, catalog and drill results, not raw blobs or KEK private material; **why:** backup control is not decryption authority. The restore drill runs in a scratch database and never writes to the Live archive; **why:** a drill proves recovery without endangering production."

**First action — open the backup overview.**
- **Where:** Admin portal `http://127.0.0.1:8080/system/backups`, signed in by hand as `dev-admin@payment-gateway.local`.
- **Do:** open the direct link; read the overview and the recent runs/drills.
- **Enter:** nothing.
- **See:** backup overview with engine `pg-native`, targets (local repo etc.), WAL archive lag, recent runs and restore drills; failed scheduled delta runs may be listed with the `summarize_wal = on` message; a policy/drill action area is shown.
- **Meaning:** this desk proves the data can be restored, not just copied; failure is surfaced rather than hidden.
- **If not:** login redirect or 403 → missing `system:storage:read`/admin authority; backup daemon unreachable → overview reports it unhealthy with a cause; use `dev-admin` on the test server.

**Strain: HIGH.** Vault and WAL internals are machine-to-machine. Mitigation: the seats are back-room roles; the storage/backup first action is read-only; details live in folds; the honest `summarize_wal` failure is taught as a case at the operator desk.

---

## A14 — Evolution: dynamic config, workers, flags, policies & events (Gateway admin proposer → Checker → Runtime worker/User; Merchant developer events)

**Handover & seats.** A gateway engineer proposes a config value, feature flag, worker control or policy; approval executes it; the change is handed to the running **machine** (workers/users feel it); the merchant developer receives events through the external events/OpenAPI surface. The buyer/shop never see the control panel; they only feel the resulting behaviour.

**Through your holes (Gateway/security admin desk).** Admin platform settings workspace (`/settings/platform`) holds Evolution config/flag/policy tabs; Jobs & Outbox (`/system/jobs-outbox`) holds runtime worker controls and Sandbox Sync. `config/v1/definitions|values|history|rollback`; governed key changes require `CONFIG_DEFINITION_OVERRIDE` approval. Feature flags (`GET/PUT /feature-flags/:key`) evaluate `rules_json`; worker controls expose enabled, interval, batch, concurrency, `dry_run`, `paused_until`, version (`WORKER_CONTROL` approval); policies cover calendar + retry/SLA. Built-in defaults lazily seeded on first read (`ensure_evolution_seeded`; live at snapshot 0 rows until first use). Sandbox sync `POST /internal/admin/sandbox/sync` allowlists reference/catalog tables, blocks PII/ledger, validates LIVE→SANDBOX, streams COPY into staging and upserts, writes `sandbox_sync_audits`, bumps `live_sync_revision`. Events: checkout SSE ring buffer with `Last-Event-ID` replay; merchant external `/events`, `/events/schema`, `/openapi.json`; webhook delivery attempts.

**Solid plate.** "The Buyer, Shop and Bank cannot see feature flags, worker controls, retry policies or config definitions; **why:** runtime tuning is gateway-internal; users only see its effect. A governed config change cannot be applied by a single person; **why:** the approval subject holds it until a checker executes. Sandbox sync never carries PII or ledger tables; **why:** reference data only crosses planes, so private rows cannot leak into the practice copy. The merchant developer sees only its own events; **why:** tenant isolation."

**First action — open the platform settings workspace.**
- **Where:** Admin portal `http://127.0.0.1:8080/settings/platform`, signed in by hand as `dev-admin@payment-gateway.local`.
- **Do:** open the direct link; read the settings workspace and its tabs/sections (including the Evolution config/flags/policies views).
- **Enter:** nothing.
- **See:** the Platform Settings workspace with settings entries and the Evolution-related tabs; some live values/sections are lazily seeded, so they may appear as empty/default on first visit until read.
- **Meaning:** runtime controls are changed through approvals from this staff desk, not hidden in code.
- **If not:** login redirect or 403 → missing `settings:read`; tabs absent → your role lacks `security:write`/config authority; use `dev-admin`.

**Strain: MEDIUM–HIGH.** Config changes are handed to a machine, not a person. Framed as "the proposer hands the change to the worker/user who feels it"; keep it to one action and folds.

---

## A15 — Security, identity, access & sessions (Inviter → Invitee/User → Edge → Core; Token holder → External API)

**Handover & seats.** An **admin inviter** sends an invitation; the **invitee** accepts and sets a password; a **checker** activates; the user then carries a **session** to the edge, which the core re-checks on every request; a merchant system carries an **API token** only to `/internal/merchant/external/*`. The server guard is the last desk that never trusts the previous one.

**Through your holes (Security/User admin desk).** 7 staff roles (`GATEWAY_ADMIN, SECURITY_ADMIN, FINANCE, COMPLIANCE, MLRO, OPERATOR, SUPPORT`) with maker/checker flags (GATEWAY_ADMIN and OPERATOR maker-only; SECURITY_ADMIN maker+checker; FINANCE, COMPLIANCE, MLRO checker-only; SUPPORT neither); 58 authorities in 11 groups plus `*`; custom `access_roles`/`user_access_roles` (7 roles, 82 role-authority rows live); 3 merchant roles (`MERCHANT_ADMIN, MERCHANT_STAFF, MERCHANT_CASHIER`), 17 merchant authorities, privileged ones only for MERCHANT_ADMIN with `merchant:write`. Sessions: Ed25519 (EdDSA) v2 signing with key id, dual-accept HS256 cutover, `/internal/auth/jwks.json`, `/internal/auth/introspect`, refresh-token families with reuse detection, session revocations, MFA guard `403 MFA_REQUIRED` for MFA-required users and sensitive merchant routes, cookie mode CSRF token `x-pg-csrf` (static markers rejected). API tokens: v1 `pg_live_…`/`pg_test_…` with 3 scopes; v2 `pg_<plane>_<publicId>_<secret>` HMAC with 7 scopes (`link:write, link:read, payment:read, payment:write, event:read, webhook:manage, report:read`); IP allowlist `access_token_ips`; only external merchant routes are token-reachable. mTLS internal peer CN/SAN checks; KMS master key + Vault v2 bound AAD; credentials sealed; PAN/CVV rejection and log redaction; rate limiters (Redis sliding/fixed windows, login/MFA throttles, edge limits); RLS roles/policies exist (core runtime login `BYPASSRLS` with explicit merchant filters, GAP-092); `POST /internal/admin/audit/client-export` audited.

**Solid plate.** "No desk can see another user's password, secret or session token; **why:** secrets are hashed/sealed and never returned. The edge checks the session shape and coarse authority, but the core re-checks every authority and role; **why:** advisory edge checks are not a trust boundary. An API token cannot call staff routes and only reaches `/internal/merchant/external/*`; **why:** tokens are scoped to public merchant API surface. A custom role or invited user cannot grant itself more authority; **why:** `role:assign` and approval flows gate escalation."

**First action — open the users desk as an admin.**
- **Where:** Admin portal `http://127.0.0.1:8080/users`, signed in by hand as `dev-admin@payment-gateway.local`.
- **Do:** open the direct link; read the staff list with statuses and roles.
- **Enter:** nothing.
- **See:** the staff users table with names/emails, statuses (`ACTIVE`, `INVITED`, `SUSPENDED`, `DISABLED`), roles and authority hints; `dev-admin@payment-gateway.local` (COMPLIANCE), `uat.operator@pg.dev` (OPERATOR) and invited baseline accounts appear here, with an action into each user.
- **Meaning:** seat access is granted and reviewed at this desk; each row is one person's stencil set.
- **If not:** login redirect or 403 → missing `user:read`; account missing → create via the invitation flow or the server admin CLI per B-P2.

**Strain: MEDIUM.** Identity is a handover (inviter → invitee → session → edge → core), but it is less tangible than a shop counter; the plate carries the least-privilege point.

---

## A16 — Communication & external integrations (User → Gateway sender → Maildev inbox; Merchant developer webhook receiver)

**Handover & seats.** A user (merchant registering, signing in, resetting a password, or a merchant receiving a notice) hands a message request to the **gateway's notification worker**; the worker sends email through SMTP — caught by **Maildev** on this test server — and (elsewhere) SMS via a signed webhook; the message lands in the recipient's inbox as a **notification**. Merchant outbound webhooks hand events to the **merchant developer's** HTTPS endpoint. SMS and Google sign-in are switched off locally.

**Through your holes (Recipient + Gateway comms desk).** Email transport SMTP (host/port/security/TLS/STARTTLS/NONE, timeout), 62 templates live, queued `notifications` (live 4,470: delivered 2,663, suppressed 1,760, failed 28, sent 19), delivered by the 5 s outbox-notification worker, retries/suppression; SMS signed webhook transport with `SmsMode OFF/AUTH_ONLY/CRITICAL_ONLY/ALL` (default CRITICAL_ONLY; disabled locally because `webhookUrl`/`webhookSecret` are missing); templates bilingual EN/AR, classes `PUBLIC/MERCHANT/INTERNAL`, no-tipping-off guard; `communication.*` settings encrypted; auth maintenance/communication status gates sign-in (C-56). Merchant outbound webhooks: `merchant_webhook_endpoints`/deliveries/attempts, Standard Webhooks signing (current + previous secret during rotation), pinned public egress/no redirects, retry backoff, disable after failures, worker every 2 s; live 0 endpoints/deliveries. Google OAuth is implemented (`google/start`, `google/callback`, `google/exchange`) but live disabled (`GOOGLE_AUTH_ENABLED=false`). Gateway egress: mTLS client cert, 10 auth methods, token cache, 2 MiB cap, pinned DNS/allowlist, Fake Rails scoped headers. Maildev: SMTP 1025, inbox HTTP 1080, in-memory; Phase 0 snapshot had 18 messages including the invitation to `uat.operator@pg.dev`.

**Solid plate.** "The Buyer never sees the merchant's sign-in codes or reset emails; **why:** the email goes to the account's registered address only, and the buyer has no staff/merchant mailbox. The gateway cannot read the merchant's password or the Maildev inbox owner's other mail; **why:** SMTP handover carries only a generated code/notice, and Maildev is a local test sink, not a real mailbox. The merchant developer receives only events for its own account, signed; **why:** webhooks are merchant-scoped and signed so a forged call cannot be mistaken for ours. No AML/confidential markers may appear in merchant or customer messages; **why:** the no-tipping-off guard filters them."

**First action — open the Maildev test inbox.**
- **Where:** Browser on the test server, `http://127.0.0.1:1080/` (Maildev inbox; loopback only, no sign-in). Also reachable behind UAT basic auth at `http://127.0.0.1:8448/mail/`.
- **Do:** open the address; read the message list and open one message.
- **Enter:** nothing.
- **See:** the "Local mail sink" page listing captured test messages with recipients, subjects and bodies (Phase 0 snapshot: 18 messages, including the invitation to `uat.operator@pg.dev` and sign-in codes).
- **Meaning:** on this test server the whole email handover can be watched from the receiving desk; you still sign in yourself with the code from the inbox.
- **If not:** no messages → the Maildev mail sink service is not running or the SMTP port 1025 is not reached; check the communication test-email in Admin → settings/platform test action. `https://127.0.0.1:8447/ready` is not the health check (see A01/Case A); Maildev health is its web page.

**Strain: MEDIUM.** The second hand is sometimes a machine inbox; Maildev makes the receiving desk real and visible.

---

## A17 — Portal surfaces (Admin, Merchant, Checkout, Fake Rails: four desks, one furniture kit)

**Handover & seats.** Each portal is one seat's desk top built from the same shared furniture (tokens, components, tables, dialogs, forms). What is on one desk is absent from the others: there is no buyer control in the Admin desk, no other-shop list in the Merchant desk, no staff menu in the Checkout desk, no Live data in the Fake Rails bank desk.

**Through your holes.** Shared `@pg/ui` package (`packages/ui`) consumed by all four Vue 3.6 Vapor portals via the `@pg/ui` alias; shared tokens, provider, buttons, tables, filters, autocomplete, date inputs, dialogs, drawers, alerts, metric strip, toasts; governance gates (`ui:audit`, `ui:icons:check`, `ui:typecheck`, `ui:test`). Route counts from the truth pack: Admin 119 path entries (36 top-level groups; 39 Sandbox + 6 report pages + Guide/Academy/settings/system etc.), Merchant 58 (public landing/auth/verify/reset, `/portal/*`, 26 sandbox), Checkout 5 (`/pay/:linkKey`, `/pay/status`, `/verify/certificate/:publicId`, `/`, catch-all), Fake Rails 18 (`/login`, `/dashboard`, `/providers`, `/providers/:code`, `/merchants`, `/transactions`, `/accounts`, `/scenarios`, `/chaos-matrix`, `/webhooks`, `/statements`, `/diagnostics`, `/help`, hosted frames). Live: all four portals return 200 with expected titles; UAT and Maildev 200.

**Solid plate.** "The Checkout desk cannot see Admin or Merchant screens and has no sign-in; **why:** the payer only gets the pay page. The Merchant desk cannot see other merchants, staff routes or confidential AML; **why:** it is scoped to one shop and one audience. The Fake Rails desk is a tester tool and never contains Live customer money; **why:** the emulator is test-only. The Admin desk sees every staff screen but each is still gated by the signed-in role; **why:** the menu is not the authority."

**First action — open the Admin dashboard and notice the desk furniture.**
- **Where:** Admin portal `http://127.0.0.1:8080/dashboard`, signed in by hand as `dev-admin@payment-gateway.local`.
- **Do:** open the direct link; look at the top bar, left navigation and dashboard tiles.
- **Enter:** nothing.
- **See:** the Admin dashboard with the shared header/navigation/drawer and metric tiles (attempts/success rate, gross volume, queues), with the same component family you will meet in the Merchant, Checkout and Fake Rails portals.
- **Meaning:** all four desks share one visual language, so learning one portal's controls transfers to the others; only the drawers behind each desk differ.
- **If not:** login redirect → sign in; missing tiles → filters or seed; a 500 on one widget does not blank the page — read the failing tile's message and record it.

**Strain: MEDIUM.** Portals are UI surfaces, not a person handover; the seat idea survives by treating each portal as one desk's top.

---

## A18 — Guide, Academy, Companion, UAT Studio & engineering tooling (Trainer → Learner → Verifier; Engineer → Gates; this UAT)

**Handover & seats.** The **Trainer/author** writes the Guide and Academy; the **Learner** studies, takes exams and earns a certificate; the **Verifier** (anyone with the opaque public id) checks the certificate at the Checkout portal; the **Companion** carries the same content offline; **UAT Studio** (this text) carries the tester through the cases; **engineering tooling** (`pgctl`, `pg-bench`, Rust tests, gates) passes the stack before any desk opens. These are support desks: they never move money.

**Through your holes.** **Guide**: 15 books, 148 articles (EN + AR), 173 glossary terms, 27 safeguard cards (123 checklist items), 36 situations, 8 reading paths, 75 quick answers, 3 data blocks, 33 context-map screens, 19 error codes, 140 edge cases; in-app search, context help drawer, reference popovers. **Academy**: 8 tracks, 12 modules, 58 lessons, 116 lesson checks, 242 exam-pool questions (49 critical), 18 labs, 104 lab tasks, 8 exams, 13 drills, 7 pages; server-graded exams, cooldown, certificates with opaque public IDs verifiable at `/api/v1/verify/certificate/:publicId` (no user UUID in the URL). **Companion app**: offline Android snapshot bundle 2,499,791 bytes, schema 1, same counts, search/progress/labs/simulator/practice exam; content check/typecheck/tests/build gates. **UAT Studio / Data Lab**: this app; Data Lab actions are being rebuilt in Phase 4 (the old deployed Data Lab live actions all fail — no server-side credentials/tooling, wrong old routes/presets; see truth pack). **Provider contracts**: 20 manifests, 321 generated files under `docs/providers` (20 provider docs, bilingual help guides for sandbox rails added). **Tooling**: `pgctl` deploy/verify/state/sandbox/backup ops, `pg-bench` load/capacity, Rust workspace tests (944 source files, 820 test-bearing), golden vectors manifest, route inventory, schema snapshot/codegen/check-SQL-objects, migrate lint, routes check, project-design build/check, UI audit gates. **Honest limits**: server PDF not configured (`SERVER_PDF_NOT_CONFIGURED`), XLSX statement parser unavailable, provisional regulatory schemas cannot file, Sandbox dispute notes-only, external official-provider/attested testing-server certification and two-host DR/backup drills not verified.

**Solid plate.** "The Learner sees only their own progress, exam attempts and certificates; **why:** progress is per user and server-graded results are not trusted from the client. The Verifier sees only an opaque certificate public id and validity state, never the holder's user id or email; **why:** verification must not leak personal data. The Guide/Academy/Companion content is a snapshot, not a control panel; **why:** learning material never changes runtime state. The old Data Lab's dry-run successes were fake (`ok:true` while nothing ran); this UAT's rule is the opposite: **no fake pass**, Data Lab actions that are not built say 'Not working yet — built in Phase 4'. Engineering gates run on scratch/CI state and never move payments."

**First action — open the Admin Guide.**
- **Where:** Admin portal `http://127.0.0.1:8080/guide`, signed in by hand as `dev-admin@payment-gateway.local`.
- **Do:** open the direct link; read the Guide entry page and open one article or search for a term.
- **Enter:** optionally type a term such as `UNKNOWN` in the Guide search.
- **See:** the searchable Guide with books/articles, glossary and safeguard cards; Academy is one navigation item away (`/academy`), and the same content is what the Companion snapshot carries offline.
- **Meaning:** learning material sits beside the desks and explains the same terms the UAT uses; it changes nothing in the system.
- **If not:** login redirect or 403 → sign in as `dev-admin`; empty search → try a broader word from the navigation; the Guide is static content, so a missing article means the generated bundle does not include it.

**Strain: HIGH.** Training/tooling has no counterpart in a payment handover. Mitigation: treat trainer → learner → verifier as the one real handover (certificate verification), keep UAT/tooling as support desks, and state the strain plainly.

---

## Coverage map — every capability C-01..C-64

Each row: capability (plain words), the area that teaches it, and the seat-handover/plate angle used. No row is blank.

| ID | Capability (short) | Area | How L3 teaches it (seat handover · what cannot be seen · why) |
|---|---|---|---|
| C-01 | Boot refuses wrong schema/plane; health exposes release/leader/workers | A01 | Deployer reads health; Buyer/Shop/Bank see no machine room — release/schema/cert details are back-room only. |
| C-02 | Deploy/provision topology: 10 services, nginx, TLS/mTLS, firewall, state backup/verify | A01 | Deployer hands a verified release + health report to staff; desk users never see ports, certs or firewall rules. |
| C-03 | Provider catalog: 20 emulated providers, gateways/versions/credentials/rails/routes; provider policy | A02 | Gateway admin configures; Buyer receives only rail names — credentials/flows are hidden from the pay page. |
| C-04 | Route visibility: whitelists, ranking, health/breaker, limits/daily caps, maintenance, exclusions | A02 | Buyer sees visible rails only; exclusion reasons and health scores stay at the gateway desk; Bank sees one rail. |
| C-05 | Merchant self-signup email/Google, verification, password reset/change, MFA codes | A03 / A16 | Merchant signs up, gateway inbox (Maildev) holds the code, Buyer sees nothing of the shop's account. |
| C-06 | Staff invitation + accept + maker-checker activation; single open approval per subject | A15 / A08 | Admin invites; invitee accepts and sets password; a different checker activates; maker cannot activate alone. |
| C-07 | Roles/authorities catalogue (7 staff roles, 58 authorities, merchant roles) and enforcement | A15 / A09 | Each seat's stencil is its authorities; operator refused AML, buyer/shop blocked from staff desks. |
| C-08 | Join request lifecycle + admin assistance + four-eyes + SLA | A03 | Shop submits application; reviewer/checker decides; buyer sees only shop name. |
| C-09 | KYB documents upload/scan/quarantine, beneficial owners, revalidation, KYB approval | A03 / A13 | Shop uploads docs into vault; scan quarantines infected; reviewer sees clean docs; buyer sees none. |
| C-10 | Wallet/application creation and scoping; account status gates payment intake | A04 | Shop creates/scopes wallet & app; Buyer sees shop only; BLOCKED/SUSPENDED status refuses payment at the guard. |
| C-11 | Payment link create/cancel/QR/attempts; key/env/amount/fee bearer/whitelist/expiry | A04 | Shop creates link and hands key to Buyer; Buyer sees one link state, not the shop's other links or whitelist. |
| C-12 | Checkout pay summary: visible rails, fields, fee breakdown, test-mode/inspector flags | A04 | Buyer sees the summary; internal routing and commission stay hidden on the gateway/shop side. |
| C-13 | Guard pipeline before money moves: statuses, self-payment, screening, velocity, AML, slot | A04 | Guard runs between Buyer and Bank; Buyer gets a clear refusal without internal watchlist/AML details. |
| C-14 | Initiate/confirm/resend/cancel/capture/settlement-fetch and OTP retry/lockout | A04 | Buyer holds OTP; Shop never sees it; Bank validates; Oper. sees outcome only. |
| C-15 | Payment state machine (14 states) and illegal-transition/terminal refusals | A05 | Each seat sees its own label (Buyer public, Operator full, Bank own tx); transition table is operator-side. |
| C-16 | Timeout/ambiguous money step → UNKNOWN; never auto-retry; stale poll escalation; expiry | A05 | Case A: Buyer sees `UNKNOWN` not guessed; Operator sees case; Bank holds its tx; reason on the plate. |
| C-17 | Resolve UNKNOWN by verified inquiry (return/status/client-event/staff inquire) and late success/suspense | A05 | Case A: Buyer triggers inquiry; Bank's approval surfaces only when asked; suspense handled at finance desk. |
| C-18 | Idempotency and single-charge: duplicate initiate/confirm, attempt groups, single finalize | A05 | Case A: Buyer replays same request; Finance books still show 1 entry — buyer cannot see books, finance cannot rewrite. |
| C-19 | Checkout status page and return redirect behavior | A04 / A05 | Buyer's status desk gets a receipt; dead `localhost:5103` redirect shown as blocked deploy defect with fix. |
| C-20 | POS terminals/screens, screen stream and cashier cancel | A04 | Shop's counter desk starts/cancels a screen; payer sees the small screen; buyer cannot see terminal admin. |
| C-21 | Double-entry ledger: balanced journal entry/line, Decimal only, append-only triggers | A06 | Finance sees balanced whole; Buyer receipt, Shop wallet line; nobody can edit/delete; Bank outside. |
| C-22 | Per-shard balances/sequences, checkpoints, invariant check, shard auto-repair | A06 | Finance/engineering fold sees shard mechanics; no desk can rewrite balances; invariant reads read-only. |
| C-23 | Commission profiles/tiers, fee bearer/surcharge, platform income, commission netting | A06 | Shop sees net + fee; Finance sees fee income lines; Buyer sees total/surcharge if payer bears; internal tiers hidden. |
| C-24 | Cash-out request/review/payout state and treasury legs in wallet currency | A07 | Shop requests; Finance/checker approves; shop cannot self-approve; buyer never sees it. |
| C-25 | Refunds (full/partial) and adjustments with proportional commission split, approvals | A07 | Buyer sees refund; shop sees adjustment/request; Finance posts/proportional split; checker second person required. |
| C-26 | Disputes/chargebacks: intake, evidence/attachments, deadlines, reserve posting, sandbox simulator | A07 | Merchant submits evidence; Finance sees reserve posting; Buyer only outcome; Sandbox simulator notes-only. |
| C-27 | Reconciliation: statement sources/schedules, CSV/MT940/CAMT.053 upload, matches; XLSX unavailable | A07 | Bank statement arrives at Finance desk; Shop never sees statement file; CSV/MT940/CAMT.053 only; XLSX refused. |
| C-28 | Approval workflow: 33 subjects, maker≠checker, one open request, expiry/emergency, dispatch | A08 | Maker and checker are different seats; maker cannot approve own; one open slip per record; expiry visible. |
| C-29 | Audit log append-only + outbox shipper + daily signed chain anchor; client export audited | A08 | Audit desk reads; no one edits; buyer/shop/bank never see audit rows; export audited. |
| C-30 | Checklist/confirmation/safeguard requirements on sensitive actions and exports | A08 | Maker confirms checklist in own seat; it is not a second person; checker sees proposal context. |
| C-31 | AML rules (7 types), holds, case creation, screening/dispositions, daily monitoring | A09 | Compliance sees rules/cases; Merchant gets only `AML_HOLD`; Operator refused; Buyer sees nothing. |
| C-32 | Confidential AML access gate + operator-case hiding + no-tipping-off | A09 | Case B: operator 403, merchant 401/404 and no keys; plate says why each wall exists. |
| C-33 | AML case lifecycle propose/release/void with approvals, evidence upload, list/detail (detail 500 fix) | A09 | Compliance list sees case; detail blocked with known `ref_type` fix; release/void needs approval; hub-fix tracked. |
| C-34 | Incidents lifecycle/timeline/responders/actions/communications + report generation | A09 | Incident desk is compliance/staff only; buyer/shop/merchant see nothing; report generated at staff seat. |
| C-35 | Regulatory reporting: rules→drafts; provisional schema gate; XML/XLSX/DOCX outputs; adapters+approval | A10 | Compliance drafts; provisional schema blocks filing; adapter submission needs approval; merchant hidden. |
| C-36 | Dynamic report engine SDK: spec verify/read-only execute/transforms/transcripts/chrome/merchant scope/PII | A10 | Spec travels author→verifier→approver→reader; executor read-only; merchant scope enforced; PII/confidential excluded. |
| C-37 | Report preview/print in browser (Paged.js) and truthful SERVER_PDF 501 boundary | A10 | Reader prints from browser preview; server PDF boundary stated; no fake server PDF pass. |
| C-38 | Operator cases: typed catalogue, ref, events/links, resolve/ack, source-clear, AML hiding | A11 | Monitor raises ticket at operator desk; operator resolves; AML-confidential hidden (404/403); buyer/shop see none. |
| C-39 | Background workers (30) started with core: outbox, poll, inbox, expiry, ledger, webhooks, monitors | A11 / A01 | Workers are the night clerk handing cases to the operator desk; desk users never see loops; Jobs & Outbox shows fleet. |
| C-40 | Platform monitor & deadline worker: keyed cases, SLA timers, emergency ratification/lapse | A11 | Monitor creates one keyed case per condition; operator works it; SLA clocks run at the desk. |
| C-41 | Fake Rails emulator: 20 families, 5 presets, 10 failure modes, accounts/holds/refunds/clearing | A12 | Tester/bank seat sets the fault; Sandbox buyer/shop feel it; Live wall keeps real books separate. |
| C-42 | Sandbox plane isolation: separate DB/core, `sbx_` links, plane fence, seed-demo/history/reset, mirror | A12 | Sandbox desks see only Sandbox; Live lists never show `sbx_`; fence refuses wrong plane; mirror is explicit. |
| C-43 | Sandbox providers vs official-provider policy/attestation; no official sandbox on Live by default | A12 | Tester sees emulated providers; official sandbox flag off on Live; policy refuses prohibited pairs. |
| C-44 | Object storage vault: mTLS, pgos1/pgos2, per-plane KEK, namespaces, locks/hold/quarantine/GC | A13 | Uploader hands file to vault; vault seals under plane KEK; buyer/shop never see path/key; legal hold locks. |
| C-45 | Backup daemon pg-native: full/delta/WAL, PGBKv3, catalog, policy, drills, object manifest | A13 | Backup operator sees summaries/drills, not raw blobs/KEK; restore drill verifies in scratch; delta summarize_wal failure taught. |
| C-46 | Health/monitoring/observability: route health samples, metrics, logs redaction, jobs/outbox | A11 | Operator sees health and cases; Buyer sees hidden rail or refusal without internal scores; secrets redacted in logs. |
| C-47 | Evolution v2 config/flags/worker controls/policies with approvals, SSE replay, events/OpenAPI | A14 | Proposer hands change to checker then machine; users feel behaviour only; merchant dev sees own events. |
| C-48 | Sessions/security: Ed25519 v2 + dual verify, refresh families/revocation, MFA guard, CSRF, rate limits | A15 | User holds session; edge checks shape; core re-checks; nobody sees another's token/secret. |
| C-49 | API tokens v1/v2 with scopes/IP allowlist, external boundary, webhooks delivery/retries/signing | A15 / A16 | Token carried only to external API; staff desks refuse it; webhook signed to merchant endpoint; Live 0 endpoints. |
| C-50 | Communication: SMTP email, SMS webhook policy, encrypted settings, templates/outbox/Maildev | A16 | Sender desk→Maildev inbox; user reads own code; SMS disabled; no AML tips; buyer never sees merchant mail. |
| C-51 | Secrets/KMS: Vault v2 bound AAD, pgos KEK, credentials sealed, PAN/CVV rejection and redaction | A15 / A13 | Secrets never shown at any desk; vault seals; logs redact PAN/CVV; deployer cannot read business secrets. |
| C-52 | Global search with bounded 1–2 char recency and Arabic FTS | A11 | Operator's index drawer returns only rows the seat may see; a missing result is not proof of absence across walls. |
| C-53 | Guide/Academy content/search/context help/safeguards; lessons/labs/exams/certificates; Companion | A18 | Trainer→learner→verifier; verifier sees only opaque certificate id/status; Companion offline copy; no state change. |
| C-54 | Portals UX and design system: Admin/Merchant/Checkout/Fake Rails routes, shared tokens/components | A17 | Four desks share one furniture kit; each portal keeps only its seat's drawers; cross-portal screens absent. |
| C-55 | Sandbox inspector/test-mode UX in checkout and provider badges/test notice | A12 / A17 | Sandbox buyer sees test badge/inspector; Live buyer never sees Sandbox inspector; bank tester doesn't see pay page. |
| C-56 | Auth maintenance/communication status gating on merchant/admin login | A16 | Maintenance/comms desk can stop sign-in; user sees maintenance screen; no fake login; reason on screen. |
| C-57 | Failure path: bank timeout → UNKNOWN → approve → inquiry → SUCCEEDED → replay no double charge (Case A) | A05 / A12 | Case A itself: Shop→Buyer→Operator→Bank→Buyer→Finance; each seat's plate hides the next answer. |
| C-58 | Failure path: confidential AML hidden from wrong role and merchant owner (Case B) | A09 / A15 | Case B itself: Compliance sees; Operator 403; Merchant only AML_HOLD; wall check confirms flag. |
| C-59 | Failure path: guard refusals (velocity, screening, AML, limits, frozen merchant/wallet) clear reason, no attempt | A04 / A05 | Buyer gets a plain refusal; Shop sees no junk order; no ledger entry; internal rule thresholds stay hidden. |
| C-60 | Failure path: statement mismatch/ambiguity, late success, suspense settlement, breaker open exclusion | A05 / A07 | Each lands at operator/finance desk as a case/journal; buyer/shop see only outcome or unavailable rail; reason hidden. |
| C-61 | Failure path: backup/drill failure raises case; restore drill checks ledger/audit/object parity | A13 | Backup operator sees failed run/case (e.g. summarize_wal off); drill reports parity; buyer/shop see nothing. |
| C-62 | Testing/verification gates: schema snapshot/codegen/SQL-only, migrate lint, routes check, golden, project-design | A18 / A01 | Engineer desk runs gates before desks open; they run read-only/scratch and never move money; no user-facing fake pass. |
| C-63 | Honest documented limits: XLSX unavailable, server PDF 501, provisional schemas, sandbox disputes notes-only, external labs | A10 / A18 | Each limit is stated where it would be met and shown as BLOCKED/limit card — never hidden or simulated as working. |
| C-64 | R8 removal of TypeScript-to-Rust migration parity UI/scripts/docs/tests; keep real money parity | A18 | Taught by absence: this UAT and its steps contain no migration-parity screens or parity tab; only real money/backup/storage invariants remain (C-21, C-22, C-45). |

---

## Whole-system strain summary

| Area | Strain | Why / mitigation |
|---|---|---|
| A01 | High | Back-room machine room; Deployer seat + read-only health action, details in folds. |
| A02 | Low | Clean catalogue→pay page handover. |
| A03 | Low–Medium | Shop→reviewer→buyer; checker step cross-links A08. |
| A04 | Low | Shop/Buyer/Bank seats; POS adds counter handover. |
| A05 | Low–Medium | One state machine, four views; full transition table operator-only fold. |
| A06 | Low (desk) / Medium (shards) | Finance desk strong; shard/checkpoint detail folded. |
| A07 | Medium | Four request types = four hatch slips; avoid blurring. |
| A08 | Low | Natural maker→checker→audit handover. |
| A09 | Low | The walls are the lesson (Case B). |
| A10 | High | Report pipeline roles stand in for desks; spec as tray. |
| A11 | Low–Medium | Typed cases fit; search is a side drawer. |
| A12 | Low | Tester/bank + Sandbox buyer/shop fit naturally. |
| A13 | High | Machine-to-machine vault/WAL; back-room desks + summaries only. |
| A14 | Medium–High | Change handed to a machine; one action, folds. |
| A15 | Medium | Identity handover is real but intangible; plate carries least privilege. |
| A16 | Medium | Machine inbox as second hand; Maildev makes it a receiving desk. |
| A17 | Medium | Portals as desk tops, not person handovers. |
| A18 | High | Training/tooling is support; certificate verification is the one true handover. |
