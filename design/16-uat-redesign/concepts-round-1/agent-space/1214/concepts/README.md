# Concepts (Gate A decision)

Hard flow used by all three clickable prototypes: **"The silent bank: recover a 25.000 LYD Sandbox payment, refund 5.000 LYD and make the books and bank statement agree."** Each prototype drives the same five decisions on the same test-server facts (`Barka Mobile`, `USB-C charger`, `25.000 LYD`, `Edfali`, phone `0910000001`, timeout OTP `408408`, late approval in Fake Rails, ledger split `25.000 = 24.000 merchant + 1.000 fee`, and a `5.000` partial refund split `4.800 merchant + 0.200 fee`; exact fixture in `plan.md` §7).

Each prototype is a self-contained, clickable HTML file. Open it in any browser; no server or build is needed. Each page carries a small prototype banner explaining actions are simulated locally; in the real UAT the same buttons act on the test server.

---

## Concept A — **System Atlas** (map-first guided stations with live route progress)

- **Idea.** The home screen is a map of the whole payment system, not a story. A payment's journey is a line of six plain-language places: Checkout page → web gate → safety checks → simulated bank (Fake Rails) → money record (ledger) → queue and admin screens. The learner picks any station on the map (or from search) and performs one real task. Every station screen has the same plain surface: *What this is · Why it matters · Do this · What should happen · How you know it passed · If it did not pass*. A "Route progress" strip lights the places the money has passed through as the system proves each step; a real transaction can be watched travelling through the system. Everything technical lives in one collapsed "For engineers" fold (endpoint, request/response, state change, code path, logs).
- **Main risk.** A map can become decoration or hide the next task. Mitigation: only one next action per screen; "Take the next unfinished station" is always first on the home screen; a list/search view has the same stations; the map strip is plain text with no free-form art; every station is directly linkable and self-contained.
- **Clickable prototype.** [`prototype-a/index.html`](prototype-a/index.html)
- **Cold-reader result.** Two rounds with fresh readers who saw only the screen text (no repo/plan/history).
  - Round 1: FAIL — "green box below" was referenced before it looked like a result, staff/customer role switch was unclear, "operator/staff case" mixed, "edge", "core", "Sandbox", "LYD", "one-time code", "hold/busy link", "test lead" and "PAY-DEMO-25" were undefined or assumed, and the failure path was ambiguous. Fixed: added plain-language definitions, one shared term ("operator case"), explicit result-box/Next-unlock text, role-switch note, payment reference note, test-fixture note, failure path; fixed a prototype text-truncation bug in the test harness.
  - Round 2 (new reader, full screen): **PASS** — identified purpose, action, expectation and pass criteria; only minor vocabulary notes ("UAT", "test fixture", "System Atlas", "map", "plumbing", button label not naming Barka Mobile/USB-C charger, payment link definition, Admin menu). These were fixed in the final screen copy rules (`screens/README.md`): the guide says "test guide (UAT)" on first use, "test setup" instead of "test fixture", defines "payment link" at first use, names the item in the action button, and uses "For engineers" instead of "plumbing". A third reader is not required for the design prototype; the real station cold reads repeat after implementation (`gates/gate-05-cold-reader.sh`).

---

## Concept B — **Field Manual** (task-sheet, document-first)

- **Idea.** No map as the main navigation. The learner gets a clean task sheet with a left-hand outcome, a five-item contents list and a "Where this sits in the system" line. Every section is a numbered manual section: What this is · Why it matters · What to do · What should happen · How you know it passed · If it did not pass. The action travels through one clear button; the test server judges and turns the result box green or red. Engineering detail sits in one fold at the bottom. Learning is by *reading the procedure and doing it*; "system position" is a one-line breadcrumb rather than a visual map.
- **Main risk.** It can drift into a prettier checklist; learners may not build a mental model of how the parts connect. Mitigation: the outcome line and the "Where this sits" breadcrumb stay visible, and every station links to the shared system map; a final capstone asks the learner to follow money end-to-end without instructions.
- **Clickable prototype.** [`prototype-b/index.html`](prototype-b/index.html)
- **Cold-reader result.**
  - Round 1: FAIL — "prototype vs live tool" confusion, "real payment in test mode", undefined "books/bank statement/reconcile/LYD/edge/core/one-time code", "operator case vs staff case", missing where pass appears and what unlocks, "Notes/defect/Check again" controls not visible, "test lead".
  - Fixes: added prototype banner, "test server safe copy", definitions for LYD, core, web gate, one-time code, operator case, payment link busy, books/statement, result box + Next unlock, removed "test lead", added failure path.
  - Round 2 (new reader, full screen): **PASS** — correctly stated purpose, action, expected result, automatic pass rule and unlock; noted only secondary references in the failure path ("Notes", "log a defect", "Check again" controls not visible in plain text; real UI shows them), plus undefined optional engineering terms and "payment link". Final screen copy rules fix those labels (buttons visible in failure fold; "payment link" defined at first use; "For engineers" explained).

---

## Concept C — **Follow the Money** (prediction-first case game)

- **Idea.** A standalone case library with a game loop. Each case gives a real test-server event and asks the learner to predict what the system will do before triggering it; wrong predictions are explained without failing the step; the server still grades pass/fail only from real state. A "Flight recorder" timeline shows what actually happened, and optional trace points reward good predictions. The same system strip shows where the money is. Unsolved cases stay in a case list; a "Free play" button prepares fresh fixtures.
- **Main risk.** Game mechanics can become decoration or hide learning; scoring can punish a newcomer; "case/operator case" terms overload. Mitigation: trace points are explicitly optional and never affect pass; every clue says what it is for in plain language; no lives/timers; the first case is fully guided; "practice case" and "operator case" are always distinguished.
- **Clickable prototype.** [`prototype-c/index.html`](prototype-c/index.html)
- **Cold-reader result.**
  - Round 1: FAIL — many undefined terms (trace points, clues, Sandbox, core, web gate, safety checks, bounce, LYD, double-entry books, hold vs busy link, PAY-DEMO-25), unclear how to select a prediction in plain text, unclear where verdict appears and whether prediction is graded.
  - Fixes: added prototype banner, plain-language definitions, explicit "Pick one of the three choices; the button unlocks after you choose; wrong prediction does not fail the step; server still decides pass", explicit result box/Next unlock, consistent "operator case", failure controls text, "flip = mark payment link busy", "spinner then pending message", stripped undefined "watch".
  - Round 2 (new reader, full screen): **PASS** — predicted and explained correct answer, action, pass criteria and server verdict; noted minor vocabulary ("spinner", "Flight recorder", "of many", trace-points detail, "case" overload, no visible Notes/Check again controls in plain text). Final implementation uses "loading spinner" explained as "Loading indicator", "Flight recorder" described as "optional engineering trace", "one of several practice cases", and shows Notes/Log defect/Check again as visible controls.

---

## Comparison against R2–R6 and recommendation

| Requirement | A: System Atlas | B: Field Manual | C: Follow the Money |
| :--- | :--- | :--- | :--- |
| R2 standalone + system position | **Strongest**: persistent map strip + breadcrumb + direct URL; any station prepares its own fixture. | Strong: breadcrumb + contents, but system position is only text; weaker overview. | Strong: strip + case context, but case list can obscure whole-system map. |
| R3 extreme intuitiveness | **Strong:** fixed 6-block screen, one action, plain terms; cold reader passes after fixes. | **Strong:** numbered manual sections are very readable, but page is longer and more text-heavy. | Good but weaker: prediction choices add cognitive load; terms like case/trace need more explanation; cold reader passed only after more fixes. |
| R4 two depths | **Strong:** one consistent "For engineers" fold with all five artefacts. | Strong: one fold at bottom; identical depth. | Strong: per-clue flight recorder; good trace correlation. |
| R5 no junk/one action | **Strong:** map is functional context; one primary button; no cards. | **Strong:** typographic manual, one button; map absence reduces overview but less clutter. | Medium risk: scoring/clues could feel like game chrome; must keep trace points minimal. |
| R6 complete coverage/failure paths | **Strong:** map places every capability; station proofs + Test Bench cover all 47 capability rows; failure path explicit. | Good: tasks map to capabilities, but no system map makes completeness less visible. | Medium: case library needs careful ordering to guarantee every capability is covered. |
| R9 out-of-the-box | **Strong:** living system map + live route progress/pulse where a real payment travels. | Moderate: excellent manual, but familiar pattern. | **Strongest novelty:** prediction game with real-state grading and flight recorder; riskier for clarity. |

**Recommendation: Concept A — System Atlas.** It best satisfies R2 (every station visibly sits on the system map), R3/R4/R5 (fixed plain-language structure with a real engineering fold), R6 (map + coverage page make every capability visible), and R9 (live route progress from a real triggered payment is a new teaching device that directly explains a payment gateway). Concept C is the boldest alternative if the user wants a game-first experience; Concept B is the safest document-first fallback. **Gate A: await user selection before Step 3 is final.** If the user chooses B or C, only the shell/navigation parts of Step 3 change; the fixed screen-copy contract and all station facts/folds remain reusable (each concept uses the same six-block plain surface and the same proofs).

---

## Reuse disclosure (R1)

Nothing from the old 18-act story, characters, act/step prose, card layout, parity labels, known-bug register, or old `StoryView` UI is carried over by default. Reused items and reasons (for explicit approval at Gate A):

| Reused item | Reason |
| :--- | :--- |
| Legacy Data Lab action **IDs** (`cli-*`, `sbx-*`, `fr-*`, `pg-*`) | They are stable addresses over the 27 required capabilities; R7 says no capability may be dropped, and keeping IDs preserves traceability while all labels, descriptions, screens, request builders and execution are rewritten. |
| Factual technical identifiers: provider codes (`edfali`, `sadad`), phone `0910000001`, test OTP magic inputs (`408408`), account identifiers (`dev-admin@payment-gateway.local`, `dev-checker@payment-gateway.local`, `dev-merchant@payment-gateway.local`) | They are properties of the running Rust test environment, not design copy. |
| Test-server stack and existing Rust endpoints | Ground truth; new UAT consumes real APIs/DB, not mocks. |
| XML/HTML prototype structures are new; three concepts are built from scratch | R1; no old UAT code copied into prototypes. |
| The new fixture names `Barka Mobile` / `USB-C charger` / `25.000 LYD` | New teaching fixture, not old cast; chosen to make the silent-bank flow concrete. |

Old UAT was not reused; its replacement is described in `plan.md` and `screens/`.
