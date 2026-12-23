# L5 — Grow the Machine · Script: **The Part Wall**

*Phase 1 script, text only. This is exactly what the tester reads on screen, sees in the real apps, and does — in order: Home, Case A, Case B. Pictures are described in words. Quoted bold text is a real screen label from the truth pack; `‹…›` marks a value you read from the real app. Values printed in `code` are literal.*

**How this script handles words and depth**

- **Terms:** the first time a word appears it carries its short meaning in parentheses, for example *rail (one payment method a buyer can choose)*. The full meaning opens when you click the word. **UAT** means user acceptance testing — this guided test walk.
- **Action block:** every tester action has six lines: **Where / Do / Enter / See / Meaning / If not**.
- **Folds:** two kinds of closed drawer sit below the action, never holding a required step: **Fold "How it works"** (the mechanism, what goes wrong without it, one worked number) and **Fold "Proof"** (endpoint, request, response, database change, `file:line`, log line).
- **The wall:** one drawing sits at the top of every screen. A **solid plaque** is a part that exists on the wall; a **dashed outline with a red tag** is a part still missing and the pain it prevents; a **brass pin** with a one-line caption says **You are here**. A thin strip above everything repeats the whole wall with the pin. Every outline and plaque opens when clicked; nothing is locked and no area requires another first.
- **Two ways to get ready:** every preparation shows **By hand (opens first)** and **Data Lab (quick)**, one at a time. They end at the same **You are ready when** check.
- **Data Lab today:** the old **Data Lab** *(quick preparation actions on the test server)* is broken on this **test server** *(non-production machine for all UAT actions)*: it has no server-side credentials, stale addresses and wrong request shapes. Every Data Lab quick action below is therefore labelled **Not working yet — built in Phase 4**; the by-hand way works now.
- **The UAT never acts.** It opens pages, asks prediction questions, shows definitions and reads real server state. It never presses a pay, seed, approve, reset or sign-in button for you.
- **Honest product limits** are stated where they belong: for example report PDF printing happens in the browser because server-side PDF is not configured (`SERVER_PDF`), provisional regulatory schemas cannot be filed, and the XLSX statement parser is unavailable.

---

# 1. HOME — The bare rail

**Top strip (every screen):** `THE PART WALL · You are here: the bare rail (shop → gateway → bank) · solid: shop, gateway, bank · empty outlines with red tags: 18 · Jump anywhere ▾`

**Picture in words (the wall at home).** A wide workshop wall seen straight on. Across the top runs one straight rail from left to right: on the left a little shop counter; in the middle a gatehouse with a brass nameplate "Payment Gateway" — the **payment gateway** *(platform that safely moves money between buyer, shop, bank)* — and, behind it, a staff door marked Admin; on the right a bank. Three solid pieces only: shop, gateway, bank. Around and under the rail the wall is pegboard. On it hang eighteen dashed outlines — empty hooks where parts are still missing — each with a red paper tag tied to it. The tags name a hurt ("charged twice", "books don't add up", "the wrong person reads a secret", …). A brass pin with a card reads **You are here: the bare rail**. Nothing on the wall is greyed out; every outline has a link "Open this part".

**What you can do here:** read the wall, follow one everyday payment, open any outline or plaque, or jump straight to the two walked cases. Everything is linked. Nothing is locked.

## 1.1 One everyday payment on the bare rail

> **A buyer pays a shop through the gateway.**
>
> Omar runs a hardware shop — the **merchant** *(business that receives the buyer's money)*. He wants `37.500 LYD` (LYD — Libyan dinar, the money unit used throughout this walkthrough) for a desk lamp, so in his **Merchant portal** *(shop owner's web app for links and money)* he makes a **payment link** *(reusable request for a fixed amount of money)*. The link has a **link key** *(public identifier printed on a payment link)*, and it belongs to his **application** *(shop's named software integration)* and his **wallet** *(shop's money account inside the payment gateway)*.
>
> Nadia, the **buyer (payer)** *(person paying for something at checkout)*, opens the link on the **Checkout portal** *(public page where a buyer pays)*. She sees Omar's shop name, 37.500 LYD, and the **rails** *(payment methods a buyer can choose)* he offers — say Edfali, a **provider family** *(named group of provider contracts)*. Here the bank on the other side is played by **Fake Rails** *(local pretend bank used for safe testing)*.
>
> Nadia picks Edfali and types her mobile number. The payment gateway's **guard pipeline** *(ordered safety checks before a payment starts)* checks the link, the shop, the wallet, the screening lists *(watchlists people and shops are checked against)* and the velocity limits *(speed and count caps on payments)*. It creates one **payment attempt** *(one try by a buyer to pay a link)* with a human **attempt reference** *(human-readable name of one payment try)* like `PA-…`, and the attempt waits in **AWAITING_CUSTOMER** *(waiting for the buyer to enter OTP or approve)*. The bank sends Nadia an **OTP** *(one-time code: the short number that proves it is really her)*; she types it. The attempt moves to **VERIFYING** *(asking the bank whether the payment settled)*.
>
> The payment gateway talks to the bank with a **flow** *(bank conversation script for one gateway record)*: one step sends the request, another waits for the answer under a **step timeout** *(maximum wait before a bank step is unknown)*. Fake Rails answers: paid.
>
> The payment gateway books the result: the attempt becomes **SUCCEEDED** *(money was captured and booked exactly once)*. It writes one **journal entry** *(one balanced money event in the books)* made of **journal lines** *(one debit or credit inside a journal entry — the two opposite sides)* in the **double-entry ledger** *(bookkeeping where every line has an equal opposite line)*: every debit has an equal credit. Omar's wallet grows by the amount minus the **commission** *(gateway's fee for processing a payment)*.
>
> Nadia sees **Payment Complete** with a receipt. Omar sees the payment in his Merchant portal and the money in his wallet. Staff see the attempt in the **Admin portal** *(staff web app for operating the gateway)*. The bank's own record shows PAID in the **Fake Rails portal** *(tester web app for the pretend bank)*.
>
> That is the whole machine. Everything else on the wall exists to make one of those steps **safe, true or repeatable**.

**[Fold: How it works — why the gateway sits between shop and bank]** The shop never stores card or bank secrets; the bank never sees the shop's ledger. The payment gateway keeps one shared record of each try (so two tries cannot both win), one shared book of money (so every dinar balances), and one shared script for each bank (so changing a bank is a configuration change, not new code). Without the middle, a shop and a bank can disagree and nobody can prove which is right. Worked number (from Case A): a 125.0000 payment with a 1.5000 fee posts 126.5000 on the debit side and 126.5000 on the credit side — equal to the last decimal place.

**[Fold: Proof — the same journey in records]** Link: `payment_links` (key, amount, state). Attempt: `payment_attempts` (a UUID id, `reference` like `PA-…`, `status`). Bank calls: `gateway_wire_logs` and `attempt_step_logs`. Books: `journal_entries` + `journal_lines` (`NUMERIC(18,4)`, append-only). Checkout routes: `GET /api/v1/pay/:linkKey`, `POST /api/v1/pay/:linkKey/initiate`, `POST /api/v1/pay/:linkKey/logs/:attemptId/confirm`. Source: `backend-rs/bins/core-rs/src/routes/checkout/{service,initiate_writes,confirm_writes}.rs`; guard: `backend-rs/crates/pg-guard/src/pipeline.rs:1–45`; books: `backend-rs/crates/pg-ledger/src/poster.rs:1–18,107–128`.

## 1.2 Who stands where (and which window they look through)

Five people and a working machine, drawn as five little windows around the rail:

- **Buyer (payer)** uses the **Checkout portal** — public, no sign-in (`http://127.0.0.1:8083/` public, `:8086` local). She only sees her link, the rails, her OTP step and her status page.
- **Merchant (shop)** uses the **Merchant portal** — sign-in + email code (`http://127.0.0.1:8085/`, public `:8082`). Sees links, wallets, applications, payments, payouts, **disputes** *(buyer's bank challenges a payment)*, reports, developers (an **API** is a documented web address a program calls directly; **API tokens** are *password-like keys for server-to-server calls*; **webhooks** are automatic callback messages to a URL), and the practice pages.
- **Provider (bank)** — in real life an outside bank; on this test server it is **Fake Rails**, and the tester sees its records in the **Fake Rails portal** (`https://127.0.0.1:8447/`).
- **Staff** use the **Admin portal** (`http://127.0.0.1:8080/`) with a role and named permissions. Staff roles: **GATEWAY_ADMIN** *(staff role managing gateways and settings)*, **SECURITY_ADMIN** *(staff role for users, roles and security)*, **FINANCE** *(staff role for money operations)*, **COMPLIANCE** *(staff role that reviews compliance and AML — anti-money-laundering checks and controls)*, **MLRO** *(most senior compliance officer role)*, **OPERATOR** *(staff role for routine payment operations)* and **SUPPORT** *(read-mostly staff role)*.
- **The machine's own rooms:** the **core service** *(main server that enforces all rules)* sits behind three doors: the **admin edge** *(server layer that checks staff requests first)*, the **merchant edge** *(server layer that checks merchant requests first)* and the **checkout edge** *(public server layer for payers)*. Behind it run **background workers** *(loops that retry or finish work outside requests)*, the object vault and the backup daemon (both described on the wall below). **Maildev / mail sink** *(local inbox that catches test emails)* catches every test email at `http://127.0.0.1:1080/`.
- **Two copies of the machine:** the **Live plane** *(real-product plane holding real test data)* and the **Sandbox plane** *(separate copy of the gateway for safe practice)*, which has its own core, its own database and link keys beginning `sbx_`. This test server is a **testing server** *(non-production host allowed to use emulators on Live)*, so Live here uses emulated providers too, but Live and Sandbox rows never mix.
- **The wall you are reading** is **UAT Studio** *(guided test walkthrough and preparation helper)*. Its quick-preparation helper is **Data Lab**. A **Step** *(one small, self-contained UAT task)*. A **Recipe** *(reusable written build-it procedure)*.

## 1.3 The promises on the wall

Six promises hold the machine together. Each is a plaque you can open; the red tag beside it is what happens if the promise breaks.

1. **Never charge a buyer twice for the same request.** Tags: "charged twice". Parts: the **idempotency key** *(caller's unique name for one request)*, the **attempt group** *(container that allows only one winning try)*, single-winner finalize. → *Open the Signal lamps & turnstile.*
2. **Never say "paid" when we do not know.** Tags: "lied to the buyer", "lost money". Part: the **UNKNOWN** lamp *(we do not know if money moved yet)* and an honest inquiry. → *Open the Signal lamps & turnstile.*
3. **Every dinar in the books equals every dinar out.** Tag: "the books don't add up". Part: Twin books & balance beam. → *Open Twin books & balance beam.*
4. **A secret stays with the people allowed to see it.** Tags: "leaked report", "tipped off the suspect". Part: Red confidential room & one-way mirror. → *Open the Red confidential room.*
5. **A dangerous change needs two different people, and leaves a mark forever.** Tags: "one person drained the till", "no proof who did it". Parts: Two-key lock & ink strip. → *Open the Two-key lock & ink strip.*
6. **Nothing important is lost, forgotten or left lying at 3 a.m.** Tags: "evidence lost", "nobody noticed". Parts: Fireproof vault & time machine; Night watchman's alarm board. → *Open them.*

## 1.4 What hangs on the wall: every part in plain words

Each block below is one dashed outline at home (with its red tag) and one wall page you can jump to now. The order on this page is reading order only; the wall itself has no order.

### On the rail

**Switchboard & recipe cards** *(payment catalog & provider configuration)* — **Red tag:** "No way to pay, or talking to the bank in the wrong language."
The **gateway record** *(configured connection to one provider family)* is the plug board; a **route** *(active path from one rail to one gateway)* decides whether a rail is offered, ranked, capped and healthy. Flows are the written conversations (ten **flow phases** — *named sections of the bank conversation* — from credential check to settlement *(moving cleared money into the merchant's wallet)* fetch) and each answer maps to one **canonical status** *(gateway's single normalized provider answer)*. **Provider policy** *(rules deciding which provider type may run where)* has four checks (deployment environment, execution plane, provider source, provider environment); **emulated providers** *(fake providers that never touch real money)* run here, **official providers** *(real external bank or wallet provider)* do not. How it connects: every rail a buyer sees and every call to a bank comes through here.

**Pay counter** *(checkout, payment links, POS & payer flow)* — **Red tag:** "The buyer has no counter to pay at."
The shop's payment link opens the buyer's pay page with only the visible rails and the reason any rail is hidden. An attempt is only created after the guard pipeline passes. The counter also covers the buyer's actions (confirm, resend code, cancel), the return and status pages, **POS terminals** *(shop card machines with screens)* and nine ways a rail collects money: buyer types an OTP, redirect to the bank, embedded bank page, push approval in an app, QR code, pay code, deep link into an app, manual transfer, or a mix of these. How it connects: this is the mouth of the machine.

**Signal lamps & turnstile** *(payment states, failure paths & recovery)* — **Red tag:** "Bank goes quiet; did the buyer pay? And blind retries charge twice."
Fourteen **states** hang in a row, exactly one true at a time: **CREATED** *(attempt exists but nothing sent yet)*, **INITIATING** *(being sent to the bank)*, **AWAITING_CUSTOMER** *(waiting for the buyer to enter OTP or approve)*, **AUTHORIZING** *(bank is authorising)*, **VERIFYING** *(asking the bank whether the payment settled)*, **UNKNOWN** *(we do not know if money moved yet)*, **SUCCEEDED** *(captured and booked exactly once)*, **FAILED** *(provider refused or payment could not complete)*, **EXPIRED** *(payment session ran out before completion)*, **CANCELLED** *(buyer or merchant stopped the attempt)*, **BLOCKED** *(gateway guard refused the attempt up front)*, **PARTIALLY_REFUNDED** *(some, not all, of the captured money returned)*, **REFUNDED** *(all captured money was returned)* and **DISPUTED** *(the buyer's bank challenged the payment)*. A **substatus** can add **AML_HOLD** *(compliance has paused this payment for review)* or **SUSPENSE_SETTLEMENT** *(money arrived after the slot was already used)*. A timeout or 5xx on a money step turns into **UNKNOWN** and is never retried; a **poll worker** asks the bank later and escalates a stale UNKNOWN instead of guessing. The **circuit breaker** *(automatic pause for a failing payment path)* uses **health state** *(whether a route or gateway may be used now)*: HEALTHY, DEGRADED, OPEN_BREAKER. How it connects: the lamps sit on the rail between gateway and bank.

**Rehearsal stage & fault levers** *(Fake Rails emulator & Sandbox plane)* — **Red tag:** "Testing against real banks costs real money, and real banks never fail on command."
**Fake Rails** plays 20 **provider families** *(named groups of provider contracts)*: cbl_lypay, dpay, edfali, evo_pay, gpay_libya, hawelli, libyana, masrefy, moamalat, mobicash, mpgs, mypay, neompay, numo_pay, onepay, plutu, sadad, sahara, tlync, yussor. It has **chaos presets** *(named fault settings: healthy, clean, flaky, timeout_on_confirm, outage)*, ten **failure modes** *(specific ways a bank call can fail, e.g. timeout hang, wrong OTP, HTTP 500, rounding mismatch)*, accounts, holds, clearing, statements and webhooks. The Sandbox plane is the separate copy where `sbx_` links live; a **Sandbox inspector** *(checkout-side helper for sandbox testing)* helps on sandbox pay pages. How it connects: it is the practice bank bolted to the right of the gateway.

**Four windows** *(portal surfaces)* — **Red tag:** "Four audiences, one machine, and no window for each — or four windows that disagree."
**Admin portal** *(119 pages)* for staff; **Merchant portal** *(58 pages)* for shops; **Checkout portal** *(5 pages)* for buyers; **Fake Rails portal** *(18 pages)* for testers. All four are built from one shared component library. How it connects: the windows onto the rail; each speaks only to its own edge door.

### Under the floor and around the walls

**Engine block & status board** *(platform runtime, boot & deployment topology)* — **Red tag:** "Starts on the wrong ground, or nobody knows what is running."
One **core service** *(main server that enforces all rules)* per plane. On boot it refuses a database with the wrong schema version or the wrong plane; it starts its **background workers** *(30 loops: outbox, poll, ledger, notifications, monitors…)* only after it is listening, and publishes a health page (release, leader, workers). The **Deploy engine (`pgctl`)** *(tool that builds, provisions and verifies the deployment)* lays out the host: internal certificates (**mTLS** — *two-way certificate proof between internal services*), **firewall plan** *(host rules controlling which ports are reachable)*, storage, services, checks and can back up its own control state in an encrypted **deployment state backup** *(encrypted copy of deploy secrets/PKI/state)*. **QA gate / verification** *(automated checks that prove the stack is healthy)* is `pgctl verify`. How it connects: everything sits on this engine block.

**Twin books & balance beam** *(ledger & money engine)* — **Red tag:** "Money moved, the books don't add up, or someone rounded a number."
The **double-entry ledger** *(each line has an equal opposite line)* uses journal entries and journal lines with four decimal places only (never floating point), eleven **GL account** types *(named buckets where the books keep money — TREASURY, GATEWAY_CLEARING, MERCHANT_WALLET, PLATFORM_INCOME, …)*, **shards** *(parallel slices of one ledger account)*, **checkpoints** *(proof of a shard's balance at one sequence)*, an **invariant check** *(server test that books still balance)*, automatic shard repair, and append-only guards that block edits and deletes. **Background workers** capture checkpoints and verify invariants; **fee bearer** *(who pays the service fee: shop or buyer)* and **surcharge** *(extra amount added for the payer)* decide who pays the **commission** *(gateway's fee for processing a payment)*; settlement moves cleared money in. Every capture, **refund** *(returning captured money to the buyer)* and payout writes here. How it connects: under the rail.

**Badge rack, locks & sealed envelopes** *(security, identity, access & sessions)* — **Red tag:** "The wrong person gets in, or a stolen password or token opens the door."
Seven staff roles and 58 **authorities** *(named permissions a role or user carries)*, three merchant roles and 17 merchant authorities; custom role sets too. A **session** *(signed proof that a user is signed in)* is signed with a modern signing key (Ed25519 v2, dual-verified), refresh tokens rotate in families and can be revoked. **MFA** *(extra sign-in code sent to email or phone)* guards sensitive routes; cookie mode needs a **CSRF token** *(secret proving a cookie request came from our page)*. **API tokens** come in v1 and v2, with scopes and IP allowlists, and open only the external merchant API. Secrets and files are sealed: a key service with bound context, sealed file blobs, card-number and security-code rejection and redaction, log redaction, rate limiters. How it connects: the badge rack and locks sit on every doorway of the machine.

**Fireproof vault & time machine** *(object storage, backup & disaster recovery)* — **Red tag:** "Evidence file lost or leaked, or the database dies with no way back."
**Object storage (vault)** *(encrypted shared store for files and evidence)*: an mTLS daemon on `https://127.0.0.1:4095` keeps sealed blobs with a per-plane **KeK** *(encryption key that wraps file encryption keys)*; a **storage object** *(one encrypted file's control record)* carries namespace, status and hash; **legal hold** *(order that keeps an object from deletion)* stops deletion; **quarantine** *(safe isolation of a suspicious file)* holds infected files. Nine namespaces cover **KYB** *(knowing the business before approving a merchant)* documents, bank statement files, regulatory reports, report assets, merchant statements, dispute evidence, AML attachments, brand assets, backup artifacts. The **Backup** *(saved copy of database/files that can be restored)* daemon runs the `pg-native` engine: full, delta and **WAL** *(write-ahead log of database changes)* archives in a chunked, encrypted container format, a catalog, a **restore drill** *(practice restore that proves a backup is usable)* that checks ledger, audit and object parity, and `wal-fetch` to restore. `summarize_wal` *(PostgreSQL switch needed for fast delta backups)* must be on for delta backups. How it connects: the vault hangs beside every evidence-producing part; the time machine sits under the floor.

**Post office** *(communication & external integrations)* — **Red tag:** "Sign-in codes and receipts never arrive; outbound webhooks knock on the wrong door."
Email through the configured SMTP transport (`127.0.0.1:1025`, caught by Maildev), SMS webhook transport (signed; off locally), in-app notices — all sent from bilingual **templates** *(message text with placeholders)* via an **outbox event** *(database row that triggers a later side effect)* and **notifications** *(messages queued to a user or merchant)* by the outbox-notification worker. Merchant outbound webhooks use **Standard Webhooks** *(signed webhook format for merchant callbacks)* with retries, pinned public egress and no redirects. Google sign-in exists in code but is disabled on this test server; **SMS** is code-complete but not configured here. How it connects: the post office stands at the left side of the wall and carries messages between all parts.

### The back office

**Front desk & ID check** *(merchant onboarding & KYB)* — **Red tag:** "A stranger collects money before proving who they are, or an infected document gets in."
A shop signs up by email (verify the email; Google sign-in exists but is off locally), or is invited through a **join request** *(merchant's application to join the platform: it is drafted, submitted, reviewed, may ask for more information, waits for a checker, and ends approved, rejected, withdrawn or expired)*. **KYB** needs **KYB documents** *(9 types: commercial registry, tax certificate, articles, owner ID, signatory ID, proof of address, bank letter, sector licence, other)* stored in the vault and scanned for viruses: an infected file is rejected and opens a case. **Beneficial owners** *(real people who own or control a merchant; OWNER, DIRECTOR, SIGNATORY, CONTROLLER)* are screened too. Merchant statuses: PENDING *(waiting for a decision)*, ACTIVE *(open for business)*, SUSPENDED *(paused by staff)*, REJECTED *(refused)*, CLOSED *(shut down)*; KYB statuses: unverified, pending, verified or rejected. How it connects: the front desk sits before the pay counter; nothing takes money until the shop, application and wallet are active.

**Payout hatch, return chute & matching desk** *(payouts, refunds, disputes & reconciliation)* — **Red tag:** "The shop can't take its money out, the buyer can't get it back, the bank statement disagrees with our records."
A **cash-out** *(merchant asks to withdraw wallet money)* goes through review and posts treasury legs in the wallet's currency. A **refund** reverses a payment (full or partial, with commission split proportionally); a **dispute / chargeback** has evidence deadlines, attachments and two outcomes — WON *(the bank sides with the shop)* or LOST *(the money is returned to the buyer)* — with money held in a reserve account. **Adjustments** *(manual ledger corrections or chargeback postings)* are admin money moves. **Reconciliation** *(comparing our records with a bank statement)* imports CSV, MT940 and CAMT.053 statements from a **statement source** *(configured place to fetch statements from)* as a **statement run** *(one import attempt of a statement file)* and marks each line matched, amount-mismatched, missing at the gateway, missing locally or duplicated. Product limit: the XLSX statement parser is not available (returns `XLSX_PARSER_UNAVAILABLE`). How it connects: the way money leaves and comes back, and the check against the bank's own list.

**Two-key lock & ink strip** *(governance, approvals & audit)* — **Red tag:** "One person could drain the till or change a rule alone, and later nobody can prove who did it."
An **approval** *(permission slip a second person must check)* covers 33 subjects (merchants, KYB, adjustments, cash-outs, AML cases, gateway versions, routes, users, roles, backup policy, settings, flags, workers, …). The **maker** *(person who proposes a change)* and the **checker** *(different person who approves it)* must be different people (**four-eyes** — *two different people must agree*); one open request per record is enforced. On approval the action executes in one transaction with its ledger lines, outbox event and **audit log** *(permanent record of who did what)* row. The audit log is append-only, shipped to the audit database, and sealed daily with a signed **audit anchor** *(daily signed proof of the audit chain)*. Sensitive actions carry checklists; exports are audited. How it connects: the lock hangs over every dangerous handle on the wall.

**Red confidential room & one-way mirror** *(AML, compliance & confidentiality)* — **Red tag:** "Dirty money slips through — or we tell the suspect they are watched, or the file leaks."
**AML** watches payments with rules of seven types (single amount, cumulative window, structuring, risk tier, counterparty country, rail, merchant-direct amount) and **screening** against sanctions lists (barred people and firms), PEP *(politically exposed persons)*, adverse media (bad press) and internal watchlists. A hit can hold a payment (**AML_HOLD** on the attempt) and open an **AML case** *(confidential compliance investigation for one subject)* with states open, in review (shown as `IN_REVIEW`), waiting for a checker, released, rejected/void, frozen, or escalated to a suspicious report. **Confidential AML data** *(sensitive AML case data limited to compliance roles)* opens only to COMPLIANCE/MLRO or holders of `aml:read`/`aml:write`/`aml.read_confidential`; the **tipping-off guard** *(rule stopping us telling a suspect they are reported)* blocks AML words and case references from reaching shops and buyers. Incidents track serious events on a severity scale from SEV1 *(most severe)* to SEV4 *(least)*. How it connects: a locked red room off the back office with a one-way mirror towards the rail.

**Printing press with a read-only guard** *(regulatory reporting & report engine)* — **Red tag:** "The regulator asks for numbers; a report runs wild or a provisional return goes out as final."
The **report engine SDK** *(safe builder for dynamic reports)* compiles a **report spec** *(JSON definition of a report)* into read-only SQL, checks it, applies transforms and renders with **chrome** *(report header and footer design)*; the **report transcript** *(complete instructions for AI-assisted report authoring)* teaches an AI to write a valid spec. **Regulatory reports** *(official or suspicious reports to the regulator)* are drafted by a worker from rules for seven **provisional schemas** *(schemas not yet confirmed for filing: STR/LTR XML, PSP-M/AML-Q/AML-A XLSX, INC DOCX)*; a provisional schema can never be filed until a person confirms it. Filing goes through a **filing adapter** *(configured channel that sends a report out; manual or HTTP)* with maker-checker. Product limit: **SERVER_PDF 501** *(no server-side PDF renderer)* — reports print from the browser via Paged.js; asking the server for PDF answers `501 SERVER_PDF_NOT_CONFIGURED`. How it connects: the printing press at the back turns records into official paper.

**Night watchman's alarm board** *(operators, cases & monitoring)* — **Red tag:** "At 3 a.m. a helper stops or a payment hangs, and nobody notices."
An **operator case** *(staff work ticket for an operational problem)* is typed by **case type** *(catalog name of an operator problem)*, named `CASE-YYYY-#####`, has priority P1/P2/P3 *(P1 most urgent, then P2, P3)*, an **SLA** *(agreed time to respond or finish)*, a timeline of events, links to records and a resolution code. A platform monitor runs checks every 60 seconds (backups, workers, checkpoints, outbox, KYB backlog, stale UNKNOWN, refunds, object storage, communication) and opens one keyed case per condition; a deadline worker watches SLAs in Libya business time; source-clear closes cases automatically when the condition clears. The dashboard shows the day; **Jobs & Outbox** shows workers and queues. How it connects: the night watch sits above the whole wall, reading every part's health.

### The workbench

**Dials, switches & sync rail** *(Evolution: dynamic config, workers, flags, policies & events)* — **Red tag:** "Changing one switch needs a midnight redeploy, and the practice copy drifts from Live."
**Evolution (v2)** *(runtime controls for config, flags, workers, policies)* holds **config definitions** *(schemas describing a runtime configuration key)* with versioned values, history and rollback; **feature flags** *(runtime switches with optional targeting rules)*; **worker controls** *(runtime switches for a background worker: enabled, interval, batch, concurrency, dry run, pause)*; and policies (calendar, retry). Governed keys need an approval (one of the 33 subjects). A sandbox sync copies allowlisted reference tables from Live to Sandbox through a validated, audited path, never touching money or personal data. Live events stream to the browser and can catch up after a disconnect (SSE, a live event stream; `Last-Event-ID` names where to resume), and the external merchant API publishes events, a schema and an OpenAPI description *(a machine-readable map of the API)*. How it connects: the workbench sits beside the wall, not on the rail.

**Tool shelf: Manual shelf & training room** *(Guide, Academy, Companion, UAT Studio & engineering tooling)* — **Red tag:** "Knowledge lives in one person's head; new staff don't know how the machine works or how to test it."
The **Guide** *(searchable handbook inside Admin portal; 15 books, 148 articles in English and Arabic, 173 terms, 27 safeguard cards)*, **Academy** *(employee learning with exams and certificates; 8 tracks, 58 lessons, 18 labs)*, the **Companion app** *(offline Android copy of Guide and Academy)*, UAT Studio with its Data Lab, provider contracts (20 manifests, 321 documentation files), `pgctl`, `pg-bench` load harness, and the automated checks that run whenever code changes (CI). How it connects: the shelf holds the manuals and the test bench; it does not touch the money path.

## 1.5 Where to start on day one, and how to jump anywhere

- **Start here on day one: [Case A — The bank goes quiet](#case-a).** It is one real afternoon on the wall: the bank takes the request and never answers. You will name the missing part, find it in the running system, and prove three promises: we say **UNKNOWN** instead of guessing, an honest question brings the true answer, and repeating the exact same request never charges twice.
- **After Case A: [Case B — The confidential file](#case-b).** An unrelated next case: a suspicious-payment file must stay hidden from a staff member without AML authority and from the shop it concerns.
- **Jump anywhere:** every solid plaque and every dashed outline above is a link to that part's wall page; every case step has its own direct link (`#home`, `#case-a`, `#case-b`, and `#case-a-1` … `#case-b-4`). Each step opens and stands alone: terms are explained at first use, each step starts with a one-line "You are here" and a one-line reminder of any earlier part it uses (with a link to the full explanation).
- **No order is locked.** The wall always shows all 18 outlines. A senior engineer can open any outline first; the pin simply moves to where they are.

---

# 2. CASE A — The bank goes quiet

**Top strip:** `THE PART WALL · You are here: the gap between gateway and bank · red tag: "The bank did not answer. Did the buyer pay?" · solid: shop, gateway, bank · outlines: 18`

**Wall picture at case start (in words).** The same wall, now seen closer. The rail runs from the shop counter on the left through the gateway gatehouse to the bank on the right. Halfway between gateway and bank the rail is drawn with a break: a red tag hangs there reading **"The bank did not answer. Did the buyer pay?"** Below the rail six outlines glow: **Pay counter**, **Unknown lamp**, **Twin books**, **Rehearsal stage**, **Inquiry window**, **Idempotency latch**. As you complete each action below, the outline you needed turns into a solid plaque and the brass pin moves to it; the full wall strip at the top records every plate added.

**What you will prove.** A payment whose confirm call times out becomes **UNKNOWN** (nobody pretends it failed or succeeded), is later resolved to **SUCCEEDED** by a verified inquiry after the bank approves the transaction, and repeating the exact same confirm request does not charge twice.

*Walked example (your run will have its own ids): link key `sbx_KG4YmKILT2qFVzCW` for 125.0000 LYD; attempt id `01a29f55-9389-745d-b27e-57de0b578f0f`, reference `PA-MXZ4MKXE-6F84012524`; rail and gateway `edfali` (Edfali, collection mode `OTP_PULL` — the buyer types a one-time code sent by the bank — default OTP `1234`, Sandbox emulated provider); Fake Rails transaction `01a29f55-9429-775c-ac25-eceabd9060d6`, provider reference `FK-EDFALI-1797969515561-72c58666`.*

**Name the missing part before you act.** *(This is a prediction question; nothing is recorded as a product result.)*

- **Where:** this page (UAT Studio → Case A; no app sign-in needed), the wall picture above the walk. **Do:** press one of the three options for "What is missing between gateway and bank when the bank stops answering?" **Enter:** choose **A**, **B** or **C**. **See:** your choice is acknowledged; the true answer appears and the three outlines for this case (**Unknown lamp**, **Inquiry window**, **Idempotency latch**) glow on the wall. **Meaning:** the first thing to build is not "retry faster" — it is an honest way to carry a maybe into the open. **If not:** the three options do not appear → you opened the page without scripts or mid-render; reload the page. *(Options: A — "A faster automatic retry of the same confirm call." B — "An UNKNOWN lamp plus a way to ask the bank again later, and a latch that makes a repeated request harmless." C — "A message to the buyer that the payment failed.")* **Answer shown after choosing:** **B**. A timeout is not a refusal: the bank may already have taken the money. So the payment gateway records **UNKNOWN**, never retries a money step by itself, asks the bank later through an inquiry, and keeps the same request name so a repeat cannot charge twice.

## 2.1 Get ready — two ways, one check

**You will need:** one payable Sandbox link for 125.0000 LYD; the staff admin account `dev-admin@payment-gateway.local` (role COMPLIANCE, member of the **maker** and checker side, with `sandbox:write`); the Fake Rails portal account `tester_admin`. Passwords are handed to you privately and are never written in a file or screenshot.

### By hand (opens first)

**Recipe: seed the Sandbox demo workspace** — used only here; if you run Case A a second time, run this recipe again so you get a fresh payable link.

- **Where:** Admin portal, `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local`. Menu **Sandbox & Fake Rails → Sandbox Overview**; direct link `http://127.0.0.1:8080/sandbox/overview`.
- **Do:** press **Seed demo workspace**. If a confirmation checklist appears, complete it and confirm. Do not copy the one-time test token shown afterwards; this case never needs it.
- **Enter:** nothing.
- **See:** a notification reads `Sandbox demo workspace is ready`. The overview shows with 1 wallet, 1 application and 3 payment links. A one-time popup titled `Test token (shown once)` appears; dismiss it. The three links are Sandbox links for 125.0000, 1500.0000 and 25000.0000 LYD (keys begin `sbx_`).
- **Meaning:** creates (or refreshes) a safe practice workspace — wallet, application and payable links — without touching Live data.
- **If not:** the **Seed demo workspace** button is missing or you are sent away → your session lacks `sandbox:write` or is not `dev-admin@payment-gateway.local`, or the Sandbox core is down. Check `GET http://127.0.0.1:8080/api/v1/admin/sandbox/overview` (with your signed-in browser session) returns 200 and `plane: "SANDBOX"`. If it returns 500/503, stop and report the Sandbox core as blocked.

- **Where:** Merchant portal, `http://127.0.0.1:8085/portal/sandbox/links`, signed in as `dev-merchant@payment-gateway.local`; **or** Admin portal → **Sandbox & Fake Rails → Sandbox Merchants → merchant → Links** (as `dev-admin@payment-gateway.local`). Menu path on the merchant portal: Sandbox section → Links.
- **Do:** find the Sandbox link row whose title contains `125.000` and copy its checkout link (the key that starts `sbx_`). Open the public payer address `http://127.0.0.1:8083/pay/<key>`.
- **Enter:** nothing.
- **See:** the row shows a key starting `sbx_` and a checkout path `/pay/<key>`. The payer page opens on `http://127.0.0.1:8083/pay/<key>` showing the Sandbox merchant (`Sandbox Store & Employee Training`), `125.0000 LYD`, a test-mode badge and **Edfali** among the visible rails. Reserve this link for the walk; do not pay it yet.
- **Meaning:** gives you the public payer page used by the case, tied to the practice plane.
- **If not:** no Sandbox menu at all → the merchant session is on the wrong account, or the page's runtime flag `sandboxEnabled` is false, or the session lacks `sandbox:read`. No links → run the previous action again. Page blank at another port → use the Checkout portal address shown above (`:8083` public, `:8086` local alias); ports `5101–5104` belong to the old walkthrough and nothing listens there.

- **Where:** Fake Rails portal, `https://127.0.0.1:8447/` (note **https**; accept the internal test certificate), signed in as `tester_admin` (password handed to you privately, from `FAKE_RAILS_ADMIN_PASSWORD`). Menu **Scenarios & chaos**; direct link `https://127.0.0.1:8447/scenarios`.
- **Do:** select the rail **Edfali**. Under **Rail presets**, press **Timeout on confirm**.
- **Enter:** nothing.
- **See:** a notification reads `Preset applied: Timeout on confirm`. Edfali's details now show **Failure 100%**, latency 40–250 ms, submit failure weight 100, and **Timeout hang above step TTL** weight 100.
- **Meaning:** the pretend bank will take the confirm request and never answer within the step time limit — a dead network with no real money involved.
- **If not:** sign-in fails → you are on `http` instead of `https`, or the internal certificate was refused; use `https://127.0.0.1:8447/` and accept the certificate. Preset absent → use the Admin API with the same admin session: `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm` with an empty JSON body. The Admin portal's **Fake Rails Accounts & Clearing → Chaos** page only offers Healthy / Flaky / Outage today; that is a known gap — use the Fake Rails portal or this API. Do not test Fake Rails health via `https://127.0.0.1:8447/ready`: it wrongly returns the web page; `/health` returns the JSON `status: ok`.

### Data Lab (quick) — one click away

**Not working yet — built in Phase 4.** Reason: today's Data Lab has no server-side credentials and its sandbox actions send wrong request shapes; on this deployed test server none of its live actions completes. Use **By hand** above today.

When Phase 4 builds it, the one action will be **Prepare timeout-on-confirm Sandbox payment**:

- **Where:** UAT Studio → Data Lab (the quick-preparation drawer for Case A). **Do:** press **Run**. **Enter:** nothing (default amount 125.0000 LYD). **See:** a result card showing the link key (`sbx_…`), the rail `Edfali`, that Edfali now has `timeout_on_confirm`, and the list:
  > *Data Lab just did these for you:* (1) ensured the Sandbox merchant workspace and a fresh 125.0000 LYD payment link; (2) applied `timeout_on_confirm` to `edfali` on the Sandbox plane; (3) returned the link key and rail.
- **Meaning:** replaces the three preparation buttons above with one safe server-side action; it never performs the payment under test — you still pay by hand.
- **If not:** the action reports `Not working yet` or any error → use the by-hand steps; report the action id with the error. Running the action again creates a fresh link (unique per run).

### You are ready when — the same check for both ways

You are ready when **both** of these are visibly true:

1. In the Fake Rails portal, **Edfali** shows **Failure 100%** with **Timeout hang above step TTL** at weight 100 (and you left the preset on `Timeout on confirm`).
2. Opening your page `http://127.0.0.1:8083/pay/<key>` (a fresh `sbx_` key for 125.0000 LYD) shows the Sandbox merchant, `125.0000 LYD`, the test-mode badge and **Edfali** as a visible rail.

The UAT's read-only check reads the same two facts from the server: `GET /api/v1/pay/<key>` returns the payer summary with Edfali visible, and the Sandbox scenario for `edfali` has the `timeout_on_confirm` preset. It never signs you in and never changes anything. If either check is false the wall shows one line: *"Not ready yet — the bank is not quiet, or the link is not a fresh 125.0000 LYD Sandbox link. Fix the red item and re-check."*

## 2.2 The walk — three goals, seven actions

Each action names the wall plate it adds and where the brass pin stands.

### Goal 1 — Get one payment stuck in UNKNOWN

**Action 1 · Start the payment at the checkout counter** *(wall: adds **Pay counter**; pin moves there)*

- **Where:** Checkout portal, public (no sign-in): `http://127.0.0.1:8083/pay/<your sbx_ link key>`; or the documented API `POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/initiate` with body `{"railCode":"edfali","formData":{"customer_mobile":"0912345678","otp":"1234"},"idempotencyKey":"uat-case-a-1"}`. Use the API call for the full walk: its response prints the `attemptId` and `reference` you need in Action 2. (You can open the payer page first to see the same screens.)
- **Do:** in the browser: choose the rail **Edfali**, type `0912345678` in the mobile field (any mobile matching `09XXXXXXXX`), press **Pay Now**, and wait for the code screen. If you used the API call instead, the response is the same step done directly: it shows `clientAction.kind` `SHOW_OTP_FORM`; then open the payer page to see the screen.
- **Enter:** mobile `0912345678`. Do not type the OTP yet. Note the `attemptId` (a UUID) and `reference` (`PA-…`) from the API response; if you only used the browser, look them up by the newest attempt for your link in Admin → **Sandbox Live Mirror → Sandbox Transactions** (`/sandbox/mirror/transactions`) before continuing.
- **See:** the page changes to a screen headed **Enter Verification Code**, with masked phone `******5678`, an OTP length of 4, an expiry timer and a resend cooldown, and the button **Verify & Pay**. *(The page sends the mobile-number step first; the OTP belongs on this next screen.)* The attempt is now **AWAITING_CUSTOMER**. **Read this carefully:** the server's initiate response has a field `"status":"SUCCEEDED"` next to `"clientAction":{"kind":"SHOW_OTP_FORM",…}`. That `status` is the outcome of the *initiate step*, not the payment attempt. The attempt's real status is **AWAITING_CUSTOMER** (confirmed by the attempt log `GET /api/v1/pay/<linkKey>/logs/<attemptId>`). Nobody has paid yet.
- **Meaning:** guards passed, exactly one payment attempt exists, the bank has your phone number and waits for your code; no money has moved.
- **If not:** `PAYMENT_LINK_NOT_AVAILABLE` → the link is not PENDING (already paid/expired) or belongs to the wrong plane; re-run the preparation recipe for a fresh link. Edfali missing from the rail list → its route is unhealthy or whitelist-hidden; check Admin portal → Routes (`/routes`) health. Blank page → wrong address; use `http://127.0.0.1:8083/` (public) or `:8086` (local alias). If the code screen shows no 4-digit length or phone mask, stop and report the mismatch.

**[Fold: Proof — what Action 1 wrote]** `POST /api/v1/pay/<linkKey>/initiate` → HTTP 201:
`{"attemptId":"<uuid>","reference":"PA-…","status":"SUCCEEDED","clientAction":{"kind":"SHOW_OTP_FORM","otp_length":4,"max_attempts":3,"resend_cooldown_seconds":60,"masked_phone":"******5678"},"publicOutputs":{"actionType":"SHOW_OTP_FORM"}}`.
The attempt row and `GET /api/v1/pay/<linkKey>/logs/<attemptId>` both read `AWAITING_CUSTOMER`. The `status:"SUCCEEDED"` in the initiate response is the INITIATE phase outcome (`backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs` response assembly) — a known wording bug recorded for Phase 4; until fixed, read the attempt status from the log endpoint, never from this field. Guard pipeline: `backend-rs/crates/pg-guard/src/pipeline.rs:1–45`.

**Action 2 · Send the code while the bank is quiet** *(wall: adds **Unknown lamp**; pin moves there)*

- **Where:** the same checkout page, screen **Enter Verification Code**; or the documented API: `POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/logs/<attemptId>/confirm`.
- **Do:** To be able to repeat the exact same request later, use the documented API call for this code: send `{"otp":"1234","idempotencyKey":"confirm-case-a-1"}` with your own key written down. *(If you press **Verify & Pay** in the browser instead, everything on screen is the same, but that request carries a key chosen by the page which you do not see, so you cannot repeat the exact request in Action 7; so for the full walk use the API call and note the attemptId and reference the initiate response printed. Pressing **Verify & Pay** is fine if you only want to watch the screen change.)* Wait.
- **Enter:** OTP `1234`; your confirm idempotency key (for example `confirm-case-a-1`); the `<linkKey>` and `<attemptId>` from Action 1.
- **See:** with the browser button, it reads **Confirming your payment** and then stops; nothing says **Payment Complete**. After about **20 seconds** the confirm call returns HTTP 200:
  `{"attemptId":"<uuid>","reference":"PA-…","status":"UNKNOWN","canonicalError":"MISSING_REQUIRED_OUTPUT: status, provider_reference","clientAction":null}`.
  The attempt in **Signal lamps** is now **UNKNOWN**.
- **Meaning:** the money-moving call timed out. The bank may have taken the money, so the gateway must say **UNKNOWN** — neither success nor failure — and must not retry by itself.
- **If not:** you see `FAILED` → the bank gave a definite refusal; check the Fake Rails transaction (the timeout preset was not active). `WRONG_OTP` → the bank wants the OTP shown on its own transaction/account record (default `1234`; if the preset/test data shows another code on the Fake Rails transaction, use that). The page hangs forever → read the attempt with `GET /api/v1/pay/<linkKey>/logs/<attemptId>` or the status page; the database attempt status is the truth. Still `AWAITING_CUSTOMER` after waiting → the confirm request never reached the gateway; retry once with the same idempotency key.

**[Fold: How it works — why UNKNOWN, not FAILED]** A money step (submit/confirm, capture) classifies timeout, 5xx or missing required output as **AMBIGUOUS/GATEWAY_FAULT** and writes **UNKNOWN**; it never retries a money step, because a second send could charge twice. The bank's silence is shown as **UNKNOWN**. A poll worker asks the bank again on a schedule; if UNKNOWN stays unresolved beyond the window it opens a **P1 operator case** *(highest-priority staff ticket)* instead of guessing. Source: `backend-rs/crates/pg-flow-engine/src/step.rs:9–12,1058,1426`; `backend-rs/crates/pg-workers/src/poll.rs:8–10,46–47,667`.

**[Fold: Proof — Action 2 ledger of the failure]** `attempt_step_logs`: `SUBMIT | UNKNOWN | 504 | {"error":"gateway_timeout","message":"Upstream switch did not respond"}`. `gateway_wire_logs`: `POST https://127.0.0.1:8447/providers/edfali/v1/confirm → 504`. Fake Rails transaction becomes `AWAITING_ACTION` with held amount 125.0000 LYD and its own expected OTP (in the walked example the transaction showed 1808; the default bank OTP is `1234`). Attempt row: `status = UNKNOWN`, `canonical_error = MISSING_REQUIRED_OUTPUT: status, provider_reference`, `provider_reference = FK-EDFALI-…`. Guard/steps: `backend-rs/crates/pg-flow-engine/src/step.rs:9–12`; status list `backend-rs/crates/pg-domain-flow/src/status.rs:20–35`.

**Action 3 · Prove nobody has been charged yet** *(wall: adds **Twin books**; pin moves there)*

- **Where:** Admin portal → **Transactions**, direct link `http://127.0.0.1:8080/transactions?open=<attemptId>`, signed in as `dev-admin@payment-gateway.local`; **or** Admin portal → **Sandbox & Fake Rails → Sandbox Live Mirror → Sandbox Transactions** (`http://127.0.0.1:8080/sandbox/mirror/transactions`, same signed-in account); **or** Fake Rails portal → **Transactions** (`https://127.0.0.1:8447/transactions`, signed in as `tester_admin`).
- **Do:** find your attempt by its reference `PA-…` and read its status; open the Fake Rails transaction row for the same payment and read its state; if you have database read access, look for journal entries for the attempt. *(This is a read-only check in every app.)*
- **Enter:** the attempt reference (for example `PA-MXZ4MKXE-6F84012524` in the walked example) or the attempt id.
- **See:** the attempt shows **UNKNOWN**. The Fake Rails transaction shows `AWAITING_ACTION` *(the pretend bank is holding the money and waiting for an action)*, with **125.0000 LYD held**, and its own provider reference like `FK-EDFALI-…`. In the books there are **0 journal entries** for the attempt. The Admin Transactions page is the Live plane's list — your Sandbox attempt is not in it; use the Sandbox Live Mirror link above for the same page on the Sandbox plane.
- **Meaning:** no settlement exists yet; the bank is holding the buyer's money pending approval. That is exactly why repeating a confirm blindly would be dangerous.
- **If not:** the attempt is already `SUCCEEDED` → the timeout preset was not active on Edfali; apply **Timeout on confirm** again (preparation Action 3) and start a fresh link. You cannot find it in Live Transactions → it is a Sandbox attempt; use the Sandbox Live Mirror (`/sandbox/mirror/transactions`) or the payer log. You try Admin `POST /api/v1/admin/attempts/<attemptId>/inquire` and get **404 `PAYMENT_ATTEMPT_NOT_FOUND`** → known gap: that route only sees Live attempts; for Sandbox use the payer status page (Action 6). A journal entry already exists while the attempt is UNKNOWN → P1 defect; record both ids and stop.

### Goal 2 — Make the bank answer

**Action 4 · Make the bank answer normally again** *(wall: keeps **Rehearsal stage** glowing; pin moves to the rehearsal stage)*

- **Where:** Fake Rails portal → **Scenarios & chaos** (`https://127.0.0.1:8447/scenarios`), signed in as `tester_admin`; or with the admin session: `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy`.
- **Do:** select rail **Edfali** and under **Rail presets** press **Healthy**.
- **Enter:** nothing.
- **See:** the toast confirms the preset; Edfali now shows **Failure 0%** and all failure weights 0. The held Fake Rails transaction from Action 2 is still `AWAITING_ACTION` (we have not approved it).
- **Meaning:** if the bank stayed silent, asking it again would just time out once more; the bank must be able to answer before the inquiry can succeed.
- **If not:** preset will not apply → use the API call above; still 100% failure → you are looking at a different plane or the page is stale; reload the Scenarios & chaos page. Do not approve the transaction yet.

**Action 5 · Make the bank approve the held payment** *(wall: adds **Rehearsal bank hold/approve**; pin moves there)*

- **Where:** Fake Rails portal → **Transactions** (`https://127.0.0.1:8447/transactions`), or Admin portal → **Sandbox & Fake Rails → Fake Rails Accounts & Clearing → Transactions** tab (`http://127.0.0.1:8080/sandbox/fake-rails`), signed in as `dev-admin@payment-gateway.local`.
- **Do:** open the transaction row for your reference (`FK-EDFALI-…`), open its row actions, choose **Approve**, complete the confirmation/checklist, and press **Run action**. *(API equivalent: `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/transactions/<transactionId>/action` with body `{"action":"APPROVE"}`.)*
- **Enter:** the confirmation action `APPROVE`.
- **See:** the transaction becomes **PAID**, settled amount `125.0000`, and the held check is captured. The API returns HTTP 200 `{"ok":true,"transaction":{"status":"PAID","settled_amount_lyd":"125.0000",…}}`. The gateway attempt is still **UNKNOWN** until you ask.
- **Meaning:** the bank's real answer now exists; the gateway still has not asked for it, so nothing is guessed.
- **If not:** the row is not `AWAITING_ACTION` → check you opened the right reference and the Sandbox plane; if the action fails, verify the transaction is still open (not already paid/expired) and press **Run action** again.

**Action 6 · Ask the bank for the real answer** *(wall: adds **Inquiry window** and fills the **Twin books** with a balanced entry; pin moves to the inquiry window)*

- **Where:** payer status page, public (no sign-in): `http://127.0.0.1:8083/pay/status?attempt_token=<reference>&reference=<reference>` (replace both with your attempt reference); or the checkout page button **Check status now**; or the documented return call `GET http://127.0.0.1:8083/api/v1/return/<reference>`.
- **Do:** trigger one status check (open the status page or press **Check status now**). Do not press it repeatedly; the inquiry has a cooldown of about 10 seconds. Wait for the answer.
- **Enter:** nothing; if you use the status URL, paste the attempt reference into both `attempt_token` and `reference`.
- **See:** the attempt moves **UNKNOWN → VERIFYING → SUCCEEDED**. The status page now shows **Payment Complete** with a receipt. In the Sandbox books (Admin portal → **Sandbox Live Mirror → Sandbox Journal Entries**, `http://127.0.0.1:8080/sandbox/mirror/finance/journal-entries`) there is **1 journal entry** with **5 journal lines**, and debits equal credits at **126.5000 LYD** (125.0000 to the shop + 1.5000 fee).
- **Meaning:** the gateway trusts only a verified answer from the bank once the bank really has a result; it never guesses a payment into or out of existence.
- **If not:** the attempt stays `VERIFYING` or `UNKNOWN` → the bank still says pending: check in Fake Rails that the transaction is **PAID**, wait out the ~10 s cooldown, then use **Check status now** once more. Opening `GET /api/v1/return/<reference>` in a browser redirects to `http://localhost:5103/pay/status?…` and fails to load → known deploy bug: the redirect uses a dead address; replace `http://localhost:5103` with `http://127.0.0.1:8083` and open the status URL directly. Admin `POST /api/v1/admin/attempts/<attemptId>/inquire` answers 404 for Sandbox attempts (Live-only) — use the payer status/return path above. If the books show a second journal entry or a wrong amount, record both ids and stop.

**[Fold: How it works — the inquiry is the only door out of UNKNOWN]** Allowed moves out of UNKNOWN are only to `VERIFYING`, `SUCCEEDED`, `FAILED` (or itself); no worker or user can jump it straight to `SUCCEEDED` on a guess. The inquiry sends the flow's VERIFY phase to the bank; only a verified provider answer is finalised, and finalisation runs in one transaction that writes the balanced entry and uses the link's one slot. A failed/expired attempt that later succeeds is still booked as a late success; if the link slot was already used by another attempt, the money goes to **SUSPENSE_SETTLEMENT** plus a refund draft and a P1 case — never silently kept. Source: `backend-rs/crates/pg-domain-flow/src/transition.rs:34–130`; `backend-rs/crates/pg-flow-engine/src/finalize.rs:1–25,169–175`; `backend-rs/bins/core-rs/src/routes/checkout/confirm_writes.rs:1978–2030`.

**[Fold: Proof — Action 6]** `GET /api/v1/return/<reference>` → HTTP 302 to `/pay/status?attempt_token=…&reference=…` (the `Location` host is the known `localhost:5103` defect; `backend-rs/bins/checkout-edge/src/config.rs:44` default instead of the configured `http://127.0.0.1:8083`). In the walked example: `attempt_step_logs` shows `VERIFY | SUCCEEDED` around 20:02:27Z; attempt row `status = SUCCEEDED`; ledger `1` journal entry, `5` lines, debits = credits = `126.5000` (125.0000 + 1.5000 fee). Debit/credit lines live in `journal_lines`; the attempt→entry link is `journal_entries.ref_id`.

### Goal 3 — Prove a repeat cannot charge twice

**Action 7 · Repeat the exact same confirm request** *(wall: adds **Idempotency latch**; pin moves there. The wall now shows all six case-A plates solid)*

- **Where:** the documented confirm endpoint from Action 2: `POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/logs/<attemptId>/confirm`; then verify in Admin portal → **Sandbox Live Mirror → Sandbox Journal Entries** (`http://127.0.0.1:8080/sandbox/mirror/finance/journal-entries`, signed in as `dev-admin@payment-gateway.local`) and the attempt view.
- **Do:** send exactly the same confirm body a second time: `{"otp":"1234","idempotencyKey":"<the same key you used in Action 2>"}`. Then count: attempts on this link, journal entries and lines for this attempt.
- **Enter:** OTP `1234`; **the exact same idempotency key** from Action 2; same `<linkKey>` and `<attemptId>`.
- **See:** HTTP 200 `{"attemptId":"<same id>","status":"SUCCEEDED"}` (no new attempt id). Still **1 payment attempt** on the link, **1 journal entry**, **5 journal lines**, debits = credits = **126.5000 LYD**. No second charge, no second receipt.
- **Meaning:** the idempotency key names one request, and the single-winner rules make a repeat return the original answer instead of moving money again.
- **If not:** a second journal entry or a second attempt appears → P0 money defect *(P0: the most severe defect class)*: do not retry further; record link key, attempt id, both entry ids and stop. Your repeat is refused with `ATTEMPT_TERMINAL` or similar only if you changed the idempotency key — a new key is a new request and terminal-state protection refusing it is correct, not a second charge. If the API times out on the repeat, call `GET /api/v1/pay/<linkKey>/logs/<attemptId>` to confirm the attempt is still `SUCCEEDED` and entry count is still 1 before trying anything else.

**[Fold: How it works — why repetition is safe]** Three locks work together: (1) the confirm handler looks up the existing attempt by `(link, idempotency_key)` and replays its stored result instead of running the flow again; (2) the **attempt group** (the latch from Home) enforces `attempt_groups_single_success CHECK (success_count <= 1)` and a unique `(link_id, customer_fingerprint)`, so two parallel tries cannot both succeed; (3) finalisation takes a single-writer **FINALIZING** claim *(a temporary "being booked" mark)* inside one transaction and either posts the balanced entry and advances the link slot or routes to **SUSPENSE_SETTLEMENT**. Source: `backend-rs/bins/core-rs/src/routes/checkout/confirm_writes.rs:576–629`; `backend-rs/db/schema-snapshot.sql:3030,10432–10435`; `backend-rs/crates/pg-flow-engine/src/finalize.rs:1–25,112–175`.

**[Fold: Proof — Action 7]** Second `POST …/confirm` with the identical body and `idempotencyKey` returns HTTP 200 with the same `attemptId` and `status:"SUCCEEDED"`. In the walked example the key was `confirm-case-a-1797969668`. Database: `payment_attempts` count for the link stays 1; `journal_entries` for the attempt stays 1; `journal_lines` stays 5; sum of debits = sum of credits = 126.5000. No `journal_entries` row with a new id appears.

## 2.3 What you proved — and what would be a real failure

**You proved:** a timeout on the money-moving call is recorded as **UNKNOWN**, not as paid or failed; the bank held the money; after the bank approved and was asked, the payment resolved to **SUCCEEDED** with one balanced book entry (126.5000 = 125.0000 + 1.5000); and repeating the identical request returned the original answer with no second attempt, entry or charge.

**A real failure to report immediately:** any second journal entry or second attempt on that link; an attempt marked `SUCCEEDED` while the bank transaction is not PAID; money leaving or entering the books without balanced lines; or a repeat producing a new attempt id.

**Next:** [Case B — The confidential file](#case-b) (a different failure: the wrong people seeing a sensitive file) — or jump to any outline on the top strip.

### Obstacles met in Case A (surface notes, with fixes)

- **Initiate response says `"status":"SUCCEEDED"`.** That is the INITIATE step result, not the attempt; the attempt is `AWAITING_CUSTOMER` until the code is confirmed. Read attempt state from `GET /api/v1/pay/<linkKey>/logs/<attemptId>`. *(Recorded wording/contract bug for Phase 4; does not change money.)*
- **Return redirect goes to `http://localhost:5103`.** Nothing listens there. Replace the host with `http://127.0.0.1:8083` and open `/pay/status?attempt_token=<reference>&reference=<reference>`.
- **Admin Chaos page has only Healthy / Flaky / Outage.** Use the Fake Rails portal Scenarios & chaos page or the control API shown in preparation Action 3.
- **Admin attempt inquiry 404 for Sandbox attempts.** Use the payer status/return inquiry for Sandbox; the admin route only sees Live attempts.
- **Fake Rails `/ready` returns the web page via the portal address.** Use `/health` for JSON; `/ready` works only on the daemon's loopback address.
- **Data Lab live actions do not work yet.** Reason: no server-side credentials and wrong request shapes in the old build; use the by-hand way. **Built in Phase 4.**
- **Old walkthrough addresses `5101–5104` are dead.** Use the addresses printed in this script (`:8080`, `:8082/:8085`, `:8083/:8086`, `:8447`).

---

# 3. CASE B — The confidential file

**Top strip:** `THE PART WALL · You are here: the red room · red tag: "A suspicious-payment file could reach the wrong person — or tip off the shop" · solid: shop, gateway, bank · outlines: 18`

**Wall picture at case start (in words).** The same wall, now turned to the back office. A red room sits behind a heavy door marked **AML-CONFIDENTIAL**; in its wall is a one-way mirror looking out at the repayment rail. Four outlines glow around it: **Red confidential room**, **Role badge lock**, **One-way mirror**, **Marker on the payment**. The brass pin reads **You are here: the red room**. As you complete the four views below, those outlines become solid plates; the wall strip keeps every plate for both cases.

**What you will prove.** A confidential anti-money-laundering case exists and is visible to an authorised compliance reviewer; a staff member without AML confidential authority (role **OPERATOR**) cannot see the AML menu, is bounced from the AML route and is refused by the API; the merchant that owns the held payment can see only its own ordinary payment status (`AML_HOLD` substatus) and cannot read the confidential case, the rule that triggered it, the reviewer notes or the admin API.

**Name the missing part before you act.** *(A prediction question; nothing recorded as a product result.)*

- **Where:** this page (UAT Studio → Case B; no app sign-in needed), the wall picture above the walk. **Do:** choose the one missing part for "A suspicious-payment case is opened. What must stand between the file and everyone else?" **Enter:** choose **A**, **B** or **C**. **See:** your choice is acknowledged; the true answer appears and the four outlines for this case (**Red confidential room**, **Role badge lock**, **One-way mirror**, **Marker on the payment**) glow on the wall. **Meaning:** confidentiality is not politeness; it is a lock on the room plus a curtain over the window. **If not:** the options do not render → reload the page. *(Options: A — "A note asking staff not to tell anyone." B — "A locked room with named key-holders, a second lock at every door, and a one-way mirror that shows the shop only its own payment row." C — "Delete the case so nobody can see it.")* **Answer shown:** **B**. The lock is enforced twice (edge and core), on the menu, on the route and on the API; the shop sees only its own ordinary payment status and is never told why.

## 3.1 Get ready — two ways, one check

**You will need three viewpoints and one existing confidential case:**

| Who | Account / evidence | Why |
|---|---|---|
| Authorised reviewer | `dev-admin@payment-gateway.local` (COMPLIANCE, maker+checker, has `aml.read_confidential`, `aml:read`, `aml:write`) | The legitimate viewer |
| Unauthorised staff | `uat.operator@pg.dev` (OPERATOR, ACTIVE, MFA off, 8 non-AML authorities; no `aml:*`, no `aml.read_confidential`) | The wrong-role colleague |
| Owning merchant | Merchant owner of the case's subject merchant: `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly` (role MERCHANT_ADMIN — the shop's owner-level role — ACTIVE) for merchant `Zainab Al-Ghariani Foodstuffs - Misrata` | The person the case is about |
| The confidential case | Case reference `AML-00021565` — id `10be6c18-d37b-747e-8889-000000021565`, subject payment attempt `PA-MXVMDH1X-9D1A69552A` (`10be6c18-d37b-747e-8889-0000000137a4`), amount `19530.0000 LYD`, rule `AML-SINGLE-LARGE-SYNTHV1`, severity HIGH, status `IN_REVIEW`, `confidential: true`, merchant `Zainab Al-Ghariani Foodstuffs - Misrata` | The record |

Passwords are handed to you privately; none is written in a file or screenshot. The merchant owner is a synthetic account whose password is not handed over; the real **Forgot password** flow below sets one for you. The operator account must exist on the test server; if the database was reset, the operator must provision `uat.operator@pg.dev` first (Admin invite + accept flow, or documented `core-rs admin create`; a Phase 4 fixture will guarantee it). Never substitute `dev-admin` / `dev-checker` / `super-admin-*` for the operator: all carry wildcard `*` and `aml.read_confidential`.

### By hand (opens first)

**Step B0 · Make the owning merchant's sign-in usable (only if its password is unknown)**

- **Where:** Merchant portal, `http://127.0.0.1:8085/` (or `http://127.0.0.1:8082/`), signed out; the public sign-in page's **Forgot password** link. Maildev inbox: `http://127.0.0.1:1080/`.
- **Do:** on the Merchant portal sign-in page press **Forgot password**, enter `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`, submit; open Maildev and read the newest reset-code email for that address; return to the Merchant portal's reset page, enter the 6-digit code and choose a new password you keep to yourself (never write it in this walkthrough); then sign in as that merchant. The sign-in step will ask for a **Verification code** — open Maildev again, read the latest **Your sign-in code** email, and enter the 6-digit code.
- **Enter:** email `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`; the 6-digit codes from Maildev; your chosen private password.
- **See:** after the reset, the Merchant portal accepts your new password, sends **Your sign-in code**, accepts the 6-digit code and lands on the merchant portal signed in as that merchant (`Zainab Al-Ghariani Foodstuffs - Misrata`).
- **Meaning:** you hold the third viewpoint — the person the case is about — without any synthetic password being handed out or written down.
- **If not:** no email arrives in Maildev → check Maildev is at `http://127.0.0.1:1080/` and refresh; email sending is enabled (SMTP on `127.0.0.1:1025`). Rate-limited on sign-in (`MFA rate-limited`) → wait for the cooldown; a sign-in code is valid for 5 minutes, request another from the sign-in screen if needed. Wrong code → request a fresh code and use the newest email only.

**Step B1 · See the confidential file as the authorised reviewer**

- **Where:** Admin portal, `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local`. Menu **AML & Compliance → AML Cases**; direct link `http://127.0.0.1:8080/aml/cases`.
- **Do:** open the **AML Cases** page. Without using the search box, scan/clear filters until you find the row whose Case reference is `AML-00021565` (any row with the **AML-CONFIDENTIAL** badge and a **Review** action will do). You may open its details drawer if you want, but note the blocked line below.
- **Enter:** nothing. **Do not type the case reference into the search box:** today the case-reference search returns 0 rows while the unfiltered list contains the case (known defect; scan the queue instead).
- **See:** the page header is **AML Cases** with badge **AML-CONFIDENTIAL** and the warning `AML-CONFIDENTIAL · This queue is restricted to Compliance, MLRO and authorised AML reviewers. Never disclose case details to the merchant or payer.` The **AML case queue** table has columns **Case, Subject, Severity, Status, Rule, Amount, SLA due, Reviewer, Review**. Your row shows **AML-00021565**, subject `زينب الغرياني للمواد الغذائية - مصراتة`, severity `HIGH`, status `IN_REVIEW`, rule `AML-SINGLE-LARGE-SYNTHV1`, amount `19,530.00 LYD`, and the **AML-CONFIDENTIAL** badge. Opening the row's details is expected to show **Case context**, **Investigation context**, **Confidential evidence** and **Propose resolution** — **blocked today** (the detail request returns HTTP 500; see the obstacle note at the end). The list alone already proves the authorised role can see the confidential record.
- **Meaning:** the authorised reviewer sees confidential AML data; this is the control that makes the two refusals below meaningful.
- **If not:** redirected to **Dashboard** → you signed in with the wrong account (the operator has no AML access). Page loads but no rows → clear filters (the seeded database holds about 133 cases; a fresh empty database has none). Opening the drawer spins or shows an error → the known detail 500 below; the queue list is the proof for this step.
- **Wall:** adds **Red confidential room**; pin moves there.

**Step B2 · Try to see it as the wrong-role staff member**

- **Where:** a separate browser profile or private window at Admin portal `http://127.0.0.1:8080/`, signed in as `uat.operator@pg.dev` (role OPERATOR). Direct link under test: `http://127.0.0.1:8080/aml/cases`.
- **Do:** first look at the left navigation; then type the AML Cases address directly into the address bar and press Enter. Then, with the same operator session, call the AML API (browser address bar or curl with the operator session token — never paste the token into a file): `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565`, `GET /api/v1/admin/aml/cases` and `GET /api/v1/admin/aml/rules`. Also call `GET /api/v1/admin/operator-cases/10be6c18-d37b-747e-8889-000000021565`.
- **Enter:** the address `http://127.0.0.1:8080/aml/cases`; the case id above in the API calls.
- **See:** the navigation has **no AML & Compliance section** (no AML Cases, Screenings, Rules or Reports links). Typing the direct URL lands you on **Dashboard** instead of the queue, with zero page errors. Each AML API call answers HTTP **403** with body `{"code":"EDGE_AUTHORITY_DENIED","message":"The supplied administrative session does not carry the required authority","details":{"required":["COMPLIANCE","MLRO","aml:read","aml:write"]}}`. The operator-cases call answers HTTP **404** `OPERATOR_CASE_NOT_FOUND` — the ordinary staff ticket endpoint does not expose this AML case either.
- **Meaning:** wrong-role staff cannot read confidential AML data through the menu, the direct route, the AML API or the ordinary case endpoint; the refusal happens at the edge and in core policy, not only by hiding a link.
- **If not:** the operator sees AML pages or any of these calls returns 200 → **P1 confidentiality bug**; record the account, role, authorities and response body and stop. If the account does not exist after a database reset → the operator fixture is missing; have `uat.operator@pg.dev` provisioned (role OPERATOR) and do not substitute a wildcard admin.
- **Wall:** adds **Role badge lock**; pin moves there.

**Step B3 · Look as the merchant it concerns**

- **Where:** Merchant portal, `http://127.0.0.1:8085/` (or `:8082`), signed in as `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly` (from Step B0). Menu **Payments**; direct link `http://127.0.0.1:8085/portal/payments`.
- **Do:** open **Payments**; find the row whose reference is `PA-MXVMDH1X-9D1A69552A` (use the table's filter/search if present, or scan). Then with the same merchant session try the admin AML API on the admin address: `GET http://127.0.0.1:8080/api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565`; and on the merchant edge: `GET http://127.0.0.1:8085/api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565`.
- **Enter:** the reference `PA-MXVMDH1X-9D1A69552A`.
- **See:** the payment row shows status **CREATED** and substatus **AML_HOLD** (the API row is `{"reference":"PA-MXVMDH1X-9D1A69552A","status":"CREATED","substatus":"AML_HOLD","customerLabel":"094****863"}`). It carries only normal merchant fields (reference, rail, provider, status, amount, commission, net, customer, application, dates). It contains **no** case reference, no `triggerReason`, no `reviewerNotes`, no severity inputs and no `confidential` flag. The admin-address API call with the merchant session answers HTTP **401** `AUTH_INVALID` (wrong session audience for the admin door); the merchant-edge call answers HTTP **404** (no such route on the merchant edge). Merchant report templates marked `requires_confidential_aml` are excluded from the merchant catalog.
- **Meaning:** the person the case is about sees only that their own payment is on hold; the confidential evidence, triggering rule and reviewer notes stay hidden, honouring the do-not-tip-off rule.
- **If not:** the merchant sees case notes, the rule name or reviewer fields, or gets a 200 from an admin AML route → **P1 confidentiality bug**; record the keys/endpoint and stop. Sign-in says the code is rate-limited → wait for the cooldown, or use the newest sign-in code email within its 5-minute window. Payment row not found → check the reference is exact; the payment is `CREATED` at this stage, not `SUCCEEDED`.
- **Wall:** adds **One-way mirror**; pin moves there.

**Step B4 · Confirm the same record behind two different views**

- **Where:** Admin portal `http://127.0.0.1:8080/aml/cases` signed in again as `dev-admin@payment-gateway.local`. Optional read-only database check (only if you have database read access; otherwise stay on the two screens).
- **Do:** look again at the `AML-00021565` row in **AML Cases** and read its badge, status, severity, rule and amount. If you can run a read-only query, run: `select id, subject_id, status, severity, confidential, trigger_reason from aml_cases where id = '10be6c18-d37b-747e-8889-000000021565';`
- **Enter:** nothing; the case id above only in a read-only query.
- **See:** the Admin list shows the **AML-CONFIDENTIAL** badge, the restricted banner, **IN_REVIEW**, **HIGH**, **AML-SINGLE-LARGE-SYNTHV1**, `19,530.00 LYD`. The database returns one row: `IN_REVIEW | HIGH | t | AML_RULE:AML-SINGLE-LARGE-SYNTHV1` (the columns are `subject_id`, `status`, `severity`, `confidential`, `trigger_reason`; the human `case_ref` is computed by the API, not stored as `case_ref`). The merchant view you captured in Step B3 contains none of these keys.
- **Meaning:** it is the same record: confidential and visible to the authorised reviewer, stripped to an ordinary on-hold payment row for the owning merchant.
- **If not:** the DB row shows `confidential = false` → pick another confidential case from the queue (or the fixture case is wrong). The merchant response carries any extra AML fields → log a confidentiality defect and stop. No database access → the two screens (B1 and B3) already show the contrast.
- **Wall:** adds **Marker on the payment** (the `AML_HOLD` tag on the shop's own row); the four Case B plates are solid.

### Data Lab (quick) — one click away

**Not working yet — built in Phase 4.** Reason: the old Data Lab has no server-side credentials and no AML case action at all; every live action fails on the deployed test server. Use **By hand** above today.

When Phase 4 builds it, the read-only action will be **Find one confidential AML case and record who must not see it**:

- **Where:** UAT Studio → Data Lab (the Case B drawer). **Do:** press **Run**. **Enter:** nothing. **See:** a result card (non-confidential identifiers only) showing `{caseId, caseRef, subjectReference, merchantEmail, confidential: true, allowedRole, deniedRole}` and the list:
  > *Data Lab just did these for you:* found the seeded confidential case (`10be6c18-…21565` / `AML-00021565`), identified the owning merchant account and the non-AML OPERATOR account, and pre-filled the three comparisons below.
- **Meaning:** removes the lookup and account check, not the proof: you still sign in by hand at the three viewpoints.
- **If not:** action reports missing operator account → it will create the non-confidential OPERATOR test account through the documented admin flow (or the Phase 4 fixture ensures it). Action never exposes case evidence or reviewer notes in its output.
- **Same ready check:** the UAT's read-only service checks (never signing you in) are: `GET /api/v1/admin/aml/cases?page=1&pageSize=50` as the compliance service session returns a row with `confidential: true`; the same request as the operator session returns 403; the owning merchant session's payments row has `substatus: "AML_HOLD"` and no confidential keys. You still perform the three sign-ins by hand.

### You are ready when — the same check for both ways

You are ready when:

- as `dev-admin@payment-gateway.local` you see **AML Cases** with the **AML-CONFIDENTIAL** banner and the `AML-00021565` row (status **IN_REVIEW**, severity **HIGH**, rule `AML-SINGLE-LARGE-SYNTHV1`, amount `19,530.00 LYD`);
- as `uat.operator@pg.dev` the **AML & Compliance** section is absent, `/aml/cases` lands on **Dashboard**, and the AML API answers **403** while the operator-cases call answers **404**;
- as the owning merchant account you see the payment `PA-MXVMDH1X-9D1A69552A` with status **CREATED** and substatus **AML_HOLD**, and no confidential case data.

**Second run:** this case changes nothing in the data (except the merchant's password if you reset it in B0); run it again at any time by signing the three accounts in again. The Data Lab action is read-only and repeatable.

### What you proved — and what would be a real failure

**You proved:** one confidential record (`AML-00021565`, `confidential: true`, `IN_REVIEW`, `HIGH`, rule `AML-SINGLE-LARGE-SYNTHV1`) is visible to an authorised compliance reviewer; the OPERATOR account without AML confidential authority is refused by menu, route and API; the owning merchant sees only its own ordinary payment status `AML_HOLD` with none of the confidential fields.

**A real failure to report immediately:** the OPERATOR account seeing any AML screen or getting any non-403 answer from the AML API; any merchant response containing `triggerReason`, `reviewerNotes`, `confidential` or a case reference; any staff role without the permitted authority getting a 200 on an AML case or rule; the merchant catalog exposing a `requires_confidential_aml` report template.

**[Fold: How it works — the two locks and the one-way mirror]** The room has two independent locks: the admin edge refuses the route unless the session carries one of `COMPLIANCE`, `MLRO`, `aml:read`, `aml:write` (source `backend-rs/bins/admin-edge/src/routes.rs:933–943`), and the core repeats the check on every AML read (`has_confidential_aml_access`, `backend-rs/bins/core-rs/src/routes/admin_aml.rs:334–363`). The ordinary staff-case API hides confidential cases (the walk got 404 `OPERATOR_CASE_NOT_FOUND`; confidential case types are also refused with 403 `CASE_CONFIDENTIAL` in `operator_cases.rs:8,969–972`). The one-way mirror is the **tipping-off guard** (`pg-domain-comms/src/tipping_off.rs:66–84,146–205`) plus query scoping: the merchant payments read selects only merchant fields, no AML join; merchant report templates flagged `requires_confidential_aml` are filtered out (`merchant/report_catalog.rs:1554–1559`, `merchant/report_writes.rs:4829`). Source: `admin_aml.rs:1–15`; `admin_operations/support.rs:214`.

**[Fold: Proof — the refusals and the same record]** Operator API: `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` → `403 {"code":"EDGE_AUTHORITY_DENIED","message":"The supplied administrative session does not carry the required authority","details":{"required":["COMPLIANCE","MLRO","aml:read","aml:write"]}}`; same 403 for `/api/v1/admin/aml/cases` and `/api/v1/admin/aml/rules`. Operator cases: `GET /api/v1/admin/operator-cases/10be6c18-d37b-747e-8889-000000021565` → `404 OPERATOR_CASE_NOT_FOUND`. Merchant session on the admin edge: `401 AUTH_INVALID` (wrong audience); on the merchant edge `/api/v1/admin/aml/cases/…` → `404` (no route). Merchant payment row API: `{"reference":"PA-MXVMDH1X-9D1A69552A","status":"CREATED","substatus":"AML_HOLD","customerLabel":"094****863"}` — no confidential keys. Database check: `select id, subject_id, status, severity, confidential, trigger_reason from aml_cases where id='10be6c18-d37b-747e-8889-000000021565'` → `IN_REVIEW | HIGH | t | AML_RULE:AML-SINGLE-LARGE-SYNTHV1` (`case_ref` is computed by the API). Authorised list: `GET /api/v1/admin/aml/cases?page=1&pageSize=3` includes `{"id":"10be6c18-d37b-747e-8889-000000021565","caseRef":"AML-00021565","confidential":true,…}`.

### Obstacles met in Case B (surface notes, with fixes)

- **AML case detail returns HTTP 500 (blocks the drawer).** `GET /api/v1/admin/aml/cases/<id>` fails because the server reads one database column (`ref_type`) as plain text while PostgreSQL returns an enum; the list works because it does not read that column. **Blocked until the Phase 4 work package fixes it** (select `ref_type::text AS ref_type` and add a Rust test). Meanwhile the **AML Cases** queue and its **AML-CONFIDENTIAL** banner prove authorised visibility; do not report the 500 as "no data".
- **Searching the AML queue by `AML-00021565` returns 0 rows.** The unfiltered queue contains it. Scan/clear filters; the search mapping fix is a Phase 4 work package.
- **The synthetic merchant's password is unknown.** Use Step B0's real **Forgot password** flow with the Maildev inbox, or use the Phase 4 handed-over fixture account. Never write the password in any file or screenshot.
- **`uat.operator@pg.dev` was created during the truth walk and is not in fresh resets.** The operator must provision that OPERATOR account (invite + accept, or documented admin create) or the Phase 4 fixture must create it. Never replace it with a wildcard admin.
- **Data Lab has no confidential-AML action today and its live actions fail.** Use the by-hand views; the read-only action above is **built in Phase 4**.

**End of Case B.** Back to [Home — the bare rail](#home) or open any outline on the wall strip.
