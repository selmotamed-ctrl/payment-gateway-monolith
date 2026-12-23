# Reader review — Home screen (L5)

**Scope:** Home only (`index.html#home`) in Chromium via Playwright at 1440×900 and 390×844 (mobile emulation). Read the whole home page at both widths, opened all 56 dotted term definitions and both folds, and checked keyboard/tab behaviour. I did not intentionally follow any case, part or other-route link.

**One accidental navigation to report:** four of the dotted terms sit inside wall cards (which are themselves links): `pg-native` and `WAL` inside the A13 card, `checklists` and `audit log` inside the A08 card. Clicking any of those opens the definition panel but also changes the page to `#a13` / `#part-a08`. I noticed this while testing definitions, did not use anything from those destination pages in this review, and returned to `#home`.

---

## 1. What does this system do?

It is a **payment gateway**: a platform that sits between shops and banks and moves money safely.

A shop (merchant) creates a **payment link** for a fixed amount (for example 37.500 LYD for a desk lamp) under an application and a wallet. A buyer opens that link in the Checkout portal, sees the shop name, amount and the available payment methods ("rails"), picks one (for example Edfali) and enters a mobile number. The gateway runs a chain of safety checks ("Guard pipeline", screening lists, velocity limits), creates one **payment attempt** (reference like `PA-…`), sends the buyer through an OTP step (`AWAITING_CUSTOMER`), and asks the bank whether the payment settled (`VERIFYING`). When the bank confirms, the attempt becomes `SUCCEEDED` (money captured and booked exactly once), and the gateway writes one balanced **double-entry journal entry** (every debit has an equal credit) — the shop's wallet grows by the amount minus the gateway's commission. If the bank's answer is ambiguous or a step times out, the attempt is `UNKNOWN` and is never guessed at or blindly retried; an inquiry or an operator resolves it.

Beyond one payment, the wall of 18 parts shows the rest of the machine: onboarding/KYB, checkout and links, payment states/UNKNOWN/idempotency, the double-entry ledger, payouts/refunds/disputes/reconciliation, four-eyes approvals and the append-only audit log, AML/compliance, dynamic and regulatory reporting, operator cases and monitoring, runtime config and flags, security/roles/tokens/encryption, email/SMS/notifications, backups/restore, the four portals, the core/edges/workers/deployment tooling, and the docs/training/UAT tooling.

On this page specifically: it is **"The Part Wall"**, a UAT (user-acceptance-test) walkthrough prototype. It is a teaching/exploration wall, not the product UI — the page never signs in, pays, approves or changes a bank, and never marks a live check as passed. On this testing server, the bank is played by **Fake Rails** (a local pretend bank with 20 pretend-bank contracts, chaos/failure controls and statements); no real money moves. There are two separate copies: the **Live plane** (real-product test data) and the **Sandbox plane** (separate core/database for safe practice, links starting `sbx_`; rows never mix).

---

## 2. Who is involved and which app does each use?

The page's "Who stands where" table lists:

| Who | App / window | What they see / how they sign in |
|---|---|---|
| **Buyer (payer)** — e.g. Nadia | **Checkout portal** — `http://127.0.0.1:8083/` | Public, no sign-in. Sees only the link, rails, the OTP step, status page/receipt. Never internal secrets. |
| **Merchant (shop owner)** — e.g. Omar | **Merchant portal** — `http://127.0.0.1:8082/` | Signs in by email and password, plus an email code when asked. Sees links, wallets, applications, payments, cash-outs, disputes, reports and developer settings. |
| **Provider (the bank)** | In real life an outside bank. On the testing server: **Fake Rails**; its window is the **Fake Rails portal** — `https://127.0.0.1:8447/` (https; accept the internal test certificate) | Tester sees providers, transactions, scenarios and webhooks. |
| **Staff** | **Admin portal** — `http://127.0.0.1:8080/` | Signs in with a role and named authorities: `GATEWAY_ADMIN` (gateways and settings), `SECURITY_ADMIN` (users, roles, security), `FINANCE` (money operations), `COMPLIANCE` (compliance/AML review; checker), `MLRO` (senior compliance/AML officer role; checker), `OPERATOR` (routine payment operations; no confidential AML/checker), `SUPPORT` (read-mostly staff). |

Also involved behind the scenes (described as "Inside the machine" / "Two copies" / "This wall"):

- **Core service** (`core-rs`) — the main server that enforces all rules, behind three "doors"/edge layers: **Admin edge**, **Merchant edge**, **Checkout edge** (each checks/validates requests for its audience before forwarding).
- **Background workers** — loops that retry or finish work outside requests (outbox, polling, ledger, KYB, notifications, backup monitoring, etc.).
- **Maildev** — local inbox that catches test emails (`http://127.0.0.1:1080/`; the page also lists a loopback SMTP sink on port 1025).
- **UAT Studio** — the guided walkthrough; its **Data Lab** helper is for preparation actions on the test server (definitions say the old Data Lab is not working in this Phase 2 prototype and is to be rebuilt in Phase 4; it never replaces the behaviour under test).
- **Live plane** and **Sandbox plane** — two separate copies; Sandbox links start `sbx_`.

---

## 3. What must never happen (the promises)?

The six promises the machine must keep:

1. **Never charge a buyer twice for the same request.**
   - Pain it prevents: "charged twice".
   - Parts that keep it: Idempotency key, Attempt group, single-winner finalize.
2. **Never say paid when we do not know.**
   - Pain: "lied to the buyer", "lost money".
   - Part: the UNKNOWN lamp and an honest inquiry.
3. **Every dinar in the books equals every dinar out.**
   - Pain: "the books don't add up".
   - Part: Twin books & balance beam (the double-entry ledger).
4. **A secret stays with the people allowed to see it.**
   - Pain: "leaked report", "tipped off the suspect".
   - Part: Red confidential room & one-way mirror.
5. **A dangerous change needs two different people and leaves a mark forever.**
   - Pain: "one person drained the till", "no proof who did it".
   - Part: Two-key lock & ink strip.
6. **Nothing important is lost, forgotten or left lying at 3 a.m.**
   - Pain: "evidence lost", "nobody noticed".
   - Parts: Fireproof vault & time machine; Night watchman's alarm board.

Page-level promises/boundaries stated in the hero/how-to/definitions:

- The page **never performs a product action** and **never marks a live check as passed**.
- **Nothing is locked**; the order of parts is only reading order.
- A closed fold only holds optional engineering detail and never hides a required step.
- Live and Sandbox **rows never mix**.
- On the testing server, **no real money moves**; everything is test data.
- Data Lab is only preparation and never replaces the real behaviour under test.

---

## 4. Where do you start, and how do you jump to any area?

**Where to start:**

- The top-of-page primary button: **"Start here: Case A — the bank goes quiet"**. Case A is "one real afternoon on the wall": the bank takes the request and never answers; the reader names the missing part, finds it in the running system, and proves three promises (we say UNKNOWN instead of guessing, an honest question brings the true answer, repeating the exact same request never charges twice).
- The two secondary buttons next to it: **"Then Case B — the confidential file"** (a suspicious-payment file must stay hidden from staff without AML authority and from the shop it concerns) and **"Open A13 — vault & backups"**.
- The header nav repeats the main entry points: **Home**, **Case A**, **Case B**, **A13 Vault & backups**, **If something goes wrong** (static failure/blocked wording reference).
- The "Where to start on day one" section near the foot repeats the same recommendations and explicitly says a senior engineer can open any outline first.

**How to jump to any area:**

- Top **rail strip** directly under the header: a small Shop → Payment Gateway → Bank diagram plus 18 links **A01 … A18**, each a direct link to its wall part/outline.
- The **18 wall outline cards** in "What hangs on the wall: all 18 outlines are open", grouped into four bands: **On the rail** (A02, A04, A05, A12, A17), **Under the floor** (A01, A06, A13, A15, A16), **The back office** (A03, A07, A08, A09, A10, A11), **The workbench** (A14, A18). Every outline is a link; nothing is locked.
- **Direct addresses** are advertised for case steps (`#case-a`, `#case-a-1 … #case-b-4`, `#a13-1 …`); each step opens and stands alone.
- Header nav and footer links ("Failure & blocked wording · Home wall") provide another way back/around.
- No search box, no "back to top", and the header/rail are **not sticky** — they scroll away. At 1440 the page is ~4,650 px tall; at 390 it is ~10,502 px tall (the wall starts around 5,922 px down on mobile). Once deep in the page, the only way back up is browser back/scroll or the footer's "Home wall" link. Also on mobile the A01–A18 chips are tiny (29×17 px). So "jump to any area" works from the top, but the jumping-off point is only at the top.

---

## 5. Unknown words I met before explanation, and guesses I had to make

### 5a. Words that were explained (so the page does well)

The payment story is generous with just-in-time definitions: most unfamiliar payment words are dotted and open a plain-English definition plus a one-line technical description, e.g. `payment gateway`, `merchant`, `Merchant portal`, `Payment link`, `application`, `wallet`, `buyer`, `Checkout portal`, `rails`, `provider family`, `testing server`, `Fake Rails`, `Guard pipeline`, `screening lists`, `velocity limits`, `Payment attempt`, `Attempt reference`, `AWAITING_CUSTOMER`, `OTP`, `VERIFYING`, `Flow`, `Step timeout`, `SUCCEEDED`, `Journal entry`, `journal line(s)`, `Double-entry ledger`, `Commission`, `Admin portal`, `Fake Rails portal`, the seven staff roles, `core service`, the three edges, `Background worker`, `Maildev`, `Live plane`, `Sandbox plane`, `UAT Studio`, `Data Lab`, `Step`, `Recipe`, `Idempotency key`, `Attempt group`, `finalize`, `UNKNOWN`, `pg-native`, `WAL`, `checklist`, `audit log`. Inline expansions also cover **LYD (Libyan dinar)**, the `PA-` attempt reference and the `sbx_` link prefix. The two folds ("How it works", "Proof — the same journey in records") explain the rationale and the record/table/route proof.

### 5b. Words I met without an explanation on the home screen (and my guesses)

These are the jargon words a first-day reader hits in the chrome, legend, wall cards or definitions. Guesses are my own context guesses; many may be right only because I already know common software acronyms, not because the page told me.

- **"UAT"** (title, "UAT actions", "UAT Studio") — never spelled out on home. I guessed "user acceptance testing".
- **"The Part Wall"**, **"the bare rail"**, **"solid piece / solid plaque"**, **"dashed outline"**, **"red tag"** — metaphors before the legend explains them. Guessed: the wall is the architecture, the bare rail is the minimal shop→gateway→bank path, solid = present, outline = missing component, red tag = the pain without it. Confirmed by the legend/wall intro.
- **"brass pin"** — explained as "you are here", but visually I had to guess where it was: I found only two 9 px brass dots, one inline before "the bare rail" in the "Whole wall…" strip and one in the legend text itself. There is no obvious brass pin on the wall diagram or on the cards.
- **"Phase 2 prototype"**, **"Phase 4"** (in the Data Lab definition) — phase names never explained on home; guessed internal build phases/roadmap.
- **"By hand"**, **"a preparation"**, **"Data Lab tab"** — mentioned in the legend, but no such tab/preparation is visible on the home screen; guessed they live on the step pages.
- **"Case A" / "Case B"** — guessed these are guided walkthrough scenarios; home doesn't define what a "case" is beyond the button titles and the day-one description.
- **"A01 … A18"** — guessed they are part/outline IDs, not a sequence; confirmed that "the order is only reading order".
- **"Edfali"**, **"Sadad"** — guessed payment providers/banks from context (Edfali is called an example provider family; the provider-family definition lists 20 names).
- **"slot"** ("reserves the slot", "marks the link slot used") — never defined on home; guessed a one-payment capacity attached to a payment link.
- **"22-stage transaction"** (Guard pipeline definition) — guessed 22 ordered database/guard steps in one transaction; "transaction" as DB transaction not explained.
- **"AML"** (in "AML rules", "AML authority") — never expanded on home; guessed anti-money laundering.
- **"PEP"**, **"adverse-media"**, **"sanctions"** (in the screening definition) — guessed politically exposed person and negative-news lists.
- **"maker and checker" / "checker"** (in staff role definitions) — used before "two-person checks" in the A08 card; guessed maker proposes, checker approves.
- **"authorities"** / **"read-report authorities"** — never defined on home; guessed permission keys, and read-only report viewing permission.
- **"routes"**, **"provider policy"** (A02 card) — guessed route records that bind a gateway/rail, and rules governing providers.
- **"POS terminals"** (A04 card) — guessed point-of-sale terminals.
- **"legal transitions"** (A05 card) — guessed allowed state-to-state movements.
- **"circuit breaker"** (A05 card) — guessed automatically disabling a failing payment route.
- **"chaos presets"** / **"failure modes"** (A12 card) — guessed saved fault-injection setups for Fake Rails.
- **"pgctl"**, **"pg-bench"** (A01 / A18 cards) — guessed deployment CLI and benchmark tool; never explained on home.
- **"shards"**, **"checkpoints"**, **"invariant checks"**, **"settlement"** (A06 card) — never defined on home; guessed ledger partitions, saved balance snapshots, consistency checks, and settlement of funds with banks.
- **"object vault"**, **"legal holds"**, **"quarantine"**, **"restore drills"** (A13 card) — guessed from plain words; only `pg-native` and `WAL` are defined there (and clicking those jumps away — see notes).
- **"MFA"**, **"CSRF"**, **"mTLS"**, **"KMS"**, **"secret redaction"** (A15 card) — never expanded on home; guessed multi-factor auth, cross-site request forgery protection, mutual TLS, key management service, hiding secrets in output.
- **"templates"**, **"outbox"**, **"signed merchant webhooks"** (A16 card) — guessed message templates, outgoing-event queue, signed outbound callbacks.
- **"KYB"**, **"beneficial owners"**, **"join requests"** (A03 card) — guessed Know Your Business checks, real owners, merchant sign-up requests.
- **"reconciliation"** (A07 card) — guessed matching bank statements against internal records.
- **"daily signed anchor"** (A08 card) — guessed a tamper-evident daily cryptographic record.
- **"hold-and-release"**, **"tipping-off guard"** (A09 card) — guessed freezing then releasing funds after checks, and preventing disclosure to the suspect.
- **"provisional-schema guards"** (A10 card) — guessed preventing draft/unconfirmed report formats being filed as final.
- **"SLA deadlines"**, **"outbox dashboard"** (A11 card) — guessed service-level deadlines and the outgoing-job monitor.
- **"runtime config, feature flags, worker controls"** (A14 card) — guessed live settings/switches.
- **"Companion"** (A18 card) — guessed the offline mobile study app mentioned elsewhere; not defined on home beyond the name.
- **"rows never mix"** — guessed database rows.
- **"posts 126.5000 on the debit side"** (fold 1) — guessed "records a debit posting".
- **"NUMERIC(18,4)"** (fold 2) — guessed a fixed-point decimal type with 4 decimal places.
- **"the 14 payment states"** (A05 card) — only three states are named/defined on home (`AWAITING_CUSTOMER`, `VERIFYING`, `SUCCEEDED`, plus `UNKNOWN`); guessed the rest live on A05.
- Definition panels also end with **"Rust / source reference: …"** file paths and line numbers — useful to an engineer, technical noise for a non-engineer. One looked malformed: `admin-front/src/components/builders model / packages/ui FormChecklist` (missing separator between `builders` and `model`).

### 5c. Other guesses I had to make about the page itself

- Why **A13 (Vault & backups)** is singled out in the top nav and hero buttons alongside Cases A/B while the other 17 outlines are not — guessed it is a worked deep-dive/example or a recommended third stop; the page doesn't say why.
- Whether the 18 dashed cards are clickable — they look like cards and are indeed links; the legend says "open any outline" and "Click any outline to open its wall page".
- I guessed the term definitions would be inline or a popover; they are a fixed bottom-right/bottom panel ("dialog", `aria-modal="false"`) with Close and Escape support. Focus moves to Close and returns to the term on Escape.
- I guessed clicking dotted words inside a card would only open the definition; instead it also navigates to that card's part page (four terms: `pg-native`, `WAL`, `checklists`, `audit log`).

---

## Notes on clarity, layout and first screenful

### First screenful

- **1440×900 — strong.** Above the fold: black header with title, "You are here: the bare rail (shop → gateway → bank)", nav; the rail strip with Shop → Gateway → Bank and A01–A18; the big H1, one-sentence promise, three clear action buttons (one solid black primary, two outlined), the "How to read a page" legend, and the start of "One everyday payment" (heading, intro, diagram and first steps begin within 900 px). A reader knows what this is, what to do first, and that nothing is locked before scrolling.
- **390×844 — acceptable but index-heavy.** The header wraps to 120 px (nav on two lines); the 18 A-chip links wrap into three rows before the H1 (H1 starts at 253 px), each chip only 29×17 px. H1 is 25 px, the lead and stacked full-width CTA buttons are clear; the legend begins at 743 px and gets cut by the fold, so the "how to read" explanation and the whole payment story are below the fold. No horizontal overflow at either width. Page length at 390 is ~10,502 px vs ~4,650 px at 1440.

### Navigation / jump behaviour

- The top rail and header are **not sticky**, there is **no search** and **no back-to-top**; the only "return" at the bottom is the footer's "Home wall" link. On mobile, after scrolling to the wall (~5,922 px down) getting back to the index is a long scroll. The "Or jump anywhere" bullet in "Where to start" mentions outline links and direct hash addresses, but doesn't point out the A01–A18 rail as the fast index.
- The "A01–A18" rail links have useful `title` tooltips with the full part name and red tag, but their visible text is just the code; on a phone those codes mean nothing until you have seen the wall cards far below.
- Keyboard tab order goes: Skip to content → 5 header nav links → 18 rail links → hero buttons. The skip link can bypass the first 23 stops, but it lands at main (which begins at the H1; the rail is in the strip before `main`), so it works.

### Terms and definitions

- 56 dotted terms on one page is dense and makes the walkthrough look underlined/noisy, but the payoff is real: almost every payment term is explained in one click, concisely and in context. The panel is readable at both widths (430 px desktop, 362 px mobile), closes by button or Escape, and returns focus.
- **Defect:** the four terms inside wall cards (`pg-native`, `WAL`, `checklists`, `audit log`) are nested inside the card's `<a>` link. Clicking them opens the definition panel **and** navigates away from home to `#a13` / `#part-a08`. A reader looking up a word loses their place on the home wall. The term handler needs to stop the card navigation, or those terms should not live inside the link.
- The fixed definition panel can cover text near the bottom-right of the viewport (no backdrop/dimming); closing restores focus. Acceptable, though a reader may want to scroll while it is open.
- Definitions mixing plain English with code/file references is good for an engineer, but "Rust / source reference" lines may intimidate non-developers; maybe visually separate them as a "for developers" footnote.

### Wall and promises layout

- **Six promises:** 3×2 cards on desktop with a red left edge, single column on mobile. Clear headings, quoted "Pain:" lines and linked Parts. One of the clearest parts of the page.
- **Wall:** 4-column grid on desktop, 1 column on mobile; cards have red tag → title → plain description hierarchy. Sections with 5, 6 and 2 cards leave ragged empty grid cells on desktop (a lot of dead space on the right of "On the rail"/"Under the floor"/"The workbench" and second row of "The back office"). It fits the "wall" metaphor, but the uneven rows make scanning the category boundaries slightly awkward.
- The wall card descriptions are where the unexplained acronyms cluster (KYB, POS, AML, MFA, CSRF, mTLS, KMS, SLA, shards, outbox, etc.), so the plain-language promise is weakest exactly in the catalogue of 18 parts; those cards would benefit from either dotted terms (outside the card link!) or slightly plainer wording.
- Minor semantics: heading levels jump from H2 to H4 for the wall bands ("On the rail", "Under the floor", …), and there is an empty H2 in the DOM.
- The legend mentions "preparations show By hand first and a Data Lab tab second"; none are visible on home, so this is a forward-reference that made me wonder where those tabs are.
- Overall visual tone is calm and legible: warm off-white paper background, near-black text, black header bar, red reserved for warnings/red tags, dark-blue links, off-white/outlined cards; good contrast visually and generous line height. The first action button is unmistakable.
