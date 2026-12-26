# UAT Redesign Concepts & Cold-Reader Comparison — Helium (GATE A)

**Date:** 2026-12-22
**Shared hard flow prototyped:** Act 7 / Act 9 Chaos Recovery — *"A customer tries to pay 25.000 LYD, the bank goes silent mid-way (`UNKNOWN`), and the gateway safely recovers without double-charging."*
*(All 3 HTML prototypes are offline design artifacts labeled clearly as prototype replays. In the built app, every action calls the real `core-sandbox` / `fake-rails-rs` / PostgreSQL endpoints.)*

---

## The Three Concepts

| Concept | Prototype | How a Person Learns | Main Risk |
| :--- | :--- | :--- | :--- |
| **1. Live Packet Observatory** *(Recommended)* | [concept-1-observatory.html](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/helium/concepts/concept-1-observatory.html) | Triggers real actions and **watches a payment travel across the 5 real layers of the system** (Customer → Front Door → Gateway Brain → Fake Bank → Money Notebook). Clicking any box explains what it did; automatic checks judge pass/fail from real state underneath. | Highest backend wiring effort for live traces; must stay clean on non-payment steps (settings, reports, CLI gates) rather than forcing fake animations. |
| **2. Single-Focus Mission Runbook** | [concept-2-runbook.html](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/helium/concepts/concept-2-runbook.html) | Follows **one crisp, calm instruction at a time** (aviation checklist / IKEA manual) in a single centered column, with automatic verification and closed engineering folds. | Least visual intuition for multi-service architecture — an engineer must still mentally picture how portals, edge BFFs, cores, Fake Rails, and the ledger connect. |
| **3. On-Call Case File Game** | [concept-3-casefile.html](file:///home/salem/payment-gateway-monolith/design/16-uat-redesign/helium/concepts/concept-3-casefile.html) | Plays the **on-call engineer solving incident mysteries**: reproduces a safe break, faces a realistic A/B decision (including safe wrong-guess feedback), recovers, and collects verified evidence. | Tone risk for senior engineers and regulatory areas (`AML`, `CBL`, `MT940`); 60+ capabilities become forced/repetitive as mysteries; unbridged gap between cute metaphors and real APIs. |

---

## Comparison Against R2–R6

| Requirement | Concept 1: Live Packet Observatory | Concept 2: Mission Runbook | Concept 3: Case File Game |
| :--- | :--- | :--- | :--- |
| **R2 — No mid-story (standalone + system map)** | **Best.** Compact system-map pills + 5 live actor boxes show *where* you are and *how* services connect, even from a direct link. | **Good.** Clean breadcrumb & progress bar, direct link works, no visual architecture map. | **Weak.** No visual map of other districts/cases or service layers. |
| **R3 — Extreme intuitiveness** | **Strong.** Both day-one engineer & child instantly grasped the 5-box journey and safety story. | **Strong.** Ultra-readable single column; happy path effortless for both audiences. | **Mixed.** Fun story, but vague initial expectation and no real-system bridge. |
| **R4 — Two depths (plain surface + engineering folds)** | **Best.** Plain actor names bridge straight into real services (`Front Door` → `checkout-edge`, `Money Notebook` → `ledger`), with live HTTP/log trace in folds. | **Good.** Clean `"Behind the hood"` fold, though disconnected from a live box-by-box trace. | **Weakest.** Simplifications hide real terms (`Money Notebook` never mapped to `ledger` even in blueprint fold). |
| **R5 — No junk / one obvious next action** | **Strong.** Single stage, 1 primary button, 1 flat checklist (needs slight vertical tightening so all 3 checks + failure link fit in 1440×900). | **Strongest.** Calmest, lowest-density layout. | **Strong.** Clean centered card (needs button emphasis & Replay placement fixes). |
| **R6 — Complete coverage (incl. failure paths)** | **Best.** Naturally handles payments, chaos, KYB quarantine, AML 403 isolation, maker-checker, sharded ledger, backups, and Evolution v2. | **Good.** Very natural for config/report/CLI steps. | **Weak at scale.** Works brilliantly for ~8–10 failure scenarios, clunky for settings/tables/reports. |

---

## Independent Cold-Reader Results (Zero Repo/Source Access)

Three fresh subagents rendered each HTML prototype in headless Chromium at `1440×900`, seeing only the pixels and `innerText` (no HTML source, no repo, no plan).

| Concept | Q1: What is this for? | Q2: What will the button do? | Q3: What should happen? | Q4: Pass/Fail & what if it fails? | Top Fixes Caught by Cold-Readers (Mandatory for Step 3) |
| :--- | :---: | :---: | :---: | :---: | :--- |
| **Concept 1 (Observatory)** | **PASS** | **PASS** | **PASS** | **FAIL** | Keep all 3 auto-checks + a 1-line inline `"If a check fails..."` link **above the 900px fold**; make clicking a box open a visible inline popover/ring (not silently update a closed fold); fix exact button label (`"Check with bank & finish payment"`, not `"Ask bank again"`); display `Payment ID` with copy button; explain `LYD` 3-display / 4-storage + `drift` upfront; unify names (`Fake Bank (Fake Rails)`, `Money Notebook (Ledger)`); show `VERIFYING` briefly; make `"Next: 5. Books & Payouts"` a real button; fix step counter clarity. |
| **Concept 2 (Runbook)** | **PASS** | **PASS** | **PASS** | **FAIL** | Same hidden/incomplete Q4 failure guidance (missing Step 3, unlinked Operator Cases / defect tracker); 4-way noun drift (`money`/`notebook`/`ledger`/`journal_entries`); unclickable breadcrumbs & `"Next mission"`; previous step's green banner placed inside the *next* step's active card; precision jump (`25.000` → `25.0000`) & undefined `drift`/`edfali`. |
| **Concept 3 (Case File)** | **PASS** | **PASS** (weak) | **FAIL** | **FAIL** | Initial screen hides expected post-click state; Option A (wrong trap!) accidentally has a brighter purple border than Option B; clue #2 silently mutated between Step 3 and Done; dead-end completion screen (`Replay` buried inside error fold as a bullet); primary buttons looked dim/flat; unbridged metaphors (`Money Notebook` never mapped to `ledger`). |

**Cold-reader screenshot directories:**
- Concept 1: `/home/salem/.gemini/antigravity-cli/brain/43c27b76-ac94-46df-b771-905f4bb8700d/scratch/cold-reads/c1/`
- Concept 2: `/home/salem/.gemini/antigravity-cli/brain/c5117d42-c221-4ac6-8e33-ed6266c11f28/scratch/cold-reads/c2/`
- Concept 3: `/home/salem/.gemini/antigravity-cli/brain/38a0a35e-af27-4622-a365-bfe80a6efb01/scratch/cold-reads/c3/`

---

## Recommendation

**Pick Concept 1 — Live Packet Observatory**, incorporating two narrow strengths from Concepts 2 & 3 *without* adding clutter:
- From **Concept 2:** Use the ultra-calm single-column layout inside steps that are pure config/report/CLI checks (where a 5-box payment pipe adds no value).
- From **Concept 3:** Include **one** safe optional wrong-turn explanation on critical safety rules (e.g., `UNKNOWN` double-charge risk, `maker = checker` refusal, AML `403` isolation / anti-tipping-off).
- **Mandatory baseline from Step 1 + Cold-Reads:** Fix all 7 Data Lab root causes, remove obsolete TS/Rust migration parity (while renaming/keeping the 6 real Rust `*_parity.rs` tests and reclassifying the 63 UAT `PARITY` checks), add real URL deep linking, replace Unicode emojis with inline SVGs (zero tofu boxes), unify `LYD` 3-display / 4-storage explanation, make every table responsive, and ensure every step passes the cold-reader Q1–Q4 gate above the fold.
