# Screen 02 — Case A preparation and ready check (`/case-a`)

**Wall caption:** `the gap between gateway and bank`
**Red tag:** “The bank did not answer. Did the buyer pay?”
**H1:** `Case A — The bank goes quiet`
**Lead:** `A payment whose confirm call times out must not pretend it failed or succeeded. The gateway records UNKNOWN, asks the bank again later, and proves that repeating the exact request cannot charge twice.`

## What you will prove (surface)

> A payment whose confirm call times out becomes **UNKNOWN** — nobody pretends it failed or succeeded. After the bank approves the transaction, an honest inquiry resolves it to **SUCCEEDED** and posts one balanced journal entry. Repeating the exact same confirm request returns the original answer and never creates a second attempt, entry or charge.

**Walked example (your run will have its own ids):** link key `sbx_KG4YmKILT2qFVzCW` for 125.0000 LYD; attempt `01a29f55-9389-745d-b27e-57de0b578f0f`, reference `PA-MXZ4MKXE-6F84012524`; rail and gateway `edfali` (Edfali, collection mode `OTP_PULL`, default OTP `1234`, Sandbox emulated provider); Fake Rails transaction `01a29f55-9429-775c-ac25-eceabd9060d6`, provider reference `FK-EDFALI-1797969515561-72c58666`. Never copy these literals as your own values; read your own from the screens.

## Prediction — Name the missing part before you act

Card heading: **Name the missing part before you act**
Question: `What is missing between gateway and bank when the bank stops answering?`
Radio options (exact):
- `A — A faster automatic retry of the same confirm call.`
- `B — An UNKNOWN lamp plus a way to ask the bank again later, and a latch that makes a repeated request harmless.`
- `C — A message to the buyer that the payment failed.`
Button: `Show answer`
Revealed answer (exact): `B. A timeout is not a refusal: the bank may already have taken the money. So the payment gateway records UNKNOWN, never retries a money step by itself, asks the bank later through an inquiry, and keeps the same request name so a repeat cannot charge twice.`
Note: `Prediction only; nothing is recorded as a product result.`

## You will need

- One fresh, payable Sandbox link for `125.0000 LYD`.
- Admin portal account `dev-admin@payment-gateway.local` (role COMPLIANCE; wildcard authority including sandbox access). Password handed privately.
- Merchant portal account `dev-merchant@payment-gateway.local` (role MERCHANT_ADMIN; Sandbox workspace owner). Password handed privately.
- Fake Rails portal account `tester_admin`. Password handed privately.
- Never write a password, token or one-time test token into a note, file or screenshot.

## Get ready — two ways, one check

Switch control: two `<button type="button">` controls `By hand` (opens first) · `Data Lab (quick)` — both buttons stay visible, the selected branch is the one visible (shared control markup in `screens/00`). Both end at the same **You are ready when** block below.

### By hand (opens first)

**Preparation A1 — Make a fresh Sandbox workspace and fresh 125.0000 LYD link (Recipe R1, written once in `data/recipes.md`)**

- **Where:** Merchant portal `http://127.0.0.1:8085/` (alias `:8082`), signed in as `dev-merchant@payment-gateway.local` (sign-in fields **Email**, **Password**, button **Login**; no email code for this dev account). Menu **Sandbox Studio (Testing & Training) → Sandbox Overview & Seeder**; direct link `http://127.0.0.1:8085/portal/sandbox/overview`.
- **Do:** press **Reset my sandbox data**, read and confirm the dialog **Reset my sandbox data?** (body `This deletes your sandbox wallets, applications, links, payments and Fake Rails test accounts. Sandbox journal entries and GL history are retained; Live data is never touched.`) with **Reset**. Then press **Seed demo workspace**.
- **Enter:** nothing (the reset dialog is a confirmation, not a typed value).
- **See:** after reset, alert **Sandbox data reset** and counts 0 wallets, 0 applications, 0 payment links, 0 payments, `0.000 LYD`, 0 active test tokens (journal history and Fake Rails accounts remain). After seed: alerts **Sandbox demo workspace is ready** and **Test token (shown once): ‹pg_test_ value›**. Dismiss the token notice without copying it; this walkthrough never needs it. Counts: 1 wallet, 1 application, 3 payment links, 0 payments, available `500.000 LYD`, 1 active test token.
- **Meaning:** only the Sandbox practice workspace is cleared and recreated; Live rows are untouched. Reset first is required because **Seed demo workspace** is idempotent and leaves old links in place on a used workspace.
- **If not:** missing **Reset my sandbox data** or **Seed demo workspace** → the signed-in account is wrong or `sandboxEnabled` is false in `runtime-config.js`; sign in as `dev-merchant@payment-gateway.local`, reload. Reset/seed error → admin check `GET http://127.0.0.1:8080/api/v1/admin/sandbox/overview` returns 200 with `plane: "SANDBOX"`; if not, the Sandbox core is blocked. Counts still 0 links after seed → sign out and back in, retry once. Do not use **Create link** on `/portal/sandbox/links` for this walkthrough: it currently answers `403 APP_SCOPE_VIOLATION` (recorded; not a preparation path).

**Preparation A2 — Open the fresh 125.0000 LYD Sandbox link (Recipe R2)**

- **Where:** Merchant portal → **Sandbox Studio (Testing & Training) → Sandbox Checkout Links** (`/portal/sandbox/links`), signed in as `dev-merchant@payment-gateway.local`. Public payer page: `http://127.0.0.1:8083/pay/<key>`.
- **Do:** find the row whose amount is `125.000 LYD` (title contains `125.000`) and whose **Payments** count is `0`; copy its `sbx_…` key (or use its `Open checkout` then replace the host with `127.0.0.1:8083` if it opens another origin); open `http://127.0.0.1:8083/pay/<key>`.
- **Enter:** nothing.
- **See:** the page shows the Sandbox merchant's trade name (for example `Sandbox Merchant 01a292ae` — read the exact name shown), the provider badges `Emulated · Fake Rails`, `Emulator`, `Sandbox plane`, the notice `Test mode — no real money will be charged` with `This is a test payment. No real money will be charged.`, **Amount Charged** `125.000 LYD` (API value `125.0000`), and **Edfali** among the visible rails. Reserve this link; do not pay it yet.
- **Meaning:** gives you the public pay counter used by the case, tied to the practice plane.
- **If not:** no links → run Preparation A1 again. Blank page or wrong port → use `http://127.0.0.1:8083/` (public) or `http://127.0.0.1:8086/` (LAN); `5101–5104` are dead. **Edfali** missing → inspect **Gateways → Routes**; the rail's route is unhealthy or hidden.

**Preparation A3 — Make Edfali time out on confirm (Recipe R3)**

- **Where:** Fake Rails portal `https://127.0.0.1:8447/` (note **https**; accept the internal test certificate). Sign in with **Username** `tester_admin`, **Password** ‹handed›, button **Sign in**. Menu **Behaviour → Scenarios & chaos**; direct link `https://127.0.0.1:8447/scenarios`.
- **Do:** in the **Rail scenarios** table find the **Edfali** row and press its **Edit scenario** button (clicking the row does nothing). In the drawer **Scenario editor**, under **Rail presets**, press **Timeout on confirm**. Press **Close**; reload the page.
- **Enter:** nothing.
- **See:** toast **Preset applied: Timeout on confirm**. The drawer shows **Overall failure chance: 100%**, latency min 40 / max 250 ms, phase weights `INITIATE (start request) 0 / SUBMIT (money-moving confirm) 100 / VERIFY (status check) 0 / WEBHOOK (provider callback) 0 / REFUND (money back) 0`, failure mode **Timeout hang above step TTL** weight `100`. After reload the Edfali row reads `100%`, `Faults possible`, `40–250 ms`; top summary `Rails with scripted failures 1`. Do not use the **Global presets** row at the top; it changes every rail.
- **Meaning:** the pretend bank takes the confirm request and never answers within the step timeout — a dead network with no real money.
- **If not:** sign-in fails → use `https` and accept the certificate. Preset or drawer missing → stale page or older deployment; fallback API with your admin session: `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm` body `{}`. An Admin **Chaos** tab showing only Healthy/Flaky/Outage is a known limit; use this portal or the API.

### Data Lab (quick) — one click away

Action page: `/data-lab/actions/prepare-case-a`, titled **Prepare timeout-on-confirm Sandbox payment**. Banner: `Preparation only — Data Lab never performs the behaviour under test.`

Exact page copy: see `screens/08-data-lab.md`. What the tester does here:

- **Where:** UAT Studio → **Data Lab** → **Prepare timeout-on-confirm Sandbox payment** (`/data-lab/actions/prepare-case-a`).
- **Do:** press **Preflight** and wait until all five checks are green (`Preflight passed — ready to run.`). Then type the exact phrase `PREPARE CASE A` in **Confirmation phrase** and press **Run**.
- **Enter:** the exact phrase `PREPARE CASE A` in **Confirmation phrase** (Preflight is required on the action page before Run enables). Amount is fixed at `125.0000 LYD`; rail fixed at `Edfali`; plan fixed at `Sandbox`; nothing else is entered.
- **See:** before Run, this preparation screen lists the three steps under **What Run will do:**. After Run succeeds, a result card lists the fresh `sbx_…` link key, checkout URL `http://127.0.0.1:8083/pay/<key>`, amount `125.0000 LYD`, rail `edfali`, plane `Sandbox`, scenario `timeout_on_confirm active (overallFailureChancePercent 100, submit fail weight 100, TIMEOUT_HANG_ABOVE_STEP_TTL 100)`, workspace `1 wallet, 1 application, 3 payment links, 0 payments`, and the completed list:
  > **Data Lab just did these for you:**
  > 1. Reset the fixed Sandbox lab merchant workspace and seeded a fresh 125.0000 LYD payment link.
  > 2. Applied `timeout_on_confirm` to `edfali` on the Sandbox plane.
  > 3. Returned the link key and rail so the shared ready check can prove both facts.
- **Meaning:** replaces the three preparation actions above with one server-side preparation action; it never starts, confirms or approves the payment under test — you still do every behaviour step by hand.
- **If not:** action says `Not available` or an error → read the exact reason line (it names the missing credential or product endpoint) and use **By hand**. Report the action id and reason in Notes. Running it again performs a fresh reset+seed and returns a new link key.

### You are ready when — the same check for both ways

Surface list (both lines must be visibly true):

1. `In the Fake Rails portal, Edfali shows 100% failure with Timeout hang above step TTL weight 100 (preset Timeout on confirm).`
2. `Opening your fresh sbx_ link at http://127.0.0.1:8083/pay/<key> shows the Sandbox merchant, Amount Charged 125.000 LYD (API 125.0000), the test-mode notice, and Edfali among the visible rails.`

Read-only verification card:
- Verifier id: `case-a-ready`
- Field: `Your sbx_ link key` (text input, placeholder `sbx_…`); for Data Lab results it is pre-filled from the result (never stored in logs).
- Button: `Check now`
- Expected lines shown under the button:
  - `The pay summary says SANDBOX, test mode, 125.0000 LYD, and offers Edfali.`
  - `The Sandbox scenario for Edfali is timeout_on_confirm: failure 100%, SUBMIT 100%, Timeout hang above step TTL 100.`
- On failure: exact red line `Not ready yet — the bank is not quiet, or the link is not a fresh 125.0000 LYD Sandbox link. Read the red items and fix them, then press Check now again.` (followed by the server observed lines).
- On BLOCKED: read the reason; if it says credentials missing, report it — do not substitute a wildcard admin.
- On PASSED: continue to Action 1; the server READ result is the only pass mark on this page.
