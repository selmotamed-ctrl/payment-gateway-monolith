# Reader review — Home screen (`agent4/L4`, `#home`)

**Scope and method:** I read only the `#home` screen at `file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/round-3/agent4/L4/index.html#home` in Chromium at 1440×900 and 390×844. I opened the two folds on Home and clicked the Reading Key term definitions; I did not follow Case A/B, A13, Evidence Index, Failure & blocked wording, or any portal link. I did not read any repository file, design document, truth pack, source code, or other UAT screen.

## 1. What does this system do?

The product is a **payment gateway**: a platform that safely moves money between a buyer, a shop and a bank/provider. In the normal flow described on the page:

1. A merchant creates a **payment link** for a fixed amount.
2. The buyer opens the public **Checkout portal** at `/pay/<link key>` and sees the shop, amount and allowed **rails** (payment methods such as Edfali).
3. When the buyer chooses a rail and presses Pay Now, the **core service** runs a **guard pipeline** in one transaction: link usable, application/wallet/merchant active, not paying yourself, screening, velocity limits, AML rules, available slot. If all pass it creates exactly one **payment attempt** (named by an attempt reference `PA-…`) with an attempt status.
4. A versioned **flow script** talks to the chosen provider/bank. The provider may ask for an **OTP**, wait, approve, decline or fail to answer.
5. Only a verified bank outcome can **finalize** the attempt: one balanced journal entry in the double-entry ledger (credits the merchant wallet, marks the link slot used, writes an outbox event).
6. Proof is kept: audit log, encrypted object vault, backups and restore drills, operator cases, reports and monitors.

Around that core it also covers merchant onboarding/KYB, catalog and provider configuration, payouts/cash-outs, refunds, disputes/chargebacks, reconciliation, regulatory reporting, maker-checker approvals, AML and confidential AML cases, security/roles/sessions/API tokens, dynamic configuration/flags/workers, communications/webhooks, four portals, plus teaching/checking tools (Guide, Academy, Companion app, UAT Studio/Data Lab, engineering tools).

On this particular page, the system is framed through a **“torn slip”** from a real test-server payment that came back **UNKNOWN** because a bank confirm call timed out after about 20 seconds without returning `status` and `provider_reference`. The page is the entrance to a **UAT Studio walkthrough** of the whole machine as **18 stations** (areas), with two guided cases (Case A for the torn slip, Case B for a confidential AML hold) and a Reading Key glossary. It is a **test server with no real money**; a local pretend bank called **Fake Rails** plays the provider, and there is a separate **Sandbox plane** (its own core/database, `sbx_` link keys) for safe practice.

## 2. Who is involved, and which app does each use?

| Person / role | App / place they use | What they see / do there |
| :--- | :--- | :--- |
| **Buyer (payer)** | **Checkout portal** — public payer page at `http://127.0.0.1:8083/`, `/pay/<link key>`, no sign-in | Sees the shop name, amount, rails, OTP screen and payment status. Sees no internal records. |
| **Merchant (shop)** | **Merchant portal** — `http://127.0.0.1:8082/` (also `:8085`), sign in at `/login` (example user `dev-merchant@payment-gateway.local`, password handed over privately) | Own payments, links, wallet, disputes, cash-outs, onboarding, credentials and reports. |
| **Staff** — reviewers, finance, operations, compliance | **Admin portal** — `http://127.0.0.1:8080/`, sign in by hand. Examples: `dev-admin@payment-gateway.local` (COMPLIANCE, maker+checker, 54 authorities incl. wildcard `*`); `uat.operator@pg.dev` (limited OPERATOR role with 8 non-AML authorities) | Queues, approvals, ledgers, routes, AML, reports and system health, according to role and authorities. The **Guide** and **Academy** are also inside the Admin portal. |
| **Tester / bank operator** | **Fake Rails portal** — `https://127.0.0.1:8447/` (HTTPS only, accept the internal test certificate), sign in at `/login` as `tester_admin` | Plays the pretend bank: accounts, transactions, chaos presets, clearing, statements, webhooks. |
| **Local inbox (not a person role)** | **Maildev** — `http://127.0.0.1:1080/`, no sign-in | Catches test emails such as sign-in codes and notices. |

**Behind the four doors** (not separate human apps):

- **Core service** — main Rust server enforcing all rules, owning database rules, running **30 background workers (29 live here)** and talking to providers.
- **Three thin edges** — **Admin edge**, **Merchant edge**, **Checkout edge** — check and translate each portal’s calls before/around core. Read-only health endpoints are listed at `:4101/health`, `:4102/health`, `:4103/health`, `:4104/health` (Fake Rails backend).
- **Object storage vault** (encrypted files/evidence), **backup service** (backups/restore drills), **PostgreSQL** (database), **Redis** (short-lived shared state).
- The **provider/bank** is the external service that actually moves money; locally **Fake Rails** emulates the 20 provider families. Official/real providers are not used on this test server.

**On the shelf** (teaching/checking, mostly inside Admin portal or beside it): **Guide** (searchable handbook in Admin portal), **Academy** (learning, exams, certificates, also in Admin portal), **Companion app** (offline Android copy of Guide/Academy), **UAT Studio** (this guide and its Data Lab), and engineering tools **pgctl**, **pg-bench**, plus test/contract gates.

## 3. What must never happen (the promises)?

The six promises on the page, plus the supporting rule from the fold:

1. **Never guess about money.** If the bank’s answer is missing, the attempt is **UNKNOWN**, never silently “paid” or “failed”. (Fold: a money step must never be retried automatically and never guessed; polling later escalates a stale UNKNOWN to a **P1 operator case** instead of silently failing it. Only a verified bank outcome can finalize.)
2. **Never charge twice.** The same request repeated, a double click, or a second try on the same link cannot produce two successful charges or two ledger postings.
3. **No coin appears or vanishes.** Every posted amount has an equal opposite line in the double-entry books; the books must always balance.
4. **Confidential AML stays sealed and nobody is tipped off.** People who are not authorised cannot see confidential AML records, and the person a case is about sees only ordinary payment status.
5. **Sensitive changes need two different people.** Maker and checker must differ (four-eyes); the same person cannot propose and approve.
6. **Nothing disappears without proof.** History is append-only in the audit trail and books; files are sealed in the encrypted vault; backups are exercised by restore drills and watched by monitors.

## 4. Where do you start, and how do you jump to any area?

**Where to start (three ways in, in order, as listed near the bottom of Home and linked at the top):**

1. **Start Case A — “The slip that says UNKNOWN”** (primary button at the top and first item under “Where to start on day one”). One Sandbox payment on the pretend bank; about 20 minutes. You make the slip, read the bank and gateway records, name the cause, and prove no double charge.
2. **Next case — Case B: “The held payment nobody will explain”.** One confidential AML case, three seats; prove who may see what.
3. **Evidence Index — all 18 stations.** The list of 18 station puzzles (A01–A18), each with a direct door; every station works on its own.

The top bar also has a persistent “Next action: Start Case A → · or jump to Case B”. The “torn-slip method” for every case is: **Read the slip → Pull the records → Pick the story (one of three causes that fits all records) → Re-run to prove it.**

**How to jump to any area:**

- The sticky top navigation has **Home · Case A · Case B · A13 Station · Evidence Index · Failure & blocked wording**.
- **Evidence Index — all 18 stations** (top button + nav item + bottom link) is the map to every area; each station puzzle has a direct door. Station 14 (**A13 — Object storage, backup & disaster recovery**) also has its own top-nav item and an “Open the full A13 station →” link on its card.
- The 18 stations are grouped into four **legs** on Home: Who set the stage (A01, A17, A02, A03), What happens to the money (A04, A05, A12, A06, A07), Who guards/watches/keeps proof (A08, A09, A10, A11, A13, A14, A15, A16), What teaches and checks the system (A18).
- **Where the records live** gives direct portal/inbox URLs and sign-in identifiers; every read-only query is repeated where it is used (usually in a **Proof** fold) and “each step can be opened by direct link”.
- Every term in the **Reading Key** opens its full meaning and source reference; the two folds on Home give “How it works” and “Proof — source references and live snapshot”.
- **Failure & blocked wording** (top nav) is described as every known failure with its cause and fix.

## 5. Unknown words met before explanation, and guesses I had to make

### 5a. Met before they were explained (first-pass reading order)

| Word / phrase | Where first met | My guess at the time | How/when it was resolved |
| :--- | :--- | :--- | :--- |
| **torn slip / slip** | Top bar and H1 | A diagnostic printout/receipt for an uncertain payment; the tear means a missing cause | Body later says the gateway “printed this slip”, “torn strip”, and “because ____”. Never a formal Reading Key entry. |
| **UNKNOWN** | Slip status line | Payment state is uncertain | Immediately glossed under the slip: “we do not know if money moved yet”. |
| **MISSING_REQUIRED_OUTPUT** | Slip reason line | The bank failed to send a required field | Immediately glossed: “the bank did not return a required field in time”; popup adds `status` and `provider_reference`. |
| **provider_reference** | Slip reason line | Bank’s own transaction reference/ID | Immediately glossed: “the bank’s own reference for its transaction”. |
| **PA-MXZ4MKXE-6F84012524** | Slip payment line | A payment/attempt identifier | Later text confirms attempt references look like `PA-…`. |
| **Case A / Case B** | Top bar, “Next action” links, buttons | Named guided walkthrough scenarios/investigations | Bottom “Where to start” explains Case A and Case B. |
| **A13 Station** | Top bar | Some numbered area/lesson, but A13 was unexplained | Station list explains A13 = Object storage, backup & disaster recovery; it is station 14. |
| **Evidence Index** | Top bar / button | A directory of evidence or areas | Later explained as the list of all 18 station puzzles with direct doors. |
| **Failure & blocked wording** | Top bar | Index of error messages | Bottom line: every known failure with its cause and fix. |
| **test server** | First explanatory paragraph | A non-production environment | Reading Key defines it; “Honest limits” confirms no real money/local single host. |
| **payer** | First explanatory paragraph | The person paying (same as buyer) | Reading Key later groups “buyer (payer)”. |
| **Verify & Pay** | First explanatory paragraph | The payer’s button to confirm payment | Context: “The confirm call waited…” suggests the action that submits/confirms payment; no glossary entry. |
| **confirm call** | First explanatory paragraph | The gateway’s request to the bank to confirm the payment | Later “What this slip’s reason means” says “asked the bank to confirm the payment”. |
| **step timeout** | First explanatory paragraph | Maximum wait for a bank step before giving up | Reading Key defines it; popup says money steps never retry on timeout/5xx/missing output. |
| **gateway** | “so the gateway printed this slip” | The whole payment platform/server | Reading Key narrows it to “Configured connection to one provider family”; “payment gateway” is the platform. This distinction confused me at first. |
| **buyer** | “whether the buyer paid” | Person paying at checkout | Reading Key defines “buyer (payer)”. |
| **Reading Key** | “the Reading Key below” | A legend/glossary | Confirmed by its subtitle “Short meaning beside every word used on this screen.” |
| **18 stations** | “where this slip sits in the whole machine”, button | Areas/stages of the system to inspect | Later section defines 18 stations as areas of the system along an evidence tape. |
| **LYD** | “125.0000 LYD payment” example | Libyan dinar (currency code) | Never defined on Home; only inferred from context and “Libya business time” in a popup. |
| **1.5000 difference / five lines** | “The 1.5000 difference” paragraph | Fee example: 125 payment + 1.5 commission = 126.5 total; “five lines” is the double-entry split | Arithmetic is clear; the five lines are not itemized on Home. |
| **sbx_** | A12 station (“sbx_ link keys”) | Sandbox prefix | Only explained if clicking “link key” popup (“sbx_… means Sandbox”); not in the visible Home text. |
| **shard / slices / checkpoints** | A06 station (“slices and checkpoints”, “shard balances and checkpoints”) | Sub-accounts/partitions of the ledger, saved balance snapshots | No glossary term for shard/slice/checkpoint on Home; guessed from accounting context. |
| **invariant check** | A06 station (“the invariant check result”) | Consistency/balance check | Never defined on Home; inferred. |
| **wal-fetch** | A01 list of ten programs | A tool that fetches WAL (Write-Ahead Log) files | WAL is in Reading Key, but `wal-fetch` itself has no glossary entry; guessed from name. |
| **5xx answers** | A05 station | Server-side error responses | Not defined; guessed HTTP 5xx status family. |
| **Phase 4 read-only check / Phase 4 build** | “Torn-slip method” and “Honest limits” | A later build phase of this UAT/prototype; read-only checks arrive then | Never explained what Phase 4 is or when it arrives. |
| **egress rules** | A16 station | Outbound network/security rules | Not defined on Home; guessed from context. |
| **SMS** | A16 station (“SMS webhook policy”) | Text-message channel | Not defined; plain enough to guess. |
| **bootstrap admins** | “wildcard authority *” definition | Initial/setup administrators | Not defined; guessed from “bootstrap”. |
| **UAT** | Reading Key definitions (“all UAT actions”, “UAT Studio”) | User Acceptance Testing | Never expanded on Home; guessed from standard usage. |

### 5b. Words that stayed unexplained on Home (or only appeared in popups) and guesses I made

- **Live (capital L)** — in the Sandbox plane popup: “never shares Live rows”, while elsewhere “29 live” means running/enabled. I guessed **Live = the normal/non-sandbox plane** and **29 live = 29 currently enabled workers**; no glossary entry distinguishes them.
- **Two-way certificates / internal CA / mTLS** — “two-way certificates” appears in A13; mTLS is defined in the Reading Key as “two-way certificate proof”; the mTLS popup mentions “internal CA” (guessed certificate authority). Fine once the term is clicked, but “CA” is not expanded.
- **Popup-only technical jargon** (I clicked definitions; a reader who doesn’t click would not see them at all):
  - **Rust** — guessed programming language for core.
  - **SPA / BFF / Vue 3 / mTLS ports 4000/4005** — guessed single-page app, backend-for-frontend, frontend framework, service ports.
  - **HMAC-signed / hash chain / audit_chain_anchors** (audit anchor popup) — guessed keyed signature and tamper-evident chain.
  - **KEKs / pgos1/pgos2 / legal hold / retention** (object storage popup) — guessed key-encryption keys and vault format versions.
  - **Standard Webhooks / Paged.js / PKI / SSE / DB column / token prefixes `pg_live_`, `pg_test_`, `pg_<plane>_`** — guessed standard name, browser pagination library, public-key infrastructure, server-sent events, database column, and token naming convention.
  - **SWIFT / ISO 20022 / XML** inside the MT940/CAMT.053 definitions — guessed banking network, financial messaging standard and markup format.
  - **501** in `SERVER_PDF 501` — guessed HTTP status “not implemented” (confirmed by popup: API returns 501 `SERVER_PDF_NOT_CONFIGURED`).
  - **opaque public IDs** (A18) — guessed random/unguessable identifiers.
- **“29 live” out of 30 workers** — guessed one worker is idle/not live in this deployment; no reason given.
- **“27 old UAT Data Lab live actions”** — guessed old clickable actions in Data Lab vs the redesigned preparation actions; the phrase “live actions” is unexplained.
- **“two-host restore drills”** in Honest limits — guessed restore drill on a second machine; not explained further.
- **Station code order** — A01, **A17**, A02, A03, A04, A05, **A12**, A06…A11, **A13** (called station 14), A14…A16, A18. The four-leg grouping explains the logic, but a first-time reader scanning IDs may briefly think numbers are missing or out of order. Also, A15/A02 etc. are referenced in the “How it works” fold before the station list appears below.

### 5c. Terminology ambiguities I noticed

- **provider / bank / rail / provider family**: The Reading Key heading says “provider (bank / rail)”, then separately defines **rail** as “one payment method a buyer can choose”; **provider family** as a named group of contracts (20 here); **gateway** as a configured connection to one provider family. In the body, **Edfali** is called a rail (“rails (methods such as Edfali)”), a provider (“calls the provider (here Edfali…)”), and its popup lists Edfali under provider families. I initially guessed rail, provider, bank and provider family were interchangeable; the page’s own wording blurs them. (My best understanding: provider family/bank brand = e.g. Edfali; gateway = configured connection; rail = checkout-facing payment method; route = rail→gateway path.)
- **payment gateway vs gateway**: “payment gateway” is the whole platform; “gateway” is a configured connection to a provider family. The slip says “the gateway printed this slip”, which reads like the platform.
- **slip vs case vs station**: The page is both a product primer and a UAT guide; “slip” is the diagnostic artifact, “station” is a system area, “case” is a guided investigation. This becomes clear only after scrolling to the station/method sections.

## 6. Clarity, layout and first-screenful notes

### What works well

- The **voice is plain and concrete**. The torn-slip anchor, the worked `125.0000 + 1.5000 = 126.5000 LYD` example, the four doors/engine room metaphor, and the four-step “torn-slip method” make a dense financial system approachable.
- **Reading Key definitions are excellent**: every technical term is clickable with a short meaning, a fuller meaning, and a source reference; the definition dialog is readable and fits at both 1440 and 390 + (`Close definition` button visible).
- **Folds** are a good progressive-disclosure pattern: two folds on Home (`How it works — why four questions stay separate` and `Proof — source references and live snapshot (2026-12-22)`) keep engineering details out of the main narrative while leaving them one click away.
- **Hierarchy and contrast** are strong: dark on warm paper, clear H1/H2/H3 sizes, generous line height, visible link underlines and consistent button styles. No horizontal overflow at 390; the page is 390 px wide with 360 px content.
- **Desktop first screen (1440×900)** is effective: it shows the full slip, plain-words gloss, why it happened, the three primary actions (`Start Case A — repair this slip` at y≈610, `Jump to Case B`, `Evidence Index — all 18 stations`), and the start of the Reading Key. A persistent `Next action` line sits just below the sticky 47 px top bar.
- **Honest limits** is unusually candid: no real money, external certification/SMS/Google sign-in/multi-host/two-host drills not exercised, no server-side PDF, XLSX statement parsing unavailable, provisional regulatory schemas refuse filing, Sandbox disputes notes-only, direct mTLS/daemon hashes unverified, old Data Lab actions fail and redesigned Data Lab is not built yet.

### Friction / risks for a first-day reader

- **Home is very long**: 3,826 words, 10,644 px tall at 1440 and 21,546 px at 390 (about 11.8 and 25.5 viewport heights). It reads like a manual rather than a landing screen.
- **The Reading Key is huge and pushes the core explanation far down.**
  - At 1440 it is 1,849 px tall (3 columns, ~2 viewport heights); `What a payment gateway does` does not start until y≈3,435 (~3.8 screens), `Who takes part` y≈4,214, `promises` y≈5,017, `Where to start on day one` y≈9,715 (~10.8 screens).
  - At 390 it is 4,949 px tall (single column, ~5.9 screens); `Where the records live` starts at y≈6,138 (~7.3 screens), `What a payment gateway does` y≈7,645, `Who takes part` y≈9,253 (~11 screens), `promises` y≈10,875, `Where to start on day one` y≈19,842 (~23.5 screens).
  - The Reading Key includes advanced/edge terms (KMS, mTLS, audit anchor, provisional schema, CAMT.053, Evolution v2, etc.) before a newcomer knows the basic flow or which terms they actually need. On phone, a newcomer must swipe through ~6 screens of glossary to reach the first substantive explanation.
- **Mobile first screen / CTA**: At 390×844 the sticky header is 103 px tall (three wrapped rows, ~12% of the viewport permanently). The first screen shows the title, slip, plain-words gloss and the beginning of the intro, but the big **Start Case A** button is at y≈995 (below the 844 px first viewport); the only start affordance in the first screen is the small `Start Case A →` text link at y≈147 under the header. On desktop the big button is visible immediately.
- **Important limits are at the bottom**: `Honest limits` begins around y≈10,063 on desktop and y≈20,422 on phone, despite saying “read once, remember everywhere”. A reader may click into a case before learning that Data Lab is not built, PDF/XLSX limitations exist, or many things are “NOT VERIFIED”.
- **Non-sequential station numbering** (A17 second, A12 in the middle, A13 as station 14) is explained by the four legs but can look like missing/out-of-order content when scanning. Station cards other than A13 have no direct links on Home; you must go through Evidence Index.
- **Minor reference noise**: source paths (`pg-flow-engine/src/step.rs:9-12`, etc.) inside term dialogs and the Proof fold are valuable for engineers but cryptic for a first-day reader; keeping them in the fold/dialog is the right choice. The Proof fold’s “Counts move while testers work; record what you actually see” is a helpful caveat.
- **Glossary gap for “slip”, “LYD”, “shard”, “Phase 4”, “invariant”, “Live”**: these appear in the main narrative without a Reading Key entry. Adding short entries (or replacing with plainer wording) would reduce guessing.
- **Suggested priority if revising**: keep the top slip + action buttons + a short plain-language “what this is” above the fold; move the full Reading Key below the core flow/actors/promises (or show only terms used in the opening slip first, with “show all terms”/search, or place it in a collapsible/search panel); on mobile collapse the sticky nav into a menu and surface `Start Case A` in the first viewport; repeat the top few “Honest limits” (no real money / Data Lab not built) near the start.
