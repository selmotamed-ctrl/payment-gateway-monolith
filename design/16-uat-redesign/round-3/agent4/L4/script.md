# Lane L4 — "What happened here?" — Script

*English-only concept text. This is a text script, not HTML. Generated file paths in Proof folds are the real code references from the truth pack.*

## How these screens work (same grammar on every screen)

- **The Torn Slip** is always a quoted piece of a real record (or real response). Its right edge is torn where the reason belongs: `…because ______`.
- **The Reading Key** always sits above any question or action. It lists every word on the slip (short meaning from `terms.md`; the full meaning opens on demand) and every exact door, page, menu path, direct link and read-only query needed to read the evidence. **Nothing needed to act or judge is hidden in a fold.**
- Each action is a numbered block with six labelled facts: **Where**, **Do**, **Enter**, **See**, **Meaning**, **If not**.
- **Three Stories** is a choice of three causes. Picking one and pressing **Show what the records say** is a prediction; it is not a pass mark and never changes the product. The records kill the wrong stories.
- **Fold — How it works** explains the mechanism with one worked number. **Fold — Proof** gives endpoint, request, response, database change and `file:line`. Folds explain; they never contain a required step. Every fold can be opened at any time.
- **By hand** opens first; **Data Lab (quick)** is one click away. Both end at the same **You are ready** check. Where a Data Lab action is not built yet, the tab says **Not built yet — Phase 4 build** and the by-hand path is the working path. Data Lab only prepares; it never performs the behaviour under test.
- **The UAT screens never act for the tester**: they link, show definitions, copy values, show read-only server state and ask prediction questions. No control on a step seeds, creates, pays, approves, replays, resets, changes Fake Rails, signs in or runs a script. **Data Lab** is a separate preparation panel reached by a link; only when the tester presses its **Run** does it perform that preparation, and it never performs the behaviour under test or signs the tester in. The tester signs in and acts by hand (a copy button copies text; the tester runs it).
- **Terms**: on each screen, the first use of a term shows its short meaning beside the word, and the full meaning opens on demand. The Reading Key lists the terms before you meet them.
- **Addresses**: `#home`, `#case-a`, `#case-b` (each opens directly), and the **Evidence Index** with one direct link per area. No term is used on a screen before it has appeared in that screen's Reading Key or an earlier screen.

---

# HOME — "The slip on the step" (`#home`)

## The strange result (first screenful)

A torn strip of printer paper lies across the top of the page. It is drawn as a narrow pale strip, black monospace type, with a ragged tear down its right edge. The exact text on it:

```
payment   PA-MXZ4MKXE-6F84012524
status    UNKNOWN
reason    MISSING_REQUIRED_OUTPUT: status, provider_reference
…because ______
```

Below the strip, in plain text:

> This slip came out of a real test-server payment. The payer had just pressed **Verify & Pay**. One second later the shop asks: **"Did we get paid?"**
>
> You cannot read the answer from this torn strip alone. Before you decide, you are given two things: **the Reading Key** (every word on the slip in plain words) and **the doors** (where the rest of the records live). Then you will know where this one slip sits in the whole machine — and you can start repairing it.

Two small links under the slip: **Start with Case A** → `#case-a` · **Jump straight to Case B** → `#case-b`.

## Reading Key (before any question)

**Words on the slip and what you will meet on this page** (shown beside the word at first use; full meaning on demand):

| Word | Short meaning |
|---|---|
| Payment gateway | Platform that safely moves money between buyer, shop, bank |
| Buyer (payer) | Person paying for something at checkout |
| Merchant (shop) | Business that receives the buyer's money |
| Provider (bank / rail) | External service that actually moves the money |
| Rail | One payment method a buyer can choose |
| Checkout portal | Public page where a buyer pays |
| Merchant portal | Shop owner's web app for links and money |
| Admin portal | Staff web app for operating the gateway |
| Admin edge | Server layer that checks staff requests first |
| Merchant edge | Server layer that checks merchant requests first |
| Checkout edge | Public server layer for payers |
| Core service | Main server that enforces all rules |
| Background worker | Loop that retries/finishes work outside requests |
| Fake Rails | Local pretend bank used for safe testing |
| Fake Rails portal | Tester web app for the pretend bank |
| Sandbox plane | Separate copy of the gateway for safe practice |
| Live plane | Real-product plane holding real test data |
| Payment link | Reusable request for a fixed amount of money |
| Link key | Public identifier printed on a payment link |
| Payment attempt | One try by a buyer to pay a link |
| Attempt reference | Human-readable name of one payment try |
| UNKNOWN | We do not know if money moved yet |
| Payment attempt status | The one-word state of one payment try |
| Canonical error | The gateway's own short code for why its last step stopped |
| OTP | One-time code a payer types to approve a payment |
| Idempotency key | Caller's unique name for one request |
| Double-entry ledger | Bookkeeping where every line has an equal opposite line |
| Journal entry | One balanced money event in the books |
| Wallet | Shop's money account inside the gateway |
| Audit log | Permanent record of who did what |
| AML | Anti-money-laundering checks and controls |
| Four-eyes | Rule that two different people must agree |
| Maker | Person who proposes a change |
| Checker | Different person who approves the change |
| COMPLIANCE role | Staff role that reviews compliance and AML |
| OPERATOR role | Staff role for routine payment operations |
| KYB | Knowing the business before approving a merchant |
| Beneficial owner | Real person who owns or controls a merchant |
| POS terminal | Shop counter device that takes card/QR payments |
| Reconciliation | Comparing our records with a bank statement |
| Operator case | Staff work ticket for an operational problem |
| SLA | Agreed time to respond or finish |
| Feature flag | Runtime switch with optional targeting rules |
| Worker control | Runtime switch for a background worker |
| Session | Signed proof that a user is signed in |
| MFA | Extra sign-in code sent to email or phone |
| CSRF token | Secret proving a cookie request came from our page |
| API token | Password-like key for server-to-server calls |
| mTLS | Two-way certificate proof between internal services |
| KeK | Encryption key that wraps file encryption keys |
| Webhook | Automatic message sent to a shop's server on an event |
| Outbox event | Database row that triggers a later side effect |
| Object storage (vault) | Encrypted shared store for files and evidence |
| Backup | Saved copy of database/files that can be restored |
| Restore drill | Practice restore that proves backup is usable |
| Deploy engine (`pgctl`) | Tool that builds, provisions and verifies the deployment |
| Data Lab | Quick preparation actions on the test server |
| Test server | Non-production machine for all UAT actions |
| Fold | Collapsible engineering detail |

**Where the records live** (direct links; tester signs in by hand where needed):

- Admin portal (staff): `http://127.0.0.1:8080/` — staff sessions such as `dev-admin@payment-gateway.local` (private password).
- Merchant portal (shop): `http://127.0.0.1:8085/` or `http://127.0.0.1:8082/`.
- Checkout portal (payer, public, no sign-in): `http://127.0.0.1:8083/` at `/pay/<link key>`.
- Fake Rails portal (pretend bank): `https://127.0.0.1:8447/` (accept the internal test certificate).
- Maildev / mail sink (test emails): `http://127.0.0.1:1080/`.
- Read-only queries used anywhere in the guide are printed in the **Proof** fold of the step that needs them, before its question is asked.

**What this slip's reason means (plain words):** the gateway asked the bank to confirm the payment. The bank did not return the two things the gateway requires to decide — a status and its own reference — before the step's time limit. So the last word is `UNKNOWN`: not "paid", not "failed". The tear is "because ______".

**Think first (no clicking needed):** If the shop telephones you now and asks "did we get paid?", what is the only safe answer? Keep your sentence in your head; Case A will let you prove the right one.

## What a payment gateway does — one payment start to finish

Follow this same slip's payment through the machine. A drawing in words shows five stations connected left to right by one thick line; the slip's payment is a small dot moving along the line.

1. **The shop asks.** A merchant (shop) creates a payment link for an amount. A buyer (payer) opens the public Checkout portal at `/pay/<link key>`, sees the shop's name, the amount and the payment rails (methods such as Edfali) the route rules allow.
2. **The gateway checks before money moves.** The buyer picks a rail, enters their details and taps **Pay Now**. The core service runs a guard pipeline (a fixed set of safety checks: link usable, wallet and merchant active, not paying yourself, screening, velocity limits, AML rules, available slot) in one transaction. If everything passes, it creates exactly one **payment attempt** (one try to pay the link), identified by an attempt reference `PA-…`, and records the attempt status.
3. **The gateway talks to the bank.** A versioned flow script calls the provider (bank/rail) — here Edfali, played locally by **Fake Rails**. The bank may ask for an OTP, wait, approve, decline, or fail to answer. The attempt status moves through states such as `AWAITING_CUSTOMER`, `VERIFYING`, `UNKNOWN`, `SUCCEEDED` or `FAILED`.
4. **A verified answer finalizes the attempt.** Only a verified bank outcome can finalize. Finalizing writes **one journal entry** (one balanced money event) with balanced **journal lines** in the double-entry ledger, credits the merchant's wallet, marks the link slot used, and writes an outbox event.
5. **The proof stays.** An audit log records who did what. Encrypted files sit in the object vault. Backups and restore drills prove the records can be restored. Staff watch everything through operator cases, reports and monitors.

**What this means for the torn slip:** the payer's money may be sitting at the bank even though the gateway wrote `UNKNOWN`. Guessing "failed" could let the buyer pay twice; guessing "paid" could mark an unpaid order as paid. The rest of this page shows you who holds which records and which promises force that answer.

## Who takes part, and where each person sits

A simple picture in words: four doors stand side by side in front, and behind them is one shared engine room.

- **Buyer (payer)** enters the public **Checkout portal**. Sees the shop, amount, rails, OTP screen and status page. Has no sign-in and sees no internal records.
- **Merchant (shop)** enters the **Merchant portal**. Sees its own payments, links, wallet, disputes, cash-outs, onboarding, credentials and reports. Signs in by hand; in this test server the dev merchant is `dev-merchant@payment-gateway.local` (private password).
- **Staff** enter the **Admin portal**. Reviewers, finance, operations and compliance see queues, approvals, ledgers, routes, AML, reports and system health according to their role and authorities. A staff member signs in by hand (`dev-admin@payment-gateway.local` is a COMPLIANCE maker+checker; `uat.operator@pg.dev` is a limited OPERATOR).
- **Tester / bank operator** enters the **Fake Rails portal**. Plays the pretend bank: accounts, transactions, chaos presets, clearing, statements, webhooks. Signs in as `tester_admin` (private password).
- **Behind the doors** stands the **core service**: the one main server that enforces the rules, owns the database rules, runs the 30 background workers and talks to providers. In front of it stand three thin **edges** (admin edge, merchant edge, checkout edge) that check and translate each portal's calls. To its side sit the **object storage vault** (encrypted files), the **backup daemon** (backups and restore drills), **PostgreSQL** (the database) and **Redis** (short-lived shared state).
- **On the shelf** are the helpers that teach and check: the **Guide**, the **Academy**, the offline **Companion app**, the **UAT Studio** (this guide and its Data Lab) and the engineering tools (`pgctl`, `pg-bench`, test and contract gates).

## The few promises the system must keep

Six large, plain promises are pinned above the station map. Each has the harm it prevents in one line:

1. **Never guess about money.** If the bank's answer is missing, the attempt is `UNKNOWN`, never silently "paid" or "failed". (This is the tear on our slip.)
2. **Never charge twice.** The same request repeated, a double click, or a second try on the same link cannot produce two successful charges or two ledger postings. (You will prove this in Case A.)
3. **No coin appears or vanishes.** Every posted amount has an equal opposite line in double-entry books; the books must always balance. (You will see the books in Case A.)
4. **Confidential AML stays sealed and nobody is tipped off.** People who are not authorised cannot see confidential AML records, and the person a case is about sees only ordinary payment status. (You will prove this in Case B.)
5. **Sensitive changes need two different people.** Maker and checker must differ (four-eyes); the same person cannot propose and approve. (You will see approvals across the areas.)
6. **Nothing disappears without proof.** History is append-only in the audit trail and books; files are sealed in the encrypted vault; backups are exercised by restore drills and watched by monitors.

## Every area of the system — the slip's 18 stations

The whole system is drawn as one long **evidence tape** about the width of the page. The slip's payment starts at the left as a dot; as it travels it passes 18 stations. Each station is an area of the system, says in one plain sentence what it does, and shows the **record it leaves behind** (the kind of thing you will pull in that area's puzzle). Lines connect the stations as described — the tape is one connected route, not 18 separate boxes.

**Leg 1 — Who set the stage (the payment cannot start without these)**

1. **A01 · Platform runtime, boot & deployment.** The machine itself: ten programs (core, three edges, Fake Rails, backup, object vault, `wal-fetch`, `pgctl`, `pg-bench`), the database and Redis, certificates, firewall and the deploy engine. *Record it leaves:* health answers with a release name, worker lists, schema version, backup and vault status. *Connects to:* every other station sits on this floor.
2. **A17 · Portal surfaces.** The four doors people touch — Admin, Merchant, Checkout and Fake Rails — built from one shared component system (`@pg/ui`), plus their page routes. *Record it leaves:* what each role can open; a dashboard that counts the same attempts differently by denominator. *Connects to:* each door calls its own edge, which calls core.
3. **A02 · Payment catalog & provider configuration.** The 20 provider families (banks/wallets such as Edfali and Sadad), gateways, versions, credential sets, rails, routes, flows, status rules, fees and the provider policy that limits where emulated or official providers may run. *Record it leaves:* 20 gateways and 20 active routes on each plane, route health, rules for which rail is visible. *Connects to:* checkout can only offer rails the catalog says are legal, healthy and allowed.
4. **A03 · Merchant onboarding & KYB.** How a shop registers, proves its business (KYB documents, beneficial owners), accepts staff/merchant users, and becomes ACTIVE and VERIFIED with a wallet and an application. *Record it leaves:* join requests, KYB documents in the vault, beneficial owners, statuses and approvals. *Connects to:* an approved merchant and active application/wallet are prerequisites the guard pipeline checks before any payment.

**Leg 2 — What happens to the money (the tape's middle, where our slip lives)**

5. **A04 · Checkout, payment links, POS & payer flow.** The public payment link, the payer's screens, OTP entry/resend, capture, cancel, POS terminals and their screens. *Record it leaves:* the payment link row and its state, the payer's OTP screen/status page, POS screen records. *Connects to:* the link is what the buyer opens; the checkout edge forwards to core's checkout routes.
6. **A05 · Payment states, failure paths & recovery.** The 14 attempt states and their allowed moves, the `UNKNOWN` rule on timeouts/5xx, automatic expiry and polling, duplicate prevention, late success/suspense, operator recovery. *Record it leaves:* attempt status/substatus, step logs, the link's attempt list. *Connects to:* every request from A04 moves the attempt along this map; stuck states raise cases for A11.
7. **A12 · Fake Rails emulator & Sandbox execution plane.** The local pretend bank (20 provider families, five chaos presets, ten failure modes, accounts, holds, refunds, clearing, statements, webhooks, tester portal) and the separate **Sandbox plane** — its own core, database, `sbx_` link keys and vault paths — for safe practice. *Record it leaves:* Fake Rails transactions/accounts/scenarios; Sandbox attempts and mirror pages. *Connects to:* A02's flows call Fake Rails instead of a real bank; every Case A action runs on the Sandbox plane.
8. **A06 · Ledger & money engine.** The double-entry books: journal entries and lines with 4-decimal money, GL accounts, account shards, checkpoints, invariant checks and shard repair. *Record it leaves:* balanced journal entries/lines, shard balances and checkpoints, the invariant check result. *Connects to:* only a `SUCCEEDED` finalize (A05) writes a journal entry; every amount in A07 lands here.
9. **A07 · Payouts, refunds, disputes & reconciliation.** Cash-outs to merchants, refunds and adjustments, chargebacks/disputes with evidence and deadlines, and matching the bank's statement (CSV, MT940, CAMT.053) against our records. *Record it leaves:* cash-out requests, adjustments, disputes/attachments, reconciliation runs and item results. *Connects to:* payouts, refunds and chargebacks all post into A06; reconciliation compares the bank's statement with A05/A06 records.

**Leg 3 — Who guards it, watches it and keeps the proof**

10. **A08 · Governance, approvals & audit.** The maker-checker approval queue (33 subjects), one open request per subject, expiry, emergency ratification, execution in one transaction with ledger and audit, and the append-only audit trail with daily signed anchors. *Record it leaves:* approval requests (pending/executed/expired), audit log rows and chain anchors. *Connects to:* sensitive changes in A02, A03, A07 and A15 pass through here; every critical action leaves audit evidence.
11. **A09 · AML, compliance & confidentiality.** Screening against lists, seven AML rule types, holds (`AML_HOLD`), confidential cases and evidence, the no-tipping-off rule, incident management and regulatory report drafting. *Record it leaves:* screenings, AML cases held in a restricted queue, held attempt substatus, incidents. *Connects to:* the guard pipeline (A05) asks AML rules before an attempt starts; holds block finalize into A06; only compliance roles see the confidential rows.
12. **A10 · Regulatory reporting & report engine.** Drafting official returns from rules and schemas (XML, XLSX, DOCX), filing adapters and submissions, plus the read-only report builder/Studio with browser paginated preview and print. *Record it leaves:* regulatory reports in DRAFT/SUBMITTED and outputs, report specs/assets/execution audit. *Connects to:* A05/A06 records feed the returns; the filing gate refuses provisional schemas until a person confirms them.
13. **A11 · Operators, cases & monitoring.** Background workers, the platform monitor, typed operator cases with references (`CASE-YYYY-#####`), SLA deadlines, the dashboard and jobs/outbox views. *Record it leaves:* 1,178 keyed operator cases with events/timeline, worker and outbox counters, monitor checks. *Connects to:* the 30 workers watch A05, A06, A10, A13 and A09 and open cases; deadlines escalate them.
14. **A13 · Object storage, backup & disaster recovery.** The encrypted shared vault (mTLS, sealed blobs, per-plane keys, locks, retention, legal hold, quarantine) and the backup daemon (full/delta/WAL backups, catalog, policies, restore drills, object-storage manifest). *Record it leaves:* ACTIVE storage objects and access logs; backup runs, WAL state and drill results. *Connects to:* A03, A07 and A10 store evidence here; backups copy both the database and the vault, and drills prove the restored ledger/audit/objects match.
15. **A14 · Evolution: dynamic configuration, workers, flags, policies & events.** Runtime-editable config definitions, feature flags, worker controls, calendar/retry/SLA policies, plus replayable status events and the external API/OpenAPI catalogue. *Record it leaves:* config values/history, feature flags, worker controls, policy rows, API events. *Connects to:* these knobs steer A11 workers and A15 auth/session behaviour without a redeploy; changes can require approvals from A08.
16. **A15 · Security, identity, access & sessions.** Staff roles (7) and merchants roles (3), the authority catalogue, session signing and refresh families, MFA challenges, API tokens with scopes/IP allow-lists, CSRF for cookie sessions, mTLS between services, rate limits and secrets/KMS sealing. *Record it leaves:* users and their authorities, sessions/revocations, token records, 401/403 refusals. *Connects to:* every other station's actions are checked here; Case B shows the refusal records it leaves.
17. **A16 · Communication & external integrations.** Email (SMTP, local Maildev sink), SMS webhook policy, bilingual notification templates, merchant outbound webhooks, Google OAuth, and outbound provider calls with certificates and egress rules. *Record it leaves:* notifications and delivery states, template rows, webhook deliveries/attempts, communication status. *Connects to:* sign-in codes and notices from A03/A15 arrive by email here; merchant events from A05 are delivered as webhooks here.

**Leg 4 — What teaches and checks the system (the shelf beside the tape)**

18. **A18 · Guide, Academy, Companion, UAT Studio & engineering tooling.** The in-app Guide (books, articles, glossary, safeguard cards, context help), the Academy (tracks, lessons, labs, exams, verified certificates), the offline Companion snapshot, this UAT Studio with its Data Lab, provider contracts/docs, `pgctl`/`pg-bench` and the verification gates. *Record it leaves:* guide/academy progress, exam attempts, issued certificates with opaque public IDs, UAT runs, release/verification reports. *Connects to:* it wraps the other 17 stations: you learn a term, practise it, check it, and the engineering gates prove the release.

**Where the tape bends toward you:** the four doors (A17) are how you reach the engine room; the evidence each station leaves is what you pull in the puzzles; the Reading Key at every step is the station's own vocabulary.

## The torn-slip method (what you will do in every case)

A small four-step strip sits under the tape:

1. **Read the slip.** Use the Reading Key first — every word and the exact place/query where more records live.
2. **Pull the records.** Open the real record in the real app (or read-only witness). Do not trust memory or a single screen.
3. **Pick the story.** Choose which of three causes fits **every** record; the records must kill the other two.
4. **Re-run to prove it.** Do the real action again (or perform the read from the other seat) and watch the slip/refusal repeat.

## Where to start on day one — and how to jump anywhere

Three big buttons, in order:

1. **Start Case A — "The slip that says UNKNOWN"** → `#case-a`. One Sandbox payment on the pretend bank; about 20 minutes. You make the slip, read the bank and gateway records, name the cause, and prove no double charge.
2. **Next case — Case B: "The held payment nobody will explain"** → `#case-b`. One confidential AML case, three seats; prove who may see what.
3. **Evidence Index — all 18 stations** → opens the list of 18 station puzzles (A01–A18), each with its own direct link. Every station works on its own; each repeats the Reading Key it needs.

Small links: **Case A** · **Case B** · **Evidence Index** · **Honest limits** (a short panel: this is a test server with no real money; official-provider live support, real SMS/Google sign-in and external/multi-host drills are not exercised; `SERVER_PDF` is not configured; XLSX statement parsing is unavailable; provisional regulatory schemas cannot file; Sandbox dispute resolution is notes-only WON/LOST).

**Fold — How it works (Home).** A gateway separates four questions so one answer cannot spoof another: *who is allowed (A15), what can be offered (A02/A04), what state the money is in (A05/A06), and who can see it (A09/A08).* In the opening slip, the gateway asked Fake Rails to confirm and hit a 20-second step timeout; because a money step must never be retried and never guessed, the attempt is written `UNKNOWN`.

**Fold — Proof (Home).** Core boot and route tables: `backend-rs/bins/core-rs/src/main.rs:183-251,500-624`; 672 core routes (`routes-policy.json`); edge tables 450/126/18. 20 emulated providers seeded LIVE/SANDBOX (`core-rs/src/seed/sandbox_providers.rs`). 14 states (`pg-domain-flow/src/status.rs:20-35`) and timestamps; timeout → `UNKNOWN` (`pg-flow-engine/src/step.rs:9-12,1058,1426`; `pg-workers/src/poll.rs:8-10,46-47`). Ledger posting in one transaction (`pg-ledger/src/poster.rs:1-18,107-128`). Live test-server check 2026-12-22: all four portals 200, 66 merchants, 14,915 attempts, 13,546 journal entries, 608 ACTIVE vault objects, 1,178 operator cases, 828 admin/merchant logins verified.

---

# CASE A — "The slip that says UNKNOWN" (`#case-a`)

> **What you will prove:** a bank that goes quiet during a payment makes the attempt `UNKNOWN` (nobody pretends it failed or succeeded); when the bank later approves the held payment, a verified status check resolves it to `SUCCEEDED`; and repeating the exact same confirm request does not charge twice.
>
> **Where you are:** Sandbox plane (separate practice copy of the gateway; its links start `sbx_`). You will not touch Live data or real money.
>
> **Next case:** `#case-b` (link at the end).

## The strange result (your Torn Slip for Case A)

```
payment   PA-MXZ4MKXE-6F84012524
status    UNKNOWN
reason    MISSING_REQUIRED_OUTPUT: status, provider_reference
attempt   01a29f55-9389-745d-b27e-57de0b578f0f
…because ______
```

Below it, the exact returned shape from the walked run:

```
HTTP 200
{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f",
 "reference":"PA-MXZ4MKXE-6F84012524",
 "status":"UNKNOWN",
 "canonicalError":"MISSING_REQUIRED_OUTPUT: status, provider_reference",
 "clientAction":null}
```

> Your own ids will differ; the words `UNKNOWN` and `MISSING_REQUIRED_OUTPUT: status, provider_reference` will be the same. You will make this slip yourself in A2. (The walked example used link key `sbx_KG4YmKILT2qFVzCW`; use your own from A-P2.)

## Reading Key for Case A (before any question)

**Words** (short meaning shown beside the word at first use; full meaning opens on demand):

| Word | Short meaning |
|---|---|
| Payment gateway | Platform that safely moves money between buyer, shop, bank |
| Checkout portal | Public page where a buyer pays |
| Merchant portal | Shop owner's web app for links and money |
| Admin portal | Staff web app for operating the gateway |
| Fake Rails | Local pretend bank used for safe testing |
| Fake Rails portal | Tester web app for the pretend bank |
| Sandbox plane | Separate copy of the gateway for safe practice |
| Live plane | Real-product plane holding real test data |
| Test server | Non-production machine for all UAT actions |
| Payment link | Reusable request for a fixed amount of money |
| Link key | Public identifier printed on a payment link |
| Payment attempt | One try by a buyer to pay a link |
| Attempt reference | Human-readable name of one payment try |
| Attempt token | Capability value naming an attempt on return |
| Rail | One payment method a buyer can choose |
| Provider (bank / rail) | External service that actually moves the money |
| Emulated provider | Fake provider that never touches real money |
| OTP | One-time code a payer types to approve a payment |
| Idempotency key | Caller's unique name for one request |
| Payment attempt status | The one-word state of one payment try |
| CREATED | Attempt exists but nothing sent yet |
| INITIATING | Attempt is being sent to the bank |
| AWAITING_CUSTOMER | Waiting for the buyer to enter OTP or approve |
| AUTHORIZING | Bank is being asked to approve the payment |
| VERIFYING | Asking the bank whether the payment settled |
| UNKNOWN | We do not know if money moved yet |
| SUCCEEDED | Money was captured and booked exactly once |
| FAILED | Provider refused or payment could not complete |
| Canonical status | Gateway's single normalized provider answer |
| Canonical error | The gateway's own short code for why its last step stopped |
| MISSING_REQUIRED_OUTPUT | Bank did not return a status and provider reference in time |
| Step timeout | Maximum wait before a bank step is unknown |
| Flow phase | Named section of the bank conversation |
| Background worker | Loop that retries/finishes work outside requests |
| Operator case | Staff work ticket for an operational problem |
| P1 | Highest-priority operator case |
| Double-entry ledger | Bookkeeping where every line has an equal opposite line |
| Journal entry | One balanced money event in the books |
| Journal line | One debit or credit inside a journal entry |
| GL account | Named bucket where the books keep money |
| Commission | Gateway's fee for processing a payment |
| Fee bearer | Who pays the service fee |
| Settlement | Moving cleared money into the merchant's wallet |
| AWAITING_ACTION | Pretend bank is holding the payment, waiting for approval |
| PAID | Pretend bank marked the held payment settled |
| Query (read-only) | A question that reads records and changes nothing |

**The exact doors and read-only queries you need (all available before you act):**

- Admin portal `http://127.0.0.1:8080/` — sign in as `dev-admin@payment-gateway.local` (private password; COMPLIANCE, maker+checker, has sandbox authority).
- Merchant portal `http://127.0.0.1:8085/` — sign in as `dev-merchant@payment-gateway.local` (private password).
- Fake Rails portal `https://127.0.0.1:8447/` — sign in as `tester_admin` (private password; accept the internal test certificate).
- Checkout portal `http://127.0.0.1:8083/pay/<your sbx_ key>` (public).
- Status page `http://127.0.0.1:8083/pay/status?attempt_token=<reference>&reference=<reference>`.
- Confirm request (documented payer API): `POST http://127.0.0.1:8083/api/v1/pay/<your sbx_ key>/logs/<attemptId>/confirm` with JSON `{"otp":"1234","idempotencyKey":"<your key>"}`.
- Return inquiry (documented payer API): `GET http://127.0.0.1:8083/api/v1/return/<attemptToken>` (where `<attemptToken>` is the attempt reference `PA-…`).
- Choose-your-own `curl` commands use only the URLs above and your private password; the UAT never signs you in.
- Read-only database records (open in Proof folds; also shown by the UAT's read-only witness when available): `payment_attempts` by `reference`; `attempt_step_logs` by attempt id; `gateway_wire_logs`; `journal_entries` and `journal_lines` by the attempt reference; the Fake Rails transaction by the reference.

**What the 1.5000 difference is:** for a 125.0000 LYD payment with buyer-paid fee, the ledger's debits and credits are 126.5000 LYD: the 125.0000 LYD payment plus a 1.5000 LYD gateway commission. One balanced journal entry, five lines.

**Word on the wire that means something else:** if you call the API for initiate, its 201 response prints `"status":"SUCCEEDED"` while the payment attempt is actually `AWAITING_CUSTOMER`. That `status` is the INITIATE phase/step outcome, not the payment attempt status. The attempt row and `GET /logs/<attemptId>` both say `AWAITING_CUSTOMER`. Treat only the attempt status (and the status page) as the payment's state.

## Preparation — get the slip ready

You need **one Sandbox payment link for 125.0000 LYD** and **Edfali preset to hang up on confirm**. Both ways below end at the same **You are ready** check. **By hand** opens first.

### Way 1 — By hand (opens first)

**A-P1. Seed the Sandbox demo workspace**

- **Where:** Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local`. Menu **Sandbox & Fake Rails → Sandbox Overview**; direct link `http://127.0.0.1:8080/sandbox/overview`.
- **Do:** Press **Seed demo workspace**. If a confirmation checklist appears, complete it and confirm.
- **Enter:** nothing.
- **See:** snackbar `Sandbox demo workspace is ready`; counts show 1 wallet, 1 application and 3 payment links; a one-time `Test token (shown once)` toast appears. The three Sandbox links have `sbx_…` keys for `125.0000`, `1500.0000` and `25000.0000` LYD.
- **Meaning:** Creates a safe Sandbox workspace (wallet, application, payable links) without touching Live data.
- **If not:** no button = your session lacks `sandbox:write` or the Sandbox core is down; `GET http://127.0.0.1:8080/api/v1/admin/sandbox/overview` must return HTTP 200 with `plane: SANDBOX`. If it does not, stop and report the Sandbox core/plane issue; do not use a Live link.
- **Fold — Proof:** Sandbox overview is `GET /api/v1/admin/sandbox/overview`; the demo seed is reached through the Sandbox merchant seed route (the page supplies the merchant id). The one-time token is shown once by design; never copy it into notes or screenshots. Live and Sandbox have separate databases (`payment_gateway_monolith` vs `payment_gateway_sandbox`).

**A-P2. Copy the 125.0000 LYD Sandbox link**

- **Where:** Merchant portal `http://127.0.0.1:8085/portal/sandbox/links`, signed in as `dev-merchant@payment-gateway.local`; or Admin portal → **Sandbox & Fake Rails → Sandbox Merchants → merchant → Links**.
- **Do:** Find the link row whose title contains `125.000` and copy its checkout link value.
- **Enter:** nothing.
- **See:** a link key beginning `sbx_`; the checkout path is `/pay/<key>`. In this deployment open it at `http://127.0.0.1:8083/pay/<key>`.
- **Meaning:** Gives the public payer page used throughout Case A.
- **If not:** no Sandbox menu = `sandboxEnabled` is false in `runtime-config.js`, or your session lacks `sandbox:read`; no links = repeat **A-P1**. If you copied a `pl_…` key you are on a Live link; close it and copy the `sbx_…` one.

**A-P3. Make Edfali hang up on confirm**

- **Where:** Fake Rails portal `https://127.0.0.1:8447/` (accept the internal test certificate; use `https`, not `http`), signed in as `tester_admin`. Menu **Scenarios & chaos** (`/scenarios`).
- **Do:** Select rail **Edfali**; under **Rail presets** press **Timeout on confirm**.
- **Enter:** nothing.
- **See:** toast `Preset applied: Timeout on confirm`; Edfali shows **Failure 100%**, latency 40–250 ms, submit failure weight 100 and **Timeout hang above step TTL** weight 100.
- **Meaning:** The pretend bank takes the confirm call and never answers within the step timeout, reproducing a dead network without real money.
- **If not:** if sign-in fails, open the portal over `https://` and accept the certificate. If the **Timeout on confirm** preset is absent, you are looking at the Admin portal's **Fake Rails Accounts & Clearing → Chaos** page, which exposes only Healthy/Flaky/Outage; use the Fake Rails portal above, or call the control API `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm` with your admin session.
- **Fold — Proof:** control API preset path is `/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm`; Fake Rails preset names are `healthy`, `clean`, `flaky`, `timeout_on_confirm`, `outage` (`fake-rails-rs/src/chaos.rs:1232-1280`).

### Way 2 — Data Lab (quick)

One action replaces the three preparation actions above. **Status: this Data Lab action is not built yet on today's test server (Phase 4 build ships it). Today use Way 1.**

- **Where:** this UAT Studio → Data Lab (quick) tab → action **Prepare timeout-on-confirm Sandbox payment** (no product sign-in; Data Lab uses server-side service access and never signs you in).
- **Do:** Press **Run**.
- **Enter:** nothing; default amount `125.0000` LYD.
- **See:** the shared **You are ready** check turns green and the screen lists **"Data Lab just did these for you:"** (1) seeded/ensured the Sandbox merchant workspace and the 125.0000 LYD link; (2) applied `timeout_on_confirm` to `edfali` on the Sandbox plane; (3) returned the link key and rail.
- **Meaning:** Data Lab replaces preparation only; it never starts, confirms, approves or asks for the payment — you still do every behaviour step below by hand.
- **If not:** the button shows **Not built yet — Phase 4 build**; use **Way 1 — By hand**. If Run fails later, the error names the missing step; fall back to Way 1. Data Lab never signs you in.

### You are ready (same check for both ways)

Read-only check (the UAT reads `GET /api/v1/pay/<key>` and the Fake Rails status; it never changes them):

- Opening your `sbx_…` link at `http://127.0.0.1:8083/pay/<key>` shows the shop's name, `125.0000` LYD, a test-mode badge, and **Edfali** as a visible rail.
- Edfali's preset card shows **Failure 100%** with **Timeout hang above step TTL** weight 100.

- If either line is false, do not continue; fix with A-P1–A-P3.
- **A second time:** the demo workspace's 125.0000 LYD link is single-use; after Case A finishes it, press **Seed demo workspace** again (or use the 1500.0000/25000.0000 link for another run) and set **Timeout on confirm** again. The Data Lab action takes a new unique run name each press and returns a fresh link; it never reuses a completed one. To reset only the bank preset, choose **Timeout on confirm** again in Fake Rails.

## The walk — pull the records, choose the cause, re-run

### A1. Start the payment at checkout

- **Where:** Checkout portal `http://127.0.0.1:8083/pay/<your sbx_ link key>` (public, no sign-in).
- **Do:** Choose **Edfali**; enter a mobile number matching `09XXXXXXXX`; press **Pay Now**; wait for the OTP screen.
- **Enter:** mobile `0912345678`.
- **See:** the checkout now shows **Enter Verification Code**, **Verify & Pay**, masked phone `******5678`, OTP length 4, and an expiry timer.
- **Meaning:** Guards passed and one attempt exists; the bank received the phone and is waiting for the buyer's OTP. No money has moved.
- **If not:** `PAYMENT_LINK_NOT_AVAILABLE` = the link is not PENDING or is expired; seed another with A-P1. Edfali missing = the route is unhealthy or whitelisted; check Admin → Routes health. Blank page = wrong host/port; use `http://127.0.0.1:8083/pay/<key>`.

**Fold — How it works.** `Pay Now` sends the buyer's mobile to the gateway, which runs the 22-stage guard pipeline in one transaction (link state, application/wallet/merchant status, route selection, amounts, self-payment watch, screening, velocity, AML, slot reserve) and creates one payment attempt. Edfali's flow is `OTP_PULL`: the initiate phase returns an "ask for OTP" client action, so the payer stays on the same page.

**Fold — Proof.** Documented API equivalent used for the walked run:
`POST /api/v1/pay/<key>/initiate` with `{"railCode":"edfali","formData":{"customer_mobile":"0912345678","otp":"1234"},"idempotencyKey":"uat-case-a-<unix>"}` → HTTP 201:
`{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f","reference":"PA-MXZ4MKXE-6F84012524","status":"SUCCEEDED","clientAction":{"kind":"SHOW_OTP_FORM","otp_length":4,"max_attempts":3,"resend_cooldown_seconds":60,"masked_phone":"******5678"},"publicOutputs":{"actionType":"SHOW_OTP_FORM"}}`.
**Do not read that `status` as the attempt status:** the database attempt row immediately after was `AWAITING_CUSTOMER`, and `GET /api/v1/pay/<key>/logs/<attemptId>` returns `AWAITING_CUSTOMER`. The response's `status` is the INITIATE phase/step outcome. Source for this wording trap: `core-rs/src/routes/checkout/initiate_writes.rs` response assembly; recorded mismatch #1 in `truth/case-a.md`.

### A2. Verify the OTP and make the bank go quiet (your own Torn Slip)

- **Where:** Checkout OTP screen open at `http://127.0.0.1:8083/pay/<your sbx_ key>` **and** a terminal window. Use the documented confirm request so you hold the exact idempotency key you will repeat in A8 (the page's **Verify & Pay** button sends the same call with a key it does not show).
- **Do:** Copy this command into the terminal, fill in your `<key>` and `<attemptId>`, choose a suffix you keep, and press Enter:

  `curl -s -X POST 'http://127.0.0.1:8083/api/v1/pay/<key>/logs/<attemptId>/confirm' -H 'content-type: application/json' -d '{"otp":"1234","idempotencyKey":"confirm-case-a-<your-unique-suffix>"}'`

  (If you press **Verify & Pay** on the page instead, you see the same payer experience: the button shows **Confirming your payment** for about 20 seconds, then the page does not claim **Payment Complete**.)
- **Enter:** OTP `1234`; idempotency key `confirm-case-a-<your-unique-suffix>` (the walked example was `confirm-case-a-1797969668`); keep the exact same value for A8.
- **See:** after about 20 seconds the terminal prints HTTP 200:
  `{"attemptId":"<your attemptId>","reference":"<your PA- reference>","status":"UNKNOWN","canonicalError":"MISSING_REQUIRED_OUTPUT: status, provider_reference","clientAction":null}`.
  The page never says **Payment Complete**. Write down your `reference` (`PA-…`) and `attemptId`; they are the two values you need for A3, A5 and A8.
- **Meaning:** The money-moving call timed out; the gateway must say `UNKNOWN` because the bank may have taken the money, and a money step is never retried automatically.
- **If not:** `FAILED` means the bank returned a definitive decline; check the Fake Rails transaction next. `WRONG_OTP` = use the OTP shown on the Fake Rails transaction/account (default `1234`). If the call or page hangs, open the status URL for your reference and refresh; the database attempt row is authoritative. If you get a 404 or 400, confirm your link key starts `sbx_` and your attempt id came from A1.

**Fold — How it works.** Confirm submits the OTP to the provider. The fake bank deliberately never answers within the step timeout, so the flow engine gets a timeout (504) with no status or provider reference — the required outputs are missing. The engine converts a timeout/5xx/missing-output on a money step to `UNKNOWN`; it does not retry a money step by itself. The slip's tear is exactly those missing fields.

**Fold — Proof.** From the walked run: `attempt_step_logs` row `SUBMIT | UNKNOWN | 504 | {"error":"gateway_timeout","message":"Upstream switch did not respond"}` at `20:01:28.166+02`; `gateway_wire_logs` row `POST https://127.0.0.1:8447/providers/edfali/v1/confirm -> 504`; database attempt status `UNKNOWN`, `canonical_error = MISSING_REQUIRED_OUTPUT: status, provider_reference`, `provider_reference = FK-EDFALI-1797969515561-72c58666`. Source: `backend-rs/crates/pg-flow-engine/src/step.rs:9-12,1058,1426`; `backend-rs/crates/pg-flow-engine/src/step.rs:1623-1637`; `backend-rs/bins/core-rs/src/routes/checkout/confirm_writes.rs:576-629`.

### A3. Read the gateway's record — nobody has been charged yet

- **Where:** Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local`. Menu **Sandbox Live Mirror → Sandbox Transactions**; direct link `http://127.0.0.1:8080/sandbox/mirror/transactions`. (The Live **Transactions** page `/transactions?open=<attemptId>` will not list a Sandbox attempt; do not use it here.)
- **Do:** Search/inspect your reference `PA-…` (walked example `PA-MXZ4MKXE-6F84012524`) and open the attempt row. Look at its status and whether it has a journal entry.
- **Enter:** your reference (for the walked run: `PA-MXZ4MKXE-6F84012524`, or attempt id `01a29f55-9389-745d-b27e-57de0b578f0f`).
- **See:** attempt status **UNKNOWN**; no journal entry for the attempt (0 rows).
- **Meaning:** No settlement exists yet, so the money has not been booked. That is why repeating a confirm blindly without checking would be dangerous.
- **If not:** if the attempt is already `SUCCEEDED`, the timeout preset was not active — set **Timeout on confirm** again (A-P3) and start a fresh attempt from a fresh link. If your attempt is not visible, you are on the Live Transactions page; open `/sandbox/mirror/transactions` instead. (The admin attempt inquire endpoint `POST /api/v1/admin/attempts/<attemptId>/inquire` returns 404 for Sandbox attempts; use the payer status/return path in A7.)

**Fold — Proof.** Read-only check:
`select status, substatus, canonical_error, provider_reference from payment_attempts where reference = '<your reference>';` → `UNKNOWN | null | MISSING_REQUIRED_OUTPUT: status, provider_reference | FK-EDFALI-…`.
`select count(*) from journal_entries where ref_id = '<your attemptId>'::uuid;` → `0`.
Read-only witness buttons are allowed (they read only); no write query is ever offered.

### A4. Read the bank's record — the money is sitting at the pretend bank

- **Where:** Fake Rails portal `https://127.0.0.1:8447/transactions`, signed in as `tester_admin`; or Admin portal → **Fake Rails Accounts & Clearing → Transactions** tab (`http://127.0.0.1:8080/sandbox/fake-rails`) as `dev-admin@payment-gateway.local`.
- **Do:** Find the transaction for your reference (walked: `PA-MXZ4MKXE-6F84012524`, transaction `01a29f55-9429-775c-ac25-eceabd9060d6`, provider reference `FK-EDFALI-…c58666`) and open its row.
- **Enter:** your `PA-…` reference (walked: `PA-MXZ4MKXE-6F84012524`).
- **See:** the Fake Rails transaction status is **AWAITING_ACTION** (pending), holding `125.0000` LYD. In the walked run the bank transaction displayed its own expected OTP `1808` (each bank transaction generates its own; the gateway test OTP remains `1234`).
- **Meaning:** The bank took the request and is holding the money, waiting for approval. The gateway has not yet received any final answer.
- **If not:** row not found = wrong reference or wrong plane; check the reference from A2. If the Fake Rails transaction is not `AWAITING_ACTION`, it was already approved or declined; start a fresh link/attempt with the timeout preset active.

**Fold — Proof.** Read-only check on the Fake Rails store: `select id, status, amount_lyd, expected_otp from fake_transactions where reference = '<your reference>';` (walked row: `01a29f55-9429-775c-ac25-eceabd9060d6`, `AWAITING_ACTION`, held `125.0000`, expected OTP `1808`). The Fake Rails status is not the gateway attempt status; the gateway only learns it when it asks.

## The verdict — Three Stories (choose before proving)

- **Where:** this UAT screen, right under A4; no sign-in.
- **Do:** Select the one story that fits every record you have opened, then press **Show what the records say**.
- **Enter:** choose one of:
  - **A.** "The bank refused the payment; the gateway is hiding a failure."
  - **B.** "The bank never answered within the step timeout, so the money may still be held; the gateway records UNKNOWN and never retries a money step by itself."
  - **C.** "The gateway lost the request; the payment never reached the bank."
- **See:** after you choose, each story is compared with the records you opened:
  - A is contradicted by the Fake Rails row: it is `AWAITING_ACTION` holding `125.0000` LYD, not a decline.
  - **B fits every record:** the step log is `SUBMIT | UNKNOWN | 504 | gateway_timeout`; the wire log is `POST …/confirm -> 504`; the attempt is `UNKNOWN`; the ledger has 0 entries; Fake Rails is holding the money.
  - C is contradicted by the Fake Rails row: the request did reach the bank and it holds the money.
  Your choice is kept beside the slip so you can compare it after the re-run; the screen does not award points.
- **Meaning:** Naming a cause turns a guess into a claim the next steps can test. The gateway's `UNKNOWN` is the honest answer, not a missing status.
- **If not:** if none seems to fit, re-open A3 and A4; you have not yet seen one of the two records.

**Fold — How it works.** Of the 14 states, `UNKNOWN` is the only one that says "we do not know". A terminal success requires a verified bank outcome; a terminal failure requires a definitive decline. A timeout gives neither. The `PollWorker` later polls stale `UNKNOWN` attempts and, after the polling window, opens a P1 operator case rather than auto-failing them.

**Fold — Proof.** Allowed transitions: `UNKNOWN → VERIFYING, SUCCEEDED, FAILED, UNKNOWN` (`backend-rs/crates/pg-domain-flow/src/transition.rs:34-130`); success/failed need verified facts; polling never auto-fails `UNKNOWN` after the window, it escalates (`backend-rs/crates/pg-workers/src/poll.rs:8-10,46-47,120,667-701`).

## Prove it — make the bank answer, then repeat the request

### A5. Make the bank approve the held payment

- **Where:** Fake Rails portal → **Transactions** (`https://127.0.0.1:8447/transactions`) signed in as `tester_admin`; or Admin portal → **Fake Rails Accounts & Clearing → Transactions** tab (`http://127.0.0.1:8080/sandbox/fake-rails`) as `dev-admin@payment-gateway.local`.
- **Do:** Find your transaction (`FK-EDFALI-…`), open its row actions, choose **Approve**, complete the confirmation/checklist and press **Run action**.
- **Enter:** confirm action `APPROVE` (the page's confirmation; API body `{"action":"APPROVE"}`).
- **See:** the Fake Rails transaction becomes **PAID**, settled amount `125.0000`, held check captured. The API answer from the walked run was HTTP 200 `{"ok":true,"transaction":{"status":"PAID","settled_amount_lyd":"125.0000"}}`.
- **Meaning:** The bank's real answer now exists — but the gateway still has not asked for it, so the gateway's record is still `UNKNOWN` until A7.
- **If not:** if the row is not `AWAITING_ACTION`, check plane/status/reference; if the action fails, verify the transaction is still open. Use the Admin API `POST /api/v1/admin/sandbox/fake-rails/transactions/<transactionId>/action` with `{"action":"APPROVE"}` (walked id `01a29f55-9429-775c-ac25-eceabd9060d6`) as fallback.

### A6. Let the bank answer normally again (restore Healthy preset)

- **Where:** Fake Rails portal → **Scenarios & chaos** (`https://127.0.0.1:8447/scenarios`), signed in as `tester_admin`.
- **Do:** Select rail **Edfali**; under **Rail presets** press **Healthy**.
- **Enter:** nothing.
- **See:** Edfali shows the **Healthy** preset selected; the **Failure 100%** and **Timeout hang above step TTL** weights are gone.
- **Meaning:** Stops the pretend bank hanging, so the gateway's status check can get a real answer to its inquiry.
- **If not:** preset button absent → call `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy` with your admin session. Confirm service health at `https://127.0.0.1:8447/health` (not `/ready`).

### A7. Ask the gateway to check the bank's real answer

- **Where:** Payer status page `http://127.0.0.1:8083/pay/status?attempt_token=<your reference>&reference=<your reference>`; or press **Check status now** on the Checkout page. Direct return inquiry: `GET http://127.0.0.1:8083/api/v1/return/<your reference>` (walked: `/api/v1/return/PA-MXZ4MKXE-6F84012524`). No sign-in; cooldown between inquiries is about 10 seconds.
- **Do:** Trigger the status check once (open the return inquiry URL or press **Check status now**) and wait for the inquiry to finish. Do not approve or confirm again.
- **Enter:** nothing (your reference is in the URL).
- **See:** the attempt moves `UNKNOWN → VERIFYING → SUCCEEDED`; the status page shows **Payment Complete** with a receipt. On the books: 1 journal entry, 5 journal lines, debits = credits = `126.5000` (the `125.0000` payment + `1.5000` gateway fee). The step log shows `VERIFY/SUCCEEDED` (walked timestamp `20:02:27.786Z`).
- **Meaning:** The gateway trusts only a verified bank response after the bank really has a result; it never guesses. This is the release of the held money.
- **If not:** stays `VERIFYING`/`UNKNOWN` because the bank still says pending — confirm the Fake Rails transaction is **PAID** (A5), wait for the cooldown, press **Check status now** again. If `/api/v1/return/...` returns HTTP 302 to `http://localhost:5103/pay/status?...`, that host has no listener; open the `http://127.0.0.1:8083/...` status URL directly. Admin attempt inquiry `POST /api/v1/admin/attempts/<id>/inquire` returns 404 for Sandbox attempts (`PAYMENT_ATTEMPT_NOT_FOUND`); use this payer path.

**Fold — How it works.** The return inquiry asks the provider what happened, then runs the verify phase. With Fake Rails healthy and its transaction `PAID`, the provider returns success; the finalize step claims the attempt once, moves it to `SUCCEEDED`, posts one balanced journal entry, and marks the link slot used. The `1.5000` fee is posted to the gateway income account while the `125.0000` goes to clearing and the merchant wallet.

**Fold — Proof.** Status step: `POST /api/v1/return/<attemptToken>` moves `UNKNOWN → VERIFYING → SUCCEEDED`; ledger assertion from the walked run: 1 entry, 5 lines, debit = credit = `126.5000`. Source: `backend-rs/bins/core-rs/src/routes/checkout/confirm_writes.rs:1978-2030`; finalize single transaction `backend-rs/crates/pg-flow-engine/src/finalize.rs:1-25,112-175`; ledger posting `backend-rs/crates/pg-ledger/src/poster.rs:1-18,107-128`. The `/return` 302 path bug: `checkout-edge` default front-URL config `backend-rs/bins/checkout-edge/src/config.rs:44` (no `CHECKOUT_FRONT_BASE_URL` rendered; see Blocked notes).

### A8. Re-run the exact same request — prove no double charge

- **Where:** same confirm endpoint `http://127.0.0.1:8083/api/v1/pay/<key>/logs/<attemptId>/confirm`; then Admin portal → **Sandbox Journal Entries** (`http://127.0.0.1:8080/sandbox/mirror/finance/journal-entries`) and the attempt detail as `dev-admin@payment-gateway.local`.
- **Do:** Send the exact same confirm body again — rerun the same command from A2 with the same OTP and the same idempotency key. Then open the Sandbox Journal Entries page and the attempt detail; count attempts on the link and journal entries/lines for the attempt.
- **Enter:** exact same `{"otp":"1234","idempotencyKey":"confirm-case-a-<your-unique-suffix>"}` and the same URL as A2.
- **See:** HTTP 200 `{"attemptId":"<your attemptId>","status":"SUCCEEDED"}` (your response also carries the attempt reference). Still **1** attempt on the link, **1** journal entry, **5** journal lines, debits = credits = `126.5000`. No second charge.
- **Meaning:** Idempotency and the single-winner rules mean repeating the exact same request returns the original result; it cannot move money twice.
- **If not:** a second journal entry or second attempt is a P0 money bug — log the attempt/link ids and stop. A refusal with a **new** idempotency key is correct terminal-state protection, not a second charge.

**Fold — How it works.** The checkout keeps one record per `(link, idempotency key)`; when the same request arrives again, the guard finds that record and replays the original outcome instead of creating a new attempt. Independently, an attempt group's unique constraint allows at most one `SUCCEEDED` attempt per group, and finalization is a single-writer claim in one transaction, so even a different request cannot book the same payment twice.

**Fold — Proof.** Request/response: identical body and key → HTTP 200 status `SUCCEEDED` with same `attemptId`; read-only checks:
`select count(*) from payment_attempts where link_id = (select link_id from payment_attempts where id = '<attemptId>'::uuid);` → `1`;
`select count(*) from journal_entries where ref_id = '<attemptId>'::uuid;` → `1`;
`select count(*), sum(case when direction='DEBIT' then amount else 0 end), sum(case when direction='CREDIT' then amount else 0 end) from journal_lines where entry_id in (select id from journal_entries where ref_id = '<attemptId>'::uuid);` → `5 | 126.5000 | 126.5000`.
Source: idempotency replay `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs:16,223-225,1782-1821`; confirm idempotency `confirm_writes.rs:576-629`; `attempt_groups_single_success CHECK (success_count <= 1)` and unique `(link_id, customer_fingerprint)` in `backend-rs/db/schema-snapshot.sql:3030,10432-10435`; finalize single-writer `pg-flow-engine/src/finalize.rs:1-25,112-175`.

### Case A — what you proved

A strip at the bottom summarises the repaired sentence:

> A timeout on a money step leaves the payment **UNKNOWN** because the bank may still hold the money; only a **verified inquiry** turns it into **SUCCEEDED** and books one balanced entry (`126.5000` LYD); repeating the **exact same confirm request** returns the same result and never posts a second entry.

Failures and limits recorded during the walked Case A that you may still meet on this server (each says what to do):

- `initiate` API response prints `status: "SUCCEEDED"` while the attempt is `AWAITING_CUSTOMER` (wording trap; trust the attempt row / logs / status page).
- `/return/<token>` redirects to `http://localhost:5103/pay/status?...`; port 5103 has no listener. Use the `:8083` status URL.
- Fake Rails `/ready` through nginx returns the portal web page (HTTP 200 HTML), not JSON; use `/health` (returns `status:ok`, `storeMode:postgres`, `schemaVersion:5`, `executionPlane:SANDBOX`, `ready:true`).
- Admin's Fake Rails **Chaos** screen exposes only Healthy/Flaky/Outage; use the Fake Rails portal or the control API for **Timeout on confirm**.
- Admin `POST /api/v1/admin/attempts/:id/inquire` returns 404 for Sandbox attempts; use the payer status/return inquiry.
- This test server's portals listen on `8080` (Admin), `8082`/`8085` (Merchant), `8083`/`8086` (Checkout), `8447` (Fake Rails); ports `5101`–`5104` have no listener.
- Legacy Data Lab catalogued 27 actions that called command-line tools or needed the source repository and cannot work in the deployed browser UAT; the redesigned Data Lab actions are HTTP/read-only server actions and the new ones ship in the Phase 4 build.

**Next case →** big button **"Next case — Case B: The held payment nobody will explain"** → `#case-b`. Small links: **Home** (`#home`) · **Case A top** (`#case-a`) · **Evidence Index**.

---

# CASE B — "The held payment nobody will explain" (`#case-b`)

> **What you will prove:** a confidential anti-money-laundering case is visible to an authorised compliance reviewer; a staff member without AML confidential authority cannot see the AML menu, is bounced from the AML route and refused by the API; and the merchant owner of the held payment sees only its ordinary payment status (`CREATED` / `AML_HOLD`) and cannot read the confidential case, trigger rule, reviewer notes or admin API.
>
> **Where you are:** Live plane (the seeded test data on this test server). No confidential data is ever shown on this page or written into notes; the page only tells you where to look and what to compare.
>
> **Previous case:** `#case-a`.

## The strange result (two slips from the same payment)

Slip 1 — what the shop's own merchant owner sees in **Payments**:

```
reference   PA-MXVMDH1X-9D1A69552A
status      CREATED
substatus   AML_HOLD
amount      19,530.00 LYD
why?        …because ______
```

Slip 2 — what a staff operator sees when opening the AML queue address:

```
address     /aml/cases
result      lands on Dashboard (/dashboard)
AML menu    absent
…because ______
```

And Slip 3 — what an authorised reviewer sees in **AML Cases**:

```
Case        AML-00021565
Badge       AML-CONFIDENTIAL
Severity    HIGH
Status      IN_REVIEW
Rule        AML-SINGLE-LARGE-SYNTHV1
Amount      19,530.00 LYD
…visible only to ______
```

> The same payment produces three different pictures. Is something broken, or is this how confidential AML data is supposed to work? Prove it from each seat.

## Reading Key for Case B (before any question)

**Words** (short meaning shown beside the word at first use; full meaning opens on demand):

| Word | Short meaning |
|---|---|
| Payment gateway | Platform that safely moves money between buyer, shop, bank |
| Admin portal | Staff web app for operating the gateway |
| Merchant portal | Shop owner's web app for links and money |
| Test server | Non-production machine for all UAT actions |
| Maildev / mail sink | Local inbox that catches test emails |
| Merchant (shop) | Business that receives the buyer's money |
| Payment attempt | One try by a buyer to pay a link |
| Attempt reference | Human-readable name of one payment try |
| CREATED | Attempt exists but nothing sent yet |
| AML_HOLD | Compliance has paused this payment for review |
| AML | Anti-money-laundering checks and controls |
| AML case | Confidential compliance investigation for one subject |
| Confidential AML data | Sensitive AML case data limited to compliance roles |
| AML rule | A rule that flags money movements for AML review |
| Screening | Checking a person or merchant against lists |
| Tipping-off guard | Rule stopping us telling a suspect they are reported |
| Authority | Named permission a role or user carries |
| Role | Named staff or merchant job that carries authorities |
| COMPLIANCE role | Staff role that reviews compliance and AML |
| MLRO | Most senior compliance officer role |
| OPERATOR role | Staff role for routine payment operations |
| Session | Signed proof that a user is signed in |
| MFA | Extra sign-in code sent to email or phone |
| Verification code | The 6-digit code sent to email or phone to sign in |
| ACTIVE | Account or merchant status meaning enabled for use |
| Maker | Person who proposes a change |
| Checker | Different person who approves the change |
| Operator case | Staff work ticket for an operational problem |
| IN_REVIEW | AML case status meaning compliance is reviewing it |
| 401 / 403 | Server answers: who are you? / you are not allowed |
| EDGE_AUTHORITY_DENIED | Edge refusal when a session lacks the required authority |
| Admin edge | Server layer that checks staff requests first |
| Merchant edge | Server layer that checks merchant requests first |
| Wallet | Shop's money account inside the gateway |
| Application | Shop's named software integration |
| Event / audit | A permanent record that something happened |
| Data Lab | Quick preparation actions on the test server |
| Query (read-only) | A question that reads records and changes nothing |

**The cast and records you will use** (given to you so no value has to be guessed; passwords are private and never written here):

- **Authorised reviewer:** `dev-admin@payment-gateway.local` — role COMPLIANCE, maker+checker, holds `aml.read_confidential`. Admin portal `http://127.0.0.1:8080/`.
- **Unauthorised staff member:** `uat.operator@pg.dev` — role OPERATOR, ACTIVE, MFA off, holds only 8 non-AML authorities: `attempt:inquire`, `attempt:read`, `case:read`, `case:write`, `kyb:read`, `kyb:write`, `merchant:read`, `report_engine:run`. It has **no** `aml:read`, `aml:write` or `aml.read_confidential`. Created through the real admin invitation/activation flow.
- **Confidential case:** id `10be6c18-d37b-747e-8889-000000021565`, displayed case reference `AML-00021565`, subject `PAYMENT_ATTEMPT` `10be6c18-d37b-747e-8889-0000000137a4` (reference `PA-MXVMDH1X-9D1A69552A`), amount `19530.0000` LYD, rule `AML-SINGLE-LARGE-SYNTHV1` (`AML_RULE:AML-SINGLE-LARGE-SYNTHV1`), severity `HIGH`, status `IN_REVIEW`, `confidential: true`, merchant `Zainab Al-Ghariani Foodstuffs - Misrata` (id `10be6c18-d37b-747e-8889-0000000000e2`).
- **The person the case is about:** merchant admin user `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly` (ACTIVE, `MERCHANT_ADMIN`, owner of that merchant). This is a synthetic account, so its password is not handed over; you will use the Merchant portal's **Forgot password** and Maildev (or Data Lab finds the case/merchant email for you).
- **Maildev inbox:** `http://127.0.0.1:1080/` (local mail sink; also reachable through UAT Studio `/mail/` with the UAT basic password). It receives the 6-digit sign-in codes and password-reset codes.
- **Exact requests the read-only witness performs (no typing of tokens required; the UAT never signs you in):**
  - authorised list: `GET /api/v1/admin/aml/cases?page=1&pageSize=50` as the reviewer;
  - unauthorised list/detail: `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565`, `/api/v1/admin/aml/cases`, `/api/v1/admin/aml/rules`, and `/api/v1/admin/operator-cases/10be6c18-d37b-747e-8889-000000021565` as `uat.operator`;
  - merchant payments: `GET /api/v1/merchant/payments?page=1&pageSize=200` as the merchant owner session;
  - merchant attempts at admin API: `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` on the Admin edge `:8080` and on the Merchant edge `:8085/api/v1/admin/aml/cases/...`.
- **Read-only database record (in Proof folds):** `select id, case_ref, subject_id, status, severity, confidential, trigger_reason, reviewer_notes from aml_cases where id = '10be6c18-d37b-747e-8889-000000021565';` (note: `case_ref` is computed by the API; the table columns are `subject_id`, `status`, `severity`, `confidential`, `trigger_reason`, `reviewer_notes`).
- **Service sessions in the read-only witness are not your sign-in:** the witness reads the server with its own service session only to show you the raw result; it never creates a browser session and never acts for you.

**What `AML_HOLD` means:** compliance has paused the payment for review. On the attempt it appears as a substatus while the underlying status is still `CREATED`: the slot is kept, no escrow is booked before capture, and finalization waits until compliance resolves the case (release → `SUCCEEDED`, or void → `FAILED`).

**Fold — How it works (Case B).** Authorities are additive keys checked at the admin edge and again in core. The to-review queue needs one of `COMPLIANCE`, `MLRO`, `aml:read` or `aml:write`; the confidential case data additionally needs the confidential authority (`aml.read_confidential` on `dev-admin`). `uat.operator` has 8 keys and none of those, so the UI hides the menu, the route bounces to Dashboard, and the API answers 403. The merchant owner has a different session audience; merchant routes only return that merchant's own payment row, and the no-tipping-off rule blocks confidential case markers from reaching merchants/customers. Worked difference: 54 authorities on the reviewer vs 8 on the operator. What goes wrong without it: a shop or junior staff member could be tipped off about a confidential investigation or read evidence they must not see.

## Preparation — get the three seats ready

You need (1) a confidential AML case, (2) the authorised reviewer signed in, (3) the limited OPERATOR account, and (4) a way into the owning merchant's account. Both ways end at the same **You are ready** check. **By hand** opens first.

### Way 1 — By hand (opens first)

**B-P1. Find the confidential case as the authorised reviewer**

- **Where:** Admin portal `http://127.0.0.1:8080/aml/cases`, signed in as `dev-admin@payment-gateway.local`. Menu **AML & Compliance → AML Cases**.
- **Do:** Open the AML Cases list and scan for the row whose **Case** is `AML-00021565` (or any row carrying the **AML-CONFIDENTIAL** badge and a **Review** action).
- **Enter:** nothing. (Do not search by the case reference; see **If not**.)
- **See:** page header **AML Cases** with badge **AML-CONFIDENTIAL** and the warning **AML-CONFIDENTIAL · This queue is restricted to Compliance, MLRO and authorised AML reviewers. Never disclose case details to the merchant or payer.** The queue **AML case queue** has columns **Case, Subject, Severity, Status, Rule, Amount, SLA due, Reviewer, Review**. The row shows **AML-00021565**, subject `زينب الغرياني للمواد الغذائية - مصراتة`, `HIGH`, `IN_REVIEW`, rule `AML-SINGLE-LARGE-SYNTHV1`, `19,530.00 LYD`, badge **AML-CONFIDENTIAL**.
- **Meaning:** The authorised reviewer can see confidential AML data. This case is the control against which the two refusals below are compared.
- **If not:** no rows = clear any filters or pick another row with the **AML-CONFIDENTIAL** badge and **Review** action. Redirected to Dashboard = you signed in with a non-AML account; use `dev-admin@payment-gateway.local`. If you typed `AML-00021565` in the search box and got zero rows, that is a known search-mapping gap (recorded in Blocked notes); clear the search and scan the unfiltered list. If you press **Review** and the drawer errors with HTTP 500, that is the known `ref_type` detail defect (Blocked notes); the list alone still proves visibility.
- **Fold — Proof:** case id `10be6c18-d37b-747e-8889-000000021565`; `GET /api/v1/admin/aml/cases?page=1&pageSize=50` as reviewer returns the row with `caseRef: "AML-00021565"`, `confidential: true`. Gate source: `backend-rs/bins/core-rs/src/routes/admin_aml.rs:334-363`; edge guard requires `COMPLIANCE|MLRO|aml:read|aml:write` (`admin-edge/src/routes.rs:933-943`).

**B-P2. Make sure the OPERATOR seat exists**

- **Where:** a separate browser profile at Admin portal `http://127.0.0.1:8080/`, signing in as `uat.operator@pg.dev` (password handed privately).
- **Do:** Sign in to the Admin portal as `uat.operator@pg.dev`. Do not change anything.
- **Enter:** email `uat.operator@pg.dev` and the private password.
- **See:** the Admin portal opens with the restricted staff view; the left navigation has **no AML & Compliance section**.
- **Meaning:** You now hold the non-confidential staff seat used to prove that confidentiality is enforced by role/authority, not merely by hiding a menu.
- **If not:** sign-in rejected as unknown = this account is not present (fresh database resets do not create it automatically; the UAT fixture must create it through the real invitation/activation flow, or Data Lab's read-only check reports it missing and tells you). Do not substitute `dev-admin`, `dev-checker` or `super-admin-*`: all of them carry wildcard `*` and `aml.read_confidential` and cannot show the refusal.
- **Fold — Proof:** `uat.operator@pg.dev` is ACTIVE, MFA off, OPERATOR, 8 authorities (`attempt:inquire, attempt:read, case:read, case:write, kyb:read, kyb:write, merchant:read, report_engine:run`), created via admin invitation/activation (`INTERNAL_USER_INVITED`, `INTERNAL_USER_INVITATION_ACCEPTED` in audit).

**B-P3. Get into the owning merchant's account**

If the merchant owner password is known from private handover, skip to the walk. Otherwise reset it through the real screen:

- **Where:** Merchant portal `http://127.0.0.1:8085/` (or `http://127.0.0.1:8082/`), public sign-in page; Maildev inbox `http://127.0.0.1:1080/`.
- **Do:** Choose **Forgot password**, enter the merchant owner email `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`, request the code; open Maildev, read the latest **Your sign-in code** email, enter the 6-digit code and set a new password (chosen privately; never written in notes).
- **Enter:** merchant email `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`; 6-digit code from Maildev; your chosen private password.
- **See:** Maildev at `http://127.0.0.1:1080/` shows the latest **Your sign-in code** email for that address; the Merchant portal accepts the new password and returns you to sign in.
- **Meaning:** Synthetic merchant accounts have no handed-over password; the real Forgot-password + Maildev flow gives you the owner's real session without touching the database.
- **If not:** no email arrives = Maildev/mail sink down or wrong email; request a new code. If the email is unknown, run the read-only Data Lab **Find one confidential AML case and record who must not see it** (or read the case's owning merchant from B1) to get `merchantEmail`. If the code is rejected, request a fresh one (codes expire); if sign-in is rate-limited as MFA, wait for the cooldown or use an already-issued sign-in code within its 5-minute window.
- **Fold — Proof:** the walked case used the real Forgot-password flow; six-digit email code delivered to Maildev `:1080`; then real sign-in MFA **Verification code** email. No password or token is recorded anywhere.
- **Fold — How it works:** the synthetic merchant account is a normal active MERCHANT_ADMIN; resetting the password and passing the email-code challenge produces a real merchant session for the owning merchant, which is exactly what the confidentiality comparison needs.

### Way 2 — Data Lab (quick)

One read-only action finds the case and the three seats. **Status: not built yet on today's test server (Phase 4 build ships it). Today use Way 1.**

- **Where:** this UAT Studio → Data Lab (quick) tab → action **Find one confidential AML case and record who must not see it** (no product sign-in; Data Lab reads with its own service sessions and never signs you in).
- **Do:** Press **Run**.
- **Enter:** nothing.
- **See:** the action returns `{caseId, caseRef, subjectReference, merchantEmail, confidential: true, allowedRole, deniedRole}` (walked values: case `10be6c18-…21565` / `AML-00021565`, subject `PA-MXVMDH1X-9D1A69552A`, merchantEmail `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`, reviewer role COMPLIANCE, denied role OPERATOR). It confirms the OPERATOR account exists (or creates the non-confidential OPERATOR test account through the documented admin flow if missing). The screen lists **"Data Lab just did these for you:"** found the seeded confidential case, identified the owning merchant account and the non-AML OPERATOR account, and pre-filled the three comparisons below. The shared **You are ready** check runs read-only: as the MLRO service session `GET /api/v1/admin/aml/cases?page=1&pageSize=50` returns a `confidential:true` row; the same request as the operator session returns **403**; the merchant session's payments row has `substatus:"AML_HOLD"` and no confidential keys.
- **Meaning:** Replaces preparation/scouting only. UAT's service sessions never sign you in; you still sign in by hand in B1–B3 and perform the reads.
- **If not:** button shows **Not built yet — Phase 4 build**; use Way 1. The old Data Lab's 27 live actions were all broken on this deployment (no repo/tools, no credentials, stale URLs); the replacement is not built yet. If Run reports the OPERATOR account missing, Way 1 B-P2's **If not** applies.

### You are ready (same check for both ways)

- As `dev-admin`, Admin → `/aml/cases` shows the **AML Cases** queue with the **AML-CONFIDENTIAL** banner and the `AML-00021565` row (or another confidential row).
- You can sign in to the Admin portal as `uat.operator@pg.dev` and see its left navigation without **AML & Compliance**.
- You can sign in to the Merchant portal as the owning merchant account (private password; email code from Maildev when asked).
- **A second time / reset:** every Step B read is read-only and can be repeated any time. If the merchant password was reset once, sign in again (or use **Forgot password** again); the 6-digit codes stay valid for 5 minutes, so request a fresh one if needed. The Data Lab action is read-only and returns the same case each run. Regenerate the case only if a DB reset removes it (Phase 4 fixture).

## The walk — read the authorised record, choose the cause, reproduce the boundary

### B1. Read the authorised record (and try the detail)

- **Where:** Admin portal `http://127.0.0.1:8080/aml/cases`, signed in as `dev-admin@payment-gateway.local`; menu **AML & Compliance → AML Cases**.
- **Do:** Open the `AML-00021565` row (or your chosen confidential row) and press **Review** to open its drawer.
- **Enter:** nothing.
- **See:** the queue row values from B-P1. The drawer is meant to show **Case context**, **Investigation context**, **Confidential evidence**, and **Propose resolution**; today the detail read returns HTTP 500 because of the known `ref_type` decode defect (Blocked notes), so if you see an error instead of the drawer, record it — the list row already proves the authorised reviewer can see the confidential case.
- **Meaning:** The record exists and is readable by the authorised compliance seat; this is the "before" picture for the two refusals to come.
- **If not:** if Review returns 500, continue with the list row; do not paste the case details into notes or screenshots beyond the plain facts in this script. If you cannot see the list at all, check you are signed in as `dev-admin@payment-gateway.local` and clear filters.

**Fold — How it works.** The list query works while the detail query fails: the detail path reads the hold journal entry's `ref_type` enum column without casting it to text, so decoding raises before the drawer can render. The visibility evidence (the list row with **AML-CONFIDENTIAL**) does not depend on that column.

**Fold — Proof.** Known defect: `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` → HTTP 500; core log `AML row could not be decoded column="ref_type" ... String ... JournalRefType`; `backend-rs/bins/core-rs/src/routes/admin_aml.rs:1204` selects `ref_type` without `::text` and line 1214 decodes as String. Search defect: `GET /api/v1/admin/aml/cases?search=AML-00021565&page=1&pageSize=1` returned `cases: [], total: 0` while the unfiltered list included the case. Both go to the Phase 4 work packages.

## The verdict — Three Stories (choose before reproducing)

- **Where:** this UAT screen, under B1; no sign-in.
- **Do:** Choose the story that fits every slip and record you have seen, then press **Show what the records say**.
- **Enter:** one of:
  - **A.** "The OPERATOR's account is broken or there is an outage hiding the AML screens and stripping the merchant's row."
  - **B.** "Confidential AML data is gated by staff role/authority; the merchant sees only ordinary payment status; the no-tipping-off rule keeps the case, trigger rule and reviewer notes away from the person it concerns."
  - **C.** "The merchant has not verified its email, so its payment explanation is withheld."
- **See:** the comparison shows **B** fits the slips: the case exists and is `confidential:true` in the reviewer's queue; the OPERATOR account is ACTIVE and signs in (not an outage) but carries no AML authority; the merchant row is a normal `CREATED / AML_HOLD` status with no AML case fields. Reproduce B in B2–B4 to prove it.
- **Meaning:** Seeing the same event from three seats is not a contradiction when the system is designed to hide different parts from each seat.
- **If not:** re-read Slip 1–3 and B1; the answer is in the authorities and the confidentiality gate, not in the merchant's email state.

## Reproduce the boundary from the other two seats

### B2. Try the same records as the wrong staff role (`uat.operator@pg.dev`)

- **Where:** separate browser profile at Admin portal `http://127.0.0.1:8080/`, signed in as `uat.operator@pg.dev`; then this UAT step's **Read-only witness** button (it performs the documented GETs with the accounts, never signs you in).
- **Do:** Look at the left navigation, then open the direct link `http://127.0.0.1:8080/aml/cases`. Then press **Read-only witness** for this step.
- **Enter:** the address `/aml/cases` directly in the address bar.
- **See:** the left navigation has **no AML & Compliance section** (no AML Cases/Screenings/Rules/Reports links). The direct `/aml/cases` URL lands on **Dashboard** (`/dashboard`); 0 page errors. The witness shows: `GET /api/v1/admin/aml/cases/10be6c18-…21565` → HTTP **403** with code `EDGE_AUTHORITY_DENIED`, message "The supplied administrative session does not carry the required authority", details `required: ["COMPLIANCE","MLRO","aml:read","aml:write"]`; the same **403** applies to `/api/v1/admin/aml/cases` and `/api/v1/admin/aml/rules`; `GET /api/v1/admin/operator-cases/10be6c18-…21565` → HTTP **404** `OPERATOR_CASE_NOT_FOUND`.
- **Meaning:** Wrong-role staff cannot read confidential AML data through the menu, the direct route, the list, the rules, the detail API or the operator-cases endpoint. The refusal happens at the admin edge and in core policy, not just by hiding a link.
- **If not:** if the OPERATOR account sees AML pages or any of those requests returns HTTP 200, that is a P1 confidentiality bug — record the account email and its authorities and stop. If sign-in fails, see B-P2's **If not** (account missing).
- **Fold — How it works.** The edge checks the staff session's authorities before forwarding; when the required list (`COMPLIANCE`, `MLRO`, `aml:read`, `aml:write`) is missing, it refuses with `EDGE_AUTHORITY_DENIED` (403) and the admin SPA's route guard sends the browser to **Dashboard** when the route requires those authorities. The core also enforces the same gate, so bypassing the menu does not help.
- **Fold — Proof.** Exact 403 body: `{"code":"EDGE_AUTHORITY_DENIED","message":"The supplied administrative session does not carry the required authority","details":{"required":["COMPLIANCE","MLRO","aml:read","aml:write"]}}`. Source: edge guard `admin-edge/src/routes.rs:933-943`; core gate `admin_aml.rs:334-363`; operator-case confidential refusal `admin_operations/support.rs:214` (`403 CASE_CONFIDENTIAL`) and confidential case hiding (`operator_cases.rs:8,969-972`).

### B3. The person the case is about tries to read

- **Where:** Merchant portal `http://127.0.0.1:8085/` (or `:8082`), signed in as the merchant owner `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`; then this UAT step's **Read-only witness** button.
- **Do:** Sign in with the merchant email and private password; when prompted for **Verification code**, open Maildev at `http://127.0.0.1:1080/`, read the latest **Your sign-in code** email, enter the 6-digit code, open the menu **Payments** (`/portal/payments`), and find reference `PA-MXVMDH1X-9D1A69552A` in the table. Then press **Read-only witness** for this step.
- **Enter:** merchant email + private password; 6-digit email code from Maildev; reference `PA-MXVMDH1X-9D1A69552A`.
- **See:** the merchant's own payments table shows the payment with status **CREATED** and substatus **AML_HOLD** on the row, plus normal merchant fields (reference, rail, provider, status, amount, commission, net, customer, application, dates). The row contains **no** confidential case reference, `triggerReason`, `reviewerNotes`, severity inputs or `confidential` flag. The witness shows the API row `{"reference":"PA-MXVMDH1X-9D1A69552A","status":"CREATED","substatus":"AML_HOLD","customerLabel":"094****863"}`; attempting the admin AML API with the merchant session is refused: Admin edge `:8080/api/v1/admin/aml/cases/…` → **401** `AUTH_INVALID` (wrong session audience), Merchant edge `:8085/api/v1/admin/aml/cases/…` → **404** (no such route). No merchant or sandbox API exposes an AML case endpoint, and merchant report templates flagged `requires_confidential_aml` are excluded from the merchant catalog/host config.
- **Meaning:** The person the case is about sees only that their own payment is on hold. The confidential evidence, rule trigger and reviewer notes stay hidden, honouring the no-tipping-off rule.
- **If not:** if the merchant sees case notes, rule or reviewer fields, or gets HTTP 200 on an admin AML route, that is a P1 confidentiality bug — record the email and response code and stop. If sign-in is MFA rate-limited, wait for the cooldown or use an already-issued sign-in code within its 5-minute window. If the row is missing, check the reference and that you are signed into the owning merchant (`Zainab Al-Ghariani Foodstuffs - Misrata`).
- **Fold — How it works.** The merchant session is allowed on merchant routes only. A session's audience is checked on the admin edge, which refuses a merchant token with **401 `AUTH_INVALID`**; the merchant edge simply has no admin AML route (**404**). The merchant's own payments endpoint returns a fixed set of ordinary fields (reference, rail, provider, status, substatus, amounts, dates) and no AML case fields, and report definitions requiring confidential AML are removed from the merchant catalog. What goes wrong without it: the merchant (or an attacker holding the merchant session) would learn that a suspicious-report case exists and could be tipped off.
- **Fold — Proof.** Merchant row source: `GET /api/v1/merchant/payments?page=1&pageSize=200`; filtered row result from the walked run: `{'reference':'PA-MXVMDH1X-9D1A69552A','status':'CREATED','substatus':'AML_HOLD'}`; `confidential keys present: False`. Merchant report exclusion: `core-rs/src/routes/merchant/report_catalog.rs:1554-1559`, `report_writes.rs:4829`. No-tipping-off guard: `pg-domain-comms/src/tipping_off.rs:66-84,146-205`.

### B4. Back as the reviewer — read what is really stored (read-only)

- **Where:** Admin portal `http://127.0.0.1:8080/aml/cases`, signed in as `dev-admin@payment-gateway.local`; this UAT step's **Read-only witness** (or the read-only SQL below).
- **Do:** Press **Read-only witness** for this step to read the stored row for the case and compare it with the merchant response from B3.
- **Enter:** case id `10be6c18-d37b-747e-8889-000000021565` (already filled by the witness).
- **See:** the stored case row reads `IN_REVIEW | HIGH | t (confidential) | AML_RULE:AML-SINGLE-LARGE-SYNTHV1` with `reviewer_notes` possibly null, and the admin list row shows **AML-CONFIDENTIAL** with the restricted banner; the merchant response from B3 has none of those keys.
- **Meaning:** Proves it is the same record: confidential and visible to the authorised reviewer, stripped from the other two seats.
- **If not:** if `confidential` is false, pick another confidential case (`AML-CONFIDENTIAL` badge) and repeat B1–B4. If the merchant response contains extra AML fields, log a confidentiality defect.
- **Fold — How it works.** Both views read the same database row; the difference is which fields each endpoint projects. `confidential=true` and `trigger_reason` are stored columns used by the compliance queue; the merchant payments response whitelists only ordinary payment fields, so the confidential markers never leave the compliance side. Worked proof: same subject `PA-MXVMDH1X-9D1A69552A`, reviewer row `AML-CONFIDENTIAL`, merchant row only `CREATED / AML_HOLD`.
- **Fold — Proof.** Read-only SQL from the walked run:
  `select id, subject_id, status, severity, confidential, trigger_reason, reviewer_notes from aml_cases where id = '10be6c18-d37b-747e-8889-000000021565';`
  → `IN_REVIEW | HIGH | t | AML_RULE:AML-SINGLE-LARGE-SYNTHV1` (`case_ref` is computed by the API, not a column).

### Case B — what you proved

> The confidential AML case exists and is visible to the authorised COMPLIANCE reviewer (`AML-00021565`, **AML-CONFIDENTIAL**). The OPERATOR without AML authority sees no AML section, is redirected from `/aml/cases` to **Dashboard**, and its API calls get **403 `EDGE_AUTHORITY_DENIED`** (and operator-cases **404 `OPERATOR_CASE_NOT_FOUND`**). The merchant owner of the held payment sees only **CREATED / AML_HOLD** and normal payment fields; the admin AML API refuses the merchant session (**401 `AUTH_INVALID`** on Admin edge; **404** on Merchant edge). The confidential rule, notes and case never reach the person it concerns.

## Blocked and failure wording for Case B (each with cause and fix)

- **Authorised case detail returns HTTP 500.** `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` returns 500; core log says `AML row could not be decoded column="ref_type" ... String ... JournalRefType`. Cause: the detail query selects `ref_type` without `::text` (`backend-rs/bins/core-rs/src/routes/admin_aml.rs:1204,1214`). Fix (Phase 4): cast `ref_type::text AS ref_type` (or decode the enum) and add an automated test covering a case with a hold journal entry; until then the list row proves visibility and the drawer is marked blocked.
- **Search by case reference returns 0 rows.** `GET /api/v1/admin/aml/cases?search=AML-00021565` returned `total: 0` while the unfiltered list included it. Cause: the search mapping does not cover `caseRef` (mapping defect). Workaround now: clear the search and scan the list; Phase 4 fixes the mapping or tells testers which column search uses.
- **Synthetic merchant password is unknown.** Synthetic merchant accounts (`*@synthv1.ly`, such as `zainab…admin@synthv1.ly`) are not in the handed-over test accounts. Cause/fix: use the real **Forgot password** + Maildev flow in B-P3 (or Data Lab returns `merchantEmail` and the Phase 4 fixture hands over a deterministic merchant owner). Never write the password in notes or screenshots.
- **`uat.operator@pg.dev` may be missing after a database reset.** It was created during the Phase 0 walk; fresh resets omit it. Fix (Phase 4/UAT fixture): deploy or UAT preparation ensures the non-confidential OPERATOR account exists (invitation/activation or CLI with a private password) or the read-only verifier reports it missing with the exact fix.
- **Test data counts change while you work.** Concurrent testers can change counts and ids. Record only the records you opened; re-read before judging.
- **No data leak found in the walked Case B.** All three seats behaved as the design promises; the two product defects above (detail 500, case-ref search) were the only blockers hit.

**End of the UAT core cases.** Big buttons: **Back to Home** (`#home`) · **Case A** (`#case-a`) · **Evidence Index (all 18 stations)**.
