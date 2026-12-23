# Home screen review — L1 (`agent1/L1/index.html#home`)

**Scope:** Read only the `#home` screen at 1440×900 and 390×844 in Chromium, including the three visible folds (`How it works: the stamp shelf…`, `Jump anywhere`, `Test server facts and honest limits`) and clicked term definitions. Did not follow any case/room link, open any other hash route, or inspect any other file.

---

## 1. What does this system do?

From what Home says, this is a **payment gateway**: a platform that sits between a **buyer** (the person paying) and a **merchant / shop** (the business receiving the money) and safely moves the money through an external **provider / bank**.

More specifically, Home describes:

- **A guided UAT walkthrough called "One shop, one week" / UAT Studio.** It follows one shop and one payment of **125.0000 LYD** across a working week: Monday set up the test counter, Tuesday the bank goes quiet, Wednesday the bank answers, Thursday the same request returns, Friday the sealed envelope (Live plane, another stall), then the A13 Safety cabinet.
- **The payment flow:** the merchant writes a **payment link**; the buyer opens it in the Checkout portal, chooses a **rail** (e.g. Edfali), enters a mobile number and an OTP; a **guard pipeline** checks link/application/wallet status, merchant posture, daily ceiling, self-payment, screening, velocity limits, AML rules and a **link slot**; a **gateway + route** connect the rail to a provider; the attempt moves through states (`CREATED`, `AWAITING_CUSTOMER`, `VERIFYING`, then `SUCCEEDED` or `UNKNOWN`, etc.); a success writes one balanced **journal entry** into a **double-entry ledger** and closes the link.
- **The wider platform represented by 18 rooms:** payment links, checkout pages, POS terminals and screens, collection modes, sandbox inspector; 20 provider families, gateways, routes, flows and provider policy; 14 payment states and substatuses; ledger, shards, checkpoints, invariant checks, commission and settlement; cash-outs, refunds, adjustments, disputes/chargebacks and statement reconciliation (CSV, MT940, CAMT.053; not XLSX); merchant onboarding / join request / beneficial owners / KYB; maker-checker approvals, checklists, append-only audit log and daily signed audit anchor; AML rules, screening, holds, confidential AML cases, tipping-off guard and incident board; regulatory reports, provisional schemas, filing adapters and report engine SDK; encrypted object vault, namespaces, locks, legal hold, `pg-native` backups, WAL, restore drills; staff roles, authorities, sessions, MFA, CSRF, API tokens, KMS, PKI, PAN/CVV rejection and rate limits; email via Maildev, SMS, notification templates, Standard Webhooks callbacks and gateway egress; core service, edges, database schema, 30 background workers, deploy engine, firewall plan, verification gates; typed operator cases, SLAs, platform monitor, deadline worker; Evolution v2 config definitions, feature flags, worker controls, policies, sandbox sync and SSE replay; Admin Guide, Academy, offline Companion app, provider contracts and tooling.
- **Two separate execution planes:** a **Live plane** (real-product plane holding real test data) and a **Sandbox plane** (separate copy for safe practice, whose link keys start `sbx_`; rows never mix with Live). Everything here is on a **test server** — never production, never real cards or real money. This testing server is "attested" and uses **Fake Rails**, a local pretend bank with 20 emulated provider families (e.g. Edfali).
- **A prototype/walkthrough layer:** Home is a self-contained guide that links to the real test-server apps but never signs in, seeds, pays, approves, resets or changes Fake Rails. Every task is an **action block** with six facts: Where, Do, Enter, See, Meaning, If not. Engineering detail lives in collapsible folds. The current prototype shows navigation and empty stamp areas only; in "Phase 4" tabs will be stamped by read-only server checks.
- **Stated limits:** XLSX statement parsing is not built; no server PDF; provisional schemas cannot file; Sandbox dispute simulator is notes only; official-provider sandbox on Live is off (emulated Live allowed only because this testing server is attested); Google sign-in and SMS are disabled locally; scheduled delta backup currently fails needing `summarize_wal` while the last full backup and restore drill passed; external two-host DR and direct mTLS checks are not verified; two known case defects; Data Lab's old 27 actions are broken on this deployment (0/27 live work).

---

## 2. Who is involved and which app does each use?

| Who | What Home says they are | App they use |
| :--- | :--- | :--- |
| **Buyer** | Customer / person paying for something at checkout | **Checkout portal** — public page where a buyer pays (`http://127.0.0.1:8083/`, LAN 8086). Opens the payment link, picks a rail, enters mobile number, enters OTP. |
| **Merchant / shop** | Business that receives the buyer's money; represented by an application and a wallet | **Merchant portal** — shop owner's web app for links and money (`http://127.0.0.1:8082/`, LAN 8085). Named account: `dev-merchant@payment-gateway.local` (MERCHANT_ADMIN); Case B stall: `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly` (MERCHANT_ADMIN, synthetic). |
| **Gateway staff** | Staff who operate the gateway; include compliance roles, makers and checkers ("two different people") | **Admin portal** — staff web app for operating the gateway (`http://127.0.0.1:8080/`). Named accounts: `dev-admin@payment-gateway.local` (COMPLIANCE, wildcard `*`) and `uat.operator@pg.dev` (OPERATOR, no AML authority). |
| **Provider / bank** | External service that actually moves the money; 20 named provider families exist (e.g. Edfali) | No portal of its own on Home. It is the external destination reached through a gateway and route. On this machine, played by Fake Rails. |
| **Fake Rails tester** | Tester who watches what the pretend bank received | **Fake Rails portal** — tester web app for the pretend bank (`https://127.0.0.1:8447/`, HTTPS with an internal certificate to accept; account `tester_admin`; backend API `http://127.0.0.1:4104`). |
| **You / reader** | First-day learner following the walkthrough; not signed in yet | **UAT Studio** — guided test walkthrough and preparation helper (`http://127.0.0.1:5299/` directly, or `http://127.0.0.1:8448/` behind basic auth with username `uat`, password handed privately). Optional **Data Lab** for quick preparation, though its old 27 actions are broken (0/27). |
| **Maker / checker** | Two different staff people required for sensitive changes ("four-eyes") | Admin portal (implied; Home does not name a separate app). |
| **Compliance / AML roles** | Staff allowed to see confidential AML data | Admin portal (implied). |
| **Systems / infrastructure (not people apps)** | core service (mTLS 4000 Live / 4005 Sandbox), object vault (mTLS 4095), backup daemon (mTLS 4090); admin/merchant/checkout edges (4101/4102/4103) and Fake Rails backend (4104) | Loopback mTLS services are not opened in the browser. **Maildev inbox** (`http://127.0.0.1:1080/`) catches test emails. |

---

## 3. What must never happen (the promises)?

The six promises written on the pad cover:

1. **One sale charges once.** A repeated initiate or confirm carries the same **idempotency key**, and an **attempt group** allows only one winning try. (Proven on Day 4 in Case A.)
2. **If the bank is silent, nobody guesses.** The slip is stamped **UNKNOWN** and stays uncharged until a verified inquiry settles it. (Proven on Day 2 in Case A.)
3. **Every dinar has an equal opposite line.** Every money event is a **journal entry** made of **journal lines** on **GL accounts**. The book is **append-only** — rows can only be added, never changed or deleted. (Proven on Day 3 in Case A.)
4. **Two different people agree before sensitive changes.** An **approval** needs a **maker** and a different **checker** — the **four-eyes** rule. (Proven in the Two-key cabinet room, A08.)
5. **Compliance papers stay sealed, even from the person concerned.** **Confidential AML data** is limited to compliance roles; the **tipping-off guard** keeps it out of messages. (Proven on Day 5 in Case B.)
6. **Evidence stays safe and can be restored.** Files are encrypted, the permanent record says who did what, and copies are trusted only after a practice restore. (Proven in the Safety cabinet room, A13.)

Other "never" rules stated on Home:

- **Never production, never real cards, never real money** — everything happens on the test server.
- **Live and Sandbox rows never mix**; Sandbox link keys start `sbx_`.
- **UAT Studio only guides** — it never clicks, pays, approves, resets, seeds, changes Fake Rails, or signs in for you; no passwords or secrets are stored in the file.
- **Nothing you must do is hidden inside an engineering fold.**
- In Phase 4, **you never tick or stamp anything yourself** — tabs are stamped only when a read-only server check confirms a real event.
- **Do not claim the "Not verified" items** (direct mTLS health checks, authenticated Redis PING, external Google OAuth/SMS, official-provider sandbox or attested testing-server Live certification, two-host/cross-host DR, point-in-time restore labs, full browser click-through of every portal route).
- State rules from the stamp fold: after `CANCELLED` no status is allowed; `FAILED`/`EXPIRED` can only reach `SUCCEEDED` through late-success handling; a hold substatus like `AML_HOLD` keeps the link slot while compliance reviews; nobody guesses when the bank is silent.

---

## 4. Where do you start, and how do you jump to any area?

### Start here

- The single primary action on Home is the button/link **"Start Day 1: open the shop's test counter"** (`#case-a/prep`), shown immediately under the opening paragraph. It is repeated further down ("Start Day 1 → Case A preparation") and in the week strip (Monday).
- "The one action on Home" action block says:
  - **Where:** Home, no sign-in yet (UAT Studio itself).
  - **Do:** Press the single primary link `Start Day 1: open the shop's test counter`.
  - **Enter:** Nothing.
  - **See:** Case A preparation opens at the heading `Day 1 · Prepare a Sandbox payment that will make the bank go quiet`; the by-hand way is open first.
  - **Meaning:** You pick up the carbon-copy slip you will carry through all five days.
  - **If not:** Use direct address `index.html#case-a/prep`; if blank, check the file is open offline and the test-server apps are reachable from "Test server facts".

### Jumping to any area

- **Top navigation bar (always visible):** brand `One shop, one week` (Home), then links **Home**, **Case A · Days 1–4**, **Case B · Day 5**, **A13 Safety cabinet**, **Failure & blocked wording**.
- **The week strip on the pad:** five day cards that are real links — Monday (`#case-a/prep`, opens Case A preparation), Tuesday (`#case-a/step-1`, start payment), Wednesday (`#case-a/step-4`, approve held payment), Thursday (`#case-a/step-6`, repeat exact request), Friday (`#case-b`, Live plane, another stall). Below the strip, a link carries the pad to **A13 · Safety cabinet** (`#room-a13`).
- **"Walk around the building behind the counter":** 18 room links grouped into:
  - *The shop floor:* A04 Counter and public page, A17 Four shopfronts, A12 Practice counter.
  - *The money path:* A02 Rail rack, A05 Stamp shelf, A06 Money book, A07 Money out and back.
  - *The trust rooms:* A03 Market office, A08 Two-key cabinet, A09 Sealed back room, A10 Regulator's letter tray and report workshop, A13 Safety cabinet, A15 Staff badges and keys, A16 Post room.
  - *The back office:* A01 Machine room, A11 Ops desk, A14 Switch panel, A18 Library and training room.
  - Each room "opens a page that stands alone, with its own first read-only action. Open a room in any order."
- **In-text links** in the promises and limits point to specific days, rooms, steps and `#states`.
- **Bottom fold "Jump anywhere"** (collapsed by default): a compact index of every case step/action (Home, Case A prep, Step 1 start payment, Step 2 verify OTP, Step 3 prove nobody charged, Step 4 approve held bank payment, Step 5a restore Edfali healthy, Step 5b ask the bank, Step 6 repeat exact request, Case B, Day 5, Case B Actions 1–4, Failure & blocked wording) and all 18 Rooms.
- **Direct hash addresses** work too, e.g. `index.html#home`, `index.html#case-a/prep`; the "Test server facts and honest limits" fold lists app URLs and accounts.
- **Caveat:** "Jump anywhere" is collapsed and located at the very bottom of the page, not near the top or sticky. On mobile the header links wrap into three rows and the page is over 10,000 px tall, so reaching the full index requires scrolling or using header/week-strip/building links above it.

---

## 5. Unknown words met before they were explained, and guesses I had to make

### A. Met before explanation (explained later on the page or only after clicking a term)

- **Case A / Case B / A13** in the header — unexplained until the week strip and building directory. I guessed Case A = Days 1–4 and Case B = Day 5, and A13 = a room code.
- **Step / Action numbers** in the week strip (e.g. "Case A Step 1: start payment", "Case B Action 1") — the full step list only appears in the "Jump anywhere" fold at the bottom.
- **"sbx_"** — met in the first payment-link sentence before the Sandbox explanation ("whose link keys start sbx_"). I guessed it meant Sandbox (confirmed later).
- **"contracts"** inside the definition "provider families (named group of provider contracts)" — contracts is never explained at that point; I guessed "interface/specification each provider follows".
- **"Phase 4"** — unexplained; I guessed a future implementation phase of the UAT/studio.
- **"substatus"** — used in the A05 directory line, only explained inside the stamp-shelf fold ("second label under the main payment status").
- **"Phase 4 read-only server check"** — guessed a backend verification that cannot change data.
- **"A13 Safety cabinet (object storage, backup & disaster recovery)"** — "object storage" and "disaster recovery" not explained when first met; later "encrypted object vault"; DR appears abbreviated later.
- **"WON or LOST"** in the limits — guessed dispute outcomes.
- **"filing"** and **"attested"** in the limits — guessed "submitting a report" and "certified/allowed".
- **"Rust reference"** inside a clicked term panel — guessed engineering source pointer; the panel includes file paths like `backend-rs/db/schema-snapshot.sql` and `backend-rs/crates/pg-types/src/generated/enums.rs`.

### B. Words on Home that were never defined (or only glossed circularly), with the guess I made

**Roles / directory terms:**
- **"self-payment"** (guard pipeline list) — never defined; guessed a buyer paying their own shop.
- **"POS terminals and screens"** — POS never expanded; guessed point-of-sale card/terminal devices.
- **"nine collection modes"** — never defined; guessed the ways a buyer can pay (link, terminal, etc.).
- **"sandbox inspector"** — never defined; guessed a debugging panel for Sandbox payments.
- **"design system"** (A17) — guessed shared UI/components across the four portals.
- **"multi-family Fake Rails emulator"** (A12) — guessed Fake Rails can emulate many provider families at once.
- **"provider policy"** (A02) — guessed rules deciding which provider type may run where.
- **"substatuses, timeout, expiry, late success, operator recovery"** (A05) — only some explained later in the fold; I guessed timeout auto-moves to UNKNOWN, expiry ends a session, operator recovery is staff fixing stuck attempts.
- **"shards", "checkpoints", "invariant check", "commission", "settlement"** (A06) — none explained on Home. Guesses: shards = partitions of ledger accounts; checkpoints = saved verified balances; invariant check = balance/consistency check; commission = gateway fee; settlement = final clearing of funds with the bank/merchant.
- **"cash-outs", "adjustments", "disputes/chargebacks", "reconciliation"** (A07) — none explained plainly on Home (DISPUTED is described as "buyer's bank opened a chargeback case" in the fold). Guesses: cash-out = merchant withdrawing wallet balance; adjustment = manual correction; chargeback = buyer's bank reverses/challenges a payment; reconciliation = comparing internal records to bank statements. (CSV, MT940, CAMT.053, XLSX were glossed.)
- **"join request", "beneficial owners", "scanning"** (A03) — guessed request to join the platform, real owners of the business, and document/virus scanning.
- **"maker-checker"** (A08) — guessed from maker + checker.
- **"audit shipper"** and **"daily signed audit anchor"** (A08) — never explained; guessed a process copying audit rows onward and a daily cryptographically signed seal of the audit chain.
- **"AML rules", "holds", "AML cases", "incident board"** (A09) — guessed rules checked for AML, paused payments, compliance investigations, and a board of operational/security incidents.
- **"regulatory reports", "provisional schemas that cannot file yet", "filing adapters", "report engine SDK"** (A10) — guessed official reports to a regulator, draft data formats not yet confirmed, connectors that submit reports, and a toolkit for building reports. (SDK never expanded.)
- **"encrypted object vault", "two plane doors", "namespaces", "locks", "legal hold", "WAL", "restore drill", "scheduled delta"** (A13) — guesses: encrypted file store; separation between Live and Sandbox; labeled folders per evidence kind; protection flags; an order preventing deletion; write-ahead log; a practice restore; an incremental backup run on a schedule. "pg-native" was glossed "built-in backup engine"; `summarize_wal` was glossed "PostgreSQL switch needed for fast delta backups".
- **"roles", "authorities", "sessions", "PAN/CVV rejection", "rate limits"** (A15) — MFA, CSRF, API tokens, KMS and PKI were glossed inline, but roles/authorities/sessions/PAN/CVV/rate limits were not; guesses: permission roles, named permissions, signed login states, card number/security code blocking, request throttling.
- **"Maildev", "SMS state", "notification templates", "Standard Webhooks merchant callbacks"** (A16) — guessed local inbox for test emails, whether SMS is on/off, message templates, signed HTTP callbacks to merchants. "egress" was glossed.
- **"core service", "edges", "database schema", "30 background workers", "deploy engine", "firewall plan", "verification gates"** (A01) — all unexplained jargon; guessed the central API service, API front layers (admin/merchant/checkout edges), database structure, automated background jobs, deployment automation, network rules, and post-deploy checks.
- **"typed operator cases", "SLAs", "60-second platform monitor", "deadline worker"** (A11) — guessed categorized staff work tickets, agreed response/finish times, a once-a-minute monitor, and a job that tracks deadlines.
- **"Evolution v2", "config definitions", "feature flags", "worker controls", "policies", "sandbox sync", "SSE replay"** (A14) — guessed runtime configuration schema, on/off switches, worker toggles, rules, copying config/data to Sandbox, and replaying server-sent events.
- **"Admin Guide", "Academy", "offline Companion app", "provider contracts", "engineering tooling"** (A18) — guessed handbook, training with exams, offline copy of guide/training, provider interface specs, and developer tools.

**Limits / facts / technical terms:**
- **"501", "409", "HTTP 500"** — status codes not explained; guessed server/error codes. Error IDs `XLSX_PARSER_UNAVAILABLE`, `SERVER_PDF_NOT_CONFIGURED`, `REPORT_SCHEMA_NOT_CONFIRMED` were mostly self-describing.
- **"two-host DR", "direct mTLS checks", "loopback mTLS only"** — DR/mTLS/two-host/loopback never defined on Home; guessed disaster recovery across two servers, mutual TLS certificate checks, and services reachable only on the same machine.
- **"public; LAN 8085/8086"** — LAN distinction not explained; guessed a local-network address/port in addition to the public one.
- **"internal certificate — accept it"** — guessed a self-signed/internal CA certificate warning in the browser.
- **"nginx does not proxy it"** — nginx never explained; guessed the web server/reverse proxy.
- **"admin edge / merchant edge / checkout edge"** — edge never explained; guessed the API layer for each portal.
- **"basic auth"** — guessed browser username/password prompt.
- **"truth snapshot", "deployed release v0.1.0-e16019f1", "commit e16019f1", "one commit behind repository HEAD 135f1570", "schema 54, 83 migrations"** — guessed release facts from version control and database migrations; no explanation on Home.
- **"point-in-time seed snapshot"** — guessed the seeded test dataset counts at a moment in time.
- **"authenticated Redis PING", "Google OAuth"** — Redis/OAuth never explained; guessed cache/datastore check and Google sign-in.
- **"0/27 live work"** — guessed none of the 27 old Data Lab actions currently work against the live deployment.
- **"#states" / "Failure & blocked wording"** — guessed a separate page listing failure/blocked error wording; did not follow it.
- **"UAT", "SDK", "POS", "SLA", "WAL", "SSE", "DR", "LAN", "mTLS", "PDF", "HTTP/HTTPS", "XML", "API", "PAN/CVV", "Edfali"** — acronyms/names never expanded/identified on Home (Edfali only "such as Edfali"). I supplied common meanings from prior knowledge; a true first-day reader may not know them.
- **"sealed envelope for Zainab Al-Ghariani Foodstuffs - Misrata"** — not said what the envelope contains or who Zainab is; I guessed another merchant/stall and some sealed evidence on Friday.
- **"Friday … Live plane, another stall"** — guessed "another stall" means another merchant/shop in the Live plane.

### C. Circular / repetitive definitions that made terms harder, not easier

- `provider families (named group of provider contracts)` — defines a term with an unexplained term (`contracts`).
- `Live plane (real-product plane holding real test data) (real-product plane holding test data)` — duplicated twice in a row.
- `Sandbox plane (separate copy of the gateway for safe practice) (separate copy for safe practice)` — duplicated.
- `Fake Rails (local pretend bank used for safe testing) (an emulated provider (fake provider that never touches real money) that never touches real money)` — nested and doubled.
- `Data Lab (quick preparation actions on the test server) (quick preparation actions on the test server)` — exact duplicate.
- `OTP (one-time code the buyer enters to approve payment) (the one-time code)` — duplicate.
- `append-only (rows can only be added, never changed or deleted): rows can only be added, never changed or deleted.` — duplicate.
- In the stamp-shelf fold, each status repeats its gloss before and after the dash, e.g. `FAILED (provider refused or payment could not complete) — provider refused or the payment could not complete.`
- `testing server (non-production host allowed to use emulators on Live)` uses `Live`, which is only explained in the next sentence.

---

## Clarity, layout and first-screenful notes

**What works well**

- Strong, memorable framing: "One shop, one week" turns an abstract payment platform into a single shop, single 125.0000 LYD payment and a five-day story. The roles (merchant, buyer, gateway, provider, portals) are introduced right in the opening paragraph.
- The header is clean at 1440; brand, five nav links, and a "You are at" breadcrumb sit on one bar. At 390 everything reflows with **no horizontal overflow**; type stays readable (16 px body / 24.8 px line-height at 390; 17 px / 26.35 px at 1440).
- First screenful at **1440**: brand/nav, H1, the role-defining opening paragraph, the black primary CTA "Start Day 1: open the shop's test counter", and the start of "The carbon-copy pad". Good hierarchy; a newcomer knows where to click.
- First screenful at **390**: header (three wrapped rows, ~134 px tall), breadcrumb, H1, opening paragraph, full-width primary CTA, and "The carbon-copy pad" heading. Still clear where to start, though the header eats noticeable vertical space.
- Six promises are visually distinct, numbered, with proof links. The building directory is well grouped (Shop floor / Money path / Trust rooms / Back office) and each room has a one-line description plus links in a consistent blue.
- Week strip works well at both widths: five ruled columns at 1440, stacked cards at 390. "The one action on Home" action block with WHERE/DO/ENTER/SEE/MEANING/IF NOT is easy to scan (stacked at 390, two-column at 1440).
- Folds are clearly marked with triangles; when opened, "Jump anywhere" and "Test server facts" present useful indexes/URLs. Clicked term panels give "Short meaning", a longer explanation, and a Close button; dark panel contrasts strongly with the cream page.
- Honest-limits section is unusually candid and useful.

**Friction / improvement opportunities**

1. **Inline gloss overload makes prose dense and repetitive.** Every dotted term carries its definition inline in parentheses, and many sentences repeat the same gloss twice or nest parentheses inside parentheses (see §5C, e.g. Fake Rails, Live/Sandbox plane, append-only, OTP, statuses in the fold). A first-day reader has to parse through definitions mid-sentence; on 390 the opening paragraph alone fills most of the first screen. Consider showing the short gloss only on tap/hover (as the panel does), or tightening the auto-gloss so it does not duplicate manually written parentheses.
2. **The clicked term panel's default detail is engineering-facing.** It opens with a short and long meaning (good) but ends with raw Rust source file paths. That is noise for a non-engineer; it could be hidden behind a "Technical reference" sub-fold. On desktop the panel floats over and obscures the paragraph below until Closed; on mobile it appears in flow and pushes text down, which is better.
3. **"Jump anywhere" is hidden at the bottom.** It is the only complete index of every step/action and room, yet it is a collapsed fold after ~5,600 px (1440) / ~10,700 px (390) of content. The top nav only exposes Case A, Case B, A13 and Failure wording. Moving or duplicating a compact "Jump anywhere" index near the top (or a sticky index/dropdown in the header) would make the "jump to any area" affordance much faster.
4. **Page length and mobile density.** Home is 5,951 px tall at 1440 and 10,703 px at 390 (14,778 px with folds open at 390). The opened "Jump anywhere" and facts folds are dense runs of small inline links separated by middle dots; at 390, tap targets in the header (~29 px high) and fold link lists are below comfortable 44 px touch height, making mis-taps likely.
5. **Repeated breadcrumb.** "You are at: Home · Monday, before opening" appears in the top bar and again directly below as the page eyebrow, using space, especially at 390.
6. **Minor typographic breaks.** In the 390 action block, the black "Start Day 1…" CTA sits inline inside the "DO" sentence and leaves its trailing period alone on the next line. The week strip's day titles and the "Jump anywhere" labels use different naming conventions (e.g. "Set up the test counter" vs "Day 1 preparation"; "The bank goes quiet" vs "Case A Step 1 start payment"), so mapping between them takes a click or guess.
7. **Unexpanded jargon.** Many acronyms and platform terms (UAT aside, also SDK, POS, SLA, WAL, SSE, LAN, mTLS, DR, nginx, edge, schema, migrations, loopback, Redis, OAuth) are used without expansion on Home, mostly in the building directory and "Test server facts". A small glossary chip for them, or a little less names-in-the-directory detail for first-day readers, would lower the barrier.
8. **"Start Day 1" repetition is helpful, but labels differ** ("Start Day 1: open the shop's test counter", "Set up the test counter", "Start Day 1 → Case A preparation"). Fine once you notice they all lead to `#case-a/prep`, but a newcomer may pause to check whether they are the same action.

**First-screenful verdict:** Yes — at both widths a reader sees the product framing, the roles, and one unmistakable primary action without scrolling. The main cost is the very long, gloss-heavy scroll below it and the bottom-buried full "Jump anywhere" index.
