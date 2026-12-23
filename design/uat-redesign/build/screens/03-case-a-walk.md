# Screen 03 — Case A walk: seven actions (`/case-a/1` … `/case-a/7`)

Every **Read-only verification** card below is a `[data-verify-card]` with labelled text inputs
for its listed parameters (shared control markup and labels in `screens/00`); `Check now` always
calls the server, even when the inputs are empty.

**Wall caption at case start:** `the gap between gateway and bank`
**What you will prove:** same as Case A preparation.
**Case A plates (seven, fixed):** `Pay counter` (Action 1), `Unknown lamp` (Action 2), `Twin books`
(Action 3), `Rehearsal stage` (Action 4), `Rehearsal bank hold/approve` (Action 5), `Inquiry window`
(Action 6), `Idempotency latch` (Action 7). Each action names the plate it adds and moves the
brass pin. The wall strip records seven Case A plates, never six.

**Values you choose and keep (not secrets):**
- Initiate idempotency key: choose any 8–128 characters from letters, digits, `.`, `_`, `:`, `-`; for example `case-a-init-01`. Write it down.
- Confirm idempotency key: same rule; for example `case-a-confirm-01`. Write it down; Action 7 repeats it exactly.
- Customer mobile: `0912345678`.
- OTP: `1234` (documented default for Edfali; the timeout preset hides the OTP check).
A key you invent for this run must be unique to your run; the literal example keys are fine if you have not used them before.

---

## Action 1 · Start the payment at the checkout counter

Plate added: **Pay counter**. Pin moves there.

- **Where:** Checkout portal, public, no sign-in. API (recommended for the full walk because it prints the `attemptId` and `reference` you need next): `POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/initiate`. Browser view: `http://127.0.0.1:8083/pay/<linkKey>`.
- **Do:** send the API request with the body below (use `curl`, Postman or any API client from this machine; the endpoint is public, no token). Or in the browser: choose the rail **Edfali**, type `0912345678` in **Mobile number**, and press **Pay Now** (the OTP field no longer appears on this first form after the Phase 4 fix); the browser then shows the OTP screen. Either way, write down the `attemptId` (UUID) and `reference` (`PA-…`).
- **Enter:** `{"railCode":"edfali","formData":{"customer_mobile":"0912345678"},"idempotencyKey":"<your initiate key>"}`.
- **See:** HTTP **201** JSON with `attemptId`, `reference` (`PA-…`), `status: "SUCCEEDED"` next to `clientAction: {"kind":"SHOW_OTP_FORM","otp_length":4,"max_attempts":3,"resend_cooldown_seconds":60,"masked_phone":"******5678"}`, and `publicOutputs.actionType: "SHOW_OTP_FORM"`. In the browser the page changes to **Enter Verification Code**, **One Time Password** with hint **Enter The Code Sent To ******5678**, **Attempts Remaining: 3**, **Resend Code**, **Verify & Pay**, and **Payment Reference** `PA-…`. The real attempt status on `GET http://127.0.0.1:8083/api/v1/pay/<linkKey>/logs/<attemptId>` is **AWAITING_CUSTOMER**; nobody has paid yet. **Read carefully:** the `status:"SUCCEEDED"` in the initiate response is the *initiate step's* outcome, not the payment attempt; the attempt is `AWAITING_CUSTOMER` until you confirm the code. This wording is a known contract quirk; the log endpoint is authoritative.
- **Meaning:** the guard pipeline passed, exactly one payment attempt exists, the bank received the phone number and is waiting for the code; no money has moved.
- **If not:** `PAYMENT_LINK_NOT_AVAILABLE` → the link is not PENDING (used, expired or wrong plane); rerun R1/R2 or Data Lab `prepare-case-a` for a fresh link. **Edfali** missing → inspect **Gateways → Routes** health. `WRONG_OTP`/format error → use `0912345678` exactly. Blank page → wrong host; use `http://127.0.0.1:8083/` or `:8086`. Page still shows **Verification code** on the first form → the OTP-field fix (WP-06) is not deployed; enter `1234` there and continue, and report the mismatch.

**Read-only verification** (`case-a-initiate`): enter the link key and attempt id; `Check now`.
Expected: `The attempt is AWAITING_CUSTOMER for 125.0000 LYD, with an INITIATE 200 step and no ledger entry.`

**Fold — How it works:** the initiate request runs the 22-stage guard pipeline in one database transaction: idempotent replay → link/application/wallet checks → route/amount/limits/screening/AML → slot reserve → attempt group → attempt create + outbox → audit. Then the INITIATE flow step calls the bank's `verify` endpoint with the mobile number and returns `SHOW_OTP_FORM`. Nothing in INITIATE moves money.

**Fold — Proof:** response shape above; `GET /api/v1/pay/<linkKey>/logs/<attemptId>` → `status: "AWAITING_CUSTOMER"`, `requestedAmount: 125.0000`, `currency: "LYD"`, `clientAction.kind: "SHOW_OTP_FORM"`; attempt detail (`GET /api/v1/admin/sandbox/mirror/attempts/<attemptId>` with an admin session) shows `ledgerEntryId: null`, `providerReference: null`, step log `INITIATE` HTTP 200 `SUCCEEDED`. Sources: `backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs`; `backend-rs/crates/pg-guard/src/pipeline.rs:1-45`.

**Obstacles for this action:**
- **Initiate response says `"status":"SUCCEEDED"`.** That is the INITIATE step outcome, not the attempt; the attempt is `AWAITING_CUSTOMER` until confirm. Read attempt state from `GET /api/v1/pay/<linkKey>/logs/<attemptId>`.
- **Data Lab is server-side only.** No token, password or database URL is ever pasted into the browser; credentials live in the UAT service's systemd credentials.
- **Old walkthrough addresses `5101–5104` are dead.** Use `:8080`, `:8085/:8082`, `:8083/:8086`, `:8447`.

---

## Action 2 · Send the code while the bank is quiet

Plate added: **Unknown lamp**. Pin moves there.

- **Where:** the documented confirm endpoint from this machine: `POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/logs/<attemptId>/confirm`. Browser alternative: the OTP screen's **Verify & Pay** button (same result on screen, but the page chooses an idempotency key you cannot see, so the full walk with Action 7 uses the API).
- **Do:** send the JSON body below and wait about 20 seconds. Do not refresh or send it twice while waiting.
- **Enter:** `{"otp":"1234","idempotencyKey":"<your confirm key>"}` with the same `<linkKey>` and `<attemptId>` from Action 1.
- **See:** after about **20 seconds**, HTTP **200** JSON `{"attemptId":"<same id>","reference":"PA-…","status":"UNKNOWN","canonicalError":"MISSING_REQUIRED_OUTPUT: status, provider_reference","clientAction":null}`. The attempt status in the Admin portal and payer logs is **UNKNOWN**. The Fake Rails transaction exists as `Awaiting action`, holding `125.0000 LYD` (Action 3 proves this). In the browser, **Verify & Pay** shows **Confirming your payment** and then stops; nothing says **Payment Complete**. On the Sandbox Transactions page, the step logs tell the story: `INITIATE 200 SUCCEEDED`, `VERIFY 200 VERIFYING`, `SUBMIT 504 UNKNOWN` (~20.1 s, `{"error":"gateway_timeout","message":"Upstream switch did not respond"}`), then periodic `VERIFY 200 VERIFYING`.
- **Meaning:** the money-moving call timed out. The bank may have taken the money, so the gateway must say **UNKNOWN** — neither success nor failure — and must not retry by itself.
- **If not:** `FAILED` → the bank gave a definite refusal, so the timeout preset was not active; check R3 and use a fresh link. `WRONG_OTP` → the bank wanted the OTP on its own transaction record; read **Expected OTP** on the Fake Rails **Inspect** drawer and use that value (never write it down). Page hangs past 60 s → read `GET /api/v1/pay/<linkKey>/logs/<attemptId>`; the database attempt status is authoritative. Still `AWAITING_CUSTOMER` after 30 s → the confirm call never reached the gateway; resend once with the same key. If the response says `VERIFYING` with `canonicalError: null`: the poll-race fix (WP-08) is not deployed or a concurrent inquiry won; record it in Notes, do not retry, and continue — the verifier will flag it and Actions 3–7 still prove no charge until resolution.

**Read-only verification** (`case-a-timeout`): enter link key and attempt id; `Check now`.
Expected: `The attempt is UNKNOWN with canonicalError starting MISSING_REQUIRED_OUTPUT, and the SUBMIT step log shows HTTP 504 UNKNOWN.`

**Fold — How it works — why UNKNOWN, not FAILED:** a money step (submit/confirm, capture) classifies a timeout, a 5xx or missing required output as ambiguous (`GATEWAY_FAULT`); the engine writes **UNKNOWN** and never retries a money step, because a second send could charge twice. A poll worker asks the bank again on a schedule; if an UNKNOWN stays unresolved past the window it raises a P1 operator case instead of guessing.

**Fold — Proof:** `attempt_step_logs` row `SUBMIT | HTTP 504 | UNKNOWN | ~20.1 s` with `{"error":"gateway_timeout","message":"Upstream switch did not respond"}`; `gateway_wire_logs` row `POST https://127.0.0.1:8447/providers/edfali/v1/confirm → 504`; attempt row `status = UNKNOWN`, `canonical_error = MISSING_REQUIRED_OUTPUT: status, provider_reference`, `provider_reference = FK-EDFALI-…`; Fake Rails transaction `status = AWAITING_ACTION`, `held_amount_lyd = 125.0000`. Sources: `backend-rs/crates/pg-flow-engine/src/step.rs:9-12,630-662`; `backend-rs/crates/pg-workers/src/poll.rs:8-10,46-47,667`; `backend-rs/crates/pg-domain-flow/src/status.rs:20-35`.

**Obstacles for this action:** none.

---

## Action 3 · Prove nobody has been charged yet

Plate added: **Twin books**. Pin moves there.

- **Where:** Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local`. Menu **Sandbox Live Mirror → Sandbox Transactions**; direct link `http://127.0.0.1:8080/sandbox/mirror/transactions`. Second window: Fake Rails portal **Transactions** `https://127.0.0.1:8447/transactions`, signed in as `tester_admin`. The Live list **Operations → Transactions & Webhooks** (`/transactions`) is the Live plane's list and must **not** contain this Sandbox attempt.
- **Do:** find your attempt by its reference `PA-…` in Sandbox Transactions and read its status and provider reference; open the Fake Rails **Transactions** row for the same reference and read its state. Then press `Check now` on the read-only card below (it reads the journal list for you; no database client is needed).
- **Enter:** the attempt reference `PA-…`, attempt id, and link key in the read-only card.
- **See:** the Sandbox Transactions row shows **UNKNOWN** (or **VERIFYING** before WP-08), the provider reference `FK-EDFALI-…`, and **Ledger entry —**. Opening the row shows step logs (INITIATE/VERIFY/SUBMIT) and no ledger entry. In the Fake Rails portal the row shows `Edfali`, your reference `PA-…`, provider reference `FK-EDFALI-…`, `125.0000 LYD`, `OTP_PULL`, status **Awaiting action**, button **Inspect**; the **Inspect** drawer shows **Held amount 125.0000**, **Assigned fail phase SUBMIT**, **Assigned failure mode TIMEOUT_HANG_ABOVE_STEP_TTL**, and an expected OTP (do not record it). The verifier reads 0 journal entries for your attempt.
- **Meaning:** no settlement exists yet. The bank is holding the buyer's money pending an answer, and the books have nothing; that is exactly why repeating a confirm blindly would be dangerous.
- **If not:** attempt already `SUCCEEDED` → the timeout preset was not active on Edfali; apply R3 again and start a fresh attempt. Not found in Live Transactions → correct: a Sandbox attempt lives only on the Sandbox plane; use **Sandbox Live Mirror → Sandbox Transactions** or the payer log. `POST /api/v1/admin/attempts/<attemptId>/inquire` answers **404 `PAYMENT_ATTEMPT_NOT_FOUND`** → expected for Sandbox attempts: that route sees Live attempts only; use the payer status page in Action 6. A journal entry exists while the attempt is unresolved → P1/P0 money defect: record the attempt id and entry id and stop.

**Read-only verification** (`case-a-no-charge`): enter attempt id and reference; `Check now`.
Expected: `No ledger entry for the attempt; Fake Rails holds 125.0000 LYD in status AWAITING_ACTION with no settled amount; zero journal entries.`

**Fold — How it works:** an attempt can be unresolved while the bank holds funds; nothing is booked until a verified provider answer is finalised. Fake Rails applies the fault at the `SUBMIT` phase and creates a held authorization (`AWAITING_ACTION`) instead of settling.

**Fold — Proof:** attempt detail mirror shows `attempt.status` (`UNKNOWN`/`VERIFYING`), `attempt.ledgerEntryId: null`, `stepLogs` including `SUBMIT HTTP 504 UNKNOWN`; journal list `GET /api/v1/admin/sandbox/mirror/finance/journal-entries?search=<attemptId>` → `total: 0`; Fake Rails `GET /api/v1/admin/sandbox/fake-rails/transactions?reference=<reference>` → `our_reference`, `status: "AWAITING_ACTION"`, `held_amount_lyd: "125.0000"`, `settled_amount_lyd: null`. Sources: `backend-rs/crates/pg-flow-engine/src/finalize.rs:1-25`; `backend-rs/bins/fake-rails-rs/src/portal.rs:5149-5185`.

**Obstacles for this action:**
- **Admin attempt inquiry answers 404 for Sandbox attempts.** Use the payer status/return inquiry; the admin route sees Live attempts only.

---

## Action 4 · Make the bank answer normally again

Plate stays **Rehearsal stage**; pin moves to it.

- **Where:** Fake Rails portal → **Scenarios & chaos** (`https://127.0.0.1:8447/scenarios`), signed in as `tester_admin`.
- **Do:** press **Edit scenario** on the **Edfali** row; under **Rail presets** press **Healthy baseline**; press **Close** and reload the page.
- **Enter:** nothing.
- **See:** toast **Preset applied: Healthy baseline**; the drawer shows **Overall failure chance: 0%**, latency 20–120 ms, failure weights returned to the default baseline (SUBMIT `40`, timeout-hang `14`). After reload the Edfali row reads `0%`, `20–120 ms`; top summary `Rails with scripted failures 0`. The held Fake Rails transaction from Action 2 is still **Awaiting action** — restoring Healthy does not approve it.
- **Meaning:** if the bank stayed silent, asking it again would just time out once more; the bank must be able to answer before the inquiry can succeed.
- **If not:** still 100% → you may have changed the wrong plane or the page is stale; reload and edit Edfali again, or use the control API `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy` with `{}` as admin. Do not approve the transaction yet.

**Read-only verification** (`case-a-healthy-scenario`): `Check now`.
Expected: `The Sandbox Edfali scenario has failure 0%, latency 20–120 ms, default SUBMIT weight 40 and timeout-hang weight 14; the bank can answer again.`

**Fold — How it works:** the Healthy baseline preset sets failure chance 0 and latency 20–120 ms but keeps the weighted failure modes at their baseline weights; probability 0 means no fault is injected. The already-created transaction keeps its assigned timeout mode from Action 2; changing the scenario affects future calls and inquiries only.

**Fold — Proof:** scenario JSON `overallFailureChancePercent: 0`, `enabled: true`, `phaseBreakdown.submitFailWeight: 40`, `failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL: 14`; API `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy` returns `{scenario:{…}}`. Sources: `backend-rs/bins/fake-rails-rs/src/chaos.rs:1232-1297`; `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs:7214-7246`.

**Obstacles for this action:**
- **Admin Chaos tab offers only Healthy/Flaky/Outage.** Use the Fake Rails portal drawer (R3/R4) or the control API.
- **Fake Rails `/ready` returned the web page before the fix.** WP-07 proxies `/ready`; use `/health` if the old build is still deployed.

---

## Action 5 · Make the bank approve the held payment

Plate added: **Rehearsal bank hold/approve**. Pin moves there.

- **Where:** either path (both are honest; pick one):
  - **Path A — Fake Rails portal (one click):** **Emulator → Transactions** `https://127.0.0.1:8447/transactions`, signed in as `tester_admin`.
  - **Path B — Admin portal (three-item checklist):** `http://127.0.0.1:8080/sandbox/fake-rails`, signed in as `dev-admin@payment-gateway.local`, **Transactions** tab.
- **Do:** Path A: find the row for your reference `PA-…` showing **Awaiting action**, press **Inspect**, under **Manual FSM-safe actions** press **Approve** (one click, no checklist). Path B: open the row actions (button aria-label **Row actions**) for your reference, choose **Approve**, tick all three checklist items in the modal **Run Fake Rails transaction action** (**Fake Rails transaction scope verified**, **Transaction action impact acknowledged**, **Sandbox-only scope confirmed**), press **Run action**.
- **Enter:** Path B checklist only; nothing typed. API equivalent used by verification: `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/transactions/<transactionId>/action` body `{"action":"APPROVE"}` (server-side with an admin session; not needed by hand).
- **See:** Path A toast **Transaction action applied**; the drawer header changes to `PA-… / edfali · OTP_PULL · Paid`, **Settled amount 125.0000 LYD**; the row behind stays stale until reload. Path B toast **Fake Rails transaction updated**; the admin table row updates to **Paid** after reload. The gateway attempt stays **UNKNOWN** (or **VERIFYING**) until an inquiry asks for the answer; no new journal entry exists yet (a background poll can resolve it early; the verifier reports what it sees).
- **Meaning:** the bank's real answer now exists as PAID. The gateway still has not asked for it, so nothing is guessed.
- **If not:** **Approve** missing → the row is not `Awaiting action`; check the reference and the Sandbox plane. Action fails → verify the transaction is still open; reload and retry once. Never approve a Live-plane transaction in this walkthrough.

**Read-only verification** (`case-a-bank-approve`): enter attempt id and reference; `Check now`.
Expected: `The Fake Rails transaction is PAID with settled_amount_lyd 125.0000 (held amount captured).`

**Fold — How it works:** approval moves the Fake Rails authorization from `AWAITING_ACTION` to `PAID` and captures the held check; the provider reference stays the same. Only a later `VERIFY` inquiry can move the gateway attempt; the gateway does not poll the portal and does not assume success.

**Fold — Proof:** Fake Rails transaction detail shows `status: "PAID"`, `settled_amount_lyd: "125.0000"`, `held_amount_lyd: null`, `our_reference: "PA-…"`, `provider_reference: "FK-EDFALI-…"`. Sources: `backend-rs/bins/fake-rails-rs/src/portal.rs` (`transaction_action`), `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs:7313-7395`.

**Obstacles for this action:** none.

---

## Action 6 · Ask the bank for the real answer

Plate added: **Inquiry window**; **Twin books** fills with one balanced entry. Pin moves to the inquiry window.

- **Where:** Checkout portal status page, public, no sign-in. Open the return redirect in the browser: `http://127.0.0.1:8083/api/v1/return/<reference>` (it should redirect to `http://127.0.0.1:8083/pay/status?attempt_token=<reference>&reference=<reference>`). The status page's button is **Check status now**. The raw JSON inquiry used by the status page is `GET http://127.0.0.1:8083/api/v1/return/<reference>?format=json` (HTTP 200 after the fix).
- **Do:** open the return URL once and wait for the status page to finish loading. Do not spam **Check status now**; the inquiry has a cooldown of about 10 seconds. If the page says the payment is still being processed, wait 15 seconds and press **Check status now** once.
- **Enter:** nothing; the URL carries the reference.
- **See:** after the Phase 4 fix, `/api/v1/return/<reference>` redirects to the Checkout portal's own status page (no old hardcoded loopback port 5103 host), which loads the JSON result and shows **Returning from the payment provider** and then **Payment Complete** (with the status badge `SUCCEEDED`), **Payment Reference** `PA-…`, `You can close this page and return to the merchant.`, button **Check status now**. In the Sandbox books (**Admin portal → Sandbox Live Mirror → Sandbox Journal Entries**, `http://127.0.0.1:8080/sandbox/mirror/finance/journal-entries`) there is now **1 journal entry** with **5 journal lines**, debits = credits = **126.500 LYD** (`126.5000` in the API/DB): `GATEWAY_CLEARING` debit `125.000`; `GATEWAY_FEE_EXPENSE` debit `1.500`; `MERCHANT_WALLET` credit `121.250`; `PLATFORM_INCOME` credit `3.750`; `GATEWAY_FEE_ACCRUAL` credit `1.500`; memo **Platform-held confirmation with gateway fee accrual**. The shop receives `121.250` after the `3.750` commission; `1.500` is the gateway fee expense/accrual — never say the shop receives 125.0000.
- **Meaning:** the gateway trusts only a verified answer from the bank once the bank really has a result; it never guesses a payment into or out of existence. The ledger records the balanced five-line split exactly once.
- **If not:** attempt stays `VERIFYING` or `UNKNOWN` → the bank still says pending: check Fake Rails is **PAID** (Action 5), Edfali is **Healthy baseline** (Action 4), wait out the ~10 s cooldown, press **Check status now** once. Status page shows **Network error. Please try again.** or redirects to the old hardcoded loopback host on port 5103 → the WP-06 deploy fix is missing; report it and verify through the payer log `GET /api/v1/pay/<linkKey>/logs/<attemptId>` and the journal verifier. Admin `POST /api/v1/admin/attempts/<attemptId>/inquire` answers 404 for Sandbox attempts (Live-only) — use the payer status/return path. Books show a second entry or unbalanced lines → record ids and stop.

**Read-only verification** (`case-a-resolved`): enter attempt id; `Check now`.
Expected: `Attempt SUCCEEDED with a ledger entry; exactly 1 entry for the attempt, 5 balanced lines (GATEWAY_CLEARING debit 125.0000, GATEWAY_FEE_EXPENSE debit 1.5000, MERCHANT_WALLET credit 121.2500, PLATFORM_INCOME credit 3.7500, GATEWAY_FEE_ACCRUAL credit 1.5000; debit = credit = 126.5000).`

**Fold — How it works — the inquiry is the only door out of UNKNOWN:** the allowed moves out of `UNKNOWN` are only to `VERIFYING`, `SUCCEEDED`, `FAILED` (or itself). No worker or person can jump it straight to `SUCCEEDED` on a guess. The inquiry sends the flow's `VERIFY` phase to the bank; only a verified provider answer that passes trusted-success facts (status, amount, reference) is finalised, and finalisation runs in one transaction that commits the link slot, posts the balanced entry and writes `SUCCEEDED`. A late success after `FAILED`/`EXPIRED` still books; if the link slot is already used the money goes to `SUSPENSE_SETTLEMENT` plus a refund draft and a P1 case — never silently kept.

**Fold — Proof:** `GET /api/v1/return/<reference>` → HTTP 302 `Location: http://127.0.0.1:8083/pay/status?...`; status page `GET /api/v1/return/<reference>?format=json` → `{"attemptId":"…","reference":"PA-…","status":"SUCCEEDED"}`; attempt detail `status: "SUCCEEDED"`, `ledgerEntryId` non-null, step log `VERIFY` HTTP 200 `SUCCEEDED`; journal list search `<attemptId>` → 1 entry; detail → 5 lines above; `attempt_groups.successCount: 1`. The old hardcoded loopback host on port 5103 came from `DEFAULT_CHECKOUT_FRONT_BASE_URL` in `backend-rs/bins/checkout-edge/src/config.rs:44`; WP-06 renders `CHECKOUT_FRONT_BASE_URL=http://127.0.0.1:8083` from `pg-deploy-plan/src/service_env.rs` and adds the JSON branch in `checkout-edge/src/service.rs:781-848`; status page consumes it in `checkout-front/src/pages/pay/status/index.tsx`. Sources: `pg-domain-flow/src/transition.rs:34-130`; `pg-flow-engine/src/finalize.rs:1-25,169-175`; `checkout/confirm_writes.rs:1978-2030`.

**Obstacles for this action:**
- **Return redirect previously went to the old hardcoded loopback status host on port 5103.** WP-06 renders `CHECKOUT_FRONT_BASE_URL` and adds the JSON inquiry branch; after deployment the redirect lands on the Checkout portal status page and shows Payment Complete. If the status page still points at the old loopback port 5103, the fix is not deployed; report it and verify with the payer log and the journal verifier.

---

## Action 7 · Repeat the exact same confirm request

Plate added: **Idempotency latch**. The wall now shows all **seven** Case A plates solid.

- **Where:** the confirm endpoint from Action 2: `POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/logs/<attemptId>/confirm`. Verify afterwards in Admin portal **Sandbox Live Mirror → Sandbox Journal Entries** (`/sandbox/mirror/finance/journal-entries`) and the attempt detail.
- **Do:** send exactly the same confirm body a second time. Then count: attempts on this link, journal entries and lines for this attempt, Fake Rails transactions for the reference.
- **Enter:** `{"otp":"1234","idempotencyKey":"<the exact same confirm key from Action 2>"}` with the same `<linkKey>` and `<attemptId>`.
- **See:** HTTP **200** `{"attemptId":"<same id>","status":"SUCCEEDED"}` in a few tens of milliseconds (no new attempt id, no `reference` field in the short replay response). Still **1 payment attempt** on the link, **1 journal entry**, **5 journal lines**, debits = credits = **126.5000 LYD**, `attempt_groups.successCount = 1`; Fake Rails shows one transaction for the reference. No second charge, no second receipt.
- **Meaning:** the idempotency key names one request, and the single-winner rules make a repeat return the original answer instead of moving money again.
- **If not:** a second journal entry or a second attempt appears → P0 money defect: do not retry further; record link key, attempt id, both entry ids and stop. A refusal such as `409 ATTEMPT_NOT_CONFIRMABLE` with a **different** idempotency key is correct terminal-state protection, not a second charge. If the repeat times out, read `GET /api/v1/pay/<linkKey>/logs/<attemptId>` and confirm the attempt is still `SUCCEEDED` and the journal count is still 1 before doing anything else.

**Read-only verification** (`case-a-replay`): enter attempt id; `Check now`.
Expected: `Same attempt id is SUCCEEDED; exactly 1 journal entry (5 balanced lines, 126.5000) and 1 attempt group success; one Fake Rails transaction for the reference.`

**Fold — How it works — why repetition is safe:** three locks work together: (1) the confirm handler looks up the existing attempt by `(link, idempotency_key)` and replays its stored result instead of running the flow again; (2) the attempt group enforces `attempt_groups_single_success CHECK (success_count <= 1)` and a unique `(link_id, customer_fingerprint)`, so two parallel tries cannot both succeed; (3) finalisation takes a single-writer `FINALIZING` claim inside one transaction and either posts the balanced entry and advances the link slot or routes to `SUSPENSE_SETTLEMENT`.

**Fold — Proof:** second `POST …/confirm` with identical body and key → HTTP 200 same `attemptId`, `status: "SUCCEEDED"`; `payment_attempts` count for the link unchanged; journal entries for the attempt still 1; lines still 5; sums 126.5000. Sources: `backend-rs/bins/core-rs/src/routes/checkout/confirm_writes.rs:576-629`; `backend-rs/db/schema-snapshot.sql` (`attempt_groups_single_success`); `backend-rs/crates/pg-flow-engine/src/finalize.rs:1-25,112-175`.

**Obstacles for this action:** none.

---

## What you proved — and what would be a real failure

**You proved:** a timeout on the money-moving call is recorded as **UNKNOWN**, not as paid or failed; the bank held the money; after the bank approved and was asked, the payment resolved to **SUCCEEDED** with one balanced five-line entry whose debits and credits are both `126.5000 LYD` (merchant wallet `121.250`, platform income `3.750`, gateway fee accrual `1.500`); and repeating the identical request returned the original answer with no second attempt, entry or charge.

**A real failure to report immediately:** any second journal entry or second attempt on that link; an attempt marked `SUCCEEDED` while the Fake Rails transaction is not PAID; money leaving or entering the books without balanced lines; or a repeat producing a new attempt id. Record the ids and stop.

**Next:** `Case B — The confidential file` → `/case-b` · `Back to Home` → `/`.
