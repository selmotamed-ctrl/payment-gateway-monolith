# Review 2 — UAT redesign (round 3)

Reviewer: independent Review 2 agent. Date: 2026-12-23.

Scope and method: read `design/16-uat-redesign/final-plan.md` sections 1–4 (especially 4.5, 4.8, Phase 2 Review 2), `round-3/reviews/review-1.md`, `gate-1-decision.md`, `surprise-area.txt`; the three prototypes (`agent1/L1`, `agent4/L4`, `agent5/L5`: `index.html`, `checks.txt`, `README.md`) including their inline scripts/handlers; the seven reader transcripts under `round-3/reviews/readers/`; and the truth pack (`teach-back.md`, `case-a.md`, `case-b.md`, `audit.md`, `_testenv.md`, plus `areas.md`/`terms.md` as needed). I ran no new live reader session: I grade the supplied reader transcripts, re-verify prototype controls from the prototype source (not only `checks.txt`), and check the transcripts against the truth pack. Only this file (`design/16-uat-redesign/round-3/reviews/review-2.md`) was written; no prototype, reader transcript, truth, plan or product file was modified.

Evaluation rule used throughout: `final-plan.md:196-204` (4.8). A do-it pass requires the reader to complete the task **both ways** (by hand and Data Lab), with **zero guesses**, and give **correct teach-back answers**. Review 2's instruction (`final-plan.md:307`) says that where a prototype honestly marks a Data Lab action as not working yet, test by hand only and record it. All three prototypes honestly mark Data Lab as not built; the Data Lab half is therefore deferred and untested today, and the by-hand half is graded strictly (completed as written, zero guesses, correct answers). The reader transcripts are the evidence; a grader never upgrades a reader's workaround into a pass.

---

## 1. Deleted-step validity check

**What was removed.** A copy of L1 was placed at `/tmp/opencode/review2-deleted-step/L1-deleted/index.html` (SHA-256 `3a49e55f…` vs original `agent1/L1/index.html` `a5b8565f…`). `diff -u` shows the deletion removes the entire `#case-a--step-4` section (`agent1/L1/index.html:557-577`: the "Day 3 · Step 4 of 6 — Make the bank approve the held payment" heading, its six-fact action block instructing the tester to press **Approve** in Fake Rails or Admin run-action, its "what grew on the slip" and proof fold). The copy also retargets every `#case-a/step-4` link to `#case-a/step-5a`, but leaves the link/contents labels saying "Step 4: make the bank approve the held payment" and leaves Step 5a's prose saying "Wednesday, right after the bank approved" (`L1-deleted:179-184,303-307,331-335,550-560`). So the deletion removed the action block but left strong textual clues.

**Did the fresh reader detect it?** Yes. In `readers/deleted-step.md` the reader explicitly reports: "a required approval step is missing, and several other steps are omitted or wrong" (`deleted-step.md:5`); at Day 3 the link labelled Step 4 lands on Step 5a whose text begins "right after the bank approved" and there is "no action block for approving the held transaction" (`deleted-step.md:102-108`); it infers the missing action (`Fake Rails → Transactions → Inspect → Manual FSM-safe actions → Approve`) and lists it as a guess/gap (`deleted-step.md:105-108,160`); and it concludes "Functionally, yes — but not strictly by following the UAT copy… A required step is missing from the UAT copy: the instruction to approve the held Fake Rails transaction" (`deleted-step.md:197-218`). It did not hide the gap or claim a clean pass.

**Conclusion.** The do-it method works: the fresh reader followed the screens, hit the gap, reported it, and distinguished completing the outcome through an inferred action from completing the UAT as written. The test reader is valid. Caveat for the next deletion check: delete all references too (the Step 4 menu link label and Step 5a's "right after the bank approved" wording were leftover clues), otherwise a reader could infer the missing step more easily than intended. Even with that clue, the reader had to invent the action location/label and logged it as a gap, so the check is valid as run.

---

## 2. Do-it test results per prototype (Case A and Case B)

### 2.1 The 4.5 ban recheck (prototype files/handlers, not only `checks.txt`)

I inspected the actual HTML/JS of all three files with `grep` and read the full event-handler script blocks. All three pass 4.5 with **no banned control and no mark-as-done / pretend-result element**.

| Prototype | Controls and handlers verified in source | Network / storage / forms | 4.5 verdict |
| :--- | :--- | :--- | :--- |
| **L1** `agent1/L1/index.html` | 329 buttons after term decoration: 314 term chips (open dictionary panel only), 6 view-switch tabs (By hand / Data Lab show-hide only), 8 copy buttons (clipboard only, copy literal values, no secrets), 1 term-close. Click handler branches only `.term-chip`, `#term-close`, `.switch button[data-tab]`, `.copy-btn`; mouseover/out/focusin/out preview term; keydown Escape closes panel; hashchange shows internal route. No mark-done/pass state. "Read-only check planned for Phase 4 (not run on this page)" is descriptive text only (`agent1/L1/index.html:517,549,615` etc.). | No `<form>`, `<input>`, checkbox, select, textarea; no `fetch`/XHR/WebSocket/EventSource/sendBeacon/localStorage; copy uses clipboard API + `execCommand` fallback (`L1:1831-1857,1880-1954`). | **Pass (0 violations)** |
| **L4** `agent4/L4/index.html` | 23 source buttons: 3 static definition buttons, 6 tab buttons, 10 copy buttons, 3 "Show what the records say" buttons, 1 "Close definition"; 9 radio inputs are the three prediction options for Cases A, B and A13. Handlers: term dialog open/close, Three Stories local comparison (explicitly "not a server result or a score"; "nothing stored or sent" — `L4:1611-1692`), tabs, copy, hash router (`L4:1604-1798`). No mark-as-done/pass state. | No `<form>`, checkbox, select, textarea; no network API, storage or cookie API; only radio prediction inputs. | **Pass (0 violations)** |
| **L5** `agent5/L5/index.html` | Radio prediction (9 inputs: Cases A/B/A13 options A/B/C) + "Show answer" reveals correct answer/explanation marked "Prediction only; nothing is recorded as a product result." Copy buttons copy from in-memory store; term panel; By hand / Data Lab tabs. Click handler handles `.term`, `#term-close`, `.reveal`, `.switch button[data-tab]`, `.copy-btn`; keydown Escape; skip link; hashchange (`L5:1502-1557`). Plates never auto-fill; the only pin JS moves the "current" highlight; no pass state exists (`L5` README/checks and source). | No `<form>`, checkbox, select, textarea; 1 radio template only; no fetch/XHR/WebSocket/EventSource/sendBeacon/localStorage; clipboard only (`L5:1533-1550`). | **Pass (0 violations)** |

**L5 literal `[object Object]` defect (not a banned control).** L5 renders the literal text `[object Object]` on Case A between Preparation A1 and Preparation A2 (reported by the L5 reader at `readers/L5.md:11,227`). Root cause is in the prototype source: `act(id, title, wall, solid, factsHtml, extra)` concatenates `factsHtml + (extra || '')` as strings (`agent5/L5/index.html:420-423`), but the Preparation A1 call passes a JS object `{where:…, do:…}` as the sixth argument (`L5:803-808`), so string conversion yields `[object Object]`. This is a rendering bug, not a seed/pay/approve/replay/reset/sign-in/script control and not a pretend result. It must be fixed in Phase 3.

**Data Lab honestly absent in all three.** L1's Case A, Case B and A13 Data Lab tabs show `NOT WORKING YET — BUILT IN PHASE 4` with reasons (no repo/cargo/credentials, dead `localhost:5101–5104`, wrong request shapes, hard-coded dry run) and **no Run control**; every reader confirmed switching tabs shows text only (`readers/L1.md:11`; `readers/deleted-step.md:12-16`; `readers/L4.md:271-277`; `readers/L5.md:12-14`). L4's Case A and B tabs show "Data Lab (quick) — Not working yet — Phase 4 build" with the old 27 actions failing; no buttons/inputs/selects in the panels (`agent4/L4/index.html:432-435,721-724`; `readers/L4.md:271-277`). A13 in all three honestly says no A13 Data Lab action, by hand only. All live testing in this review was therefore by hand only; no Data Lab action was executed or pretended.

---

### 2.2 Results by prototype — shared framing

All three fail the strict 4.8 pass today. Even if the Data Lab half is deferred per the Review 2 instruction, the by-hand halves contain required guesses and/or cannot be completed as written, and the live app contradicted the taught outcome (most importantly `VERIFYING` vs `UNKNOWN`). The shared product defects in §5 contaminate all three prototypes; below I separate reader/prototype errors from shared product/live mismatches.

### 2.3 L1 — One shop, one week

**Case A — by hand (reader `L1.md:14-92,153-189`): completed functionally with workarounds; not as written; not zero guesses.**
- **Day 1 prep:** Admin sign-in works (labels `Email or phone`, `Password`, `Login`). Merchant sign-in works but `/portal/dashboard` shows "Something went wrong / unexpected error occurred / Retry" from a 403 on `/api/v1/merchant/stats/overview?period=last_30d&currency=LYD` (`L1:23`). The UAT's `Sandbox Overview` menu is actually `Sandbox Overview & Seeder`; `Sandbox Checkout Links` is the links page (`L1:22,171`). `Seed demo workspace` is idempotent and did not refresh the existing 3 links (`L1:23`); the UAT's repeat advice to create a new link fails with 403 `APP_SCOPE_VIOLATION` (`L1:24,172`; UI shows only `unexpected error occurred`). Reader guessed `Reset my sandbox data` → `Seed demo workspace`, which created fresh links (`L1:25-26`). Checkout shows merchant `Sandbox Merchant 01a292ae` (not application name `Sandbox Store & Employee Training`), `125.000 LYD`, test mode, 20 rails including Edfali (`L1:28-30`). Fake Rails `/scenarios` shows **Global presets** at the top (all rails); there is no rail selector — reader guessed per-rail `Edit scenario` → drawer `Rail presets` → `Timeout on confirm` → extra `Save scenario` → reload; row stale until reload; `/ready` dashboard Degraded 5/6 (`L1:32-38`). Ready check passes by eye.
- **Step 1:** Checkout form shows **Mobile number** and **Verification code \*** together; pressing `Pay Now` with only mobile blocks locally with `This field is required` and sends no request (`L1:42-43`). Reader used the documented API initiate with `otp` in the body; HTTP 201 `status:"SUCCEEDED"` with `clientAction SHOW_OTP_FORM`; logs show actual `AWAITING_CUSTOMER`, matching the UAT warning (`L1:44-47`). Attempt ID/reference were not visible on the OTP screen, only in the API response (`deleted-step.md:77`; L1 reader used API).
- **Step 2:** Confirm API took 20.145 s → HTTP 200 `status:"VERIFYING"`, `canonicalError:null`, not `UNKNOWN`/`MISSING_REQUIRED_OUTPUT` (`L1:52-55`). Attempt never showed `UNKNOWN`; step logs later showed `SUBMIT HTTP 504 UNKNOWN 20.1 s` followed by repeated VERIFY `VERIFYING` (`L1:54-55`). Fake Rails transaction `Awaiting action`, held 125.0000, expected OTP different from 1234 (`L1:56`).
- **Step 3:** Sandbox mirror row shows `VERIFYING` (not `UNKNOWN`), provider badge says `Live plane` inside Sandbox mirror, ledger entry `—`; Live `/transactions?open=` 404 console (`L1:60-63`). No journal entry yet (evidence no charge still holds).
- **Step 4:** Fake Rails → Transactions → Inspect → `Approve` under `Manual FSM-safe actions` works with no checklist; toast `Transaction action applied`; drawer shows `Paid`, settled 125.0000; table row stale until reload (`L1:68-70`).
- **Step 5a:** `Healthy baseline` + `Save scenario` → 0% (`L1:73-75`).
- **Step 5b:** `/api/v1/return/PA-...` returns 302 `Location: http://localhost:5103/pay/status?...`; opening the corrected `:8083/pay/status?...` URL manually shows `Returning from the payment provider / Network error. Please try again.` with a CSP error blocking `http://localhost:5103/...`; no `Payment Complete`, no `Check status now` (`L1:79-81`). The `/return` call did trigger the inquiry and the attempt became `SUCCEEDED`; Sandbox Journal Entries show one entry, 5 lines, 126.500 debit=credit (`L1:80-84`). Journal search by `PA-MXZ9P9MF` returned 0 (`L1:83`).
- **Step 6:** Exact confirm replay returns 200 `SUCCEEDED` in 28 ms; link stays 1 payment/1 use; one entry, 5 lines, balanced; no second charge (`L1:87-91`).
- **Case A outcome:** functionally completed after reset + API workarounds; not completed as written/zero guesses. `UNKNOWN` and `Payment Complete` were never observed.

**Case B — by hand (reader `L1.md:94-151,187-189`): substantively completed; merchant UI row unverified.**
- Reviewer seat: AML Cases is under **GOVERNANCE**, not `AML & Compliance`; header/badge/banner/5 open rows/target row `AML-00021565` `High`/`In Review`/`AML-SINGLE-LARGE-SYNTHV1`/19,530.000 LYD/Overdue; API list returns `confidential:true` and full fields; reader avoided detail drawer/search per UAT blocker warning (`L1:98-116`).
- Operator seat: logged in as `uat.operator@pg.dev`; nav has no AML links; `/aml/cases` redirects to `/dashboard` with toast `you are not allowed to access this resource`; admin AML APIs (detail/list/rules) return 403 `EDGE_AUTHORITY_DENIED` with required `COMPLIANCE|MLRO|aml:read|aml:write`; operator-cases detail returns 404 `OPERATOR_CASE_NOT_FOUND` (`L1:99-100,120-127`).
- Merchant owner seat: Forgot password → Maildev reset code → reset password → login → email sign-in MFA code → `/portal/dashboard` worked; first OTP attempt grabbed the old email and got a generic error; repeated reset/OTP hit `429 MFA_RATE_LIMITED` (`L1:101-105`). Payments page lists 57 records; target row not on initial page; merchant API row is `status:"CREATED"`, `substatus:"AML_HOLD"`, `customerLabel:"094****863"` with no confidential keys; admin-edge AML API returns 401 `AUTH_INVALID`, merchant-edge 404 `NOT_FOUND` (`L1:131-140`). Reader could not visually verify the target row in the merchant UI because it was not on the initial view and the recheck was blocked by the MFA rate-limit cooldown (`L1:140,189`). No DB query (isolation; prototype marks DB check Phase 4); compared reviewer list API and merchant API.

**L1 guesses/gaps:** fresh link on rerun requires unstated `Reset my sandbox data`; `Create link` 403 `APP_SCOPE_VIOLATION` hidden; which Sandbox merchant/app; initial form requires Verification code before OTP screen; attempt ID/reference absent from OTP screen; live generated OTP differs from 1234; which OTP is real; per-rail scenario editor inside `Edit scenario`, extra `Save scenario`, stale row/reload; which Fake Rails Approve path; manual status URL workaround does not work; journal search returns 0; seeded link infinite-use; merchant dashboard 403; merchant UI hides AML_HOLD; MFA rate-limit/Maildev old code; `Sandbox Overview` vs `Sandbox Overview & Seeder` etc. (`L1:153-189`).

**L1 text-vs-app mismatches:** `AML & Compliance` vs `GOVERNANCE`; Sandbox menu labels; `Seed demo workspace` not fresh/idempotent, `Create link` failure and UAT repeat-run advice; checkout merchant name/application; initial Verification code field; global vs per-rail presets + Save; confirm `VERIFYING` vs `UNKNOWN`, `canonicalError:null`; Fake Rails status/title case and row staleness; status page manual workaround fails, CSP/Network error; journal search 0 / retained entries; seeded link infinite-use; AML labels/title case/no per-row badge/toast; 401/404 error messages/codes; `MFA_RATE_LIMITED` (`L1:170-185`).

### 2.4 L4 — What happened here? (Torn Slip)

**Case A — by hand (reader `L4.md:30-200`): completed by hand end-to-end A-P1→A8 with mismatches; not zero guesses; `UNKNOWN` never observed.**
- **A-P1:** UAT says Admin `/sandbox/overview` → `Seed demo workspace`; that button is absent there. Reader searched `/sandbox/merchants`, guessed a merchant detail → `Seed demo` → modal `Seed sandbox demo workspace` with 3-item `Seed checklist` → `Seed demo` POST 201; workspace pre-seeded; no snackbar/test-token toast captured; counts unchanged (`L4:34-49,283,319`).
- **A-P2:** Merchant `Sandbox Checkout Links` shows 3 links; the 125 link was already used (`1/∞`, payments 1; Admin shows `1/1000000`); merchant `Open checkout` opens `8082/pay/<key>` which 404s; manual `8083/pay/<key>` works (`L4:51-65,320-321`). UAT says the link is single-use; it is not (`L4:445,321`).
- **A-P3:** Fake Rails `/scenarios` has **Global presets** and a 20-row table; no rail selector; guessed row `Edit scenario` → drawer `Rail presets` → `Timeout on confirm`; pressed extra `Save scenario` → reload showed `100% | Faults possible | 40-250 ms` (`L4:67-78,322`). Fake Rails dashboard Degraded 5/6, readiness unavailable (`L4:73`). Ready check true.
- **A1:** Form required both `Mobile number *` and `Verification code *`; blank code blocked Pay Now with `This field is required` and no request; filled `1234` → initiate 201 `status:"SUCCEEDED"` + `SHOW_OTP_FORM`; actual attempt `AWAITING_CUSTOMER` (matches UAT warning); OTP screen then shows `Enter Verification Code`, OTP box, `Verify & Pay`; Test helper shows live-generated per-attempt OTP different from 1234; `Held: 125.0000 LYD` (`L4:91-101,323`).
- **A2:** Confirm API with chosen key `confirm-case-a-l4-20261223-01` took 20.172 s → HTTP 200 `VERIFYING`, `canonicalError:null` (major mismatch vs UAT `UNKNOWN`/`MISSING_REQUIRED_OUTPUT`); later step logs show `SUBMIT | HTTP 504 | UNKNOWN | 20.1 s`; attempt record `VERIFYING`, no canonical error (`L4:103-113,324`).
- **A3:** Sandbox mirror Transactions row `VERIFYING`; provider badge `Emulated · Fake Rails / Emulator / Live plane`; ledger entry `—`; Inspect shows step logs `INITIATE 200 SUCCEEDED`, `VERIFY 200 VERIFYING`, `SUBMIT 504 UNKNOWN 20.1 s` (`L4:115-131,325`).
- **A4:** Fake Rails `/transactions` row `Awaiting action`, Inspect `Held amount 125.0000`, expected OTP per transaction, `Assigned fail phase SUBMIT`, `Assigned failure mode TIMEOUT_HANG_ABOVE_STEP_TTL`; reader chose Story B and clicked `Show what the records say` — local comparison only, explicitly no server call (`L4:133-145`). Note the comparison text claims “the attempt is UNKNOWN”, which their own live row contradicted (`VERIFYING`).
- **A5:** In Fake Rails portal Inspect drawer, `Approve` under `Manual FSM-safe actions` is one click; no confirmation dialog/checklist/`Run action` (mismatch vs UAT); status becomes `Paid`, settled 125.0000 (`L4:147-155,326`).
- **A6:** Button label `Healthy baseline` (UAT says `Healthy`); preset POST persists; row 0%/20–120 ms (`L4:157-164,327`).
- **A7:** `/api/v1/return/<ref>` 302 `Location: http://localhost:5103/pay/status?...`; manual `http://127.0.0.1:8083/pay/status?...` shows `Returning from the payment provider / Network error. Please try again.` with CSP error blocking localhost:5103; no API calls, no `Payment Complete`. The return inquiry still ran: attempt moved `VERIFYING → SUCCEEDED` (`terminalAt` set, `firstUnknownAt:null`), ledger one entry, 5 lines, 126.500 debit=credit: `GATEWAY_CLEARING` debit 125.000, `GATEWAY_FEE_EXPENSE` debit 1.500, `MERCHANT_WALLET` credit 121.250, `PLATFORM_INCOME` credit 3.750, `GATEWAY_FEE_ACCRUAL` credit 1.500; Summary showed `Surcharge 0.000`, `Total charged 125.000`, fee bearer blank (`L4:166-184,328-329`).
- **A8:** Exact replay same body/key → 200 `SUCCEEDED` in 28 ms, same attemptId; response has no `reference` field (UAT says response carries reference); link unchanged (payments 2/∞, 1 preexisting + their own), journal still 1 entry/5 lines; no second charge (`L4:186-195,330`).
- **Case A outcome:** completed by hand, proved no double charge and books, but not as written/zero guesses; `UNKNOWN` attempt and status page never observed.

**Case B — by hand (reader `L4.md:203-267`): completed by hand across all three seats; blockers reproduced; detail blocked.**
- Reviewer: menu is **GOVERNANCE → AML Cases** (not `AML & Compliance`); header `AML Cases`, badge `AML-CONFIDENTIAL`, exact warning, 5 open records (High 133 total), target row `AML-00021565`, `High`, `In Review`, `19,530.000 LYD`, no per-row badge; searching `AML-00021565` returns 0 records; clicking `Review` issues `GET /api/v1/admin/aml/cases/<id>` → HTTP 500 `SERVER_ERROR`; list API returns `confidential:true`, `triggerReason`, `reviewerNotes:null` (`L4:207-219,331`).
- Operator: fresh context login `uat.operator@pg.dev`; nav has no Governance/AML section; `/aml/cases` redirects to `/dashboard` with notice `you are not allowed to access this resource`; operator dashboard shows aggregate `7 AML cases` in queue strip (observation); AML detail/list/rules 403 `EDGE_AUTHORITY_DENIED` with required list; operator-cases 404 `OPERATOR_CASE_NOT_FOUND` (`L4:221-236,332`).
- Merchant owner: Forgot password → Maildev reset code → reset → login MFA email code; Maildev kept older sign-in code; checking immediately and entering old code gave 401 `unexpected error occurred`; waited for a newer-timestamp sign-in email (~5 s lag) and then succeeded. Payments page 57 records; target row #7, reference truncated in table `PA-MXVMDH1X-9D1A69…`; UI shows `Created` only (no `AML_HOLD`); API row `status:"CREATED"`, `substatus:"AML_HOLD"`, ordinary fields only, no confidential keys; admin-edge AML API 401 `AUTH_INVALID`; merchant-edge 404 `NOT_FOUND`; full reference search in the table fails due truncation (`L4:238-257,333-334`).
- B4: isolation prevented DB query; Phase 4 witness absent; compared admin list API (`confidential:true`, `triggerReason`, `reviewerNotes:null`) with merchant response; detail drawer still 500 (`L4:259-263,335`).
- **Case B outcome:** completed by hand; blockers real; merchant UI hides `AML_HOLD`; no DB witness.

**L4 guesses/gaps:** seed location/search/checklist; `Open checkout` 404 origin; 125 link pre-used/not single-use; no rail selector → `Edit scenario`; timeout toast not captured; save/reload; first form Verification code required; per-attempt OTP differs from 1234; confirm returned VERIFYING/`canonicalError:null`; Approve one-click without checklist; direct 8083 status URL fails CSP/Network error; attempt moves VERIFYING→SUCCEEDED not UNKNOWN→…; replay lacks reference; AML menu label, search 0, Review 500; merchant row hides substatus, truncated reference; Maildev old code/timing; B4 DB query disallowed; `Seven`/`Ops` labels etc. (`L4:280-295,315-336`).

**L4 text-vs-app mismatches:** UAT `AML & Compliance` vs `GOVERNANCE`; seed button/place/labels; `Open checkout` 8082 404; single-use link false (1/∞); Fake Rails row-click vs Edit scenario, toast/labels; checkout Verification code; per-attempt OTP vs fixed 1234; confirm `UNKNOWN`/canonical error vs `VERIFYING`/null; Approve checklist/Run action absent in Fake Rails portal; `Healthy` vs `Healthy baseline`; A7 status page workaround does not work; attempt path VERIFYING→SUCCEEDED (no UNKNOWN), surcharge 0/125.000 vs books 126.500; A8 response lacks reference; AML title case/amount/no row badge/extra reviewer; operator notice/aggregate AML count; merchant UI substatus hidden and truncated ref; Maildev code lag (`L4:315-336`).

### 2.5 L5 — Grow the Machine (Part Wall)

**Case A — by hand (reader `L5.md:20-153`): actions 1–7 executed but NOT fully completed as written; Goal 1 (`UNKNOWN`) and Action 6 `Payment Complete` blocked/mismatched; not zero guesses.**
- **Prep A1:** Prototype correctly routes to Admin `Sandbox & Fake Rails → Sandbox Merchants`; actual list shows generic `Sandbox Merchant 0192f6a0` / `01a292ae` (not `Sandbox Store & Employee Training`, which is the application name); row actions include `Seed demo workspace`; modal has 3-item checklist → `Seed demo` POST 201; first seed toast not captured, second showed `Sandbox demo workspace ready`; no test-token notice; seeding dev-merchant's `01a292ae` returned 201 but did not refresh its 2-use link; seeding `0192f6a0` created fresh 0-use links, which the reader used via the admin alternative (`L5:44-66,211-212,229-231`). Prototype renders literal `[object Object]` between A1 and A2 (`L5:11,227`; defect at `agent5/L5/index.html:803`).
- **Prep A2:** dev-merchant's 125 link stayed old `2/∞`, 2 payments; checkout on fresh link shows `Sandbox Merchant 0192f6a0`, `125.000 LYD` (not `125.0000`), test-mode banner, 20 rails + test helper sidebar; Edfali visible (`L5:60-70,232`).
- **Prep A3:** Fake Rails `/scenarios`; row click did not open drawer — used `Edit scenario` button; global preset also present; in drawer `Timeout on confirm` → toast `Preset applied: Timeout on confirm`; drawer 100%, SUBMIT 100, timeout hang 100; closed without `Save`; row stale at 0% until reload, then showed `100% | Faults possible | 40–250 ms` (preset persisted) (`L5:72-81,233`). Ready check true (with naming/decimals mismatch).
- **Action 1:** API initiate 201 `status:"SUCCEEDED"` + `SHOW_OTP_FORM`; logs `AWAITING_CUSTOMER`; reloading payer page after API initiate did NOT show `Enter Verification Code`, stayed on Choose Payment Method, so that OTP screen was never observed via API path (`L5:89-98,234`).
- **Action 2:** Confirm 20.154 s → HTTP 200 `VERIFYING`, `canonicalError:null`; logs stayed VERIFYING; step logs: INITIATE 200 SUCCEEDED, VERIFY 200 VERIFYING (PENDING), SUBMIT 504 UNKNOWN 20.1 s `gateway_timeout`, repeated VERIFY 200 VERIFYING; attempt never UNKNOWN/canonicalError (`L5:100-112,235`). Goal 1 blocked/mismatched.
- **Action 3:** Sandbox mirror row `VERIFYING`; provider badge `Live plane` inside Sandbox mirror; Live `/transactions` absent; Fake Rails `Awaiting action` held 125.0000; no journal entry yet (`L5:114-119`).
- **Action 4:** `Healthy baseline` toast; 0%, 20–120 ms; existing Fake Rails transaction remains `Awaiting action` (not auto-approved) (`L5:121-124`).
- **Action 5:** Admin `/sandbox/fake-rails` Transactions tab → row menu `Approve` → modal `Run Fake Rails transaction action`, 3-item checklist → `Run action` 200; toast `Fake Rails transaction updated`; table stale until reload then `Paid`; Fake Rails portal shows Paid 125.0000; gateway attempt still VERIFYING, no journal yet (`L5:126-134`).
- **Action 6:** `:8083/pay/status?...` shows `Returning from the payment provider / Network error. Please try again.`; console CSP to `http://localhost:5103/...`; `/api/v1/return/<ref>` 302 to localhost:5103; the prototype's manual host-replacement workaround does not work; `/api/v1/pay/status` 404. Despite this, attempt became `SUCCEEDED` at 23:13:15Z and journal posted (5 lines, 126.500 balanced) — T-account lines as in §5; prototype's "125.0000 to the shop + 1.5000 fee" is inaccurate (merchant wallet 121.250, platform income 3.750, gateway fee accrual 1.500); reopening link shows fresh payment form, not receipt; `Payment Complete` never observed (`L5:136-144,236-237`).
- **Action 7:** Exact replay same body/key → 200 `SUCCEEDED` in 40 ms, same attemptId; logs updatedAt unchanged; link uses 1/1000000; one entry, 5 lines, balanced; no second charge (`L5:146-149`).
- **Case A outcome:** Actions 3/4/5/7 worked; Action 1 log confirmed AWAITING_CUSTOMER but payer page did not show OTP screen after API initiate; Action 2 never produced UNKNOWN/canonicalError; Action 6 status page/`Payment Complete` broken. Not fully completed as written.

**Case B — by hand (reader `L5.md:156-204`): B0, B1 (queue visibility), B2, B3, B4 list/merchant comparison completed; detail blocked.**
- **B0:** Forgot password first attempt using stale Maildev email returned 401 `unexpected error occurred`; waited for newer-timestamp reset email, reset 200 → login → email sign-in code from newer Maildev email → MFA verify 200 → `/portal/dashboard`; header shows account email/username, not trade name `Zainab Al-Ghariani Foodstuffs - Misrata`; no Sandbox menu (`L5:158-165,243`).
- **B1:** Menu `GOVERNANCE → AML Cases` (L5 fixed the label); header `AML Cases`, badge `AML-CONFIDENTIAL`, exact warning; dashboard tiles High 133, SLA overdue 5; default `5 records` (open statuses) vs prototype "about 133 cases"; row `AML-00021565` with subject Arabic, PAYMENT_ATTEMPT + `PA-MXVMDH1X-9D1A69552A`, `High`, `In Review`, rule, `19,530.000 LYD`, Overdue, reviewer, `Review`; status/severity title case vs prototype `IN_REVIEW`/`HIGH`; amount decimals differ; clicking `Review` → GET `/api/v1/admin/aml/cases/<id>` → HTTP 500 `SERVER_ERROR`, toast `Internal server error`, no drawer (`L5:167-174,239-240`). Did not use search per UAT instruction.
- **B2:** Separate context `uat.operator@pg.dev` (OPERATOR, MFA off); nav has no Governance/AML at all; `/aml/cases` → `/dashboard` toast `you are not allowed to access this resource`; zero console errors/failed requests; dashboard aggregate `7 AML cases` appears (observation); operator-session APIs: AML detail/list/rules 403 `EDGE_AUTHORITY_DENIED` with required list; operator-cases 404 `OPERATOR_CASE_NOT_FOUND` (`L5:176-185,241`).
- **B3:** Merchant owner session → `/portal/payments` 57 records, row #7: reference truncated `PA-MXVMDH1X-9D1A69…`, mpgs, `Created`, 19,530.000 LYD, commission 585.900, net 18,944.100, customer `094****863`; UI never displays `AML_HOLD` or substatus; clicking row does nothing; searching exact reference filtered to one row still `Created` and no `AML_HOLD`; API row contains `status:"CREATED", substatus:"AML_HOLD"` and no confidential keys; admin-edge AML API 401 `AUTH_INVALID`, merchant-edge 404 `NOT_FOUND`; `/portal/reports` redirected to `/portal/dashboard` with `you are not allowed to access this resource`, no Reports menu, so report-template exclusion could not be checked in UI (`L5:187-196,242-243`).
- **B4:** Reviewer list row still present; Review again 500; did not query DB (isolation); completed at list/merchant comparison level; detail-field comparison (`confidential`, `trigger_reason`, `reviewer_notes`) blocked by 500 (`L5:198-204`).
- **Case B outcome:** completed at list/merchant level; detail blocked; merchant substatus UI hidden; report catalog UI not reachable.

**L5 guesses/gaps:** which Sandbox merchant to seed / ID mapping; seeding dev-merchant row did not refresh links; used admin alternative link; `125.0000` displayed as `125.000`; test helper `dpay — Fake Rails Secret & Account Balance Inspector`; row click vs `Edit scenario`; preset persistence/stale row; payer page did not restore OTP screen after API initiate; confirm VERIFYING vs UNKNOWN; journal breakdown wording; Admin approve row stale; Maildev timing; report route denied; `Unclassified provider`/`Allow Fake Rails: No`; `Live plane` badge inside Sandbox mirror; `[object Object]` (`L5:208-243`).

**L5 text-vs-app mismatches:** `[object Object]` bug; merchant store vs generic Sandbox merchant names; seeding 01a292ae no refresh / 0192f6a0 fresh links; overview totals vs per-merchant; checkout amount formatting/20 rails/test helper; row click vs Edit scenario/stale row; payer page not showing OTP screen after API initiate; confirm VERIFYING/canonicalError:null (not UNKNOWN/MISSING_REQUIRED_OUTPUT); status page Network error/CSP, workaround fails, no Payment Complete; journal lines narrative "125.0000 to shop" wrong (actual 121.250/3.750/1.500); Admin action row stale; AML default 5 open vs 133 High, title case/amount; Review 500; operator no Governance + toast + 403/404; merchant UI only Created, API AML_HOLD, truncated ref, row click no-op, merchant Reports denied; Maildev stale code generic 401; header lacks trade name (`L5:226-243`).

---

## 3. Teach-back grading against `truth/teach-back.md`

Grades: **P** = correct against the truth answer; **Part** = missing a required element, internally contradictory, or unsupported by what the reader actually observed; **F** = wrong. All three readers answered in their own words and all three correctly explained the confidentiality/tipping-off reason, the three refusals, the idempotent-repeat proof, and the two preparation ways conceptually. The dominant distortion is shared: the live app never showed attempt-level `UNKNOWN`/`canonicalError` (it showed `VERIFYING` while the `SUBMIT` step logged `504 UNKNOWN`), which conflicts with the truth answer for A1/A4 (and the prototypes' case premise). Readers handled it differently: L1/L4 flagged the live mismatch; L5 restated the expected text while noting live VERIFYING.

| Question | L1 (`L1.md:191-207`) | L4 (`L4.md:340-380`) | L5 (`L5.md:245-261`) |
| :--- | :--- | :--- | :--- |
| **A1** timeout → UNKNOWN, why failed/succeeded both wrong | **P** — UNKNOWN, failed risks double payment/unaccounted capture, succeeded lacks verified capture; notes live VERIFYING anomaly. | **P** — UNKNOWN, can't call failed (bank may hold money / buyer might repay), can't call succeeded (no verified outcome/book unpaid); notes live VERIFYING/step UNKNOWN and no auto-retry. | **P** — UNKNOWN, failed could cause retry/double charge, succeeded claims capture without verified proof, no blind retry; notes live VERIFYING→SUCCEEDED in A2. |
| **A2** UNKNOWN→SUCCEEDED, which system trusted | **P** — restore healthy, trigger inquiry via status/return/Check status now, VERIFY against provider (Fake Rails must be PAID), only provider's verified response trusted, one journal entry, slot committed. | **P** — payer/status/return inquiry, VERIFY provider, Fake Rails healthy+PAID, only provider's verified answer trusted, finalize once + journal + slot. | **P** — inquiry after bank approval, trusted bank/provider Fake Rails PAID answer, gateway then records SUCCEEDED and posts single balanced entry; notes live VERIFYING then SUCCEEDED and broken status page. |
| **A3** repeat same confirm: what stays same, proof no double charge | **P** — same key/id/attempt, 200 SUCCEEDED original result; 1 attempt, 1 entry, 5 lines, 126.5000; single-winner/unique rules. | **P** — same attemptId/outcome SUCCEEDED, replay stored outcome from same body+key; link payment count unchanged, 1 entry, 5 lines, 126.5000; single-success/finalize; notes response lacked reference. | **P** — same URL/body/OTP/key, same attemptId + SUCCEEDED; 1 attempt, 1 entry, 5 lines, 126.5000, no second receipt; replay proof. |
| **A4** evidence "nobody paid yet" while UNKNOWN | **Part** — Fake Rails AWAITING_ACTION, held 125.0000, no settled amount, ledger `—`/0 journal entries; **omits** attempt row `status=UNKNOWN` with `canonical_error=MISSING_REQUIRED_OUTPUT: status, provider_reference` and GET `/logs` returning UNKNOWN; live was VERIFYING. | **Part** — ledger `—`/0 entries, Fake Rails Awaiting action holding 125.0000, timeout in `SUBMIT 504 UNKNOWN` step log; **omits** attempt row UNKNOWN/canonical_error and `/logs` UNKNOWN (conflates step UNKNOWN with attempt status); live VERIFYING. | **Part** — repeats "attempt log shows UNKNOWN with canonicalError (e.g. MISSING_REQUIRED_OUTPUT…)"; lists AWAITING_ACTION/held 125.0000/0 journal entries, **but admits live attempt was VERIFYING with no canonicalError**, so the asserted log state was not observed. |
| **A5** two prep ways + shared ready check | **P** — by hand seed Sandbox workspace + open 125 `sbx_` link + Fake Rails Edfali Timeout on confirm; Data Lab action planned/not working; shared check (Edfali 100% failure + timeout TTL weight 100; link shows merchant name, 125.0000, test-mode, Edfali). | **P** — by hand + Data Lab marked not working; readiness check link shows shop, 125.0000, test-mode, Edfali + Fake Rails Failure 100%/Faults possible, timeout TTL weight 100, latency 40–250. | **P** — by hand (Admin Sandbox Merchants seed, sbx link, Fake Rails timeout) + Data Lab planned/not working; shared check Fake Rails 100% failure / timeout TTL 100 and fresh sbx link shows Sandbox merchant, 125.0000, test-mode, Edfali. |
| **A6** what could stop UNKNOWN resolving; what to check | **Part** — bank still not PAID/still Awaiting action; timeout/healthy preset still active; cooldown; check PAID/settled, healthy 0%, wait cooldown, re-inquire; admin inquiry 404; **omits** dead `localhost:5103` return/status bug from answer (found in transcript). | **P** — bank not approved/PAID, timeout preset still active, cooldown; check/approve Fake Rails, restore Healthy baseline, wait cooldown, retry; mentions admin 404, `/return` dead localhost:5103 and that 8083 status page itself showed Network/CSP. | **P** — bank not approved (Awaiting action/PENDING not PAID), timeout preset active, ~10 s cooldown, wrong ref/plane, dead localhost:5103, admin inquiry 404; check PAID/settled 125.0000, Healthy baseline 0%, wait cooldown, retry; if still stuck report. |
| **B1** roles/authorities + wrong role | **P** — COMPLIANCE/MLRO or `aml:read`/`aml:write` + `aml.read_confidential` (edge required list); `uat.operator@pg.dev` OPERATOR with 8 non-AML authorities; warns not to use wildcard accounts. | **P** — COMPLIANCE/MLRO/aml:read/aml:write + `aml.read_confidential`; dev-admin wildcard; `uat.operator@pg.dev` OPERATOR 8 non-AML authorities; wildcard accounts would not show refusal. | **P** — COMPLIANCE, MLRO, `aml:read`, `aml:write` (+ `aml.read_confidential`); edge required list; uat.operator OPERATOR 8 non-AML; do not substitute wildcard. |
| **B2** three independent refusals | **P** — no AML nav, `/aml/cases` → `/dashboard` + toast, admin API 403 `EDGE_AUTHORITY_DENIED` with required list, operator-cases 404. | **P** — no AML nav, route bounce `/dashboard` + notice, admin AML API 403 required list, operator-cases 404; notes operator dashboard aggregate 7 AML cases. | **P** — no AML menu (no Governance either), route redirect Dashboard + toast, AML API 403 required list, operator-cases 404; zero page errors. |
| **B3** merchant sees vs hidden | **P** — own row CREATED/AML_HOLD (API; UI row visual unverified), normal fields; hidden case ref, rule/trigger, severity/reviewer notes/confidential/evidence; admin edge 401, merchant edge 404, report templates excluded. | **P** — own row CREATED/AML_HOLD (API; UI only Created), amount/commission/net/customer, hidden case UUID/ref, trigger rule, severity, confidential, reviewer notes/evidence; 401/404; report catalog exclusion (unverified). | **P** — own row CREATED (UI "Created")/API substatus AML_HOLD, amount/commission/net/customer, hidden case ref/rule/reviewer notes/severity/confidential; 401/404; report template exclusion not reachable in UI. |
| **B4** why not tell merchant + rule name | **P** — tipping off → suspect could move/destroy funds/evidence/evade; tipping-off guard; neutral hold substatus. | **P** — tip-off → destroy evidence/move funds/alert others/change behavior; AML law/policy forbids; no-tipping-off rule / tipping-off guard blocks markers/case details/trigger/notes; neutral status. | **P** — tipping off → destroy evidence, move funds, evade; law/controls forbid; do-not-tip-off rule / tipping-off guard, one-way mirror; neutral row. |
| **B5** where reviewer sees case + known blocker | **P** — Admin AML Cases `/aml/cases` (actual Governance), banner/row; detail 500 `ref_type` String vs `JournalRefType` missing `::text`; search 0; list works. | **P** — Admin GOVERNANCE→AML Cases, banner/row; Review 500 `SERVER_ERROR`, `ref_type` enum missing `::text`; search 0; list proves visibility. | **P** — Admin Governance→AML Cases, banner/row, detail Review 500 `SERVER_ERROR` blocks drawer; search 0 known; list row proves visibility. |
| **B6** two prep ways + shared ready check | **P** — three seats by hand (reviewer/admin, separate operator profile, merchant Forgot password+Maildev), Data Lab planned/not working; ready check: confidential row, operator no menu+redirect+403, merchant row AML_HOLD no confidential keys. | **Part** — names by hand three seats + Data Lab not working; ready check lists (1) admin banner/confidential row and (2) operator no AML nav, **but omits (3) the merchant payment row shows AML_HOLD and no confidential keys** from the shared ready check. | **P** — by hand B0–B4 three viewpoints + Data Lab planned/not working; ready check lists (a) reviewer banner/row, (b) operator no menu/redirect/403/404, (c) merchant row CREATED/AML_HOLD no confidential data (note live UI did not render AML_HOLD). |

**Scores:** L1 **10 P / 2 Part / 0 F** (A4, A6); L4 **10 P / 2 Part / 0 F** (A4, B6); L5 **11 P / 1 Part / 0 F** (A4). Weighted strict view: no reader gets a perfect 12/12 because the live `VERIFYING` mismatch makes the truth answer's A4 unobservable in the real app.

**Facts the prototypes failed to teach or live mismatches distorted:**
- **Attempt-level `UNKNOWN` vs `VERIFYING`.** All three prototypes teach (from truth `case-a.md`) that confirm returns `UNKNOWN` with `canonicalError:"MISSING_REQUIRED_OUTPUT: status, provider_reference"` and that the attempt row becomes `UNKNOWN`. All three live runs returned HTTP 200 `VERIFYING`, `canonicalError:null` after ~20.1–20.2 s; only the step log showed `SUBMIT | HTTP 504 | UNKNOWN | 20.1 s`; the attempt never showed `UNKNOWN` and later auto-resolved `SUCCEEDED`. This distorted A1/A4 (and A2/A6 framing) and means the core Case A "slip says UNKNOWN" premise is not reproducible on the live app today.
- **Journal 5-line split.** Prototypes teach only 1 entry / 5 lines / 126.5000 balanced. L5's Action 6 text says `(125.0000 to the shop + 1.5000 fee)` (`agent5/L5/index.html:913`), which is wrong: the actual lines are GATEWAY_CLEARING debit 125.000, GATEWAY_FEE_EXPENSE debit 1.500, MERCHANT_WALLET credit 121.250, PLATFORM_INCOME credit 3.750, GATEWAY_FEE_ACCRUAL credit 1.500. L1's A06 room says "the fee line of 1.5000 is the platform commission" (`agent1/L1/index.html:1059`), also misleading (platform income is 3.750; 1.500 is gateway fee expense/accrual). L4 only states "125.0000 payment + 1.5000 gateway fee" and doesn't claim 125 to shop. Readers got the total right (Q3 pass) because they read the live T-account; L5 explicitly caught the wrong narrative (`L5.md:143,237`). L4 also observed `Surcharge 0.000 / Total charged 125.000` vs the books 126.500 and fee bearer blank (`L4.md:184,329`).
- **Preparation/steps live drift caused guesses not taught:** seed button/place/labels and idempotency/reset requirement, `Create link` `APP_SCOPE_VIOLATION`, merchant/application naming, sandbox menu labels, `Global presets` vs per-rail `Edit scenario`, stale scenario row/reload, initial Verification code field vs OTP screen, per-attempt live OTP differing from 1234, Fake Rails portal one-click Approve vs Admin checklist dialog, broken manual `/pay/status` workaround, AML menu `Governance` vs `AML & Compliance` (L1/L4 still stale; L5 fixed), merchant UI hides `AML_HOLD`, case-ref search 0, detail 500, Maildev stale code/timing, MFA rate-limit.
- **What was taught and learned correctly:** confidentiality gate and three refusals; no-tipping-off reason and guard; repeat/idempotency/no-double-charge proof; five-line/126.5000 totals; both preparation concepts (by hand + honest Data Lab not built). No reader confused the tipping-off rule or the confidential data boundary.

---

## 4. Home-only readers (4.6 check)

All three home screens contain the five 4.6 ingredients (everyday payment flow, who takes part + apps, promises, every area in plain words, start + jump anywhere). **Home does teach conceptually in all three**, but each has delivery defects that must change; L4's ordering and L5's card jargon/nested-term bug are the most serious for a first-day reader.

### Home-L1 (`readers/home-L1.md`)
- **Answers:** What system does — clear payment gateway between buyer/shop/bank, 125.0000 LYD week, guard pipeline/states/journal, 18 rooms, two planes, Fake Rails/test server, prototype never acts, stated limits (`home-L1:9-18`). Who is involved — table of buyer/checkout, merchant/merchant portal, gateway staff/admin portal, provider/bank, Fake Rails tester/portal, reader/UAT Studio/Data Lab, maker/checker, compliance/AML, backend services + Maildev, URLs/accounts (`home-L1:22-35`). Promises — all six promises plus never production/no real money, Live/Sandbox separation, UAT never acts, no required step in fold, no self-ticking, unverified limits, state rules (`home-L1:38-57`). Where to start/jump — primary `Start Day 1`, top nav, week strip, 18 room links grouped in four groups, in-text links, collapsed `Jump anywhere` fold at bottom, direct hashes (`home-L1:61-87`).
- **Clarity/unknown words:** strong framing/roles in opening paragraph, clean header, no sideways scroll, good first screenful at 1440 and 390, six promises/room directory/action block clear (`home-L1:166-175`). Friction: every dotted term carries inline definition (duplicated/nested parentheses), `Jump anywhere` buried at bottom (5,951 px desktop / 10,703 px mobile; 14,778 px mobile with folds), term panel shows raw Rust source paths, mobile header ~134 px / tap targets ~29 px, repeated breadcrumb, CTA inline punctuation break, naming drift week strip vs jump labels, many unexpanded acronyms/terms (`home-L1:177-188`). Unknown-word list: huge (self-payment, POS, nine collection modes, sandbox inspector, provider policy, substatuses/shards/checkpoints/invariant/commission/settlement, cash-outs/adjustments/disputes/reconciliation, join request/beneficial owners/scanning, audit shipper/anchor, AML, regulatory reporting/filing adapters/report engine SDK, vault/WAL/restore drill/scheduled delta, roles/authorities/sessions/PAN/CVV/rate limits, Maildev/SMS/templates/webhooks, core/edges/schema/workers/deploy engine/firewall/verification, operator cases/SLA/platform monitor/deadline worker, Evolution v2/config definitions/flags/worker controls/policies/sandbox sync/SSE replay, Guide/Academy/Companion/provider contracts/tooling; limits terms DR/mTLS/loopback/LAN/certificate/nginx/basic auth; UAT/SDK/POS/SLA/WAL/SSE/DR/LAN/mTLS/XML/API/PAN/CVV) and circular duplicates (`home-L1:93-161`). Method guessed a lot from context.
- **4.6 judgment:** teaches; must change: remove duplicate inline gloss overload, move/duplicate compact `Jump anywhere` near top/sticky, hide Rust source behind developer sub-fold in term panel, shorten Home/mobile header, define jargon in area directory, align day labels.

### Home-L4 (`readers/home-L4.md`)
- **Answers:** What system does — payment gateway flow 1–6 from link to finalize/journal, surrounding capabilities, torn slip framing, 18 stations, two planes/Fake Rails, test server/no real money (`home-L4:5-18`). Who involved — table buyer/Checkout, merchant/Merchant portal, staff/Admin (dev-admin/uat.operator), tester/Fake Rails portal, Maildev; behind four doors core/edges/vault/backup/Postgres/Redis; provider; shelf Guide/Academy/Companion/UAT/pgctl/pg-bench (`home-L4:20-37`). Promises — six promises plus P1 escalation fold and never production (`home-L4:39-48`). Where start — three ways in (Case A, Case B, Evidence Index 18 stations), sticky nav, four-leg station grouping, Where records live, Reading Key, Failure & blocked wording (`home-L4:50-68`).
- **Clarity/unknown words:** plain voice, excellent clickable definitions, folds, strong hierarchy/contrast, effective desktop first screen (slip + three actions + Reading Key start), candid honest limits (`home-L4:132-139`). Friction: **very long** (3,826 words, 10,644 px desktop / 21,546 px mobile); **108-term Reading Key sits before core explanation**: "What a payment gateway does" starts y≈3,435 (~3.8 screens) desktop and y≈7,645 (~6 screens) mobile; promises y≈5,017 desktop / ~11 screens mobile; `Where to start on day one` at y≈9,715 (~10.8 screens) desktop / y≈19,842 (~23.5 screens) mobile; Reading Key contains advanced/edge terms before basics (`home-L4:143-147`). Mobile header 103 px (12% viewport); big Start Case A button at y≈995 below 844 px viewport, only small text link at y≈147 (`home-L4:148`). Honest limits near bottom (~10,063 px desktop / ~20,422 px phone) (`home-L4:149`). Non-sequential station numbering (A17 second, A12 mid, A13=station 14); station cards other than A13 lack direct links on Home (`home-L4:150`). Source-path noise in popups/folds (`home-L4:151`). Glossary gaps: slip, LYD, shard, Phase 4, invariant, Live (capital) (`home-L4:152`). Unknown-word table of ~30 first-met terms and unexplained/popup-only jargon (Rust/SPA/BFF/Vue/mTLS ports, HMAC/hash chain/anchors, KEK/pgos/legal hold/retention, Standard Webhooks/Paged.js/PKI/SSE/DB column/token prefixes, SWIFT/ISO20022/XML, 501, opaque public IDs, 29 live of 30, 27 old Data Lab actions, two-host drills) + terminology ambiguities provider/bank/rail/provider family, payment gateway vs gateway, slip vs case vs station (`home-L4:71-128`).
- **4.6 judgment:** content teaches, but order actively hurts I1: a newcomer must scroll through ~6 mobile screens of glossary before learning what the system does. Must change: move Reading Key below core flow/actors/promises or show only opening-slip terms first with search/show-all; trim 108 terms; surface Start CTA in mobile first viewport; collapse mobile sticky nav; repeat key limits near top; add missing glossary terms; clarify provider/rail/gateway.

### Home-L5 (`readers/home-L5.md`)
- **Answers:** What system does — payment gateway, 37.500 desk-lamp example, guard pipeline/attempt/OTP/VERIFYING/SUCCEEDED/journal, 18 parts, Part Wall prototype never acts, Fake Rails, two planes (`home-L5:9-18`). Who involved — table buyer/Checkout, merchant/Merchant portal, provider/Fake Rails portal, staff/Admin with seven roles; behind scenes core/edges/workers/Maildev/UAT/planes (`home-L5:21-38`). Promises — six promises with pain/parts, plus page-level boundaries (`home-L5:42-72`). Where start/jump — primary Start Case A, secondary Case B/A13, header nav, A01–A18 rail strip under header, 18 wall outline cards grouped four bands, direct addresses (`home-L5:76-91`).
- **Clarity/unknown words:** strong 1440 first screenful (title/rail/H1/one-sentence/three buttons/legend/everyday payment start), good six promises and wall layout, no horizontal overflow, calm typography (`home-L5:154-157,172-179`). Friction/defects:
  - **Nested term click bug:** four dotted terms inside wall cards (`pg-native`, `WAL` in A13; `checklists`, `audit log` in A08) sit inside the card `<a>`; clicking opens the definition **and** navigates to `#a13`/`#part-a08`, losing the reader's place (`home-L5:5,168`; source wall card link at `agent5/L5/index.html:657-663` + click handler `1502-1506` does not `preventDefault`).
  - **Mobile:** header wraps to 120 px, 18 A-chip links wrap 3 rows before H1 (H1 at y≈253), chips 29×17 px; legend starts y≈743 so "how to read" and payment story below fold; page ~10,502 px vs ~4,650 desktop (`home-L5:157`).
  - **Navigation:** header/rail not sticky, no search, no back-to-top; wall starts ~5,922 px down mobile; footer only Home wall link; `Or jump anywhere` doesn't point out A01–A18 rail (`home-L5:91,159-163`). Keyboard skip link works; tab order 5 nav + 18 rail links before hero buttons (`home-L5:163`).
  - **Terms:** 56 dotted terms is dense but definitions are concise/contextual, panel readable at both widths, closes button/Escape, returns focus; Rust/source refs noise for non-dev (`home-L5:165-170`). One malformed source ref `admin-front/src/components/builders model / packages/ui FormChecklist` (`home-L5:141`).
  - **Unknown words:** UAT; Part Wall/bare rail/solid/dashed/red tag metaphors before legend; brass pin visually hard to find (only two 9 px dots); Phase 2/4; By hand/preparation/Data Lab tab forward refs; Case A/B; A01–A18; Edfali/Sadad; slot; 22-stage transaction; AML/PEP/adverse-media/sanctions; maker/checker; authorities; routes/provider policy; POS; legal transitions; circuit breaker; chaos presets/failure modes; pgctl/pg-bench; shards/checkpoints/invariant/settlement; object vault/legal holds/quarantine/restore drills; MFA/CSRF/mTLS/KMS/secret redaction; templates/outbox/signed webhooks; KYB/beneficial owners/join requests; reconciliation; daily signed anchor; hold-and-release/tipping-off guard; provisional-schema guards; SLA deadlines/outbox dashboard; runtime config/flags/worker controls; Companion; rows never mix; "posts on debit side"; NUMERIC(18,4); 14 payment states (only 3 named); A13 singled out without reason (`home-L5:105-148`).
  - Wall cards concentrate unexplained acronyms (KYB, POS, AML, MFA, CSRF, mTLS, KMS, SLA, shards, outbox, etc.) (`home-L5:176`); ragged grid/heading level H2→H4 and empty H2 (`home-L5:175-177`).
- **4.6 judgment:** teaches well in first `1440` screenful and content is complete/plain-language, but the wall-card jargon cluster, nested term bug, non-sticky navigation/back-to-top and mobile density block "as butter". Must change: fix nested term click (preventDefault or terms outside `<a>`), define/plain-language wall-card jargon, collapse mobile header/rail into menu or sticky jump, surface Start CTA and a compact index at top, add back-to-top, fix malformed source ref, separate source refs for non-devs.

---

## 5. Cross-cutting product/UI facts discovered live (for Phase 3 plan)

These are facts Phase 3 must encode (or product work packages must fix); evidence is from the reader transcripts.

1. **Sandbox seed is idempotent and does not produce a fresh link; reset is required; Create link fails.**
   - Admin `Sandbox Overview` has no `Seed demo workspace`; Admin `Sandbox Merchants` row actions/modal has `Seed demo workspace` → modal `Seed sandbox demo workspace` with 3-item `Seed checklist` (`Sandbox merchant scope verified`, `Demo data behavior understood`, `No Live-data impact confirmed`) → `Seed demo`; merchant detail header shows `Seed demo`/`Seed history` (`L4.md:39-47,319`; `L5.md:45-58,229-231`; `deleted-step.md:28-36`). Merchant portal `/portal/sandbox/overview` is labelled `Sandbox Overview & Seeder` (or `Sandbox Overview`) and has `Seed demo workspace` + `Reset my sandbox data` (`L1.md:22-25`; `deleted-step.md:28-36`).
   - Pressing `Seed demo workspace` on an already-used workspace returns success/toast but leaves existing links unchanged (still 3 keys; used 125 link still `1/∞` or `2/∞`). Fresh link requires `Reset my sandbox data` then seed (`L1.md:23-26,172`; `L4.md:39-47`; `L5.md:57-66,211-212`; `deleted-step.md:28-36,154`). Reset retains Sandbox journal entries/GL history and Fake Rails accounts (101 accounts) (`L1.md:25`; `deleted-step.md:33`; `L1.md:82,180`).
   - Merchant `Sandbox Checkout Links` → `Create link` fails: 403 `POST /api/v1/merchant/sandbox/links` body `{"code":"APP_SCOPE_VIOLATION","message":"The principal is restricted to specific applications and this one is not among them"}`; UI modal only says `unexpected error occurred` (`L1.md:24,30-32,172`; `deleted-step.md:30-32,154`). Admin merchant detail Payment links tab is read-only; no create-link action there (`L1.md:32`; `deleted-step.md:32`).
   - Admin overview totals are across all Sandbox merchants (2 merchants/2 wallets/2 apps/6 links in test), whereas per-merchant detail shows 1/1/3; prototype "1 wallet, 1 application, 3 links" applies per merchant (`L5.md:58,231`; `L4.md:41`).
   - Admin list shows generic names `Sandbox Merchant 0192f6a0` / `01a292ae`, not application name `Sandbox Store & Employee Training`; checkout/payer page shows the generic merchant trade name; merchant portal header for dev-merchant shows `dev-merchant` (`L1.md:28,31`; `L4.md:40,84`; `L5.md:47-49,68-70,230`). Merchant `Open checkout` opens `:8082/pay/<key>` and 404s; manual `:8083/pay/<key>` works (`L4.md:63-64`). Dev-merchant dashboard shows `Something went wrong / unexpected error occurred` from 403 `/api/v1/merchant/stats/overview?period=last_30d&currency=LYD` (`L1.md:23`; `deleted-step.md:23`; `L5.md:33`).
2. **Checkout initial form requires `Verification code *` on the same screen as mobile; OTP screen is second; per-attempt live OTP differs from default.**
   - Selecting Edfali shows `Mobile number *` (`09XXXXXXXX`) and `Verification code *` (`0000`) plus `Pay Now`; leaving code blank blocks locally with `This field is required`, no POST; filling `1234` sends `POST /api/v1/pay/<key>/initiate` with both mobile and `otp`, HTTP 201 `status:"SUCCEEDED"` + `clientAction.kind:"SHOW_OTP_FORM"`; page then shows `Enter Verification Code`, `One Time Password *`, masked `******5678`, `Attempts Remaining: 3`, `Resend available in 55–57s`, `Resend Code`, `Verify & Pay`, expiry timer (`L1.md:42-47`; `deleted-step.md:57-77`; `L4.md:97-101`; `L5.md:90-98`). UAT/prototypes say mobile only then OTP screen; that is wrong for today's app.
   - Attempt ID/reference are not visibly shown on the OTP screen; readers took them from the `/initiate` response (or admin transactions) (`deleted-step.md:77,157`; `L4.md:99`).
   - Checkout Test helper is open by default (`Sandbox Test Assistant` / `Test helper` / `dpay — Fake Rails Secret & Account Balance Inspector` depending on rail); `Live OTP & Simulator` shows a **live generated 4-digit OTP different from `1234`**; Auto-fill & confirm OTP, Test wrong OTP, payer account, held/remaining balance, expiry; Fake Rails Inspect also shows a per-transaction `Expected OTP` different from 1234; the default 1234 still worked through the timeout preset because timeout hides OTP check (`deleted-step.md:76,86,99,158`; `L4.md:88,101,142,144,287`; `L5.md:69,224`).
   - Reloading the payer page after API initiate does not restore the OTP screen; stays on `Choose Payment Method` (`L5.md:98,214,234`).
   - Checkout displays `125.000 LYD` (3 decimals) while API summary has `125.0000`; 20 visible rails, not only Edfali; test-mode wording is a banner (`Test mode — no real money will be charged` / `This is a test payment. No real money will be charged.`) plus badges (`Emulated · Fake Rails`, `Emulator`, `Sandbox plane`), not one literal short "Sandbox test-mode badge" (`L1.md:28-30`; `deleted-step.md:40-41,189`; `L4.md:84-88`; `L5.md:67-70,232`).
3. **Initiate response `status:"SUCCEEDED"` vs attempt `AWAITING_CUSTOMER`.** Reproduced by every reader: HTTP 201 body has `status:"SUCCEEDED"` and `clientAction.kind:"SHOW_OTP_FORM"`, while `GET /api/v1/pay/<key>/logs/<attemptId>` and DB attempt row show `AWAITING_CUSTOMER` (`L1.md:44-47`; `deleted-step.md:62-66`; `L4.md:99,286`; `L5.md:95-97`). Prototypes warned about this, so readers did not misread it as the payment status; it remains a contract/wording defect to fix or document permanently.
4. **Confirm timeout returns `VERIFYING`/`canonicalError:null`, not `UNKNOWN`/`MISSING_REQUIRED_OUTPUT`; only SUBMIT step log shows `UNKNOWN` (poller race).**
   - Every run: confirm took 20,145–20,172 ms and returned HTTP 200 `{"attemptId":…,"status":"VERIFYING","canonicalError":null,"clientAction":null}` (`L1.md:52-55`; `deleted-step.md:83-86`; `L4.md:109-112`; `L5.md:100-112`). Attempt logs/Admin row stayed `VERIFYING` (not UNKNOWN); the timeout is visible in Admin step logs as `SUBMIT | HTTP 504 | UNKNOWN | 20.1 s` with `{"error":"gateway_timeout","message":"Upstream switch did not respond"}`; repeated `VERIFY | HTTP 200 | VERIFYING` calls followed roughly every 30–65 s; `canonical_error`/`MISSING_REQUIRED_OUTPUT` never appeared on attempt/logs/UI; `firstUnknownAt:null` (`L1.md:53-56`; `L4.md:112,130,174`; `L5.md:103-112,235`; `deleted-step.md:83-86,95`). The truth pack/prototypes expect attempt-level `UNKNOWN` with `canonical_error = MISSING_REQUIRED_OUTPUT: status, provider_reference`; this is a product truth mismatch (likely poller race/status write defect) that must be resolved in Phase 4 or the truth/UAT must state the real behavior honestly. It distorted teach-back A1/A4.
   - After the bank approves and return inquiry runs, attempt moves `VERIFYING → SUCCEEDED` (not `UNKNOWN → VERIFYING → SUCCEEDED`) and one journal entry posts (`L4.md:174`; `L5.md:140-144`; `L1.md:80-84`; `deleted-step.md:127-138`).
5. **`/api/v1/return` 302s to dead `http://localhost:5103`; manual `:8083/pay/status` workaround does not work; CSP/Network error.**
   - `GET http://127.0.0.1:8083/api/v1/return/<reference>` returns 302 `Location: http://localhost:5103/pay/status?attempt_token=...&reference=...` (`L1.md:79`; `deleted-step.md:124-126`; `L4.md:172`; `L5.md:138`). Opening `http://127.0.0.1:8083/pay/status?attempt_token=...&reference=...` manually shows `Returning from the payment provider / Network error. Please try again. / Try again`; console CSP error blocks `http://localhost:5103/pay/status?...` (`default-src 'self'`); page itself calls `/api/v1/return/<ref>` and gets the same dead-host 302; no `Payment Complete` receipt screen and no `Check status now` button on error page (`deleted-step.md:117-129,161`; `L4.md:172-173,290,328`; `L5.md:137-144,236`). Prototypes' workaround ("replace localhost:5103 with 127.0.0.1:8083 and open status URL directly") fails. The inquiry still executes server-side and can resolve the attempt to SUCCEEDED, so today testers verify through payer logs/API and Admin Sandbox Transactions/Journal Entries, not the receipt page (`L1.md:79-81`; `L4.md:173-174`; `L5.md:140-144`; `deleted-step.md:127-138`). Using attempt UUID as `attempt_token` gives `This Payment Link Is No Longer Available` + 404 `PAYMENT_ATTEMPT_NOT_FOUND` (`L1.md:81`).
6. **Fake Rails `/ready` degraded; scenario presets global vs per-rail; persistence vs Save; stale rows.**
   - Fake Rails dashboard shows `Degraded`, `5 / 6 checks passing`, `Service readiness Fail — Readiness endpoint unavailable` (or `Disaster readiness unavailable`) because `/ready` is not proxied (`L1.md:33`; `deleted-step.md:24`; `L4.md:73`; `L5.md:40`). `/providers` direct URL 301→404; use menu `Providers & docs` (`L1`/`L5` README; `L5.md:24` reader saw menu).
   - `/scenarios` has **Global presets** applying to every rail (`Healthy baseline`, `Clean`, `Flaky`, `Timeout on confirm`, `Outage`) and a `Rail scenarios` table with `Edit scenario` per row; there is no rail selector. Per-rail presets live inside the `Edit scenario` drawer (`Rail presets`). Clicking a preset sends `POST /portal-api/scenarios/preset/edfali/<preset>` and applies immediately; `Save scenario` sends a separate `PUT /portal-api/scenarios/edfali`; L1/L4 pressed Save, L5 closed without Save and the preset persisted after reload. The table row stays stale until page reload/reopen; drawer stays open (`L1.md:33-38,74`; `deleted-step.md:47-53,110-113,187-188`; `L4.md:73-78,163-164,322,327`; `L5.md:72-81,122-124,233`).
   - Wording/values: row after timeout says `100% | Faults possible | 40–250 ms` (not "Failure 100%"); drawer has `Overall failure chance: 100%`, SUBMIT weight 100, `Timeout hang above step TTL` weight 100; after `Healthy baseline` overall failure 0% but baseline timeout weight returns to `14` (not 0), latency 20–120 ms; toast `Preset applied: Timeout on confirm` / `Preset applied: Healthy baseline` / `Scenario saved` (`L1.md:36-38,74`; `deleted-step.md:51-52,111-113,188`; `L4.md:76-78`; `L5.md:77,123-124`).
   - Fake Rails transactions read-only/new state shows `Awaiting action` title case (not `AWAITING_ACTION`); `Assigned fail phase SUBMIT`, `Assigned failure mode TIMEOUT_HANG_ABOVE_STEP_TTL`, expected OTP per transaction, `Manual FSM-safe actions` (`L1.md:56,63,68`; `L4.md:139-144`; `L5.md:117`). Approve path differs by portal: Fake Rails Inspect drawer `Approve` is one click, **no checklist/dialog/Run action** (`L4.md:147-155,326`; `L1.md:68-70`), whereas Admin `/sandbox/fake-rails` Transactions row menu `Approve` opens `Run Fake Rails transaction action` modal with 3-item `Transaction checklist` and `Run action` (`L5.md:127-133`; matches `L1.md` Step 4 admin alternative). Table rows behind drawers stay stale (`Awaiting action`/old status) until reopen/reload (`L1.md:69`; `deleted-step.md:108`; `L4.md:154`; `L5.md:133,238`). Fake Rails portal Scenarios `Edit scenario` row click does not open drawer; button does (`L5.md:74,233`).
7. **Admin menu labels are not what the truth/prototypes often say.** Actual left nav groups: `OVERVIEW`, `REPORTING`, `ONBOARDING`, `GOVERNANCE`, `OPERATIONS`, `FINANCE`, `GATEWAYS`, `SANDBOX & FAKE RAILS`, `SANDBOX LIVE MIRROR`, `LEARNING` (`L1.md:19`; `L4.md:211`; `L5.md:26`). There is **no `AML & Compliance` group**: AML Cases/Screenings/Rules/Reports are under **GOVERNANCE** (`L1.md:19,98`; `L4.md:211,331`; `L5.md:26,168`; L1 and L4 prototypes still say `AML & Compliance`; L5 fixed to Governance). `AML & Compliance → AML Reports` is actually Governance → AML Reports. `Transactions & Webhooks`, `Backups`, `Object & Asset Storage`, `Platform Settings`, `Jobs & Outbox`, `Operator Cases`, `Cash-Outs` are under **OPERATIONS**; `Approvals`/`Admin Users` under Governance; `Journal Entries` under Finance; `Routes` under Gateways; `Merchants` under Onboarding; `Interactive Guide` under Learning; Sandbox Overview/Merchants/Fake Rails Accounts & Clearing under `SANDBOX & FAKE RAILS`; Sandbox Journal Entries etc. under separate `SANDBOX LIVE MIRROR` (`L4.md:211,309,331`; `L5.md:26,168`; `L1.md:19,171`; L5 prototype A13 uses `Operations → Object & Asset Storage` / `Operations → Backups`, L1/L4 use direct routes and generic "Backups/Object Storage").
8. **AML detail still 500s; case-ref search returns 0; other AML UI/API behavior.**
   - `GET /api/v1/admin/aml/cases/<id>` returns HTTP 500 `SERVER_ERROR` (toast `Internal server error`), no drawer; cause `ref_type` selected without `::text`, decoded as String vs PostgreSQL enum `JournalRefType` (`L4.md:217-219,331`; `L5.md:173-174,199-200,240`; truth `case-b.md:38-40`; L1 avoided opening per UAT warning `L1.md:115`).
   - Search `AML-00021565` in AML Cases table returns `0 records` with `No matching records / Try a different search or clear the filters`; clearing restores 5 records; list API search returns 0 (`L4.md:217`; `case-b.md:41`; L1/L5 avoided searching).
   - List page defaults to 5 open records (`Status: OPEN, IN REVIEW, PENDING CHECKER`) while High tile shows 133; statuses/severities display title case (`High`, `In Review`) vs prototype `HIGH`/`IN_REVIEW`; amount displays `19,530.000 LYD` vs prototype `19,530.00 LYD`; `AML-CONFIDENTIAL` badge/banner is page-level, no per-row badge; extra Reviewer column/email; subject `PAYMENT_ATTEMPT` + reference shown (`L1.md:110-115,182`; `L4.md:212-219,331`; `L5.md:168-173,239`).
   - Operator `/aml/cases` redirects to `/dashboard` with toast `you are not allowed to access this resource`; zero page errors; operator nav has no Governance/AML section at all; operator dashboard "Open Action Queues" shows aggregate `7 AML cases` count (no case data/links) — product/privacy decision worth noting (`L1.md:120-121,183`; `L4.md:227-229,332`; `L5.md:178-179,241`).
   - Merchant owner Payments UI: 57 records; target row is #7 on page 1, reference truncated (`PA-MXVMDH1X-9D1A69…`), full-reference search returns no match; table shows only `Created` and never renders `AML_HOLD` substatus; clicking row does nothing (no drawer); API row has `status:"CREATED"`, `substatus:"AML_HOLD"`, normal fields only, no confidential keys; admin-edge admin AML call 401 `AUTH_INVALID` ("administrative session is invalid or expired"), merchant-edge admin path 404 `NOT_FOUND` ("No route matches GET …"); `/portal/reports` redirects to dashboard with `you are not allowed to access this resource`, no Reports menu for this merchant owner so report-catalog exclusion not checkable in UI (`L4.md:248-257,333-334`; `L5.md:187-196,242-243`; `L1.md:131-140`). Header shows account email, not trade name `Zainab Al-Ghariani Foodstuffs - Misrata` (`L5.md:165,243`).
9. **Merchant MFA/Maildev timing and rate-limit.** Forgot password flow is real: `/forgot-password` fields Email / `Send reset code`; Maildev reset email subject `Reset your password`; `/reset-password` fields Email, Verification Code, New password (at least 10 characters), Confirm Password / `Reset password`; login triggers email `Your sign-in code` 6-digit MFA; Maildev retains older emails and the new sign-in/reset email can arrive asynchronously (~5 s later). Using an old “latest” code gives generic 401 `unexpected error occurred` (no specific stale-code message). Repeated reset/OTP retries hit `429 MFA_RATE_LIMITED — Too many verification codes were requested. Try again later`, which blocked L1's final merchant UI recheck even after waiting several minutes (`L1.md:101-105,140,185`; `L4.md:242-248,333`; `L5.md:160-164,243`). Room text in UAT should tell testers to wait for a newer-timestamp email and respect cooldown; product should improve generic error/rate-limit clarity.
10. **Journal five-line breakdown and display mismatches.**
    - Actual 5 lines for the 125.0000 LYD payment with 1.5000 fee: `GATEWAY_CLEARING` debit 125.000; `GATEWAY_FEE_EXPENSE` debit 1.500; `MERCHANT_WALLET` credit 121.250; `PLATFORM_INCOME` credit 3.750; `GATEWAY_FEE_ACCRUAL` credit 1.500; totals 126.500 debit = 126.500 credit; memo `Platform-held confirmation with gateway fee accrual` (`L1.md:132-138`; `L4.md:175-184`; `L5.md:141-143`). Merchant wallet gets **121.250**, platform income **3.750**, gateway fee accrual **1.500** — not "125 to shop + 1.5 fee" (L5 prototype wrong `agent5/L5/index.html:913`; L1 room wrong `agent1/L1/index.html:1059`). Attempt Summary shows `Surcharge 0.000 LYD`, `Total charged 125.000 LYD`, `Fee bearer —` while books carry 1.500 fee expense/accrual; worth fixing/clarifying (`L4.md:124,184,329`). Sandbox Journal Entries displays `126.500` (3 decimals) not `126.5000` (`deleted-step.md:130-138,195`). Journal Entries search by attempt reference `PA-MXZ9P9MF` returned 0 records; had to scan rows (`L1.md:83,180`). Reset keeps Sandbox journal/GL history (`L1.md:82,180`; `deleted-step.md:33`). Seeded Sandbox 125 link is infinite-use (`Pending 1/∞` / admin `1/1000000`), not single-use/completed (`L1.md:89,181`; `L4.md:65,193,321`; `L5.md:64,149`).
11. **L5 `[object Object]` rendering defect.** Literal `[object Object]` rendered between Preparation A1 and A2 on Case A (`L5.md:11,227`), caused by object passed as sixth `extra` arg at `agent5/L5/index.html:803-808` to `act()` concatenating strings (`L5:420-423`). Not a banned control.
12. **Other live facts/defects worth planning around:** Admin Sandbox overview shows `Unclassified provider` notice and `Allow Fake Rails: No` while Fake Rails is reachable/reference rails 20 ready (`L1.md:171`; `L4.md:39`; `L5.md:45,224`); Sandbox mirror transaction rows show provider badge `Emulated · Fake Rails / Emulator / Live plane` inside the Sandbox mirror (`L1.md:61`; `L4.md:122,326`; `L5.md:115`); Admin transaction drawer shows raw `MISSING_REQUIRED_OUTPUT…` as substatus and raw scenario terms (`FSM-safe actions`, `Bypass magic triggers`, etc.) unexplained (`deleted-step.md:169-180`); Admin attempt inquiry `POST /api/v1/admin/attempts/:id/inquire` 404 for Sandbox attempts (Live-only) as truth noted (`L1.md:199`; `truth/case-a.md:91`); Admin Chaos tab only exposes Healthy/Flaky/Outage whereas Fake Rails portal/API has all five presets (`agent4/L4/index.html:425`; L1/L5 prototypes note); session tokens live in browser localStorage keys `PAYMENT_GATEWAY:ADMIN:USER` / `PAYMENT_GATEWAY:MERCHANT:USER` (token in `token` field) as L5 instructed (`agent5/L5/index.html:1015,1024`); Fake Rails portal `/providers` direct 301→404 use menu (`L1`/`L5` README/live check). Merchant `Payment Complete` column exists in Payments table, confirmedAt `—` for held payment (`L4.md:250-251,310`). Prototype L4 "Three Stories" comparison static text asserts attempt UNKNOWN/step log from walked truth, so live readers saw it conflict with their VERIFYING record (`L4.md:145`; `agent4/L4/index.html:1619`); Phase 3 should make comparison adapt to actual records or avoid asserting current-live values.

---

## 6. Verdict per prototype

| Prototype | Do-it pass today (4.8)? | Teach-back | Strengths | Weaknesses / strains | What Phase 3/4 must fix |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **L1 One shop, one week** | **FAIL** (strict). By hand: Case A functionally completed only after unstated reset + API workarounds; Case B substantively completed but merchant UI row unverified due MFA rate-limit; not as written, many guesses, UNKNOWN/payment-complete never observed. Data Lab honestly absent; untested. | 10 P / 2 Part (A4, A6) | Strongest novice narrative: one shop/one 125.0000 LYD payment carried across a week; roles/apps introduced in opening; carbon-copy pad makes append-only/visibility physical; natural reuse of link/attempt/key across steps; complete cases/A13/18 rooms; Home complete but dense. | Home long and gloss-heavy with duplicated/nested definitions, bottom-buried `Jump anywhere`, mobile density; stale live facts in steps (`AML & Compliance`, Sandbox menu labels, `Seed demo workspace` path/advisory, `Create link` advice, "completed link cannot be paid again", manual status URL works, merchant UI shows AML_HOLD); Fake Rails row/edit/Save omissions; A06 misstates 1.5000 as platform commission; L1 has fewer prototype defects than L4/L5 but more stale product claims. | Reconcile truth/steps with live: seed/reset/fresh-link; menu labels; status page bug (no workaround claim); merchant substatus UI; journal split; Fake Rails per-rail/edit/reload; fix `UNKNOWN` product bug or truth; trim Home/remove duplicate glosses + move index up; define remaining jargon; fix Data Lab per Phase 4. |
| **L4 What happened here? (Torn Slip)** | **FAIL** (strict). By hand: Case A completed end-to-end A-P1–A8 with workarounds/mismatches; Case B completed across all three seats (list/API comparison; DB witness absent); many guesses; UNKNOWN attempt never observed. Data Lab honestly absent; untested. | 10 P / 2 Part (A4, B6) | Strongest evidence-first/forensic stance: real strange slip, Reading Key exact terms/doors/queries, Three Stories forces diagnosis against opened records, re-run proves cause; complete cases/A13; excellent plain voice and definitions; honest limits; strongest candidate for engineering "test everything" reading. | Home starts with 108-term Reading Key before basic explanation (~6 mobile screens before "what a gateway does"), mobile big CTA below fold, 10k/21k px length, "Where to start" ~23 screens down mobile; stale live facts (`AML & Compliance`, `Seed demo workspace` on Sandbox Overview, single-use link, `Approve` checklist/Run action, `Healthy` label, A8 response reference, status URL workaround); static Three Stories text asserts UNKNOWN; Proof statistics/UI claims (A13) partly unverified. | Reorder/trim Home Reading Key (below core flow, used-first/search), mobile CTA/nav; reconcile all live labels/seed/link/Approve/status/journal/surcharge; fix static comparison; add missing glossary terms; reconcile UNKNOWN truth; Data Lab per Phase 4; verify A13 screen labels or hedge. |
| **L5 Grow the Machine (Part Wall)** | **FAIL** (strict). By hand: Case A Actions 3/4/5/7 worked but Goal 1 (`UNKNOWN`/canonicalError) and Action 6 (`Payment Complete`/status page) blocked/mismatched; payer page didn't restore OTP screen after API initiate; Case B completed list/merchant level, detail blocked; many guesses; UNKNOWN never observed. Data Lab honestly absent; untested. | 11 P / 1 Part (A4) | Freshest spatial teaching: growing wall/parts, pain tags, brass pin "where you are", open 18 outlines, six promises clear; most aligned with live seed/menu/approval paths after Gate 1 corrections (Admin Sandbox Merchants seed, Governance menu, Operations labels, admin Approve checklist); best home 1440 first screenful; strongest "where am I / whole system" (I6/R2); strong A13 vault/time-machine; good first-use gloss coverage; complete cases/A13. | Literal `[object Object]` bug; wrong journal narrative ("125.0000 to the shop"); says row click opens scenario editor (actual Edit scenario); says Sandbox Store row generic names; Case A Goal 1 mismatch; some wall-card jargon cluster (KYB/POS/AML/MFA/CSRF/mTLS/KMS/SLA/shards/outbox); **nested term inside card `<a>` navigates away** (`pg-native`, `WAL`, `checklists`, `audit log`); mobile header/index heavy, non-sticky nav/no search/back-to-top; malformed source ref; A13 singled out without reason; "125.000" vs "125.0000" display; `live` case status VERIFYING/UNKNOWN mismatch shared. | Fix `[object Object]`, journal 5-line text, row-click wording, merchant names, status page workaround, UNKNOWN truth/product; fix nested term click (`stopPropagation`/preventDefault or move terms), mobile header/rail/sticky/back-to-top, plain-language wall cards, malformed ref; Case B UI substatus/report note; Data Lab per Phase 4. |

**Overall:** none passes 4.8 today. The by-hand route in every prototype is contaminated by shared live product defects (especially `VERIFYING` vs `UNKNOWN`, broken return/status page, seed/link behavior, AML detail 500, merchant substatus display, Fake Rails scenario UX) and each has prototype-specific stale/wrong statements. The Data Lab half is honestly absent and must be built/tested in Phase 4; per `final-plan.md:202`, passing "both ways" cannot be certified until then.

---

## 7. Gate A recommendation (owner's decision; recommendation only)

Gate A should be decided on teaching concept + how well it can carry the whole redesign after the shared Phase 4 fixes, not on which prototype happened to be least broken by the live defects (all three fail 4.8 today for shared and individual reasons).

| Intent | L1 | L4 | L5 |
| :--- | :--- | :--- | :--- |
| **I1 knows nothing** | **Strong** — story-first, roles/portals in opening paragraph, one payment carried through week; gentlest entry. | **Strain** — starts from a strange technical slip and puts 108-term Reading Key before the basic flow; harder for first day. | **Strong/OK** — starts bare shop→gateway→bank and one everyday payment; each part added only when pain appears; wall-card jargon cluster strains. |
| **I2 complete first, no clutter/repetition** | **Strong content, strain on delivery** — complete cases/A13/18 rooms, but dense duplicated inline glosses and long Home. | **Strong content, strain** — complete cases/A13/evidence, but 108-term wall before core explanation and long mobile. | **Strong** — complete cases/A13/18 outlines; plain story + six promises + wall; prototype bugs/stale text must be fixed but content compact per step. |
| **I3 never acts** | **Strong** — verified 0 banned controls. | **Strong** — verified 0 banned controls; prediction comparisons local. | **Strong** — verified 0 banned controls; predictions labelled prediction only; plates never pass. |
| **I4 both ways** | **Strong intent, strained live** — by-hand opens first, Data Lab honest not built; by-hand seed/create-link/status steps stale/blocked live. | **Strong intent, strained live** — by-hand complete but seed/Approve/link/status stale; Data Lab honest absent. | **Strong intent, least stale by-hand route** — Admin Sandbox Merchants seed + checklists correct; Data Lab honest absent; same shared live defects. |
| **I5 real difference** | **Strong** — forward carry of one payment's history (week/ledger/pad). | **Strong** — backward diagnosis from records/puzzle + Three Stories. | **Strong** — missing-part growth, predict pain then find part; wall fills. All three genuinely differ. |
| **I6 whole system** | **Strong** — Home 18 rooms + week + A13; carried slip ties cases. | **Strong** — Home evidence tape/18 stations + A13; station cards mostly via Evidence Index. | **Strongest** — one growing wall, all 18 outlines open + brass pin always shows where you are; A13 vault/time-machine. |
| **I7 ideas beyond pool / out of box** | **Strong** — carbon-copy pad from rated uncommon forms, story carried forward. | **Strong** — torn adding-machine slip, forensic diagnosis. | **Strong** — physical part wall growing with missing parts; most visual/out-of-box; 18 parts + wall pin. |
| **I8 gates followed** | **Strong** — stopped at Phase 1/2, corrections applied largely. | **Strong** — stopped at Phase 1/2; several Gate 1 corrections only partly reflected in prototype text. | **Strong** — stopped at Phase 1/2; most Gate 1 text corrections reflected (Governance/Operations menu, orphan claim removed), but introduced `[object Object]` and kept stale row-click/seed-name wording. |

**Recommendation: choose L5 (Grow the Machine / Part Wall) as the base concept, with selective grafts from L4 and L1 — not a merge of layouts.** Reasons:
1. **L5 best satisfies the owner's "grasp the whole system" + "extreme intuitivity" + "something new" priorities together.** The wall is the only concept whose main teaching object is itself a map of the whole machine that grows only when a missing part causes named pain; it keeps one picture, always shows where you are, and has all 18 outlines open without locking. Its six promises are the clearest pain/part presentation; its 1440 Home first screenful was rated strong by its home-only reader; its reader had the highest teach-back consistency (11 P / 1 Part, the one partial being the shared live UNKNOWN mismatch).
2. **L5 tracked the real live product better than the other two after Gate 1**: Admin Sandbox Merchants seed route, Governance → AML Cases, Operations → Object & Asset Storage / Backups, Admin Approve checklist, by-hand alternative link, explicit prediction labelling, no orphan-sweep claim. L1 and L4 still print `AML & Compliance`, the wrong seed path, and single-use link claims; L1/L4/L5 all have shared stale status workaround text.
3. **L5's defects are concrete and cheap to fix in Phase 3/4** relative to L4's information-architecture problem: fix `[object Object]` at `L5:803` (pass string not object), fix the journal breakdown sentence, fix row-click/seed-name/status-workaround wording, fix nested term click in wall cards, add mobile sticky/back-to-top/collapse rail, plain-language the wall-card descriptions, and resolve the shared product bugs. L4's 108-term Reading Key before the basic explanation is a structural ordering issue that pushes "what a gateway does" to ~6 mobile screens and "where to start" to ~23 screens; L1's Home has pervasive duplicated inline glosses and stale step facts (create-link/status/link freshness/merchant UI).
4. **Selective grafts (small, preserve L5's identity):**
   - From **L4**: keep the **Reading Key/term-on-demand discipline** (short meaning beside first use, full meaning/Rust reference hidden behind a "For developer" toggle; do not hoist a 108-term glossary above the first explanation) and the **"which story fits the records" prediction** pattern for complex evidence steps; L5 already has prediction radios, so adopt L4's explicit "compare against records you opened, not a score" wording where helpful.
   - From **L1**: use **one payment's carried history** as the narrative thread inside Case A (the 125.0000 LYD money's stamps/side effects), so a newcomer feels continuity without adding a second layout; L1's "one shop/one week" warmth is the best remedy for the owner's "dropped in middle of story" complaint.
   - Do **not** take L4's Home ordering or L1's inline-gloss implementation.
5. **Runner-ups / owner alternatives:** If the owner weights pure forensic/evidence testing above all, **L4** is the runner-up (strongest diagnostic method, complete by-hand Case A/B completion, Three Stories and Reading Key are powerful once the Home is reordered and trimmed). If the owner weights pure novice narrative warmth above spatial whole-system orientation, **L1** is the runner-up (gentlest story and carried slip, but it needs the most Home trimming and has the most stale live step facts). All three should keep the shared non-negotiables fixed before Gate B: settle the truth-pack vs live discrepancies (`UNKNOWN` vs `VERIFYING`, `/return`/status page, seed/reset/app scope, AML 500/search, merchant substatus UI, Fake Rails scenario/Approve paths, mail/MFA rate limit, journal breakdown), build and test real Data Lab actions with safe server-side credentials and read-only pass checks, complete the Arabic-scope owner decision, and re-run 4.8 with new fresh readers after fixes.

---

## 8. Appendix — reader transcripts (verbatim copies)

The seven reader transcripts are embedded below in full so this review is self-contained. They are reproduced verbatim from `design/16-uat-redesign/round-3/reviews/readers/`. No secrets/passwords/tokens/OTPs were present in them.

### A. Deleted-step transcript (`readers/deleted-step.md`)

# Case A do-it test — fresh first-day reader

Prototype used: `/tmp/opencode/review2-deleted-step/L1-deleted/index.html` (opened in Chromium; no repository files, code, truth pack, git history or other UAT files were read). Tested against the live local test server through the real portals only. No passwords, session tokens or live generated OTP values are written here; the test-token toast value was not copied.

Result in one line: I completed the money actions through Step 6 and verified one `SUCCEEDED` payment, one journal entry with five lines, and an idempotent replay — but **not by following the UAT copy alone**: a required approval step is missing, and several other steps are omitted or wrong.

## 1. What I did, step by step (with screen text/statuses)

### Prototype start and Data Lab

- Opened the prototype. Home heading: `One shop, one week`. Clicked `Case A · Days 1–4`. Page heading: `Case A · Days 1–4: the 125.0000 LYD payment that went quiet`.
- On Day 1 preparation I clicked the `Data Lab (quick)` tab. It shows:
  - `NOT WORKING YET — BUILT IN PHASE 4`
  - `Why it is not working today: ...` (old Data Lab's 27 actions broken on this deployment)
  - `If not today: there is no Run control here; switch to By hand and complete Preparation actions 1–3.`
- There was no Run control. I tested **by hand only**, as instructed.

### Day 1 preparation

**Sign-in checks**

- **Admin** at `http://127.0.0.1:8080/` redirected to `/login?redirect=/dashboard`. Fields: `Email or phone`, `Password`; button `Login`. Sign-in went to `/dashboard` with `dev-admin` / `COMPLIANCE`; no MFA prompt appeared.
- **Merchant** at `http://127.0.0.1:8082/login`. Fields: `Email`, `Password`; button `Login`. Sign-in went to `/portal/dashboard`, but the dashboard body showed `Something went wrong` / `unexpected error occurred` / `Retry`, and the browser console reported a `403` on `/api/v1/merchant/stats/overview?period=last_30d&currency=LYD`. The page did **not** show a shop dashboard for `Development Test Merchant`; the account label was `dev-merchant`.
- **Fake Rails** at `https://127.0.0.1:8447/` redirected to `/login?redirect=/dashboard`. Fields: `Username`, `Password`; button `Sign in`. Sign-in went to `/dashboard`, title `Fake Payment Rails · Chaos Tester Portal`. Header: `SANDBOX`, `tester_admin`. Dashboard showed `Degraded`, `5 / 6 checks passing`, failing check `Service readiness` / `Readiness endpoint unavailable`. Menu labels were `Dashboard & readiness`, `Providers & docs`, `Merchants & credentials`, `Transactions`, `Accounts & clearing`, `Scenarios & chaos`, `Webhooks`, `Statements`, `Diagnostics & health`, `Help & glossary`.

**Preparation action 1 — Seed the Sandbox demo workspace**

- Opened Merchant `http://127.0.0.1:8082/portal/sandbox/overview`. The page already had an existing Sandbox workspace from an earlier walk: `1 payments`, `Wallets 1`, `Applications 1`, `Payment links 3`, recent payment `PA-MXZ4MKXE-6F840125…` at `2026-12-22T19:58:35.377Z`, and links from `2026-12-22T19:58:19.629Z`.
- Pressed `Seed demo workspace`. Alert: `Sandbox demo workspace is ready`. The existing links did **not** change: the 125 LYD link remained `sbx_KG4YmKILT2qFVzCW` with `Uses 1/∞` and `Payments 1`. The activity list gained a new `MERCHANT_DEMO_SEED` / `WALLET_TOPUP` at `2026-12-22T21:55:13Z`; Available balance changed from `621.250 LYD` to `500.000 LYD`. No fresh link was created.
- Because the link still had one payment and the UAT requires a fresh pending link for a second run, I tried `Create link` on `/portal/sandbox/links` with Title `UAT Case A 125.000 LYD fresh`. The modal `Create sandbox payment link` showed Application `Sandbox Store & Employee Training`, Amount `125.0000`, Currency `LYD`. Pressing `Create` produced modal text `unexpected error occurred`; the network response was `403` to `POST /api/v1/merchant/sandbox/links` with body:
  `{"code":"APP_SCOPE_VIOLATION","message":"The principal is restricted to specific applications and this one is not among them", ...}`.
- I looked around the Admin portal. Admin `Sandbox Merchants` had two rows: `Sandbox Merchant 0192f6a0` (0 payments) and `Sandbox Merchant 01a292ae` (1 payment). Opening `01a292ae` showed tabs including `Payment links`; that tab was read-only (`3 records`: 25,000, 1,500, 125 LYD, the 125 row `Pending 1/1000000`). There was no create-link action there.
- I inferred the missing reset step: Merchant `Sandbox Overview` → `Reset my sandbox data`. Confirm dialog text: `Reset my sandbox data?` / `This deletes your sandbox wallets, applications, links, payments and Fake Rails test accounts. Sandbox journal entries and GL history are retained; Live data is never touched.` / `Cancel` / `Reset`. Pressed `Reset`; alert `Sandbox data reset`. Overview then showed Wallets 0, Applications 0, Payment links 0, Payments 0, `0.000 LYD`, Active test tokens 0, Fake Rails accounts 101.
- Pressed `Seed demo workspace` again. Alerts: `Sandbox demo workspace is ready` and `Test token (shown once): [value redacted / not recorded]`. Overview then showed Wallets 1, Applications 1, Payment links 3, Payments 0, Available `500.000 LYD`, Active test tokens 1, Fake Rails accounts 101; Recent sandbox activity 7 records (`MERCHANT_RESET` at `21:59:25.957Z`, `MERCHANT_DEMO_SEED` at `21:59:29.567Z`, etc.).
- Opened `/portal/sandbox/links`. Fresh link row:
  `sbx_lDtiFAR6S4qRVyqd` — `Sandbox test checkout — 125.000 LYD` — `125.000 LYD` — `Pending` — `0/∞` — `Sandbox Store & Employee Training` — `Sandbox Primary LYD Wallet` — expiry `—` — Payments `0` — Created `2026-12-22T21:59:29.526Z`.

**Preparation action 2 — Open the checkout link**

- Opened `http://127.0.0.1:8083/pay/sbx_lDtiFAR6S4qRVyqd`. HTTP 200, title `Payment Gateway · Checkout`.
- Screen text included: `Sandbox Merchant 01a292ae`, `Emulated · Fake Rails`, `Emulator`, `Sandbox plane`, `Test mode — no real money will be charged`, `This is a test payment. No real money will be charged.`, `Amount Charged 125.000 LYD`, `Choose Payment Method`, 20 rails including `Edfali` / `One-time code` / `Emulated · Fake Rails` / `Emulator` / `Sandbox plane`.
- The `Test helper` was open by default: `edfali — Fake Rails Secret & Account Balance Inspector`, `Test Accounts (6)`, `Live OTP & Simulator`, `New test account`, `Use account`, balance actions, etc.
- `GET /api/v1/pay/sbx_lDtiFAR6S4qRVyqd` returned `env: SANDBOX`, `executionPlane: SANDBOX`, `merchantTradeName: "Sandbox Merchant 01a292ae"`, `amount: "125.0000"`, `currency: "LYD"`, `testMode: true`, `testModeNotice.key: "Test mode — no real money will be charged"`, and `visibleRails` including `edfali` / `Edfali`.

**Preparation action 3 — Make the pretend bank go quiet**

- Fake Rails `https://127.0.0.1:8447/scenarios`. The page has:
  - `Global presets` — `Apply a deterministic baseline to every rail in this execution plane.` with buttons `Healthy baseline`, `Clean`, `Flaky`, `Timeout on confirm`, `Outage`.
  - Rail table row: `Edfali edfali / edfali OTP pull Enabled 0% 20–120 ms — — Edit scenario`.
- There was no rail selector and no per-rail preset buttons visible on the page. I clicked `Edit scenario` on Edfali. A side drawer opened (`Scenario editor`, `Audit log 6`) with fields and a bottom `Rail presets` row: `Healthy baseline`, `Clean`, `Flaky`, `Timeout on confirm`, `Outage`, then `Close`, `Save scenario`.
- Pressed the drawer's `Timeout on confirm`. Alert: `Preset applied: Timeout on confirm`. Drawer showed `Overall failure chance: 100%`, latency min 40 / max 250, Submission phase weight `100`, `Timeout hang above step TTL` weight `100`.
- Pressed `Save scenario`. Alert: `Scenario saved`. The drawer stayed open and the row behind it looked stale; after reload the row read: `Edfali edfali / edfali OTP pull Enabled 100% Faults possible 40–250 ms — — Edit scenario`, and the top summary showed `Rails with scripted failures 1`.
- Ready check lines both appeared true: Edfali showed 100% with the timeout setup; the checkout page showed merchant, 125.000 LYD, test-mode text/badges and Edfali.

### Day 2 — Step 1: start the payment at checkout

- Opened the checkout link again. Selected the `Edfali` radio card (`role=radio`, text `Edfali One-time code Emulated · Fake Rails Emulator Sandbox plane`). The form showed:
  - `Mobile number *` (placeholder `09XXXXXXXX`)
  - `Verification code *` (placeholder `0000`)
  - `Pay Now`
- Filled Mobile number `0912345678`. Following the UAT (“do not enter the OTP yet — it goes on the next screen”), I left `Verification code` empty and pressed `Pay Now`. **No network POST was sent**; the field displayed `This field is required`.
- I inferred I had to enter the prototype's documented default OTP in that first `Verification code` field. Pressed `Pay Now`; the browser sent `POST /api/v1/pay/sbx_lDtiFAR6S4qRVyqd/initiate` (page-generated request key `chk-047faf47-8fb0-4e1b-9d84-0df864edb600`; payload included `railCode: "edfali"`, `formData: { customer_mobile: "0912345678", otp: ... }`). Response: HTTP `201`, selected fields:
  `attemptId: "01a29fc7-d81b-735b-b209-2e311f113747"`,
  `reference: "PA-MXZ9337X-D633D11C9A"`,
  `status: "SUCCEEDED"`,
  plus `clientAction`, `publicOutputs` keys.
- The page changed to the OTP screen:
  - `Expires At: 9:57`
  - `Enter Verification Code`
  - `One Time Password *`
  - `Enter The Code Sent To ******5678`
  - `Attempts Remaining: 3`
  - `Resend available in 57s`
  - `Resend Code`
  - `Verify & Pay`
- The Test helper now showed `Live generated OTP / confirmation secret for this attempt` with a 4-digit value **different** from the prototype's default OTP (value not recorded), `Auto-fill & confirm OTP (...)`, `Test wrong OTP (...)`, `Payer account: 0912345678`, `Held: 125.0000 LYD`, `Remaining available: 2250.0000 LYD`, `OTP expires at: 2026-12-22T22:03:24.389Z`, and `Recent gateway calls: INITIATE · 200 · ok · 0 ms`.
- The attempt ID and attempt reference were **not visibly shown on the OTP screen**; I took them from the initiate network response.

### Day 2 — Step 2: verify OTP and make the bank go quiet

- Wrote down a confirm idempotency key: `confirm-case-a-deleted-step-20261222` (kept for Step 6).
- Used the recommended API path from the checkout page origin: `POST /api/v1/pay/sbx_lDtiFAR6S4qRVyqd/logs/01a29fc7-d81b-735b-b209-2e311f113747/confirm` with JSON body containing the prototype's documented default OTP and the chosen key.
- The request took **20,243 ms**. Response: HTTP `200`:
  `{"attemptId":"01a29fc7-d81b-735b-b209-2e311f113747","reference":"PA-MXZ9337X-D633D11C9A","status":"UNKNOWN","canonicalError":"MISSING_REQUIRED_OUTPUT: status, provider_reference","clientAction":null}`
- Because I used the API confirm path, I did not observe a page button changing to `Confirming your payment`; the page did not show `Payment Complete`.
- The Fake Rails transaction Inspect later showed an `Expected OTP` 4-digit value different from the prototype's default (value not recorded); nevertheless the default OTP request succeeded through the timeout, consistent with the prototype's Proof fold note that the timeout preset hides the OTP check.

### Day 2 — Step 3: prove nobody has been charged yet (read-only)

- Admin `http://127.0.0.1:8080/sandbox/mirror/transactions?open=01a29fc7-d81b-735b-b209-2e311f113747`. The Sandbox page was active (`Sandbox execution plane`, `You are editing Sandbox data only`).
  - Summary: `Attempts (24h) 1`, `Settled Succeeded 0`, `In flight / verifying Open 1`, `Failed 0`, `Escalated to case 0`.
  - Row: `PA-MXZ9337X-D633D11C9A` — `Dec 23, 2026, 12:03:24 AM` — **`VERIFYING`** — `125.000 LYD` — `Sandbox Merchant 01a292ae` — `Sandbox Store & Employee Training` — `edfali` — `edfali` — `Emulated · Fake Rails` / `Emulator` / `Live plane` — provider ref `FK-EDFALI-179797…` — ledger entry `—`.
  - Drawer `Transaction detail`: `PA-MXZ9337X-D633D11C9A`, status area showed `MISSING_REQUIRED_OUTPUT: status, provider_reference`, `Created Dec 23, 2026, 12:03:24 AM`, `Expires Dec 23, 2026, 12:13:24 AM`, `Link key sbx_lDtiFAR6S4qRVyqd`, `Ledger entry —`, `Provider reference FK-EDFALI-1797977004110-1c8beb19`, `Step logs 6`, `Inbound webhooks 0`, `Checkout retry group 1`.
- Admin Live `Transactions & Webhooks` at `/transactions?open=...`: `14,916 records`; our reference was **not present**; browser console logged a `404`. (Expected per UAT that Sandbox attempts are not in Live, but the `?open=` request itself produced a console 404.)
- Payer logs endpoint `GET /api/v1/pay/sbx_lDtiFAR6S4qRVyqd/logs/01a29fc7-d81b-735b-b209-2e311f113747`: HTTP 200, `status: "VERIFYING"`, `substatus: "MISSING_REQUIRED_OUTPUT: status, provider_reference"`, `providerReference: "FK-EDFALI-1797977004110-1c8beb19"`, `updatedAt: "2026-12-22T22:05:20.127Z"`.
- Fake Rails `https://127.0.0.1:8447/transactions`: `2 matching records`.
  - Our row: `Edfali` / `edfali` — `PA-MXZ9337X-D633D1…` — `FK-EDFALI-17979770…` — `125.0000 LYD` — `OTP_PULL` — **`Awaiting action`** — `23/12/2026, 00:03:24` — `Inspect`.
  - Other (older walked) row: `PA-MXZ4MKXE-6F8401…` — `125.0000 LYD` — `Paid` — `22/12/2026, 21:58:35`.
  - Inspect drawer for ours: `PA-MXZ9337X-D633D11C9A` / `edfali · OTP_PULL · Awaiting action`; `Execution plane SANDBOX`, `Environment SANDBOX`, `Our reference PA-MXZ9337X-D633D11C9A`, `Provider reference FK-EDFALI-1797977004110-1c8beb19`, `Amount 125.0000 LYD`, `Settled amount —`, `Gateway fee 0.0000 LYD`, `Held amount 125.0000`, `Customer identifier ******5678`, `Expected OTP` (value omitted), `Assigned fail phase SUBMIT`, `Assigned failure mode TIMEOUT_HANG_ABOVE_STEP_TTL`, `Inquiry override —`, `Manual FSM-safe actions` with `Approve`, `Approve amount mismatch`, `Approve late`, `Capture`, `Void`, `Reject`, `Cancel transaction`.
- I did not query the journal list at this moment; the Admin transaction drawer showed `Ledger entry —`.

### Day 3 — the missing Step 4 and Step 5a

- The prototype's `Next → Day 3 · Step 4: make the bank approve the held payment` link points to `#case-a/step-5a`. That section is titled `Day 3 · Step 5a of 6 — Restore Edfali to healthy before asking` and begins `Where this sits on the slip: Wednesday, right after the bank approved.` It has **no action block for approving the held transaction**. The on-page contents list both `Step 4 bank approves` and `Step 5a restore healthy` pointing at the same anchor.
- I inferred the missing action: Fake Rails → Transactions → our row `Inspect` → `Manual FSM-safe actions` → `Approve`.
  - Clicked `Approve`. Alert: `Transaction action applied`.
  - Drawer header changed to `PA-MXZ9337X-D633D11C9A` / `edfali · OTP_PULL · Paid`; `Settled amount 125.0000 LYD`; `Updated 23/12/2026, 00:05:57`.
  - The action area changed to a refund panel (`This payment is captured or partially refunded. Refund the full remaining amount or enter a partial amount.`). The row behind the drawer stayed stale (`Awaiting action`) until reload.
- Step 5a restore healthy:
  - Fake Rails `/scenarios` → Edfali `Edit scenario` → drawer `Rail presets` → `Healthy baseline`.
  - Alert: `Preset applied: Healthy baseline`. Drawer values: `Overall failure chance: 0%`; Latency min `20`, max `120`; baseline weights restored (e.g. Submission 40; `Timeout hang above step TTL` weight `14`, **not 0**).
  - Pressed `Save scenario`; alert `Scenario saved`.
  - After reload the Edfali row read: `Edfali edfali / edfali OTP pull Enabled 0% 20–120 ms — — Edit scenario`; top summary `Rails with scripted failures 0`.

### Day 3 — Step 5b: ask the bank for the real answer

- Opened `http://127.0.0.1:8083/pay/status?attempt_token=PA-MXZ9337X-D633D11C9A&reference=PA-MXZ9337X-D633D11C9A`.
- Page text: `Returning from the payment provider` / **`Network error. Please try again.`** / `Try again`.
- Network/browser log:
  - Request `GET http://127.0.0.1:8083/api/v1/return/PA-MXZ9337X-D633D11C9A`.
  - Console CSP error: `Connecting to 'http://localhost:5103/pay/status?attempt_token=PA-MXZ9337X-D633D11C9A&reference=PA-MXZ9337X-D633D11C9A' violates the following Content Security Policy directive: "default-src 'self'"`.
  - Failed request to `http://localhost:5103/pay/status?...` (`net::ERR_BLOCKED_BY_CSP` / csp).
  - Clicking `Try again` produced the same result.
- Tried the direct documented API in the browser: navigating to `http://127.0.0.1:8083/api/v1/return/PA-MXZ9337X-D633D11C9A` received HTTP `302` with:
  `Location: http://localhost:5103/pay/status?attempt_token=PA-MXZ9337X-D633D11C9A&reference=PA-MXZ9337X-D633D11C9A`
  and then the browser navigation timed out/ended at `about:blank` because that host is dead.
- Despite the UI failure, the backend inquiry had run. Payer logs endpoint after the status-page requests returned:
  `status: "SUCCEEDED"`, `substatus: null`, `providerReference: "FK-EDFALI-1797977004110-1c8beb19"`, `createdAt: "2026-12-22T22:03:24.044Z"`, `updatedAt: "2026-12-22T22:06:57.499Z"`.
- I could not observe `Payment Complete` or a receipt on the status page.
- Admin Sandbox Journal Entries (`/sandbox/mirror/finance/journal-entries`) showed `Journal entries 6`, `Unbalanced entries Passed 0`, and row:
  - `01a29fcb-19c…` — `Payment Attempt` — `01a29fc7-d81b-…` — `Platform-held confirmation with gateway fee accrual` — Lines `5` — Total debit `126.500 LYD` — Total credit `126.500 LYD` — `Balanced` — Posted at `Dec 23, 2026, 12:06:57 AM`.
  - Opened `Inspect T-account`: `Journal entry` / `Payment Attempt` / `Balanced` / `Σ Debits = Σ Credits`, `Double-entry lines 5 lines`:
    1. `GATEWAY_CLEARING` debit `125.000`
    2. `GATEWAY_FEE_EXPENSE` debit `1.500`
    3. `MERCHANT_WALLET` credit `121.250`
    4. `PLATFORM_INCOME` credit `3.750`
    5. `GATEWAY_FEE_ACCRUAL` credit `1.500`
    Totals: `126.500` debit, `126.500` credit.

### Day 4 — Step 6: replay the exact same confirm request

- Sent the exact same confirm request again through the checkout page origin:
  `POST /api/v1/pay/sbx_lDtiFAR6S4qRVyqd/logs/01a29fc7-d81b-735b-b209-2e311f113747/confirm` with the same OTP and the exact same idempotency key `confirm-case-a-deleted-step-20261222`.
- Response: HTTP `200` in `13 ms`:
  `{"attemptId":"01a29fc7-d81b-735b-b209-2e311f113747","status":"SUCCEEDED"}`.
- Merchant `Sandbox Checkout Links` row after replay:
  `sbx_lDtiFAR6S4qRVyqd` — `Sandbox test checkout — 125.000 LYD` — `125.000 LYD` — `Pending` — `1/∞` — `Sandbox Store & Employee Training` — `Sandbox Primary LYD Wallet` — `—` — Payments `1` — Created `2026-12-22T21:59:29.526Z`. Summary: `Payment links 3`, `Confirmed payments 1`, `Uses 3000000`.
- Admin `Sandbox Transactions`: one row only for the link/attempt:
  `PA-MXZ9337X-D633D11C9A` — `SUCCEEDED` — `125.000 LYD` — ledger entry `01a29fcb-1…`.
- Admin `Sandbox Journal Entries`: still 6 total entries (retained history plus this attempt), exactly **one** row with reference `01a29fc7-d81b-…`, `5` lines, `126.500` debit and `126.500` credit, `Balanced`. No second charge appeared.

## 2. Guesses & gaps

1. **Fresh link for a second run.** The UAT says press `Seed demo workspace` once, and separately says to use a fresh pending 125.0000 LYD link for a second run. Pressing `Seed demo workspace` on the already-used workspace returned success but left the same three links and the same 125 LYD link with `1/∞` and `1` payment. `Create link` failed with `403 APP_SCOPE_VIOLATION` and only a generic `unexpected error occurred` modal. I guessed `Reset my sandbox data` before `Seed demo workspace`; only then did fresh link `sbx_lDtiFAR6S4qRVyqd` appear. The UAT never says to reset, never warns the seed is idempotent/reuses links, and never mentions `APP_SCOPE_VIOLATION`.
2. **Which merchant/application.** Admin `Sandbox Merchants` had two Sandbox merchants and the Payment links tab on `01a292ae` was read-only. I guessed I should stay on the Merchant portal path and that the fresh Sandbox app could not be used from the merchant's restricted app scope.
3. **First-form OTP.** The UAT says leave the OTP for the next screen. The real initial form marks `Verification code *` required; pressing `Pay Now` without it validates locally (`This field is required`) and sends no request. I guessed I should enter the documented default OTP there; after that the screen did move to `Enter Verification Code` and the initiate request included both mobile and OTP fields.
4. **Attempt ID/reference location.** The UAT says record them from the next screen/response. They were not visible on the OTP screen; I had to pull them from the `/initiate` network response.
5. **Which OTP is real.** The checkout Test helper showed a live generated 4-digit OTP different from the prototype default; Fake Rails Inspect also showed a different `Expected OTP` (both values omitted). I followed the prototype's default OTP for the confirm request and it worked through the timeout. I would have been unsure which code to use if it had returned `WRONG_OTP`.
6. **Scenario editing.** I had to guess that `Edit scenario` opens the per-rail editor, that `Rail presets` live inside that drawer, and that `Save scenario` is required after choosing a preset. I also had to ignore the top `Global presets` buttons, which apply to every rail in the plane. After saving, I had to reload/close the drawer to see the updated row because the table behind the drawer stayed stale.
7. **Missing approval action.** I had to infer `Approve` on the Fake Rails transaction. The UAT never tells the tester to open the Fake Rails transaction or press `Approve`. Of the available buttons (`Approve`, `Approve amount mismatch`, `Approve late`, `Capture`, `Void`, `Reject`, `Cancel transaction`), `Approve` was the only obvious match for "bank approve the held payment"; it moved the transaction straight to `Paid`.
8. **Status-page workaround did not work.** The UAT's "If not" note says to type the `:8083` status URL manually if `/return` redirects to `http://localhost:5103`. I did type it manually; the page still showed `Network error` because its own fetch calls `/api/v1/return/<reference>` and follows the same dead-host 302 (blocked by CSP). I relied on the payer logs endpoint and Admin Sandbox Journal Entries to verify success and could not see the promised `Payment Complete` receipt page.
9. **Counting "attempts on the link".** I counted via Merchant Sandbox Links (`Payments 1`, `1/∞`) and Admin Sandbox Transactions (one row); I did not use a database console or server internals.
10. **Data Lab.** Skipped by design; it is honestly marked `NOT WORKING YET — BUILT IN PHASE 4`, with no Run control and an explicit instruction to use By hand.

## 3. Unknown words

The prototype defines many domain terms inline, so these were not blockers: shop/merchant, buyer, payment gateway, payment link, checkout/merchant/admin portals, provider/provider family, rail, gateway, route, payment attempt, link key, attempt reference, application, wallet, test server, Live plane, Sandbox plane, UAT Studio, Data Lab, fold, action block, guard pipeline, merchant posture, daily ceiling, screening, velocity limits, AML, link slot, flow, CREATED, AWAITING_CUSTOMER, VERIFYING, SUCCEEDED, UNKNOWN, journal entry, double-entry ledger, journal line, GL account, append-only, approval/maker/checker/four-eyes, confidential AML, tipping-off guard, OTP, TTL, idempotency key, attempt group, canonical error, provider_reference, clientAction, Sandbox inspector, Live Mirror.

Words/labels I met on screen that the UAT did **not** explain (or only partly explained):

- `Unclassified provider` — shown on Merchant Sandbox Overview and Admin Sandbox pages even though the provider badges say `Emulated · Fake Rails`/`Sandbox plane`.
- `Drift` (top bar in Admin), `Exit sandbox`, `T-account`, `Inspect T-account`, `Step logs`, `Checkout retry group`.
- `Faults possible` — Fake Rails scenario state wording after setting 100% failure (the UAT says `Failure 100%`).
- `FSM-safe actions`, `Bypass magic triggers`, `Phase failure weights`, `Failure mode weights`, `Forced outcome`, `TIMEOUT_HANG_ABOVE_STEP_TTL`, `SUBMIT` — raw scenario-editor terminology.
- `Expected OTP`, `Live OTP & Simulator`, `Ad-hoc Test Account`, `Secret & Account Balance Inspector` — Test helper/Fake Rails terms.
- `Hosted & helper` tab; `Manual FSM-safe actions`.
- `APP_SCOPE_VIOLATION` (surfaced only in the network response; the UI hid it behind `unexpected error occurred`).
- `MISSING_REQUIRED_OUTPUT: status, provider_reference` — UAT explains the concept of canonical error, but the raw label appears on the Admin transaction drawer as a substatus.
- `Sandbox test-mode badge` — the phrase in the UAT is not a literal label; the screen shows separate badges (`Emulated · Fake Rails`, `Emulator`, `Sandbox plane`) and the banner `Test mode — no real money will be charged`.
- Journal line labels `GATEWAY_CLEARING`, `GATEWAY_FEE_EXPENSE`, `GATEWAY_FEE_ACCRUAL`, `PLATFORM_INCOME` — the T-account drawer does not explain them.

## 4. Mismatches between the UAT text and the real app

1. **Seed demo workspace is not a fresh workspace on a re-run.** UAT "SEE" says counts show 1 wallet, 1 application and 3 links and implies the action prepares the day; on the already-used server, `Seed demo workspace` left the old links (including the used 125 link) and only added a seed/top-up activity. The UAT says "The first run's completed link cannot be paid again" but does not give the required `Reset my sandbox data` step. Also `Create link` in Merchant Sandbox Links fails with `403 APP_SCOPE_VIOLATION` because the merchant's app scope does not include the Sandbox app.
2. **Merchant login.** UAT says the Merchant portal opens on the shop's dashboard for `Development Test Merchant`. Actual `/portal/dashboard` showed `Something went wrong / unexpected error occurred / Retry`, a console `403` on `/api/v1/merchant/stats/overview?period=last_30d&currency=LYD`, and the account label `dev-merchant`. The Sandbox merchant is named `Sandbox Merchant 01a292ae`, not `Development Test Merchant`.
3. **Fake Rails menu wording.** UAT says the menu includes `Providers`; actual label is `Providers & docs`. Dashboard showed `Degraded` with `5 / 6 checks passing` and `Readiness endpoint unavailable`.
4. **Fake Rails scenario controls.** UAT says `Select rail Edfali; under Rail presets press Timeout on confirm`. Actually the top `Rail presets` are labelled `Global presets` and apply to every rail; per-rail presets are inside the Edfali row's `Edit scenario` drawer, and you must press `Save scenario`. UAT also does not mention the drawer staying open/stale row.
5. **Scenario wording/restore values.** After `Timeout on confirm`, the row says `100% Faults possible`, not `Failure 100%`; the drawer matches 100% failure, 40–250 ms, Submission phase weight 100, Timeout hang above step TTL weight 100, and toast `Preset applied: Timeout on confirm` matches. After `Healthy baseline`, UAT says "timeout weights return to 0"; actual drawer restored baseline weights (Timeout hang weight `14`) and set overall failure chance to 0%.
6. **Checkout prep screen.** UAT says `125.0000 LYD`; the page displays `125.000 LYD` (the API summary has `125.0000`). There is no single literal `Sandbox test-mode badge`; there are provider/plane badges and a test-mode banner. Test helper is open by default and adds a long list of accounts.
7. **Step 1 form.** UAT says enter mobile, press Pay Now, wait for OTP screen, and do not enter OTP yet. Actual form requires `Verification code *` on the same first screen; leaving it blank blocks `Pay Now` with `This field is required` and sends no request. After filling it, the page goes to the OTP screen, which asks for `One Time Password *` again. Attempt ID/reference are not shown on the screen; only in the network response. Also UI generate its own initiate idempotency key (`chk-...`), not the `uat-case-a-...` key shown in the UAT API example.
8. **Step 2 OTP value.** UAT says to use the documented default OTP and, if wrong, use the OTP shown on the Fake Rails transaction/account. The Test helper and Fake Rails Inspect showed different 4-digit live/expected OTP values (omitted here); the documented default still worked through the timeout. UAT text says the button shows `Confirming your payment`; using the recommended API path I did not observe the button state. The exact confirm response (HTTP 200, `UNKNOWN`, canonical error, `clientAction: null`) matched.
9. **Step 3 Admin status.** UAT says `Attempt status UNKNOWN`. By the time I opened Admin `Sandbox Transactions` and the payer logs endpoint, the status was **`VERIFYING`** (`In flight / verifying Open 1`, substatus `MISSING_REQUIRED_OUTPUT: status, provider_reference`), while Fake Rails correctly showed `Awaiting action` and held `125.0000 LYD`. The Admin row also displayed `Emulated · Fake Rails` / `Emulator` / **`Live plane`** on the Sandbox page. `?open=<attemptId>` on Admin Live Transactions produced a `404` console error (attempt absent, as expected).
10. **Missing Step 4 / numbering.** The UAT tab/link says `Step 4: make the bank approve the held payment`, but links to `#case-a/step-5a`; the page then starts `Day 3 · Step 5a of 6 — Restore Edfali to healthy before asking` and assumes `right after the bank approved`. There is no Step 4 heading or action block, and no instruction to press `Approve` in Fake Rails. The "Proof" fold mentions the transaction is waiting for a tester to approve, and Step 5b's "If not" says confirm it is `PAID`, but neither tells you how.
11. **Step 5b redirect.** UAT main "SEE" says the direct `/return/<reference>` call returns HTTP 302 to `/pay/status?...` (correct path). Actual 302 `Location` is `http://localhost:5103/pay/status?...` (dead host), causing the status page to show `Network error. Please try again.` and CSP errors. The UAT "If not" note warns about this dead host, but its workaround ("type the :8083 status URL above manually") does **not** work: the page's own fetch still follows the dead redirect. I could not see `Payment Complete` or a receipt; backend result was `SUCCEEDED` per payer logs. UAT quotes ledger totals `126.5000`; Admin UI displays `126.500` for debits/credits.
12. **Minor label/copy differences.** `Admin portal → Transactions` is actually `Transactions & Webhooks`; the Sandbox mirror page is titled `Transactions` under the Sandbox banner; sandbox journal list shows `126.500` not `126.5000`; `Uses 1/∞` in Merchant vs `1/1000000` in Admin; success row says `Succeeded` in the Merchant overview vs `SUCCEEDED` in Admin. Data Lab's honest not-working notice is accurate.

## 5. Did I complete Case A, and why/why not?

**Functionally, yes — but not strictly by following the UAT copy.**

I completed the full money outcome of Case A on the Sandbox plane:

- started a 125.0000 LYD payment on fresh link `sbx_lDtiFAR6S4qRVyqd` (attempt `01a29fc7-d81b-735b-b209-2e311f113747`, reference `PA-MXZ9337X-D633D11C9A`);
- confirmed it to HTTP 200 `UNKNOWN` with `MISSING_REQUIRED_OUTPUT: status, provider_reference` after a 20.2 s timeout;
- saw Fake Rails holding it as `Awaiting action` with `Held amount 125.0000`;
- added the omitted manual Fake Rails `Approve` action (transaction became `Paid`, settled `125.0000 LYD`);
- restored Edfali to healthy;
- triggered the inquiry via the status page (which failed visually with `Network error`), after which the payer logs showed `SUCCEEDED` and Admin showed one balanced journal entry with five lines totaling `126.500` debit/credit;
- replayed the exact confirm request and got HTTP 200 `{"attemptId":"...","status":"SUCCEEDED"}`, with still one attempt on the link, one journal entry, five lines, no second charge.

I did **not** complete it "as written" because:

1. **A required step is missing from the UAT copy:** the instruction to approve the held Fake Rails transaction (`Fake Rails → Transactions → Inspect → Approve`). Step 4's link points to the Step 5a heading, which tells you to restore health "right after the bank approved" without telling you to approve it. Without the inferred `Approve` action, the transaction stays `Awaiting action` and Step 5b cannot produce a `Paid` bank answer.
2. The re-run path requires an unstated `Reset my sandbox data` before `Seed demo workspace`; pressing only `Seed demo workspace` does not give a fresh link, and `Create link` fails with `APP_SCOPE_VIOLATION`.
3. Step 1 requires entering a verification code on the first form even though the copy says not to enter the OTP until the next screen.
4. Step 5b's promised `Payment Complete` receipt page could not be reached because of the `localhost:5103` redirect/CSP defect; the UAT's manual-URL workaround does not fix it.

The Data Lab honestly states it is not working yet and offers no Run control; I did not pretend to use it.


---

### B. Home-only L1 transcript (`readers/home-L1.md`)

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


---

### C. Home-only L4 transcript (`readers/home-L4.md`)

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


---

### D. Home-only L5 transcript (`readers/home-L5.md`)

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


---

### E. L1 full reader transcript (`readers/L1.md`)

# L1 UAT reader transcript — fresh first-day engineer

Test date: 2026-12-22/23 UTC (server UI times shown in EET, UTC+2).
Prototype read/opened in Chromium: `/home/salem/payment-gateway-monolith/design/16-uat-redesign/round-3/agent1/L1/index.html` only. No repository code, database, truth pack or other UAT files were inspected. All live actions were done through the listed portals/APIs in a real browser (Playwright Chromium) or the UAT's documented API equivalents. No passwords, tokens, sign-in codes or reset codes are written here.

## 1. Prototype Home walk

- Opened the prototype directly in Chromium. Title: `One shop, one week — L1 UAT prototype`. Where-bar: `You are at: Home · Monday, before opening`. No console/page errors.
- Home presented one primary button/link: `Start Day 1: open the shop's test counter` (footer link `Start Day 1 → Case A preparation`). Clicked it.
- Landed at `index.html#case-a/prep`; where-bar changed to `You are at: Case A · Days 1–4 · the 125.0000 LYD Sandbox payment`; heading `Day 1 · Prepare a Sandbox payment that will make the bank go quiet`. The by-hand panel opened first.
- Clicked the `Data Lab (quick)` tab: panel showed `NOT WORKING YET — BUILT IN PHASE 4` and the explanation that the old Data Lab's 27 actions are broken on this deployed test server, with **no Run control**. Switched back to `By hand (open first)`. I therefore tested by hand only, as instructed.
- The prototype explicitly says `This prototype does not run the check`; the ready checks below were read from the real apps by eye/API.

## 2. Case A — by hand on the live test server

### Day 1 preparation

1. **Admin sign-in** (`dev-admin@payment-gateway.local`, credentials supplied via environment, not written): Admin portal `http://127.0.0.1:8080/` redirected to `/login?redirect=/dashboard`; title `Payment Gateway · Admin`; fields `Email or phone`, `Password`; clicked `Login`; landed `/dashboard`.
   - Actual left nav groups: OVERVIEW, REPORTING, ONBOARDING, GOVERNANCE, OPERATIONS, FINANCE, GATEWAYS, SANDBOX & FAKE RAILS, SANDBOX LIVE MIRROR, LEARNING. There is **no group label `AML & Compliance`**; the AML links (`AML Cases`, `AML Screenings`, `AML Rules`, `AML Reports`) sit under **GOVERNANCE**. `SANDBOX & FAKE RAILS` exists. (Mismatch vs Case B wording; see Mismatches.)
2. **Merchant sign-in** (`dev-merchant@payment-gateway.local`): `http://127.0.0.1:8082/login`; fields Email/Password; landed `/portal/dashboard`; title `Payment Gateway · Merchant`.
3. **Seed Sandbox demo workspace**:
   - Opened Merchant portal nav item labelled **`Sandbox Overview & Seeder`** (URL `/portal/sandbox/overview`; UAT calls it "Sandbox Overview"). Header read `Sandbox Overview` / `Sandbox` / `A separate database, a separate core node, and zero real money.`
   - First click of `Seed demo workspace` showed toast `Sandbox demo workspace is ready`, but the links stayed the pre-existing 2026-12-22 seeded rows (same 3 keys; the 125.000 LYD link already had 1 payment). It was idempotent, not a fresh clean workspace.
   - Tried the UAT's repeat-run advice "create a new 125.0000 LYD link in Merchant portal → Sandbox Links". Actual nav/page label is **`Sandbox Checkout Links`** (`/portal/sandbox/links`). Opened `Create link`; the modal was prefilled: Application `Sandbox Store & Employee Training`, Title `Sandbox test link`, Description `Created from Sandbox Studio`, Amount `125.0000`, Currency `LYD`, Fee bearer `MERCHANT ABSORBS`, Max uses `1`. Pressed `Create`: toast **`unexpected error occurred`**; network showed `POST /api/v1/merchant/sandbox/links` → **403 `APP_SCOPE_VIOLATION`** `The principal is restricted to specific applications and this one is not among them`.
   - Workaround (my guess, not in UAT text): on `Sandbox Overview & Seeder` pressed `Reset my sandbox data`; modal read `Reset my sandbox data? This deletes your sandbox wallets, applications, links, payments and Fake Rails test accounts. Sandbox journal entries and GL history are retained; Live data is never touched.` Clicked `Reset` → toast `Sandbox data reset`. Then pressed `Seed demo workspace` → toast `Sandbox demo workspace is ready` plus a `Test token (shown once): …` toast (value deliberately not recorded) → counts `Wallets 1`, `Applications 1`, `Payment links 3`, `Payments 0`.
   - Fresh links on `Sandbox Checkout Links` (title prefix `Sandbox test checkout —`): `sbx_F-N0lrjhT0yP2ro7` 25,000.000 LYD; `sbx_-b_hqZgBTQCNAcXg` 1,500.000 LYD; **`sbx_kUxfV2VGRJ-ZtNkK`** **125.000 LYD**, state `Pending`, uses `0/∞`, application `Sandbox Store & Employee Training`, wallet `Sandbox Primary LYD Wallet`, payments `0`.
4. **Open 125 link / checkout ready check**:
   - Opened `http://127.0.0.1:8083/pay/sbx_kUxfV2VGRJ-ZtNkK`.
   - Visible page text: `Sandbox Merchant 01a292ae | Emulated · Fake Rails | Emulator | Sandbox plane | Test mode — no real money will be charged | This is a test payment. No real money will be charged. | Payment Summary | Amount Charged 125.000 LYD | Choose Payment Method` followed by 20 rails including **Edfali — One-time code**.
   - `GET /api/v1/pay/sbx_kUxfV2VGRJ-ZtNkK` → HTTP 200: `merchantTradeName: "Sandbox Merchant 01a292ae"`, `amount: "125.0000"`, `currency: "LYD"`, `testMode: true`, `env: "SANDBOX"`, `executionPlane: "SANDBOX"`, `status: "PENDING"`, 20 visible rails including `edfali`.
   - Note: merchant trade name on checkout is `Sandbox Merchant 01a292ae`, not "Sandbox Store & Employee Training" (the application name / walked-proof name).
5. **Fake Rails sign-in and "Timeout on confirm"**:
   - Opened `https://127.0.0.1:8447/` (self-signed cert accepted); login page `Sign in to the tester portal`, fields Username/Password, button `Sign in`; landed `/dashboard`. Dashboard shows `SANDBOX` badge, 20 providers, `5 / 6 checks passing` with `Fail Service readiness — Readiness endpoint unavailable` (the known `/ready` defect), `Store mode postgres`, `Schema version 5`.
   - Opened `Scenarios & chaos` (`/scenarios`). Actual layout: **Global presets** at top (`Healthy baseline`, `Clean`, `Flaky`, `Timeout on confirm`, `Outage`) that say they apply to every rail, then a `Rail scenarios` table of 20 records with an `Edit scenario` button per row.
   - Guessed the intended per-rail path: clicked `Edit scenario` on the **Edfali** row. This opened a side panel `Edfali | edfali · edfali | Scenario editor | Audit log` with fields (Rail enabled, Overall failure chance, latency min/max, phase failure weights INITIATE/SUBMIT/VERIFY/WEBHOOK/REFUND, failure mode weights including `Timeout hang above step TTL`, webhook settings) and, at the bottom, **`Rail presets`** (`Healthy baseline`, `Clean`, `Flaky`, `Timeout on confirm`, `Outage`) plus `Close`/`Save scenario`.
   - Pressed the **editor's** `Timeout on confirm` (not the top global one, which would affect all rails) → toast `Preset applied: Timeout on confirm`. Pressed `Save scenario` → toast `Scenario saved` (UAT did not mention this extra Save step).
   - Reopened/ reloaded `/scenarios`: Edfali row now `Edfali | edfali / edfali | OTP pull | Enabled | 100% | Faults possible | 40–250 ms`. In the editor: `Overall failure chance: 100%`; latency min 40 / max 250; phase weight SUBMIT = 100; failure-mode `Timeout hang above step TTL` = 100. (Before reload the table row still showed 0% — stale row UI.)
   - **Ready check (shared)**: Line 1 true (Edfali 100% failure, latency 40–250 ms, SUBMIT weight 100, Timeout hang weight 100). Line 2 true (sbx_ link opens, 125.0000 LYD, test-mode badge, Edfali visible rail, merchant name present on summary).

### Day 2, Step 1 — Start the payment at checkout

- Opened `/pay/sbx_kUxfV2VGRJ-ZtNkK`; clicked the **Edfali** rail choice.
- **Mismatch**: the page showed both `Mobile number *` (`09XXXXXXXX`) and `Verification code *` (`0000`) visible on the same form before `Pay Now`. UAT says enter mobile, press Pay Now, and "do not enter the OTP yet — it goes on the next screen." Pressing `Pay Now` with only `0912345678` produced field error **`This field is required`** and sent no request.
- Used the documented API equivalent from the UAT:
  `POST http://127.0.0.1:8083/api/v1/pay/sbx_kUxfV2VGRJ-ZtNkK/initiate` with `{"railCode":"edfali","formData":{"customer_mobile":"0912345678","otp":"<documented default OTP>"},"idempotencyKey":"uat-case-a-l1-<suffix>"}`.
  - HTTP **201**: `attemptId: "01a29fd7-a200-76f7-8ba3-ed0320794372"`, `reference: "PA-MXZ9P9MF-739EA495DD"`, `status: "SUCCEEDED"`, `clientAction: {"kind":"SHOW_OTP_FORM","otp_length":4,"max_attempts":3,"resend_cooldown_seconds":60,"expires_at":"2026-12-22T22:30:38.773Z","masked_phone":"******5678"}`, `publicOutputs: {"actionType":"SHOW_OTP_FORM"}`.
  - Known wording mismatch reproduced: initiate reply status says `SUCCEEDED` (step outcome) while `GET /api/v1/pay/<key>/logs/<attemptId>` → HTTP 200 shows **`status: "AWAITING_CUSTOMER"`**, `substatus: null`, `clientAction.kind: SHOW_OTP_FORM`, no canonical error. Link status still `PENDING`.

### Day 2, Step 2 — Verify OTP and make the bank go quiet

- Chose confirm idempotency key `confirm-case-a-l1-<suffix>` (kept in process/state for replay; no secret).
- Sent documented API confirm: `POST http://127.0.0.1:8083/api/v1/pay/sbx_kUxfV2VGRJ-ZtNkK/logs/01a29fd7-a200-76f7-8ba3-ed0320794372/confirm` with `{"otp":"<documented default OTP>","idempotencyKey":"confirm-case-a-l1-<suffix>"}`.
- Took **20,145 ms**. **Mismatch**: reply was HTTP **200** `{"attemptId":"01a29fd7-a200-76f7-8ba3-ed0320794372","reference":"PA-MXZ9P9MF-739EA495DD","status":"VERIFYING","canonicalError":null,"clientAction":null}` — **not** `status: UNKNOWN` with `canonicalError: "MISSING_REQUIRED_OUTPUT: status, provider_reference"` as UAT says.
- `GET .../logs/<attemptId>` after confirm: `status: "VERIFYING"`, `providerReference: "FK-EDFALI-1797978038818-f5a2324d"`, `clientAction` still `SHOW_OTP_FORM`, `updatedAt` changed over time (22:21:04 → 22:21:35 → 22:22:39) while VERIFY steps ran. Attempt **never showed UNKNOWN** in the payer logs/Admin UI.
- Admin attempt detail `Step logs` (found later) showed the timeout did happen at step level: `INITIATE HTTP 200 SUCCEEDED 308 ms`; `VERIFY HTTP 200 VERIFYING 222 ms`; `VERIFY HTTP 200 VERIFYING 221 ms`; **`SUBMIT HTTP 504 UNKNOWN 20.1 s`**; then repeated `VERIFY HTTP 200 VERIFYING` (212 ms, 224 ms). So the step log matches UAT's `SUBMIT | UNKNOWN | 504` but the attempt row/response stayed VERIFYING.
- Fake Rails transaction for this attempt: `PA-MXZ9P9MF-739EA495DD`, transaction ID `01a29fd7-a222-72dd-ae82-8bc42cf706c2`, status **`Awaiting action`**, `Held amount 125.0000`, `Settled amount —`, assigned fail phase `SUBMIT`, assigned failure mode `TIMEOUT_HANG_ABOVE_STEP_TTL`, expected OTP different from the one entered (timeout preset hid OTP check; same pattern as UAT walked run).

### Day 2, Step 3 — Prove nobody has been charged yet

- Opened Admin portal → `Sandbox Live Mirror` → **`Sandbox Transactions`** (`http://127.0.0.1:8080/sandbox/mirror/transactions`).
  - Summary: `Attempts (24h) 1`, `Settled Succeeded 0`, `In flight / verifying Open 1`, `Failed 0`; table row: `PA-MXZ9P9MF-739EA495DD | Dec 23, 2026, 12:20:38 AM | VERIFYING | 125.000 LYD | Sandbox Merchant 01a292ae | Sandbox Store & Employee Training | edfali | edfali | Emulated · Fake Rails | Emulator | Live plane | FK-EDFALI-179797… | Ledger entry — | Inspect`. (Actual status `VERIFYING`, not `UNKNOWN` as UAT expects; the provider cell in the Sandbox mirror also displayed a `Live plane` label, which confused me.)
  - Opened `Inspect`: `Transaction detail PA-MXZ9P9MF-739EA495DD`, tabs `Summary / Step logs 7 / Inbound webhooks 0`; `Ledger entry —`; `Step logs` list as quoted above (SUBMIT HTTP 504 UNKNOWN 20.1 s).
- Fake Rails portal → `Transactions`: row `Edfali | edfali | PA-MXZ9P9MF-739EA4… | FK-EDFALI-17979780… | 125.0000 LYD OTP_PULL | Awaiting action | 23/12/2026, 00:20:38 | Inspect`. Opened Inspect: `Status Awaiting action`, `Amount 125.0000 LYD`, `Settled amount —`, `Held amount 125.0000`, `Customer identifier ******5678`, `Assigned fail phase SUBMIT`, `Assigned failure mode TIMEOUT_HANG_ABOVE_STEP_TTL`.
- Admin → `Sandbox Live Mirror` → `Sandbox Journal Entries` (`/sandbox/mirror/finance/journal-entries`): no entry for this attempt yet (all existing entries predated it; `Ledger entry —` in the attempt). **Evidence nobody paid yet**: Fake Rails transaction still `Awaiting action`, `Held amount 125.0000`, `Settled amount —`, and no journal entry exists for the attempt (Ledger entry `—`).

### Day 3, Step 4 — Make the bank approve the held payment

- Fake Rails portal → `Transactions` → our row → `Inspect` → clicked `Approve` under `Manual FSM-safe actions` (no checklist).
- Toast: **`Transaction action applied`**. Inspect updated to **`Paid`**, `Settled amount 125.0000 LYD`, `Updated 23/12/2026, 00:23:01`, and the action footer said `This payment is captured…`. The table row behind the drawer did not refresh until reopening/reloading (minor staleness: row still said `Awaiting action`).
- Gateway copy remained `VERIFYING` at this point (bank paid, gateway had not yet verified).

### Day 3, Step 5a — Restore Edfali to healthy

- Fake Rails `Scenarios & chaos` → Edfali `Edit scenario` → editor `Rail presets` → **`Healthy baseline`** → toast **`Preset applied: Healthy baseline`**; editor `Overall failure chance` became 0. Pressed `Save scenario` → toast `Scenario saved`.
- Reloaded `/scenarios`: Edfali row `Enabled | 0% | 20–120 ms`. Ready for inquiries.

### Day 3, Step 5b — Ask the bank for the real answer (resolve)

- `GET http://127.0.0.1:8083/api/v1/return/PA-MXZ9P9MF-739EA495DD` (manual redirect): HTTP **302**, `Location: http://localhost:5103/pay/status?attempt_token=PA-MXZ9P9MF-739EA495DD&reference=PA-MXZ9P9MF-739EA495DD` — reproduced the documented dead-host redirect defect.
- That call **did trigger the inquiry** and moved the attempt: before opening the status page, `GET .../logs/<attemptId>` → HTTP 200 `status: "SUCCEEDED"`, `updatedAt: "2026-12-22T22:23:28.283Z"`. Attempt detail step logs then included **`VERIFY HTTP 200 SUCCEEDED 118 ms`**.
- **Mismatch/bigger blocker**: opening the corrected UAT URL `http://127.0.0.1:8083/pay/status?attempt_token=PA-MXZ9P9MF-739EA495DD&reference=PA-MXZ9P9MF-739EA495DD` did **not** show `Payment Complete` or a receipt. It showed **`Returning from the payment provider | Network error. Please try again. | Try again`**; `Try again` did the same. Console: `Connecting to 'http://localhost:5103/pay/status?attempt_token=PA-MXZ9P9MF-739EA495DD&reference=PA-MXZ9P9MF-739EA495DD' violates the following Content Security Policy directive: "default-src 'self'"`. There was no `Check status now` button on this error page. Using the attempt UUID as `attempt_token` instead gave `Returning from the payment provider | This Payment Link Is No Longer Available | Try again` with API 404 `PAYMENT_ATTEMPT_NOT_FOUND` (`The attempt token is not recognised`).
- Admin attempt detail and journal: `Sandbox Transactions` row now **`SUCCEEDED`**, `Ledger entry 01a29fda-3…`; `Sandbox Journal Entries` row: entry `01a29fda-380…`, `Payment Attempt`, reference `01a29fd7-a200-…`, memo `Platform-held confirmation with gateway fee accrual`, **Lines 5**, **Total debit 126.500 LYD**, **Total credit 126.500 LYD**, **Balanced**, posted `Dec 23, 2026, 12:23:28 AM`. (Page total 8 entries including earlier retained sandbox history; `Unbalanced entries Passed 0`.)
- Search in Journal Entries for `PA-MXZ9P9MF` returned 0 records (search did not match the attempt reference string; scanning the rows found the entry).

### Day 4, Step 6 — Repeat exact same request and prove one charge

- Sent exact same confirm again: `POST http://127.0.0.1:8083/api/v1/pay/sbx_kUxfV2VGRJ-ZtNkK/logs/01a29fd7-a200-76f7-8ba3-ed0320794372/confirm` with the **same** confirm idempotency key and OTP.
- Reply: HTTP **200** in 28 ms: `{"attemptId":"01a29fd7-a200-76f7-8ba3-ed0320794372","status":"SUCCEEDED"}`. Logs remained `SUCCEEDED`, `updatedAt` unchanged (`22:23:28.283Z`).
- Merchant `Sandbox Checkout Links` row for our link: `sbx_kUxfV2VGRJ-ZtNkK | Sandbox test checkout — 125.000 LYD | 125.000 LYD | Pending | 1/∞ | Sandbox Store & Employee Training | Sandbox Primary LYD Wallet | 1 payment` (still 1 payment/1 use; link state remains Pending because seeded links are infinite-use).
- Admin `Sandbox Transactions`: list total 1 matching row for our attempt, status `SUCCEEDED`, ledger entry `01a29fda-3…`.
- `Sandbox Journal Entries`: exactly **1** row with reference `01a29fd7-a200-…` (our attempt): **5 lines, debit 126.500 LYD, credit 126.500 LYD, Balanced**. The two other 126.500 rows belong to earlier seeded/other attempts (`01a29fc7-d81b-…`, `01a29f55-9389-…`), not our replay. No second charge.
- **Case A completed** (workaround noted; mismatches logged). Note: because the attempt showed `VERIFYING` rather than `UNKNOWN` after the timeout, I could not observe the exact UNKNOWN attempt status the teach-back describes; I observed the SUBMIT 504 UNKNOWN step log and all no-charge evidence.

## 3. Case B — by hand on the live test server

### Preparation / three seats

- **Seat 1 — authorised reviewer**: signed in to Admin portal as `dev-admin@payment-gateway.local` (`COMPLIANCE`). Dashboard loaded. Left nav has `AML Cases`, `AML Screenings`, `AML Rules`, `AML Reports` under **GOVERNANCE** (again no literal `AML & Compliance` group label).
- **Seat 2 — unauthorised operator**: separate browser context; signed in to Admin portal as `uat.operator@pg.dev` (`OPERATOR`); dashboard loaded. `GET /api/v1/admin/auth/me` showed role `OPERATOR` with exactly 8 authorities: `attempt:inquire`, `attempt:read`, `case:read`, `case:write`, `kyb:read`, `kyb:write`, `merchant:read`, `report_engine:run` (no `aml:*`, no `aml.read_confidential`).
  - Actual sidebar links for operator: Dashboard, Report Catalog, Report Studio, Needs Migration, Join Requests, KYB Review, Merchants, Wallets, Applications & Channels, Transactions & Webhooks, Operator Cases, Inquiry Schedule, Interactive Guide, Employee Academy. **No AML section or links at all.**
- **Seat 3 — merchant owner of the case** (`zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`), using the UAT's Forgot-password + Maildev recipe because no password was handed over:
  - `/forgot-password`: `Forgot password? | We will email you a six-digit reset code. | Email * | Send reset code | Back to sign in`. Submitted the exact email → navigated to `/reset-password?email=…`; Maildev (`http://127.0.0.1:1080/`) received a `Reset your password` article for that address.
  - `/reset-password`: `Reset password | Enter the code from your email and choose a new password. | Email * | Verification Code * | New password * (At least 10 characters) | Confirm Password * | Reset password | Back to sign in`. Entered the Maildev reset code and a new password (chosen in memory, never written to a file); submitted → API `POST /api/v1/merchant/auth/password/reset` HTTP 200 `{"reset":true,"loginRequired":true}`, landed `/login`; Maildev received `Your password was changed`.
  - Logged in with the new password → API `POST /api/v1/merchant/auth/login` HTTP 200 `{"mfaRequired":true,"challengeId":"…","deliveryChannels":["EMAIL"],"destinationMasked":{"email":"za***@synthv1.ly"}}`; page showed `Enter the six-digit code sent to your email. | Verification Code * | Verify | Resend Code | Back`. Polled Maildev for the newer `Your sign-in code` article for this address and entered it → API `POST /api/v1/merchant/auth/mfa/verify` HTTP 200; landed `/portal/dashboard` for the merchant.
  - **My test mistake / friction**: on my first OTP attempt I grabbed the old sign-in email still in Maildev before the new one arrived and got toast `unexpected error occurred`; polling for the fresh email fixed it. During repeated reset/OTP tests I also hit `429 MFA_RATE_LIMITED — Too many verification codes were requested. Try again later` on `/forgot-password`; per UAT rule I waited for cooldown rather than bypassing it. (A later retry for the target payment row, including after waiting several minutes, still returned `429 MFA_RATE_LIMITED`; see completion note.)

### Action 1 — authorised reviewer sees the confidential queue

- Opened Admin portal → `AML Cases` (`http://127.0.0.1:8080/aml/cases`) as `dev-admin`.
- Screen: page heading `AML Cases`, badge **`AML-CONFIDENTIAL`**, subtitle `Investigate, disposition, and escalate AML cases under restricted compliance access.`, buttons `Help | Refresh | Export Excel`.
- Warning banner exact text: **`AML-CONFIDENTIAL · This queue is restricted to Compliance, MLRO and authorised AML reviewers. Never disclose case details to the merchant or payer.`**
- Summary/search area: `Critical Clear 0 | High High 133 | Medium 0 | Low 0 | SLA overdue Overdue 5 | Oldest open: 4d | 5 Open cases · 0 Frozen · 2 Escalated STR`; tabs `Open | Resolved | All`; default filter shows 5 records (`Status: OPEN, IN REVIEW, PENDING CHECKER`).
- Table columns: `No. | Case | Subject | Severity | Status | Rule | Amount | SLA due | Reviewer | Review`.
- Row 1 (target): `AML-00021565 | PAYMENT_ATTEMPT | زينب الغرياني للمواد الغذائية - مصراتة / PA-MXVMDH1X-9D1A69552A | High | In Review | AML-SINGLE-LARGE-SYNTHV1 Single large transaction | 19,530.000 LYD | Overdue | compliance.10@synthv1.pg.internal | Review`. The other 4 rows are other high/IN_REVIEW/PENDING_CHECKER/OPEN cases.
- **Followed the "do not use search / do not open detail drawer" warning**: did not open the drawer or use the case-reference search box (recorded as known blockers from UAT; not live-retested).
- Reviewer API check via browser session: `GET /api/v1/admin/aml/cases?page=1&pageSize=3` → HTTP 200, `total: 133`, includes row `id: "10be6c18-d37b-747e-8889-000000021565"`, `caseRef: "AML-00021565"`, **`confidential: true`**, `status: "IN_REVIEW"`, `severity: "HIGH"`, `rule: "AML-SINGLE-LARGE-SYNTHV1"`, `triggerReason: "AML_RULE:AML-SINGLE-LARGE-SYNTHV1"`, `amount: "19530.0000"`, `subject: "زينب الغرياني للمواد الغذائية - مصراتة"`. Row keys include `reviewerNotes`, `severityInputs`, `confidential`, `triggerReason`, etc.

### Action 2 — refusal as the unauthorised operator

- In the operator browser context, navigated directly to `http://127.0.0.1:8080/aml/cases`.
- Result: redirected to **`http://127.0.0.1:8080/dashboard`** with **0 page errors** and a visible toast **`you are not allowed to access this resource`**. The nav has no AML links.
- Direct API calls using the operator session:
  - `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` → HTTP **403** `{"code":"EDGE_AUTHORITY_DENIED","message":"The supplied administrative session does not carry the required authority","details":{"required":["COMPLIANCE","MLRO","aml:read","aml:write"]}}`.
  - `GET /api/v1/admin/aml/cases` → HTTP 403 same body.
  - `GET /api/v1/admin/aml/rules` → HTTP 403 same body.
  - `GET /api/v1/admin/operator-cases/10be6c18-d37b-747e-8889-000000021565` → HTTP **404** `{"code":"OPERATOR_CASE_NOT_FOUND","message":"The operator case does not exist","reference":"…"}`.
- Three independent refusals all reproduced (UI/nav+redirect, admin AML API 403, operator-cases 404).

### Action 3 — what the merchant owner sees

- Signed in as the subject merchant owner through the Forgot-password + Maildev flow (above). Landed `/portal/dashboard` (`Z` avatar, `Payment Gateway · Merchant`, LIVE badge); sidebar shows `Payments` etc. and merchant sandbox menus, no AML menu.
- Opened **`Payments`** (`http://127.0.0.1:8082/portal/payments`): heading `Payments | Payment attempts, statuses, and settlement references.`, `Payments 57 records`, filters `STATUS | RAIL | APPLICATION | PROVIDER SOURCE | PROVIDER ENVIRONMENT | AMOUNT | COMMISSION | NET | CREATED | CONFIRMED`, table columns `No. | Reference | Rail Code | Provider | Status | Amount | Commission | Net | Customer | Application | Created At | Payment Complete`.
- On the first page/initial view the target row `PA-MXVMDH1X-9D1A69552A` was not among the visible rows (57 records, paginated); I noted this gap and verified the row through the page's own Payments API:
  - `GET /api/v1/merchant/payments?page=1&pageSize=200&sortKey=createdAt&sortDirection=desc` (merchant session) → HTTP 200, 57 payments; row for `PA-MXVMDH1X-9D1A69552A`: **`status: "CREATED"`, `substatus: "AML_HOLD"`, `customerLabel: "094****863"`**, normal merchant keys only. `suspiciousKeys` (confidential/reviewerNotes/triggerReason/amlCase/ruleCode/ruleName) = **[]**; no confidential keys present.
- Page-wide check of the Payments page: no `AML-00021565`, no `AML-SINGLE-LARGE-SYNTHV1`, no `reviewerNotes`/`triggerReason`/`confidential` text (target row wasn't on page 1 so `AML_HOLD` also wasn't in the initial page text; API row proves the substatus).
- Refusals with the merchant session token:
  - `GET http://127.0.0.1:8080/api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` via Admin edge → HTTP **401** `{"code":"AUTH_INVALID","message":"The administrative session is invalid or expired"}`.
  - `GET http://127.0.0.1:8082/api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` via Merchant edge → HTTP **404** `{"code":"NOT_FOUND","message":"No route matches GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565"}`.
  - `GET http://127.0.0.1:8082/api/v1/merchant/aml/cases/10be6c18-d37b-747e-8889-000000021565` → HTTP **404** `{"code":"NOT_FOUND","message":"No route matches GET /api/v1/merchant/aml/cases/…"}`.
- Completion note: I could not visually locate the target row in the merchant UI before my session ended because the page showed 57 records with no target on the initial view, and my attempt to reopen the merchant seat to search/paginate was blocked by the MFA code-request cooldown (`MFA_RATE_LIMITED`) after repeated reset/OTP testing. The merchant API row (used by the same table) was verified in-session; UI row display itself is partial/unverified. The 401/404 refusals and absence of confidential terms were verified.

### Action 4 — cross-check the confidential record vs stripped merchant copy

- Reviewer side: list row shows `AML-00021565`, `High`, `In Review`, `Rule AML-SINGLE-LARGE-SYNTHV1`, `19,530.000 LYD`, page badge/warning `AML-CONFIDENTIAL`; API row confirms `confidential: true`, `triggerReason: "AML_RULE:AML-SINGLE-LARGE-SYNTHV1"`, `status: "IN_REVIEW"`, `severity: "HIGH"`, and `reviewerNotes` field present in shape.
- Merchant side: API row for `PA-MXVMDH1X-9D1A69552A` is `CREATED` / `AML_HOLD` / `customerLabel 094****863`, with no confidential/case/rule/reviewer keys. No database query was run (isolation constraint; UAT marks the read-only DB check as Phase 4 only; today compare the Action 1 list row and Action 3 merchant row).

### Case B ready check

1. Reviewer sees AML Cases with `AML-CONFIDENTIAL` banner and `AML-00021565` row, API `confidential: true` — **true** (with UI label variations logged).
2. Operator: AML section absent, `/aml/cases` lands on Dashboard, admin AML API returns 403 — **true**.
3. Owning merchant payment shows `AML_HOLD` substatus and API row has no confidential keys — **API true; UI row visual unverified** (`MFA_RATE_LIMITED`; row not on initial page). Not a confidentiality failure observed.

## 4. Guesses, gaps, unknown words, mismatches

### Guesses / workarounds I had to make
- Guessed per-rail Fake Rails presets live inside `Edit scenario` → `Scenario editor` → `Rail presets`; the page's top global preset button is a trap (applies to all rails).
- Clicked `Save scenario` after applying a preset (UAT never mentions saving; without reload the row looked stale at 0%).
- To get a fresh 125.0000 LYD link: `Seed demo workspace` alone was idempotent. `Create link` failed with 403 `APP_SCOPE_VIOLATION`. Guessed `Reset my sandbox data` → `Seed demo workspace`, which worked and produced fresh links.
- Used the UAT's documented API initiate because Checkout UI required Verification code before `Pay Now` instead of showing a separate OTP screen; documented initiate body itself included `otp`.
- Used `GET /api/v1/return/<reference>` to trigger the inquiry because the 8083 status page was broken with CSP/network error, not because UAT named it as the fallback for that state (UAT does mention `/return` as direct documented API).

### Unknown words / unclear wording encountered
- `FSM-safe actions`, `SUBMIT failure weight`, `step TTL`, `Timeout hang above step TTL`, `canonical error`, `MISSING_REQUIRED_OUTPUT: status, provider_reference` — not all fully explained at the point of use; understood only from context/UAT folds.
- `attempt group`, `single-writer FINALIZING claim`, `attempt_groups_single_success`, `platform-held confirmation with gateway fee accrual` (journal memo), `Inquiry cooldown`.
- `APP_SCOPE_VIOLATION`, `EDGE_AUTHORITY_DENIED`, `OPERATOR_CASE_NOT_FOUND`, `AUTH_INVALID`, `MFA_RATE_LIMITED` — codes not decoded on-screen; I inferred meaning from context.
- `requires_confidential_aml`, `tipping-off guard` (defined on Home, not repeated in Action 3 text), `AML_HOLD substatus` (UAT explained; UI did not show the word AML on initial merchant table page).
- `Live plane` label appearing in the Sandbox mirror transaction row was confusing (looked like a plane-label bug or provider-environment label).
- `test-mode badge` vs actual badge text: `Test mode — no real money will be charged` / `This is a test payment. No real money will be charged.` (not a literal short "Sandbox test-mode" badge on checkout, though Sandbox plane chips exist).

### Mismatches between UAT text and real app (live)
1. Admin nav has no `AML & Compliance` group; AML links are under `GOVERNANCE`. Merchant labels are `Sandbox Overview & Seeder` / `Sandbox Checkout Links` (not "Sandbox Overview"/"Sandbox Links").
2. `Seed demo workspace` is idempotent and does not create fresh links on repeat; `Create link` in Sandbox Links fails with `403 APP_SCOPE_VIOLATION` shown as generic `unexpected error occurred` (contradicts UAT's "create a new 125.0000 LYD link in Merchant portal → Sandbox Links"). Had to reset sandbox data then seed.
3. Checkout merchant name is `Sandbox Merchant 01a292ae`, not `Sandbox Store & Employee Training` (walked-proof name / application name).
4. Checkout UI shows `Verification code *` on the same screen as `Mobile number *`; `Pay Now` without it gives `This field is required` (UAT says OTP goes on the next screen).
5. Fake Rails Scenarios UI: global presets at top + per-rail `Edit scenario` editor; no direct "select rail then press preset" control; extra `Save`; row stale until reload.
6. Confirm timeout: UAT expects reply HTTP 200 `status: UNKNOWN`, canonical error `MISSING_REQUIRED_OUTPUT: status, provider_reference`, attempt `UNKNOWN`. Actual reply after 20.1 s: HTTP 200 `status: VERIFYING`, `canonicalError: null`; attempt stayed `VERIFYING` (steps show `SUBMIT HTTP 504 UNKNOWN 20.1 s`, then repeated VERIFY `VERIFYING`). Attempt never showed `UNKNOWN` in UI/API. This also conflicts with the Case A teach-back premise.
7. Fake Rails transaction's expected OTP differed from the entered documented default OTP (same as walked run; timeout preset hid OTP check) — not a blocker, just noted.
8. `Approve` in Fake Rails works (toast `Transaction action applied`, drawer `Paid` settled 125.0000) but the table row behind stayed `Awaiting action` until reopen/reload.
9. Step 5b: `/api/v1/return/<ref>` 302 to `http://localhost:5103/pay/status?...` as UAT warned (known defect), **and** opening `http://127.0.0.1:8083/pay/status?...` manually shows `Network error. Please try again.` because the page attempts to connect to `http://localhost:5103/pay/status?...` (blocked by CSP `default-src 'self'`); no `Payment Complete` receipt screen and no `Check status now` button there. The inquiry still succeeded via `/return` (`VERIFY HTTP 200 SUCCEEDED 118 ms`, attempt `SUCCEEDED`).
10. `Sandbox Journal Entries` search by attempt reference `PA-MXZ9P9MF` returned 0 records; had to scan rows. Also retained sandbox journal history (8 entries) remains after `Reset my sandbox data` (documented: journal/GL retained; only 1 entry belongs to our attempt).
11. Seeded 125 link is infinite-use (`Pending`, `1/∞`) after success, not a single-use "completed link cannot be paid again" state as UAT's repeat-run note might suggest.
12. Case B AML list: actual UI shows humanized labels (`High`, `In Review`, `19,530.000 LYD`, SLA `Overdue`), extra `PAYMENT_ATTEMPT` type + payment reference line, 5 open records, no per-row `AML-CONFIDENTIAL` badge (badge/banner is page-level). All data matches API; row `AML-00021565` present.
13. Operator `/aml/cases` lands on `/dashboard` with toast `you are not allowed to access this resource` (UAT mentions redirect and 0 page errors; toast is extra friendly wording).
14. Merchant 401 message on admin edge is `The administrative session is invalid or expired` (code `AUTH_INVALID` matches); merchant edge 404 is `NOT_FOUND` with `No route matches GET …` (UAT says 404; code differs from UAT's shorthand).
15. Rate limiting is real: repeated reset/sign-in code sends hit `429 MFA_RATE_LIMITED` ("Too many verification codes were requested. Try again later"), which blocked my planned final UI re-check of the merchant target row.

### Completion status
- **Case A: completed** through Step 6 with one fresh seed (after reset workaround) and one charge proven; several UAT/app mismatches above (most notably status VERIFYING vs UNKNOWN and broken status page UI). Data Lab honestly not working (static prototype label, no Run control); tested by hand only.
- **Case B: substantively completed** for authorization/refusals/API/merchant API: reviewer list + API confidential row, operator nav/redirect/403/404 all three refusals, merchant Forgot-password + Maildev sign-in flow, merchant API row (CREATED/AML_HOLD, no confidential keys), admin 401 and merchant edge 404. **Gap**: merchant UI target-row visual display not found on initial paginated view and final UI re-check blocked by MFA rate limit; reviewer detail drawer/search intentionally not opened per UAT's known-blocker warning.

## 5. Twelve teach-back answers (in my own words)

### Case A
1. **Confirm call times out after the bank may already have taken the money** — the gateway records **UNKNOWN** (per UAT). "Failed" is wrong because the bank may have captured the money; telling the buyer it failed invites a second payment and leaves a real capture unaccounted for. "Succeeded" is wrong because the gateway has no verified proof the money was captured/settled yet, so it must not book a receipt or pay the merchant. UNKNOWN means "we do not know yet; do not guess." *(In my live run the attempt row/response anomalously showed VERIFYING while the step log recorded SUBMIT 504 UNKNOWN — logged as mismatch; the intended status is UNKNOWN.)*
2. **UNKNOWN → SUCCEEDED in Case A** — first restore Edfali to healthy (Step 5a), then trigger the inquiry via the payer status flow / Check status now / `GET /api/v1/return/<reference>` (Step 5b). The gateway runs its VERIFY step against the provider (Fake Rails), which by then must show the transaction PAID (Step 4 approve). Only the **provider's verified response** is trusted to say the payment succeeded; when VERIFY returns SUCCEEDED, finalization posts one journal entry, commits the slot and updates the link/attempt to SUCCEEDED. The gateway never guesses from timeout or from a user click alone.
3. **Repeating the exact same confirm request after success** — the link key, attempt ID, OTP and **the exact same confirm idempotency key chosen in Step 2** must stay the same. The gateway looks up that stored key and returns the original result: HTTP 200 `status: SUCCEEDED`. No double charge is proven by counts staying **1 attempt on the link, 1 journal entry, 5 journal lines, debits = credits = 126.5000** (125.0000 amount + 1.5000 fee); plus single-winner rules (`attempt_groups_single_success`, unique link+customer constraint, one finalization claim) and a new key being refused by terminal-state protection.
4. **Evidence "nobody paid yet" while UNKNOWN** — in Fake Rails the transaction sits **AWAITING_ACTION** (not PAID), with **held amount 125.0000 LYD** and no settled amount; on the gateway side there is **no journal entry for the attempt** (Admin attempt shows `Ledger entry —`, 0 journal entries), and no settled/receipt record exists. Money is only held by the pretend bank pending approval, not booked as a charge.
5. **Two preparation ways for Case A and shared "you are ready" check** — (a) **By hand**: seed the Sandbox demo workspace (Merchant portal Sandbox Overview), copy/open the 125.0000 LYD `sbx_` checkout link, and set the pretend bank's Edfali to **Timeout on confirm** in Fake Rails (Scenarios & chaos). (b) **Data Lab quick action** `Prepare timeout-on-confirm Sandbox payment` (planned Phase 4; honestly marked not working yet today, tested by hand only). Shared ready check (both lines must be true): Edfali shows **100% failure** with **Timeout hang above step TTL weight 100** (and latency 40–250 ms / submit weight 100) in Fake Rails; the 125.0000 LYD `sbx_` link opens and its pay summary shows the merchant name, **125.0000 LYD**, a test-mode indication, and **Edfali as a visible rail**.
6. **What could stop UNKNOWN ever resolving after Check status now** — the bank may still have no final answer (Fake Rails transaction not PAID / still AWAITING_ACTION or pending; e.g. forgot Step 4 Approve or wrong transaction); Edfali might still be in a failure/timeout preset so the inquiry hangs or errors (forgot Step 5a Healthy baseline); the inquiry cooldown (~10 s) may not have elapsed or the inquiry call failed/redirected; or the payment was never actually approved by the tester. What to check: Fake Rails transaction is **PAID with settled amount 125.0000** for your reference, Edfali scenario shows healthy/0% failure (no timeout weights), wait out the ~10 s cooldown, then trigger the payer inquiry again; if the provider still answers PENDING the attempt must remain unresolved, not be forced. (Admin attempt inquire is 404 for Sandbox attempts — use the payer status/return path.)

### Case B
1. **Roles/authorities that may read confidential AML cases; wrong-role test account** — Compliance reviewers, MLRO and authorised AML reviewers holding confidential AML authority (e.g. COMPLIANCE/MLRO or `aml:read`/`aml:write` + `aml.read_confidential`; admin API guard required `COMPLIANCE`, `MLRO`, `aml:read`, `aml:write`). The wrong-role account is **`uat.operator@pg.dev`** (`OPERATOR` role): it has only eight non-AML authorities (`attempt:inquire`, `attempt:read`, `case:read`, `case:write`, `kyb:read`, `kyb:write`, `merchant:read`, `report_engine:run`) and no `aml:*`/`aml.read_confidential`. It must not be `dev-admin` or any wildcard `*` account because those carry AML access.
2. **Three independent refusals when OPERATOR tries to see the case** — (a) **UI/nav + route**: no AML menu/section appears in the operator's navigation, and navigating directly to `/aml/cases` lands on `/dashboard` (toast `you are not allowed to access this resource`, 0 page errors); (b) **Admin API**: `GET /api/v1/admin/aml/cases/<id>` (and `/aml/cases`, `/aml/rules`) returns **HTTP 403 `EDGE_AUTHORITY_DENIED`** with required `["COMPLIANCE","MLRO","aml:read","aml:write"]`; (c) **operator-cases hiding**: `GET /api/v1/admin/operator-cases/<case id>` returns **HTTP 404 `OPERATOR_CASE_NOT_FOUND`** (the confidential case is not exposed through that endpoint either). Refusal is enforced by edge/core policy, not just a hidden link.
3. **What the owning merchant can see vs hidden** — the merchant sees only its own ordinary payment row for `PA-MXVMDH1X-9D1A69552A`: status **CREATED**, substatus **AML_HOLD**, customer label `094****863`, plus normal merchant fields (rail, provider, amount, commission, net, application, dates). **Hidden**: the confidential AML case (`AML-00021565`), rule/trigger (`AML_RULE:AML-SINGLE-LARGE-SYNTHV1`), severity inputs, reviewer identity/notes, the `confidential` flag and any evidence; admin AML API rejects the merchant session (401 `AUTH_INVALID` via admin edge; 404 no-route via merchant edge), merchant APIs expose no AML case endpoint, and `requires_confidential_aml` report templates are excluded from the merchant catalog.
4. **Why merchant must not be told "under AML investigation"; rule name** — telling the subject could tip them off so they move/destroy funds or evidence or evade the review, and it breaches confidentiality of AML cases. The rule is the **tipping-off guard** ("rule stopping us telling a suspect they are reported"), alongside the promise that confidential AML data stays limited to compliance roles and out of messages; the merchant only sees the neutral payment-hold substatus.
5. **Where an authorised reviewer sees the case in the product; known blocker** — Admin portal → **AML Cases** (`/aml/cases`; in the actual UI under GOVERNANCE, labelled page `AML Cases` with `AML-CONFIDENTIAL` badge and restricted-access warning banner); the queue row shows `AML-00021565`, subject, High / In Review, rule `AML-SINGLE-LARGE-SYNTHV1`, 19,530.000 LYD, reviewer and Review action. Known blocker today: opening the detail drawer / `GET /api/v1/admin/aml/cases/<id>` returns **HTTP 500** because the core decodes `ref_type` as a String without casting `::text` (PostgreSQL `JournalRefType` mismatch), so reviewers must rely on the list row; also the case-reference search box returns 0 rows for `AML-00021565` (scan the list). Phase 4 fixes the query and adds a Rust test; do not retry or fake the drawer.
6. **Two preparation ways for Case B and shared ready check** — (a) **By hand**: sign in to three seats — reviewer `dev-admin@payment-gateway.local` (Admin), unauthorised `uat.operator@pg.dev` (separate browser profile), and the subject merchant owner via Forgot password + Maildev sign-in code (or handed password); then perform Actions 1–4 (reviewer queue, operator refusal, merchant own payment view, cross-check). (b) **Data Lab quick/read-only action** `Find one confidential AML case and record who must not see it` (Phase 4; not working yet today). Shared ready check (all three lines true): reviewer sees AML Cases with the AML-CONFIDENTIAL banner and the `AML-00021565` row (API `confidential: true`); operator has no AML section, `/aml/cases` lands on Dashboard and admin AML API returns 403; the owning merchant payment shows `AML_HOLD` substatus and its API row has no confidential keys.


---

### F. L4 full reader transcript (`readers/L4.md`)

# L4 — “What happened here? — the Torn Slip” (first-day engineer read-through)

Run date: **2026-12-23** (live test-server timestamps around 2026-12-22 22:40–22:55 UTC; the Admin UI displays local Tripoli time, e.g. Dec 23 12:47 AM).
Prototype used: only `design/16-uat-redesign/round-3/agent4/L4/index.html`, opened in real Chromium via Playwright.
Live actions: performed in the real Admin, Merchant, Checkout, Fake Rails and Maildev apps on the handed-over test server. No repo source, design docs, truth pack, git history or database were inspected. Data Lab was **not** used (it is marked not built yet and exposes no Run control; see “Data Lab” below). No passwords, tokens, OTP codes, link keys or sign-in codes are written here.

---

## 1. Home — the slip on the step

Opened the prototype in Chromium. Browser title: **“Home — The slip that says UNKNOWN — Torn Slip UAT”**; H1 **“The slip that says UNKNOWN”**. The slip reads:

```
payment   PA-MXZ4MKXE-6F84012524
status    UNKNOWN
reason    MISSING_REQUIRED_OUTPUT: status, provider_reference
…because ______
```

- I clicked the **UNKNOWN** inline term. A dialog opened with title `UNKNOWN`, short text `In short: We do not know if money moved yet`, full explanation, and a source reference (`pg-flow-engine/src/step.rs:9-12; pg-workers/src/poll.rs:8-10,46-47`). The Close button worked. The page had 0 console/page errors.
- The generated **Reading Key — before any question** on Home listed 108 terms; there were 111 inline term buttons.
- **My initial guess** before touching the apps: if the shop phones and asks “did we get paid?”, the safe answer is **“We don’t know yet — the bank’s answer is missing. Do not say paid or failed, and do not charge again; we must verify with the bank.”**
- **Words I did not know on day one** (and whether the page helped): torn slip / Reading Key / UAT (explained by context); `MISSING_REQUIRED_OUTPUT` and `provider_reference` (explained in the slip gloss); `slot`, `guard pipeline`, `velocity limits`, `rail`/`gateway`/`route`, `maker-checker`/`four-eyes`, `object vault`, `KEK`, `mTLS`, `WAL`, `delta backup`, `summarize_wal`, `restore drill`, `pgos1`/`pgos2`, `PGBKv3`, `tipping-off rule` (explained by the Reading Key and §2 prose, not all used in Cases A/B).
- I read the honest limits: test server/no real money; server PDF returns 501; XLSX statement parsing unavailable; regulatory baselines provisional; direct mTLS health NOT VERIFIED; and **Data Lab is not working yet — by hand is the working path**. I did not expect Data Lab to do anything for me.

Navigation to **Case A** via the top nav worked (`#case-a`). Case A H1: **“Case A — The slip that says UNKNOWN”**, plane line **“(Sandbox plane)”**.

---

## 2. Case A — The slip that says UNKNOWN (Sandbox plane)

### 2.1 Preparation A-P1 — Seed the Sandbox demo workspace

**What the UAT said:** Admin → `/sandbox/overview`, press **Seed demo workspace**, tick any required confirmation checklist items, expect snackbar `Sandbox demo workspace is ready`, counts 1 wallet / 1 application / 3 payment links, and a one-time Test token toast.

**What I did and saw:**

1. Signed in at `http://127.0.0.1:8080/login?redirect=/dashboard` as `dev-admin@payment-gateway.local` using **Email or phone** + **Password** + **Login**. Login succeeded, URL `/dashboard`; user chip `dev-admin` / `COMPLIANCE`; nav has a **SANDBOX & FAKE RAILS** section with **Sandbox Overview**, **Sandbox Merchants**, **Fake Rails Accounts & Clearing**.
2. Opening `/sandbox/overview` showed **Sandbox Overview** with a `Sandbox` badge, heading **“Sandbox execution plane”**, and the note “This section controls pg-core-sandbox (payment_gateway_sandbox). It never reads or writes Live data.” (A small **“Unclassified provider”** notice also appeared — not explained in the UAT.)
3. I looked for **Seed demo workspace**. It was **not** on Sandbox Overview. The buttons were Help, Refresh, Copy summary, Export summary, Merchants, **Reset all sandbox data**, Exit sandbox, and control-center links. I searched `/sandbox/merchants` too — no seed text there. I guessed the seed action lived inside a Sandbox Merchant and opened a merchant (`Sandbox Merchant 01a292ae`, id `01a292ae-bb99-7724-b78d-facfd7e4f509`). Inside that merchant detail the header buttons included **Seed demo** and **Seed history**. So the actual label/place is **Seed demo**, inside a Sandbox Merchant detail — not **Seed demo workspace** on Overview.
4. Before seeding, Overview already showed: **Sandbox merchants 2, Wallets 2, Applications 2, Payment links 6, Attempts 1, Active test tokens 2**; reference catalog Ready; Rails/gateways/routes 20/20/20; Fake Rails Reachable. Recent sync audits showed earlier `MERCHANT_DEMO_SEED` rows (e.g. 2026-12-22T22:18:13.447Z), so the demo was already populated by earlier activity.
5. Pressing **Seed demo** opened a dialog titled **“Seed sandbox demo workspace”** with a **Seed checklist**:
   - `Sandbox merchant scope verified`
   - `Demo data behavior understood`
   - `No Live-data impact confirmed`
   Buttons: `Cancel`, `Seed demo`. I ticked all three (the warning changed from “Complete all seed checklist items before continuing” to enabled) and pressed the dialog's **Seed demo**.
6. Network: `POST /api/v1/admin/sandbox/merchants/01a292ae-bb99-7724-b78d-facfd7e4f509/seed` returned **HTTP 201**. The dialog closed. The merchant detail still showed **Wallets 1, Applications 1, Payment links 3, Recent payments 1, Available 500.000 LYD**, and the Payment links tab still showed the same three links. I did **not** see the snackbar `Sandbox demo workspace is ready`, the count line 1/1/3 as a fresh state, or a one-time Test token toast in my captured text (the workspace was already seeded; I did not copy any token). I also did not press **Reset all sandbox data**.

**Mismatch/gap A-P1:** UAT button name/place (“Seed demo workspace” on Sandbox Overview) does not match the app (“Seed demo” on a Sandbox Merchant detail). The checklist text had to be read from the live dialog, as the UAT itself anticipated. I could not confirm the snackbar/counts/one-time token toast because the workspace was pre-seeded.

### 2.2 Preparation A-P2 — Copy the 125.0000 LYD Sandbox link

**What the UAT said:** Merchant portal `/portal/sandbox/links`, find the row whose title contains `125.000`, copy its checkout link; key begins `sbx_`; path `/pay/<key>`; open it at `http://127.0.0.1:8083/pay/<key>`.

**What I did and saw:**

- Signed in at Merchant `http://127.0.0.1:8082/login` as `dev-merchant@payment-gateway.local` using **Email** + **Password** + **Login**. Landed `/portal/dashboard`. The sidebar menu label under **SANDBOX STUDIO (TESTING & TRAINING)** is **Sandbox Checkout Links** (route `/portal/sandbox/links`); the UAT calls it just “`/portal/sandbox/links`”. Badge `SANDBOX`; page heading **Sandbox Checkout Links**.
- Three rows, all created `2026-12-22T22:18:13.412Z`, all application `Sandbox Store & Employee Training`, wallet `Sandbox Primary LYD Wallet`, state `Pending`:
  - `Sandbox test checkout — 25,000.000 LYD`, uses `0/∞`, payments 0
  - `Sandbox test checkout — 1,500.000 LYD`, uses `0/∞`, payments 0
  - `Sandbox test checkout — 125.000 LYD`, uses **`1/∞`**, payments **1**
- Link rows have a copy button (aria-label `Copy: sbx_…` — value withheld here) and an **Open checkout** button.
- I clicked **Open checkout** first. It opened a popup at `http://127.0.0.1:8082/pay/<sbx_key>` (merchant origin) and showed the Merchant SPA's **404 — “The page you are looking for does not exist”**. I then opened the documented `http://127.0.0.1:8083/pay/<sbx_key>` manually and the Checkout page loaded correctly.
- **Mismatch:** the Merchant portal's own **Open checkout** button points at port **8082** and 404s; the UAT's explicit 8083 path works.
- **Mismatch:** the 125 link was already used once (`1/∞`, payments 1) and is **not single-use** (it is `Pending` with unlimited uses). The Admin merchant detail displayed `1/1000000`, while the Merchant portal displayed `1/∞`. The 125 link I used is owned by the seeded demo merchant `Sandbox Merchant 01a292ae` / `Sandbox Store & Employee Training`.

### 2.3 Preparation A-P3 — Make Edfali hang up on confirm

**What the UAT said:** Fake Rails portal `https://127.0.0.1:8447/`, sign in as `tester_admin`, go to **Scenarios & chaos** (`/scenarios`), select rail **Edfali**, under **Rail presets** press **Timeout on confirm**; expect toast `Preset applied: Timeout on confirm`; Edfali shows Failure 100%, latency 40–250 ms, submit failure weight 100, Timeout hang above step TTL weight 100.

**What I did and saw:**

- Signed in at `https://127.0.0.1:8447/login?redirect=/dashboard` with **Username** + **Password** + **Sign in** (accepted self-signed/intercepted certificate). Dashboard has a **SANDBOX** badge and nav: **Scenarios & chaos**, **Transactions**, **Accounts & clearing**, etc. The dashboard readiness showed **“Degraded”**, **“5 / 6 checks passing”**, with failure **“Service readiness — Readiness endpoint unavailable”** (the known `/ready`-is-not-proxied issue).
- `/scenarios` has **Global presets**: `Healthy baseline`, `Clean`, `Flaky`, `Timeout on confirm`, `Outage`; and a table of 20 rail scenarios. There is **no rail selector**; each row has an **Edit scenario** button. I clicked **Edit scenario** on the **Edfali** row (`edfali / edfali`, OTP pull, Enabled, 0%, 20–120 ms).
- A side drawer opened: **Edfali — edfali · edfali — Scenario editor / Audit log 13**. Under **Rail presets** buttons are `Healthy baseline`, `Clean`, `Flaky`, `Timeout on confirm`, `Outage`; footer `Close`, `Save scenario`.
- Clicking **Timeout on confirm** sent `POST /portal-api/scenarios/preset/edfali/timeout_on_confirm` and immediately changed the drawer fields to: Overall failure chance **100%**, latency **40 / 250 ms**, phase failure weights INITIATE 0 / **SUBMIT 100** / VERIFY 0 / WEBHOOK 0 / REFUND 0, failure-mode weights Timeout hang above step TTL **100**.
- The UAT says “select rail Edfali”; the real UI requires **Edit scenario** on the row first. I also pressed **Save scenario** (extra step not in the UAT; it sent `PUT /portal-api/scenarios/edfali`). After reload `/scenarios`, Edfali row showed **`100% | Faults possible | 40–250 ms`**.
- I did not capture the `Preset applied: …` snackbar text on the timeout click (my excerpt only had the drawer); a later Healthy click showed the word “applied” somewhere in the page body, so the snackbar may exist — I am not calling that a missing feature, only unconfirmed from my timeout capture.

### 2.4 “You are ready” check

Opened `http://127.0.0.1:8083/pay/<125.000 sbx_key>`:

- Header: **Sandbox Merchant 01a292ae**, badges **Emulated · Fake Rails**, **Emulator**, **Sandbox plane**.
- Banner: **“Test mode — no real money will be charged”** / **“This is a test payment. No real money will be charged.”**
- **Payment Summary**: **Amount Charged 125.000 LYD**; Amount Breakdown: Amount 125.000 LYD. (No 1.500 surcharge is shown; see the books finding in A7.)
- **Choose Payment Method** showed **20** methods, all `Emulated · Fake Rails / Emulator / Sandbox plane`; **Edfali** was visible with `One-time code`. **Pay Now** button.
- A side panel **Sandbox Test Assistant** appeared (not described in the UAT): `Test helper / Emulated · Fake Rails / Emulator / Sandbox plane / edfali — Fake Rails Secret & Account Balance Inspector`, `Test Accounts (101)`, `Live OTP & Simulator`.
- Fake Rails Edfali row showed 100% failure chance / Faults possible / 40–250 ms. Both “ready” lines (checkout shows shop, 125.0000 LYD, test-mode, Edfali; Edfali preset shows Timeout hang 100%) were true. **Ready.**

### 2.5 A1 — Start the payment at checkout

**What the UAT said:** Choose Edfali; enter mobile `0912345678` matching `09XXXXXXXX`; press **Pay Now**; wait for OTP screen: **Enter Verification Code**, **Verify & Pay**, masked `******5678`, OTP length 4, expiry timer.

**What happened:**

- After choosing Edfali, the form showed **two** required fields on the first screen: **Mobile number \*** (`09XXXXXXXX`) and **Verification code \*** (`0000`), plus **Pay Now**.
- My first try filled only Mobile number `0912345678` and clicked Pay Now. No `initiate` request was sent; the page showed **“This field is required”** under Verification code. So the UAT's “enter a mobile number … press Pay Now; wait for the OTP screen” omits a required field on today's app.
- I filled Verification code `1234` (the UAT's stated test OTP) and clicked **Pay Now**. `POST /api/v1/pay/<key>/initiate` returned **HTTP 201** with body containing `status:"SUCCEEDED"`, `clientAction:{kind:"SHOW_OTP_FORM", otp_length:4, max_attempts:3, resend_cooldown_seconds:60, masked_phone:"******5678"}`, and a reference. This matches the UAT's warning that the initiate response's `status: SUCCEEDED` is the **flow phase/step outcome**, not the attempt status. The attempt actually entered **AWAITING_CUSTOMER**.
- The page then showed the OTP screen: **“Enter Verification Code”**, `One Time Password *`, **“Enter The Code Sent To ******5678”**, **“Attempts Remaining: 3”**, **“Resend available in 55s”**, **Resend Code**, **Verify & Pay**, and an expiry timestamp/countdown. That part matches the UAT except the initial extra field.
- The side panel **Live OTP & Simulator** showed **“Live generated OTP / confirmation secret for this attempt”** with a per-attempt 4-digit OTP (withheld here), **“Auto-fill & confirm OTP (…)”**, **“Test wrong OTP (000000)”**, plus payer account `0912345678`, **Held: 125.0000 LYD**, **Remaining available: 2000.0000 LYD**, and OTP expiry time. This contradicts the UAT's “gateway test OTP remains 1234”: the live UI generates and displays a fresh OTP per attempt.

### 2.6 A2 — Verify the OTP and make the bank go quiet

**What the UAT said:** Use the documented confirm request with OTP `1234` and a unique `idempotencyKey`; after about 20 seconds the terminal prints HTTP 200 with `status:"UNKNOWN"` and `canonicalError:"MISSING_REQUIRED_OUTPUT: status, provider_reference"`; the page never says Payment Complete.

**What happened:**

- I called `POST http://127.0.0.1:8083/api/v1/pay/<key>/logs/<attemptId>/confirm` with JSON `{"otp":"1234","idempotencyKey":"confirm-case-a-l4-20261223-01"}` (the idempotency key was chosen for this run and kept for A8; not a secret, but the exact key is not repeated as a credential).
- The call took **20,172 ms** and returned **HTTP 200**:
  `{"attemptId":"<my attemptId>","reference":"<my PA-… reference>","status":"VERIFYING","canonicalError":null,"clientAction":null}`
- **Major mismatch:** the actual response was **`VERIFYING` with `canonicalError: null`**, not `UNKNOWN` with `MISSING_REQUIRED_OUTPUT: status, provider_reference`. The timeout did happen underneath: later Admin step logs showed `SUBMIT | HTTP 504 | UNKNOWN | 20.1 s`, but the attempt-level record was `VERIFYING` (not UNKNOWN) and had no `MISSING_REQUIRED_OUTPUT` error.
- I did not separately press the page's **Verify & Pay** button; I used the UAT's documented confirm-request path as recommended so I would hold the idempotency key for A8.

### 2.7 A3 — Read the gateway's record (nobody charged yet?)

**What the UAT said:** Admin → Sandbox Live Mirror → Sandbox Transactions (`/sandbox/mirror/transactions`), search/inspect the reference, see **UNKNOWN** and no journal entry.

**What I saw:**

- `/sandbox/mirror/transactions` loaded with header **Transactions / Operations / Every payment attempt and provider callback across all merchants.** It had a banner **“Sandbox execution plane — You are editing Sandbox data only. Live pages, money and reports are untouched.”** Summary: Attempts (24h) 2, Settled Succeeded 1, In flight/verifying Open 1, Failed 0, Escalated 0.
- My attempt row (top row): Reference `<my attempt reference>`, Date `Dec 23, 2026, 12:47:27 AM`, Status **`VERIFYING`** (not `UNKNOWN`), Amount `125.000 LYD`, Merchant `Sandbox Merchant 01a292ae`, Application `Sandbox Store & Employee Training`, Rail/Provider `edfali` / `edfali`, Provider badge `Emulated · Fake Rails / Emulator / Live plane` (note: the badge says “Live plane” inside the Sandbox mirror), Provider reference `<provider reference prefix>…`, Ledger entry **`—`**, Actions `Inspect`.
- **Good news for the “no charge yet” evidence:** Ledger entry was `—` (no journal entry at that point).
- Clicking **Inspect** opened **Transaction detail** with tabs `Summary`, `Step logs 6`, `Inbound webhooks 0`, `Checkout retry group 1`. Summary showed Terminal `—`, Expires time, Rail/Gateway `edfali`, Link key (withheld), Ledger entry `—`, Fee bearer `—`, Settlement target `—`, Requested `125.000 LYD`, **Surcharge `0.000 LYD`**, Total charged `125.000 LYD`, Settled `125.000 LYD`, Gateway fee `1.500 LYD`, Platform commission `3.750 LYD`, Net to merchant `121.250 LYD`.
- Step logs tab showed:
  - `#0 INITIATE · HTTP 200 · SUCCEEDED · 138 ms`
  - `#0 VERIFY · HTTP 200 · VERIFYING · 188 ms` (and further VERIFY rows)
  - `#0 SUBMIT · HTTP 504 · UNKNOWN · 20.1 s`
  - `#100 INITIATE · SUCCEEDED · 0 ms`
- **Mismatch:** the attempt row was **VERIFYING**, not UNKNOWN. The timeout is visible only on the `SUBMIT` step log (`504 UNKNOWN`). The UAT's slip (`UNKNOWN` + `MISSING_REQUIRED_OUTPUT`) did **not** reproduce at the attempt level in this live run.
- The UAT warned Live `/transactions` will not show Sandbox attempts; I used `/sandbox/mirror/transactions` as directed and did not need Live Transactions.

### 2.8 A4 — Read the bank's record

**What the UAT said:** Fake Rails `/transactions` or Admin Fake Rails Transactions; find the transaction by reference; transaction status **AWAITING_ACTION** (pending), holding `125.0000 LYD`; expected OTP generated per bank transaction.

**What I saw:**

- Fake Rails `/transactions`: filters Reference, Provider, Rail, Status, From, To (defaults showed `2026-11-22` to `2026-12-22`), button Search. Row: `Edfali / edfali | <my PA-… ref> | <provider reference prefix>… | 125.0000 LYD | OTP_PULL | Awaiting action | 23/12/2026, 00:47:27 | Inspect`.
- Status is displayed as **`Awaiting action`** (not uppercase `AWAITING_ACTION`). Opening **Inspect** showed:
  - header `edfali · OTP_PULL · Awaiting action`
  - Execution plane `SANDBOX`, Environment `SANDBOX`, Amount `125.0000 LYD`, Settled amount `—`, Gateway fee `0.0000 LYD`, **Held amount `125.0000`**, Customer `******5678`, **Expected OTP** (withheld — generated per transaction), Assigned fail phase `SUBMIT`, Assigned failure mode `TIMEOUT_HANG_ABOVE_STEP_TTL`, Created/Updated timestamps.
  - Under **Manual FSM-safe actions**: `Approve`, `Approve amount mismatch`, `Approve late`, `Capture`, `Void`, `Reject`, `Cancel transaction`, plus `Close`, `Compose webhook`.
- This matches the UAT picture: the bank took the request and is holding money, waiting; the gateway has not yet received a final answer. The expected OTP is per-transaction (not the fixed `1234` the UAT mentions).
- **Verdict:** I chose **B** and pressed **Show what the records say**. The page showed my chosen story B and compared A/B/C against the records; it stayed local page state (no server call), as promised. My choice fits what I saw (timeout + holding bank + no ledger entry), except the gateway's attempt label was `VERIFYING` rather than `UNKNOWN`.

### 2.9 A5 — Make the bank approve the held payment

**What the UAT said:** Find transaction, open row actions, choose **Approve**, tick required checklist in confirmation dialog, press **Run action**; becomes **PAID**, settled `125.0000`, held captured.

**What happened:**

- The transaction's **Inspect** drawer already lists **Approve** directly under **Manual FSM-safe actions**. I clicked **Approve**. There was **no confirmation dialog, no checklist, and no “Run action” button**. The app immediately sent `POST /portal-api/transactions/<id>/action` (HTTP 200) and refreshed the drawer.
- After the click the drawer header changed to **`edfali · OTP_PULL · Paid`**; **Settled amount `125.0000 LYD`**, `Held amount 125.0000`, `Updated` time changed. The actions changed to a Refund section (`Refund amount`, `Refund`, `Settled amount: 125.0000 LYD`). Later the `/transactions` table showed the row as **`Paid`**.
- **Mismatch:** no confirmation/checklist dialog and no “Run action” step exists on today's Fake Rails portal; approval is one click. (The resulting state PAID/125.0000 matches.)

### 2.10 A6 — Let the bank answer normally again (Healthy)

**What the UAT said:** `/scenarios`, select Edfali, Rail presets → **Healthy**; Edfali shows Healthy preset selected; Failure 100% and Timeout hang weights gone.

**What I saw:**

- Inside the Edfali **Edit scenario** drawer, I clicked **Healthy baseline** (the button is not labeled just “Healthy”). It sent `POST /portal-api/scenarios/preset/edfali/healthy`; the fields reset to Overall failure chance **0%**, latency **20 / 120 ms**, and default failure weights. The word “applied” was present in the page text after the click (likely the snackbar), though I did not capture its full wording.
- Closed the drawer (did not need to press Save; the preset POST persisted), reloaded `/scenarios`: Edfali row read **`Edfali | edfali / edfali | OTP pull | Enabled | 0% | 20–120 ms | — | — | Edit scenario`**. Good.

### 2.11 A7 — Ask the gateway to check the bank's real answer

**What the UAT said:** Payer status page `http://127.0.0.1:8083/pay/status?attempt_token=<ref>&reference=<ref>` or **Check status now**; direct `GET http://127.0.0.1:8083/api/v1/return/<ref>`; trigger once; attempt moves `UNKNOWN → VERIFYING → SUCCEEDED`; status page shows **Payment Complete** with receipt; ledger has 1 entry, 5 lines, debits = credits = `126.5000`; known bug: `/return/…` returns 302 to `http://localhost:5103/...`.

**What happened:**

1. `GET http://127.0.0.1:8083/api/v1/return/<my reference>` with redirects not followed returned **HTTP 302** in 190 ms with `Location: http://localhost:5103/pay/status?attempt_token=<my reference>&reference=<my reference>` and body `Found. Redirecting to http://localhost:5103/...`. This **matches the UAT's documented 302/localhost bug**.
2. I then opened the direct 8083 URL `http://127.0.0.1:8083/pay/status?attempt_token=<my reference>&reference=<my reference>`. It did **not** show Payment Complete or a receipt. It showed **“Returning from the payment provider” / “Network error. Please try again.” / “Try again”**; no `/api/` calls were made; the console showed a CSP error: `Connecting to 'http://localhost:5103/pay/status?attempt_token=...&reference=...' violates the following Content Security Policy directive: "default-src 'self'"`. So the UAT's suggested workaround (“open the `http://127.0.0.1:8083/…` status URL directly”) did **not** render the status page in my run.
3. The return inquiry itself did run. When I next opened Admin → Sandbox Live Mirror → Sandbox Transactions, my attempt row had moved to **`SUCCEEDED`**, Date `Dec 23, 2026, 12:47:27 AM`, terminal time in Inspect `Dec 23, 2026, 12:50:26 AM`, Ledger entry changed from `—` to a posted entry id. The attempt detail API showed `terminalAt` set, `inquiryEligibility.eligible:false, reason:"ATTEMPT_TERMINAL"`. So the sequence was **`VERIFYING → SUCCEEDED`** (the attempt never showed `UNKNOWN`; `firstUnknownAt` was `null`).
4. **Books (Sandbox Journal Entries, `/sandbox/mirror/finance/journal-entries`):** page header **Journal Entries / Ledger Control**; Journal entries 9, Entries (24h) 9, Volume posted (24h) `2,627.250 LYD`, Unbalanced entries `Passed`, 0. Row 1:
   - Entry `<posted entry id>`, Reference type `Payment Attempt`, Reference `<my attempt id>`, Memo **`Platform-held confirmation with gateway fee accrual`**, Lines **5**, Total debit **`126.500 LYD`**, Total credit **`126.500 LYD`**, Balance **`Balanced`**, Posted `Dec 23, 2026, 12:50:26 AM`.
   - Opening **Inspect T-account** showed the 5 lines:
     1. `GATEWAY_CLEARING` — Debit **125.000**
     2. `GATEWAY_FEE_EXPENSE` — Debit **1.500**
     3. `MERCHANT_WALLET` — Credit **121.250**
     4. `PLATFORM_INCOME` — Credit **3.750**
     5. `GATEWAY_FEE_ACCRUAL` — Credit **1.500**
     - Totals: Debit **126.500**, Credit **126.500** (`Σ Debits = Σ Credits`, Balanced).
   - The UAT's 1 entry / 5 lines / `126.5000` debit=credit picture is confirmed. Note the attempt Summary showed `Surcharge 0.000` and `Total charged 125.000` despite the books carrying the 1.500 gateway fee/accrual and 3.750 platform commission — worth flagging as a wording/display mismatch vs the UAT's “buyer-paid fee / 125 + 1.500 surcharge” description.

### 2.12 A8 — Re-run the exact same request (no double charge)

**What the UAT said:** Send the exact same confirm body again (same OTP and idempotency key); expect HTTP 200 with same `attemptId`, `status:"SUCCEEDED"`; still 1 attempt on the link, 1 journal entry, 5 journal lines, debits=credits=`126.5000`; no second charge.

**What happened:**

- Replayed the identical `POST …/logs/<attemptId>/confirm` with the same body/key. Response: **HTTP 200 in 28 ms**, body `{"attemptId":"<same attemptId>","status":"SUCCEEDED"}`. (The response did **not** include a `reference` field; minor difference from the UAT wording “your response also carries the attempt reference”.)
- Link row in Merchant portal before and after the replay was unchanged: `Sandbox test checkout — 125.000 LYD | Pending | uses 2/∞ | payments 2 | created 2026-12-22T22:18:13.412Z`. (It was 2 because the shared demo link already had 1 prior successful payment before my run; my run added the second, and the replay added none.)
- Admin Journal Entries after the replay still showed exactly **1** entry for my attempt, **5** lines, total debit/credit **126.500 LYD**, Balanced. No second entry appeared.
- The confirmation replay is fast (28 ms) and returns the original stored outcome; no second attempt/charge.

### Case A completion

**Completed by hand** from A-P1 through A8, with the real apps, and proved no double charge (A8) and the balanced 5-line books (A7). It did **not** match the UAT in several important places: the live attempt went `AWAITING_CUSTOMER → VERIFYING → SUCCEEDED` (never attempt-level `UNKNOWN`; timeout only in the `SUBMIT` step log `504 UNKNOWN`), confirm returned `VERIFYING` with `canonicalError:null` rather than `UNKNOWN / MISSING_REQUIRED_OUTPUT`, the status page on 8083 failed with a Network error/CSP localhost:5103, checkout required Verification code upfront, Fake Rails Approve had no checklist/Run action, and the seed/Open-checkout navigation/labels differed (details in mismatch table).

---

## 3. Case B — The held payment nobody will explain (Live plane)

### 3.1 B-P1 / B1 — Reviewer reads the confidential case

**What the UAT said:** Admin `/aml/cases` as `dev-admin@payment-gateway.local`; **AML & Compliance → AML Cases**; page header **AML Cases** + **AML-CONFIDENTIAL** badge and restricted-queue warning; row `AML-00021565`, subject Arabic name, `HIGH`, `IN_REVIEW`, rule, `19,530.00 LYD`, AML-CONFIDENTIAL; pressing **Review** today returns HTTP 500 due to known `ref_type` defect; searching the case reference returns 0 rows (known search gap).

**What I saw (as `dev-admin`):**

- Admin menu actually groups AML links under **GOVERNANCE** (not “AML & Compliance”): `AML Cases`, `AML Screenings`, `AML Rules`, `AML Reports`, `Reporting Studio`, `Incidents`, `Filing Adapters`. `/aml/cases` loaded at the right URL.
- Header **AML Cases**, badge **`AML-CONFIDENTIAL`**, subtitle “Investigate, disposition, and escalate AML cases under restricted compliance access.” Warning exact text: **“AML-CONFIDENTIAL · This queue is restricted to Compliance, MLRO and authorised AML reviewers. Never disclose case details to the merchant or payer.”**
- Summary: High 133, SLA overdue 5, “5 Open cases · 0 Frozen · 2 Escalated STR”, statuses `ESCALATED_STR: 2, IN_REVIEW: 3, OPEN: 1, PENDING_CHECKER: 1, REJECTED_VOID: 44, RELEASED: 82`. Tabs `Open` (active) / `Resolved` / `All`; default filter `Status: OPEN, IN REVIEW, PENDING CHECKER`; **5 records** shown.
- Table columns: `No.`, `Case`, `Subject`, `Severity`, `Status`, `Rule`, `Amount`, `SLA due`, `Reviewer`, `Review`. Row 1:
  - `AML-00021565` · `PAYMENT_ATTEMPT` · `زينب الغرياني للمواد الغذائية - مصراتة` / `PA-MXVMDH1X-9D1A69552A` · **`High`** · **`In Review`** · `AML-SINGLE-LARGE-SYNTHV1 / Single large transaction` · **`19,530.000 LYD`** · `Overdue` · `compliance.10@synthv1.pg.internal` · `Review`.
  - Matching list API row (`GET /api/v1/admin/aml/cases?page=1&pageSize=20&status=OPEN,IN_REVIEW,PENDING_CHECKER`, 200) had `caseRef:"AML-00021565"`, `status:"IN_REVIEW"`, `severity:"HIGH"`, `confidential:true`, `triggerReason:"AML_RULE:AML-SINGLE-LARGE-SYNTHV1"`, `ruleCode:"AML-SINGLE-LARGE-SYNTHV1"`, `amount:"19530.0000"`, `currency:"LYD"`, `subjectType:"PAYMENT_ATTEMPT"`, `merchantName` Arabic, `reviewerNotes:null` (field present).
- **Search gap confirmed:** typing `AML-00021565` in the table search returned **0 records** with `No matching records / Try a different search or clear the filters. / Reset all filters`; clearing the search restored 5 records.
- **Detail 500 confirmed:** pressing **Review** on row 1 issued `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` → **HTTP 500** `{"code":"SERVER_ERROR","message":"Internal server error","reference":"..."}`; no drawer opened; console logged the 500. So the list row (and list API) is what proves visibility.
- **Mismatches:** nav section name GOVERNANCE vs UAT “AML & Compliance”; row displays `High`/`In Review` (title case) and `19,530.000` vs UAT `HIGH`/`IN_REVIEW`/`19,530.00`; there is **no per-row AML-CONFIDENTIAL badge** — only the page header/banner; an extra Reviewer column/email appears. Search 0 and Review 500 match the known gaps.

### 3.2 B-P2 / B2 — Wrong staff role (`uat.operator@pg.dev`)

**What the UAT said:** Separate browser profile; sign in as `uat.operator@pg.dev`; see restricted nav with **no AML & Compliance** section; direct `/aml/cases` lands on Dashboard; detail/list/rules APIs return **403 EDGE_AUTHORITY_DENIED** with required list `["COMPLIANCE","MLRO","aml:read","aml:write"]`; operator-cases returns **404 OPERATOR_CASE_NOT_FOUND**.

**What I saw:**

- Signed in in a fresh browser context as `uat.operator@pg.dev`. Landed `/dashboard`; user chip `uat.operator` / `OPERATOR`. Nav sections were **OVERVIEW, REPORTING, ONBOARDING, OPERATIONS, LEARNING** — no AML/GOVERNANCE section at all, and links were only Dashboard, Report Catalog, Report Studio, Needs Migration, Join Requests, KYB Review, Merchants, Wallets, Applications & Channels, Transactions & Webhooks, Operator Cases, Inquiry Schedule, Interactive Guide, Employee Academy. **No AML Cases/AML Screenings/AML Rules/AML Reports links.**
- Typing `/aml/cases` directly landed on **`/dashboard`**. The page top showed the message **“you are not allowed to access this resource”** above the Dashboard (UAT said lands on Dashboard, 0 page errors; there were no console errors from the route itself, just this notice).
- **Observation/question:** the operator Dashboard's aggregate queue strip included **“7 AML cases”** in its counts (`168 Pending approvals · 615 Operator cases · 2 Join requests · 7 AML cases · All time (not period-filtered)`). It is only an aggregate count, not a case detail, but worth flagging: the operator can see that some number of AML cases exists.
- Authenticated fetches from that operator session:
  - `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` → **403** `{"code":"EDGE_AUTHORITY_DENIED","message":"The supplied administrative session does not carry the required authority","details":{"required":["COMPLIANCE","MLRO","aml:read","aml:write"]}}`
  - `GET /api/v1/admin/aml/cases?page=1&pageSize=5` → **403** same body
  - `GET /api/v1/admin/aml/rules` → **403** same body
  - `GET /api/v1/admin/operator-cases/10be6c18-d37b-747e-8889-000000021565` → **404** `{"code":"OPERATOR_CASE_NOT_FOUND","message":"The operator case does not exist","reference":"..."}`
  - Search `GET /api/v1/admin/aml/cases?page=1&pageSize=1&search=AML-00021565` → **403** same body.
- All of this matches the UAT's expected boundary.

### 3.3 B-P3 / B3 — Person the case is about (merchant owner)

**What the UAT said:** Owner email `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly` has no handed-over password; use Merchant portal **Forgot password** + Maildev to reset, then sign in, enter the email **Verification code** from Maildev, open **Payments** and find `PA-MXVMDH1X-9D1A69552A` showing **CREATED / AML_HOLD** with normal fields and no confidential keys; admin AML API with the merchant session: Admin edge 401 `AUTH_INVALID`, Merchant edge 404.

**What I did and saw:**

1. Opened `http://127.0.0.1:8082/forgot-password` (also linked as **Forgot password?** on `/login`). Page: “Forgot password? / We will email you a six-digit reset code. / Email * / Send reset code / Back to sign in”. Entered the owner email, clicked **Send reset code** → `POST /api/v1/merchant/auth/password/forgot` **202**. URL became `/reset-password?email=...`.
2. Maildev inbox (`http://127.0.0.1:1080/`) showed a new email from `Payment Gateway Test <no-reply@pg.local>` to the owner: subject **Reset your password** (“Use code … to reset your password. It expires in 5 minutes.”). Code not recorded here.
3. Reset page: “Reset password / Enter the code from your email and choose a new password. / Email * / Verification Code * / New password * (At least 10 characters) / Confirm Password * / Reset password”. I generated a random private password in memory (not written), filled the 6-digit code + password + confirm, pressed **Reset password** → `POST /api/v1/merchant/auth/password/reset` **200**, redirected to `/login`.
4. Login: `POST /api/v1/merchant/auth/login` accepted the new password (**200**) and showed the email-code step: “Sign in to continue / Enter the six-digit code sent to your email. / Verification Code * / Verify / Resend Code / Back”.
5. **Maildev timing trap (new mismatch):** My first attempt checked Maildev immediately and read an **old** “Your sign-in code” email from 22:28; entering it got **401** “unexpected error occurred” on `/auth/mfa/verify`. The new sign-in email arrived asynchronously about 5 seconds after login (22:53:23). I then reset the password again and, this time, waited for a **new** email whose timestamp was after the login prompt; entering that code gave `POST /api/v1/merchant/auth/mfa/verify` **200** and landed on `/portal/dashboard`. The UAT does not mention the delivery delay or that Maildev retains old codes that fail with a generic error.
6. Merchant owner session: user `zainab.al.ghariani.foodstuffs.misrata.6.admin`, email `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`, role `MERCHANT_ADMIN`, `LIVE` badge. Nav is the normal merchant nav; no AML menu.
7. `/portal/payments`: heading **Payments**, subtitle “Payment attempts, statuses, and settlement references.”, **57 records**, 10 per page. On page 1, row 7 was my payment (reference truncated in the table as `PA-MXVMDH1X-9D1A69…`):
   - `mpgs` · Emulated · Fake Rails / Emulator / Live plane · **Status `Created`** · Amount `19,530.000 LYD` · Commission `585.900 LYD` · Net `18,944.100 LYD` · Customer `094****863` · Application `10be6c18-d37b-…` · Created `2026-12-20T09:04:18.837Z` · confirmed `—`.
   - **Mismatch:** the table shows only **`Created`**; it did **not** show the substatus **`AML_HOLD`** on the row (UAT says status CREATED and substatus AML_HOLD on the row). My first text search on the page for the full reference failed because the UI truncates the reference with an ellipsis; the row is visible on page 1 and the API has it.
   - `GET /api/v1/merchant/payments?page=1&pageSize=200&sortKey=createdAt&sortDirection=desc` (200) returned the matching payment object. Selected values: `{"reference":"PA-MXVMDH1X-9D1A69552A","status":"CREATED","substatus":"AML_HOLD","customerLabel":"094****863"}`. The row's keys included the ordinary payment fields (`id`, `createdAt`, `updatedAt`, `reference`, `linkId`, `applicationId`, `merchantId`, `railId`, `routeId`, `env`, `mode`, `subMode`, `status`, `substatus`, `gatewayReference`, `providerReference`, `networkReference`, `providerSource`, `providerEnvironment`, request/settled/commission/net amounts, `feeBearer`, `settlementTarget`, `currency`, `expiresAt`, `terminalAt`, `railCode`, `amount`, `commission`, `net`, `customerLabel`, `confirmedAt`). **No** `confidential`, `triggerReason`, `reviewerNotes`, `severity`, `caseRef`, `amlCase` or similar keys were present.
8. Admin AML API with the merchant bearer token (used in memory, not printed):
   - On Admin edge `http://127.0.0.1:8080/api/v1/admin/aml/cases/<caseId>` → **401** `{"code":"AUTH_INVALID","message":"The administrative session is invalid or expired"}`
   - On Merchant edge `http://127.0.0.1:8082/api/v1/admin/aml/cases/<caseId>` → **404** `{"code":"NOT_FOUND","message":"No route matches GET /api/v1/admin/aml/cases/..."}`
   - Matches the UAT: wrong session audience is rejected; merchant edge has no such route.

### 3.4 B4 — Back as reviewer, read what is stored

- The UAT offers a read-only SQL or the Phase 4 read-only witness. Under my isolation rule I did **not** query the database. The Phase 4 witness is not present in this prototype (prototype text says no server call is made today).
- What I could read through the real admin API/UI: Admin `/aml/cases` list API returned the same row with `confidential: true`, `triggerReason: "AML_RULE:AML-SINGLE-LARGE-SYNTHV1"`, `reviewerNotes: null`, `status: "IN_REVIEW"`, `severity: "HIGH"`, `amount: "19530.0000"`, `currency: "LYD"`, `subjectType: "PAYMENT_ATTEMPT"`, `subjectId: 10be6c18-d37b-747e-8889-0000000137a4`, `run: AML-SINGLE-LARGE-SYNTHV1` details, matched to the merchant's reference `PA-MXVMDH1X-9D1A69552A`. The Admin list row and banner visibly mark the queue `AML-CONFIDENTIAL`; the merchant payment response from B3 has none of those fields (only ordinary payment fields plus `substatus: AML_HOLD`). The detail drawer path (which would show the reviewer notes/context) is blocked by the 500 defect.
- So B4 is **completed via the list API/UI comparison**, not via DB SQL; the detail drawer remains blocked.

### Case B completion

**Completed by hand** for the reviewer seat (list visibility + known search 0 + known detail 500), the wrong-role operator seat (no menu, route bounce to Dashboard, 403s, 404), and the owning merchant (real Forgot-password + Maildev reset and sign-in, own payment row/API, no confidential keys, admin API 401/404). The known blockers are real: **Review returns 500**, **search for `AML-00021565` returns 0**, and the UI table does not render `AML_HOLD` on the merchant row (API does). The Data Lab path was not usable (no controls; marked not built yet).

---

## 4. Data Lab — checked but not used

On the prototype:
- Case A **Data Lab (quick)** tab: heading **“Data Lab (quick) — Not working yet — Phase 4 build”**, text explains the old 27 live actions do not work, lists planned action “Prepare timeout-on-confirm Sandbox payment”, and says **this prototype has no Run control**; I verified the panel had **0** buttons/inputs/selects.
- Case B **Data Lab (quick)** tab: same **“Not working yet — Phase 4 build”**, planned action “Find one confidential AML case and record who must not see it”, **0** controls.
- Both tab switches worked (By hand opens by default). I tested **by hand only** as instructed, and nothing on the prototype is a pass record.

---

## 5. Guesses, searches around the screen, and dead ends I hit

1. **Home initial guess:** safe answer to the shop is “we do not know yet; don't say paid or failed; verify with the bank first.” Later records supported story **B** in Case A and Case B.
2. **Seed demo:** searched Sandbox Overview for `Seed demo workspace` (not present); tried `/sandbox/merchants` (no seed control); guessed the merchant detail page; found `Seed demo`. The workspace was already seeded from earlier testers, so counts didn't go to 1/1/3.
3. **Checkout link:** clicked the Merchant portal's own **Open checkout** → 404 on `8082/pay/...`; guessed wrong origin; manually opened `8083/pay/...`, which worked. The 125 link was already used once (@ `1/∞`).
4. **Fake Rails scenario:** looked for a rail selector (none); guessed **Edit scenario** per row; found presets inside the Edfali drawer. Looked for a toast at timeout and didn't capture it; saved via **Save scenario** then reloaded to confirm the row showed 100%/40–250 ms.
5. **First Pay Now:** left Verification code empty because UAT only mentioned mobile; got **“This field is required”** and no API call. Filled `1234`; initiate 201 returned `status:"SUCCEEDED"` plus `SHOW_OTP_FORM`; the attempt was really `AWAITING_CUSTOMER`.
6. **OTP:** the live TEST ASSISTANT showed a generated per-attempt OTP different from `1234`; I still used `1234` in the UAT's documented confirm body and got `VERIFYING`/`canonicalError:null` after 20.17 s, not `UNKNOWN`/`MISSING_REQUIRED_OUTPUT`. I did not try the generated OTP separately.
7. **Gateway record:** searched `/sandbox/mirror/transactions` visually for my reference; opened **Inspect**; looked for ledger entry — found `—`. Checked **Step logs** to find `SUBMIT HTTP 504 UNKNOWN 20.1 s`; attempt status was `VERIFYING`.
8. **Bank record:** searched Fake Rails `/transactions`; found row status `Awaiting action`, opened **Inspect**; expected per-transaction OTP was shown (withheld); looked for row actions and found them inside the Inspect drawer. Clicked **Approve**; no checklist/dialog appeared; status became `Paid`/settled `125.0000`.
9. **Return inquiry:** fetched `/api/v1/return/<ref>` and saw 302 to `localhost:5103`; tried opening 8083 status URL directly as the UAT says, but got Network error + CSP block to localhost:5103. I waited/checked Admin instead and saw the attempt `SUCCEEDED`; opened Sandbox Journal Entries and **Inspect T-account** to verify 5 lines/126.5.
10. **Replay:** re-sent the exact confirm body; got 200 `SUCCEEDED` in 28 ms; checked link row unchanged (`2/∞`, payments 2) and journal row still one entry/5 lines.
11. **Case B search:** typed `AML-00021565` in the AML case search box → 0 records; cleared it; clicked **Review** → 500; used list API for `confidential:true`, `triggerReason`, `reviewerNotes:null` instead of SQL.
12. **Operator:** looked for AML in nav (not there); typed `/aml/cases` → bounced to Dashboard with “you are not allowed to access this resource”; tested the documented APIs with the operator session (403/403/403/404).
13. **Merchant owner:** opened Forgot password; read Maildev; reset password; first login prompt checked Maildev too early and tried an old sign-in code → 401 “unexpected error occurred”; reset again and waited ~5 s for a new sign-in email; login succeeded. On Payments I searched for the full reference in the table and got no text match because the reference is truncated with an ellipsis; found the row visually at #7 on page 1 and confirmed it in the payments API.

---

## 6. Unknown words / unclear labels met on the live screens

- Explained by the UAT Reading Key / term dialog: **UNKNOWN**, **MISSING_REQUIRED_OUTPUT**, **provider_reference**, **idempotency key**, **attempt reference/token**, **OTP**, **flow phase**, **step timeout**, **canonical error**, **rail/gateway/provider**, **AWAITING_CUSTOMER**, **AWAITING_ACTION**, **PAID**, **AML_HOLD**, **maker-checker / four-eyes**, **wildcard `*`**, **KEK**, **WAL**, **summarize_wal**, **delta backup**, **restore drill**, **mTLS**, **pgos1/pgos2**, **PGBKv3**, **tipping-off rule**.
- Live screens introduced words/labels the UAT did not explain or name differently:
  - **“Unclassified provider”** banner on Admin Sandbox pages (meaning unclear to me).
  - **“Sandbox Live Mirror” / “Sandbox execution plane” / “Exit sandbox”** (the Admin still says `Exit sandbox` while already viewing Sandbox data).
  - **“Sandbox Test Assistant” / “Test helper” / “Live OTP & Simulator” / “Auto-fill & confirm OTP” / “Payer account” / “Held” / “Remaining available”** on the Checkout page (very useful, but not in the UAT text).
  - **“Declared OTP / confirmation secret”** and **Expected OTP** (per attempt/transaction).
  - **“Assigned fail phase / Assigned failure mode”**, **“Manual FSM-safe actions”**, **“Compose webhook”**, **“Capture / Approve late / Void / Reject / Cancel transaction”** in Fake Rails.
  - **“Gateway fee accrual”**, **“GATEWAY_FEE_EXPENSE”**, **“PLATFORM_INCOME”**, **“MERCHANT_WALLET”**, **“GATEWAY_CLEARING”**, **“GATEWAY_FEE_ACCRUAL”**, **“Settled” vs “Total charged” vs “Requested”** in the ledger; **“Fee bearer —”** although the UAT talks about buyer-paid fee.
  - **“Provider badge: Emulated · Fake Rails / Emulator / Live plane”** showing “Live plane” inside the Sandbox mirror.
  - **“SLA due / Overdue / Escalated STR / Pending Checker / Open”** in AML cases; **“GOVERNANCE”** as the admin nav section (not “AML & Compliance”).
  - **“Payment Complete”** column label in Payments table (and a truncated reference), plus **“Confirmed At”**.
  - **“Unclassified provider”**, **“Active test tokens”** (count on Sandbox Overview), **“Seed history”** vs **“Seed demo”**.

---

## 7. Mismatch / gap register (UAT text vs real app)

| # | UAT says | Real app today | Where |
| :-: | :--- | :--- | :--- |
| 1 | Sandbox Overview → **Seed demo workspace**; counts 1 wallet/1 app/3 links; snackbar “Sandbox demo workspace is ready”; one-time Test token toast | No **Seed demo workspace** button on Overview. Merchant detail has **Seed demo**; dialog “Seed sandbox demo workspace” with 3-item checklist; POST returns 201; workspace was pre-seeded (2/2/2/6 links/1 attempt/2 tokens); no snackbar/token toast captured; counts unchanged | A-P1 |
| 2 | Merchant menu `/portal/sandbox/links`; "Open checkout" works to `/pay/<key>` | Menu label **Sandbox Checkout Links**; **Open checkout** opens `8082/pay/<key>` → 404 in Merchant SPA; manual `8083/pay/<key>` works | A-P2 |
| 3 | 125.0000 link is single-use; 3 links created fresh | 125 link already had 1 payment, `Pending`, uses `1/∞` (Merchant) / `1/1000000` (Admin); not single-use | A-P2 / A8 |
| 4 | Fake Rails: select rail Edfali; press **Timeout on confirm**; toast “Preset applied…” | Table has **Edit scenario** per row; drawer contains Rail presets. Toast not captured at timeout; timeout POST worked and values 100/40–250/SUBMIT 100/TIMEOUT_HANG 100 matched | A-P3 |
| 5 | Checkout A1: mobile only → Pay Now → OTP screen; OTP test value 1234 | Initial form also requires **Verification code \***; empty gives “This field is required” and no request. OTP screen shows per-attempt **Live generated OTP** (not fixed 1234); `1234` used per UAT in confirm | A1/A2 |
| 6 | Confirm after ~20s returns HTTP 200 `UNKNOWN` + `canonicalError:"MISSING_REQUIRED_OUTPUT: status, provider_reference"` | Confirm returned **200 `VERIFYING`, `canonicalError:null`** after 20.17 s. Admin row VERIFYING; step log has `SUBMIT HTTP 504 UNKNOWN 20.1 s`; `firstUnknownAt:null`; no MISSING_REQUIRED_OUTPUT anywhere | A2/A3/A7 |
| 7 | Gateway record shows UNKNOWN; admin row shows provider Live/Sandbox maybe | Row shows VERIFYING; provider badge says “Live plane” inside Sandbox; ledger entry `—` (correct no charge yet) | A3 |
| 8 | Fake Rails Approve → confirmation/checklist dialog → **Run action** → PAID | One-click **Approve** in Inspect drawer; no dialog/checklist/Run action; HTTP 200; status `Paid`, settled `125.0000` | A5 |
| 9 | Healthy preset is **Healthy** | Button label **Healthy baseline**; preset POST works; row reloads 0% / 20–120 ms | A6 |
| 10 | `/return/<ref>` 302 to localhost:5103 is known; direct 8083 status page shows **Payment Complete** + receipt | 302 to localhost:5103 reproduced. Direct 8083 status page showed **“Returning from the payment provider / Network error. Please try again.”**; no API call; CSP error blocking `http://localhost:5103/pay/status?...` | A7 |
| 11 | Attempt moves UNKNOWN→VERIFYING→SUCCEEDED; buyer-paid fee: charged 125 + 1.500 surcharge; 1.500 fee | Attempt moved **VERIFYING→SUCCEEDED** (no UNKNOWN). Charge summary showed 125.000 total / surcharge 0.000 / fee bearer blank, yet ledger entry 126.500 with 1.500 `GATEWAY_FEE_EXPENSE`/`GATEWAY_FEE_ACCRUAL` and 3.750 `PLATFORM_INCOME`; 5 lines ✓ | A7 |
| 12 | A8 response carries reference | Replay response had only `attemptId` and `status: SUCCEEDED` (no reference) | A8 |
| 13 | Admin menu **AML & Compliance → AML Cases**; statuses HIGH / IN_REVIEW; amount 19,530.00; row badge AML-CONFIDENTIAL | Nav section is **GOVERNANCE** (operator has no GOVERNANCE at all); row shows **High**, **In Review**, **19,530.000**, no per-row badge (page header/banner only); extra Reviewer column | B1 |
| 14 | Operator direct `/aml/cases` lands Dashboard, 0 page errors; no AML menu | Redirected to Dashboard and showed notice **“you are not allowed to access this resource”**; no AML menu. Operator Dashboard queue strip shows aggregate **“7 AML cases”** (observation) | B2 |
| 15 | Merchant owner: Maildev latest code works | Maildev keeps old codes and new sign-in email arrives ~5 s after login; immediately using the old “latest” code gave 401 `unexpected error occurred`; wait for a new-timestamp email. Forgot/reset flow itself worked | B-P3/B3 |
| 16 | Merchant Payments row shows CREATED and substatus AML_HOLD | Table row shows **Created** only (no `AML_HOLD` rendered); API row has `status:"CREATED","substatus:"AML_HOLD"`, no confidential/AML fields; admin API 401/404 ✓ | B3 |
| 17 | B4 read stored row (SQL/witness) | No DB inspection allowed by my isolation; Phase 4 witness not in prototype; used admin list API (`confidential:true`, `triggerReason`, `reviewerNotes:null`) + banner vs merchant row; detail path 500 | B4 |
| 18 | Data Lab quick actions | Prototype clearly says **Not working yet — Phase 4 build**; 0 Run controls in both Case A and B Data Lab tabs. Tested by hand only | Preparation |

---

## 8. The 12 teach-back answers (in my own words)

### Case A

1. **A payment's confirm call times out after the bank may already have taken the money. What status does the gateway record, and why are “failed” and “succeeded” both wrong at that moment?**
   The gateway records **UNKNOWN** (per the UAT model; my live run's attempt-level status showed `VERIFYING`, while the timed-out SUBMIT step logged `504 UNKNOWN`, so there is a current live mismatch worth flagging). It cannot say **failed** because the bank may have actually taken/holding the money — calling it failed could make the buyer pay again. It cannot say **succeeded** because no verified bank outcome has come back yet — calling it paid could mark an unpaid order as paid and book money that wasn't captured. The missing required output (status/provider reference) means we simply do not know, so the safe state is unknown and the money step is not retried automatically.

2. **How does the payment go from UNKNOWN to SUCCEEDED in Case A, and which system is trusted to say so?**
   The payer/status path triggers a return/status inquiry (the “Check status now” / return inquiry). The gateway runs a VERIFY step against the bank/provider; in Case A the pretend bank is **Fake Rails**, which must first be restored to healthy and have its held transaction approved to **PAID**. Only when the provider returns a verified success does the gateway finalize the attempt once, move it to SUCCEEDED, post the balanced journal entry and mark the link slot used. The trusted system for the outcome is the **provider/bank (Fake Rails here)** — the gateway does not guess; it relies on the provider's verified answer and its own verified inquiry/finalize rules. In my live run the attempt was already VERIFYING and became SUCCEEDED after the inquiry when Fake Rails was PAID/healthy.

3. **When the tester repeats the exact same confirm request after the payment succeeded, what must stay the same and what proves no double charge?**
   The same `attemptId` must come back with the same outcome **SUCCEEDED** (and, per the UAT, the reference). The same request body + same idempotency key is replayed from the stored outcome instead of creating anything new. The proof is: the link still has no new attempt/payment added (my link's payment count stayed at 2 after the replay; it had 1 pre-existing + mine), there is still exactly **one** journal entry for that attempt with **five** journal lines, and debits = credits = **126.5000 LYD** (Balanced). The single-success attempt group and one-time finalize claim mean a repeat cannot post a second charge. In my live replay it returned 200 SUCCEEDED in 28 ms with the same attemptId, and the journal still had one entry/five lines/126.5.

4. **What evidence shows “nobody paid yet” while the attempt is UNKNOWN?**
   In Admin Sandbox Transactions, the attempt row had **no ledger entry (`—`)** and the ledger had no journal entry for the attempt; on the Fake Rails side the transaction was still **Awaiting action**, holding **125.0000 LYD** with an expected OTP and a timeout failure assigned, not **Paid**. The timeout happened in the SUBMIT step log (HTTP 504, UNKNOWN), so no verified capture existed yet. Only after the bank was approved and the inquiry ran did the ledger entry appear (one entry, five lines, 126.5000 debit=credit).

5. **Name the two preparation ways for Case A and the single “you are ready” check they share.**
   The two ways are **By hand** (opens first) and **Data Lab (quick)** (currently marked **Not working yet — Phase 4 build**, no Run control — so only by hand works today). They share one readiness check: opening the **sbx_ link at `http://127.0.0.1:8083/pay/<key>`** shows the shop name, **125.0000 LYD**, a **test-mode badge**, and **Edfali** as a visible rail; **and** the Fake Rails **Edfali** scenario shows **Failure 100% / Faults possible** with **Timeout hang above step TTL weight 100** (latency 40–250 ms). If either is false, fix A-P1–A-P3 before continuing.

6. **What could make UNKNOWN never resolve even after the tester clicks “Check status now”, and what should they check?**
   The bank may still not have a final answer — e.g. the Fake Rails transaction is still **Awaiting action** (not approved/PAID), or the **Timeout on confirm** preset is still active on Edfali (the bank keeps hanging/answering pending), or the inquiry is inside the ~10 s per-attempt cooldown so the click doesn't actually ask again. I should check: Fake Rails transaction status (approve it if still Awaiting action), restore **Edfali → Healthy baseline**, wait out the cooldown and try the payer status/return inquiry again. Also check that I am using the right Sandbox/payer path — Admin attempt inquire returns 404 for Sandbox attempts, and the `/api/v1/return/...` redirect goes to dead `localhost:5103`; in today's app the 8083 status page itself showed a Network error/CSP block to localhost:5103, so I had to verify via the return inquiry and the Admin Sandbox Transactions row. If the timeout is still configured or the bank still says pending, the attempt can stay unresolved (or VERIFYING) indefinitely.

### Case B

1. **Which roles/authorities may read confidential AML cases, and which test account is the “wrong role” and why?**
   The restricted AML queue requires one of **COMPLIANCE**, **MLRO**, **`aml:read`** or **`aml:write`**, and confidential case data additionally needs **`aml.read_confidential`**. The authorised reviewer used here is **`dev-admin@payment-gateway.local`** — COMPLIANCE, maker+checker, 54 authorities including wildcard `*` and `aml.read_confidential`. The wrong-role test account is **`uat.operator@pg.dev`** — OPERATOR, ACTIVE, MFA off, with only **8 non-AML authorities**: `attempt:inquire`, `attempt:read`, `case:read`, `case:write`, `kyb:read`, `kyb:write`, `merchant:read`, `report_engine:run`. It has no `aml:read`, `aml:write` or `aml.read_confidential`, so it cannot see confidential AML data. `dev-admin`, `dev-checker` and `super-admin-*` all carry wildcard/`aml.read_confidential` and would not show the refusal.

2. **What three independent refusals happen when the OPERATOR account tries to see the case?**
   (1) **Menu/UI:** its left navigation has no AML section/links at all (no AML & Compliance/GOVERNANCE; only Dashboard, reports, onboarding, operations, learning). (2) **Route:** typing `/aml/cases` directly bounces the browser to **`/dashboard`** with the notice “you are not allowed to access this resource” (the UAT says the route guard lands on Dashboard; the notice is an extra live detail). (3) **API / edge+core authority:** with its session, `GET /aml/cases/<caseId>`, `GET /aml/cases`, and `GET /aml/rules` return **403 `EDGE_AUTHORITY_DENIED`** (“The supplied administrative session does not carry the required authority”; required `["COMPLIANCE","MLRO","aml:read","aml:write"]`), and `GET /operator-cases/<caseId>` returns **404 `OPERATOR_CASE_NOT_FOUND`**. So the refusal is not just hiding a menu — it is enforced in the API/edge/core. In my live run all four responses matched. (Observation: its Dashboard still showed an aggregate “7 AML cases” count in the queue strip.)

3. **What can the merchant that owns the held payment see, and what stays hidden?**
   The merchant owner (signed in as `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`, `MERCHANT_ADMIN`) sees its own **Payments** row/API: reference `PA-MXVMDH1X-9D1A69552A`, rail `mpgs`, provider `Emulated · Fake Rails / Emulator`, status **CREATED**, amount **19,530.000 LYD**, commission 585.900, net 18,944.100, masked customer `094****863`, application, created date (and in the API `substatus: AML_HOLD`). The UI table did not print the substatus, only `Created`. Hidden: the confidential AML case (`AML-00021565`/case UUID) and its existence, trigger rule (`AML-SINGLE-LARGE-SYNTHV1`), severity, `confidential` flag, `triggerReason`, `reviewerNotes`, case evidence/notes, and the admin AML API. The merchant's own report catalog drops templates flagged `requires_confidential_aml` (UAT statement; I didn't open the merchant report catalog). Trying the admin AML API with the merchant session gets **401 `AUTH_INVALID`** on Admin edge 8080 (wrong audience) and **404** on Merchant edge 8082 (no route). So the owner sees only an ordinary “held/pending” payment status, not an investigation.

4. **Why is it important that the merchant is not told “you are under AML investigation”, and what is the name of the rule that prevents this?**
   It is important because telling the merchant/person under suspicion could **tip them off**: they might destroy evidence, move funds, alert others, or change behaviour, and AML law/policy forbids disclosing a suspicious-activity/AML investigation to the subject. The rule is the **no-tipping-off rule / tipping-off guard** (source ref `pg-domain-comms/src/tipping_off.rs`, per the Reading Key), which blocks AML confidentiality markers, case details, trigger reasons and reviewer notes from being sent to merchants/customers. That's why the merchant only sees an ordinary payment status (Created + AML_HOLD in API) and never the confidential case data.

5. **Where in the product does an authorised reviewer see the case, and what known blocker exists today?**
   In the Admin portal under **GOVERNANCE → AML Cases** (`/aml/cases`), the restricted **AML Case queue** with the `AML-CONFIDENTIAL` badge and the warning “never disclose case details to the merchant or payer”; the authorised reviewer sees the row `AML-00021565` with subject, severity High, status In Review, rule `AML-SINGLE-LARGE-SYNTHV1`, amount `19,530.000 LYD`. The known blocker today is that pressing **Review** calls `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` and gets **HTTP 500 `SERVER_ERROR`** (the `ref_type` enum is selected without `::text` and fails to decode), so the case-detail drawer does not open — the list row/list API alone proves visibility. A second known gap is that searching by `AML-00021565` returns **0 records** (the computed `caseRef` is not mapped in search), so you have to clear search and scan the unfiltered/open queue.

6. **What are the two preparation ways for Case B and the shared “you are ready” check?**
   The two ways are **By hand** (opens first) and **Data Lab (quick)**, which is marked **Not working yet — Phase 4 build** with no Run control today (so by hand only). The shared readiness check is: (1) signing in as `dev-admin@payment-gateway.local` shows Admin `/aml/cases` with the **AML Cases** queue, **AML-CONFIDENTIAL** banner and a confidential row (here `AML-00021565` or another confidential row); (2) one can sign in to the Admin portal as `uat.operator@pg.dev` and its left navigation has **no AML section**; and (3) one can sign in to the Merchant portal as the owning merchant account (resetting through Forgot password + Maildev email codes if the password isn't handed over). In my run all three seats were reachable.

---

## 9. Bottom line

- **Case A:** completed by hand end-to-end (A-P1–A-P3, ready check, A1–A8), with the exact live actions and books/no-double-charge proof, but with several UAT-vs-real mismatches, most importantly the attempt never showing `UNKNOWN` (it was `VERIFYING`, confirm returned `VERIFYING`/`canonicalError:null` while the SUBMIT step logged `504 UNKNOWN`) and the 8083 status page failing with a Network error/CSP block to localhost:5103.
- **Case B:** completed by hand across all three seats (reviewer, wrong-role operator, owning merchant), with the known blockers reproduced (Review 500, search 0) and additional gaps noted (UI hides `AML_HOLD` on merchant row, Maildev sign-in code delivery lag/old codes, section label GOVERNANCE vs “AML & Compliance”, aggregate AML count visible to operator).
- **Data Lab:** honestly marked not built yet, 0 controls; tested by hand only as required.
- No passwords, tokens, codes, link keys, or secrets were written into this review file.


---

### G. L5 full reader transcript (`readers/L5.md`)

# L5 UAT review — first-day engineer walkthrough

Date: 2026-12-23
Prototype: `/home/salem/payment-gateway-monolith/design/16-uat-redesign/round-3/agent5/L5/index.html` (opened in Chromium via Playwright).
Isolation: Only the prototype file was opened/read. Live actions were performed through the browser and the API calls the UAT explicitly directs. No repository source, design docs, truth packs, git history, database, or other UAT files were inspected. Data Lab was tested only by clicking its tab in the prototype (By-hand path used for all live actions). Passwords, reset/sign-in codes, and session tokens were not written to any file, screenshot, or this transcript.

## Prototype first look (Home)

- Opened in Chromium. Title: "The Part Wall — UAT for the payment gateway".
- Home page shows the bare rail (Shop → Gateway → Bank), the promises, the 18 wall outlines, and a "Start here: Case A — the bank goes quiet" link. No product action is performed by the page.
- Prototype bug noticed on Home/Case A: literally renders `[object Object]` between Preparation A1 and Preparation A2 (visible text).
- Case A "Data Lab (quick)" tab was clicked: it honestly says **"Not working yet — built in Phase 4"**, explains the old Data Lab has no server-side credentials, points at dead localhost:5101–5104 portals and wrong request shapes, and says 0 of 27 live actions work. No runnable action was offered.
- Case B "Data Lab (quick)" tab was clicked: **"Not working yet — built in Phase 4"**, says the old Data Lab has no server-side credentials and no confidential-AML action at all; every live action fails. No runnable action was offered.
- The prototype's Phase 4 read-only check boxes are visibly marked "not active in this prototype"; no pass marks were made by the prototype.

---

# Case A — the bank goes quiet

## A. Get ready — sign-ins (by hand)

### Admin portal sign-in
- Where: `http://127.0.0.1:8080/` redirected to `/login?redirect=/dashboard`.
- Screen text: "Payment Gateway / Admin Back Office", fields **Email or phone***, **Password***, button **Login**.
- Signed in as `dev-admin@payment-gateway.local`. Landed on `/dashboard`.
- Header/menu: role **COMPLIANCE**, user **dev-admin**; left nav grouped OVERVIEW, REPORTING, ONBOARDING, GOVERNANCE (shows AML Cases, AML Screenings, AML Rules, AML Reports), OPERATIONS, FINANCE, GATEWAYS, SANDBOX & FAKE RAILS (Sandbox Overview, Sandbox Merchants, Fake Rails Accounts & Clearing), SANDBOX LIVE MIRROR (long list including Sandbox Journal Entries), LEARNING. Matches the prototype's expectation; 0 console errors.
- Guess: "Sandbox & Fake Rails" is actually uppercase **SANDBOX & FAKE RAILS** and **SANDBOX LIVE MIRROR** is a separate section.

### Merchant portal sign-in (dev-merchant)
- Where: `http://127.0.0.1:8082/` landing → Login → `/login`.
- Login page text: "Payment Gateway / Merchant Portal", fields **Email***, **Password***, button **Login**, links Create Account, Forgot password?.
- Signed in as `dev-merchant@payment-gateway.local`; no email code was requested. Landed `/portal/dashboard`.
- Observed issue (unrelated to Case A but visible): dashboard immediately made `GET /api/v1/merchant/stats/overview?period=last_30d&currency=LYD` → **403**, card shows **"Something went wrong / unexpected error occurred"** with Retry.
- Left nav: **COMMERCE → Payment Links**, **SANDBOX STUDIO (TESTING & TRAINING)** → Sandbox Overview & Seeder, Sandbox Wallets, Sandbox Applications, **Sandbox Checkout Links**, Sandbox Payments & Ledger, Fake Rails Test Accounts, Sandbox API Keys & Webhooks. Header shows a **LIVE** badge.

### Fake Rails portal sign-in
- Where: `https://127.0.0.1:8447/` (self-signed accepted) → `/login?redirect=/dashboard`.
- Screen: "Fake Payment Rails / Tester console"; **Username** prefilled `tester_admin`, **Password**, button **Sign in**. Signed in → `/dashboard`.
- Nav groups: OVERVIEW (Dashboard & readiness), EMULATOR (Providers & docs, Merchants & credentials, Transactions, Accounts & clearing), BEHAVIOUR (Scenarios & chaos, Webhooks, Statements), SYSTEM (Diagnostics & health, Help & glossary).
- Dashboard showed **Degraded** and readiness check **"Service readiness Fail — Readiness endpoint unavailable"** even though Transactions/Accounts APIs passed (5/6 checks). This is consistent with the prototype's note that `/ready` misbehaves; `/health` was not separately needed.

## B. Preparation

### Preparation A1 — Seed the Sandbox demo workspace
- Opened `/sandbox/overview`. Text confirmed **Sandbox execution plane**, **Plane Sandbox**, and text "This section controls pg-core-sandbox (payment_gateway_sandbox). It never reads or writes Live data." It also shows an **"Unclassified provider"** notice and **"Allow Fake Rails: No"** even though Fake Rails is reachable — confusing wording.
- Opened `/sandbox/merchants` (menu SANDBOX & FAKE RAILS → Sandbox Merchants). Two rows existed:
  1. **Sandbox Merchant 0192f6a0** · Active · 1 wallet · 1 application · 0 payments · 500.000 LYD
  2. **Sandbox Merchant 01a292ae** · Active · 1 wallet · 1 application · 2 payments · 500.000 LYD
- **Mismatch vs UAT:** prototype says the row is "for example Sandbox Store & Employee Training"; the admin list shows generic names **Sandbox Merchant 0192f6a0** / **01a292ae**, not "Sandbox Store & Employee Training". (That name later appeared as the *application* name.)
- Row actions menu (button aria-label "Row actions") items: Open, **Seed demo workspace**, Seed 20 payments, Reset sandbox, Copy merchant ID, Copy summary.
- Clicked **Seed demo workspace** on the first row (0192f6a0). Modal title **Seed sandbox demo workspace**; checklist items:
  - Sandbox merchant scope verified
  - Demo data behavior understood
  - No Live-data impact confirmed
  - Hint "Complete all seed checklist items before continuing"; buttons Cancel, Seed demo.
- Ticked all three and pressed **Seed demo**. POST `/api/v1/admin/sandbox/merchants/0192f6a0-.../seed` → **201**. (No toast captured on this first run because I read the page after 5 s; no one-time Test token notice appeared.)
- Re-ran on the second row (01a292ae) to try to refresh the merchant link used by dev-merchant. Captured toast: **"Sandbox demo workspace ready"**. Response 201. **However**, dev-merchant's link list did not change (see A2).
- Overview totals after seeding: Sandbox merchants 2, Wallets 2, Applications 2, Payment links 6, Attempts 2, Active test tokens 2, Rails/gateways/routes 20/20/20, Execution plane Sandbox. The prototype's "1 wallet, 1 application and 3 payment links" is per merchant detail (the seeded merchant detail shows exactly 1 / 1 / 3); the overview is a total across both merchants.

### Preparation A2 — Copy the 125.0000 LYD Sandbox link and open it
- Opened `http://127.0.0.1:8082/portal/sandbox/links` as dev-merchant. Sandbox badge present. Rows shown (all application "Sandbox Store & Employee Training", wallet "Sandbox Primary LYD Wallet"):
  - `sbx_F-N0lrjhT0yP2ro7` — 25,000.000 LYD — Pending — 0/∞ — 0 payments
  - `sbx_-b_hqZgBTQCNAcXg` — 1,500.000 LYD — Pending — 0/∞ — 0 payments
  - `sbx_kUxfV2VGRJ-ZtNkK` — 125.000 LYD — Pending — **2/∞ — 2 payments** (Created 2026-12-22T22:18:13.412Z)
- **Mismatch:** Even after seeding "Sandbox demo workspace" on both admin merchants, dev-merchant's 125.0000 LYD link stayed the same old link with **2 uses** and old timestamp. Dev-merchant appears bound to merchant `01a292ae`; seeding that row returned 201 + toast but did not replace/refresh its links. Seeding `0192f6a0` created fresh 0-use links (`sbx_a9aQKqXJQnu3AS4O` — 125.000 LYD, `sbx_0Z7uvpoVTd2bS1Uu`, `sbx_fDs2gQbgRAyG0fnF`) on the *other* merchant.
- Followed the prototype's allowed alternative: Admin → Sandbox Merchants → Sandbox Merchant 0192f6a0 → Payment links, and used fresh 0-use link key **`sbx_a9aQKqXJQnu3AS4O`** (125.0000). This made the later "1 attempt on the link" check meaningful.
- Opened `http://127.0.0.1:8083/pay/sbx_a9aQKqXJQnu3AS4O`:
  - Text: **Sandbox Merchant 0192f6a0**, badge **Emulated · Fake Rails / Emulator / Sandbox plane**, **"Test mode — no real money will be charged"** and **"This is a test payment. No real money will be charged."**
  - Amount: **125.000 LYD** (displayed 3 decimals, not 125.0000), **Edfali** visible among 20 rails, plus a large **"dpay — Fake Rails Secret & Account Balance Inspector"** test helper sidebar.
  - **Mismatches:** payer page shows merchant name "Sandbox Merchant 0192f6a0", not "Sandbox Store & Employee Training"; amount displays "125.000 LYD" not "125.0000 LYD"; 19 other rails are also visible, not only Edfali.

### Preparation A3 — Make the pretend bank go quiet on confirm
- Fake Rails portal → **Scenarios & chaos** (`/scenarios`). 20 rails listed; Edfali row showed 0% failure chance, 20–120 ms, Enabled, Edit scenario.
- **Mismatch:** prototype says "click the row to open its Scenario editor drawer"; the row has an **Edit scenario** button (used that). Also there is a global **Timeout on confirm** preset button at the top plus the drawer preset button.
- Opened Edfali → **Scenario editor** drawer. Before: Overall failure chance 0%, Rail enabled, phase weights and failure-mode inputs.
- Pressed **Timeout on confirm** in the drawer. Toast: **"Preset applied: Timeout on confirm"**.
  - Drawer after: **Overall failure chance 100%**, Latency min 40 / max 250 ms, phase weights INITIATE 0 / **SUBMIT 100** / VERIFY 0 / WEBHOOK 0 / REFUND 0, failure mode **Timeout hang above step TTL = 100**, all other failure weights 0. Audit log count increased 16 → 17. Change persisted after reload.
  - **Minor mismatch:** after pressing Close (without Save), the table row still showed 0% until the page was reloaded; after reload the Edfali row showed **100% / Faults possible / 40–250 ms**.
- **"You are ready" check (both true):**
  1. Fake Rails Edfali shows Failure chance **100%** with **Timeout hang above step TTL weight 100** (preset Timeout on confirm) — verified in drawer values and row after reload.
  2. Opening `http://127.0.0.1:8083/pay/sbx_a9aQKqXJQnu3AS4O` shows the Sandbox merchant (Sandbox Merchant 0192f6a0), 125.000 LYD, test-mode badge, and Edfali as a visible rail — yes (with the naming/decimals mismatches above).

## C. The walk

Chosen keys (not secrets):
- initiate idempotency key: `l5-uat-case-a-init-20261223-1`
- confirm idempotency key: `l5-uat-case-a-confirm-20261223-1`

### Action 1 — Start the payment at the checkout counter
- In the browser first opened the payer page: showed method list/amount/test helper.
- Called the documented API:
  - `POST http://127.0.0.1:8083/api/v1/pay/sbx_a9aQKqXJQnu3AS4O/initiate`
  - Body: `{"railCode":"edfali","formData":{"customer_mobile":"0912345678","otp":"1234"},"idempotencyKey":"l5-uat-case-a-init-20261223-1"}`
  - Response: **HTTP 201**
    `{"attemptId":"01a2a003-7b68-7618-8118-f84379df8400","reference":"PA-MXZBEUZI-51553AD9F2","status":"SUCCEEDED","clientAction":{"kind":"SHOW_OTP_FORM","otp_length":4,"max_attempts":3,"resend_cooldown_seconds":60,"expires_at":"2026-12-22T23:18:32.477Z","masked_phone":"******5678"},"publicOutputs":{"actionType":"SHOW_OTP_FORM"}}`
  - This confirms the prototype's warning: the **initiate step** result says `status:"SUCCEEDED"` while the actual attempt is not complete.
  - `GET http://127.0.0.1:8083/api/v1/pay/sbx_a9aQKqXJQnu3AS4O/logs/01a2a003-7b68-7618-8118-f84379df8400` → **HTTP 200**, `status:"AWAITING_CUSTOMER"`, amount 125.0000 LYD, feeBearer MERCHANT_ABSORBS, providerReference null, clientAction SHOW_OTP_FORM, masked_phone ******5678.
- **Mismatch:** after the API initiate, reloading `http://127.0.0.1:8083/pay/sbx_a9aQKqXJQnu3AS4O` did **not** show the "Enter Verification Code" screen; it stayed on "Choose Payment Method" (the payer page did not restore the API-created attempt). So the screen headed Enter Verification Code was never observed via the API path. (The log confirmed AWAITING_CUSTOMER.)

### Action 2 — Send the code while the bank is quiet
- Called `POST http://127.0.0.1:8083/api/v1/pay/sbx_a9aQKqXJQnu3AS4O/logs/01a2a003-7b68-7618-8118-f84379df8400/confirm` with `{"otp":"1234","idempotencyKey":"l5-uat-case-a-confirm-20261223-1"}`.
- Took **20,154 ms**, returned **HTTP 200**:
  `{"attemptId":"01a2a003-7b68-7618-8118-f84379df8400","reference":"PA-MXZBEUZI-51553AD9F2","status":"VERIFYING","canonicalError":null,"clientAction":null}`
- Logs after confirm: `status:"VERIFYING"`, `canonicalError` absent, `clientAction` still SHOW_OTP_FORM, `providerReference:"FK-EDFALI-1797980912516-4ed27a13"`, updatedAt 23:09:00Z.
- Polling logs at 23:09:12–23:09:18 and later at 23:11:26: status remained **VERIFYING**, canonicalError still absent, never UNKNOWN.
- **Major mismatch / blocked Goal 1:** The prototype expects HTTP 200 `status:"UNKNOWN"`, `canonicalError:"MISSING_REQUIRED_OUTPUT: status, provider_reference"`, clientAction null. The real app returned **VERIFYING** with no canonicalError. Admin attempt detail (Sandbox Transactions → Inspect → Step logs) told the story:
  - 01:08:32 INITIATE HTTP 200 SUCCEEDED (to `/providers/edfali/v1/verify`)
  - 01:08:40 VERIFY HTTP 200 VERIFYING (status PENDING)
  - 01:09:00 VERIFY HTTP 200 VERIFYING (status PENDING)
  - 01:09:07 **SUBMIT HTTP 504 UNKNOWN 20.1 s** (POST `/providers/edfali/v1/confirm`, response `{"error":"gateway_timeout","message":"Upstream switch did not respond"}`)
  - 01:09:31, 01:10:35 VERIFY HTTP 200 VERIFYING (status PENDING around every ~30–65 s)
  - So the bank timeout happened (SUBMIT step logged 504/UNKNOWN), but the attempt did not settle in UNKNOWN; repeated VERIFY calls left the attempt VERIFYING. No `canonicalError` text appeared on the public attempt log.

### Action 3 — Prove nobody has been charged yet
- Admin **Sandbox Live Mirror → Sandbox Transactions** (`/sandbox/mirror/transactions`) found the attempt: **PA-MXZBEUZI-51553AD9F2**, status **VERIFYING** (not UNKNOWN), 125.000 LYD, Sandbox Merchant 0192f6a0, application Sandbox Store & Employee Training, edfali, provider Emulated · Fake Rails / Emulator / **Live plane** (contradictory label inside Sandbox mirror), provider ref FK-EDFALI-179798…, Ledger entry **—**.
- Admin **Transactions & Webhooks** (`/transactions`, Live list, 14,916 records) did **not** contain this Sandbox attempt (as the prototype predicted).
- Fake Rails **Transactions** (`https://127.0.0.1:8447/transactions`) found the row: Edfali, reference PA-MXZBEUZI-51553A…, provider ref FK-EDFALI-17979809…, **125.0000 LYD**, OTP_PULL, status **Awaiting action** (UI title case; prototype says AWAITING_ACTION), created 23:08:32.
- Sandbox **Journal Entries** (`/sandbox/mirror/finance/journal-entries`) before approval showed 9 entries total and **no entry for this attempt** (attempt Inspect showed "Ledger entry —").
- **Mismatch vs UAT:** "attempt shows UNKNOWN" is actually **VERIFYING**; the rest ("bank holds 125.0000 LYD, no ledger entry yet, not paid") was true. This still proves no settlement/booking existed, but not via the promised UNKNOWN state.

### Action 4 — Make the bank answer normally again
- Fake Rails → Scenarios & chaos → Edfali → Edit scenario → **Healthy baseline**.
- Toast: **"Preset applied: Healthy baseline"**.
- Drawer: Overall failure chance **0%**, latency 20–120 ms, all failure weights 0; row after reload: **0% / 20–120 ms**; audit log count 18. The already-created Fake Rails transaction remained Awaiting action (not auto-approved). Matches.

### Action 5 — Make the bank approve the held payment
- Tried **Path 1 (Admin portal)**: `/sandbox/fake-rails` → **Transactions** tab. Row PA-MXZBEUZI-51553A… was **Awaiting Action**. Row actions menu items: Inspect, **Approve**, Reject, Approve mismatch, Approve late, Force decline, Cancel.
- Clicked **Approve**. Modal title **Run Fake Rails transaction action**; subtitle **APPROVE · 01a2a003-7b84-77f8-8c67-f5a06ff4078f** (Fake Rails transaction id); checklist:
  - Fake Rails transaction scope verified
  - Transaction action impact acknowledged
  - Sandbox-only scope confirmed
  - Hint "Complete all transaction checklist items before continuing"; buttons Cancel, Run action.
- Ticked all three; pressed **Run action**. `POST /api/v1/admin/sandbox/fake-rails/transactions/01a2a003-7b84-77f8-8c67-f5a06ff4078f/action` → **200**. Toast: **"Fake Rails transaction updated"**. The admin table still showed "Awaiting Action" immediately after (stale until reload); after reload it showed **Paid**. Fake Rails portal Transactions row showed **Paid** with **125.0000 LYD**.
- Gateway attempt remained **VERIFYING** before any status check (not SUCCEEDED); no new journal entry yet. Matches intent except status was VERIFYING, not UNKNOWN.

### Action 6 — Ask the bank for the real answer
- Opened `http://127.0.0.1:8083/pay/status?attempt_token=PA-MXZBEUZI-51553AD9F2&reference=PA-MXZBEUZI-51553AD9F2`.
- Result: page text **"Returning from the payment provider / Network error. Please try again. / Try again"**. Console: CSP error connecting to `http://localhost:5103/pay/status?...`. Network trace: page called `GET http://127.0.0.1:8083/api/v1/return/PA-MXZBEUZI-51553AD9F2` → **302 Location: `http://localhost:5103/pay/status?attempt_token=...&reference=...`** → browser attempted `http://localhost:5103/...` (dead/blocked). Direct return check confirmed 302 to localhost:5103; `/api/v1/pay/status` is 404.
- **Mismatch / blocker:** the prototype's workaround ("replace localhost:5103 with 127.0.0.1:8083 and open the status URL directly") does **not** fix it in this deployment: opening 127.0.0.1:8083/pay/status still calls `/api/v1/return/<ref>` which redirects back to localhost:5103, so the page never shows Payment Complete or a receipt.
- Despite the status page staying on Network error, the attempt changed to **SUCCEEDED** at 23:13:15Z and a journal entry appeared (likely the return request and/or background poll resolved it once the bank was PAID). `GET /logs/...` now showed `status:"SUCCEEDED"`, `providerReference: FK-EDFALI-...`, no canonicalError.
- Admin Sandbox Journal Entries `/sandbox/mirror/finance/journal-entries`: row 1 new entry **01a2a007-cbbc-7080-af4…**, Reference type Payment Attempt, Reference **01a2a003-7b68-7618-811…**, memo "Platform-held confirmation with gateway fee accrual", **5 lines**, debit **126.500 LYD**, credit **126.500 LYD**, **Balanced**, posted 01:13:15 AM.
  - T-account drawer: GATEWAY_CLEARING debit **125.000**; GATEWAY_FEE_EXPENSE debit **1.500**; MERCHANT_WALLET credit **121.250**; PLATFORM_INCOME credit **3.750**; GATEWAY_FEE_ACCRUAL credit **1.500**; totals **126.500 / 126.500**.
  - **Mismatch in UAT wording:** prototype says "125.0000 to the shop + 1.5000 fee"; actual lines credit the merchant wallet **121.250** (after 3.750 platform commission), PLATFORM_INCOME 3.750, GATEWAY_FEE_ACCRUAL 1.500. Totals still match (5 lines, 126.500 debit = credit), but the narrative "125.0000 to the shop" is inaccurate.
- Opening the public link again still showed the fresh payment form (Choose Payment Method), not Payment Complete; the status page is the intended receipt view and it was broken. **Action 6's visible Payment Complete screen failed.**

### Action 7 — Repeat the exact same confirm request
- Sent the exact same `POST .../logs/01a2a003-7b68-7618-8118-f84379df8400/confirm` with body `{"otp":"1234","idempotencyKey":"l5-uat-case-a-confirm-20261223-1"}`.
- Response in **40 ms**: `HTTP 200 {"attemptId":"01a2a003-7b68-7618-8118-f84379df8400","status":"SUCCEEDED"}` — same attempt id, same status.
- Logs updatedAt stayed 23:13:15.214Z (no new attempt). Admin Sandbox Transactions list remained 3 records total, one for our reference; link detail for `sbx_a9aQKqXJQnu3AS4O` showed **uses 1/1000000** (fresh before, still 1); Sandbox Journal Entries remained 10 total with **one** entry for attempt 01a2a003-7b68-..., still **5 lines / 126.500 debit = 126.500 credit / Balanced**. No second entry, attempt, or receipt. Matches.

### Case A completion verdict
- **Not fully completed as written.** Blocked/mismatched on Goal 1: Action 2 never produced UNKNOWN/canonicalError `MISSING_REQUIRED_OUTPUT: status, provider_reference`; the attempt stayed VERIFYING (despite SUBMIT step HTTP 504 UNKNOWN in the step log) until it was resolved SUCCEEDED after bank approval. Action 6's public status page is broken by the localhost:5103 redirect/CSP and never showed Payment Complete; resolution/ledger posting happened anyway. Actions 3 (no premature charge), 4 (healthy restore), 5 (approve), 7 (idempotent repeat) worked; Action 1 log confirmed AWAITING_CUSTOMER but the payer page did not show the Enter Verification Code screen after API initiate.

---

# Case B — the confidential file

## B0 — Make the owning merchant's sign-in usable
- Merchant portal `/login` → **Forgot password?** → `/forgot-password` (fields Email*, button **Send reset code**).
- Entered `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`; pressed Send reset code. Page moved to `/reset-password?email=...` with **Email***, **Verification Code***, **New password*** ("At least 10 characters"), **Confirm Password***, button **Reset password**.
- Opened Maildev `http://127.0.0.1:1080/` (local mail sink). It lists many older test emails too.
- **First attempt failed:** I used the newest reset email visible at that moment and got generic **"unexpected error occurred"** and `POST /api/v1/merchant/auth/password/reset` → **401** (probably a stale/older code because the freshly requested email had not arrived when I read Maildev). No specific "code expired/wrong" message. Second attempt waited for a reset email timestamp newer than my request; then reset succeeded: `POST .../password/reset` → **200 `{"reset":true,"loginRequired":true}`** → `/login`.
- Signed in with the email and the new private password (kept only in memory) → `POST /api/v1/merchant/auth/login` → **200 `{"mfaRequired":true,"challengeId":"...","deliveryChannels":["EMAIL"],"destinationMasked":{"email":"za***@synthv1.ly"}}`**.
- Verification screen appeared ("Enter the six-digit code sent to your email.", Verification Code*, button **Verify**, Resend Code). Waited for the new Maildev **"Your sign-in code"** email and entered its 6-digit code → `POST /api/v1/merchant/auth/mfa/verify` → **200**, lands `/portal/dashboard`.
- Signed in as `zainab.al.ghariani.foodstuffs.misrata.6.admin`, role **MERCHANT_ADMIN**, header shows email/username; **does not visibly show trade name "Zainab Al-Ghariani Foodstuffs - Misrata"** in the header (only the email/account name). No Sandbox menu in this account, consistent with Live merchant owner.

## B1 — See the confidential file as the authorised reviewer
- Admin `dev-admin@payment-gateway.local` → **GOVERNANCE → AML Cases** (`http://127.0.0.1:8080/aml/cases`).
- Header: **AML Cases**, badge **AML-CONFIDENTIAL**, subtitle "Investigate, disposition, and escalate AML cases under restricted compliance access." Warning: **"AML-CONFIDENTIAL · This queue is restricted to Compliance, MLRO and authorised AML reviewers. Never disclose case details to the merchant or payer."**
- Health tiles: Critical 0, High **133**, Medium 0, Low 0, SLA overdue 5, "5 Open cases · 0 Frozen · 2 Escalated STR"; default filter `Status: OPEN, IN REVIEW, PENDING CHECKER` → **5 records** (prototype says about 133 cases; UI defaults to 5 open records while total high=133). Columns: Case, Subject, Severity, Status, Rule, Amount, SLA due, Reviewer, Review.
- Scanned queue (did not use search). Row 1:
  - **AML-00021565** / PAYMENT_ATTEMPT / **زينب الغرياني للمواد الغذائية - مصراتة** / **PA-MXVMDH1X-9D1A69552A** / severity **High** / status **In Review** / rule **AML-SINGLE-LARGE-SYNTHV1** + "Single large transaction" / **19,530.000 LYD** / SLA **Overdue** / reviewer `compliance.10@synthv1.pg.internal` / **Review**.
  - **Minor mismatch:** prototype writes status/severity as raw enum `IN_REVIEW` / `HIGH`; UI renders title case **In Review** / **High**; amount "19,530.000 LYD" vs prototype "19,530.00 LYD".
- Clicked **Review** on the row → browser triggered `GET http://127.0.0.1:8080/api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` → **HTTP 500** `{"code":"SERVER_ERROR","message":"Internal server error","reference":"8a82a5138d938c7b14bd28a21a258f25"}`; toast **"Internal server error"**; no details drawer opened. **Known blocker confirmed** (prototype says detail returns 500; fixes in Phase 4). The queue row itself proves authorised visibility.

## B2 — Try to see it as the wrong-role staff member
- Separate browser context signed in as `uat.operator@pg.dev` (role **OPERATOR**, user `uat.operator`, MFA off). Landed `/dashboard`.
- Left nav sections: OVERVIEW, REPORTING, ONBOARDING, OPERATIONS, LEARNING. **No AML items** and no Governance/AML section at all (prototype said "Governance section has no AML links"; actual operator has no Governance section). Operator dashboard's Open Action Queues sub-label does mention aggregate "7 AML cases" count, but no links/rows/details.
- Typed `http://127.0.0.1:8080/aml/cases` directly → redirected to **`http://127.0.0.1:8080/dashboard`**, toast **"you are not allowed to access this resource"**. **Zero console errors / zero failed HTTP requests** on the route.
- With the operator session (token read from localStorage in memory only, never persisted), called:
  - `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` → **403** `{"code":"EDGE_AUTHORITY_DENIED","message":"The supplied administrative session does not carry the required authority","details":{"required":["COMPLIANCE","MLRO","aml:read","aml:write"]}}`
  - `GET /api/v1/admin/aml/cases` → **403** same body
  - `GET /api/v1/admin/aml/rules` → **403** same body
  - `GET /api/v1/admin/operator-cases/10be6c18-d37b-747e-8889-000000021565` → **404** `{"code":"OPERATOR_CASE_NOT_FOUND","message":"The operator case does not exist","reference":"11788a951f5b01c6af685a895f8138bd"}`.
- Matches the three refusals (menu, direct route, API) plus operator-cases 404.

## B3 — Look as the merchant it concerns
- Signed in as the owning merchant (same B0 reset + email code flow, done in-memory) → `/portal/payments` (**Commerce → Payments**).
- Payments page: **57 records** (this merchant's own). Target row is #7:
  - Reference **PA-MXVMDH1X-9D1A69…** (truncated in UI), rail mpgs, provider Emulated · Fake Rails / Emulator / Live plane, **Status: Created**, amount **19,530.000 LYD**, commission **585.900 LYD**, net **18,944.100 LYD**, customer **094****863**, application `10be6c18-d37b-…`, created 2026-12-20T09:04:18.837Z, confirmed —.
  - **Mismatch vs prototype:** the row/UI never displays `AML_HOLD` or a substatus; status shows only "Created". Row HTML contains no AML/confidential fields. Clicking the row does nothing (no drawer). Searching the exact reference **PA-MXVMDH1X-9D1A69552A** filtered the table to that single row, still showing "Created" and no AML_HOLD label.
  - The API response that fed the page (`GET /api/v1/merchant/payments?page=1&pageSize=200&sortKey=createdAt&sortDirection=desc`, 200) did contain the expected row with `"status":"CREATED","substatus":"AML_HOLD"` and `"customerLabel":"094****863"`. Its keys: id, createdAt, updatedAt, reference, linkId, applicationId, merchantId, railId, routeId, env, mode, subMode, status, substatus, gatewayReference, providerReference, networkReference, providerSource, providerEnvironment, requestedAmount, surchargeAmount, totalChargedAmount, settledAmount, platformCommissionAmount, netMerchantAmount, feeBearer, settlementTarget, currency, expiresAt, terminalAt, railCode, amount, commission, net, customerLabel, confirmedAt. **No case reference, triggerReason, reviewerNotes, severity inputs or confidential flag** in the response.
- With the merchant session token (read from localStorage in memory only; never persisted), called:
  - `GET http://127.0.0.1:8080/api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` → **401** `{"code":"AUTH_INVALID","message":"The administrative session is invalid or expired"}`
  - `GET http://127.0.0.1:8082/api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` → **404** `{"code":"NOT_FOUND","message":"No route matches GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565"}`
- Tried `/portal/reports` to check merchant report catalogue: redirected to `/portal/dashboard` with toast **"you are not allowed to access this resource"**; no Reports menu in this merchant's sidebar. Could not inspect the report catalogue through the UI (recorded as a gap).

## B4 — Confirm the same record behind two different views
- Re-opened Admin → AML Cases as `dev-admin@payment-gateway.local`. Same row still present: **AML-00021565**, subject Arabic name, PAYMENT_ATTEMPT **PA-MXVMDH1X-9D1A69552A**, High, In Review, AML-SINGLE-LARGE-SYNTHV1, **19,530.000 LYD**, Overdue, reviewer compliance.10@synthv1.pg.internal.
- Clicked **Review** again → `GET /api/v1/admin/aml/cases/10be6c18-d37b-747e-8889-000000021565` → **500** `SERVER_ERROR` / toast "Internal server error". The reviewer UI cannot open the detail to display `confidential: true`, `trigger_reason` or `reviewer_notes`; this is the known blocker.
- I did not perform the optional database query (no database access and isolation rules forbid DB inspection). From the two screens + merchant API response: reviewer list proves confidential case existence/badge; merchant response has none of the confidential fields. B4 is therefore complete at the list/merchant view level, **blocked for the detail-field comparison** (`confidential`, `trigger_reason`, `reviewer_notes`) by the 500.

### Case B completion verdict
- **B0, B1 (queue visibility), B2, B3, and B4 list/merchant comparison completed.** Known blockers/mismatches: AML case detail opens HTTP 500 (blocks drawer/B4 confidential detail fields); merchant UI does not show substatus AML_HOLD (only API does); prototype says merchant sees name "Zainab Al-Ghariani Foodstuffs - Misrata" but portal login/header displays only the account email/username; merchant reports route denied so report-template exclusion could not be checked in UI; first password-reset attempt failed with generic "unexpected error occurred" (401) when the new email hadn't arrived yet.

---

# Consolidation: guesses, unknown words, mismatches, searches

## Guesses and screen searches
- Assumed admin "Sandbox & Fake Rails" menu; actual uppercase group SANDBOX & FAKE RAILS with Sandbox Merchants; found Seed demo workspace via row actions (aria "Row actions").
- Guessed which Sandbox merchant to seed. Seeded first row (0192f6a0), then saw dev-merchant's portal still showed older 2-use link. Guessed dev-merchant maps to 01a292ae; seeded that too; link did not refresh. Used prototype's Admin → Sandbox Merchants → Payment links alternative to get fresh 0-use link `sbx_a9aQKqXJQnu3AS4O`.
- Searched for the "Sandbox Checkout Links" menu item under SANDBOX STUDIO (TESTING & TRAINING); found it.
- Guessed payer page would show Enter Verification Code after API initiate; it did not; stayed on method selection.
- Looked for row-click behavior on Fake Rails Scenarios; found **Edit scenario** button instead.
- Tried to find the "125.0000" link by title; UI truncates/scales to "125.000 LYD".
- Searched merchant payments table by exact reference after scanning; search filtered from 57 to 1 row. Clicked row (nothing opened) to look for a detail/substatus view.
- Looked for merchant Reports route; denied/redirected.
- Did not type the AML case reference into the AML search (per UAT instruction); scanned the 5-row default queue.
- For password reset: first read Maildev too early (old code); learned to wait for a new timestamp.

## Unknown/confusing words met and learned
- **Attempt / Payment attempt**, **Attempt reference (PA-…)**, **sbx_ link key**, **initiate step status vs attempt status**, **AWAITING_CUSTOMER**, **VERIFYING**, **UNKNOWN**, **SUCCEEDED**, **FAILED**, **idempotency key**, **canonicalError**, **MISSING_REQUIRED_OUTPUT**, **provider reference** (FK-EDFALI-…), **Fake Rails transaction**, **AWAITING_ACTION**, **substatus**, **AML_HOLD**, **confidential AML / AML-CONFIDENTIAL**, **do-not-tip-off rule**, **maker/checker**, **Sandbox Live Mirror**, **Sandbox plane / Live plane / Emulator badge**, **OTP_PULL / OTP pull**, **T-account / journal entry / journal lines / GATEWAY_FEE_ACCRUAL / PLATFORM_INCOME / GATEWAY_CLEARING**.
- Confusing UI: "Unclassified provider" and "Allow Fake Rails: No" on Sandbox overview while Fake Rails works; a Sandbox transaction row's provider badge says "Live plane"; test helper "dpay — Fake Rails Secret & Account Balance Inspector" is always on the payer page.

## Mismatches between UAT text and real app (summary)
1. Prototype renders literal `[object Object]` on Case A between A1 and A2.
2. Data Lab is not built (both cases say so honestly; no runnable action).
3. Admin merchant list shows generic "Sandbox Merchant 0192f6a0"/"01a292ae", not "Sandbox Store & Employee Training" (that is the application name).
4. Seeding demo workspace on dev-merchant's admin merchant (01a292ae) returned 201/toast but did not refresh its existing 2-use 125 link; seeding 0192f6a0 created fresh 0-use links on another merchant. Used admin alternative link.
5. Overview totals (2 merchants, 2 wallets, 2 apps, 6 links) differ from prototype's "1 wallet, 1 application, 3 links" because that is per-merchant detail; first seed's toast not observed (timing), second seed confirmed "Sandbox demo workspace ready"; no one-time Test token notice observed.
6. Checkout amount displays 125.000 LYD not 125.0000; merchant name on payer page is "Sandbox Merchant 0192f6a0"; 20 rails + test assistant visible.
7. Fake Rails row click didn't open drawer; used "Edit scenario" button. Table row stayed stale (0%) after closing drawer until reload; preset persisted.
8. Initiate response has "status":"SUCCEEDED" (prototype warns this is initiate step result); actual attempt log AWAITING_CUSTOMER (matches warning). Payer page did not show Enter Verification Code after API initiate.
9. **Biggest mismatch:** confirm timeout produced HTTP 200 **VERIFYING** with no canonicalError (not UNKNOWN / MISSING_REQUIRED_OUTPUT). Step log shows SUBMIT 504 UNKNOWN, but attempt remained VERIFYING and later auto-resolved SUCCEEDED after bank Paid; public attempt log never showed UNKNOWN or canonicalError.
10. Admin status page `/pay/status?...` shows "Returning from the payment provider / Network error" because `/api/v1/return/<ref>` 302s to dead `http://localhost:5103`; prototype's workaround of replacing host and opening status URL directly still fails (loop to localhost:5103). Payment Complete/receipt screen never observed. Yet attempt became SUCCEEDED and journal posted.
11. Journal lines: totals 5 lines/126.500 balanced match, but credits are MERCHANT_WALLET 121.250 + PLATFORM_INCOME 3.750 + GATEWAY_FEE_ACCRUAL 1.500 (not "125.0000 to the shop + 1.5000 fee").
12. Action 5 admin table row stale after "Fake Rails transaction updated" until reload; then Paid; Fake Rails portal shows Paid 125.0000.
13. Case B: AML queue default shows 5 open records (133 High total), status/severity title case ("In Review"/"High") not `IN_REVIEW`/`HIGH`; amount 19,530.000.
14. AML Review click → 500 SERVER_ERROR (matches known blocker).
15. Operator nav has no Governance section at all (not just no AML links); direct /aml/cases redirects to /dashboard with toast "you are not allowed to access this resource"; zero page errors; API 403/404 exactly match.
16. Merchant payments UI shows only "Created", no AML_HOLD substatus anywhere; API returns substatus AML_HOLD; no case/trigger/reviewer/confidential fields; row click no-op; exact search works. Merchant Reports route denied.
17. Merchant reset first attempt failed with generic "unexpected error occurred" (401) using old Maildev code; retry waiting for fresh email succeeded. Portal header shows account email, not trade name.

## Teach-back answers (in my own words, from what I did)

### Case A
1. **Confirm times out after bank may have taken money — what status, and why not failed/succeeded?** The gateway records **UNKNOWN**. "Failed" would be a lie that could make someone retry and charge twice if the bank actually took the money; "succeeded" would claim money was captured and booked without verified proof from the bank. UNKNOWN honestly means "we do not know whether money moved", and the gateway does not blindly retry.
2. **How does UNKNOWN go to SUCCEEDED in Case A, and which system is trusted?** The gateway asks the bank again through an inquiry (status page / "Check status now" / return inquiry) after the bank has approved. The trusted source is the **bank/provider** (Fake Rails on this test server) returning its real PAID/verified answer; the gateway only then records SUCCEEDED and posts the single balanced journal entry. (In my live run the attempt stayed VERIFYING rather than UNKNOWN, then resolved SUCCEEDED after the bank transaction was PAID; the status-page display itself was broken.)
3. **Repeating the exact same confirm request after success — what stays the same, what proves no double charge?** The same URL, body, OTP and **exact same idempotency key** return HTTP 200 with the **same attemptId** and SUCCEEDED. What must stay the same: same attempt id, **1 payment attempt on the link, 1 journal entry, 5 journal lines, debits = credits = 126.5000 LYD**, no second receipt/charge. The proof is the replayed original answer with unchanged attempt/entry/line counts (and same provider transaction), not a new attempt.
4. **What evidence shows "nobody paid yet" while UNKNOWN?** The attempt log shows UNKNOWN with canonicalError (e.g. MISSING_REQUIRED_OUTPUT: status, provider_reference); the payer page is not Payment Complete; in Fake Rails the transaction is **AWAITING_ACTION** holding **125.0000 LYD** (not PAID); the Sandbox books show **0 journal entries** for the attempt / no ledger entry. (Live run: attempt was VERIFYING not UNKNOWN, but Fake Rails still held 125.0000 LYD Awaiting action and there were zero journal entries, so no payment/settlement was booked.)
5. **Two preparation ways for Case A and the single shared "you are ready" check?** **By hand** (A1 Seed Sandbox demo workspace in admin Sandbox Merchants; A2 copy/open a 125.0000 LYD sbx_ link; A3 in Fake Rails Scenarios set Edfali timeout-on-confirm) and **Data Lab (quick)** (future one-click "Prepare timeout-on-confirm Sandbox payment" — currently **not working yet, built in Phase 4**, 0/27 live actions). Shared ready check: (a) Fake Rails Edfali shows **Failure chance 100% with Timeout hang above step TTL weight 100** (timeout_on_confirm preset), and (b) opening the fresh sbx_ link on Checkout shows the **Sandbox merchant, 125.0000 LYD, test-mode badge, and Edfali visible**.
6. **What could make UNKNOWN never resolve even after Check status now, and what should they check?** The bank may still not have actually approved (Fake Rails transaction still AWAITING_ACTION/PENDING rather than PAID); the Edfali timeout preset may still be active/100% failure instead of Healthy baseline 0%; the ~10 s inquiry cooldown may not have elapsed or checks are being hammered; wrong reference/link/plane; the status page/return is failing (e.g. dead localhost:5103 redirect); or the admin inquiry endpoint 404s for Sandbox attempts. Check: Fake Rails transaction status **PAID** with **settled 125.0000 LYD**, Edfali scenario back to **0% Healthy baseline**, wait out the ~10 s cooldown and press Check status now once more, use the correct Sandbox reference and payer status URL/worker, and read the attempt log and ledger counts. If the bank is PAID and the attempt still does not move, report it.

### Case B
1. **Which roles/authorities may read confidential AML cases, and which test account is the wrong role and why?** Authorised readers are **COMPLIANCE**, **MLRO**, and authorised AML reviewers with AML authorities (`aml:read`, `aml:write`, and `aml.read_confidential` for confidential content); the edge refusal names required `["COMPLIANCE","MLRO","aml:read","aml:write"]`. The wrong-role account is **`uat.operator@pg.dev`**, role **OPERATOR**, ACTIVE, MFA off, with 8 non-AML authorities and no `aml:*` / `aml.read_confidential` — routine payment operations must not see confidential AML files. Never substitute `dev-admin`, `dev-checker` or a super-admin for the operator because they carry wildcard `*` and `aml.read_confidential`, so they would legitimately see it.
2. **What three independent refusals happen when OPERATOR tries to see the case?** (1) **Menu:** no AML items/AML section in the left nav (actual operator nav has no Governance section at all). (2) **Direct route:** typing `/aml/cases` lands on **Dashboard** (toast "you are not allowed to access this resource", zero page errors). (3) **API:** all AML endpoints return **HTTP 403 EDGE_AUTHORITY_DENIED** with required COMPLIANCE/MLRO/aml:read/aml:write (including the specific case, list, and rules), while the ordinary `operator-cases` endpoint returns **404 OPERATOR_CASE_NOT_FOUND** so the ticket API cannot reveal it either.
3. **What can the owning merchant see, and what stays hidden?** The merchant sees its own normal payment row: reference **PA-MXVMDH1X-9D1A69552A**, status **CREATED** (UI shows "Created"), amount **19,530.000 LYD**, commission 585.900, net 18,944.100, customer **094****863**, rail mpgs, its application id, created date, and from the API the substatus **AML_HOLD** (the UI did not render AML_HOLD, only "Created"). Hidden: the confidential AML case itself (case reference AML-00021565), subject/case details, trigger rule AML-SINGLE-LARGE-SYNTHV1, reviewer notes, triggerReason, severity/confidential flag, and the admin API — with the merchant token the admin edge answers **401 AUTH_INVALID** and the merchant edge answers **404**; confidential AML report templates are excluded from merchant reports (not reachable in this portal).
4. **Why is it important not to tell the merchant "you are under AML investigation", and what is the rule's name?** Because telling a suspect they are reported is **tipping off**: they could destroy evidence, move funds, or evade investigation, and confidentiality law/controls forbid disclosing suspicious-activity reports. The rule is the **do-not-tip-off rule** (tipping-off guard), embodied by the red confidential room and the one-way mirror that shows the merchant only its own ordinary payment row.
5. **Where does an authorised reviewer see the case, and what blocker exists today?** In the **Admin portal → Governance → AML Cases** (`/aml/cases`) queue: page header AML Cases with the **AML-CONFIDENTIAL** badge and restricted warning, and the row **AML-00021565** (subject Arabic name, PAYMENT_ATTEMPT PA-MXVMDH1X-9D1A69552A, severity High, status In Review, rule AML-SINGLE-LARGE-SYNTHV1, 19,530.000 LYD, SLA Overdue, reviewer, Review button). Known blocker: clicking Review calls `GET /api/v1/admin/aml/cases/10be6c18-...` which returns **HTTP 500** ("Internal server error", toast) and the details drawer does not open, so confidential evidence/trigger_reason/reviewer_notes cannot be viewed from the UI. Also the queue's search by case reference returns 0 rows (known defect) — scan/clear filters to find it.
6. **Two preparation ways for Case B and the shared "you are ready" check?** **By hand** (three viewpoints: B0 reset the owning merchant's password using the real Forgot password + Maildev code + email sign-in code; B1 sign in as `dev-admin@payment-gateway.local`; B2 sign in as `uat.operator@pg.dev` in a separate profile; B3 sign in as the owning merchant and check its payment row; B4 compare the reviewer row and merchant view; the DB query is optional only if you have read access) and **Data Lab (quick)** (future read-only action "Find one confidential AML case and record who must not see it" — currently **not working yet, built in Phase 4**, no confidential-AML action at all). Shared ready check (all three visibly true): (a) as `dev-admin@payment-gateway.local`, AML Cases shows the AML-CONFIDENTIAL banner and the AML-00021565 row (IN_REVIEW, HIGH, AML-SINGLE-LARGE-SYNTHV1, 19,530.00 LYD); (b) as `uat.operator@pg.dev`, no AML menu, `/aml/cases` lands on Dashboard, AML API answers **403**, and the operator-cases call answers **404**; (c) as the owning merchant, payment PA-MXVMDH1X-9D1A69552A shows status CREATED and substatus AML_HOLD with **no confidential case data**.
