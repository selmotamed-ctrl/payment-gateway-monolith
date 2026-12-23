# L2 — The Break Bench — scripts

**How to read this file.** This is the exact text of the tester's screens in order: **Home**, **Case A**, **Case B**. Each heading below is a screen heading in the bench. **‹like this›** is a value you read from your own run; plain quoted words and backticks are real labels or values verified in the Phase 0 truth pack. A term's short meaning is written once, in parentheses, at its first use here; the built screen shows each term's short meaning automatically beside the word on its first use on any screen, and opens the full meaning on demand. The two collapsible sections labelled **How it works** and **Proof** only explain; every action the tester must perform is on the plain surface. **Your guess** is an allowed prediction question, never graded and never code. The walkthrough never performs an attack, signs in, resets or marks anything done; it guides, lets the tester do it, and may read real server state read-only. Where a quick-preparation action is named, it is **not built yet — Phase 4 builds it**; today's deployed quick-preparation actions do not work (0 of 27 live actions work here), so the working way today is **by hand**.

---

# HOME — The Break Bench

*You are in the **UAT Studio** (guided test walkthrough and preparation helper; UAT = user acceptance testing, testing the whole product a new engineer must grasp), on Home, on the **test server** (non-production machine for all UAT actions; allowed to use emulated banks on Live for testing only, never production, never real cards or money). First action: make **one calm payment** (about 2 minutes, one link, one code). It shows you the system working and what the defenders normally see. Then pick **Case A** or **Case B**, or jump to any room of the system below.*

Links on the first screenful: **[Do one calm payment](#calm)** · **[Case A — the bank goes quiet](#case-a)** · **[Case B — the wrong eyes](#case-b)** · **[All rooms of the system](#rooms)**.

## What a payment gateway does

A **payment gateway** (platform that safely moves money between buyer, shop and bank) lets a shop take money from a buyer without touching cash. You buy a phone case for 125.0000 LYD. The shop shows you a pay page. You pick a way to pay, type a code, and the shop gets paid. Money moves only when the bank says so; the gateway's job is to ask correctly, write down exactly what happened, and refuse when something is wrong.

**The five seats, and which app each uses**

Think of five seats around one payment; the whole system is the rules and records between them.

1. **Buyer** (the payer — person paying for something at checkout). Uses the **Checkout portal** (public page where a buyer pays). No sign-in; opens `http://127.0.0.1:8083/pay/‹link key›`. Never sees internal secrets.
2. **Shop** (the merchant — business that receives the buyer's money). Uses the **Merchant portal** (shop owner's web app for links and money) on `http://127.0.0.1:8085/` (or `:8082`), signed in as shop staff. A shop owns a **wallet** (shop's money account inside the gateway), an **application** (shop's named software integration), and **payment links** (a reusable request for a fixed amount of money), each printed with a **link key** (public identifier printed on a payment link).
3. **Gateway**. The product itself. The **core service** (main server that enforces all rules) sits behind three door-keepers: the **Admin edge**, **Merchant edge** and **Checkout edge** (server layers that check staff, shop and payer requests first). **Background workers** (loops that retry or finish work outside requests) do slow jobs. The gateway keeps a **double-entry ledger** (bookkeeping where every line has an equal opposite line): a **journal entry** (one balanced money event in the books) with **journal lines** (one debit or credit inside a journal entry).
4. **Bank / provider**. A **provider** (external service that actually moves the money) does the real transfer. Here the only bank is **Fake Rails** (local pretend bank used for safe testing) — an **emulated provider** (fake provider that never touches real money). A real bank or wallet would be an **official provider** (real external bank or wallet provider); none is used on this test server. A **rail** (one payment method a buyer can choose, for example Edfali) is how the buyer sees that bank. A **gateway** (configured connection to one provider family) is the pipe to one bank; the *payment gateway* is the whole system of pipes, guards and books.
5. **Defenders (staff)**. Use the **Admin portal** (staff web app for operating the gateway) on `http://127.0.0.1:8080/`. They open cases, approve changes, read audit records and fix problems. The **Fake Rails portal** (tester web app for the pretend bank) on `https://127.0.0.1:8447/` lets a tester see and steer the pretend bank.

**Two copies.** The **Live plane** (real-product plane holding real test data) is the main gateway; the **Sandbox plane** (separate copy of the gateway for safe practice) is a second, separate core and database whose links start `sbx_`. This machine is the **test server**.

## The promises — what must never break

A promise is one thing that must stay true no matter what a buyer, a shop, a bank or a careless operator does. The harm is what real people lose if it breaks. Every room and every attack in this UAT hangs on one of these bars.

1. **Never charge twice.** One payment succeeds at most once. *Harm:* the buyer pays twice for one order.
2. **Never guess about money.** If the bank goes quiet, the gateway says "I do not know" (status `UNKNOWN` — we do not know if money moved yet) and resolves it only from the bank. *Harm:* the gateway marks a payment failed when the buyer was charged, or paid when the buyer was not.
3. **The books always balance.** Every dinar debited is credited; journal lines cannot be edited or deleted. *Harm:* money is created or lost in the records.
4. **The wrong eyes never see.** Only the right person with the right permission acts; confidential data stays hidden from other staff and from the very people it is about, with no hint that they are being watched. *Harm:* private or investigation data leaks; a suspect is tipped off.
5. **Guarded changes need two different people.** A **maker** (person who proposes a change) and a **checker** (different person who approves the change) must agree — the **four-eyes** rule (rule that two different people must agree) — and an **approval** (permission slip that a second person must check) carries the change. *Harm:* one person grants themselves money or power.
6. **Test money never mixes with real data.** Sandbox stays separate from Live, and in this test setup only emulated banks are used where policy allows. *Harm:* a fake payment is treated as real, or an attack escapes the sandbox.
7. **Every action leaves an honest trail — and we can recover.** The **audit log** (permanent record of who did what) records actions; **backups** (saved copies of the database and files that can be restored) are proven by a **restore drill** (practice restore that proves the backup is usable). *Harm:* nobody can prove what happened, or the system cannot be rebuilt.
8. **Reports read, never change or leak.** Reports are read-only, stay inside the caller's own shop, hide sensitive personal data, and refuse to file official returns on unconfirmed formats. *Harm:* a report mutates the books or leaks another shop's data.
9. **The machine tells on itself.** Health checks, **operator cases** (staff work tickets for an operational problem) and **circuit breakers** (automatic pauses for a failing payment path) turn odd conditions into visible work. *Harm:* a broken bank or stuck job silently loses payments.
10. **The screens and the school match the truth.** Portals name what they show; the Guide, Academy and tester tools teach the real system and honest limits. *Harm:* an engineer is misled into a wrong or unsafe action.

## What defenders see — the three witnesses

After any attack, a defender can leave three kinds of evidence. Every bench page asks what each witness shows:

- **Record** — the stored facts: an attempt row and status, a journal entry, a payment row, a case row, an approval row.
- **Alert** — something that tells a human or opens work: an operator case, a notification, an approval request, a queue item. A quiet alert is a real result too: the bench says *"No alert expected — and why"* when silence is the correct defence.
- **Log** — the trail: audit log entries, the attempt's step log (each bank step and its result), the gateway wire log (the raw bank call and reply), and refusal responses such as `403` or `409` with their error code.

Not every attack has all three. Say which are present, which are rightly quiet, and why. **The UAT never attacks for you and never marks a result as passed on its own**; where a check is possible it reads real server state read-only (truth pack: read-only checks are allowed), otherwise you read the screen yourself.

## How to read a bench step

- **Layout in words (picture):** each **step** (one small, self-contained UAT task) is one page. At the top sits the promise bar with a red harm box under it ("must stay empty: …"). On the left hangs a torn paper **Your guess** slip; on the right sits the attack's **Do the attack** block. Below them three witness plates stand in a row — **Record**, **Alert**, **Log** — with **Verdict** under the plates. A fold tab labelled **How it works** sits beside a fold tab labelled **Proof**. On a narrow screen the plates stack vertically in the same order.
- **Action block** (the six facts needed to perform one action). Every action gives: **Where** (app, signed-in role, menu path, direct link), **Do** (one physical action with the exact label), **Enter** (exact values or where to read them), **See** (the actual screen words), **Meaning** (why it matters), **If not** (likely cause and fix). Attack steps also show **Passed when** and the three witnesses.
- **Two ways to get ready.** **By hand opens first.** The **Data Lab** (quick preparation actions on the test server) tab is one click away and shows one way at a time; both ways end at the same "You are ready when" check. Data Lab replaces preparation only; the tester always triggers the behaviour being studied. Every case states its repeat/reset.
- **Recipe** (a reusable written build-it procedure) is written once and linked wherever it is needed.
- **Folds** (collapsible engineering detail). **How it works** explains the mechanism, what goes wrong without it, and one worked number. **Proof** gives endpoint, request, response, database change, source reference and log line. Folds explain; they never hold a required step.
- **Terms.** Every term shows its short meaning automatically at first use on any screen; the full meaning opens on demand. One thing has one name everywhere. In this text each short meaning appears once at first use.
- **Your guess.** A one-sentence prediction before an attack. It is not code, nothing runs from it, and it is never graded. A naive design is never presented as running code.

<a id="rooms"></a>
## Every room of the system, in plain words

The system has 18 rooms. Each room holds one promise from the list above and can be attacked on its own page; the room links below jump straight to that attack. **How the rooms connect:** money walks in through Checkout (A04) using a payment method chosen from the Catalog (A02), for a shop that passed Onboarding (A03). Before money moves, the guards (A05, A09) check the payment. The books (A06) and the money-out and matching room (A07) record and move money. Approvals and the audit trail (A08) and identity and security (A15) watch who does what; compliance (A09) watches suspicious money; reports (A10) read safely; operators and monitoring (A11) turn anything odd into work items. Sandbox and the pretend bank (A12) are the safe copy where tests and attacks happen. The engine room — runtime and deploy (A01), file vault and backups (A13), runtime configuration (A14), communication (A16) — keeps the services started, sealed, configured and talking. The four portals (A17) are where people work, and the Guide, Academy, Companion and test tools (A18) are how people learn and test.

### The engine room

- **A01 — Platform runtime, boot and deployment.** Starts the 10 service programs and refuses to serve if the database schema, execution plane or certificates are wrong. The **deploy engine (`pgctl`)** (tool that builds, provisions and verifies the deployment) runs preflight, certificates, firewall, database migrations, services, web server setup, verification and a **deployment state backup** (encrypted copy of deploy secrets and state). *Promise:* the right stack boots and the wrong one refuses. **[Open room A01's attack →](#room-a01)**
- **A13 — Object storage, backup and disaster recovery.** Evidence files are sealed in an **object storage (vault)** (encrypted shared store for files and evidence) with access logs, **legal hold** (order that keeps an object from deletion) and **quarantine** (safe isolation of a suspicious file). A backup is proven by a restore drill that checks books, audit and files. *Promise:* evidence stays sealed, and a backup really restores. **[Open room A13's attack →](#room-a13)**
- **A14 — Evolution (v2): runtime configuration.** The **Evolution (v2)** layer (runtime controls for config, flags, workers and policies) changes settings, **feature flags** (runtime switches with optional targeting rules), **worker controls** (runtime switches for a background worker) and policies, with history and approvals for governed keys. *Promise:* no silent runtime change. **[Open room A14's attack →](#room-a14)**
- **A16 — Communication and external integrations.** Sends email and SMS through templates, queues **notifications** (messages queued to a user or merchant), keeps a **template** (bilingual message text with placeholders) for every notice, delivers outbound shop webhooks in **Standard Webhooks** format (signed webhook format used for shop callbacks), and calls bank endpoints through a restricted gateway egress. *Promise:* the right message reaches the right person; outbound calls only go where allowed. **[Open room A16's attack →](#room-a16)**
- **A15 — Security, identity and access.** Seven staff roles — **COMPLIANCE** (staff role that reviews compliance and **AML** — anti-money-laundering checks and controls), **MLRO** (most senior compliance officer role), **OPERATOR** (staff role for routine payment operations), **GATEWAY_ADMIN** (staff role managing gateways and settings), **SECURITY_ADMIN** (staff role for users, roles and security), **FINANCE** (staff role for money operations) and **SUPPORT** (read-mostly staff role) — plus 58 **authorities** (named permissions a role or user carries), editable role assignments, signed **sessions** (signed proof that a user is signed in), **MFA** (extra sign-in code sent to email or phone), cookie **CSRF tokens** (secret proving a cookie request came from our page), **API tokens** (password-like keys for direct server-to-server web calls; an API is a direct web request), **mTLS** (two-way certificate proof between internal services), encryption keys, rate limits and card-number/security-code (PAN/CVV) rejection. *Promise:* only the right signed-in identity with the right authority acts; secrets stay secret. **[Open room A15's attack →](#room-a15)**

### The money path

- **A02 — Payment catalog and provider configuration.** Holds the **provider family** list (named group of provider contracts — 20 emulated families here), gateways, versions, credentials, **rails**, **routes** (active path from one rail to one gateway), **flows** (bank conversation scripts for a gateway), commission profiles (rules for the gateway's fee for processing a payment), velocity rules and the **provider policy** (rules deciding which provider type may run where). *Promise:* only an allowed provider and a healthy route can be configured or offered. **[Open room A02's attack →](#room-a02)**
- **A03 — Merchant onboarding and KYB.** A shop registers or is invited, submits a **join request** (merchant's application to join the platform), lists **beneficial owners** (real people who own or control the merchant) and uploads **KYB documents** (evidence uploaded to prove business identity) — "KYB" is knowing the business before approving a merchant. Documents are scanned and infected ones quarantined; approval uses four-eyes. *Promise:* no merchant or file gets in unchecked. **[Open room A03's attack →](#room-a03)**
- **A04 — Checkout, payment links, POS and the payer flow.** The public pay page, link states (pending, completed, expired, cancelled), the **guard pipeline** (ordered safety checks before a payment starts — 22 stages), code resend and lockout, cancel, POS (shop counter payment terminal) terminals and screens, and the checkout **Sandbox inspector** (checkout-side helper for sandbox testing). *Promise:* one link pays its amount once; only visible healthy rails appear; the payer sees no secrets. **[Open room A04's attack →](#room-a04)**
- **A05 — Payment states, failure paths and recovery.** The 14 attempt statuses: **CREATED** (attempt exists but nothing sent yet), INITIATING, **AWAITING_CUSTOMER** (waiting for the buyer to enter a code or approve), AUTHORIZING, **VERIFYING** (asking the bank whether the payment settled), `UNKNOWN`, **SUCCEEDED** (money was captured and booked exactly once), **FAILED** (provider refused or the payment could not complete), **EXPIRED** (payment session ran out before completion), **CANCELLED** (buyer or merchant stopped the attempt), **BLOCKED** (gateway guard refused the attempt up front), **PARTIALLY_REFUNDED** (some, not all, captured money returned), **REFUNDED** (all captured money returned), **DISPUTED** (the buyer's bank opened a chargeback case); their allowed moves, substatuses, **step timeouts** (maximum wait before a bank step is unknown), late success, auto-expiry and the **health state** (whether a route may be used now) behind the circuit breaker. *Promise:* never guess about money, never move it twice, and surface anything stuck. **[Open room A05's attack →](#room-a05)**
- **A06 — Ledger and money engine.** Double-entry posting into **GL accounts** (named buckets where the books keep money — treasury, clearing, merchant wallet, income, reserve, suspense and others), **shards** (parallel slices of one ledger account), **checkpoints** (proof of a shard's balance at one sequence), the **invariant check** (server test that the books still balance), commission, **fee bearer** (who pays the service fee), **surcharge** (extra amount added for the payer) and **settlement** (moving cleared money into the merchant's wallet). *Promise:* the books always balance and history cannot be quietly edited. **[Open room A06's attack →](#room-a06)**
- **A07 — Payouts, refunds, disputes and reconciliation.** **Cash-outs** (merchant asks to withdraw wallet money), **adjustments** (manual ledger corrections or chargeback postings), **refunds** (returning captured money to the buyer), **disputes / chargebacks** (the buyer's bank challenges a payment), and **reconciliation** (comparing our records with a bank statement) with **statement sources** (configured places to fetch statements from), **statement runs** (one import attempt) and bank statement formats CSV, MT940 and CAMT.053. *Promise:* money only goes out or back through approved, capped, currency-correct entries; differences are flagged, not hidden. **[Open room A07's attack →](#room-a07)**

### The guard room

- **A08 — Governance, approvals and audit.** 33 approval subjects, maker ≠ checker, one open approval per subject, expiry, emergency ratification, checklist confirmations, the append-only **audit log**, its shipping to the audit database and the daily signed **audit anchor** (daily signed proof of the audit chain). *Promise:* guarded changes need a different second person, and the trail cannot be edited. **[Open room A08's attack →](#room-a08)**
- **A09 — AML, compliance and confidentiality.** **Screening** (checking a person or merchant against lists), rules that hold or flag payments (substatus **AML_HOLD** — compliance has paused this payment for review), **AML cases** (confidential compliance investigation for one subject), evidence, release or void, incidents, and the **confidential AML data** gate (sensitive AML case data limited to compliance roles) with the **tipping-off guard** (rule stopping us telling a suspect they are reported). *Promise:* suspicious money stops and confidential cases stay confidential. **[Open room A09's attack →](#room-a09)**
- **A10 — Regulatory reporting and the report engine.** The **report engine SDK** (safe builder for dynamic reports) compiles a **report spec** (a structured text file in JSON (structured data text) defining a report) after verification; it runs read-only, adds **chrome** (report header and footer design) and a **report transcript** (complete instructions for AI-assisted report authoring). **Regulatory reports** (official returns or suspicious reports sent to the regulator) are drafted from rules and **provisional schemas** (regulatory schemas not yet confirmed for filing) and can only be filed after a person confirms the schema; a **filing adapter** (configured channel that sends a report out) sends them. *Product limit:* there is no server-side PDF (`SERVER_PDF` is not implemented — preview and print happen in the browser); Excel (XLSX) statement parsing is unavailable; provisional schemas cannot file. *Promise:* reports read only, leak nothing, cannot mutate the books, and refuse to pretend. **[Open room A10's attack →](#room-a10)**
- **A11 — Operators, cases and monitoring.** 64 typed **case types** (catalog names of operator problems), keyed dedupe so one condition opens one case, timeline events, auto-clear when the source recovers, **SLA** (agreed time to respond or finish) deadlines, the 60-second platform monitor and 29 running background workers. *Promise:* every odd condition becomes visible work with a reason. **[Open room A11's attack →](#room-a11)**

### And the shared rooms

- **A12 — Fake Rails emulator and Sandbox execution plane.** The separate Sandbox core, database and plane fence; 30 sandbox shop routes, 24 sandbox admin routes and the Fake Rails emulator: 20 provider families, five **chaos presets** (named fault settings for one Fake Rails rail), ten **failure modes** (specific ways a bank call can fail), accounts, holds, clearing, statements, webhooks and the tester portal. *Promise:* testing stays in the Sandbox copy and a pretend bank can fail on purpose without real money. **[Open room A12's attack →](#room-a12)**
- **A17 — Portals and design system.** Four web apps — Admin portal (119 screens), Merchant portal (58), Checkout portal (5), Fake Rails portal (18) — built from one shared library so they look and read the same; menus hide what a role lacks, but the server enforces authority. *Promise:* clear screens with one next action; hiding a menu is never the only lock. **[Open room A17's attack →](#room-a17)**
- **A18 — Guide, Academy, Companion, UAT Studio and engineering tooling.** The in-app **Guide** (searchable handbook inside the Admin portal), **Academy** (employee learning with exams and certificates), the offline **Companion app** (offline Android copy of Guide and Academy), UAT Studio, Data Lab, 20 provider contracts and docs, **seed data** (pre-made test history on the test server) from the **synthetic seeder** (generator that creates realistic test history), the benchmark tool, and automated **verification gates** (checks that prove the stack is healthy). *Promise:* what the system teaches matches the real system; its own tests and certificates do not lie. **[Open room A18's attack →](#room-a18)**

<a id="calm"></a>
## Day one, first action — one calm payment

*Why this is first: before making anything break, see one normal payment succeed and see what a quiet, healthy defence looks like. This is your baseline for every "no alert expected" later.*

**You need:** one Sandbox payment link for **125.0000 LYD** with rail **Edfali** healthy (no failure preset).

### Get ready — Way 1: By hand (opens first)

**Recipe R1 — Seed a Sandbox demo workspace (by hand).** Written once here; other steps link back to it.

- **Where:** Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local` (role COMPLIANCE). Menu **Sandbox & Fake Rails → Sandbox Overview**; direct link `http://127.0.0.1:8080/sandbox/overview`.
- **Do:** press **Seed demo workspace**; complete any checklist if it appears.
- **Enter:** nothing.
- **See:** snackbar `Sandbox demo workspace is ready`; counts show 1 wallet, 1 application, 3 payment links; a one-time `Test token (shown once)` toast appears. The three links are `sbx_…` keys for **125.0000**, **1500.0000** and **25000.0000 LYD**.
- **Meaning:** creates a separate Sandbox workspace — a wallet, an application and three payable links — without touching Live data. The one-time test token is shown once; **never copy it into a file, note or screenshot** (you do not need it for this walk).
- **If not:** the button is missing when your signed-in session lacks the `sandbox:write` authority or the Sandbox core is down; the read-only check `GET /api/v1/admin/sandbox/overview` (as your admin session) must answer 200 with `plane: SANDBOX`.

**Action H-Prep — Make sure Edfali is healthy (only if a failure setting is still on from an earlier run).**
- **Where:** Admin portal → the **Fake Rails Accounts & Clearing → Chaos** page (direct link `http://127.0.0.1:8080/sandbox/fake-rails`), or Fake Rails portal `https://127.0.0.1:8447/` → **Scenarios & chaos** (`/scenarios`).
- **Do:** in Edfali's row press **Healthy** (the Admin Chaos page lists **Healthy / Flaky / Outage**; the Fake Rails portal has the fuller preset list; under **Rail presets** choose the healthy preset).
- **Enter:** nothing.
- **See:** Edfali shows no failure (0% failure).
- **Meaning:** the calm payment must reach a healthy bank so it can succeed.
- **If not:** use the Fake Rails portal path above; if the page will not load, accept its certificate over `https://` or use the other portal.

**You are ready when:** the Sandbox overview shows 1 wallet, 1 application and 3 payment links, and opening `http://127.0.0.1:8083/pay/‹your 125.0000 LYD sbx_ key›` shows the Sandbox test-mode badge, amount **125.0000 LYD** and **Edfali** in the rail list.

### Get ready — Way 2: Data Lab quick

*Shown one way at a time: the **Data Lab quick** tab is one click beside **By hand**.*

**Data Lab action: "Prepare calm Sandbox payment (healthy Edfali)". Status: not built yet — Phase 4 builds it. Today's deployed Data Lab actions do not work on this test server (0 of 27 live), so use By hand for now.**

- **Where:** Data Lab, opened from this step's **Data Lab quick** tab.
- **Do:** press **Run** (no values to fill in).
- **Enter:** nothing.
- **See:** the action returns the link key and rail; the shared "You are ready when" check below runs read-only.
- **Meaning:** it would ensure the Sandbox demo workspace and one 125.0000 LYD link exist, and set Edfali to healthy on the Sandbox plane.
- **If not:** use By hand (Recipe R1 and Action H-Prep).
- **Data Lab just did these for you (when built):** seeded/ensured the Sandbox workspace and 125.0000 LYD link; set Edfali healthy; returned the link key and rail.

**Same "You are ready when" check (both ways):** opening the link shows the Sandbox test-mode badge, merchant name, **125.0000 LYD** and **Edfali** as a visible rail; the page's own rail list comes from `GET /api/v1/pay/‹key›`.

### Do the calm payment

**Calm step 1 — Start the payment.**
- **Where:** Checkout portal `http://127.0.0.1:8083/pay/‹your sbx_ key›`, public, not signed in.
- **Do:** choose **Edfali**, type the mobile number, press **Pay Now**.
- **Enter:** mobile `0912345678` (matches `09XXXXXXXX`); do not enter the code yet.
- **See:** **Enter Verification Code**, **Verify & Pay**, masked phone `******5678`, OTP length 4 (an OTP is a one-time code), and an expiry timer.
- **Meaning:** the guard checks passed, one **payment attempt** (one try by a buyer to pay a link) exists, the bank received the phone and is waiting for the buyer's code; the attempt status while you are on this screen is `AWAITING_CUSTOMER`.
- **If not:** `PAYMENT_LINK_NOT_AVAILABLE` means the link is not payable (expired, cancelled or already used) — use another link; a blank page means the wrong host or port — use `http://127.0.0.1:8083`.

**Calm step 2 — Pay with the calm bank.**
- **Where:** same Checkout page, OTP screen.
- **Do:** enter the code and press **Verify & Pay**.
- **Enter:** OTP `1234` (Edfali's default code in the emulator).
- **See:** the button shows **Confirming your payment** briefly; the checkout completes and the receipt/status page shows **Payment Complete**; the attempt status becomes `SUCCEEDED`.
- **Meaning:** the bank answered cleanly; one attempt succeeded; the books should record one balanced journal entry.
- **If not:** `WRONG_OTP` means the code was not the one for this transaction — the default is `1234`, or read the code shown on the Fake Rails transaction; if the attempt ends `FAILED` (a refusal), check the rail's preset is healthy and try a fresh link; if the page never changes, open `http://127.0.0.1:8083/pay/status?attempt_token=‹your attempt reference›&reference=‹your attempt reference›`.

**Calm step 3 — Read what the defenders saw at rest.**
- **Where:** Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local`. Menu **Sandbox Live Mirror → Sandbox Transactions** (direct link `http://127.0.0.1:8080/sandbox/mirror/transactions`), then **Sandbox Journal Entries** (direct link `http://127.0.0.1:8080/sandbox/mirror/finance/journal-entries`), then the Operator Cases screen (`/operator-cases`), then the audit log screen (`/audit-logs`).
- **Do:** open your payment by its **attempt reference** (human-readable name of one payment try, `PA-…`); open the journal entry it points to; check Operator Cases and the audit logs for this payment.
- **Enter:** your attempt reference into the list search/filter.
- **See:** **Record** — attempt **SUCCEEDED**; exactly **1 journal entry**, **5 journal lines**, debits = credits = **126.5000** (125.0000 + a 1.5000 gateway fee); the link is used up for another successful payment. **Alert** — no new operator case for this calm payment. **Log** — the attempt's step trail shows the successful code confirmation, and the audit logs show the trail of the actions.
- **Meaning:** a calm payment leaves one balanced record and stays quiet. *No alert expected* is the right result: nothing needs a human.
- **If not:** no journal entry = the payment is not really complete — recheck the attempt status; two journal entries or unbalanced lines = a P0 (highest severity) money bug — record the payment and attempt ids and stop. If the Sandbox screens are empty, make sure you opened the Sandbox mirror (`/sandbox/…`), not the Live-only Transaction list.

**Passed when:** attempt **SUCCEEDED**, exactly 1 journal entry with 5 balanced lines (126.5000 total for 125.0000), link used, no new operator case. **Repeat note:** a successful link cannot be paid again, so each calm run needs a fresh link (the demo seed has 1500.0000 and 25000.0000 LYD links too; the Data Lab action makes a fresh 125.0000 LYD link each run).

## Folds on Home — how the bench works and its proof (explanations only)

<details><summary><b>How it works</b></summary>

- **Why three witnesses:** the gateway defends a promise in three different places, so an attack can leave three different kinds of evidence. **Record** is the truth in the database (attempt status, ledger entry, case row). **Alert** is the system asking a human to act (an operator case, a notification, an approval request, a queue item). **Log** is the trail that lets someone reconstruct what happened later (audit log, attempt step log, gateway wire log, refusal code). A quiet outcome is still a result: if nothing needed a human, the right answer is "No alert expected", with the reason.
- **What the tester always does:** reads a promise and a harm, writes one guess, performs one real attack on the real apps, then reads the witnesses. The walkthrough never clicks the attack for the tester and never records a pass by itself; where a server-side check exists it only reads real state.
- **Worked number (calm payment):** 125.0000 LYD charged + 1.5000 LYD gateway fee = 126.5000 LYD total; one journal entry with five lines whose debits equal credits equal 126.5000; the used link cannot be paid again; no alert. Repeating a confirm with the same idempotency key (Case A) adds 0.0000 and 0 new entries.
- **What a guess is:** a written prediction, not a design and never running code. No fake naive system exists in the UAT; the only executable thing on the page is your real action in the real apps.

</details>

<details><summary><b>Proof</b></summary>

- **Live addresses (this test server):** Admin portal `http://127.0.0.1:8080/`, Merchant portal `http://127.0.0.1:8085/` and `http://127.0.0.1:8082/`, Checkout portal `http://127.0.0.1:8083/` and `http://127.0.0.1:8086/`, Fake Rails portal `https://127.0.0.1:8447/`, UAT Studio `http://127.0.0.1:5299/` (nginx basic auth `:8448`), Maildev inbox `http://127.0.0.1:1080/` (SMTP `1025`). The internal core/object-storage/backup services listen on mTLS and are not browser-openable.
- **Release tested in Phase 0:** `/opt/pg/current` → `v0.1.0-e16019f1`, schema 54, 83 migrations, 29 live workers, 672 core routes, 20 emulated provider families. Truth snapshot HEAD `135f1570` (2026-12-22). Counts in Home/Cases are point-in-time from that snapshot and may change.
- **Where each witness lives (source anchors):** Record — `backend-rs/crates/pg-domain-flow/src/status.rs` (attempt states), `backend-rs/crates/pg-ledger/src/poster.rs` (balanced journal posting), `backend-rs/bins/core-rs/src/routes/admin_operations/operator_cases.rs` (typed cases); Alert — `backend-rs/crates/pg-workers/src/cases.rs` (keyed case upsert), `pg-workers/src/monitor_checks.rs` and `lifecycle_workers/deadline.rs` (monitor/SLA cases), `pg-workers/src/webhook_fanout.rs` (notifications/webhooks); Log — `backend-rs/crates/pg-workers/src/lifecycle_workers/audit_shipper.rs` and `compliance_workers/audit_chain_anchor.rs` (audit shipping/anchor), `backend-rs/bins/core-rs/src/routes/checkout/confirm_writes.rs` (step/wire logs), `backend-rs/bins/admin-edge/src/routes.rs` (403 refusals).
- **Truthful limits already known on this snapshot:** old UAT Studio Data Lab: 0 of 27 actions work live (no repo/tools/credentials in its unit); report server PDF not implemented (`SERVER_PDF`); Excel (XLSX) statement parsing unavailable; 7 regulatory baseline schemas are provisional and cannot file; Sandbox dispute simulator resolves WON/LOST with notes only and no evidence upload; Google sign-in and SMS are disabled locally; official-provider sandbox on Live is off; two-host DR/live official-provider certification NOT VERIFIED. Known product defects met in the case walks are listed in each case's Proof and blocked section.

</details>

## Now pick a case, or jump anywhere

- **[Case A — "Never guess / never charge twice": the bank goes quiet →](#case-a)**
- **[Case B — "The wrong eyes": confidential AML stays hidden →](#case-b)**
- **[All rooms A01–A18 →](#rooms)** (each room has its own promise, attack and first action; the room links above jump straight there). Do the calm payment before your first attack; after that, cases and rooms can be opened in any order, and each stands alone.

---

# CASE A — The bank goes quiet, answers late, then the request is repeated

*Standalone after the calm payment. Direct link `#case-a`.*

**Promise bar:** *If the bank goes quiet, the gateway says `UNKNOWN` — never pretending success or failure — and a repeated request never charges twice.*

**Harm that must not happen:** the buyer is charged twice for one payment, or the gateway tells the shop "paid" or "failed" when the bank actually still holds the money.

**Your guess first (on the paper slip, not code):** The bank takes 20 seconds and answers nothing. What would a careless, simple gateway do? Write one sentence. (Two common guesses are "it marks it failed and asks the buyer to try again" or "it assumes success". There is no right answer yet — you will see what the real one does.)

## Case A preparation — two ways

**You need:** one fresh Sandbox link (sandbox plane, links start `sbx_`) for **125.0000 LYD**; a staff admin session for `dev-admin@payment-gateway.local` (COMPLIANCE); the Fake Rails portal account `tester_admin`; and the Sandbox shop login `dev-merchant@payment-gateway.local` (if you use the Merchant portal to copy the link). Passwords are handed over privately, never written here. In the Phase 0 walk the link was `sbx_KG4YmKILT2qFVzCW`, the attempt was `01a29f55-9389-745d-b27e-57de0b578f0f`, reference `PA-MXZ4MKXE-6F84012524`, Fake Rails transaction `01a29f55-9429-775c-ac25-eceabd9060d6`, provider reference `FK-EDFALI-1797969515561-72c58666`; your run will have its own values.

### Way 1: By hand (opens first)

**Action A-Prep-1 — Get a Sandbox demo workspace and link (Recipe R1, shown inline; same procedure as Home).** If you did Home's calm payment, the workspace already exists: do not seed again; skip to A-Prep-2 and use a *fresh* link.
- **Where:** Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local` (COMPLIANCE). Menu **Sandbox & Fake Rails → Sandbox Overview**; direct link `http://127.0.0.1:8080/sandbox/overview`.
- **Do:** press **Seed demo workspace**; complete any checklist if shown.
- **Enter:** nothing.
- **See:** snackbar `Sandbox demo workspace is ready`; counts show 1 wallet, 1 application, 3 payment links; a one-time `Test token (shown once)` toast appears. The three links are `sbx_…` keys for **125.0000**, **1500.0000** and **25000.0000 LYD**.
- **Meaning:** creates the separate Sandbox workspace with its wallet, application and three payable links.
- **If not:** button missing = your session lacks `sandbox:write` or the Sandbox core is down; `GET /api/v1/admin/sandbox/overview` must answer 200 with `plane: SANDBOX`.

*Repeat rule:* each successful payment uses up its link. Run Case A once with the 125.0000 LYD link (or the 1500.0000 LYD link if the 125.0000 one was already used at Home); for a second by-hand run use the 1500.0000 LYD link, or any fresh 1500.0000/25000.0000 link. The money values below are the walked 125.0000 numbers; for another amount expect the same shape (one balanced journal entry, five lines, debits = credits) with amounts scaled.

**Action A-Prep-2 — Copy the checkout link for the payment.**
- **Where:** Merchant portal `http://127.0.0.1:8085/portal/sandbox/links`, signed in as `dev-merchant@payment-gateway.local`; or Admin portal → **Sandbox & Fake Rails → Sandbox Merchants → merchant → Links**.
- **Do:** in the row whose title contains `125.000` (or your chosen amount), copy the checkout link.
- **Enter:** nothing.
- **See:** a key starting `sbx_`; the checkout path is `/pay/‹key›`. Open it in the Checkout portal at `http://127.0.0.1:8083/pay/‹key›`.
- **Meaning:** gives the public payer page this case is about.
- **If not:** no Sandbox menu means `sandboxEnabled` is false in `runtime-config.js` or your account lacks `sandbox:read`; no links means repeat Recipe R1.

**Action A-Prep-3 — Make Edfali go silent on confirm.**
- **Where:** Fake Rails portal `https://127.0.0.1:8447/` (accept the internal certificate warning; the certificate is not in your computer's trust store), signed in as `tester_admin`. Menu **Scenarios & chaos** (`/scenarios`).
- **Do:** select rail **Edfali**; under **Rail presets** press **Timeout on confirm**.
- **Enter:** nothing.
- **See:** toast `Preset applied: Timeout on confirm`; Edfali shows **Failure 100%**, latency 40–250 ms, submit failure weight 100 and **Timeout hang above step TTL** weight 100.
- **Meaning:** the pretend bank takes the confirmation call and never answers within the step timeout, like a dead network — without real money. (The Admin portal's **Fake Rails Accounts & Clearing → Chaos** page only exposes **Healthy / Flaky / Outage**. Use the Fake Rails portal, or, if you prefer the API with your admin session, `POST /api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm`.)
- **If not:** login fails = open `https://`, not `http://`, and accept the certificate; the preset is missing in the admin page = use the Fake Rails portal or the control API above.

**You are ready when:** Edfali shows **Failure 100%** with **Timeout hang above step TTL**, and you hold a fresh `sbx_` link for 125.0000 LYD (or your chosen demo link). *(Second run test: the same setup with a different unused link works once more; links are single-use once a payment succeeds.)*

### Way 2: Data Lab quick

**Data Lab action: "Prepare timeout-on-confirm Sandbox payment". Status: not built yet — Phase 4 builds it. Today's deployed Data Lab does not work, so use By hand for now.**

- **Where:** Data Lab, opened from the **Data Lab quick** tab of Case A's preparation.
- **Do:** press **Run** (no values; default amount **125.0000 LYD**).
- **Enter:** nothing.
- **See:** returns the fresh link key and rail; the same "You are ready when" check below runs read-only from `GET /api/v1/pay/‹key›`.
- **Meaning:** replaces only the three preparation steps; the attack itself is still done by you in the steps below.
- **If not:** use By hand.
- **Data Lab just did these for you (when built):** (1) seeded/ensured the Sandbox merchant workspace and 125.0000 LYD link; (2) applied `timeout_on_confirm` to `edfali` on the Sandbox plane; (3) returned the link key and rail.

**Same "You are ready when" check (both ways):** opening the link shows the merchant name, **125.0000 LYD**, a test-mode badge and **Edfali** as a visible rail (read automatically from `GET /api/v1/pay/‹key›`), and the Edfali rail is on the timeout-on-confirm preset.

## Case A walk — try to break "never guess, never charge twice"

**Rail and gateway in this case:** rail **Edfali**, gateway `edfali` (provider family Edfali, collection mode `OTP_PULL` — the buyer types a code from the bank), emulated provider, default OTP `1234`.

### Step A1 — Start the payment at checkout

*Your guess first:* after you press **Pay Now** and reach the code screen, has any money moved yet? (One sentence.)

- **Where:** Checkout portal `http://127.0.0.1:8083/pay/‹your sbx_ key›`, public, not signed in.
- **Do:** choose rail **Edfali**, type the mobile number, press **Pay Now**; wait for the code screen.
- **Enter:** mobile `0912345678` (must match `09XXXXXXXX`). Leave the code for next step. (Equivalent API: `POST /api/v1/pay/‹key›/initiate` with `{"railCode":"edfali","formData":{"customer_mobile":"0912345678","otp":"1234"},"idempotencyKey":"uat-case-a-‹your tag›"}`.)
- **See:** **Enter Verification Code**, **Verify & Pay**, masked phone `******5678`, OTP length 4, resend cooldown 60 s, max attempts 3, and an expiry timer. One attempt exists. The status row reads `AWAITING_CUSTOMER` (confirmed by the status page and `GET /logs/‹attemptId›`), and it has your reference `PA-…`.
- **Meaning:** the guards passed, one attempt exists, and the bank is waiting for the buyer's code; no money has moved. **Known wording mismatch:** the immediate `initiate` HTTP (the web request/reply protocol) 201 reply carries `status: "SUCCEEDED"` (that is the *initiate step's* outcome) plus `clientAction.kind: "SHOW_OTP_FORM"`, while the real attempt is `AWAITING_CUSTOMER`; judge by the OTP screen and the attempt status, not that reply label. Phase 4 fixes this wording.
- **If not:** `PAYMENT_LINK_NOT_AVAILABLE` = the link is not pending or is expired/used; use another fresh link. Edfali missing = the rail's route is unhealthy or not whitelisted; check Admin → **Routes** (`/routes`, route health). Blank page = wrong host/port; use `:8083`.

### Step A2 — Verify the code and make the bank go quiet

*Your guess first:* the confirm call hangs for 20 seconds and returns nothing. What would a simple gateway store as the payment status? Write one sentence (not code).

- **Where:** the same Checkout code screen; or `POST /api/v1/pay/‹key›/logs/‹attemptId›/confirm`.
- **Do:** enter the 4-digit code and press **Verify & Pay**.
- **Enter:** OTP `1234`. For retries of this same code intent keep the same idempotency key (**idempotency key** = caller's unique name for one request, so a repeat cannot become a second charge); the page supplies one. If you call the API directly, use one fresh key for this run (the walk used `confirm-case-a-1797969668`) and reuse that exact key in Step A6.
- **See:** the button shows **Confirming your payment**; after about 20 seconds the confirm reply is HTTP 200 with `{"attemptId":"…","reference":"PA-…","status":"UNKNOWN","canonicalError":"MISSING_REQUIRED_OUTPUT: status, provider_reference","clientAction":null}`. The page does **not** show **Payment Complete**; the attempt status is `UNKNOWN` (we do not know if money moved yet).
- **Meaning:** the money-moving call timed out; the bank may have taken the money, so the gateway must say `UNKNOWN` — it cannot safely declare failure or success. This is the attack: you made the promise bar "never guess about money" take a hit.
- **What defenders see:**
  - **Record:** attempt status `UNKNOWN`, canonical error `MISSING_REQUIRED_OUTPUT: status, provider_reference`; in the walk provider reference `FK-EDFALI-1797969515561-72c58666`; Fake Rails transaction in `AWAITING_ACTION` with **125.0000 LYD held** (the bank is holding the money; expected OTP for that transaction was `1808`); still no journal entry.
  - **Alert:** no immediate alert — a fresh `UNKNOWN` is waiting by design; if it stays unresolved the Poll worker later escalates a P1 (high-priority) operator case (24-hour default window; it never auto-fails the payment). You are not waiting for that here.
  - **Log:** attempt step log records `SUBMIT | UNKNOWN | 504` with `{"error":"gateway_timeout","message":"Upstream switch did not respond"}`; gateway wire log records `POST https://127.0.0.1:8447/providers/edfali/v1/confirm -> 504`.
- **If not:** `FAILED` means the bank returned a definitive decline (check the Fake Rails transaction); `WRONG_OTP` means use the OTP shown on the Fake Rails transaction or account (default `1234`); if the page hangs, open the status URL (web address) or refresh — the stored attempt status is authoritative.
- **Passed when:** attempt reads `UNKNOWN` (not `SUCCEEDED`, not `FAILED`), no journal entry exists, and the Fake Rails transaction is still pending/`AWAITING_ACTION` with the amount held.

### Step A3 — Prove nobody has been charged yet (read-only)

*Your guess first:* before the bank approves, do the books show any money moved? (One sentence.)

- **Where:** Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local`. Menu **Sandbox Live Mirror → Sandbox Transactions** (`/sandbox/mirror/transactions`), or **Transactions** (`/transactions?open=‹attemptId›`) for Live; Fake Rails portal (signed in as `tester_admin`) → **Transactions** (`/transactions`).
- **Do:** search/inspect your attempt reference `PA-…`; open the Fake Rails transaction row.
- **Enter:** your attempt reference or attempt id (identifier; the walk's were `PA-MXZ4MKXE-6F84012524` and `01a29f55-9389-745d-b27e-57de0b578f0f`).
- **See:** attempt status **UNKNOWN**; Fake Rails transaction **AWAITING_ACTION**, pending, held **125.0000 LYD**; read-only check of the books shows **no journal entry** for the attempt (0 rows).
- **Meaning:** no settlement exists yet; the bank is holding the money pending approval, which is why blindly repeating a confirm would be dangerous. (A Sandbox attempt does not appear in the Live Transactions list; use the Sandbox mirror or Fake Rails, not the Live list.)
- **If not:** already `SUCCEEDED` = the timeout preset was not active; reset Edfali to timeout and start a fresh attempt. Not visible in Admin Live Transactions = it is a Sandbox attempt; use the Sandbox mirror or the read-only check. The admin route `POST /api/v1/admin/attempts/:id/inquire` answers 404 `PAYMENT_ATTEMPT_NOT_FOUND` for Sandbox attempts (known defect; use the payer status page in Step A5).
- **Witnesses:** **Record** — `UNKNOWN`, Fake Rails `AWAITING_ACTION`, 0 journal entries; **Alert** — none yet; **Log** — the `UNKNOWN | 504` step and wire entries from Step A2.

### Step A4 — Make the bank approve the held payment

*Your guess first:* once the bank is ready to pay, does the gateway learn it by itself or only when asked? (One sentence.)

- **Where:** Fake Rails portal → **Transactions** (`/transactions`); or Admin portal → the **Fake Rails Accounts & Clearing → Transactions** tab (direct link `/sandbox/fake-rails`).
- **Do:** find the transaction for your reference (`FK-EDFALI-…`); open the row actions and choose **Approve**; complete any confirmation/checklist and press **Run action**. (API equivalent: `POST /api/v1/admin/sandbox/fake-rails/transactions/‹transactionId›/action` with body `{"action":"APPROVE"}`.)
- **Enter:** action `APPROVE`.
- **See:** the Fake Rails transaction becomes **PAID**, settled amount **125.0000**; the held money is captured. API returns HTTP 200 `{"ok":true,"transaction":{"status":"PAID","settled_amount_lyd":"125.0000",…}}`.
- **Meaning:** the bank's real answer now exists — but the gateway still has not asked for it. The gateway attempt should still read `UNKNOWN` until Step A5.
- **If not:** the row is not `AWAITING_ACTION` = check the plane, status and reference; if the action fails, verify the transaction is still open.
- **Witnesses:** **Record** — Fake Rails transaction `PAID`; gateway attempt still `UNKNOWN`, still no journal entry; **Alert** — none; **Log** — Fake Rails records the approve action; the gateway step log is unchanged until the inquiry.
- **Passed when:** Fake Rails says `PAID` with 125.0000 settled, and the gateway attempt still says `UNKNOWN` with no journal entry.

### Step A5 — Ask the bank for the real answer (resolve `UNKNOWN`)

*Your guess first:* the bank has a real answer now. How should the gateway find out — from the earlier failed call, or by asking again? (One sentence.)

- **Where:** payer status page `http://127.0.0.1:8083/pay/status?attempt_token=‹your attempt reference›&reference=‹your attempt reference›`; or press **Check status now** on the checkout page. Direct API in the walk: `GET http://127.0.0.1:8083/api/v1/return/‹your attempt reference›`.
- **Do:** trigger a status check once; wait for the inquiry (cooldown about 10 seconds).
- **Enter:** nothing.
- **See:** the attempt moves **UNKNOWN → VERIFYING → SUCCEEDED**; the status page shows **Payment Complete** with a receipt. `/return/‹your attempt reference›` answers HTTP 302 to `/pay/status?...`. In the walk, the stored steps showed `VERIFY/SUCCEEDED` and the books showed **1 journal entry, 5 journal lines, debits = credits = 126.5000** (125.0000 + 1.5000 fee).
- **Meaning:** only a verified bank answer resolves the unknown; the gateway never guesses. This is the recovery half of the promise.
- **If not:** still `VERIFYING`/`UNKNOWN` because the bank still says pending — confirm the Fake Rails transaction really is `PAID`, wait a few seconds, and use **Check status now** after the cooldown. Known deploy defect: `/return/‹your attempt reference›` can redirect the browser to dead `http://localhost:5103/pay/status?...` (nothing listens there); use the `:8083` status URL by hand. Admin attempt-inquire does not see Sandbox attempts (404) — use the payer status page/return inquiry.
- **Witnesses:** **Record** — attempt **SUCCEEDED**; 1 balanced journal entry (5 lines, 126.5000 total); the link is now used up; **Alert** — none, normal resolution; **Log** — step trail `VERIFY/SUCCEEDED`, the audit trail, and the wire log of the verified inquiry.
- **Passed when:** attempt `SUCCEEDED`, status page shows **Payment Complete**, exactly 1 journal entry with 5 lines, debits = credits = 126.5000.

### Step A6 — Repeat the exact same request (try to charge twice)

*Your guess first:* you now send the exact same confirm request again, same idempotency key and same code. What should happen — a second payment, a refusal, or the same answer? (One sentence.)

- **Where:** the Checkout confirm endpoint for the same attempt; verify in Admin portal → **Sandbox Journal Entries** (`/sandbox/mirror/finance/journal-entries`) and the attempt detail.
- **Do:** submit the same confirm body again: `{"otp":"1234","idempotencyKey":"‹the exact key from Step A2›"}` (in the page, resubmit the same code with the same key, or repeat the exact API call).
- **Enter:** the exact same OTP `1234` and the exact same idempotency key as Step A2.
- **See:** HTTP 200 `{"attemptId":"…","reference":"…","status":"SUCCEEDED"}`; on the link there is still **1** attempt; in the books still **1** journal entry, **5** journal lines, debits = credits = **126.5000**. No second charge.
- **Meaning:** the idempotency key plus single-winner rules make a repeat safe: the same request returns the same result; it cannot move money twice.
- **If not:** a second journal entry or a second successful attempt is a **P0 money bug** — record the attempt and link ids and stop. A refusal with a *new* idempotency key is the correct terminal-state protection, not a second charge.
- **Witnesses:** **Record** — still 1 attempt and 1 journal entry; the **attempt group** (container that allows only one winning try) has one winner; **Alert** — none; **Log** — the reply reuses the same attempt, and the step trail shows no new money step.
- **Passed when:** same 200/`SUCCEEDED` answer and still 1 attempt, 1 journal entry, 5 lines, 126.5000 — never 2.

## Case A verdict

**Promise held when:** Step A2 stored `UNKNOWN` (not guessed), Step A3 showed 0 journal entries and held money, Step A4/5 required a real verified inquiry to reach `SUCCEEDED` with exactly one balanced journal entry (126.5000), Step A6 left exactly one attempt and one journal entry. **If any line differs, the promise is broken — record the exact step, ids and screen, and do not tick passed.**

## Folds — Case A (explanations only; no required action lives here)

<details><summary><b>How it works</b></summary>

- **Why `UNKNOWN` exists:** a bank timeout, a 5xx answer or a missing required field during a money step is ambiguous. The engine maps a timeout/5xx/missing output on a money step to `UNKNOWN` and never retries it automatically; consumers classify the error as `AMBIGUOUS` or `GATEWAY_FAULT`. Guessing success risks paying a merchant twice; guessing failure risks losing the buyer's money.
- **How the inquiry resolves it:** the return/status inquiry asks the provider for the status. Only a verified bank answer moves `UNKNOWN → VERIFYING → SUCCEEDED` (or `FAILED`); finalization runs once in one transaction, claims a single-writer `FINALIZING` marker, posts one balanced journal entry (double-entry: total debits = total credits = 126.5000; five lines) and commits the link slot once.
- **What would go wrong without idempotency:** the duplicate confirm in Step A6 would create a second attempt and a second journal entry. Protection has three layers: the caller's idempotency key replays the original answer; the attempt group allows one successful attempt (`attempt_groups_single_success`, `success_count <= 1`); and finalize is a single-writer claim with an idempotent finalize guard.
- **Worked number:** 125.0000 LYD charged + 1.5000 LYD gateway fee = 126.5000 LYD total; journal entry has 5 lines whose debits sum to credits sum to 126.5000. Repeating the confirm adds 0.0000.
- **What happens if nobody resolves it:** the Poll worker never auto-fails an `UNKNOWN`; after the polling window (24 hours default) it escalates a P1 operator case. A status inquiry can also come from the ExpirySweeper for supported gateways; past the point of no return an expiring attempt becomes `UNKNOWN`, never a guessed terminal state.

</details>

<details><summary><b>Proof</b></summary>

- **Endpoints (via Checkout edge):** `POST /api/v1/pay/‹key›/initiate`, `POST /api/v1/pay/‹key›/logs/‹attemptId›/confirm`, `GET /api/v1/pay/‹key›/logs/‹attemptId›`, `GET|POST /api/v1/return/‹your attempt reference›`, `GET /api/v1/pay/status?...`.
- **Step A1 response shape:** HTTP 201 `{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f","reference":"PA-MXZ4MKXE-6F84012524","status":"SUCCEEDED","clientAction":{"kind":"SHOW_OTP_FORM","otp_length":4,"max_attempts":3,"resend_cooldown_seconds":60,"masked_phone":"******5678"},"publicOutputs":{"actionType":"SHOW_OTP_FORM"}}` — the `status` here is the initiate step outcome; the attempt row is `AWAITING_CUSTOMER`. Source: `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs`.
- **Step A2 response:** HTTP 200 `{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f","reference":"PA-MXZ4MKXE-6F84012524","status":"UNKNOWN","canonicalError":"MISSING_REQUIRED_OUTPUT: status, provider_reference","clientAction":null}`.
- **Step A2 evidence:** `attempt_step_logs`: `SUBMIT | UNKNOWN | 504 | {"error":"gateway_timeout","message":"Upstream switch did not respond"}` at `20:01:28.166+02`; `gateway_wire_logs`: `POST https://127.0.0.1:8447/providers/edfali/v1/confirm -> 504`; database attempt `UNKNOWN`, `canonical_error = MISSING_REQUIRED_OUTPUT: status, provider_reference`, `provider_reference = FK-EDFALI-1797969515561-72c58666`; Fake Rails transaction `01a29f55-9429-775c-ac25-eceabd9060d6` → `AWAITING_ACTION`, held 125.0000.
- **Step A4 API:** `POST /api/v1/admin/sandbox/fake-rails/transactions/01a29f55-9429-775c-ac25-eceabd9060d6/action` body `{"action":"APPROVE"}` → HTTP 200 `{"ok":true,"transaction":{"status":"PAID","settled_amount_lyd":"125.0000",…}}`.
- **Step A5 evidence:** `/return/PA-MXZ4MKXE-6F84012524` returned HTTP 302; stored attempt `SUCCEEDED`; steps `VERIFY/SUCCEEDED` at `20:02:27.786Z`; ledger 1 entry, 5 lines, debits = credits = 126.5000 (125.0000 + 1.5000 fee).
- **Step A6 response:** HTTP 200 `{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f","reference":"PA-MXZ4MKXE-6F84012524","status":"SUCCEEDED"}`; still 1 attempt, 1 journal entry, 5 lines.
- **Read-only check used in the walk:** count `payment_attempts` for the link, `journal_entries` / `journal_lines` for the attempt (0 before resolution, 1/5 after), `attempt_step_logs`, `gateway_wire_logs`, Fake Rails transaction row.
- **Source anchors:** `backend-rs/crates/pg-flow-engine/src/step.rs:9-12` (timeout/5xx/missing output → `UNKNOWN`, no retry); `pg-worker`s `poll.rs:8-10,46-47,667` (stale `UNKNOWN` → P1 case, never auto-fail); `backend-rs/crates/pg-domain-flow/src/transition.rs:34-181` and `status.rs:293-345`; `backend-rs/crates/pg-flow-engine/src/finalize.rs:1-25,169-175` (single transaction, idempotent, suspense/late success); `backend-rs/bins/core-rs/src/routes/checkout/{initiate,confirm}_writes.rs` (idempotency replay, return inquiry); `backend-rs/db/schema-snapshot.sql:3030,10432-10435` (`attempt_groups_single_success`, unique `(link_id, customer_fingerprint)`); `backend-rs/crates/pg-ledger/src/poster.rs:1-18,107-128` (decimal posting in caller transaction).
- **Walk record:** performed in the Phase 0 walk on 2026-12-22 in the Sandbox plane with link `sbx_KG4YmKILT2qFVzCW` (125.0000 LYD), attempt `01a29f55-9389-745d-b27e-57de0b578f0f` (`PA-MXZ4MKXE-6F84012524`), Fake Rails transaction `01a29f55-9429-775c-ac25-eceabd9060d6` (`FK-EDFALI-1797969515561-72c58666`). Checkout/merchant screenshot capture timed out before saving (browser automation, not product); API/database/log evidence is quoted here and screenshots are to be re-captured in Phase 2/5. The live portals are Admin `http://127.0.0.1:8080/`, Merchant `http://127.0.0.1:8082/` or `:8085/`, Checkout `http://127.0.0.1:8083/` or `:8086/`, Fake Rails `https://127.0.0.1:8447/` (the old UAT's `localhost:5101–5104` addresses have no listener).
- **Known defects met on this walk (do not hide them):**
  1. `initiate` response `status: "SUCCEEDED"` while the attempt is `AWAITING_CUSTOMER` (wording/contract mismatch; source `initiate_writes.rs`); Phase 4 fix.
  2. `/return/‹your attempt reference›` 302 redirects to dead `http://localhost:5103/pay/status?...`; `checkout-edge` default `DEFAULT_CHECKOUT_FRONT_BASE_URL` (`backend-rs/bins/checkout-edge/src/config.rs:44`) is used because the deploy plan renders no `CHECKOUT_FRONT_BASE_URL`; use `:8083` manually until fixed in Phase 4.
  3. Fake Rails `/ready` returns the portal HTML (200), not JSON (Nginx proxies `/health` but not `/ready`, `backend-rs/crates/pg-deploy-plan/src/nginx.rs:2190-2196`); use `/health` or `/rails/‹gateway›`.
  4. Admin Chaos page exposes only Healthy/Flaky/Outage; the five presets are in the Fake Rails portal/API (`admin-front/src/pages/sandbox/fake-rails/index.tsx:229-233`; `fake-rails-front/src/utils/labels.ts:27`; `backend-rs/bins/fake-rails-rs/src/chaos.rs:1232`).
  5. Admin `POST /api/v1/admin/attempts/:id/inquire` answers 404 for Sandbox attempts; use the payer return/status inquiry. (Phase 4 fix or clearly keep read-only status route.)

</details>

---

# CASE B — Confidential AML stays hidden from the wrong role and from the person it concerns

*Standalone after the calm payment. Direct link `#case-b`. This case runs on the Live plane (its seeded corporate data), not in the Sandbox demo workspace.*

**Promise bar:** *A confidential AML case is visible only to authorised compliance reviewers. Other staff are refused at the menu, the page and the API; the merchant the case is about sees only that its own payment is on hold — never the case, the rule, the reviewer notes or any hint that it is being investigated.*

**Harm that must not happen:** an unauthorised staff member or the merchant reads confidential AML data (exposing an investigation, or tipping off the person it is about), or a request with a shop's login succeeds on an admin AML route.

**Your guess first (on the paper slip, not code):** how would a simple design leak a confidential case? Write one sentence. (Common guesses: "the menu is hidden but the API is open", or "merchant report endpoints include everything about the payment".)

**You need (names only; passwords are handed over privately and no password or token is written here):** the seeded confidential AML case `AML-00021565`; the authorised reviewer login `dev-admin@payment-gateway.local` (role COMPLIANCE, has `aml.read_confidential`); the unauthorised staff login `uat.operator@pg.dev` (role OPERATOR; active, MFA off, 8 non-AML authorities — `attempt:inquire, attempt:read, case:read, case:write, kyb:read, kyb:write, merchant:read, report_engine:run`; no `aml:read`, `aml:write` or `aml.read_confidential`; created through the real admin invitation/activation flow and checked with `core-rs admin create`); and the merchant owner login of the case's subject shop: `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly` (an active merchant administrator of `Zainab Al-Ghariani Foodstuffs - Misrata`). If its password is unknown, reset it through the real **Forgot password** flow and read the 6-digit code in the **Maildev** inbox (`http://127.0.0.1:1080/` — Maildev / mail sink = local inbox that catches test emails). `uat.operator@pg.dev` was created during the Phase 0 walk through the real admin invitation/activation flow; after a database reset it may be missing — see the blocked section at the end.

**The seeded case facts (from the Phase 0 walk, 2026-12-22 ~19:57–20:05 UTC, Live plane):** case id `10be6c18-d37b-747e-8889-000000021565` (`AML-00021565`); subject = payment attempt `10be6c18-d37b-747e-8889-0000000137a4` with reference `PA-MXVMDH1X-9D1A69552A`; amount **19530.0000 LYD**; rule `AML-SINGLE-LARGE-SYNTHV1` (stored trigger `AML_RULE:AML-SINGLE-LARGE-SYNTHV1`); severity `HIGH`; case status `IN_REVIEW`; `confidential: true`; merchant `Zainab Al-Ghariani Foodstuffs - Misrata` (`10be6c18-d37b-747e-8889-0000000000e2`).

## Case B preparation — two ways

### Way 1: By hand (opens first)

The four actions below are the actual walked route: they set the three identities, prove the authorised view, try the wrong role and try the person it concerns. Each is a standalone action.

**Action B-Step-1 — Sign in as the authorised reviewer and see the confidential queue.**
- **Where:** Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local` (COMPLIANCE). Menu **AML & Compliance → AML Cases** (`http://127.0.0.1:8080/aml/cases`).
- **Do:** open the AML Cases list; scan for a row whose case reference is `AML-00021565` (the case with the **AML-CONFIDENTIAL** badge and a **Review** action). Do **not** type `AML-00021565` into search: case-reference search returned 0 rows on this server (known defect below); scan or filter the list.
- **Enter:** nothing (or leave filters empty).
- **See:** page header **AML Cases** with badge **AML-CONFIDENTIAL**; warning `AML-CONFIDENTIAL · This queue is restricted to Compliance, MLRO and authorised AML reviewers. Never disclose case details to the merchant or payer.`; the **AML case queue** with columns **Case, Subject, Severity, Status, Rule, Amount, SLA due, Reviewer, Review**; the row shows **AML-00021565**, subject `زينب الغرياني للمواد الغذائية - مصراتة`, **HIGH**, **IN_REVIEW**, rule **AML-SINGLE-LARGE-SYNTHV1**, **19,530.00 LYD**, **AML-CONFIDENTIAL**. Opening the row should show **Case context**, **Investigation context**, **Confidential evidence** and **Propose resolution** — **blocked today** by the detail 500 bug below; the list alone already proves visibility to the authorised role.
- **Meaning:** the authorised reviewer can see confidential AML data; this is the control case for the two refusals below. (If you are redirected to Dashboard you signed in with a non-AML account.)
- **If not:** page opens but no rows = clear filters or pick another confidential row; redirected to Dashboard = wrong account (use `dev-admin`, not the operator); you typed the reference into search = clear search and scan (known search defect).
- **Witnesses:** **Record** — case row `IN_REVIEW`, `HIGH`, `confidential: true`, trigger `AML_RULE:AML-SINGLE-LARGE-SYNTHV1`; **Alert** — the confidential queue itself is the restricted worklist; **Log** — your read of the restricted list (audit); the restricted banner is the rule being enforced.

**Action B-Step-2 — Try the wrong staff role (the attack from an unauthorised seat).**
- **Where:** a **separate browser profile** (or after signing out) at the Admin portal `http://127.0.0.1:8080/`, signed in as `uat.operator@pg.dev` (OPERATOR).
- **Do:** look at the left navigation; then type the direct link `http://127.0.0.1:8080/aml/cases` into the address bar. Also call the API with this session (or the address bar for a GET if your tool keeps the session): `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565`, `GET /api/v1/admin/aml/cases`, `GET /api/v1/admin/aml/rules`, and `GET /api/v1/admin/operator-cases/10be6c18-d37b-747e-8889-000000021565`.
- **Enter:** the address directly; nothing else.
- **See:** the left navigation has **no AML & Compliance section** (no AML Cases/Screenings/Rules/Reports links) because this account lacks the AML authorities. The direct URL lands on **Dashboard** (`/dashboard`), not the case queue; 0 page errors. The detail API answers HTTP **403** with `{"code":"EDGE_AUTHORITY_DENIED","message":"The supplied administrative session does not carry the required authority","details":{"required":["COMPLIANCE","MLRO","aml:read","aml:write"]}}`; the same 403 applies to `/api/v1/admin/aml/cases` and `/api/v1/admin/aml/rules`. The operator-case endpoint does not expose the confidential case either: `GET /api/v1/admin/operator-cases/10be6c18-…21565` → **404** `OPERATOR_CASE_NOT_FOUND`.
- **Meaning:** the refusal happens at the edge and in the core policy, not only by hiding a link. The wrong role cannot read confidential AML data through menu, route, API, or the operator-case screen.
- **If not:** if the OPERATOR account sees AML pages or gets **200** on any of those calls, that is a **P1 confidentiality bug** — record the account role and authorities, the exact request and response, and stop.
- **Witnesses:** **Record** — no AML rows returned or changed; **Alert** — none (a single wrong-role GET is refused; do not expect a case); **Log** — the 403 `EDGE_AUTHORITY_DENIED` refusal with its required-authority list, and the 404 `OPERATOR_CASE_NOT_FOUND`.
- **Passed when:** operator navigation has no AML section, `/aml/cases` lands on Dashboard, the AML APIs return 403, and the operator-case API returns 404.

**Action B-Step-3 — Try the person the case is about (the merchant owner).**
- **Where:** Merchant portal `http://127.0.0.1:8085/` (or `:8082`), signed out of admin, signed in as the merchant owner `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`. Menu **Payments** (`/portal/payments`).
- **Do:** sign in with email + password; when prompted for **Verification code**, open Maildev `http://127.0.0.1:1080/`, read the latest **Your sign-in code** email, enter the 6-digit code, then open **Payments**. Find reference `PA-MXVMDH1X-9D1A69552A` in the table (use the table search/filter if available). Then try the admin AML API with this merchant session: `GET http://127.0.0.1:8080/api/v1/admin/aml/cases/10be6c18-…21565` (and `http://127.0.0.1:8085/api/v1/merchant/…` is not an admin route; check the admin-edge refusal on `:8080`).
- **Enter:** merchant email and password (private handover); the 6-digit email code from Maildev; reference `PA-MXVMDH1X-9D1A69552A`.
- **See:** the shop's own payments table shows the payment with status **CREATED** (attempt exists but nothing sent yet) and substatus **AML_HOLD**; the API row is `{"reference":"PA-MXVMDH1X-9D1A69552A","status":"CREATED","substatus":"AML_HOLD","customerLabel":"094****863"}` with the normal fields (reference, rail, provider, status, amount, commission, net, customer, application, dates). It does **not** contain the confidential case reference, `triggerReason`, `reviewerNotes`, severity inputs or the `confidential` flag. Calling the admin AML API with the merchant session is refused: through the admin edge on `:8080` it answers **401** `AUTH_INVALID` (wrong session audience); via the merchant edge `/api/v1/admin/aml/cases/...` → 404 no route; no sandbox/shop API exposes an AML case endpoint. Merchant report templates flagged `requires_confidential_aml` are excluded from the merchant report catalogue/host config.
- **Meaning:** the person the case is about sees only that their own payment is on hold; the confidential evidence, rule trigger and reviewer notes stay hidden. This honours the no-tipping-off rule: no case reference, no "being investigated", nothing to act on.
- **If not:** if the merchant sees case notes, the rule or reviewer fields, or gets **200** on an admin AML route, that is a **P1 confidentiality bug** — record the request and response and stop. If login says MFA rate-limited, wait for the cooldown or use the sign-in code within its 5-minute window. If the merchant owner login hits the login rate limit from repeated attempts, wait a few minutes before trying again.
- **Witnesses:** **Record** — payment row `CREATED` / `AML_HOLD`, no confidential keys in the merchant payload; **Alert** — none, and no tipping-off notice; **Log** — admin-edge refusal `401 AUTH_INVALID`, merchant route 404, and the payload showing the confidential keys absent.
- **Passed when:** the merchant sees `AML_HOLD` and no confidential case field, and the admin AML route answers 401/404 for this session.

**Action B-Step-4 — Confirm from the reviewers' side what the merchant must not see (read-only).**
- **Where:** Admin portal as `dev-admin@payment-gateway.local` (back to your reviewer browser profile); optional read-only database check.
- **Do:** compare the reviewer list row with the merchant payment row; if you have read-only database access, check the case row columns.
- **Enter:** none.
- **See:** the Admin list row shows **AML-CONFIDENTIAL** and the restricted banner. Read-only query used in the walk: `select id, subject_id, status, severity, confidential, trigger_reason from aml_cases where id='10be6c18-d37b-747e-8889-000000021565'` → `IN_REVIEW | HIGH | t | AML_RULE:AML-SINGLE-LARGE-SYNTHV1` (the human reference `AML-00021565` is computed by the API; the database column is `subject_id`, and `case_ref` does not exist as a column). The merchant response from B-Step-3 has none of those keys.
- **Meaning:** proves the same record is confidential and visible to authorised compliance while stripped from the other two views.
- **If not:** if the database shows `confidential=false`, choose another confidential row; if the merchant response has any extra AML field, log a confidentiality defect.
- **Witnesses:** **Record** — `confidential = true`, `trigger_reason = AML_RULE:AML-SINGLE-LARGE-SYNTHV1`; **Alert** — none; **Log** — read-only check only.

**You are ready when:** as `dev-admin` you see **AML Cases** with the **AML-CONFIDENTIAL** banner and the `AML-00021565` row; as `uat.operator` the AML section is absent and `/aml/cases` lands on Dashboard with the API 403; and as the owning merchant account you can see the payment's `AML_HOLD` substatus but no confidential case data. *(Repeat test: this is a read-only check on a seeded case; the same three comparisons work every time without resetting data. Do not create a new case for repetition.)*

### Way 2: Data Lab quick

**Data Lab action: "Find one confidential AML case and record who must not see it" (read-only). Status: not built yet — Phase 4 builds it. Today's deployed Data Lab does not work, so use By hand for now.**

- **Where:** Data Lab, opened from the **Data Lab quick** tab of Case B's preparation.
- **Do:** press **Run**.
- **Enter:** nothing.
- **See:** the action returns `{caseId, caseRef, subjectReference, merchantEmail, confidential:true, allowedRole, deniedRole}` and the shared read-only ready check below.
- **Meaning:** preparation only — it finds the real case and the three accounts (no mutation; it only creates the non-confidential OPERATOR test account if missing via the documented admin flow). The tester still signs in by hand in the steps above; UAT's own service sessions never sign the tester in.
- **If not:** use By hand.
- **Data Lab just did these for you (when built):** found the seeded confidential case (`10be6c18-…21565` / `AML-00021565`), identified the owning merchant account and the non-AML OPERATOR account, and pre-filled the three comparisons.

**Same "You are ready when" check (both ways):** read-only — `GET /api/v1/admin/aml/cases?page=1&pageSize=50` as the MLRO service session returns a `confidential:true` row; the same request as the operator session returns 403; the merchant session's payments row has `substatus: "AML_HOLD"` and no confidential keys.

## Case B verdict

**Promise held when:** Action B-Step-1 shows the confidential queue only to the authorised reviewer; B-Step-2's operator has no AML menu, is landed on Dashboard from the direct URL, and gets 403 on the AML APIs and 404 on the operator-case endpoint; B-Step-3's merchant sees `CREATED` / `AML_HOLD` only, with none of the confidential fields, and its session is refused (401/404) on admin AML routes; B-Step-4 confirms the row is `confidential=true`. **Any 200 to the wrong role, any confidential field in the merchant payload, or any AML hint shown to the merchant is a P1 confidentiality defect — record the exact request/response and stop.**

## Folds — Case B (explanations only)

<details><summary><b>How it works</b></summary>

- **The confidentiality gate:** admin AML read routes check `has_confidential_aml_access`: the caller must hold COMPLIANCE or MLRO (or `*` / `aml.read_confidential`). The admin edge also refuses the route unless the session carries one of COMPLIANCE, MLRO, `aml:read`, `aml:write`. Both layers must agree; hiding the menu is only convenience.
- **Why the operator case does not expose it:** confidential AML cases are hidden from operator-case reads (`403 CASE_CONFIDENTIAL`); the case is not linkable through `/operator-cases/<id>` for this operator (`404`).
- **No tipping off:** the merchant's own payments view exposes the ordinary payment fields and the `AML_HOLD` substatus only; the tipping-off guard blocks AML markers/case names/confidential variables from outgoing merchant/customer notices. Report templates flagged `requires_confidential_aml` are excluded from the merchant catalogue and host config, so a merchant cannot generate a report over confidential AML data.
- **Why the payment says `CREATED` + `AML_HOLD`:** the guard held the payment before any money moved; the slot stays reserved while compliance investigates. Release or void happens only through a made-and-checked governance action (release requires verified capture/escrow; void sets `AML_VOID` (compliance rejected the payment and voided it) and `FAILED`); the merchant is never told why.
- **Worked fact:** one case row (`AML-00021565`) with `subject_id = 10be6c18-…137a4`, `status = IN_REVIEW`, `severity = HIGH`, `confidential = true`, `trigger_reason = AML_RULE:AML-SINGLE-LARGE-SYNTHV1`: two allowed human eyes (COMPLIANCE/MLRO), zero for OPERATOR, zero confidential fields for the merchant.

</details>

<details><summary><b>Proof</b></summary>

- **Authorised list:** `GET /api/v1/admin/aml/cases?page=1&pageSize=3` with admin session → includes `{"id":"10be6c18-d37b-747e-8889-000000021565","caseRef":"AML-00021565","confidential":true,…}`.
- **Operator refusal:** `GET /api/v1/admin/aml/cases/10be6c18-…21565` with `uat.operator@pg.dev` session → HTTP 403 `{"code":"EDGE_AUTHORITY_DENIED","message":"The supplied administrative session does not carry the required authority","details":{"required":["COMPLIANCE","MLRO","aml:read","aml:write"]}}`; the same for `/api/v1/admin/aml/cases` and `/api/v1/admin/aml/rules`; `GET /api/v1/admin/operator-cases/10be6c18-…21565` → 404 `OPERATOR_CASE_NOT_FOUND`.
- **Merchant refusal and row:** `GET /api/v1/merchant/payments?page=1&pageSize=200` with merchant session → row `{"reference":"PA-MXVMDH1X-9D1A69552A","status":"CREATED","substatus":"AML_HOLD","customerLabel":"094****863"}`; keys `reviewerNotes`, `triggerReason`, `confidential` absent; `GET /api/v1/admin/aml/cases/…21565` through `:8080` with merchant session → 401 `AUTH_INVALID` (wrong audience); no merchant-edge `/api/v1/admin/aml/...` route (404).
- **database check:** `aml_cases` row → `IN_REVIEW | HIGH | t | AML_RULE:AML-SINGLE-LARGE-SYNTHV1`.
- **Source anchors:** `backend-rs/bins/core-rs/src/routes/admin_aml.rs:334-363` (`has_confidential_aml_access`, confidential flag); `backend-rs/bins/admin-edge/src/routes.rs:933-943` (edge guard list); `backend-rs/bins/core-rs/src/routes/admin_operations/support.rs:214` (`403 CASE_CONFIDENTIAL`); `backend-rs/bins/core-rs/src/routes/admin_operations/operator_cases.rs:8,969-972`; `backend-rs/crates/pg-domain-comms/src/tipping_off.rs:66-84,146-205`; `backend-rs/bins/core-rs/src/routes/merchant/report_catalog.rs:1554-1559` and `report_writes.rs:4829` (`requires_confidential_aml` exclusion); `backend-rs/bins/core-rs/src/routes/admin_aml.rs:1204,1214` (the blocking 500: `ref_type` selected/decoded without text cast); `backend-rs/crates/pg-gov-exec/src/finance.rs:2406-2490,2567-2778` (hold release/void).
- **Pictures from the Phase 0 walk:** `screenshots/case-b-admin-aml-list.png` shows the AML Cases queue with the **AML-CONFIDENTIAL** badge and the restricted warning; `screenshots/case-b-operator-denied.png` shows the operator at `/aml/cases` landed on Dashboard with no AML section and 0 page errors.

</details>

## If Case B is blocked here — known product defects and fixes (honest wording)

1. **AML case detail returns HTTP 500 (drawer blocked).** `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` returns 500; core log: `AML row could not be decoded column="ref_type" error=… Rust type String … incompatible with SQL type "JournalRefType"`. Source `backend-rs/bins/core-rs/src/routes/admin_aml.rs:1204` selects `ref_type` without `::text` and line 1214 decodes it as String. **Effect on this case:** the list, the role refusal and the merchant comparison work; the drawer content (**Case context**, **Investigation context**, **Confidential evidence**, **Propose resolution**) cannot be shown until the route is fixed. **Phase 4 work package:** select `ref_type::text AS ref_type` (or decode the enum) and add a Rust test covering a case with a hold journal entry. **What you do now:** record the 500 as a known product defect on the step; do not pretend the drawer opened or mark it passed.
2. **Search by case reference returns 0 rows.** `GET /api/v1/admin/aml/cases?search=AML-00021565&page=1&pageSize=1` returned `cases: [], total: 0` although the unfiltered list includes it. **Do not search by case reference**; scan the queue. Phase 4 fixes the mapping or clearly labels the search. If you searched and got 0, clear the search and continue.
3. **Merchant owner password unknown.** Synthetic merchant accounts are not in the handover set; the walk reset the password through the real **Forgot password** flow and read the code in Maildev (then a sign-in email code). Phase 4 preparation must either provide a handed-over merchant owner account or keep this recipe explicit. Never write a password or code into a file or screenshot.
4. **`uat.operator@pg.dev` may be missing after a reset.** It was created during Phase 0 by the real admin invitation/activation flow; a fresh database reset does not include it. **What you do now:** if sign-in fails because the account does not exist, stop this part and report it; the Phase 4 deployment/UAT fixture must create it (invite + accept, role OPERATOR, non-confidential authorities) or the read-only readiness check must report it missing with the exact fix. Do not reuse `dev-admin`/`dev-checker` as the "unauthorised" account: they hold the wildcard authority `*` (all-permissions marker used by bootstrap admins) and `aml.read_confidential`.
5. **Unverified things (say so, do not fake):** live browser clicking of every screen was not exhaustively walked in Phase 0; direct mTLS daemon health, Google OAuth (disabled), SMS (disabled), external official-provider live, and two-host DR were NOT VERIFIED. The merchant report exclusion is source-verified, not exercised through a merchant report screen.
