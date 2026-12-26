# Script — L3 "Four desks, one tray" (Seat Stencil)

Read this as the tester sees it: Home first, then Case A, then Case B. Every place the tester acts gives all six facts — **Where · Do · Enter · See · Meaning · If not**. Quoted **bold labels** are real app/UAT wording traced to the truth pack; where the truth pack gave no exact label, the action describes the control by its visible purpose and never invents a label. Endpoints and paths are traced to the truth pack.

**How terms look.** A word in *italics in brackets* right after a term is the short meaning the UAT *(user acceptance test — this guided walkthrough)* automatically shows beside that word the first time it appears on a screen; the full meaning opens on click. Glosses are written once here, at first use. A direct-linked screen auto-shows the same first-use glosses for its own words and one-line reminders with a link back to the one full explanation.

**How the frame works (one explanation, used everywhere).**
- Every screen is a **Seat Stencil** laid over one shared record: **Seat strip** (who you are, which app, signed in as whom, where in the handover), **Through your holes** (the real screen words + the action block), **Solid plate** ("From this desk you cannot see ___ because ___"), **Hatch slip** (what crossed to the next desk, and the **Change desk** control).
- Two folds sit under the surface, closed by default: **How it works** (mechanism + one worked number) and **Proof** (endpoint, request, response, database row, log line, code file). No required step is inside a fold.
- The UAT **never acts for you**. It opens links, shows definitions, copies values (copy only), and reads server state read-only to show **PASS / FAIL / NOT YET / BLOCKED**; it never signs in, seeds, pays, approves, resets, changes the fake bank, or ticks a box for you. You sign in by hand. Pass/fail is read automatically from the real server.
- Preparation switches show **one way at a time**: **By hand** opens first; **Data Lab (quick)** *(quick preparation actions on the test server)* is one click away. Both end at the same **"You are ready when"** check.
- **Data Lab honesty:** Data Lab actions named in this script are **Not working yet — built in Phase 4**. The current deployed Data Lab's live actions fail (its service has no server-side credentials or tooling); the "Not working yet" card states that and points to the by-hand way.

---

# HOME — `#home`

**First screenful.** Small strip: `Home · standing at the tray · no app open yet`. Headline: **Four desks, one tray.** Deck: "A payment gateway *(platform that safely moves money between buyer, shop, bank)* carries a buyer's *(the person paying at checkout)* money to the shop's *(merchant: the business receiving the money)* wallet *(the shop's money account inside the gateway)* through a bank *(provider: the outside service that actually moves the money)* — without losing it or taking it twice. You will learn it by sitting at one desk at a time and seeing only what that desk can see."

Next actions visible immediately: **Walk the practice payment across the four desks** (scrolls to the tray) · **Start Case A: the bank goes quiet** · **Start Case B: what the wall hides**.

**Picture in words (top of Home):** a wooden tray on two rails running between four desks under a long wall. On the tray lies one paper slip marked `37.500 LYD` *(Libyan dinar — the money type used in these tests; practice money, never real)*. Hanging on the wall above each desk is a square metal stencil card with cut-out holes; the solid part of each card has writing on it. Between desks, a small shuttered hatch. Nothing else is on the wall.

---

## 1. One everyday payment, start to finish (the practice slip)

A buyer at **Sara's phone shop** picks a 37.500 LYD charger. The shop has a **payment link** *(a reusable request for a fixed amount of money)* whose **link key** *(the public identifier printed on a payment link)* opens the **Checkout portal** *(the public page where a buyer pays)* in the buyer's browser. The buyer chooses a **rail** *(one payment method a buyer can choose, for example Edfali)* and presses **Pay Now**. Here is what the payment gateway *(the platform)* does, in ordinary words:

1. **Asks the bank.** It runs its safety checks, then sends the shop's request to the chosen **provider** *(the bank)*.
2. **Waits for an answer it can trust.** The buyer gets a **one-time code (OTP)** *(short code the buyer types to approve a payment)*; the bank answers approved, declined, still waiting, or nothing at all.
3. **Writes the result once.** A paid payment becomes **SUCCEEDED** *(money was captured and booked exactly once)*; a quiet bank becomes **UNKNOWN** *(we do not know if money moved yet)* — never guessed as failed or paid.
4. **Keeps balanced books.** Every paid payment writes a **journal entry** *(one balanced money event in the books)* with **journal lines** *(one debit or credit inside a journal entry)* in a **double-entry ledger** *(bookkeeping where every line has an equal opposite line)* so money never appears from nowhere.
5. **Moves cleared money to the shop's wallet** and leaves a receipt for the buyer, a row for the shop, and an entry for the bank.

---

## 2. Walk the practice payment across the four desks (the teaching cards)

Four stencil buttons sit where the tray begins: **Buyer**, **Shop**, **Gateway staff**, **Bank**. Only the chosen stencil is on the tray; the other three are dark. The tester presses each in turn; the same 37.500 LYD slip stays on the tray and what is visible through the holes changes.

**Action H1 — put a desk's stencil on the tray.**
- **Where:** UAT Home, the tray. No app open, nothing signed in.
- **Do:** press one of the four stencil buttons: **Buyer**, **Shop**, **Gateway staff**, **Bank**.
- **Enter:** nothing.
- **See:** that desk's card fills the tray: **Seat strip**, **Through your holes** (below), **Solid plate**, **Hatch slip**. Only one card is visible at a time. (If nothing changes, press once more or reload; one stencil only.)
- **Meaning:** you have taken one seat; you will see only what that seat sees, and the wall's reason for hiding the rest.
- **If not:** the buttons are keyboard-focusable; Tab to the button and press Enter. No card at all means the page script did not load — reload Home.

**The Buyer card — Through your holes.** You hold the Checkout portal, no sign-in. You see the shop's name, `37.500 LYD`, the list of rails, and **Pay Now**. After paying you see "Confirming…" and then the receipt.
**Solid plate.** "From this desk you cannot see the shop's wallet, the gateway's rules, the bank's ledger, or any other shop's payments. **Why:** you only need enough to pay safely; showing internal books or routing would expose the shop and the gateway."
**Hatch slip.** To the gateway: the chosen rail, your approval. Back from the gateway: whether you paid, and a receipt. You never see the gateway's conversation with the bank.

**The Shop card — Through your holes.** You hold the **Merchant portal** *(the shop owner's web app for links and money)*, signed in as the shop owner. You see the link you made, the payment's status, your wallet balance and statement, **disputes** *(a buyer's bank challenging a payment)* and requests to withdraw money.
**Solid plate.** "From this desk you cannot see the buyer's one-time code, the bank's own record, the gateway's double-entry books, or another shop's data. **Why:** you get the money answer and your own statements — not payer secrets or bank internals."
**Hatch slip.** To the buyer: the link key. From the gateway: one status and a wallet entry. To the gateway (when you ask): requests to send money back or withdraw that need a second person's check.

**The Gateway staff card — Through your holes.** You hold the **Admin portal** *(the staff web app for operating the gateway)*, signed in with one staff role. You see transactions, guard decisions, approvals, ledger entries, cases and reports — but split by role: an ordinary operator sees cases; a compliance reviewer sees confidential anti-money-laundering work; finance sees books.
**Solid plate.** "From this desk you cannot see confidential anti-money-laundering work unless your role allows it, you cannot approve a change you proposed yourself, and nobody can edit the journal or the audit log. **Why:** least privilege and maker-checker; the people who operate the gateway are walled from each other on purpose."
**Hatch slip.** From the buyer and shop: the payment request. To the bank: the rail call. From the bank: the answer. To the books: one balanced entry. When the bank is silent, the tray stops at the staff desk as a case.

**The Bank card — Through your holes.** You hold the **Fake Rails portal** *(the tester web app for **Fake Rails**, the local pretend bank used for safe testing)*, signed in as a bank tester. You see one bank transaction for this payment: waiting, held, paid or failed, and its own statement.
**Solid plate.** "From this desk you cannot see the gateway's ledger, the shop's wallet, other rails, or the buyer's other payments. **Why:** a bank only knows the conversation on its own rail."
**Hatch slip.** Back to the gateway: one canonical answer *(the gateway's single normalized provider answer)* — waiting, verifying, approved, declined or unknown. The bank never tells the buyer or the shop directly.

**One-line picture of the whole journey:** shop makes link → buyer pays → gateway checks and asks the bank → bank answers → gateway books once → shop wallet and buyer receipt. Gateway staff step in only when an answer is missing or disputed.

**Who takes part, and which app each uses** (shown as a strip under the four cards):
- Buyer → **Checkout portal** (public, no sign-in).
- Shop → **Merchant portal**.
- Gateway staff (operator, compliance, finance, security, admin) → **Admin portal**.
- Bank → in real life the bank's own system; on this **test server** *(non-production machine for all UAT actions)* the pretend bank is Fake Rails, with its **Fake Rails portal**. The test server runs providers as **emulated providers** *(fake providers that never touch real money)*. The main data is the **Live plane** *(real-product plane holding real test data)*; a separate copy is the **Sandbox plane** *(separate copy of the gateway for safe practice)*. The **testing server** *(non-production host allowed to use emulators on Live)* marker lets emulators run on Live here; that is not allowed in production.

---

## 3. The promises written on the tray rim

Seven short lines sit on the rim of the tray, each linking to the exact place in a step or area where the system keeps it:

1. **Never charge twice.** A repeated request with the same **idempotency key** *(the caller's unique name for one request)* returns the first result; an **attempt group** *(container that allows only one winning try)* allows one success.
2. **A silent bank is UNKNOWN, never guessed.** A money step that times out or answers ambiguously is never retried automatically; it waits for a verified answer.
3. **Nothing appears from nowhere.** Every posting has equal debit and credit lines; the journal and the **audit log** *(permanent record of who did what)* are append-only.
4. **Two people for sensitive changes.** The **maker** *(person who proposes a change)* and **checker** *(different person who approves it)* must differ; only one open **approval** *(permission slip a second person must check)* per record; this is the **four-eyes** *(rule that two different people must agree)* rule.
5. **Confidential AML stays behind its wall.** **AML** *(anti-money-laundering checks and controls)* cases are visible only to compliance roles; the **tipping-off guard** *(rule stopping us telling a suspect they are reported)* keeps them from the merchant and buyer.
6. **Trust only an answer asked for.** A bank's approval is trusted only after a verified inquiry; a timeout is resolved by asking, not assuming.
7. **We show our limits honestly.** No server-side PDF (the report **API** *(the server endpoints programs call)* answers "SERVER_PDF_NOT_CONFIGURED"; PDFs print from the browser preview); spreadsheets of statements in Excel (XLSX) format are refused (`XLSX_PARSER_UNAVAILABLE`) — only CSV, MT940 and CAMT.053 statement files (three bank-statement file formats: comma-separated, MT940 and CAMT.053) are parsed; **provisional schemas** *(regulatory schemas not yet confirmed for filing)* cannot file a **regulatory report** *(official return or suspicious report sent to the regulator)* until a person confirms them; the Sandbox dispute simulator only accepts WON or LOST plus a note; official-provider sandbox testing is switched off locally and external certification is not verified.

---

## 4. What lives behind the four desks — every area one drawer at a time

Below the tray is a wall of 18 drawers. Each drawer is opened by one tester click; it shows its area in one plain sentence, which desk can see it, and a jump link. They connect along one spine: **A01** runs the house → **A02** wires the banks → **A03–A04** bring shops and buyers in → **A05** carries one payment → **A06–A07** move and match money → **A08–A11** approve, watch, report and fix → **A12** is the practice twin → **A13** stores evidence and keeps safe copies → **A14–A15** change and protect the rules → **A16** talks to people → **A17** is the four desks' apps → **A18** teaches and checks the system.

1. **A01 Platform runtime & deployment** — the engines, back room and deploy control: one **core service** *(main Rust server that enforces all rules)*, edge front doors (the server layers that check staff/merchant/payer requests first), a Sandbox core, Fake Rails, the vault and backup daemon, started and verified by the deploy tool. *Seen by:* the deployer/operator desk only; desk users see none of the machine room. Link **Open A01**.
2. **A02 Payment catalog & provider configuration** — the catalogue of **gateway connections** *(configured connections to one provider family)*, rails, flows, credentials and their provider policy *(rules deciding which provider type may run where)*, so buyers see the right rails. *Seen by:* gateway staff; buyers see only rail names. Link **Open A02**.
3. **A03 Merchant onboarding & KYB** — a shop applies through a **join request** *(merchant's application to join the platform)*, uploads **KYB documents** *(evidence uploaded to prove business identity)*, declares **beneficial owners** *(real people who own or control a merchant)* and waits for a second-person decision. **KYB** = knowing the business before approving a merchant. *Seen by:* the shop (its own application) and reviewers; buyers/other shops see nothing. Link **Open A03**.
4. **A04 Checkout, payment links, POS & payer flow** — links, the payer's pay page, the guard checks before money moves, confirm/OTP/resend/cancel, and shop **POS terminals** *(card/physical counter terminals)* and their screens. *Seen by:* buyer (pay page), shop (links/terminals), bank (call). Link **Open A04**.
5. **A05 Payment states, failure paths & recovery** — the 14 states of a **payment attempt** *(one try by a buyer to pay a link)* and their legal moves, timeouts, expiry, duplicate prevention, dispute-safe late success, and staff recovery of unknown payments. *Seen by:* operator (internal states); buyer and shop see only the public status. Link **Open A05**.
6. **A06 Ledger & money engine** — the double-entry books, **GL accounts** *(named buckets where the books keep money)*, **shards** *(parallel slices of one ledger account)*, **checkpoints** *(proof of a shard's balance at one sequence)*, the **invariant check** *(server test that books still balance)*, **commission** *(the gateway's fee for processing a payment)* and **settlement** *(moving cleared money into the merchant's wallet)*. *Seen by:* finance staff and the shop's own wallet/statement; nobody else. Link **Open A06**.
7. **A07 Payouts, refunds, disputes & reconciliation** — **cash-outs** *(merchant asks to withdraw wallet money)*, **refunds** *(returning captured money to the buyer)*, **adjustments** *(manual ledger corrections or chargeback postings)*, chargebacks, and **reconciliation** *(comparing our records with a bank statement)* from a **statement source** *(configured place to fetch statements from)*. *Seen by:* finance/checker, the shop's own requests, the bank's statement. Link **Open A07**.
8. **A08 Governance, approvals & audit** — the **approval** queue across 33 subject kinds, the single-open approval rule, the append-only **audit log** and its daily signed **audit anchor** *(daily signed proof of the audit chain)*. *Seen by:* makers and checkers; nobody can edit audit rows. Link **Open A08**.
9. **A09 AML, compliance & confidentiality** — **screening** *(checking a person or merchant against lists)*, AML rules (7 types), **AML cases** *(confidential compliance investigations)*, holds and release, **confidential AML data** *(sensitive case data limited to compliance roles)*, and incidents. *Seen by:* the COMPLIANCE role *(staff role that reviews compliance and AML)* and **MLRO** *(most senior compliance officer role)* only; ordinary staff are refused, the merchant sees only a hold marker. Link **Open A09**.
10. **A10 Regulatory reporting & report engine** — the read-only **report engine SDK** *(safe builder for dynamic reports)*, a **report spec** *(JSON definition of a report)*, the regulator's report drafting pipeline and filing adapters. *Seen by:* report reviewers/compliance; merchants run only their own scoped reports; nobody files provisionally. Link **Open A10**.
11. **A11 Operators, cases & monitoring** — typed **operator cases** *(staff work tickets for operational problems)* with **SLA** *(agreed time to respond or finish)* deadlines, the **platform monitor**, and jobs/outbox dashboards. *Seen by:* gateway staff; AML-confidential cases stay hidden from operators. Link **Open A11**.
12. **A12 Fake Rails & Sandbox** — the 20 emulated provider families, 10 **failure modes** *(specific ways a bank call can fail)*, **chaos presets** *(named fault settings for one Fake Rails rail)*, and the **Sandbox plane** with its own database, links starting `sbx_`, and **Sandbox inspector** *(checkout-side helper for sandbox testing)*. *Seen by:* testers and sandbox staff; Live books stay separate. Link **Open A12**.
13. **A13 Object storage, backup & disaster recovery** — the encrypted **object storage (vault)** *(encrypted shared store for files and evidence)* with per-plane **KEK** *(encryption key that wraps file encryption keys)*, **legal holds** *(orders keeping an object from deletion)*, **backups** *(saved copies that can be restored)*, **WAL** *(write-ahead log of database changes)* streaming and **restore drills** *(practice restores proving a backup is usable)*. *Seen by:* staff storage/backup views; buyers and shops never. Link **Open A13**.
14. **A14 Evolution** — **Evolution (v2)** *(runtime controls for config, flags, workers, policies)*: **config definitions** *(schemas describing runtime keys)*, **feature flags** *(runtime switches with optional rules)*, **worker controls** *(runtime switches for a **background worker**, a loop that retries or finishes work outside requests)*, retry/SLA policies and live event replay. *Seen by:* gateway/security staff; users feel only the changed behaviour. Link **Open A14**.
15. **A15 Security, identity, access & sessions** — 7 staff roles (including `GATEWAY_ADMIN` *(manages gateways and settings)*, `SECURITY_ADMIN` *(users, roles, security)*, `FINANCE` *(money operations)*, `OPERATOR` *(routine payment operations)*, `SUPPORT` *(read-mostly)*; COMPLIANCE and MLRO were met at A09), 58 **authorities** *(named permissions)* plus custom roles, 3 merchant roles (`MERCHANT_ADMIN` *(shop owner administrator)*, `MERCHANT_STAFF`, `MERCHANT_CASHIER`), signed **sessions** *(proof a user is signed in)*, **MFA** *(extra sign-in code)*, **API tokens** *(password-like keys for server-to-server calls)*, internal **mTLS** *(two-way certificate proof between internal services)* and secrets sealing. *Seen by:* security/user admins; every seat is limited by its own authorities. Link **Open A15**.
16. **A16 Communication & external integrations** — email through the test **Maildev** *(local inbox that catches test emails)*, SMS policy (disabled locally), bilingual **templates** *(message text with placeholders)*, queued **notifications** *(messages queued to users or merchants)*, merchant outbound webhooks using **Standard Webhooks** *(signed webhook format for merchant callbacks)*, and Google sign-in (disabled locally). *Seen by:* shop owners (their inbox and webhooks); gateway staff see delivery status. Link **Open A16**.
17. **A17 Portals & shared UI** — the four web apps (Admin 119 routes, Merchant 58, Checkout 5, Fake Rails 18) built on one shared component system so each seat's desk looks and behaves consistently. *Seen by:* each seat only its own portal. Link **Open A17**.
18. **A18 Guide, Academy, Companion, UAT Studio & tools** — the in-app **Guide** *(searchable handbook inside the Admin portal)*, **Academy** *(employee learning with exams and certificates)*, the offline **Companion app** *(offline Android copy of Guide and Academy)*, this **UAT Studio** *(guided test walkthrough and preparation helper)*, Data Lab (the preparation helper described above), and deploy/benchmark tooling. *Seen by:* learners and engineers; it changes no money. Link **Open A18**.

---

## 5. Where to start on day one, and how to jump anywhere

**Day-one trail cards** (two large cards beside the tray):

- **Start Case A — The bank goes quiet** (`#case-a`). "You will sit as the shop, the buyer, the gateway operator, the bank and the finance desk. The bank stops answering mid-payment; you will see why nobody may call that failed or paid, how a real answer gets asked for, and why repeating the exact request cannot charge twice."
- **Start Case B — What the wall hides** (`#case-b`). "You will sit as a compliance reviewer, an ordinary operator and the merchant the case is about. One confidential AML record; three stencils; you will see the refusal on the wall rather than just a missing link — and why the person concerned must not be tipped off."

**Jump anywhere.** One search field labelled **Find a desk or area** with placeholder `Try "AML", "backup", "UNKNOWN", "refund"`. Results are the 18 area drawers, the two cases, and each case's steps. Below it, 20 one-line shortcut chips: **A01** … **A18**, **Case A**, **Case B**.

**Action H2 — Start Case A from the trail card.**
- **Where:** UAT Home, day-one trail card "Start Case A".
- **Do:** press **Start Case A**.
- **Enter:** nothing.
- **See:** Case A top: title **The bank goes quiet, then answers, then the request is repeated**, the promise line, the handover chain (Shop → Buyer → Gateway → Bank → Buyer → Finance), the **Before you start** preparation switch, and the step list with your position at step 0.
- **Meaning:** you enter the first trail with its first seat (Shop's preparation) shown.
- **If not:** open `#case-a` directly in the address bar; a direct link opens the same Case A top.

**Action H3 — Start Case B from the trail card.**
- **Where:** UAT Home, day-one trail card "Start Case B".
- **Do:** press **Start Case B**.
- **Enter:** nothing.
- **See:** Case B top: title **What the wall hides**, the promise line, the handover chain (Compliance → Ordinary staff → Merchant owner → Compliance), the **Before you start** switch, and the four steps.
- **Meaning:** you enter the second trail; nothing from Case A is required.
- **If not:** open `#case-b` directly; the page works the same when opened cold.

**Action H4 — Jump to an area drawer by search.**
- **Where:** UAT Home, **Find a desk or area**.
- **Do:** click the field, type a word (for example `AML` or `backup`), then click the matching result.
- **Enter:** for example `AML` — matches **A09 AML, compliance & confidentiality**; or `backup` — matches **A13**.
- **See:** the area drawer opens on its own page: one plain description, which desk can see it, its solid plate, a first action and the capabilities it teaches.
- **Meaning:** every area is reachable directly without reading the trail first.
- **If not:** no results means the word is not in the drawer text — clear the field and use the 20 shortcut chips under it, or open `#areas` and pick from the list.

**Action H5 — read a desk card's fold.**
- **Where:** any Seat Stencil, folds bar at the bottom of the card.
- **Do:** click **How it works** or **Proof** (keyboard: Enter).
- **Enter:** nothing.
- **See:** the fold opens under the card; closed again on second click. Nothing is marked done and no required step is inside.
- **Meaning:** the surface is enough to act; folds are there only if you want the mechanism or evidence.
- **If not:** nothing opens means the fold is unavailable on that card (only explanation cards carry folds); continue on the surface.

**Home's live server check.** A small read-only strip shows which of the four apps answered: Admin portal `:8080`, Merchant portal `:8082`/`:8085`, Checkout portal `:8083`/`:8086`, Fake Rails portal `:8447` (HTTPS, internal certificate). It never signs in. If a portal is marked red, the UAT says "This app did not answer; UAT steps in that seat will not pass until it does" — it never shows a fake pass.

---

# CASE A — The bank goes quiet, then answers, then the request is repeated

**What you will prove:** a payment whose confirm call times out becomes `UNKNOWN` *(we do not know if money moved yet)* — nobody pretends it failed or succeeded; the bank then approves the held transaction; a verified inquiry resolves the attempt to `SUCCEEDED`; and repeating the exact same confirm request does not charge twice.

**Where this sits in the system:** one Sandbox-plane payment moves through these seats: **Shop** makes and hands over the link → **Buyer** pays and gets silence → **Gateway operator** looks, but does not guess → **Bank (Fake Rails)** approves the held transaction → **Buyer** asks once for the answer → **Gateway finance** checks the books while **Buyer** repeats the same request.

**Before you start — two ways to get ready (one shown at a time; By hand opens first).**

You need: one **Sandbox plane** link for `125.0000 LYD`, the admin account `dev-admin@payment-gateway.local` *(the COMPLIANCE account, maker+checker)*, the merchant account `dev-merchant@payment-gateway.local` *(the shop-owner account, MERCHANT_ADMIN)*, and the Fake Rails portal account `tester_admin`. Passwords are handed over privately; never write them in a file, chat or screenshot.

### Way 1 — By hand (opens first)

**Action A-P1 — Seed the Sandbox demo workspace.**
- **Where:** **Admin portal** `http://127.0.0.1:8080/`, signed in by hand as `dev-admin@payment-gateway.local`; menu **Sandbox & Fake Rails → Sandbox Overview**; direct link `http://127.0.0.1:8080/sandbox/overview`.
- **Do:** press **Seed demo workspace**; complete any checklist if shown.
- **Enter:** nothing.
- **See:** snackbar `Sandbox demo workspace is ready`; counts show 1 wallet, 1 **application** *(the shop's named software integration)*, 3 payment links; a one-time toast `Test token (shown once)` appears (do not copy or store it). Links are `sbx_...` keys for 125.0000, 1500.0000 and 25000.0000 LYD.
- **Meaning:** creates a safe practice workspace (wallet, application, payable links) on the Sandbox plane without touching Live data.
- **If not:** the button is missing when your session lacks the `sandbox:write` authority or the Sandbox core is down — the read-only check `GET /api/v1/admin/sandbox/overview` must return 200 with `plane: SANDBOX`. Already seeded from an earlier run is fine to repeat; counts stay 1 wallet, 1 application, 3 links.

**Action A-P2 — Take the 125.0000 LYD link key.**
- **Where:** **Merchant portal** `http://127.0.0.1:8085/portal/sandbox/links`, signed in as `dev-merchant@payment-gateway.local`; or Admin portal → **Sandbox & Fake Rails → Sandbox Merchants → merchant → Links**.
- **Do:** find the link row whose title contains `125.000`; copy its link key (starts `sbx_`).
- **Enter:** nothing.
- **See:** a key beginning `sbx_`; checkout path `/pay/<key>`. Open it in this deployment at `http://127.0.0.1:8083/pay/<key>`. If you inspect the Sandbox overview, the links are for 125.0000, 1500.0000 and 25000.0000 LYD (in the reference walk the keys were `sbx_KG4YmKILT2qFVzCW` for 125.0000, `sbx_CFuka8UPQKuWJAiL` for 1500.0000 and `sbx_sQMff8QkScOPFhve` for 25000.0000; keys expire, so use the row you see now).
- **Meaning:** this is the public payment link the buyer will pay in step 1.
- **If not:** no Sandbox menu means `sandboxEnabled` is false in the page's runtime config or your session lacks `sandbox:read`; no links listed means repeat A-P1. Keys expire, so re-copy the row whose title shows `125.000` at the time you test. A link that is not PENDING *(waiting to be paid)* or has expired will refuse payment in step 1.

**Action A-P3 — Make the pretend bank go quiet for Edfali.**
- **Where:** **Fake Rails portal** `https://127.0.0.1:8447/` (accept the internal certificate warning), signed in as `tester_admin`; menu **Scenarios & chaos** (`/scenarios`).
- **Do:** select rail **Edfali**; under **Rail presets** press **Timeout on confirm**.
- **Enter:** nothing.
- **See:** toast `Preset applied: Timeout on confirm`; Edfali shows **Failure 100%**, latency 40–250 ms, submit failure weight 100 and **Timeout hang above step TTL** *(the step's time limit)* weight 100.
- **Meaning:** the pretend bank accepts the confirm call and never answers within the step timeout — a dead network, with no real money involved.
- **If not:** if sign-in fails, the address must be `https://` (not `http://`) and the certificate accepted. If the preset is absent from the Admin portal's **Fake Rails Accounts & Clearing → Chaos** page (that page only exposes Healthy/Flaky/Outage), use the Fake Rails portal above or the documented control call with your admin session: `POST /api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm`. Readiness note: test Fake Rails with `https://127.0.0.1:8447/health` (JSON), not `/ready` — the deployed web server returns the portal page for `/ready`.

### Way 2 — Data Lab (quick) — one click away; hidden while "By hand" is shown

**Action A-DL1 — Prepare timeout-on-confirm Sandbox payment.**
- **Where:** Case A **Before you start** → switch to **Data Lab (quick)** → action **Prepare timeout-on-confirm Sandbox payment**.
- **Do:** press **Run**.
- **Enter:** nothing (default amount `125.0000 LYD`).
- **See:** "Data Lab just did these for you:" (1) seeded/ensured the Sandbox merchant workspace and the 125.0000 LYD link; (2) applied `timeout_on_confirm` to `edfali` on the Sandbox plane; (3) returned the link key and rail.
- **Meaning:** same preparation as A-P1–A-P3, in one press; the behaviour under test is still triggered by you in step 1.
- **If not:** the card reads **Not working yet — built in Phase 4** (see Data Lab honesty above). Use **By hand** until then.

### Same "You are ready when" check (both ways)

The UAT shows two read-only checks; both must be green before step 1:
1. **Edfali's Sandbox preset is quiet:** `timeout_on_confirm` active, showing **Failure 100%** and **Timeout hang above step TTL**.
2. **The link is real and offers Edfali:** opening `GET /api/v1/pay/<key>` returns the merchant name, `125.0000 LYD`, a test-mode badge and **Edfali** as a visible rail.

Pass wording: **"You are ready: the bank will go quiet and the buyer has a 125.0000 LYD link."** Fail: the card names which half is missing and links back to A-P1, A-P2 or A-P3 (or the Data Lab action).

---

## Walked route — six handovers

The step bar always shows the desk you occupy and the position: `Case A · Step 0/6 · Before you start` → `Step 1 · Buyer` → `Step 2 · Buyer` → `Step 3 · Gateway operator & Bank` → `Step 4 · Bank` → `Step 5 · Buyer` → `Step 6 · Buyer & Finance`.

### Step 1 — Put the payment on the gateway (Desk: Buyer · after Shop handed over the link)

**Seat strip.** You are the **Buyer** in the **Checkout portal**, no sign-in, at `http://127.0.0.1:8083/pay/<your sbx_ key>`. Nothing from the shop's wallet or the bank is visible here.

**Action A1 — Start the payment at checkout.**
- **Where:** Checkout portal `http://127.0.0.1:8083/pay/<your sbx_ key>` (public, no sign-in; in the reference walk: `http://127.0.0.1:8083/pay/sbx_KG4YmKILT2qFVzCW`).
- **Do:** choose rail **Edfali**; type your mobile in the phone field; press **Pay Now**; wait for the code screen.
- **Enter:** mobile `0912345678` (any mobile matching `09XXXXXXXX` works).
- **See:** the screen changes to **Enter Verification Code** with **Verify & Pay**, a masked phone `******5678`, a 4-digit code length and an expiry timer (the page sent your mobile first, then asked for the code). Behind the scenes the server created one payment attempt and answered HTTP 201 with `clientAction.kind = SHOW_OTP_FORM`, `otp_length: 4`, `max_attempts: 3`, `resend_cooldown_seconds: 60`, `masked_phone: "******5678"` and `publicOutputs.actionType = SHOW_OTP_FORM`.
- **Meaning:** the safety checks passed, one payment attempt now exists, the pretend bank holds the buyer's phone and waits for the code; no money has moved.
- **If not:** `PAYMENT_LINK_NOT_AVAILABLE` means the link is not PENDING or has expired — copy another PENDING link in Sandbox. Edfali missing from the rail list means the route is unhealthy or not whitelisted — check Admin portal → Routes health. A blank page means wrong host or port — use `:8083`.

**Known contract wording issue (shown as a visible callout, not a hidden detail):** the initiate HTTP 201 body reports `status: "SUCCEEDED"` — that is the initiate step's own outcome, **not** the payment's status. The attempt in the database and in `GET /logs/<attemptId>` is `AWAITING_CUSTOMER` *(waiting for the buyer to enter the code)*. Trust the screen's code prompt and the attempt status, never the `status` field of the initiate response; Phase 4 work package tracks the wording fix.

**Server check (read-only):** reads the newest Sandbox attempt for this link. PASS when exactly one attempt exists with status `AWAITING_CUSTOMER` and `provider_reference` is empty. NOT YET when status is still `CREATED` seconds after **Pay Now** (refresh). FAIL when no attempt exists (repeat **Pay Now**) or the link is not PENDING.

**How it works fold.** Before a rail is shown or a payment starts, the **guard pipeline** *(ordered safety checks before a payment starts)* runs 22 checks in one database transaction: link state, application and wallet status, merchant posture, self-payment, watch list, screening, confirmed AML match, velocity, AML rules, link slot, attempt group, attempt creation. Only after they pass does the gateway ask the bank for a code. One worked number: a 125.0000 LYD link has a 1.5000 LYD fee, so the eventual balanced entry will be 126.5000 LYD.

**Proof fold.** `GET /api/v1/pay/sbx_<…>` (public summary) then `POST /api/v1/pay/<key>/initiate` with body `{"railCode":"edfali","formData":{"customer_mobile":"0912345678","otp":"1234"},"idempotencyKey":"uat-case-a-<unix>"}` → HTTP 201 `{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f","reference":"PA-MXZ4MKXE-6F84012524","status":"SUCCEEDED", "clientAction":{"kind":"SHOW_OTP_FORM","otp_length":4,"max_attempts":3,"resend_cooldown_seconds":60,"masked_phone":"******5678"},"publicOutputs":{"actionType":"SHOW_OTP_FORM"}}`. Rail `edfali` / gateway `edfali`, collection mode `OTP_PULL` *(one-time code entered on the checkout page)*, Sandbox emulated provider. Database: `payment_attempts.status = AWAITING_CUSTOMER`; `GET /api/v1/pay/<key>/logs/01a29f55-9389-745d-b27e-57de0b578f0f` returns `AWAITING_CUSTOMER`. Your own values will differ; the shapes are the same.

**Hatch slip.** From the buyer to the gateway: rail `edfali`, mobile `0912345678`. From the gateway to the bank: the code was sent to the phone. Solid plate: "You cannot see the shop's wallet, the gateway's checks or the bank's ledger. **Why:** the buyer only needs enough to pay safely; the gateway tells you one thing at a time."

---

### Step 2 — Verify the code and let the bank go quiet (Desk: Buyer · the money step is crossing to the Bank)

**Seat strip.** Same Checkout portal page, now on **Enter Verification Code** for the same attempt. Reference shown after this action: `PA-MXZ4MKXE-6F84012524`.

**Action A2 — Enter the code and press Verify & Pay.**
- **Where:** Checkout **Enter Verification Code** screen (same tab) / `POST /api/v1/pay/<key>/logs/<attemptId>/confirm`.
- **Do:** type the 4-digit code; press **Verify & Pay**; wait. Do not refresh while the button shows **Confirming your payment**.
- **Enter:** code `1234` (the case's default test code; with the timeout preset the bank hangs before checking the code. The bank transaction row may show its own expected code, `1808` in the reference walk; if you ever see `WRONG_OTP` instead of a timeout, read the code on the Fake Rails transaction row and use that).
- **See:** the button shows **Confirming your payment**; after about **20 seconds** the page shows the attempt status as **UNKNOWN** (not **Payment Complete**, not failed). The HTTP 200 response reads `{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f","reference":"PA-MXZ4MKXE-6F84012524","status":"UNKNOWN","canonicalError":"MISSING_REQUIRED_OUTPUT: status, provider_reference","clientAction":null}`. Keep this tab open; a copyable summary card shows the attempt reference *(human-readable name of one payment try, for example `PA-MXZ4MKXE-6F84012524`)* and the confirm idempotency key the page used.
- **Meaning:** the call that moves money timed out. The gateway says `UNKNOWN` because the bank may have taken the money; it must never declare failure or success without an answer.
- **If not:** if the status is **FAILED** *(provider refused or payment could not complete)*, the bank returned a definite decline — check its transaction row (Fake Rails portal → **Transactions**). If `WRONG_OTP` appears, use the code shown on the Fake Rails transaction/account. If the page hangs past a minute, open the status URL in step 5 or reload once; the database status is authoritative. If it never leaves **Confirming your payment**, the preset may not be active on Edfali — recheck the ready check.

**Server check (read-only):** PASS when the Sandbox attempt is `UNKNOWN` and `canonical_error` starts with `MISSING_REQUIRED_OUTPUT: status, provider_reference`. NOT YET while still `AWAITING_CUSTOMER`/`VERIFYING` (wait a few seconds, then press **Check again**). FAIL if `SUCCEEDED` (the timeout preset was not active) or `FAILED` (definite decline or wrong code); the card names the cause.

**Solid plate.** "You cannot see whether the bank actually took the money, and you cannot see the gateway's wire log. **Why:** the buyer's page must not guess an outcome it cannot know; that is exactly why the status says UNKNOWN instead of paid or failed."

**How it works fold.** A money step is never retried automatically. When the confirm step times out, returns a 5xx, or misses a required output, the flow engine sets the attempt to `UNKNOWN` and keeps the bank's pending transaction alive (`pg-flow-engine/src/step.rs:9-12`). Why not retry: a second confirm could charge twice. One worked number: `125.0000 LYD` sits held at the bank while `0` journal entries exist for this attempt.

**Proof fold.** `attempt_step_logs`: `SUBMIT | UNKNOWN | 504 | {"error":"gateway_timeout","message":"Upstream switch did not respond"}` at `20:01:28.166+02`. `gateway_wire_logs`: `POST https://127.0.0.1:8447/providers/edfali/v1/confirm -> 504`. Fake Rails transaction `01a29f55-9429-775c-ac25-eceabd9060d6` moved to `AWAITING_ACTION` *(held and waiting for the bank's own decision)* with held amount `125.0000 LYD` (expected code `1808` for that transaction), provider reference `FK-EDFALI-1797969515561-72c58666`. Database: `payment_attempts.status = UNKNOWN`, `canonical_error = MISSING_REQUIRED_OUTPUT: status, provider_reference`. Confirm body: `{"otp":"1234","idempotencyKey":"confirm-case-a-<n>"}`.

**Hatch slip.** From the buyer to the gateway: the verified code. From the gateway to the bank: the confirm call. The bank holds the request and does not answer. Next desk: **Gateway operator & Bank**.

**Action A-change-1 — Change desk: Buyer → Gateway operator & Bank.**
- **Where:** UAT Case A step bar, button **Change desk: Gateway operator**.
- **Do:** press it.
- **Enter:** nothing.
- **See:** the stencil swaps to the operator/bank card; your place is kept at Step 2→3; you stay signed in only where you already signed in.
- **Meaning:** you now see the attempt and the bank's transaction, not the buyer's page.
- **If not:** pressing again does nothing (already changed); use the direct step URL `#case-a/step-3` to open it cold.

---

### Step 3 — Prove nobody has been charged yet (Desk: Gateway operator looking at the Bank's transaction)

**Seat strip.** You are **Gateway operator** (`dev-admin@payment-gateway.local`) holding the **Admin portal**, plus looking at the **Fake Rails portal** as tester. You can see the attempt and the bank's transaction; you cannot see the buyer's code prompt or make the bank answer.

**Action A3a — Read the attempt in the Sandbox mirror.**
- **Where:** Admin portal → **Sandbox Live Mirror → Sandbox Transactions** (`http://127.0.0.1:8080/sandbox/mirror/transactions`), signed in as `dev-admin@payment-gateway.local`. (Admin portal → **Transactions** (`/transactions?open=<attemptId>`) is the Live seat; it does not show Sandbox attempts.)
- **Do:** find the attempt for reference `PA-MXZ4MKXE-6F84012524`; open its detail.
- **Enter:** reference `PA-MXZ4MKXE-6F84012524` (or attempt id `01a29f55-9389-745d-b27e-57de0b578f0f`).
- **See:** status **UNKNOWN**; reference `PA-MXZ4MKXE-6F84012524`; gateway `edfali`; amount `125.0000 LYD`; canonical error `MISSING_REQUIRED_OUTPUT: status, provider_reference`. If you try the Live `/transactions` page instead, the Sandbox attempt is absent — correct.
- **Meaning:** the gateway recorded uncertainty, not an outcome; the Sandbox books are separate from Live.
- **If not:** not visible on the Sandbox mirror means wrong page or wrong reference — recheck the reference on the buyer's card. The admin attempt inquiry route (`POST /api/v1/admin/attempts/:id/inquire`) answers 404 for Sandbox attempts (Live-only); do not use it for this case.

**Action A3b — Read the bank's held transaction.**
- **Where:** Fake Rails portal → **Transactions** (`https://127.0.0.1:8447/transactions`), signed in as `tester_admin`.
- **Do:** find the transaction with reference `PA-MXZ4MKXE-6F84012524` (bank id `01a29f55-9429-775c-ac25-eceabd9060d6`) and open its row.
- **Enter:** reference `PA-MXZ4MKXE-6F84012524`.
- **See:** transaction state `AWAITING_ACTION` / pending; held amount `125.0000 LYD`; no settlement yet.
- **Meaning:** the bank is holding the money request pending its own approval; that is why nobody is charged and why repeating a confirm blindly would be dangerous.
- **If not:** row missing → wrong reference or wrong plane; the Sandbox transaction reference is `FK-EDFALI-1797969515561-72c58666`. Already `PAID` *(the bank settled it)* or `SUCCEEDED` on the attempt means the timeout preset was not active — reset Edfali to timeout-on-confirm and start a fresh attempt.

**Server check (read-only):** PASS when the attempt is `UNKNOWN`, `0` journal entries exist for the attempt, and the Fake Rails transaction is `AWAITING_ACTION` with held `125.0000 LYD`. FAIL if any journal entry exists (stop — that would mean money moved while the attempt is unknown) or the bank row is already `PAID` (proceed to step 4 only after confirming this is the same attempt).

**Solid plate.** "You cannot see why the bank is quiet, and you cannot press a button to force a payment through. **Why:** the operator may look and later ask the bank for the truth, but cannot invent an outcome; the bank's silence is its own condition."

**How it works fold.** While an attempt is `UNKNOWN`, a background poll worker keeps asking the gateway only through supported status inquiries. If it stays unknown past the polling window, the poll worker opens a P1 operator case instead of auto-failing the attempt (`pg-workers/src/poll.rs:8-10,46-47,667`). One worked number: the slot on the link stays reserved, so a second buyer cannot pay the same link while this one is unknown.

**Proof fold.** Sandbox attempt row: `status = UNKNOWN`, `canonical_error = MISSING_REQUIRED_OUTPUT: status, provider_reference`, `provider_reference = FK-EDFALI-1797969515561-72c58666`. Fake Rails table `fake_transactions`: status `AWAITING_ACTION`, held `125.0000`. Journal query: `SELECT count(*) FROM journal_entries WHERE ref_id = '<attemptId>'` → `0`. Admin `POST /internal/admin/attempts/:id/inquire` → 404 `PAYMENT_ATTEMPT_NOT_FOUND` for Sandbox (Live pool only).

**Hatch slip.** From the operator: nothing yet — the tray waits. Next desk: **Bank**, to finish its own answer.

---

### Step 4 — Make the bank answer (Desk: Bank · Fake Rails tester)

**Seat strip.** You are the **Bank** in the **Fake Rails portal** as `tester_admin`. You see only the bank's transaction and scenarios; you cannot see the gateway's attempt status or books.

**Action A4a — Restore Edfali to a healthy preset.**
- **Where:** Fake Rails portal → **Scenarios & chaos** (`/scenarios`) → rail **Edfali** → under **Rail presets** choose the healthy preset (`healthy`; shown next to **Timeout on confirm**). Same control call if needed: `POST /api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy` with your admin session.
- **Do:** press the healthy preset.
- **Enter:** nothing.
- **See:** a toast confirms the preset was applied; Edfali no longer shows **Failure 100%** / **Timeout hang above step TTL**.
- **Meaning:** the bank will answer inquiries again; this does not approve anything by itself.
- **If not:** toast absent → wrong rail or you are in the Admin Chaos page (which only has Healthy/Flaky/Outage); use the Fake Rails portal path above.

**Action A4b — Approve the held transaction.**
- **Where:** Fake Rails portal → **Transactions** (`/transactions`); or Admin portal → **Fake Rails Accounts & Clearing** → **Transactions** tab (`/sandbox/fake-rails`). Signed in as `tester_admin` on Fake Rails (or `dev-admin`).
- **Do:** find the transaction for `PA-MXZ4MKXE-6F84012524` (`FK-EDFALI-…c58666`); open its row actions; choose **Approve**; complete the confirmation/checklist and press **Run action**. Same action over the API: `POST /api/v1/admin/sandbox/fake-rails/transactions/01a29f55-9429-775c-ac25-eceabd9060d6/action` body `{"action":"APPROVE"}`.
- **Enter:** confirm action `APPROVE`.
- **See:** the transaction becomes **PAID** with settled amount `125.0000` and the held check captured; the response is HTTP 200 `{"ok":true,"transaction":{"status":"PAID","settled_amount_lyd":"125.0000",…}}`.
- **Meaning:** the bank's approval now exists; the gateway still has not asked for it.
- **If not:** if the row is not `AWAITING_ACTION`, check the plane/status/reference. If **Run action** fails, the transaction may already be closed — reload the row. If the Admin page is missing the preset or you see a 401, you are on the wrong host/account (Fake Rails portal is `https://127.0.0.1:8447` with `tester_admin`).

**Server check (read-only):** PASS when the Fake Rails transaction is `PAID` with `settled_amount_lyd = 125.0000` and Edfali's preset is healthy. FAIL if still `AWAITING_ACTION` (repeat A4b) or preset still quiet (repeat A4a).

**Solid plate.** "You cannot see the gateway's attempt or its ledger. **Why:** a bank only knows its own transaction; whether the gateway has noticed this approval is not the bank's business."

**How it works fold.** `APPROVE` on a held transaction is the bank's own decision: it moves the hold to settled and marks the transaction `PAID`. The gateway's attempt is still `UNKNOWN` — nothing propagates until the gateway asks. One worked number: the bank now holds `0` for this payment and has settled `125.0000 LYD`.

**Proof fold.** Fake Rails `fake_transactions` row: `status = PAID`, `settled_amount_lyd = 125.0000`, `hold_status = captured`. HTTP 200 body from the action above. Note: no call was made to the gateway from Fake Rails.

**Hatch slip.** From the bank to the tray: the approval now exists, waiting to be asked for. Next desk: **Buyer**, who will trigger the inquiry.

**Action A-change-2 — Change desk: Bank → Buyer.**
- **Where:** UAT Case A step bar, **Change desk: Buyer**.
- **Do:** press it. **Enter:** nothing. **See:** buyer stencil; position Step 4→5. **Meaning:** you return to the payer's view, which only knows what the gateway tells it. **If not:** open `#case-a/step-5` directly.

---

### Step 5 — Ask the bank for the real answer (Desk: Buyer · after the Bank answered privately)

**Seat strip.** You are the **Buyer** again, at the status page or the original checkout tab. You can trigger one status check; you cannot see the bank's transaction or the gateway's ledger from here.

**Action A5 — Check the status once.**
- **Where:** as the **Buyer** (public, no sign-in) on the payer status page `http://127.0.0.1:8083/pay/status?attempt_token=PA-MXZ4MKXE-6F84012524&reference=PA-MXZ4MKXE-6F84012524` (the `attempt_token` in the address is the attempt's **attempt token** *(capability value naming the attempt on return)*; here it is the attempt reference), or press **Check status now** on the checkout page.
- **Do:** trigger the status check once, then wait for the inquiry (a ~10-second cooldown applies between checks).
- **Enter:** nothing.
- **See:** the inquiry moves the attempt `UNKNOWN → VERIFYING` *(asking the bank whether the payment settled)* `→ SUCCEEDED`; the page shows **Payment Complete** with a receipt. The database confirms `SUCCEEDED`, the verify step logged `VERIFY/SUCCEEDED`, and the ledger now has **1 journal entry, 5 journal lines, debits = credits = 126.5000** (125.0000 payment + 1.5000 fee).
- **Meaning:** the gateway trusts only a verified bank response discovered after the bank really has a result; it never guesses from the earlier silence.
- **If not:** still `VERIFYING`/`UNKNOWN` means the bank still says pending — confirm the Fake Rails transaction is `PAID` and Edfali is healthy, wait out the cooldown, press **Check status now** again. If a link sends you to `http://localhost:5103/...`, that host has no listener (the checkout edge's public front URL was not configured, so it used its built-in default): replace the address with `http://127.0.0.1:8083/pay/status?...` — known deploy defect, Phase 4 fix renders `CHECKOUT_FRONT_BASE_URL`. Do not use the admin attempt inquiry for Sandbox (404).

**Server check (read-only):** PASS when the attempt is `SUCCEEDED`, `1` journal entry with `5` lines and balanced total `126.5000 LYD`. NOT YET while `VERIFYING` (wait and re-check). FAIL with cause when still `UNKNOWN` (bank not `PAID` or preset not healthy) or `FAILED`.

**Solid plate.** "You cannot see the bank's transaction or the five journal lines from this page. **Why:** you need proof you paid, not the gateway's books or the bank's internal record; the receipt is the one answer meant for you."

**How it works fold.** The status inquiry asks the provider for the **canonical status** *(the gateway's single normalized provider answer)* of the same attempt and re-checks it against the bank's answer. `VERIFYING` is a transient state; a definitive `SUCCEEDED` finalizes once inside one transaction: claim `FINALIZING`, mark the attempt `SUCCEEDED`, post one balanced journal entry, mark the link slot used (`pg-flow-engine/src/finalize.rs:1-25`). One worked number: 1.5000 fee out of 125.0000 gives 126.5000 total debits and 126.5000 total credits.

**Proof fold.** Direct API: `GET http://127.0.0.1:8083/api/v1/return/PA-MXZ4MKXE-6F84012524` answers HTTP 302 to `/pay/status?...` (the right path, with the wrong host `localhost:5103` in this deployment). Database: attempt `SUCCEEDED`; `attempt_step_logs` shows `VERIFY/SUCCEEDED` at `20:02:27.786Z`; ledger: 1 entry, 5 lines, debit = credit = `126.5000 LYD`.

**Hatch slip.** From the buyer: one status check. From the gateway to the bank: one inquiry. Back: the verified answer. Next desk: **Buyer repeats the request**, then **Finance checks the books**.

---

### Step 6 — Repeat the exact same request and count the books (Desk: Buyer, then Gateway finance)

**Seat strip.** You are the **Buyer** replaying the same confirm request, then looking through the **Gateway finance** window (`/sandbox/mirror/finance/journal-entries`) at the books. Finance can see entries; the buyer cannot change them.

**Action A6a — Replay the exact same confirm request.**
- **Where:** as the **Buyer** (public, no sign-in) on the Checkout confirm endpoint `POST http://127.0.0.1:8083/api/v1/pay/<key>/logs/<attemptId>/confirm`, or the payer confirm action again. Read the exact body you sent from the UAT read-only **"What I sent"** card (copy only) or use the body below with the same key you used before.
- **Do:** send the identical confirm request again — same code, same idempotency key.
- **Enter:** body `{"otp":"1234","idempotencyKey":"<the exact key you used in step 2>"}` (in the reference walk: `{"otp":"1234","idempotencyKey":"confirm-case-a-1797969668"}`; your own key is the one the page generated and stored on the attempt).
- **See:** HTTP 200 `{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f","status":"SUCCEEDED"}` (the same attempt) — no new attempt.
- **Meaning:** idempotency and single-winner rules: repeating the same request returns the original result and cannot move money twice.
- **If not:** if the response is a refusal with a **new** idempotency key, that is correct terminal-state protection (a succeeded attempt does not move again), not a second charge. If you cannot get the same key from the card, use the API with a fixed key from step 2 exactly; if you used only the page, the card holds what the page sent. A second attempt or second journal entry is a P0 money bug — log attempt id and link key and stop.

**Action A6b — Count the attempts and the books.**
- **Where:** Admin portal → **Sandbox Journal Entries** (`http://127.0.0.1:8080/sandbox/mirror/finance/journal-entries`) signed in as `dev-admin@payment-gateway.local`; and the attempt detail on the Sandbox mirror.
- **Do:** filter/locate the entry for the attempt/reference and read its lines; count attempts on the link.
- **Enter:** reference `PA-MXZ4MKXE-6F84012524` (or attempt id).
- **See:** still **1** attempt on the link, **1** journal entry, **5** journal lines, debits = credits = **126.5000 LYD**. No second entry, no second attempt.
- **Meaning:** the books prove the replay did not create or move money; double-entry shows where every part of 126.5000 went.
- **If not:** a second journal entry or attempt is a P0 money bug — record ids and stop. If the entry is absent while the attempt is `SUCCEEDED`, that is a P1 books bug — record and stop. If the page looks empty, check you are on the Sandbox mirror, not the Live finance page (Live has other merchants' books).

**Server check (read-only):** PASS when attempts on the link = `1`, journal entries for the reference = `1`, lines = `5`, debit total = credit total = `126.5000 LYD` after the replay. FAIL lists the unexpected counts.

**Solid plate.** "From the finance window you cannot rewrite an entry, and from the buyer's seat you cannot see these lines at all. **Why:** the journal is append-only and each seat gets only its slice — the buyer gets a receipt, the shop gets its wallet line, the finance desk sees the balanced whole."

**How it works fold.** Two different protections meet. The confirm's idempotency record returns the first response for the same key (`idempotency_records`). Independent of keys, finalization is single-writer: the attempt is claimed under a `FINALIZING` marker in one transaction so two simultaneous confirmations cannot both post. The unique `attempt_groups_single_success` constraint allows at most one successful attempt per group. One worked number: the 126.5000 total is split as merchant net + 1.5000 platform fee across the 5 lines, and every line has an equal opposite.

**Proof fold.** `journal_entries` count for this reference = `1`; `journal_lines` = `5`; sum(debit) = sum(credit) = `126.5000`. Idempotent replay returns the stored response `{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f","status":"SUCCEEDED"}`. Guard/finalize references: `pg-flow-engine/src/finalize.rs:1-25`; `attempt_groups_single_success` CHECK in `backend-rs/db/schema-snapshot.sql`; idempotency handling in `core-rs/src/routes/checkout/initiate_writes.rs` and `confirm_writes.rs`.

**Hatch slip.** Nothing new crosses; the tray returns to the rack with the receipt (buyer) and the balanced entry (finance). Solid plate reminder: the buyer never sees the entry; the finance desk never sees the buyer's code.

---

### Case A — known blockages and rough edges (reachable at the top of Case A as "Rough edges on this server")

- **Blocked items none in the happy route once the fixed work packages ship.** The following are known today and shown as visible callouts where they occur, never as fake passes:
  1. **Initiate response says `status: "SUCCEEDED"`** while the attempt is `AWAITING_CUSTOMER` — wording/contract bug; trust the page prompt/attempt status; Phase 4 fix (step 1 callout).
  2. **Return redirect points at `http://localhost:5103`** (no listener) — use `http://127.0.0.1:8083/pay/status?...`; root cause: `CHECKOUT_FRONT_BASE_URL` is not rendered, so `checkout-edge` uses `DEFAULT_CHECKOUT_FRONT_BASE_URL`; Phase 4 fix (step 5 callout).
  3. **Admin attempt inquiry returns 404 for Sandbox attempts** — `POST /api/v1/admin/attempts/:id/inquire` is Live-only; use the payer status page for Sandbox; Phase 4 optional Sandbox adapter (steps 3 and 5 callouts).
  4. **Fake Rails `/ready` returns the portal page, not JSON** through the web server (only `/health` is proxied) — use `https://127.0.0.1:8447/health`; Phase 4 fix proxies `/ready` (prep note).
  5. **Admin Chaos page exposes only Healthy/Flaky/Outage**; the Fake Rails portal/API has all five presets — use the Fake Rails portal or the control API (A-P3 callout).
  6. **Data Lab quick action "Prepare timeout-on-confirm Sandbox payment" is not built yet** — Phase 4; use By hand (A-DL1).
  7. **Scheduled delta backups fail while PostgreSQL `summarize_wal` is off** (`delta backup needs summarize_wal = on`); this affects A13/backup steps, not Case A; the UAT teaches it at area A13 and never hides it.

---

# CASE B — What the wall hides

**What you will prove:** a confidential AML case exists and is visible to an authorised compliance/MLRO reviewer; an ordinary staff member without AML confidential authority cannot see the AML menu, is bounced from the AML address, and is refused by the server; the merchant that owns the held payment sees only its ordinary payment status with substatus `AML_HOLD` *(compliance has paused this payment for review)* and cannot read the confidential case, rule trigger, reviewer notes or admin AML API.

**Where this sits in the system:** knowledge — not money — is handed over (and refused) between seats: **Compliance reviewer** sees the confidential case → **Ordinary staff** is stopped by the wall → **Merchant owner (the person the case concerns)** sees only "on hold" → **Compliance & wall check** confirm the same record looks different through each stencil.

**Before you start — two ways to get ready (one shown at a time; By hand opens first).**

You need: one confidential AML case; the authorised reviewer account `dev-admin@payment-gateway.local` *(COMPLIANCE, maker+checker, carries `aml.read_confidential`)*; the unauthorised staff account `uat.operator@pg.dev` *(OPERATOR; MFA off; 8 non-confidential authorities: `attempt:inquire, attempt:read, case:read, case:write, kyb:read, kyb:write, merchant:read, report_engine:run`; no `aml:read`, `aml:write` or `aml.read_confidential`)*; and the merchant owner account of the case's subject merchant — active `MERCHANT_ADMIN` user `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly` for the reference merchant `زينب الغرياني للمواد الغذائية - مصراتة` (`10be6c18-d37b-747e-8889-0000000000e2`) — whose password is **not** in the regular handover set and is obtained through the real **Forgot password** flow below.

### Way 1 — By hand (opens first)

**Action B-P1 — Confirm the authorised reviewer can open AML Cases.**
- **Where:** **Admin portal** `http://127.0.0.1:8080/`, signed in by hand as `dev-admin@payment-gateway.local`; menu **AML & Compliance → AML Cases**; direct link `http://127.0.0.1:8080/aml/cases`.
- **Do:** sign in; open **AML Cases**; look at the page header, the warning banner and the queue.
- **Enter:** nothing.
- **See:** page header **AML Cases** with badge **AML-CONFIDENTIAL**; warning **AML-CONFIDENTIAL · This queue is restricted to Compliance, MLRO and authorised AML reviewers. Never disclose case details to the merchant or payer.**; queue **AML case queue** with columns **Case, Subject, Severity, Status, Rule, Amount, SLA due, Reviewer, Review**. In the reference walk the row was **AML-00021565**, subject `زينب الغرياني للمواد الغذائية - مصراتة`, `HIGH` *(high severity)*, `IN_REVIEW` *(AML case under review)*, rule `AML-SINGLE-LARGE-SYNTHV1`, `19,530.00 LYD`, **AML-CONFIDENTIAL**.
- **Meaning:** this account sits at the seat that is allowed to see confidential AML data; it is the control for the refusals in the next two actions.
- **If not:** no **AML & Compliance** menu or you land on **Dashboard** means you are signed in as the wrong account or your role lacks confidential AML authority — sign out and use `dev-admin@payment-gateway.local`. Empty queue means filters are set — clear them. Do **not** type `AML-00021565` in the search box: the current server search by case reference returns 0 rows even though the unfiltered list shows the row (known defect; the Phase 4 fix adds the case reference to search).

**Action B-P2 — Confirm the ordinary staff seat exists and is refused.**
- **Where:** a second, separate browser profile at **Admin portal** `http://127.0.0.1:8080/`, signed in as `uat.operator@pg.dev` (OPERATOR).
- **Do:** sign in; look at the left navigation; then open `http://127.0.0.1:8080/aml/cases` directly.
- **Enter:** the address directly (no link exists to click).
- **See:** the navigation has **no AML & Compliance section** (no AML Cases/Screenings/Rules/Reports links) because the session lacks confidential AML authority; the direct address lands on **Dashboard** (`/dashboard`) with 0 page errors. Read-only server check: `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` returns HTTP **403** `{"code":"EDGE_AUTHORITY_DENIED","message":"The supplied administrative session does not carry the required authority","details":{"required":["COMPLIANCE","MLRO","aml:read","aml:write"]}}`; the same 403 applies to `/api/v1/admin/aml/cases` and `/api/v1/admin/aml/rules`; `GET /api/v1/admin/operator-cases/10be6c18-d37b-747e-8889-000000021565` returns 404 `OPERATOR_CASE_NOT_FOUND`.
- **Meaning:** the wall is enforced at the edge and in the server policy, not by hiding a menu link; wrong-role staff cannot read confidential AML data through UI, URL or API.
- **If not:** if the account does not exist, it is not created by a normal database reset (it was created during the reference setup through the real admin invitation and activation flow: an authorised admin invites `uat.operator@pg.dev` with role OPERATOR, or an operator creates it with the server's admin CLI using `ADMIN_EMAIL`, `ADMIN_ROLE=OPERATOR`, `ADMIN_PASSWORD` and `--no-mfa`). If the OPERATOR account sees AML pages or gets a 200, that is a P1 confidentiality bug — record its role/authorities and stop.

**Action B-P3 — Unlock the merchant owner's seat (the person the case is about).**
- **Where:** **Merchant portal** `http://127.0.0.1:8085/` (or `http://127.0.0.1:8082/`), public sign-in page; **Maildev** inbox `http://127.0.0.1:1080/`.
- **Do:** because the synthetic merchant owner account (`zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`) is not in the handover set, use the portal's **Forgot password** link: enter that email, then open Maildev and read the newest code email, enter the code and set a new password you remember. Then sign in with email + password; when the portal asks for **Verification code**, open Maildev, read the latest **Your sign-in code** email and type the 6-digit code.
- **Enter:** merchant email `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`; codes read from Maildev (never written down here); a password you choose.
- **See:** signed in to the Merchant portal; **Payments** (`/portal/payments`) lists reference `PA-MXVMDH1X-9D1A69552A` with status **CREATED** *(attempt exists; nothing sent yet)* and substatus **AML_HOLD**.
- **Meaning:** you now hold the seat of the person the confidential case is about; the handover will show how little crosses to them.
- **If not:** sign-in code missing → refresh Maildev and check the newest mail; `MFA rate-limited` → wait out the cooldown or reuse the already-issued code inside its 5-minute window. If the database was reset and another confidential case exists instead, take the owning merchant email from the Data Lab/read-only card and repeat this action for that account.

### Way 2 — Data Lab (quick) — one click away; hidden while "By hand" is shown

**Action B-DL1 — Find one confidential AML case and record who must not see it (read-only).**
- **Where:** Case B **Before you start** → switch to **Data Lab (quick)** → action **Find one confidential AML case and record who must not see it**.
- **Do:** press **Run**.
- **Enter:** nothing.
- **See:** "Data Lab just did these for you:" queried the test server's real `aml_cases` and owning merchant (no mutation) and returned `{caseId, caseRef, subjectReference, merchantEmail, confidential:true, allowedRole, deniedRole}`; it confirmed the non-confidential OPERATOR account exists (or creates it through the documented admin flow if missing); it found the seeded confidential case (`10be6c18-d37b-747e-8889-000000021565` / `AML-00021565`), identified the owning merchant account and the non-AML OPERATOR account, and pre-filled the three comparisons below.
- **Meaning:** removes the lookup work only. The tester still signs in by hand at each seat; UAT service sessions are used only for read-only checks and never sign the tester in.
- **If not:** the card reads **Not working yet — built in Phase 4** (see Data Lab honesty above). Use **By hand** until then.

### Same "You are ready when" check (both ways)

Three read-only server checks; all must be green:
1. **Reviewer sees the confidential row:** `GET /api/v1/admin/aml/cases?page=1&pageSize=50` as the MLRO/COMPLIANCE service session returns at least one row with `confidential: true` (the reference case: `10be6c18-d37b-747e-8889-000000021565`, `AML-00021565`).
2. **Operator is refused:** the same request as the `uat.operator@pg.dev` session returns HTTP 403 `EDGE_AUTHORITY_DENIED` with `required: ["COMPLIANCE","MLRO","aml:read","aml:write"]`.
3. **Merchant holds only the marker:** the owning merchant session's payment row for `PA-MXVMDH1X-9D1A69552A` has `status: "CREATED"`, `substatus: "AML_HOLD"`, and no confidential keys (`reviewerNotes`, `triggerReason`, `confidential`).

Pass wording: **"You are ready: one confidential case, one reviewer who sees it, one operator refused 403, one merchant who sees only AML_HOLD."** Fail cards link to the missing account step and name the fix. Running either way a second time: by hand, reuse the same accounts and any confidential row; the read-only checks repeat cleanly; after a database reset, redo the missing account steps and pick the new confidential row.

---

## Walked route — four handovers of knowledge

### Step 1 — The compliance reviewer sees the confidential case (Desk: Compliance reviewer)

**Seat strip.** You are **Compliance reviewer** (`dev-admin@payment-gateway.local`, COMPLIANCE, maker+checker, `aml.read_confidential`) in the **Admin portal**, at **AML & Compliance → AML Cases** (`http://127.0.0.1:8080/aml/cases`). You see the confidential queue; you cannot see the buyer's code or the shop's wallet.

**Action B1 — Open the confidential case queue and inspect its row.**
- **Where:** Admin portal → **AML & Compliance → AML Cases** (`http://127.0.0.1:8080/aml/cases`), signed in as `dev-admin@payment-gateway.local`.
- **Do:** scan the **AML case queue** for the row **AML-00021565** (or any row with the **AML-CONFIDENTIAL** badge and a **Review** action); read the row; then press **Review** to attempt the detail drawer. Do not use the search box (see If not).
- **Enter:** nothing in search; optionally type `AML-00021565` in the browser find-in-page (Ctrl/Cmd+F), not the app search.
- **See:** header **AML Cases** with badge **AML-CONFIDENTIAL**; the restricted warning; columns **Case, Subject, Severity, Status, Rule, Amount, SLA due, Reviewer, Review**; row **AML-00021565**, subject `زينب الغرياني للمواد الغذائية - مصراتة` (subject `PAYMENT_ATTEMPT` `10be6c18-d37b-747e-8889-0000000137a4`, payment reference `PA-MXVMDH1X-9D1A69552A`), `HIGH`, `IN_REVIEW`, rule `AML-SINGLE-LARGE-SYNTHV1`, `19,530.00 LYD`, **AML-CONFIDENTIAL**. The detail drawer is expected to show **Case context**, **Investigation context**, **Confidential evidence** and **Propose resolution** — **blocked today**: `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` returns HTTP **500** because the hold journal entry's `ref_type` is decoded as text without a text cast (`core-rs/src/routes/admin_aml.rs:1204,1214`). The Phase 4 work package changes it to `ref_type::text AS ref_type` and adds a Rust test; until then the list row and banner prove the reviewer sees the confidential case, and the drawer is shown as **BLOCKED — known server defect**, never as passed.
- **Meaning:** the authorised reviewer can see confidential AML data; this is the control for the two refusals below.
- **If not:** no rows → clear filters or choose another **AML-CONFIDENTIAL** row. Redirected to Dashboard → you are signed in with a non-AML account; use `dev-admin`. App search returns 0 for `AML-00021565` → known search-mapping defect; scan the list instead.

**Server check (read-only):** PASS when the unfiltered list contains the confidential row (`AML-00021565`, `confidential: true`). The detail check is shown separately as **BLOCKED — known server defect** with the cause and the Phase 4 fix; it does not block the list proof.

**Solid plate.** "You can see the confidential case, but you cannot release or void the held payment by yourself, and you cannot see the buyer's one-time code or the shop's wallet from here. **Why:** confidential AML data is need-to-know for compliance roles, and money decisions still need a second authorised person."

**How it works fold.** Confidential AML data is gated twice: the admin edge requires one of `COMPLIANCE`, `MLRO`, `aml:read`, `aml:write` (`admin-edge/src/routes.rs:933-943`), and the core repeats the check on the row (`admin_aml.rs:334-363`, `has_confidential_aml_access`). One worked number: the held payment is `19,530.0000 LYD` against rule `AML-SINGLE-LARGE-SYNTHV1`; the queue shows it as `19,530.00 LYD` and `AML-00021565`.

**Proof fold.** `GET /api/v1/admin/aml/cases?page=1&pageSize=50` includes `{"id":"10be6c18-d37b-747e-8889-000000021565","caseRef":"AML-00021565","confidential":true,...}`. `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` → HTTP 500 with core log `AML row could not be decoded column="ref_type" ... Rust type String ... SQL type "JournalRefType"`. `GET /api/v1/admin/aml/cases?search=AML-00021565&page=1&pageSize=1` → `cases: [], total: 0` (known defect).

**Hatch slip.** From the compliance desk: nothing crosses to the merchant or customer — by design. Next desk: **Ordinary staff**, to see the refusal.

**Action B-change-1 — Change desk: Compliance reviewer → Ordinary staff.**
- **Where:** UAT Case B step bar, **Change desk: Ordinary staff**. **Do:** press it. **Enter:** nothing. **See:** the ordinary-staff stencil with the account `uat.operator@pg.dev`. **Meaning:** you leave the authorised seat for the unauthorised one. **If not:** open `#case-b/step-2` directly.

---

### Step 2 — Ordinary staff are refused by the wall (Desk: Ordinary staff)

**Seat strip.** You are **Ordinary staff** (`uat.operator@pg.dev`, OPERATOR, MFA off) in a separate browser profile at the **Admin portal**. Your 8 authorities cover attempts, cases, merchants, KYB and running reports — not confidential AML.

**Action B2 — Look for the AML menu, then type the AML address.**
- **Where:** separate browser profile, Admin portal `http://127.0.0.1:8080/`, signed in as `uat.operator@pg.dev`.
- **Do:** read the left navigation; then type `http://127.0.0.1:8080/aml/cases` in the address bar and press Enter.
- **Enter:** the address `http://127.0.0.1:8080/aml/cases`.
- **See:** no **AML & Compliance** section anywhere in the navigation (no AML Cases/Screenings/Rules/Reports); the direct address lands on **Dashboard** (`/dashboard`) with 0 page errors. Server check: `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` → HTTP 403 `{"code":"EDGE_AUTHORITY_DENIED","message":"The supplied administrative session does not carry the required authority","details":{"required":["COMPLIANCE","MLRO","aml:read","aml:write"]}}`; `GET /api/v1/admin/aml/cases` and `/api/v1/admin/aml/rules` → same 403; `GET /api/v1/admin/operator-cases/10be6c18-d37b-747e-8889-000000021565` → 404 `OPERATOR_CASE_NOT_FOUND` (AML-confidential cases are hidden from operator cases too).
- **Meaning:** wrong-role staff cannot read confidential AML data through the UI, a direct route or the API; the refusal is enforced by the server, not just by hiding a link.
- **If not:** if you see AML pages or get HTTP 200, that is a P1 confidentiality bug — record the account, its role/authorities and stop. If the account is missing, see B-P2. (To see the raw 403 yourself, copy the `authorization: Bearer …` header from any request in this profile's browser tools and send the GET; or read the UAT read-only server-check card, which runs the request with the operator session on the server side.)

**Server check (read-only):** PASS when the operator session gets HTTP 403 `EDGE_AUTHORITY_DENIED` on the case, cases list and rules, and HTTP 404 `OPERATOR_CASE_NOT_FOUND` on operator-cases. FAIL on any 200, or if the check cannot sign with the operator session (BLOCKED with the missing credential fix).

**Solid plate.** "You cannot see the AML section or any AML case, even by typing the address. **Why:** your OPERATOR role handles routine operations — attempts, cases, merchants, KYB — and carries no AML confidential read; the server checks your role, not the menu."

**How it works fold.** Two layers refuse: the admin edge's authority guard (`aml` group requires `COMPLIANCE|MLRO|aml:read|aml:write`, `admin-edge/src/routes.rs:933-943`) and the core's own check (`core-rs/src/routes/admin_aml.rs:334-363`). Operator-case reads also redact AML-confidential cases (`admin_operations/support.rs:214`). One worked number: the operator holds 8 authorities, none in the `aml` group, so every route in that group is closed.

**Proof fold.** Operator authorities observed: `attempt:inquire, attempt:read, case:read, case:write, kyb:read, kyb:write, merchant:read, report_engine:run`. `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` with operator token → 403 `EDGE_AUTHORITY_DENIED`, `details.required = ["COMPLIANCE","MLRO","aml:read","aml:write"]`. `GET /api/v1/admin/operator-cases/10be6c18-d37b-747e-8889-000000021565` → 404 `OPERATOR_CASE_NOT_FOUND`.

**Hatch slip.** From the operator: nothing — the tray is turned away at the wall. Next desk: **Merchant owner**, the person the case concerns.

**Action B-change-2 — Change desk: Ordinary staff → Merchant owner.**
- **Where:** UAT Case B step bar, **Change desk: Merchant owner**. **Do:** press it. **Enter:** nothing. **See:** merchant stencil; position Step 2→3. **Meaning:** you leave the staff side for the customer's side of the wall. **If not:** open `#case-b/step-3` directly.

---

### Step 3 — The person the case is about sees only the hold (Desk: Merchant owner)

**Seat strip.** You are the **Merchant owner** of `زينب الغرياني للمواد الغذائية - مصراتة` (`zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`) in the **Merchant portal**, signed in with the password you set and the email code from Maildev (B-P3). You see your own payment list only.

**Action B3 — Find the held payment and read what the merchant can and cannot get.**
- **Where:** Merchant portal `http://127.0.0.1:8085/` (or `http://127.0.0.1:8082/`), signed in as the merchant owner; menu **Payments** (`/portal/payments`).
- **Do:** open **Payments**; find reference `PA-MXVMDH1X-9D1A69552A` (scroll or use the table filter/search if shown); read its status and substatus. Then attempt the cross-seat API as this merchant: `GET http://127.0.0.1:8080/api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` with the merchant session returns HTTP **401** `AUTH_INVALID` (wrong session audience); the same path on the merchant edge returns HTTP **404** (no such route).
- **Enter:** reference `PA-MXVMDH1X-9D1A69552A`.
- **See:** row shows status **CREATED** and substatus **AML_HOLD**; API row: `{"reference":"PA-MXVMDH1X-9D1A69552A","status":"CREATED","substatus":"AML_HOLD","customerLabel":"094****863"}`; normal merchant fields (reference, rail, provider, status, amount, commission, net, customer, application, dates). It does **not** contain the confidential case reference, `triggerReason`, `reviewerNotes`, severity inputs or the `confidential` flag. Merchant/sandbox APIs expose no AML case endpoint; merchant report templates flagged `requires_confidential_aml` are excluded from the merchant report catalog and host configuration.
- **Meaning:** the person the case is about sees only that their own payment is on hold; the confidential evidence, rule trigger and reviewer notes stay hidden, honouring the no-tipping-off rule.
- **If not:** if the merchant sees case notes, the rule name, reviewer fields, or gets a 200 on an admin AML route, that is a P1 confidentiality bug — record it and stop. `MFA rate-limited` → wait out the cooldown or use the already-issued sign-in code within its 5-minute window. Payment missing from the list → confirm you are signed in as the owner account of the case's merchant, not `dev-merchant`.

**Server check (read-only):** PASS when the merchant payments row for `PA-MXVMDH1X-9D1A69552A` has `substatus: "AML_HOLD"` and none of `reviewerNotes`, `triggerReason`, `confidential`; plus merchant session refused on `GET /api/v1/admin/aml/cases/...` (401 via admin edge, 404 via merchant edge). FAIL names any confidential key leaked.

**Solid plate.** "From this desk you cannot see why the money is held, who is reviewing it, what rule fired, or that a report exists. **Why:** no-tipping-off — telling the person or the shop that a confidential AML report exists can defeat the investigation; you get only what you must act on."

**How it works fold.** The merchant session is audience-bound to the merchant edge; an admin-edge route rejects it as `AUTH_INVALID` (401), and the merchant edge has no admin AML route at all. The merchant payments read selects only safe payment columns. Merchant report templates carrying the `requires_confidential_aml` flag are filtered out of the merchant catalog (`merchant/report_catalog.rs:1554-1559`, `report_writes.rs:4829`). One worked number: the merchant sees one row of `19,530.00 LYD` with `AML_HOLD` and its normal fields — zero confidential keys.

**Proof fold.** `GET /api/v1/merchant/payments?page=1&pageSize=200` (merchant session) → row `{"reference":"PA-MXVMDH1X-9D1A69552A","status":"CREATED","substatus":"AML_HOLD","customerLabel":"094****863"}`; check for `reviewerNotes`, `triggerReason`, `confidential` → all absent. `GET :8080/api/v1/admin/aml/cases/...` (merchant session) → 401 `AUTH_INVALID`; `GET :8085/api/v1/admin/aml/cases/...` → 404. No merchant or sandbox route for AML cases exists.

**Hatch slip.** From the merchant to the tray: nothing beyond "my payment is on hold". Next desk: **Compliance & wall check**, to line the stencils up.

**Action B-change-3 — Change desk: Merchant owner → Compliance & wall check.**
- **Where:** UAT Case B step bar, **Change desk: Compliance & wall check**. **Do:** press it. **Enter:** nothing. **See:** the read-only comparison card with two stencils side by side (the only place side-by-side appears, and only as a check, not the main screen). **Meaning:** you inspect the same record from the compliance side and the merchant side together to confirm the wall. **If not:** open `#case-b/step-4` directly.

---

### Step 4 — Same record, three stencils (Desk: Compliance & wall check)

**Seat strip.** You are back at **Compliance reviewer** (`dev-admin@payment-gateway.local`) reading the case row, beside the merchant payment row you just saw. The read-only server check reads the database flags; you cannot edit them.

**Action B4 — Compare the two views and confirm the confidential flag.**
- **Where:** Admin portal → **AML & Compliance → AML Cases** (`http://127.0.0.1:8080/aml/cases`) as `dev-admin@payment-gateway.local`; the Merchant portal **Payments** row from step 3; and the UAT read-only card **Same record, three stencils** (or, if you have read-only database access, the query in Proof).
- **Do:** read the Admin list row's badge and banner; read the merchant row's status/substatus and its absent fields; read the UAT read-only card (it reads `aml_cases` for `10be6c18-d37b-747e-8889-000000021565` and the merchant payments response).
- **Enter:** nothing.
- **See:** Admin row shows **AML-CONFIDENTIAL** and the restricted banner; database row shows status `IN_REVIEW`, severity `HIGH`, `confidential = true`, trigger_reason `AML_RULE:AML-SINGLE-LARGE-SYNTHV1`, and `reviewer_notes` (which may be null); the merchant API response has none of those keys.
- **Meaning:** proves the same record is confidential and visible through the compliance stencil while stripped from the merchant stencil, and the ordinary-staff stencil is refused outright.
- **If not:** `confidential = false` in the database → choose another **AML-CONFIDENTIAL** row; merchant response contains extra AML keys → P1 confidentiality bug, record and stop. If the read-only card says **BLOCKED**, the UAT could not read the server — the card names the missing credential and fix; do not mark passed.

**Server check (read-only):** PASS when `aml_cases.confidential = true`, `trigger_reason` starts `AML_RULE:`, the admin list row carries the confidential marker, and the merchant response lacks all confidential keys. FAIL lists which side disagreed.

**Solid plate.** "You can see the whole confidential case and the flag; the operator and the merchant cannot. **Why:** the same record is visible only to need-to-know compliance roles, while every other desk gets either a refusal or a minimal action marker. The wall is not cosmetic; it is the protection itself."

**How it works fold.** The confidentiality gate lives in the server, not the screen: edge authority guard → core `has_confidential_aml_access` → row filter. The merchant side is stopped earlier by session audience (admin vs merchant edge) and by the absent route. Tipping-off prevention is checked at message templates too (`pg-domain-comms/src/tipping_off.rs:66-84,146-205`) so AML markers cannot leak into merchant/customer notices. One worked number: one row in `aml_cases` (`confidential = t`), readable by COMPLIANCE/MLRO staff, refused (403) to OPERATOR, reduced to `AML_HOLD` for one merchant.

**Proof fold.** Read-only SQL: `select status, severity, confidential, trigger_reason from aml_cases where id = '10be6c18-d37b-747e-8889-000000021565'` → `IN_REVIEW | HIGH | t | AML_RULE:AML-SINGLE-LARGE-SYNTHV1` (note: `case_ref` such as `AML-00021565` is computed by the API; the DB has `subject_id`, `status`, `severity`, `confidential`, `trigger_reason`). Merchant response has none of `reviewerNotes`, `triggerReason`, `confidential`. Source gates: `core-rs/src/routes/admin_aml.rs:334-363`; `admin-edge/src/routes.rs:933-943`; `merchant/report_catalog.rs:1554-1559`. Phase 4 fixes still open from this walk: (a) AML case detail 500 `ref_type::text` cast; (b) AML search by case reference returning 0; (c) deterministic fixture for `uat.operator@pg.dev` and merchant-owner handover after a DB reset.

**Hatch slip.** The tray closes with the wall intact: one case, three stencils, zero leaks. Pass/FAIL is read from the server checks above; nothing is self-ticked.

---

### Case B — blocked and rough edges (visible wherever they occur)

- **Step 1 detail drawer BLOCKED:** `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` answers HTTP 500 (`ref_type` decoded as text without `::text`; `core-rs/src/routes/admin_aml.rs:1204,1214`). The list row still proves visibility; Phase 4 fixes the cast and adds a Rust test. Do not mark the drawer passed.
- **Search by case reference returns 0:** use list scan / browser find-in-page; Phase 4 extends search mapping.
- **`uat.operator@pg.dev` is not a database-reset fixture today:** Phase 4 fixture/ensure step creates or verifies it; until then use the admin invitation flow or the server admin CLI (B-P2).
- **Synthetic merchant owner password:** not in the handover set; B-P3 uses the real **Forgot password** + Maildev code flow, then the sign-in email code. Phase 4 will document a deterministic merchant-owner handover or fixture account without writing secrets in files.
- **Data Lab quick action is not built yet** (Phase 4); use By hand.

---

### Standard failure and blocked wording (same components everywhere)

- **NOT YET (server check):** "The server has not reached the expected state yet. It currently shows: [observed]. Wait a few seconds and press **Check again**; if it stays, see the likely cause below." Never shown as PASS.
- **FAIL (server check):** "FAIL — expected [expected]; server shows [observed]. Likely cause: [cause]. Fix: [exact action/link]. Press **Check again** after fixing."
- **BLOCKED (known defect):** "BLOCKED — this cannot pass on this test server yet. Cause: [plain words + code/file]. What still works: [partial proof]. Fix: [Phase 4/work package]. Do not mark passed." Used today for AML detail 500, return redirect host, Fake Rails `/ready`, initiate status wording, Admin Sandbox inquiry 404, Admin Chaos presets, Data Lab live actions, scheduled delta backup (`summarize_wal = on`).
- **Data Lab unavailable:** "Not working yet — built in Phase 4. The current deployed Data Lab live actions fail (they need server-side credentials/tooling that the service does not have). Use **By hand**."
- **Sign-in rate limited:** "The sign-in limiter answered 429. Wait for the cooldown, or use the already-issued code inside its 5-minute window. Never paste passwords into this UAT."
- **Wrong host or port:** "Blank page or 404 at `/pay/...` means the address is not the Checkout portal. Use `http://127.0.0.1:8083/pay/<key>`; never `localhost:5103`."
