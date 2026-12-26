# Screen 01 — Home: The bare rail (`/`)

**Purpose:** before the tester chooses anything, home teaches what a payment gateway does, who
takes part and through which app, the six promises the system must keep, all 18 areas in plain
words and how they connect, where to start, and how to jump anywhere. It is one wall, not a list
or card grid. Where you are, what is missing and one primary start action are visible in the first
screenful at 1440 px and 390 px.

## Exact on-screen text

### Hero (above the wall)

- Eyebrow: `THE PART WALL`
- H1: `Grow the Machine — The Part Wall`
- Lead: `Start with three things: a shop, a payment gateway and a bank. Every part on this wall was added when something hurt. You will name the missing part, then find it in the real running system.`
- Primary button: `Start here: Case A — the bank goes quiet`
- Secondary buttons: `Then Case B — the confidential file` · `Open A13 — vault & backups`
- Legend (one short line each):
  - `Solid plaque: a part that exists and does its job.`
  - `Dashed outline with a red tag: a part still missing, tagged with the pain it prevents.`
  - `Brass pin: you are here. The wall never rubs anything out.`
  - `Nothing is locked. The order is reading order only.`

### Section 1 — One everyday payment on the bare rail

Heading: **One everyday payment on the bare rail**

Body (exact; terms auto-glossed):

> Omar runs a hardware shop — a merchant. He wants 37.500 LYD for a desk lamp, so in his Merchant portal he creates a payment link for 37.500 LYD. The link has a public link key, and belongs to his application and his wallet.
>
> Nadia, the buyer, opens the link in the Checkout portal. She sees Omar's shop name, 37.500 LYD and the rails he offers — say Edfali, a provider family. On this test server the bank on the other side is played by Fake Rails, our local pretend bank; no real money moves.
>
> Nadia picks Edfali and types her mobile number. The payment gateway's guard pipeline checks the link, the shop, the wallet, screening lists and velocity limits. It creates one payment attempt with a human attempt reference like PA-…, and the attempt waits in AWAITING_CUSTOMER. The bank sends Nadia an OTP; she types it. The attempt moves to VERIFYING while the gateway asks the bank whether the payment settled.
>
> The payment gateway talks to the bank with a flow: one step sends the request (SUBMIT), another waits for the answer under a step timeout. Fake Rails answers PAID.
>
> The gateway books the result: the attempt becomes SUCCEEDED. It writes one journal entry made of journal lines in the double-entry ledger, where every debit has an equal credit. Omar's wallet grows by the amount minus the commission.
>
> Nadia sees Payment Complete. Omar sees the payment in his Merchant portal and the money in his wallet. Staff see the attempt in the Admin portal. The bank's record shows PAID in the Fake Rails portal.
>
> That is the whole machine. Everything else on the wall exists to make one of those steps safe, true or repeatable.

Under the story, three small labels: `Shop` · `Payment Gateway` · `Bank` with the one-line rail diagram `Shop → Payment Gateway → Bank`.

Fold: **How it works**

> The shop never stores card or bank secrets; the bank never sees the shop's ledger. The gateway keeps one shared record of each try (so two tries cannot both win), one shared book of money (so every dinar balances), and one shared script for each bank (so changing a bank is configuration, not new code). Without the middle, a shop and a bank can disagree and nobody can prove which is right. Worked number from Case A: a 125.0000 LYD payment with a 1.5000 gateway fee posts 126.5000 on the debit side and 126.5000 on the credit side — equal to the last decimal place.

Fold: **Proof**

> Link: `payment_links` (key, amount, state). Attempt: `payment_attempts` (UUID id, reference like `PA-…`, status). Bank calls: `gateway_wire_logs`, `attempt_step_logs`. Books: `journal_entries` + `journal_lines` (`NUMERIC(18,4)`, append-only). Checkout routes: `GET /api/v1/pay/:linkKey`, `POST /api/v1/pay/:linkKey/initiate`, `POST /api/v1/pay/:linkKey/logs/:attemptId/confirm`. Source: `backend-rs/bins/core-rs/src/routes/checkout/{service,initiate_writes,confirm_writes}.rs`; guard: `backend-rs/crates/pg-guard/src/pipeline.rs:1-45`; books: `backend-rs/crates/pg-ledger/src/poster.rs:1-18,107-128`.

### Section 2 — Who stands where

Heading: **Who stands where**

Exact table rows (Who · Window · What they see / how they sign in):

| Who | Window | What they see / how they sign in |
|---|---|---|
| Buyer | Checkout portal — `http://127.0.0.1:8083/` (LAN alias `:8086`) | Public, no sign-in. Sees the link, amount, rails, OTP step and status page; never internal secrets. |
| Merchant | Merchant portal — `http://127.0.0.1:8085/` (public alias `:8082`) | Signs in with Email and Password; email sign-in code only when asked. Sees links, wallets, applications, payments, cash-outs, disputes, reports and developer settings. |
| Provider | On this test server: Fake Rails portal — `https://127.0.0.1:8447/` | Tester signs in with Username and Password (accept the internal test certificate). Sees providers, transactions, accounts, scenarios and webhooks. |
| Staff | Admin portal — `http://127.0.0.1:8080/` | Signs in with Email or phone and Password. Roles: GATEWAY_ADMIN, SECURITY_ADMIN, FINANCE, COMPLIANCE, MLRO, OPERATOR, SUPPORT — each carries named authorities. |
| The reader | UAT Studio (this wall) | Opens pages, folds, definitions and read-only checks; Data Lab can prepare test data only. Never signs the tester in. |
| Behind the scenes | core service, admin edge, merchant edge, checkout edge, background workers, object vault, backup daemon, Maildev / mail sink (`http://127.0.0.1:1080/`) | The core enforces every rule; the three edges check their own audience first; workers retry and finish work outside requests; Maildev catches test emails in memory. |

Short paragraph under the table:

> Two copies of the machine exist: the Live plane (real-product test data) and the Sandbox plane (a separate core and database for safe practice; link keys begin `sbx_`). Rows never mix. This test server is a testing server: even Live uses emulated providers, and no real money moves.

### Section 3 — The six promises on the wall

Heading: **Six promises the machine keeps**

Exact blocks (each: promise · pain tag · parts with link):

1. **Never charge a buyer twice for the same request.** — Pain: `charged twice`. Parts: idempotency key, attempt group, single-winner finalize. Link: `Open Signal lamps & turnstile` → `/areas/A05`.
2. **Never say “paid” when we do not know.** — Pain: `lied to the buyer`, `lost money`. Part: the UNKNOWN lamp and an honest inquiry. Link: `Open Signal lamps & turnstile` → `/areas/A05`.
3. **Every dinar in the books equals every dinar out.** — Pain: `the books don't add up`. Part: Twin books & balance beam. Link: `Open Twin books & balance beam` → `/areas/A06`.
4. **A secret stays with the people allowed to see it.** — Pain: `leaked report`, `tipped off the suspect`. Part: Red confidential room & one-way mirror. Link: `Open Red confidential room & one-way mirror` → `/areas/A09`.
5. **A dangerous change needs two different people, and leaves a mark forever.** — Pain: `one person drained the till`, `no proof who did it`. Parts: Two-key lock & ink strip. Link: `Open Two-key lock & ink strip` → `/areas/A08`.
6. **Nothing important is lost, forgotten or left lying at 3 a.m.** — Pain: `evidence lost`, `nobody noticed`. Parts: Fireproof vault & time machine; Night watchman's alarm board. Links: `Open Fireproof vault & time machine` → `/areas/A13`; `Open Night watchman's alarm board` → `/areas/A11`.

### Section 4 — What hangs on the wall: all 18 outlines are open

Heading: **What hangs on the wall — all 18 outlines are open**
Intro: `This wall is one picture: the bare rail is the ordinary shop → payment gateway → bank path before parts are added; a solid plaque is a part that exists; a dashed outline with a red tag is a missing part and its pain; the brass pin marks your place; the red room is the confidential AML room behind its one-way mirror; and the time machine is the backup and restore machinery under the floor. Each outline below is a link. Opening it fills the outline solid and moves the brass pin. Nothing is locked; a senior engineer can open any outline first.`

Four bands, exact cards (red tag · title · one plain sentence; each card is an `<article
data-wall-area="Axx" data-card-state="solid|outline">` whose title is an `<a href="/areas/Axx">`
and whose description is a sibling `<p>` with term chips rendered outside the anchor — a term chip
is never nested inside an `<a>`; solid/dashed card state and the red tag follow the legend):

**On the rail**
- `A02` **Switchboard & recipe cards** — Red tag: “A buyer sees no way to pay — or the gateway talks to a bank in the wrong language.” — The catalog of gateways, rails, routes and bank conversation recipes, plus the provider policy guard. → `/areas/A02`
- `A04` **Pay counter** — Red tag: “The buyer has no counter to pay at.” — The public checkout page, payment links, POS terminals and the buyer's pay steps. → `/areas/A04`
- `A05` **Signal lamps & turnstile** — Red tag: “The bank goes quiet. Did the buyer pay? And a blind retry could charge twice.” — The fourteen payment states, honest UNKNOWN, legal moves and recovery. → `/areas/A05`
- `A12` **Rehearsal stage & fault levers** — Red tag: “Testing against real banks costs real money, and real banks never fail on command.” — Fake Rails with 20 pretend banks, fault presets, and the separate Sandbox practice plane. → `/areas/A12`
- `A17` **Four windows** — Red tag: “Four different audiences on one machine — and no window for each, or four windows that disagree.” — The Admin, Merchant, Checkout and Fake Rails portals built from one shared design system. → `/areas/A17`

**Under the floor**
- `A01` **Engine block & status board** — Red tag: “It starts on the wrong ground, or nobody knows what is actually running.” — The runtime boot checks, the service topology and the deploy engine that builds and verifies the host. → `/areas/A01`
- `A06` **Twin books & balance beam** — Red tag: “Money moved, but the books do not add up or someone rounded a number.” — Double-entry ledger with exact decimals, shards, checkpoints, invariants and an append-only history. → `/areas/A06`
- `A13` **Fireproof vault & time machine** — Red tag: “Evidence files are lost or leak — or the database dies with no way back.” — Encrypted file vault with locks and holds, plus encrypted backups proven by restore drills. → `/areas/A13`
- `A15` **Badge rack, locks & sealed envelopes** — Red tag: “The wrong person gets in — or a stolen password or token opens the door.” — Staff roles and authorities, signed sessions, extra sign-in codes, API tokens and secret sealing. → `/areas/A15`
- `A16` **Post office** — Red tag: “Sign-in codes and payment notices never arrive — or outbound webhooks knock on the wrong door.” — Email and SMS delivery, message templates, the local inbox, and signed merchant callbacks. → `/areas/A16`

**The back office**
- `A03` **Front desk & ID check** — Red tag: “A stranger starts collecting money before proving who they are — or an infected document gets through.” — Merchant sign-up, join requests, business documents, virus scanning and beneficial owners. → `/areas/A03`
- `A07` **Payout hatch, return chute & matching desk** — Red tag: “The shop cannot get its money out, the buyer cannot get a refund, and the bank's statement disagrees with our records.” — Cash-outs, refunds, chargeback disputes and bank-statement matching. → `/areas/A07`
- `A08` **Two-key lock & ink strip** — Red tag: “One person alone can drain the till or change a rule — and later nobody can prove who did it.” — Maker-checker approvals over 33 subjects and an append-only audit trail anchored daily. → `/areas/A08`
- `A09` **Red confidential room & one-way mirror** — Red tag: “Dirty money slips through — or we tell the suspect they are watched — or the confidential file leaks to the wrong colleague or the shop.” — Screening, AML rules and holds, confidential cases, and the rule that stops us tipping off a suspect. → `/areas/A09`
- `A10` **Printing press with a read-only guard** — Red tag: “The regulator asks for numbers — and a report queries too far or files a provisional return as final.” — Read-only report engine, browser-printed reports, regulatory drafts and the confirmation gate before filing. → `/areas/A10`
- `A11` **Night watchman's alarm board** — Red tag: “At 3 a.m. a helper stops, a backup fails, a payment hangs — and nobody notices until the morning.” — Typed operator cases, timed SLAs, a 60-second platform monitor and escalation deadlines. → `/areas/A11`

**The workbench**
- `A14` **Dials, switches & sync rail** — Red tag: “Changing one switch needs a midnight redeploy, and the practice copy drifts away from Live.” — Runtime configuration, feature flags, worker controls, policies, live events and a one-way Live → Sandbox reference sync. → `/areas/A14`
- `A18` **Tool shelf: manual shelf & training room** — Red tag: “Knowledge lives in one person's head — new staff do not know how the machine works or how to test it.” — The Guide, Academy, offline Companion, provider docs, this UAT Studio and the engineering instruments. → `/areas/A18`

A compact link row under the wall: `All areas in one list` → `/areas`.

### Section 5 — Where to start on day one

Heading: **Where to start on day one**

- `Start here on day one: Case A — the bank goes quiet` → `/case-a`. Supporting line: `One real afternoon on the wall: the bank takes the request and never answers. You name the missing part, find it in the running system, and prove three promises: we say UNKNOWN instead of guessing, an honest question brings the true answer, and repeating the exact same request never charges twice.`
- `After Case A: Case B — the confidential file` → `/case-b`. Supporting line: `An unrelated next case: a suspicious-payment file must stay hidden from a staff member without AML authority and from the shop it concerns.`
- `Jump anywhere:` `Every outline on this wall, every area page, both cases and every step have their own direct link. You can bookmark or paste any link; each page opens by itself and explains the words it uses. Nothing is locked.`
- `Not sure where a word belongs?` link `Open Help` → `/help`.

### Section 6 — Claimed limits (honest, near the foot, not a fold)

Heading: **What this test server cannot prove**
Text:
- `Browser printing only: asking the server for a PDF report answers 501 SERVER_PDF_NOT_CONFIGURED (Paged.js prints in your browser).`
- `Regulatory schemas are provisional: filing a draft on a provisional schema is refused until a person confirms the schema.`
- `Excel (XLSX) statement upload is not available; use CSV, MT940 or CAMT.053.`
- `Deploy control-host state backup (including its configured Google Drive mirror) is not exposed by any product API receipt; a two-host restore drill, cross-host disaster recovery and a separate Sandbox-plane backup/drill are NOT VERIFIED on this single host.`
- `Direct mTLS health of the vault and backup daemon from the tester's seat is NOT VERIFIED; use the Admin portal summaries.`
- `SMS and Google sign-in are switched off on this test server.`

### Home controls (allowed by 4.5)

Links (nav, wall cards, start buttons, area links, Jump to a screen menu, Help), folds, term
chips/popover, copy buttons for long example IDs, language button, `Back to top`. Prediction
radios + `Show answer`, `By hand` / `Data Lab (quick)` switches and `Check now` verifier buttons
are **not** on Home (they belong to Case A/Case B/A13 screens). No seed/pay/approve/replay/reset/
sign-in control and no “mark as done” control on Home. The only mutation controls in the whole app
live in the isolated `/data-lab` screens.

### Home states

- Empty: not applicable (static content); if catalog fails to load show `The wall could not load. Reload the page.`
- Loading: `Loading the wall…`
- Passed/Failed/Blocked/NOT_VERIFIED: Home has no verifier; none shown.
- Mobile first screenful must contain: top bar, compact wall strip (or `All areas` button), H1, lead, `Start here: Case A — the bank goes quiet`, and the legend start; the 18 A-chip row must not push the H1 below 200 px at 390×844. Include `Back to top`.
