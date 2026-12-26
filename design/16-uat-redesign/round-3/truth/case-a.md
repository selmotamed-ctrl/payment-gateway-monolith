# Case A — The bank goes quiet, then answers, then the request is repeated

**What the tester will prove:** a payment whose confirm call times out becomes `UNKNOWN` (nobody pretends it failed or succeeded), is later resolved to `SUCCEEDED` by a verified inquiry after the bank approves the transaction, and repeating the exact same confirm request does not charge twice.

**Walk performed:** 2026-12-22 ~19:58–20:02 UTC (21:58–22:02 EET) on the local test server, Sandbox plane.
- Link `sbx_KG4YmKILT2qFVzCW`, LYD 125.0000 (Sandbox demo workspace).
- Attempt `01a29f55-9389-745d-b27e-57de0b578f0f`, reference `PA-MXZ4MKXE-6F84012524`.
- Rail/gateway `edfali` / `edfali` (Edfali, `OTP_PULL`, default OTP `1234`, Sandbox emulated provider).
- Fake Rails transaction `01a29f55-9429-775c-ac25-eceabd9060d6`, provider reference `FK-EDFALI-1797969515561-72c58666`.
- Screenshot captures: `screenshots/case-b-admin-aml-list.png` and `screenshots/case-b-operator-denied.png` captured; checkout/merchant screenshot capture timed out before saving (browser automation, not product). API/DB/log evidence is quoted inline; screenshots are to be re-captured in Phase 2/5.

## Preparation — two ways

### By hand (opens first)

**You need:** one Sandbox payment link for 125.0000 LYD, a staff admin session with Sandbox authority (**dev-admin@payment-gateway.local**, COMPLIANCE), and the Fake Rails portal account **tester_admin**.

| # | Action block |
|---|---|
| 1 | **Where:** Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local`. Menu **Sandbox & Fake Rails → Sandbox Overview**; direct link `http://127.0.0.1:8080/sandbox/overview`.<br>**Do:** press **Seed demo workspace**; complete any checklist if shown.<br>**Enter:** nothing.<br>**See:** snackbar `Sandbox demo workspace is ready`; counts show 1 wallet, 1 application, 3 payment links; a one-time `Test token (shown once)` toast appears. The links are `sbx_...` keys for 125.0000, 1500.0000 and 25000.0000 LYD.<br>**Meaning:** creates a safe Sandbox workspace (wallet, application, payable links) without touching Live data.<br>**If not:** missing button = missing `sandbox:write` session or the Sandbox core is down; `GET /api/v1/admin/sandbox/overview` must return 200 with `plane: SANDBOX`. |
| 2 | **Where:** Merchant portal `http://127.0.0.1:8085/portal/sandbox/links`, signed in as `dev-merchant@payment-gateway.local`; or Admin portal → **Sandbox & Fake Rails → Sandbox Merchants → merchant → Links**.<br>**Do:** copy the checkout link for the 125.0000 LYD row (title contains `125.000`).<br>**Enter:** nothing.<br>**See:** a key starting `sbx_`; checkout path `/pay/<key>`. In this deployment open it at `http://127.0.0.1:8083/pay/<key>`.<br>**Meaning:** gives the public payer page used in the case.<br>**If not:** no Sandbox menu = `sandboxEnabled` false in `runtime-config.js` or missing `sandbox:read`; no links = repeat action 1. |
| 3 | **Where:** Fake Rails portal `https://127.0.0.1:8447/` (accept the internal certificate), signed in as `tester_admin` (password handed privately, `FAKE_RAILS_ADMIN_PASSWORD`). Menu **Scenarios & chaos** (`/scenarios`).<br>**Do:** select rail **Edfali**; under **Rail presets** press **Timeout on confirm**.<br>**Enter:** nothing.<br>**See:** toast `Preset applied: Timeout on confirm`; Edfali shows **Failure 100%**, latency 40–250 ms, submit failure weight 100 and **Timeout hang above step TTL** weight 100. (Admin portal's **Fake Rails Accounts & Clearing → Chaos** page only exposes Healthy/Flaky/Outage; use the Fake Rails portal or the documented control API `POST /api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm` with an admin session.)<br>**Meaning:** the pretend bank accepts the confirm call and never answers within the step timeout, reproducing a dead network without real money.<br>**If not:** if login fails, open the portal on `https://`, not `http://`, and accept the certificate; if the preset is absent, use the API (see failures below). |

**You are ready when:** Edfali shows 100% failure with **Timeout hang above step TTL**, and you hold an `sbx_` link for 125.0000 LYD.

### Data Lab (quick)

In the redesigned UAT this is one action, **“Prepare timeout-on-confirm Sandbox payment”**:
- Press **Run** (no values; default amount 125.0000 LYD).
- Data Lab just did these for you: (1) seeded/ensured the Sandbox merchant workspace and 125.0000 LYD link; (2) applied `timeout_on_confirm` to `edfali` on the Sandbox plane; (3) returned the link key and rail.
- Same “you are ready” check: opening the link shows merchant name, 125.0000 LYD, a test-mode badge and Edfali as a visible rail (read automatically from `GET /api/v1/pay/<key>` in the new UAT).
- **Old UAT Data Lab today:** broken for all live actions (see `_datalab.md`); this action is a required Phase 4 implementation.

## Walked route — actions

### 1. Start the payment at checkout

| Fact | Content |
|---|---|
| **Where** | Checkout portal `http://127.0.0.1:8083/pay/sbx_KG4YmKILT2qFVzCW` (public, no sign-in). |
| **Do** | Choose **Edfali**, enter a mobile number matching `09XXXXXXXX`, press **Pay Now**; wait for the OTP screen. API equivalent used in this walk: `POST /api/v1/pay/<key>/initiate` with `{"railCode":"edfali","formData":{"customer_mobile":"0912345678","otp":"1234"},"idempotencyKey":"uat-case-a-<unix>"}`. |
| **Enter** | Mobile `0912345678`; OTP `1234` (entered on the OTP screen; the UI sends the mobile first). |
| **See** | Checkout shows **Enter Verification Code**, **Verify & Pay**, masked phone `******5678`, OTP length 4 and an expiry timer. The HTTP 201 initiate response was `{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f","reference":"PA-MXZ4MKXE-6F84012524","status":"SUCCEEDED","clientAction":{"kind":"SHOW_OTP_FORM","otp_length":4,"max_attempts":3,"resend_cooldown_seconds":60,"masked_phone":"******5678",...},"publicOutputs":{"actionType":"SHOW_OTP_FORM"}}`. **Important mismatch:** DB attempt status immediately after was `AWAITING_CUSTOMER`, and `GET /logs/<attemptId>` returns `AWAITING_CUSTOMER`; the initiate response's `status: "SUCCEEDED"` is the INITIATE phase/step outcome, not the attempt status (recorded as a wording/contract bug below). |
| **Meaning** | Guards passed, one attempt exists, the bank received the phone and is waiting for the buyer's OTP; no money moved. |
| **If not** | `PAYMENT_LINK_NOT_AVAILABLE` = link not PENDING/expired; choose/seed another. Edfali missing = route unhealthy/whitelisted; check Admin → Routes health. A blank page = wrong host/port (use `:8083`). |

### 2. Verify the OTP and make the bank go quiet

| Fact | Content |
|---|---|
| **Where** | Checkout OTP screen (same page) / `POST /api/v1/pay/<key>/logs/<attemptId>/confirm`. |
| **Do** | Enter the 4-digit code and press **Verify & Pay**. |
| **Enter** | OTP `1234`; same idempotency key for retries of this OTP intent. In this walk the confirm body was `{"otp":"1234","idempotencyKey":"confirm-case-a-1797969668"}`. |
| **See** | Button shows **Confirming your payment**; after **20 seconds** HTTP 200 returns `{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f","reference":"PA-MXZ4MKXE-6F84012524","status":"UNKNOWN","canonicalError":"MISSING_REQUIRED_OUTPUT: status, provider_reference","clientAction":null}`. The page does not claim **Payment Complete**. |
| **Meaning** | The money-moving call timed out; the gateway must say **UNKNOWN** because the bank may have taken the money, so it cannot safely declare failure or success. |
| **If not** | `FAILED` means the bank returned a definitive decline (check Fake Rails transaction). `WRONG_OTP` = use the OTP shown on the Fake Rails transaction/account (default `1234`). If the page hangs, use the status URL / refresh; the DB status is authoritative. |

**Evidence:** `attempt_step_logs`: `SUBMIT | UNKNOWN | 504 | {"error":"gateway_timeout","message":"Upstream switch did not respond"} | 20:01:28.166+02`; `gateway_wire_logs`: `POST https://127.0.0.1:8447/providers/edfali/v1/confirm -> 504`; Fake Rails transaction became `AWAITING_ACTION` with held amount 125.0000 LYD (expected OTP 1808 for that transaction); DB attempt `UNKNOWN`, `canonical_error = MISSING_REQUIRED_OUTPUT: status, provider_reference`, provider_reference `FK-EDFALI-1797969515561-72c58666`.

### 3. Prove nobody has been charged yet (read-only)

| Fact | Content |
|---|---|
| **Where** | Admin portal → **Transactions** (`/transactions?open=<attemptId>`) as `dev-admin@payment-gateway.local`; or Admin → **Sandbox Live Mirror → Sandbox Transactions** (`/sandbox/mirror/transactions`); Fake Rails portal → **Transactions** (`/transactions`). |
| **Do** | Search/inspect reference `PA-MXZ4MKXE-6F84012524`; open the Fake Rails transaction row. Read-only DB check: query the Sandbox attempt and journal entries for the attempt. |
| **Enter** | reference `PA-MXZ4MKXE-6F84012524` or attempt ID. |
| **See** | Attempt status **UNKNOWN**; Fake Rails transaction `AWAITING_ACTION`/pending; held 125.0000 LYD; no journal entry for the attempt (0 rows). |
| **Meaning** | No settlement exists yet; the bank is holding the money pending approval, which is why repeating a confirm blindly would be dangerous. |
| **If not** | Already `SUCCEEDED` = timeout preset was not active; reset Edfali and start a fresh attempt. Not visible in Admin Live Transactions = it is a Sandbox attempt; use the Sandbox mirror or DB read (admin `POST /api/v1/admin/attempts/:id/inquire` returned 404 for this Sandbox attempt — see failures). |

### 4. Make the bank approve the held payment

| Fact | Content |
|---|---|
| **Where** | Fake Rails portal → **Transactions** (`/transactions`); or Admin → **Fake Rails Accounts & Clearing** → **Transactions** tab (`/sandbox/fake-rails`). |
| **Do** | Find the transaction for `PA-MXZ4MKXE-6F84012524` (`FK-EDFALI-...c58666`); open row actions and choose **Approve**; complete the confirmation/checklist and press **Run action**. API used: `POST /api/v1/admin/sandbox/fake-rails/transactions/01a29f55-9429-775c-ac25-eceabd9060d6/action` body `{"action":"APPROVE"}`. |
| **Enter** | Confirm action `APPROVE`. |
| **See** | Fake Rails transaction becomes **PAID**, settled amount `125.0000`, held check captured. API returned HTTP 200 `{"ok":true,"transaction":{"status":"PAID","settled_amount_lyd":"125.0000",...}}`. |
| **Meaning** | The bank's answer now exists; the gateway still has not asked for it. |
| **If not** | If the row is not `AWAITING_ACTION`, check plane/status/reference; if the action fails, verify the transaction is still open. |

### 5. Ask the bank for the real answer (resolve UNKNOWN)

| Fact | Content |
|---|---|
| **Where** | Payer status page `http://127.0.0.1:8083/pay/status?attempt_token=PA-MXZ4MKXE-6F84012524&reference=PA-MXZ4MKXE-6F84012524`; or press **Check status now** on the checkout page. Direct API in this walk: `GET http://127.0.0.1:8083/api/v1/return/PA-MXZ4MKXE-6F84012524`. |
| **Do** | Trigger a status check once; wait for the inquiry (cooldown ≈10 s). |
| **Enter** | Nothing. |
| **See** | After the healthy preset was restored and the bank approved, the inquiry moved the attempt `UNKNOWN → VERIFYING → SUCCEEDED`; the status page shows **Payment Complete** with a receipt. `/return/<token>` returns HTTP 302 to `/pay/status?...` (correct path; wrong host in this deployment — see failures). DB: attempt `SUCCEEDED`; steps show `VERIFY/SUCCEEDED` at 20:02:27.786Z; ledger has 1 journal entry, 5 lines, debits = credits = 126.5000 (125.0000 + 1.5000 fee). |
| **Meaning** | The gateway trusts only a verified bank response after the bank really has a result; it never guesses. |
| **If not** | Stays `VERIFYING`/`UNKNOWN` because bank still says PENDING: confirm Fake Rails tx is PAID, wait, use **Check status now** after cooldown. If the 302 sends you to `localhost:5103`, use the `:8083` status URL manually (known deploy bug). Admin `POST /attempts/:id/inquire` does not see Sandbox attempts (404) — use payer status/return inquiry. |

### 6. Repeat the exact same request

| Fact | Content |
|---|---|
| **Where** | Checkout confirm endpoint / same payer confirm action; verify in Admin → **Sandbox Journal Entries** (`/sandbox/mirror/finance/journal-entries`) and attempt detail. |
| **Do** | Submit the same confirm body again: `{"otp":"1234","idempotencyKey":"confirm-case-a-1797969668"}`. Then count attempts on the link and journal entries/lines for the attempt. |
| **Enter** | exact same OTP + same `idempotencyKey` as step 2. |
| **See** | HTTP 200 `{"attemptId":"01a29f55-9389-745d-b27e-57de0b578f0f","status":"SUCCEEDED"}`; still **1** attempt on the link, **1** journal entry, **5** journal lines, debits = credits = 126.5000. No second charge. |
| **Meaning** | Idempotency + single-winner rules: repeating the same request cannot move money twice. |
| **If not** | A second journal entry/attempt is a P0 money bug — log attempt/link ids and stop. A refusal with a *new* idempotency key is correct terminal-state protection, not a second charge. |

## Failures and mismatches hit during this walk

1. **`initiate` response status label mismatch:** HTTP 201 returned `status: "SUCCEEDED"` with `clientAction.kind = SHOW_OTP_FORM`, while the actual attempt row and `GET /logs/<id>` are `AWAITING_CUSTOMER`. It is the INITIATE step outcome, not the attempt status; misleading to a client reading `status`. Source area: `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs` response assembly. Record as a wording/contract issue for a work package (or document clearly in UAT until fixed).
2. **AML case detail 500 (Case B same session):** `GET /api/v1/admin/aml/cases/:id` HTTP 500; core log `AML row could not be decoded column="ref_type" ... Rust type String ... SQL type "JournalRefType"` at `backend-rs/bins/core-rs/src/routes/admin_aml.rs:1204,1214` (missing `ref_type::text`). List works; detail is blocked until fixed.
3. **Return redirect to dead host:** `/return/<token>` sends browsers to `http://localhost:5103/pay/status?...`; 5103 has no listener. `checkout-edge` default `DEFAULT_CHECKOUT_FRONT_BASE_URL` (`backend-rs/bins/checkout-edge/src/config.rs:44`) is used because `pg-deploy-plan::service_env` renders no `CHECKOUT_FRONT_BASE_URL`. Real checkout URL: `http://127.0.0.1:8083`.
4. **Fake Rails `/ready` returns the portal HTML (200), not JSON:** `render_fake_rails_vhost` proxies `/health` but not `/ready` (`backend-rs/crates/pg-deploy-plan/src/nginx.rs:2190-2196`), so `/ready` falls to `try_files ... /index.html`. Fix proxy or use `/health`.
5. **Admin Chaos screen lacks `timeout_on_confirm`:** row menu only Healthy/Flaky/Outage (`admin-front/src/pages/sandbox/fake-rails/index.tsx:229-233`); Fake Rails portal Scenarios and control API support all five (`fake-rails-front/src/utils/labels.ts:27`; `fake-rails-rs/src/chaos.rs:1232`). UAT must direct to Fake Rails portal or Data Lab API.
6. **Admin attempt inquiry 404 for Sandbox attempt:** `POST /api/v1/admin/attempts/:id/inquire` answered `404 PAYMENT_ATTEMPT_NOT_FOUND` (Live pool only). Use public return/status inquiry for Sandbox or add Sandbox adapter.
7. **Old UAT run URLs are dead:** `localhost:5101..5104`; real portals are `:8080`, `:8082/:8085`, `:8083/:8086`, `:8447`. Data Lab must use deployed URLs.
8. **Unverified test artifact note:** old UAT catalog says `27 actions`; all CLI recipes need cargo/repo absent from deployed bundle; see `_datalab.md` when ready.

## Evidence commands

```bash
# Seed a Sandbox workspace (admin session token in shell variable, never written to a file)
curl -s -X POST -H "authorization: Bearer $ADMIN_TOKEN" -H 'content-type: application/json' -d '{}' \
  http://127.0.0.1:8080/api/v1/admin/sandbox/merchants/<merchantId>/seed
# Apply timeout preset to Edfali
curl -s -X POST -H "authorization: Bearer $ADMIN_TOKEN" -H 'content-type: application/json' -d '{}' \
  http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm
# Initiate
curl -s -X POST -H 'content-type: application/json' \
  -d '{"railCode":"edfali","formData":{"customer_mobile":"0912345678","otp":"1234"},"idempotencyKey":"uat-case-a-1"}' \
  http://127.0.0.1:8083/api/v1/pay/sbx_KG4YmKILT2qFVzCW/initiate
# Confirm (takes ~20 s; returns UNKNOWN)
curl -s -X POST -H 'content-type: application/json' \
  -d '{"otp":"1234","idempotencyKey":"confirm-case-a-1797969668"}' \
  http://127.0.0.1:8083/api/v1/pay/sbx_KG4YmKILT2qFVzCW/logs/01a29f55-9389-745d-b27e-57de0b578f0f/confirm
# Restore healthy preset, approve the held bank transaction, then inquire via return
curl -s -X POST -H "authorization: Bearer $ADMIN_TOKEN" -H 'content-type: application/json' -d '{}' \
  http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy
curl -s -X POST -H "authorization: Bearer $ADMIN_TOKEN" -H 'content-type: application/json' -d '{"action":"APPROVE"}' \
  http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/transactions/01a29f55-9429-775c-ac25-eceabd9060d6/action
curl -s -i http://127.0.0.1:8083/api/v1/return/PA-MXZ4MKXE-6F84012524
# Repeat exact confirm body (no second charge)
curl -s -X POST -H 'content-type: application/json' \
  -d '{"otp":"1234","idempotencyKey":"confirm-case-a-1797969668"}' \
  http://127.0.0.1:8083/api/v1/pay/sbx_KG4YmKILT2qFVzCW/logs/01a29f55-9389-745d-b27e-57de0b578f0f/confirm
```
(Admin token/password are handled privately from the test-account handover; never write them into files or screenshots.)
