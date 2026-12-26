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
