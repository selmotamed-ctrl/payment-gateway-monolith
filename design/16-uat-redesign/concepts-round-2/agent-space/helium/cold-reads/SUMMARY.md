# Blind Cold-Reader Transcripts Summary & Verdicts

- **Author model:** Gemini Helium (XHigh)
- **Cold-reader model:** Fresh zero-context `research` subagents inheriting **Gemini Helium (XHigh)** — **`same-family reader — human spot-check recommended`**
- **Isolation:** Each reader saw ONLY the rendered `1440×900` PNG screenshot + visible `innerText` `.txt` of ONE stop at a time (`#case-a` cold first → `#case-b` → `#home`), never raw HTML, Markdown, `glossary.json`, `system-index.json`, or `README.md`.

## Calibration Canary (`canary.png` + `canary.txt`)
- Subagent `2691b840-32e7-494a-8933-d29eec5a4101`
- **VERDICT: FAIL** — *"Zero real context, verbatim-duplicated circular filler, undefined jargon/noun soup, a pre-baked `GREEN (simulated)` status with a rubber-stamp `Run & Pass Scenario` auto-pass button, no real-state proof, and the vague failure line is completely missing from the PNG."*

## Progression Ledger (All Runs Preserved Honestly)

| Prototype | Pass | Subagent ID | Stop | Verdict | Key Finding / Action Taken |
| :--- | :--- | :--- | :--- | :---: | :--- |
| `concept-1-clearinghouse` | R1 | `911b7fe6` | `#case-a` | FAIL | Missing Checkout link, double `"If a check fails:"`, unlabeled `24+1` split, unactionable `Check guess`. Fixed. |
| `concept-2-docket` | R1 | `894e3334` | `#case-a` | FAIL | Double `"If falsified:"`, missing Checkout link, spoiled quiz, `ticket`/`case` drift. Fixed. |
| `concept-3-interlock` | R1 | `a9848a26` | `#case-a` | FAIL | Missing Checkout link, mismatched SVG relay vs meter rows, double `"If faulted:"`. Fixed. |
| `concept-4-tape` | R1 | `e394db13` | `#case-a` | FAIL | Blank T3/T4 lanes, double `"If failed:"`, `Paused`/`BEFORE` drift, `Check guess` without choices. Fixed. |
| `concept-1-clearinghouse` | R2 | `fe60a96a` | `#case-a` | FAIL | `Confirm API` lacked Fold 2 pointer & idempotency-key capture note. Fixed. |
| `concept-2-docket` | R2 | `995c9217` | `#case-a` | FAIL | Same `Confirm API` / DevTools key gap; quiz below steps. Fixed (moved quiz above steps). |
| `concept-3-interlock` | R2 | `13ad4dda` | `#case-a` | FAIL | Same `Confirm API` / `0.000` vs `25.000` timing label & 3 conflicting names. Fixed. |
| `concept-4-tape` | R2 | `1ec3bb57` | `#case-a` | FAIL | Same `Confirm API` gap, link vs glossary underline collision. Added `?` suffix + Fold 2 cue. |
| `concept-1-clearinghouse` | Final | `32fbb0d6` | `#case-a` / `#case-b` / `#home` | **PASS / PASS / PASS** | Minor polish nits logged for post-Gate-A planning (DevTools header name, `MLRO` expansion, drop `"Migration parity removed"` on `#home`). |
| `concept-2-docket` | Final | `7958ffdc` | `#case-a` / `#case-b` / `#home` | **PASS / PASS / PASS** | Minor polish nits logged (`Claim`/`Case` collision, tighten `#home` so `SYS-16` fits above 900px, drop `"Gate A"` note). |
| `concept-3-interlock` | Final | `62b34241` | `#case-a` | **PASS** | Minor nits (`slot hold` vs `locked`, `"Hold Before Re-Charging"` phrasing). |
| `concept-3-interlock` | Final | `62b34241` | `#case-b` | FAIL | Broken `404 or 403?` with `Yes/No` buttons, `"Two cutoff switches"` vs 4 boxes, missing tagline, `<main>` focus ring. Fixed. |
| `concept-3-interlock` | Re-test 1 | `260976b3` | `#case-b` | FAIL | Step 4 lacked actor role, Fold 2 cue, and `TIPPING_OFF_AML_CASE_CONFIDENTIAL`. Fixed. |
| `concept-3-interlock` | Final | `65f20f2a` | `#case-b` | **PASS** | Clean standalone pass; minor nit on Live AML case-ID sourcing & row-3 code label. |
| `concept-3-interlock` | Final | `62b34241` | `#home` | **PASS** | Clean bus map; polish items: green-node legend, hide Rust anchor paths behind Fold 2, explain `SYS-03` placement. |
| `concept-4-tape` | Final | `e3694977` | `#case-a` | **PASS** | Clean tape & proof; minor nit: add Operator lane for `Inquire`. |
| `concept-4-tape` | Final | `e3694977` | `#case-b` | FAIL | Misaligned `Step 2 · ROLE GATE` over `AML var draft`, dead `Admin Edge: Ready` ×4, `[No]` wrap. Fixed. |
| `concept-4-tape` | Re-test | `39e9056a` | `#case-b` | **PASS** | Clean standalone pass; minor nit: Step 4 Fold 2 pointer & `Settings` link. |
| `concept-4-tape` | Final | `e3694977` | `#home` | **PASS** | Clean dot matrix; polish items: add `MERCHANT` actor column, rename `Catalog` cell, remove insider footer notes. |

*Full raw subagent conversation logs reside in the harness transcript directory under the IDs above.*
