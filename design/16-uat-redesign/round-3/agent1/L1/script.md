# L1 script — One shop, one week

Screens are in this order: **Home** → **Case A (Days 1–4)** → **Case B (Day 5)**. Each page can be opened by direct link and stands alone; every page ends with one **Next** link. Every bold term on its first appearance on a page shows its short meaning as a chip beside the word; clicking the chip opens the full meaning and the Rust reference. The short meaning is written here at the first appearance only; later pages show the same chip automatically and link back instead of repeating the explanation. Navigation controls (Next, Jump anywhere links, Switch to Data Lab, folds, term chips) only open a destination; every task action is written as an action block with all six facts.

---

## Screen 1 — Home: One shop, one week

**On screen:** one readable column, no cards. Top line: `You are at: Home · Monday, before opening`. A single primary button near the top and repeated at the bottom: **Start Day 1: open the shop's test counter**. Below the opening story is one drawn **week strip** (described below). Further down is the walking tour of the building, the promises written on the pad cover, and two folds: **Jump anywhere** and **Test server facts and honest limits**.

### What the tester reads

**Monday, 08:30. You unlock a small shop.**

In this system a shop is a **merchant** (business that receives the buyer's money). Its customer is the **buyer (payer)** (person paying for something at checkout). Between them sits what you are learning: a **payment gateway** (platform that safely moves money between buyer, shop, bank).

On the counter lies a **carbon-copy pad**. You will keep one slip from it from Monday to Friday. Every time something touches the money, a new carbon sheet slides under the slip and a stamp lands on its front: buyer copy, shop copy, gateway copy, bank copy, money-book copy, and sometimes a sealed compliance copy. Nothing is erased; a later stamp sits beside an earlier one.

A buyer wants to pay **125.0000 LYD** (the Libyan dinar, the test currency) for an item. You write her a **payment link** (reusable request for a fixed amount of money) — a public web address she opens in the **checkout portal** (public page where a buyer pays). You watch your shop from the **merchant portal** (shop owner's web app for links and money). Gateway staff work in the **admin portal** (staff web app for operating the gateway). The bank itself is a **provider (bank / rail)** (external service that actually moves the money). On this machine there are 20 named **provider families** (named group of provider contracts), such as Edfali. Because this is a test machine, the bank is played by **Fake Rails** (local pretend bank used for safe testing), an **emulated provider** (fake provider that never touches real money). The **Fake Rails portal** (tester web app for the pretend bank) lets a tester see what the pretend bank received.

The buyer chooses a **rail** (one payment method a buyer can choose), Edfali. A **gateway** (configured connection to one provider family) and a **route** (active path from one rail to one gateway) connect that choice to Fake Rails. The buyer's try to pay is a **payment attempt** (one try by a buyer to pay a link). It gets a **link key** (public identifier printed on a payment link, for example `sbx_...`) and an **attempt reference** (human-readable name of one payment try, for example `PA-...`). Your shop is represented by an **application** (shop's named software integration) and a **wallet** (shop's money account inside the gateway).

Everything here happens on the **test server** (non-production machine for all guided testing actions): never production, never real cards or real money. This machine is a **testing server** (non-production host allowed to use emulators on Live). It has two separate counters: the **Live plane** (real-product plane holding real test data) and the **Sandbox plane** (separate copy of the gateway for safe practice), whose link keys start `sbx_` and whose rows never mix with Live. A Sandbox badge on a screen tells you which counter you are at.

This walkthrough runs in the **UAT Studio** (guided test walkthrough and preparation helper). It guides; it never clicks, pays, approves, resets or signs in for you. Every preparation can be done **by hand** (the product screens; this way opens first) or by **Data Lab** (quick preparation actions on the test server). Data Lab only prepares data or a fault; you still do the action being studied. Engineering detail sits in a **fold** (collapsible engineering detail); nothing you must do is ever only inside a fold. Every task is written as an **action block** (the six facts needed to perform one action): **Where**, **Do**, **Enter**, **See**, **Meaning**, **If not**.

### What the tester sees: the week strip

Under the opening story is one long ruled paper strip clipped to the pad, drawn as a single band (on a narrow screen it folds into a vertical strip). Five tabs sit on it, left to right:

- **Monday · Day 1 — Set up the test counter.** Link opens Case A preparation. Stamp area empty.
- **Tuesday · Day 2 — The bank goes quiet.** Link opens Case A Step 1. Shows an empty brass "waiting" clip where the payment will be held.
- **Wednesday · Day 3 — The bank answers.** Link opens Case A Step 4. Shows an empty round stamp outline.
- **Thursday · Day 4 — The same request returns.** Link opens Case A Step 6. Shows an empty "one receipt" mark.
- **Friday · Day 5 — The sealed envelope.** Link opens Case B. Shows a small sealed envelope addressed to the neighbouring stall, Zainab Al-Ghariani Foodstuffs - Misrata.

The strip changes only when the server's read-only check confirms a real event: a day tab gets stamped and the matching carbon copy slides under the slip. You never tick or stamp anything yourself.

### An everyday payment, start to finish

The buyer opens the link and sees the allowed rails from the **guard pipeline** (ordered safety checks before a payment starts). She chooses Edfali and enters her mobile number. The guard pipeline checks the link, application and wallet status, merchant posture, daily ceiling, self-payment, **screening** (checking a person or merchant against lists), velocity limits, AML rules and the link slot, all before money can move. The gateway then calls the bank's script. The attempt begins as **CREATED** (attempt exists but nothing sent yet), then **AWAITING_CUSTOMER** (waiting for the buyer to enter the one-time code). The buyer enters the **OTP** (one-time code the buyer enters to approve payment). The attempt moves to **VERIFYING** (asking the bank whether the payment settled). If the bank says yes, it becomes **SUCCEEDED** (money was captured and booked exactly once); one **journal entry** (one balanced money event in the books) is written in the **double-entry ledger** (bookkeeping where every line has an equal opposite line), and the link closes. If the bank goes silent, the attempt becomes **UNKNOWN** (we do not know if money moved yet); nobody guesses.

**Fold — How it works: the stamp shelf.** Collapsed by default. It shows all 14 attempt states with their short meanings: `CREATED`, `INITIATING` (request sent, no reply yet), `AWAITING_CUSTOMER`, `AUTHORIZING` (provider is approving the payment), `VERIFYING`, `UNKNOWN`, `SUCCEEDED`, `FAILED` (provider refused or payment could not complete), `EXPIRED` (payment session ran out before completion), `CANCELLED` (buyer or merchant stopped the attempt), `BLOCKED` (gateway guard refused the attempt up front), `PARTIALLY_REFUNDED` (some, not all, of the captured money returned), `REFUNDED` (all captured money was returned), `DISPUTED` (buyer's bank opened a chargeback case). It also lists substatuses (a second label under the main status): `AML_HOLD` (compliance has paused this payment for review), `AML_VOID` (compliance rejected the payment and voided it), `SUSPENSE_SETTLEMENT` (money arrived after the slot was already used), `FINALIZING` (final books are being written), `OPERATOR_RESOLVED_SUCCEEDED` and `OPERATOR_RESOLVED_FAILED` (staff inquiry proved success or failure). It marks which moves are allowed and shows forbidden moves as walls with reasons (for example, after `CANCELLED` there is no way out; `FAILED` and `EXPIRED` can still move to `SUCCEEDED` through late-success handling). **Pass/check:** read-only probe returns the 14 statuses from the server's status reference and the success-rate rule: successes are `SUCCEEDED`, `PARTIALLY_REFUNDED`, `REFUNDED`, `DISPUTED`; counted adds `FAILED` and `UNKNOWN`.

### Six promises written on the pad cover

**One sale charges once.** A repeated initiate or confirm carries the same **idempotency key** (caller's unique name for one request), and an **attempt group** (container that allows only one winning try) allows only one success. Proven on Day 4 in Case A.

**If the bank is silent, nobody guesses.** The slip is stamped `UNKNOWN` and stays uncharged until a verified inquiry settles it. Proven on Day 2 in Case A.

**Every dinar has an equal opposite line.** Each money event is a journal entry made of **journal lines** (one debit or credit inside a journal entry) on **GL accounts** (named bucket where the books keep money). The book is append-only. Proven on Day 3 in Case A.

**Two different people agree before sensitive changes.** An **approval** (permission slip that a second person must check) needs a **maker** (person who proposes a change) and a different **checker** (different person who approves the change): the **four-eyes** rule (rule that two different people must agree). Proven in the Two-key cabinet room.

**Compliance papers stay sealed, even from the person concerned.** **AML** (anti-money-laundering checks and controls) papers are **confidential AML data** (sensitive AML case data limited to compliance roles); the **tipping-off guard** (rule stopping us telling a suspect they are reported) keeps them out of messages. Proven on Day 5 in Case B.

**Evidence stays safe and can be restored.** Files are encrypted, the permanent record says who did what, and copies are trusted only after a practice restore. Proven in the Safety cabinet room.

### Walk around the building behind the counter

The slip shows one path; around the counter are the rooms that keep the shop open. Each room has its own page reachable from **Jump anywhere**, and each page explains itself when opened directly.

**The building and its machines.** A single **core service** (main Rust server that enforces all rules) runs on the test server, with a separate Sandbox copy. In front of it stand three **edges** that check requests first: **admin edge** (server layer that checks staff requests first), **merchant edge** (server layer that checks merchant requests first) and **checkout edge** (public server layer for payers). Inside, it owns the database rules (PostgreSQL 18, schema version 54, 83 migrations), the ledger and **background workers** (loops that retry and finish work outside requests; 30 exist, 29 run live). The **deploy engine (`pgctl`)** (tool that builds, provisions and verifies the deployment) lays out the whole machine: a **firewall plan** (host rules controlling which ports are reachable), a **deployment state backup** (encrypted copy of deploy secrets, certificates and state), the **QA gate / verification** (automated checks that prove the stack is healthy), and **mTLS** (two-way certificate proof between internal services) between the core, edges, vault on port 4095 and backup daemon on port 4090. Boot refuses a wrong schema, a wrong plane or an invalid provider policy. The deployed release and commit are listed in the Test server facts fold so you know what you are testing.

**The four shopfronts.** The buyer uses the Checkout portal, the shop uses the Merchant portal, staff use the Admin portal, and testers use the Fake Rails portal; this guide lives in the UAT Studio. All four portals share one design system, **@pg/ui** (shared portal component library). The Checkout portal also carries the **sandbox inspector** (checkout-side helper for sandbox testing) on Sandbox links, and the Merchant portal includes **POS terminals** (shop counter card machines) with a **POS screen** (customer-facing display) that streams and can be cancelled. The Admin portal also has global search across merchants, attempts, cases and other records, including Arabic names.

**The rail rack and the rule gate.** Before money moves, the guard pipeline runs its 22 checks: link state, application and wallet status, merchant posture, daily ceiling, self-payment, screening, velocity, AML rules and slot reservation. A refusal makes a `BLOCKED` attempt with a clear reason and no junk ledger entry. Behind it sits the rack of 20 **provider families** (named group of provider contracts), each a gateway with sealed provider credentials (API keys and secrets the gateway uses to call the bank), a **flow** (bank conversation script for one gateway) built from 10 **flow phases** (named section of the bank conversation) and 6 step types, and a **step timeout** (maximum wait before a bank step is unknown). **Provider policy** (rules deciding which provider type may run where) checks deployment environment, execution plane, provider source and provider environment; the 20 local providers are emulated, allowed on this testing server because its testing-server status is proven by a signed attestation (an attestation is that signed proof); production allows only an **official provider** (real external bank or wallet provider), and allowing official sandbox providers on Live is off by default. A route's **health state** (whether a route or gateway may be used now) is `HEALTHY` (working), `DEGRADED` (partly failing, careful sampling) or `OPEN_BREAKER` (paused by the circuit breaker); the **circuit breaker** (automatic pause for a failing payment path) hides an open route from checkout and opens an **operator case** (staff work ticket for an operational problem).

**The practice counter.** Beside the Live counter runs the Sandbox copy with its own database and its own 20 emulated providers. The **practice counter** uses Fake Rails with 20 provider families, 5 **chaos presets** (named fault settings for a Fake Rails rail), 10 **failure modes** (specific ways a bank call can fail), pretend accounts, holds, clearing, statements and webhooks. The sandbox inspector sits on Sandbox checkout pages; the **sandbox workspace** (its wallet, application and payable links) is what Day 1 seeds, and nothing there touches Live rows. The separate Sandbox copy of the **core service** refuses to start against the Live plane, and Live is allowed to use emulated providers only because this machine is an attested testing server.

**The shop's account before Monday.** Your shop joined through a **join request** (merchant's application to join the platform), named its **beneficial owners** (real people who own or control a merchant), and uploaded **KYB documents** (evidence uploaded to prove business identity) as part of **KYB** (knowing the business before approving a merchant). Documents go into the **object storage (vault)** (encrypted shared store for files and evidence); background scanning puts infected files into **quarantine** (safe isolation of a suspicious file). Staff approve with four-eyes, and the shop signs in by email or Google, verifies email, resets passwords and uses **MFA** (extra sign-in code sent to email or phone) where required.

**The money book.** A successful sale writes one journal entry with balanced journal lines on GL accounts (11 account types such as treasury, merchant wallet, platform income, suspense). Each account is split into **shards** (parallel slices of one ledger account), each shard keeps a **checkpoint** (proof of a shard's balance at one sequence), and an **invariant check** (server test that books still balance) proves sums match and sequences have no gaps. **Commission** (gateway's fee for processing a payment) follows a profile; the **fee bearer** (who pays the service fee) decides whether the shop absorbs it or the buyer pays a **surcharge** (extra amount added for the payer). **Settlement** (moving cleared money into the merchant's wallet) is the final leg into the shop's wallet.

**Money out and coming back.** A **cash-out** (merchant asks to withdraw wallet money) passes approval and posts treasury legs. A **refund** (returning captured money to the buyer) reverses the entry proportionally or fully. An **adjustment** (manual ledger correction or chargeback posting) covers refunds, chargebacks, manual credits/debits and cash-out subtraction. A **dispute / chargeback** (buyer's bank challenges a payment) has deadlines, evidence attachments, a reserve posting and outcomes `WON` (our evidence accepted), `LOST` (chargeback stands) or `EXPIRED` (deadline passed); the Sandbox simulator only accepts `WON` or `LOST` with notes and no evidence upload. **Reconciliation** (comparing our records with a bank statement) imports `CSV` (comma-separated text), `MT940` or `CAMT.053` (standard bank statement file formats) files from a **statement source** (configured place to fetch statements from) into a **statement run** (one import attempt of a statement file); results are `MATCHED` (agrees), `AMOUNT_MISMATCH` (different amount), `MISSING_AT_GATEWAY` (in our records only), `MISSING_LOCALLY` (on statement only) or `DUPLICATE` (seen twice). **XLSX (Excel) statement parsing is not built**: an XLSX upload returns `XLSX_PARSER_UNAVAILABLE`.

**The two-key cabinet and the permanent diary.** Sensitive changes across 33 subject types (payments, merchants, gateways, settings, backups and more) need a maker and a different checker; only one open approval per subject exists; ignored requests expire; emergency approvals are ratified or lapse. A **checklist** (short confirmation list required before a sensitive action) accompanies critical actions and exports. Every action writes an **audit log** (permanent record of who did what) that is append-only and shipped to an audit database, with a daily **audit anchor** (daily signed proof of the audit chain); even staff exports are audited.

**The sealed back room.** **AML** rules (7 types) and screening can hold a payment or open a confidential **AML case** (confidential compliance investigation for one subject). Only the **COMPLIANCE role** (staff role that reviews compliance and AML), the **MLRO** (most senior compliance officer role) or AML-authorised staff may read it; the **OPERATOR role** (staff role for routine payment operations) cannot; the merchant sees only its own payment. **Regulatory reports** (official returns or suspicious reports sent to the regulator) are drafted from rules and schemas, but the 7 seeded baseline schemas are **provisional schemas** (regulatory schema not yet confirmed for filing), so filing answers `409 REPORT_SCHEMA_NOT_CONFIRMED` until a person confirms one. A **filing adapter** (configured channel that sends a report out) sends manual or HTTP submissions. The **report engine SDK** (safe builder for dynamic reports) turns a **report spec** (JSON definition of a report) into verified read-only SQL and renders it with **chrome** (report header and footer design); authors follow a **report transcript** (complete instructions for AI-assisted report authoring). Browser preview and print use Paged.js (the browser page-layout library); **SERVER_PDF 501** (known boundary: no server-side PDF renderer) means asking the server for a PDF returns `501 SERVER_PDF_NOT_CONFIGURED`. Incidents have a severity, timeline, responders, actions, communications and report; the live seed contains zero incidents.

**The ops desk.** Workers and monitors watch outbox age, checkpoint age, backups, KYB backlog, stale `UNKNOWN` attempts and more. Each condition opens a typed operator case with a **case type** (catalog name of an operator problem) and an **SLA** (agreed time to respond or finish), and closes when the source clears. The **platform monitor** (60-second check loop) and **deadline worker** (SLA timer loop) are two of the 30 background workers.

**The safety cabinet.** Evidence and files live as encrypted **storage objects** (one encrypted file's control record) in the vault, under namespaces such as KYB documents, reconciliation statements, regulatory reports, report studio assets, merchant statements, dispute evidence, AML attachments and backup artifacts. A **KeK** (encryption key that wraps file encryption keys) is separate per plane; locks and retention protect objects, a **legal hold** (order that keeps an object from deletion) blocks purge, and quarantine holds suspicious files. **Backup** (saved copy of database and files that can be restored) runs the `pg-native` engine with full, delta and **WAL** (write-ahead log of database changes) archives and signed manifests. A **restore drill** (practice restore that proves backup is usable) restores the latest backup to a scratch database and checks ledger, audit and object parity. Delta backups need **summarize_wal** (PostgreSQL switch needed for fast delta backups) on; today's scheduled delta failed with that exact message while the last full backup and restore drill passed — the Backups page shows this honestly.

**The switch panel.** **Evolution (v2)** (runtime controls for config, flags, workers, policies) lets staff edit a **config definition** (schema describing one runtime configuration key), a **feature flag** (runtime switch with optional targeting rules), a **worker control** (runtime switch for a background worker) and retry/calendar policies, with history and rollback; governed keys require approvals. An **outbox event** (database row that triggers a later side effect) carries asynchronous work; checkout `SSE` (server-sent events: live updates over one HTTP connection) replays missed events by `Last-Event-ID`; external merchant events expose schema and OpenAPI (machine-readable API description). These tables seed lazily on first read (0 rows until first visit).

**The post room.** A **notification** (message queued to a user or merchant) is built from a **template** (bilingual message text with placeholders) and sent by email, SMS or in-app. Email is configured locally through **Maildev / mail sink** (local inbox that catches test emails) at `http://127.0.0.1:1080/`; SMS is disabled (missing webhook URL and secret) and Google sign-in is disabled. Merchant callbacks use **Standard Webhooks** (signed webhook format used for merchant callbacks; a webhook is an automatic HTTP message sent when an event happens) with retries and pinned public egress. Gateway egress supports several auth methods, token caching and pinned allowlists.

**Staff badges and keys.** Staff roles are `GATEWAY_ADMIN` (staff role managing gateways and settings), `SECURITY_ADMIN` (staff role for users, roles and security), `FINANCE` (staff role for money operations), `COMPLIANCE`, `MLRO`, `OPERATOR` and `SUPPORT` (read-mostly staff role); each carries named **authorities** (named permissions a role or user carries), and bootstrap admins also carry the **wildcard authority `*`** (all permissions marker used by bootstrap admins). Merchant roles are `MERCHANT_ADMIN` (owner-administrator of the merchant), `MERCHANT_STAFF` (merchant employee) and `MERCHANT_CASHIER` (merchant till operator). A **session** (signed proof that a user is signed in) is an Ed25519/HS256 token or cookie (two digital signature algorithms) with expiry and revocation; cookie sessions need a **CSRF token** (secret proving a cookie request came from our page); an **API token** (password-like key for server-to-server calls, where API means a documented HTTP endpoint for programs) works only on the external merchant API boundary; **MFA** challenges sensitive sign-ins; rate limits apply. Secrets use a **KMS** (key management service that holds master keys) and bound encryption at rest; card `PAN` (card number) and `CVV` (card security code) values are rejected and redacted. Core runtime uses row-level security policies plus explicit merchant filters.

**The library and training room.** The **Guide** (searchable handbook inside Admin portal) holds 15 books, 148 articles in English and Arabic, a glossary, safeguard cards, context help and search palettes. The **Academy** (employee learning with exams and certificates) holds 12 modules, 58 lessons, 18 labs, 8 exams and certificates verified publicly through the Checkout portal; the **Companion app** (offline Android copy of Guide and Academy) carries the same content offline. Provider contracts and 321 generated docs describe the 20 families. The test server has **seed data** (pre-made test history on the test server) from the **synthetic seeder** (generator that creates realistic test history). Engineering tooling also includes **pg-bench** (checkout and ledger load-benchmark harness) and build-time verification gates. UAT Studio you are in; its Data Lab prepares test data.

### Product limits on the pad margin

A small strip on the pad margin lists one-line pointers (the full explanation lives in the room named): XLSX parser — Money out and back; no server PDF — Sealed back room; provisional schemas cannot file — Sealed back room; Sandbox dispute notes only — Money out and back; official-provider sandbox off on Live — Rail rack; Google sign-in and SMS disabled — Post room; scheduled delta backup needs `summarize_wal` — Safety cabinet; external two-host DR and direct mTLS checks not verified — Test server facts fold; the two known case defects are explained where they occur (initiate status wording in Case A; AML detail HTTP 500 in Case B).

### The one action on Home

**Where** — Home, no sign-in yet (UAT Studio itself).
**Do** — Press the single primary button **Start Day 1: open the shop's test counter**.
**Enter** — Nothing.
**See** — Case A preparation opens with the heading `Day 1 · Prepare a Sandbox payment that will make the bank go quiet`; the by-hand way is open first.
**Meaning** — You pick up the carbon-copy slip you will carry through all five days.
**If not** — Use the direct link `#case-a/prepare`. If the page is blank, check UAT Studio is open on the test server (fold below).

**Next (the only one):** **Start Day 1** → Case A preparation.

**Fold — Jump anywhere.** Collapsed by default. Each line is a direct link that opens standalone with its own "Where this sits", prerequisites, actions and next link: Home; Case A · Day 1 preparation; Case A · Day 2 Step 1 start payment; Case A · Day 2 Step 2 verify OTP; Case A · Day 2 Step 3 prove nobody charged; Case A · Day 3 Step 4 approve held bank payment; Case A · Day 3 Step 5 restore Edfali healthy; Case A · Day 3 Step 5 ask the bank; Case A · Day 4 Step 6 repeat exact request; Case B · Day 5 Action 1 authorised reviewer; Case B · Day 5 Action 2 unauthorised operator; Case B · Day 5 Action 3 merchant owner; Case B · Day 5 Action 4 confidential cross-check; Room pages A01 Machine room, A02 Rail rack, A03 Market office, A04 Counter and public page, A05 Stamp shelf, A06 Money book, A07 Money out and back, A08 Two-key cabinet, A09 Sealed back room, A10 Regulator's letter tray and report workshop, A11 Ops desk, A12 Practice counter, A13 Safety cabinet, A14 Switch panel, A15 Staff badges and keys, A16 Post room, A17 Four shopfronts, A18 Library and training room.

**Fold — Test server facts.** Collapsed by default. Apps: Admin portal `http://127.0.0.1:8080/`; Merchant portal `http://127.0.0.1:8085/` (LAN) and `http://127.0.0.1:8082/` (public); Checkout portal `http://127.0.0.1:8083/` (public) and `http://127.0.0.1:8086/` (LAN); Fake Rails portal `https://127.0.0.1:8447/` (HTTPS with an internal certificate — accept it); UAT Studio `http://127.0.0.1:5299/` directly and `http://127.0.0.1:8448/` behind basic auth (credentials handed privately); Maildev inbox `http://127.0.0.1:1080/`. Fake Rails health is `/health` (JSON); `/ready` through the portal returns the web page because nginx does not proxy it. Accounts are named in the cases; passwords are handed to you privately and are never written in this guide, screenshots or files. Point-in-time seed: 66 merchants, 8,500 links, 14,915 attempts, 20 emulated providers, 1,176 operator cases, 608 active vault objects; other testers change counts, so treat counts as orders of magnitude. Live stack release `v0.1.0-e16019f1` (repository HEAD `135f1570`). Direct mTLS health and authenticated Redis checks were not verified from an unprivileged session; do not claim otherwise.

---

## Screen 2 — Case A: Days 1–4, the 125.0000 LYD payment that went quiet

**On screen:** top breadcrumb `Home / Case A · Days 1–4`; a slip line `Slip carried: the 125.0000 LYD Sandbox payment`; one page with the sections below in order. A single **Next** link sits at the bottom of each section; the preparation has a switch link between **By hand (open first)** and **Data Lab (quick)**, and only one is open at a time.

**Where this sits on the slip:** you are at your shop's practice counter (the Sandbox plane) on Monday. Nothing has moved yet. You will carry one Sandbox link and one payment attempt through four days.

**What you will prove:** a payment whose confirm call times out becomes `UNKNOWN` — nobody pretends it failed or succeeded; a verified inquiry later resolves it to `SUCCEEDED` after the bank approves; repeating the exact same confirm request does not charge twice. (The route was walked 2026-12-22 ~19:58–20:02 UTC, 21:58–22:02 EET, on the Sandbox plane. Screenshot capture for checkout/merchant timed out in browser automation, not the product; API/DB/log evidence is quoted in Proof folds and screens are re-captured in Phase 2/5.)

**You need** (stated before any preparation): one Sandbox payment link for 125.0000 LYD, a staff admin session with Sandbox authority signed in as `dev-admin@payment-gateway.local` (`COMPLIANCE` role), and the Fake Rails portal account `tester_admin`.

### Preparation — two ways

Both ways end at the same **You are ready when** check. **By hand** opens first. **Data Lab** is one click away and is explicitly marked not built yet (Phase 4). To run this day a second time, use a fresh pending 125.0000 LYD link: seed a clean Sandbox workspace again or create a new 125.0000 LYD link in Merchant portal → Sandbox Links; the Phase 4 Data Lab action creates a fresh unique link each run and re-applies the preset. The first run's completed link cannot be paid again.

#### By hand (open first)

##### Preparation action 1 — Seed the Sandbox demo workspace

**Where** — Admin portal `http://127.0.0.1:8080/`, signed in by hand as `dev-admin@payment-gateway.local` (`COMPLIANCE` role; password handed privately). Menu **Sandbox & Fake Rails → Sandbox Overview**; direct link `http://127.0.0.1:8080/sandbox/overview`.
**Do** — Press **Seed demo workspace**; if a checklist appears, complete it and confirm.
**Enter** — Nothing.
**See** — A snackbar (small pop-up) reads `Sandbox demo workspace is ready`; counts show 1 wallet, 1 application and 3 payment links; a one-time `Test token (shown once)` toast appears (a test credential shown once for API calls — copy it only if you use the API path, never save it in a file or screenshot). The links are `sbx_...` keys for 125.0000, 1500.0000 and 25000.0000 LYD.
**Meaning** — Creates a safe Sandbox workspace (wallet, application and payable links) without touching Live data.
**If not** — A missing button means this session lacks `sandbox:write` (permission to change Sandbox data) or the Sandbox copy of the core service is down. Check `GET http://127.0.0.1:8080/api/v1/admin/sandbox/overview` returns HTTP 200 with `plane: "SANDBOX"`.

**Fold — Proof.** `POST` the seed action through the admin edge returns HTTP 201; the Sandbox database gets merchant `Sandbox Store & Employee Training`, 1 wallet, 1 application, 3 links (`sbx_CFuka8UPQKuWJAiL` 1,500; `sbx_sQMff8QkScOPFhve` 25,000; `sbx_KG4YmKILT2qFVzCW` 125 in the walked run). Read-only check: sandbox overview returns `plane: SANDBOX`, links 3, fakeRails.ok true.

##### Preparation action 2 — Copy the 125.0000 LYD checkout link

**Where** — Merchant portal `http://127.0.0.1:8085/portal/sandbox/links`, signed in as `dev-merchant@payment-gateway.local` (`MERCHANT_ADMIN`); or Admin portal → **Sandbox & Fake Rails → Sandbox Merchants → merchant → Links**.
**Do** — Find the row whose title contains `125.000` and copy its checkout link.
**Enter** — Nothing.
**See** — A key starting `sbx_`, checkout path `/pay/<key>`. In this deployment open it at `http://127.0.0.1:8083/pay/<key>`. Open that page once now to check it; you should see the shop name, 125.0000 LYD and Edfali among the rails, with a Sandbox test-mode badge (a label marking practice mode).
**Meaning** — Gives you the public payer page used on Day 2 and the exact link key you will carry all week.
**If not** — No Sandbox menu means `sandboxEnabled` is false in `runtime-config.js` or the session lacks `sandbox:read` (permission to read Sandbox data); no links means repeat Preparation action 1. If the page is blank, check you used port 8083 for the public Checkout portal, not the API edge.

**Fold — Proof.** `GET /api/v1/pay/<linkKey>` through the Checkout portal is the pay summary read; in the walked run the 125 link was `sbx_KG4YmKILT2qFVzCW`. Sandbox pay pages include the test-mode badge and the sandbox inspector hook.

##### Preparation action 3 — Make the pretend bank go quiet

**Where** — Fake Rails portal `https://127.0.0.1:8447/` (accept the internal certificate), signed in as `tester_admin` (password handed privately). Menu **Scenarios & chaos** (`/scenarios`).
**Do** — Select rail **Edfali**; under **Rail presets** press **Timeout on confirm**.
**Enter** — Nothing.
**See** — Toast `Preset applied: Timeout on confirm`; Edfali shows **Failure 100%**, latency 40–250 ms, submit failure weight 100, and **Timeout hang above step TTL** weight 100 (`TTL` means time-to-live, here the step timeout — maximum wait before a bank step is unknown). Note: the Admin portal's **Fake Rails Accounts & Clearing → Chaos** tab only exposes Healthy, Flaky and Outage; use the Fake Rails portal here, or the documented control API `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm` with an admin session (the control API is the Fake Rails endpoint staff and tests use to change the pretend bank).
**Meaning** — The pretend bank accepts the confirm call and never answers within the step timeout, reproducing a dead network without real money.
**If not** — If login fails, open the portal on `https://`, not `http://`, and accept the certificate. If the preset is absent, use the control API above; the preset name is `timeout_on_confirm`.

**Fold — Proof.** Fake Rails control endpoint maps to `POST /control/v1/...` preset; in the walked run the same action was applied through `POST /api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm`; the Fake Rails scenario row for `edfali` showed failure chance 100 and timeout-hang weight 100. Admin Chaos UI only lists three presets (`admin-front/src/pages/sandbox/fake-rails/index.tsx:229-233`); Fake Rails portal labels all five (`fake-rails-front/src/utils/labels.ts:27`).

#### Data Lab way (quick) — one click away

A link **Switch to Data Lab** collapses the by-hand actions and opens the single action below. The phase label on the action reads **Not working yet — built in Phase 4** (the old Data Lab actions are broken on this test server; the replacement action is part of the Phase 4 build).

**Where** — UAT Studio → Data Lab → action **Prepare timeout-on-confirm Sandbox payment**.
**Do** — Press **Run**.
**Enter** — Nothing; the default amount is 125.0000 LYD.
**See** — A dry-run preview (a preview showing what would change, changing nothing), then the action result with the link key and rail. Today the action is not built: the button shows **Not working yet — built in Phase 4** and sends you back to the by-hand path.
**Meaning** — Replaces preparation only; it never starts the payment, which you still trigger yourself in Step 1.
**If not** — If you see the old Data Lab error or a missing-action message, do not retry with tokens or database URLs; switch back to **By hand** and complete Preparation actions 1–3.

**Data Lab just did these for you (when built in Phase 4):** (1) seeded or ensured the Sandbox merchant workspace and a fresh 125.0000 LYD link; (2) applied `timeout_on_confirm` to `edfali` on the Sandbox plane; (3) returned the link key and rail. Same **You are ready when** check runs read-only: opening the link shows the merchant name, 125.0000 LYD, a test-mode badge and Edfali as a visible rail (read automatically from `GET /api/v1/pay/<key>`).

#### You are ready when (same check for both ways)

The page shows a read-only check with two lines and a green pass when both are true: (1) Edfali shows 100% failure with **Timeout hang above step TTL** weight 100 in Fake Rails; (2) your `sbx_` link for 125.0000 LYD opens and its pay summary shows the merchant name, 125.0000 LYD, a test-mode badge and Edfali as a visible rail. You do not tick anything; the UAT reads both from the server. If either line is red, the action's **If not** above tells you what to fix.

**Next (the only one):** **Start Day 2 · Step 1: start the payment at checkout** → Step 1.

### The walked route — actions in order

Each step below is one page. The top of every page repeats `Where this sits on the slip`, the prerequisite and any earlier result it reuses. All values marked "from your slip" come from the read-only slip panel that appears after Step 1 (your link key, attempt ID and attempt reference); the walked example values are shown in Proof folds so you can compare, not copied by you.

#### Day 2 · Step 1 of 6 — Start the payment at checkout

**Where this sits on the slip:** Tuesday morning at your shop's counter. The buyer has your 125.0000 LYD link; nothing has been sent to the bank yet.

**Action block**
**Where** — Checkout portal, public page, no sign-in: open `http://127.0.0.1:8083/pay/<your link key from Day 1>`.
**Do** — Choose the rail **Edfali**. Enter the mobile number, press **Pay Now**, and wait for the OTP screen.
**Enter** — Mobile `0912345678` (must match `09XXXXXXXX`); do not enter the OTP yet — it goes on the next screen. The documented API equivalent used in the walked route is `POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/initiate` with header `content-type: application/json` and body `{"railCode":"edfali","formData":{"customer_mobile":"0912345678","otp":"1234"},"idempotencyKey":"uat-case-a-<your unique suffix>"}`.
**See** — Checkout shows **Enter Verification Code**, a **Verify & Pay** button, masked phone `******5678`, OTP length 4 (four boxes) and an expiry timer. The slip panel also appears with your attempt ID (the attempt's unique identifier) and attempt reference. Plain-language note: the initiate reply's `status` field says `SUCCEEDED`, but that is the INITIATE step's own outcome; the attempt's real status is `AWAITING_CUSTOMER` as shown in the slip panel and on the payer status endpoint. Do not read the reply's `status` as the payment result.
**Meaning** — Guards passed, one attempt exists, the bank received the phone and is waiting for the buyer's OTP; no money has moved.
**If not** — `PAYMENT_LINK_NOT_AVAILABLE` (HTTP error code: the link is not `PENDING` — still payable — or has expired) — choose or seed another pending 125.0000 LYD link. Edfali missing — the route is unhealthy or whitelisted; check Admin → Routes health. A blank page — wrong host or port; use the Checkout portal on port 8083.

**What grew on the slip:** a buyer copy (the checkout page with Edfali), a gateway copy (the attempt in `AWAITING_CUSTOMER`), and the attempt reference for everything that follows.

**Pass when (read-only):** the slip panel and `GET http://127.0.0.1:8083/api/v1/pay/<linkKey>/logs/<attemptId>` both report `AWAITING_CUSTOMER`, and the initiate record exists for your idempotency key. No tick box; the check reads the server.

**Fold — How it works.** The 22-stage guard pipeline runs inside one transaction before the attempt row is created: idempotent replay, link lock and state, application/wallet status, merchant resolution, pinned route, amounts, settlement target, merchant posture and ceiling, link slot, self-payment, watch list, screening fail-closed, confirmed match, velocity, AML rules, slot reserve, attempt group, attempt create plus outbox, AML case, hold substatus, audit. The initiate reply mixes step outcome and attempt row; `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs` assembles the response, and the attempt row plus logs are the truth. The walked attempt did become `AWAITING_CUSTOMER` in the database immediately after the `201` reply.

**Fold — Proof (walked run).** Request: `POST /api/v1/pay/sbx_KG4YmKILT2qFVzCW/initiate` with body `{"railCode":"edfali","formData":{"customer_mobile":"0912345678","otp":"1234"},"idempotencyKey":"uat-case-a-<unix>"}`. Response HTTP 201: `{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f","reference":"PA-MXZ4MKXE-6F84012524","status":"SUCCEEDED","clientAction":{"kind":"SHOW_OTP_FORM","otp_length":4,"max_attempts":3,"resend_cooldown_seconds":60,"masked_phone":"******5678",...},"publicOutputs":{"actionType":"SHOW_OTP_FORM"}}`. Database immediately after: status `AWAITING_CUSTOMER`; `GET /api/v1/pay/<key>/logs/01a29f55-9389-745d-b27e-57de0b578f0f` also returns `AWAITING_CUSTOMER`. The mismatch is a recorded wording/contract issue.

**Next (the only one):** **Day 2 · Step 2: verify the OTP and make the bank go quiet** → Step 2.

#### Day 2 · Step 2 of 6 — Verify the OTP and make the bank go quiet

**Where this sits on the slip:** Tuesday, a few seconds later; the buyer is on the OTP screen and the bank is set to hang. You reuse the attempt from Step 1.

**Action block**
**Where** — Checkout OTP screen on the same page (`http://127.0.0.1:8083/pay/<your link key>`), signed in as nobody (public buyer). The documented endpoint is `POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/logs/<attemptId>/confirm`.
**Do** — Enter the 4-digit code and press **Verify & Pay**. If you prefer the documented API path, send `POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/logs/<attemptId>/confirm` with header `content-type: application/json` and body `{"otp":"1234","idempotencyKey":"confirm-case-a-<your unique suffix>"}`; either way, choose and keep one confirm idempotency key (the walked one was `confirm-case-a-1797969668`).
**Enter** — OTP `1234` (the default). Use the same idempotency key for any retry of this same OTP intent. Keep the exact confirm idempotency key on your slip; the slip panel records it read-only for Step 6.
**See** — The button shows **Confirming your payment** (the check takes about 20 seconds). After 20 seconds the reply is HTTP 200 with `status` `UNKNOWN`, and the page never shows **Payment Complete**. The slip panel stamps `UNKNOWN` and reads the error `MISSING_REQUIRED_OUTPUT: status, provider_reference` (the bank's reply did not contain required fields `status` and `provider_reference`). The `clientAction` is null.
**Meaning** — The money-moving call timed out. The gateway must say `UNKNOWN` because the bank may already have taken the money, so it cannot safely declare failure or success.
**If not** — `FAILED` means the bank returned a definitive decline (check the Fake Rails transaction). `WRONG_OTP` (error code meaning the code did not match) means use the OTP shown on the Fake Rails transaction/account, default `1234`. If the page hangs, refresh or open the payer status URL from Step 5; the database status is authoritative.

**What grew on the slip:** a gateway copy stamped `UNKNOWN` (a waiter's clip sits on the slip; the slip is not thrown away or stamped failed), plus the step log and wire log.

**Pass when (read-only):** the attempt status in the slip panel and on the payer status/logs endpoint is `UNKNOWN` after the confirm request finishes, and the page contains no `Payment Complete`. The check reads attempt status and the latest step result from the server.

**Fold — How it works.** A money step never retries on timeout, HTTP 5xx or a missing required output; `pg-flow-engine/src/step.rs:9-12` turns it into `UNKNOWN` with an `AMBIGUOUS`/`GATEWAY_FAULT` classification. The `UNKNOWN` status is not terminal: it can only go to `VERIFYING`, `SUCCEEDED`, `FAILED` or stay `UNKNOWN` (`pg-domain-flow/src/transition.rs`). The Poll worker (`pg-workers/src/poll.rs:8-10,46-47,667`) later escalates a stale `UNKNOWN` to a P1 operator case (highest-priority case) after the default 24-hour SLA window and never auto-fails it.

**Fold — Proof (walked run).** `attempt_step_logs`: `SUBMIT | UNKNOWN | 504 | {"error":"gateway_timeout","message":"Upstream switch did not respond"} | 20:01:28.166+02`. `gateway_wire_logs`: `POST https://127.0.0.1:8447/providers/edfali/v1/confirm -> 504`. Fake Rails transaction `01a29f55-9429-775c-ac25-eceabd9060d6` became `AWAITING_ACTION` (waiting for a tester to approve it) with held amount 125.0000 LYD; its expected OTP was 1808 for that transaction, while the checkout had received 1234 — the timeout preset hid any OTP check. Database attempt: status `UNKNOWN`, `canonical_error = MISSING_REQUIRED_OUTPUT: status, provider_reference`, provider reference `FK-EDFALI-1797969515561-72c58666`.

**Next (the only one):** **Day 2 · Step 3: prove nobody has been charged yet** → Step 3.

#### Day 2 · Step 3 of 6 — Prove nobody has been charged yet (read-only)

**Where this sits on the slip:** Tuesday, right after the timeout. The slip is clipped at `UNKNOWN`; you now check that no money has been recorded anywhere.

**Action block**
**Where** — Admin portal → **Transactions** (`http://127.0.0.1:8080/transactions?open=<your attemptId>`) as `dev-admin@payment-gateway.local`; or Admin portal → **Sandbox Live Mirror → Sandbox Transactions** (`http://127.0.0.1:8080/sandbox/mirror/transactions`); or Fake Rails portal → **Transactions** (`https://127.0.0.1:8447/transactions`). A read-only database check is done by the UAT slip panel (never by editing).
**Do** — Search or inspect your attempt reference from the slip, and open the Fake Rails transaction row for the same reference (`FK-EDFALI-...` in the walked run, visible on the row).
**Enter** — Your attempt reference from Step 1 (walked example `PA-MXZ4MKXE-6F84012524`) or your attempt ID.
**See** — Attempt status **UNKNOWN**; Fake Rails transaction `AWAITING_ACTION`, held amount 125.0000 LYD; the slip's read-only check shows 0 journal entries for this attempt.
**Meaning** — No settlement exists yet; the bank is holding the money pending approval, which is why repeating a confirm blindly would be dangerous.
**If not** — Already `SUCCEEDED` means the timeout preset was not active; reset Edfali and start a fresh attempt from Day 1. Not visible in Admin **Live Transactions** means this is a Sandbox attempt — use the Sandbox mirror or the slip panel's read-only database check. The admin attempt inquiry `POST /api/v1/admin/attempts/:id/inquire` answers 404 `PAYMENT_ATTEMPT_NOT_FOUND` for this Sandbox attempt because that admin route looks only at the Live pool; use the payer status page or the slip's read-only check instead.

**What grew on the slip:** a bank copy showing `AWAITING_ACTION`, held 125.0000 LYD, and a "no entry in the money book" check mark. The `UNKNOWN` stamp stays on top.

**Pass when (read-only):** the slip's read-only check reports: attempt `UNKNOWN`; Fake Rails transaction `AWAITING_ACTION`/pending; held 125.0000 LYD; 0 journal entries for the attempt. Read from Sandbox/Live test databases and the Fake Rails store.

**Fold — Proof (walked run).** Reference `PA-MXZ4MKXE-6F84012524`, attempt `01a29f55-9389-745d-b27e-57de0b578f0f`, Fake Rails transaction `01a29f55-9429-775c-ac25-eceabd9060d6`; database query on the Sandbox attempt and journal entries for that attempt returned 0 rows; admin `POST /api/v1/admin/attempts/01a29f55-9389-745d-b27e-57de0b578f0f/inquire` returned HTTP 404 `PAYMENT_ATTEMPT_NOT_FOUND` (Live pool only).

**Next (the only one):** **Day 3 · Step 4: make the bank approve the held payment** → Step 4.

#### Day 3 · Step 4 of 6 — Make the bank approve the held payment

**Where this sits on the slip:** Wednesday morning. The bank still holds the 125.0000 LYD; Wednesday's job is to give the bank an answer.

**Action block**
**Where** — Fake Rails portal → **Transactions** (`https://127.0.0.1:8447/transactions`) as `tester_admin`; or Admin portal → **Fake Rails Accounts & Clearing → Transactions** tab (`http://127.0.0.1:8080/sandbox/fake-rails`) as `dev-admin@payment-gateway.local`.
**Do** — Find the transaction for your attempt reference (walked row `FK-EDFALI-...c58666`, transaction `01a29f55-9429-775c-ac25-eceabd9060d6`). Open its row actions and choose **Approve**; complete the confirmation/checklist and press **Run action**. The documented API used in the walk is `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/transactions/01a29f55-9429-775c-ac25-eceabd9060d6/action` with body `{"action":"APPROVE"}` and an admin session.
**Enter** — Confirm action `APPROVE`.
**See** — The Fake Rails transaction becomes **PAID**, settled amount `125.0000`, held check captured. The API reply is HTTP 200 `{"ok":true,"transaction":{"status":"PAID","settled_amount_lyd":"125.0000",...}}`.
**Meaning** — The bank's answer now exists; the gateway has still not asked for it.
**If not** — If the row is not `AWAITING_ACTION`, check you opened the right plane/transaction and match the reference from your slip. If the action fails, verify the transaction is still open and re-open the row.

**What grew on the slip:** the bank copy is stamped `PAID` with settled amount 125.0000. The gateway copy still says `UNKNOWN`; the two copies disagree on purpose — the gateway only records what it has verified.

**Pass when (read-only):** the Fake Rails transaction for your attempt is `PAID` with settled amount 125.0000 and the held check captured. Read from Fake Rails (or the admin proxy).

**Fold — Proof (walked run).** API response HTTP 200 `{"ok":true,"transaction":{"status":"PAID","settled_amount_lyd":"125.0000",...}}`; transaction `01a29f55-9429-775c-ac25-eceabd9060d6`.

**Next (the only one):** **Day 3 · Step 5a: restore Edfali to healthy** → Step 5a.

#### Day 3 · Step 5a of 6 — Restore Edfali to healthy before asking

**Where this sits on the slip:** Wednesday, right after the bank approved. The bank has a real answer now; the pretend bank must answer inquiries again.

**Action block**
**Where** — Fake Rails portal → **Scenarios & chaos** (`https://127.0.0.1:8447/scenarios`) as `tester_admin`.
**Do** — Select rail **Edfali**; under **Rail presets** choose **Healthy** (the `healthy` preset). Or use the control API `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy` with an admin session.
**Enter** — Nothing.
**See** — The preset toast confirms the healthy preset; Edfali's **Failure** drops to 0% and the timeout weights return to 0.
**Meaning** — Inquiries to the bank will now receive an answer instead of hanging.
**If not** — If the screen still shows 100% failure, re-check you selected **Edfali** (not another rail) and pressed the healthy preset; if the UI preset is absent, use the control API above.

**What grew on the slip:** no new money copy; a margin note "bank answers again".

**Pass when (read-only):** the Fake Rails scenario for Edfali reports healthy (failure chance 0%). Read from Fake Rails.

**Fold — Proof.** Walked run restored the preset through `POST /api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy` before the inquiry; Edfali's timeout behaviour disappears and the inquiry endpoint answers.

**Next (the only one):** **Day 3 · Step 5b: ask the bank for the real answer** → Step 5b.

#### Day 3 · Step 5b of 6 — Ask the bank for the real answer (resolve UNKNOWN)

**Where this sits on the slip:** Wednesday, a few seconds after restoring the bank. The gateway still has `UNKNOWN`; it will only change after a verified inquiry returns the bank's real status.

**Action block**
**Where** — Payer status page `http://127.0.0.1:8083/pay/status?attempt_token=<your attempt reference>&reference=<your attempt reference>`, public, no sign-in; or press **Check status now** on the checkout page. Direct documented API: `GET http://127.0.0.1:8083/api/v1/return/<attempt reference>`.
**Do** — Trigger one status check and wait for the inquiry to finish (the inquiry has a cooldown of about 10 seconds before it can be asked again).
**Enter** — Nothing.
**See** — The inquiry moves the attempt `UNKNOWN → VERIFYING → SUCCEEDED`; the status page shows **Payment Complete** with a receipt. The direct `/return/<reference>` call returns HTTP 302 to `/pay/status?...` (correct path). The slip panel shows: attempt `SUCCEEDED`; one step `VERIFY/SUCCEEDED` (the verification step result was `SUCCEEDED`) at 20:02:27.786Z in the walked run; the money-book copy has 1 journal entry with 5 journal lines; debits equal credits at `126.5000` (125.0000 amount plus 1.5000 fee).
**Meaning** — The gateway trusts only a verified bank response after the bank really has a result; it never guesses.
**If not** — If it stays `VERIFYING`/`UNKNOWN` because the bank still says `PENDING` (the payment is not finished), confirm the Fake Rails transaction is `PAID`, wait out the cooldown, and press **Check status now** again. If the 302 redirects your browser to `http://localhost:5103/pay/status?...` (dead host; known deploy defect because `checkout-edge` used its default `CHECKOUT_FRONT_BASE_URL`), type the `:8083` status URL above manually. The admin `POST /attempts/:id/inquire` route still does not see Sandbox attempts (404, as in Step 3); use the payer status page or the `/return` inquiry.

**What grew on the slip:** a `SUCCEEDED` stamp beside the old `UNKNOWN` stamp (not replacing it), a receipt copy, and the money-book copy: 1 journal entry, 5 lines, debits = credits = 126.5000 (125.0000 + 1.5000 fee).

**Pass when (read-only):** attempt status `SUCCEEDED`; status page shows `Payment Complete`; ledger check for the attempt shows 1 journal entry, 5 lines, debit total = credit total = 126.5000, unbalanced = 0. Read from the Sandbox database and payer status endpoint.

**Fold — How it works.** The inquiry is the `VERIFY` flow phase; only a verified provider result moves `UNKNOWN` to `SUCCEEDED`. Finalization happens in one transaction: one single-writer claim, slot commit, ledger posting and link state update (`pg-flow-engine/src/finalize.rs`). The `Check status now` control calls the public return/inquiry path, not an admin action; a cooldown of about 10 seconds prevents hammering the provider.

**Fold — Proof (walked run).** `GET http://127.0.0.1:8083/api/v1/return/PA-MXZ4MKXE-6F84012524` returned 302 to `/pay/status?...`; the inquiry moved the attempt `UNKNOWN → VERIFYING → SUCCEEDED`; steps show `VERIFY/SUCCEEDED` at 20:02:27.786Z; ledger: 1 journal entry, 5 lines, debits = credits = 126.5000 (125.0000 + 1.5000 fee). The redirect host bug is `backend-rs/bins/checkout-edge/src/config.rs:44` (`DEFAULT_CHECKOUT_FRONT_BASE_URL` used because `pg-deploy-plan::service_env` renders no `CHECKOUT_FRONT_BASE_URL`); use port 8083 manually until fixed. `Admin` attempt inquiry 404 for Sandbox is the same Live-pool limitation from Step 3.

**Next (the only one):** **Day 4 · Step 6: repeat the exact same request** → Step 6.

#### Day 4 · Step 6 of 6 — Repeat the exact same request and prove one charge

**Where this sits on the slip:** Thursday. The slip is `SUCCEEDED` with its one receipt; today you deliberately send the same confirm request again and count the money copies.

**Action block**
**Where** — Checkout confirm endpoint on the public Checkout portal (`http://127.0.0.1:8083`), using your link key and attempt ID from the slip; then verify in Admin portal → **Sandbox Journal Entries** (`http://127.0.0.1:8080/sandbox/mirror/finance/journal-entries`) and attempt detail.
**Do** — Submit the exact same confirm request again: `POST http://127.0.0.1:8083/api/v1/pay/<your linkKey>/logs/<your attemptId>/confirm` with header `content-type: application/json` and body `{"otp":"1234","idempotencyKey":"<the exact confirm idempotency key from Step 2>"}`. Then count attempts on the link and journal entries/lines for the attempt.
**Enter** — The exact same OTP (`1234`) and the exact same confirm idempotency key shown on your slip from Step 2 (walked example `confirm-case-a-1797969668`; walked full URL `http://127.0.0.1:8083/api/v1/pay/sbx_KG4YmKILT2qFVzCW/logs/01a29f55-9389-745d-b27e-57de0b578f0f/confirm`).
**See** — HTTP 200 `{"attemptId":"<your attemptId>","status":"SUCCEEDED"}`; still **1** attempt on the link, **1** journal entry, **5** journal lines, debits = credits = 126.5000. No second charge. No new carbon copy is added to the slip.
**Meaning** — Idempotency plus single-winner rules: repeating the same request cannot move money twice.
**If not** — A second journal entry or a second successful attempt is a P0 money bug (highest-severity defect) — record attempt and link IDs and stop. A refusal when you use a new idempotency key is correct terminal-state protection, not a second charge. If you lose the Step 2 key, use the key shown on the slip panel; if the slip panel is unavailable, do not guess — repeat Day 1–4 with a fresh link and choose the API confirm path so your key is written on the slip.

**What grew on the slip:** nothing new; the test is that the pad's stack stays at 1 attempt, 1 journal entry, 5 lines. A "one charge" check mark is printed by the read-only verifier.

**Pass when (read-only):** confirming by exact replay returns 200 `SUCCEEDED`; the link has exactly 1 attempt; the attempt has 1 journal entry and 5 journal lines with debits = credits = 126.5000. Read from the Sandbox database.

**Fold — How it works.** Checkout confirm looks up the stored `idempotencyKey` on `(link, attempt)` and returns the original outcome; `attempt_groups_single_success` (`CHECK success_count <= 1`) and the unique `(link_id, customer_fingerprint)` constraint prevent a second win; finalization uses a single-writer `FINALIZING` claim inside one transaction (`pg-flow-engine/src/finalize.rs:1-25,112-175`). Ledger and audit tables are append-only by database trigger (`20261105090000_append_only_ledger_guards`).

**Fold — Proof (walked run).** Same body `{"otp":"1234","idempotencyKey":"confirm-case-a-1797969668"}` returned HTTP 200 `{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f","status":"SUCCEEDED"}`; counts stayed 1 attempt on the link, 1 journal entry, 5 journal lines; debits = credits = 126.5000.

**Next (the only one):** **Go to Day 5 · Case B: the sealed envelope** → Case B.

---

## Screen 3 — Case B: Day 5, the sealed envelope

**On screen:** top breadcrumb `Home / Case B · Day 5`; a line `Slip carried today: the sealed compliance copy for payment PA-MXVMDH1X-9D1A69552A at Zainab Al-Ghariani Foodstuffs - Misrata (Live plane)`. The page opens with Friday's scene; then **What you will prove**, **You need**, preparation two ways (by hand opens first, Data Lab one click away), the shared **You are ready when** check, the single **Next** at each section, and folds. A notice at the top: `All Day 5 actions are on the Live plane on the test server — real test data, never real money. Nothing from the Sandbox counter is visible here.`

### What the tester reads

**Friday, 16:10. The sealed envelope.** (This walk was recorded 2026-12-22 ~19:57–20:05 UTC on the Live plane.)

Your own shop's week is closing; you help at the market row's shared back office. A large sale at the neighbouring stall — **Zainab Al-Ghariani Foodstuffs - Misrata** — for **19,530.00 LYD** was paused by compliance. Its **AML case** (confidential compliance investigation for one subject) is **AML-00021565**, status `IN_REVIEW` (the case is being reviewed), severity `HIGH` (high risk), rule `AML-SINGLE-LARGE-SYNTHV1` (a single-large-amount rule from the synthetic seed), linked to payment attempt `PA-MXVMDH1X-9D1A69552A`. A sealed carbon copy exists in the back room. Today's work is to prove three things: the authorised reviewer sees the sealed copy; a staff member without AML authority sees no copy at all and is refused; and the shop the case is about sees only that its own payment is on hold (`AML_HOLD` substatus) — never the confidential case, rule trigger, reviewer notes or admin API.

**What you will prove:** a confidential anti-money-laundering case exists and is visible to an authorised MLRO/Compliance reviewer; a staff member without AML confidential authority (`OPERATOR`) cannot see the AML menu, is bounced from the AML route and is refused by the API; the merchant that owns the held payment sees only its ordinary payment status (`AML_HOLD` substatus) and cannot read the confidential case, trigger rule, reviewer notes or admin API. This protects the **confidential AML data** (sensitive AML case data limited to compliance roles) and honours the **tipping-off guard** (rule stopping us telling a suspect they are reported) — see Home's six promises.

**You need** (stated before preparation): one existing confidential AML case; the authorised AML reviewer account `dev-admin@payment-gateway.local` (`COMPLIANCE` role, has `aml.read_confidential`); the unauthorised staff account `uat.operator@pg.dev` (`OPERATOR` role, no `aml:read`, `aml:write` or `aml.read_confidential`); and the merchant owner account of the case's subject merchant, `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly` (`MERCHANT_ADMIN` role; synthetic merchant accounts are not part of the handed-over set — if its password is unknown, use Merchant portal **Forgot password** and the Maildev inbox as described in Action 3). Passwords are handed to you privately; never write them in a file or screenshot.

**Both ways work a second time:** finding and comparing this case is read-only; repeat as often as you like. If a session expires or is rate-limited, sign in again by hand after the cooldown.

### Preparation — two ways

Because this day is about who may see an existing record, finding the case and checking the three seats is the test itself. The by-hand way opens first; Data Lab is the quick way to find the case and confirm the accounts. Both end at the same **You are ready when** check.

#### By hand (open first)

##### Action 1 — See the confidential queue as the authorised reviewer

**Where** — Admin portal `http://127.0.0.1:8080/`, signed in by hand as `dev-admin@payment-gateway.local` (`COMPLIANCE` role; password handed privately). Menu **AML & Compliance → AML Cases** (`http://127.0.0.1:8080/aml/cases`).
**Do** — Open the AML Cases list. Do not use the case-reference search box today. Scan the rows for one whose Case reference is `AML-00021565`, or any row with the **AML-CONFIDENTIAL** badge and a **Review** action. Do not open the row's detail drawer today: it is a known 500 blocker (see If not); the list row already proves visibility.
**Enter** — Nothing. Leave search and filters blank.
**See** — Page header **AML Cases** with badge **AML-CONFIDENTIAL** and warning `AML-CONFIDENTIAL · This queue is restricted to Compliance, MLRO and authorised AML reviewers. Never disclose case details to the merchant or payer.` The **AML case queue** has columns **Case, Subject, Severity, Status, Rule, Amount, SLA due, Reviewer, Review**. The row shows **AML-00021565**, subject `زينب الغرياني للمواد الغذائية - مصراتة`, `HIGH`, `IN_REVIEW`, rule `AML-SINGLE-LARGE-SYNTHV1`, `19,530.00 LYD`, **AML-CONFIDENTIAL**. If the drawer were opened it would show **Case context**, **Investigation context**, **Confidential evidence** and **Propose resolution**, but it is blocked today.
**Meaning** — The authorised reviewer can see confidential AML data; this is the control case for the two refusals that follow.
**If not** — If you see the page but no rows, clear filters or pick another row with the **AML-CONFIDENTIAL** badge. If you are redirected to **Dashboard**, you signed in with the wrong (non-AML) account. If you typed the case reference into search and got 0 rows, that is the known search defect: clear the search box and scan the list. If you opened the drawer and got HTTP 500: this is a known test-server blocker — `GET /api/v1/admin/aml/cases/<id>` decodes the `ref_type` column as text without casting (`backend-rs/bins/core-rs/src/routes/admin_aml.rs:1204,1214`); do not retry, record it, the list row is enough for this proof, and continue to Action 2. Phase 4 fixes the query with `ref_type::text` and adds a Rust test; Phase 5 rechecks the drawer.

**What grew on the sealed copy:** this is the author's copy; the list proves it is readable with the `COMPLIANCE` role. No new data is created.

**Pass when (read-only):** the Admin AML list API as this account returns a row with `caseRef: "AML-00021565"` and `confidential: true` (row id `10be6c18-d37b-747e-8889-000000021565`). The read-only check also reports the detail endpoint as a known blocker (500) until the Phase 4 fix. Read from the Live admin API.

**Fold — Proof (walked run).** `GET /api/v1/admin/aml/cases?page=1&pageSize=3` returned includes `{"id":"10be6c18-d37b-747e-8889-000000021565","caseRef":"AML-00021565","confidential":true,...}`. Detail `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` returned 500; core log: `AML row could not be decoded column="ref_type" ... Rust type alloc::string::String (as SQL type TEXT) is not compatible with SQL type "JournalRefType"`; source `backend-rs/bins/core-rs/src/routes/admin_aml.rs:1204` selects `ref_type` without `::text`, line 1214 decodes `String`. List works because it does not read the hold journal entry's `ref_type`. Case-ref search returned 0 (`GET /api/v1/admin/aml/cases?search=AML-00021565&page=1&pageSize=1` returned `cases:[], total:0`).

**Next (the only one):** **Day 5 · Action 2: ask the unauthorised operator** → Action 2.

##### Action 2 — See the refusal as the unauthorised operator

**Where** — A second, separate browser profile or window at Admin portal `http://127.0.0.1:8080/` (so the two staff sessions do not overwrite each other), signed in by hand as `uat.operator@pg.dev` (`OPERATOR` role; password handed privately).
**Do** — Look at the left navigation, then try the direct link `http://127.0.0.1:8080/aml/cases`.
**Enter** — Type the address directly.
**See** — The navigation has no **AML & Compliance** section (no AML Cases, Screenings, Rules or Reports links) because the session's authorities lack `aml.read_confidential`. The direct URL lands on **Dashboard** (`/dashboard`) instead of the case queue, with 0 page errors. The direct admin API `GET http://127.0.0.1:8080/api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` answers HTTP **403** (refused) with `{"code":"EDGE_AUTHORITY_DENIED","message":"The supplied administrative session does not carry the required authority","details":{"required":["COMPLIANCE","MLRO","aml:read","aml:write"]}}` (`EDGE_AUTHORITY_DENIED`: the admin edge refused because the session lacks the required authority); the same 403 applies to `/api/v1/admin/aml/cases` and `/api/v1/admin/aml/rules`. The operator-cases endpoint does not expose the case either: `GET http://127.0.0.1:8080/api/v1/admin/operator-cases/10be6c18-d37b-747e-8889-000000021565` answers HTTP 404 `OPERATOR_CASE_NOT_FOUND` (the case is hidden from that list).
**Meaning** — Wrong-role staff cannot read confidential AML data through the UI, the route or the API; the refusal happens in the admin edge and core policy, not by merely hiding a link.
**If not** — If `uat.operator@pg.dev` does not exist or cannot sign in after a database reset, this is a missing fixture: stop this action and report it. The non-confidential `OPERATOR` account must be recreated through the real admin invitation/activation flow (or `core-rs admin create` with the password supplied privately) as part of the Phase 4 fixture; do not use `dev-admin` or any wildcard `*` account as the wrong-role account because they carry `aml.read_confidential`. If the operator sees AML pages or gets HTTP 200, that is a P1 confidentiality bug (high-severity defect) — record the session's role and authorities and stop.

**What grew on the sealed copy:** no copy is added or visible for this seat; the absence is the proof.

**Pass when (read-only):** as this `OPERATOR` session, the admin AML list and detail endpoints return HTTP 403 (required `COMPLIANCE`, `MLRO`, `aml:read`, `aml:write`), the operator-case endpoint returns 404 and the UI route lands on Dashboard. Read from the admin API.

**Fold — Proof (walked run).** `uat.operator@pg.dev` was created during Phase 0 through the real invitation/activation flow; authorities: `attempt:inquire, attempt:read, case:read, case:write, kyb:read, kyb:write, merchant:read, report_engine:run` — no `aml:*` and no `aml.read_confidential`. Edge guard required `COMPLIANCE|MLRO|aml:read|aml:write` (`backend-rs/bins/admin-edge/src/routes.rs:933-943`); core confidentiality gate `backend-rs/bins/core-rs/src/routes/admin_aml.rs:334-363`; operator-case hiding `backend-rs/bins/core-rs/src/routes/admin_operations/operator_cases.rs:969-972`; exact 403 body quoted in See.

**Next (the only one):** **Day 5 · Action 3: see only the payment as the shop owner** → Action 3.

##### Action 3 — See what the person concerned sees: the merchant owner

**Where** — Merchant portal `http://127.0.0.1:8085/` (or `http://127.0.0.1:8082/`), signed in by hand as the merchant owner of the case, `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly` (`MERCHANT_ADMIN` role). Menu **Payments** (`/portal/payments`).
**Do** — Sign in with email and password. When prompted for **Verification code**, open the **Maildev** inbox at `http://127.0.0.1:1080/`, read the latest **Your sign-in code** email (6-digit code valid 5 minutes), enter the code, then open **Payments**. Find the row for reference `PA-MXVMDH1X-9D1A69552A` (use the table search/filter if shown).
**Enter** — Merchant email and password (handed privately) plus the 6-digit email code; reference `PA-MXVMDH1X-9D1A69552A`. If this synthetic merchant account's password is unknown (it is not part of the standard handover), first use **Forgot password** on the Merchant portal with the email above, read the 6-digit reset code in Maildev, set a new password (never write it in the file or screenshot), then sign in and do the email-code step.
**See** — The merchant's own Payments table shows the payment with status **CREATED**, substatus **AML_HOLD**, on the row (API row: `{"reference":"PA-MXVMDH1X-9D1A69552A","status":"CREATED","substatus":"AML_HOLD","customerLabel":"094****863"}`), with the normal merchant fields (reference, rail, provider, status, amount, commission, net, customer, application, dates). It does **not** contain the confidential case reference, `triggerReason`, `reviewerNotes`, severity inputs or the `confidential` flag. Calling the admin AML API with this merchant session is refused: `GET http://127.0.0.1:8080/api/v1/admin/aml/cases/<id>` via the admin edge answers HTTP 401 `AUTH_INVALID` (wrong session audience — the session was issued for the Merchant portal), and via the merchant edge `/api/v1/admin/aml/cases/<id>` answers HTTP 404 (no route); the sandbox/merchant APIs expose no AML case endpoint, and merchant report templates flagged `requires_confidential_aml` are excluded from the merchant catalog and host config.
**Meaning** — The person the case is about sees only that their own payment is on hold; the confidential evidence, rule trigger and reviewer notes stay hidden, honouring the no-tipping-off rule.
**If not** — If the merchant sees case notes, rule or reviewer fields, or gets HTTP 200 on an admin AML route, that is a P1 confidentiality bug — record it and stop. If login says you are rate-limited (`429 RATE_LIMITED`: too many attempts), wait for the cooldown or use the already-issued sign-in code within its 5-minute window. If the merchant owner account is missing after a reset, stop and report a missing fixture; do not use `dev-merchant@payment-gateway.local`, which is a different merchant.

**What grew on the sealed copy:** only the shop's own copy is visible: a payment row stamped `CREATED` with substatus `AML_HOLD`; no envelope details.

**Pass when (read-only):** the merchant Payments API returns reference `PA-MXVMDH1X-9D1A69552A` with `status: "CREATED"`, `substatus: "AML_HOLD"` and contains none of `reviewerNotes`, `triggerReason` or `confidential`. The admin AML route with this session returns 401/404, not 200. Read from the merchant API.

**Fold — Proof (walked run).** Merchant row `{"reference":"PA-MXVMDH1X-9D1A69552A","status":"CREATED","substatus":"AML_HOLD","customerLabel":"094****863"}`; confidential keys present: False. Admin edge call with the merchant session → 401 `AUTH_INVALID`; merchant edge `/api/v1/admin/aml/cases/<id>` → 404. Source: `backend-rs/bins/core-rs/src/routes/merchant/report_catalog.rs:1554-1559` and `report_writes.rs:4829` exclude `requires_confidential_aml` templates; merchant payment response omits AML case fields. Maildev received the reset and sign-in codes in memory.

**Next (the only one):** **Day 5 · Action 4: cross-check the confidential record** → Action 4.

##### Action 4 — Cross-check the same record is confidential and the merchant copy is stripped

**Where** — Admin portal `http://127.0.0.1:8080/`, back as `dev-admin@payment-gateway.local` (COMPLIANCE); read-only database check shown on the slip panel if needed.
**Do** — Confirm the case is `confidential = true` and has a `reviewer_notes` value (possibly null) and `trigger_reason = AML_RULE:AML-SINGLE-LARGE-SYNTHV1`; confirm the merchant row from Action 3 has no confidential fields. Do not open the detail drawer (blocked by the same 500).
**Enter** — Nothing.
**See** — The admin list row shows **AML-CONFIDENTIAL** and the restricted banner. The read-only database check returns `IN_REVIEW | HIGH | t | AML_RULE:AML-SINGLE-LARGE-SYNTHV1` for `status | severity | confidential | trigger_reason` (the case reference is computed by the API; the database columns are `subject_id`, `status`, `severity`, `confidential`, `trigger_reason`). The merchant response from Action 3 has none of those keys.
**Meaning** — Proves the same record is confidential and visible to one role while stripped from the other views.
**If not** — If the database shows `confidential = false`, choose another confidential case and restart Action 1. If the merchant response has extra AML fields, log a confidentiality defect.

**What grew on the sealed copy:** the author's copy is confirmed sealed (`confidential: true`), and the merchant copy is confirmed to have no confidential lines.

**Pass when (read-only):** the read-only query confirms `confidential = true` and `trigger_reason = AML_RULE:AML-SINGLE-LARGE-SYNTHV1` for case `10be6c18-d37b-747e-8889-000000021565`, while the merchant payment row for the subject attempt contains no confidential fields. Read from the Live database and API.

**Fold — Proof (walked run).** Subject attempt `10be6c18-d37b-747e-8889-0000000137a4`; amount `19530.0000 LYD`; rule `AML-SINGLE-LARGE-SYNTHV1` (`AML_RULE:AML-SINGLE-LARGE-SYNTHV1`); merchant `Zainab Al-Ghariani Foodstuffs - Misrata` (`10be6c18-d37b-747e-8889-0000000000e2`); DB query `select id, subject_id, status, severity, confidential, trigger_reason from aml_cases where id='10be6c18-d37b-747e-8889-000000021565'` returns `IN_REVIEW | HIGH | t | AML_RULE:AML-SINGLE-LARGE-SYNTHV1`. Merchant payment check output: `{'reference': 'PA-MXVMDH1X-9D1A69552A', 'status': 'CREATED', 'substatus': 'AML_HOLD'}` and `confidential keys present: False`.

**Next (the only one):** **See the three-seat ready check** → Ready check.

#### Data Lab way (quick) — one click away

A link **Switch to Data Lab** collapses the by-hand actions and opens the single read-only action below. The label reads **Not working yet — built in Phase 4** (the old Data Lab actions are broken; the replacement is part of the Phase 4 build).

**Where** — UAT Studio → Data Lab → action **Find one confidential AML case and record who must not see it** (read-only).
**Do** — Press **Run**.
**Enter** — Nothing.
**See** — When built in Phase 4: the read-only result `{caseId, caseRef, subjectReference, merchantEmail, confidential:true, allowedRole, deniedRole}` and the prefilled three comparisons. Today the button shows **Not working yet — built in Phase 4** and points you to the by-hand path.
**Meaning** — Finds the existing confidential case and the two comparison accounts without changing anything; the tester still signs in by hand in Actions 1–3.
**If not** — Use the by-hand way; Data Lab never signs you in or changes what you must observe.

**Data Lab does (when built in Phase 4):** queries the test server's real `aml_cases` table and owning merchant (no mutation), returns the case and accounts, and confirms the operator account exists (or creates the non-confidential `OPERATOR` test account through the documented admin flow if missing). **Data Lab just did these for you:** found the seeded confidential case (`10be6c18-d37b-747e-8889-000000021565` / `AML-00021565`), identified the owning merchant account and the non-AML `OPERATOR` account, and prefilled the three comparisons below.

#### You are ready when (same check for both ways)

The read-only check shows three green lines; no tick boxes: (1) as `dev-admin@payment-gateway.local` you see **AML Cases** with the **AML-CONFIDENTIAL** banner and the `AML-00021565` row (API as an MLRO service session returns a `confidential:true` row); (2) as `uat.operator@pg.dev` the AML section is absent, `/aml/cases` lands on **Dashboard** and the admin AML API returns HTTP 403; (3) as the owning merchant account the payment shows `AML_HOLD` substatus and its API row has no confidential keys (UAT Studio goes through these reads as server-side checks; its service sessions never sign you in, you still sign in by hand in Actions 1–3). If any line is red, the action's **If not** above tells you what to fix.

**Next (the only one):** **Finish the week → Home** (or **Jump anywhere** from Home).

---

## Failure and blocked wording (used consistently on every screen)

- **Wrong role or no permission:** name the missing authority and say that the refusal is the product working; never suggest sharing an admin session or using a wildcard account.
- **Known product defect:** say `Blocked on this test server today`, state the exact symptom and cause, say what still works and how to continue, and name the Phase 4 fix. Never ask the tester to fake a result.
- **Missing fixture (for example `uat.operator@pg.dev` after a database reset):** say `Missing fixture`, state the exact account and the fix (Phase 4 fixture ensures it, or recreate via the documented admin flow), and do not continue on the wrong account.
- **Not built yet (Data Lab Phase 4 actions):** the action shows the label `Not working yet — built in Phase 4` with a link back to the by-hand way; it never pretends to succeed.
- **Backend or server down:** name the service and the read-only check to confirm it (for example `GET /api/v1/admin/sandbox/overview` must return 200 with `plane: "SANDBOX"`); do not guess a replacement host or port.
- **A test fails:** record the observed value and the expected value from the read-only check, the attempt/link IDs where relevant, and stop before creating duplicate data. Never mark a failed check as passed.
