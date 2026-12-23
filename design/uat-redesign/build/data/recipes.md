# Recipes — by-hand build-it procedures (written once)

A recipe is shown inline wherever a step needs it (4.4). Every recipe carries all six action-block
facts. Recipes never edit the database. Values in `‹…›` are read from the running app.
Passwords are handed over privately and never written in a file or screenshot.

---

## R1 — Get a fresh Sandbox demo workspace and a fresh 125.0000 LYD link by hand

**You need:** Merchant portal account `dev-merchant@payment-gateway.local` (password handed
privately, MFA off). Why the reset: **Seed demo workspace** is idempotent; on a workspace that
already has links it leaves the existing links unchanged (with their old use counts). A fresh
payable link needs **Reset my sandbox data** first, then **Seed demo workspace**.

1. **Where:** Merchant portal `http://127.0.0.1:8085/` (public alias `http://127.0.0.1:8082/`). On the sign-in page enter `dev-merchant@payment-gateway.local` in **Email**, the handed password in **Password**, press **Login**. If the layout shows a landing page first, press **Login** in its header. Open **Sandbox Studio (Testing & Training) → Sandbox Overview & Seeder** (`/portal/sandbox/overview`).
2. **Do:** press **Reset my sandbox data** and read the confirmation; then, on the same page, press **Seed demo workspace**.
3. **Enter:** the confirmation text into the reset dialog. Read it: title **Reset my sandbox data?**, body **This deletes your sandbox wallets, applications, links, payments and Fake Rails test accounts. Sandbox journal entries and GL history are retained; Live data is never touched.** Press **Reset**. The seed needs nothing typed.
4. **See:** after reset, the alert **Sandbox data reset** and counts 0 wallets, 0 applications, 0 payment links, 0 payments, `0.000 LYD`, 0 active test tokens (Sandbox journal history and Fake Rails accounts remain). After seed, alerts **Sandbox demo workspace is ready** and **Test token (shown once): ‹a pg_test_ value›**; dismiss the token notice without copying it — this walkthrough never needs it. Counts show 1 wallet, 1 application, 3 payment links, 0 payments, `500.000 LYD` available, 1 active test token, creating three fresh payable Sandbox links (125.0000, 1500.0000, 25000.0000 LYD) owned by your merchant.
5. **Meaning:** only the Sandbox practice workspace is cleared and recreated; Live rows are untouched. Reset first is required because **Seed demo workspace** is idempotent and leaves old links in place on a used workspace.
6. **If not:** no Sandbox menu → the signed-in account is wrong or `sandboxEnabled` is false in `runtime-config.js`; sign in as `dev-merchant@payment-gateway.local` and reload. Reset errors → check `GET http://127.0.0.1:8080/api/v1/admin/sandbox/overview` as admin returns 200 with `plane: "SANDBOX"`; if not, the Sandbox core is blocked. Counts still show 0 links after seed → the seed failed or the session lost Sandbox authority (`sandbox:write`); sign out and back in, then retry once. Do not paste the test token anywhere.

**Admin alternative (same result):** Admin portal → **Sandbox & Fake Rails → Sandbox Merchants** → row actions menu **Reset sandbox** (confirm) → row actions **Seed demo workspace** → modal **Seed sandbox demo workspace** → tick all three **Seed checklist** items (**Sandbox merchant scope verified**, **Demo data behavior understood**, **No Live-data impact confirmed**) → press **Seed demo** → toast **Sandbox demo workspace ready**. The row's Payment links tab shows the new links. If the row was never seeded before, **Seed demo workspace** alone creates fresh links; only repeats need the reset first.

---

## R2 — Open the fresh 125.0000 LYD Sandbox checkout link

1. **Where:** Merchant portal → **Sandbox Studio (Testing & Training) → Sandbox Checkout Links** (`/portal/sandbox/links`), signed in as `dev-merchant@payment-gateway.local`; **or** Admin portal → **Sandbox & Fake Rails → Sandbox Merchants → ‹Sandbox merchant› → Payment links**, signed in as `dev-admin@payment-gateway.local`.
2. **Do:** find the row whose amount is `125.000 LYD` (title contains `125.000`), copy its `sbx_…` link key, and open `http://127.0.0.1:8083/pay/<key>` in a new tab.
3. **Enter:** nothing.
4. **See:** the Checkout portal opens with the Sandbox merchant's trade name (for example `Sandbox Merchant 0192f6a0` or the dev merchant's own name), **test mode** text `Test mode — no real money will be charged`, `This is a test payment. No real money will be charged.`, **Amount Charged** `125.000 LYD` (the API value is `125.0000`), the provider badges `Emulated · Fake Rails`, `Emulator`, `Sandbox plane`, and **Edfali** among the 20 rails. Do not pay yet.
5. **Meaning:** the public payer page used by Case A is tied to the Sandbox plane and a fresh, unused link.
6. **If not:** no link row → run R1 again. Page at another port or blank → use `http://127.0.0.1:8083/` (public) or `http://127.0.0.1:8086/` (LAN); ports `5101–5104` are dead. The page shows a Pay Now form but Edfali is missing → inspect **Gateways → Routes** health; the rail's route is unhealthy or hidden.

---

## R3 — Make Edfali time out on confirm in the Fake Rails portal

**You need:** Fake Rails portal account `tester_admin` (password handed privately). The five
presets live inside the per-rail drawer; the **Global presets** row at the top applies to every
rail and is not used here. The rail row is opened by its **Edit scenario** button, not by clicking
the row.

1. **Where:** Fake Rails portal `https://127.0.0.1:8447/` (note **https**; accept the internal test certificate). Sign in with **Username** `tester_admin`, **Password** ‹handed›, press **Sign in**. Menu **Behaviour → Scenarios & chaos**; direct link `https://127.0.0.1:8447/scenarios`.
2. **Do:** in the **Rail scenarios** table find the **Edfali** row and press its **Edit scenario** button. In the drawer **Scenario editor**, under **Rail presets**, press **Timeout on confirm**. Then press **Close** (the preset is already saved; **Save scenario** is optional) and reload the page.
3. **Enter:** nothing.
4. **See:** the toast **Preset applied: Timeout on confirm**. The drawer showed **Overall failure chance: 100%**, latency min 40 / max 250 ms, phase weights `INITIATE (start request) 0 / SUBMIT (money-moving confirm) 100 / VERIFY (status check) 0 / WEBHOOK (provider callback) 0 / REFUND (money back) 0`, and failure mode **Timeout hang above step TTL** weight `100`. After reload the Edfali row reads `100%`, `Faults possible`, `40–250 ms` (the top summary shows **Rails with scripted failures 1**). The row stays stale until reload.
5. **Meaning:** the pretend bank accepts the confirm request and never answers within the step timeout — a dead network without real money.
6. **If not:** sign-in fails → open `https` (not `http`) at `https://127.0.0.1:8447/` and accept the certificate. No **Edit scenario** or preset → the page is stale or the deployment is behind; use the control API as admin (server-side, or with your own admin session): `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm` with body `{}`. Do not use **Ready** to judge health until the `/ready` fix is deployed; use `https://127.0.0.1:8447/health`.

---

## R4 — Make Edfali answer normally again (Healthy baseline)

1. **Where:** Fake Rails portal → **Scenarios & chaos** (`https://127.0.0.1:8447/scenarios`), signed in as `tester_admin`.
2. **Do:** press **Edit scenario** on the **Edfali** row; under **Rail presets** press **Healthy baseline**; press **Close** and reload the page.
3. **Enter:** nothing.
4. **See:** toast **Preset applied: Healthy baseline**; the drawer shows **Overall failure chance: 0%**, latency 20–120 ms, all failure weights reset (the timeout-hang weight returns to its baseline `14`, not `0`). The row reads `0%`, `20–120 ms` after reload; the top summary shows **Rails with scripted failures 0**. The Fake Rails transaction created earlier stays `Awaiting action` until approved.
5. **Meaning:** the bank can answer inquiries normally before you ask again; restoring Healthy does not approve the held transaction.
6. **If not:** still 100% after reload → check you edited Edfali on the Sandbox plane (this portal is the Sandbox plane) and not a Global preset; use the Admin control API `POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy` with `{}` as fallback.

---

## R5 — Approve one held Fake Rails transaction (two honest paths)

**Two honest paths (pick one):**

1. **Where:** **Path A — Fake Rails portal:** `https://127.0.0.1:8447/transactions` (Menu **Emulator → Transactions**), signed in as `tester_admin`. **Path B — Admin portal:** `http://127.0.0.1:8080/sandbox/fake-rails`, signed in as `dev-admin@payment-gateway.local`, **Transactions** tab.
2. **Do:** Path A: find the row whose reference begins `PA-…` for your attempt and shows **Awaiting action**; press **Inspect**; under **Manual FSM-safe actions** press **Approve**. Path B: open the row actions menu (aria-label **Row actions**) for your reference, choose **Approve**; in the modal **Run Fake Rails transaction action**, tick all three **Transaction checklist** items (**Fake Rails transaction scope verified**, **Transaction action impact acknowledged**, **Sandbox-only scope confirmed**), then press **Run action**.
3. **Enter:** nothing; Path B uses the three checklist ticks only.
4. **See:** Path A toast **Transaction action applied**; the drawer header changes to `PA-… / edfali · OTP_PULL · Paid`, **Settled amount** shows `125.0000 LYD`; **Held amount** was `125.0000` before approval; the table row behind the drawer stays stale until you reload. Path B toast **Fake Rails transaction updated**; the admin table row stays stale (`Awaiting Action`) until you reload, then reads **Paid**. Fake Rails portal shows **Paid** with `125.0000 LYD`.
5. **Meaning:** the bank's real answer now exists as PAID; the gateway still has not asked for it. Path B uses the same approval through the staff control centre with an explicit scope checklist; the core sends the action to the Sandbox-plane emulator with its server-side token.
6. **If not:** **Approve** missing or **Run action** error → the row is not `Awaiting action` (already paid/expired) or you opened the wrong reference/plane; reload and check the reference and Sandbox plane, then retry once. Never approve a Live-plane transaction from this walkthrough.

---

## R6 — Repeat the exact confirm request with a key you chose

1. **Where:** the confirm API from Case A Action 2: `POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/logs/<attemptId>/confirm`.
2. **Do:** send the same body again, character for character, including the same `idempotencyKey` you wrote down in Action 2.
3. **Enter:** `{"otp":"1234","idempotencyKey":"‹your chosen confirm key›"}`; the same `<linkKey>` and `<attemptId>`.
4. **See:** HTTP 200 `{"attemptId":"<same id>","status":"SUCCEEDED"}` in a few tens of milliseconds; the same attempt id, not a new one.
5. **Meaning:** an idempotency key names one request; the server returns the original answer instead of moving money again.
6. **If not:** a new attempt id or a second journal entry is a P0 money defect — record link key, attempt id and both entry ids and stop. A `409` refusal with a **different** key is correct terminal-state protection, not a double charge.

---

## R7 — Make the owning merchant's sign-in usable (Case B B0)

**You need:** Maildev inbox `http://127.0.0.1:1080/`. The owning merchant account
`zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly` is a synthetic seed account whose
password is not handed over, so you set a private one through the real Forgot-password flow. A
handed-over fallback account `uat.caseb.owner@uat.local` belongs to the same merchant if the email
flow is rate-limited; use the primary flow first.

1. **Where:** Merchant portal `http://127.0.0.1:8085/` (or `:8082`), signed out. Sign-in page link **Forgot password?** → `/forgot-password`; then Maildev `http://127.0.0.1:1080/`.
2. **Do:** on the sign-in page press **Forgot password?**, enter the merchant email in **Email**, press **Send reset code**. Open Maildev and wait for a reset email whose timestamp is newer than the moment you pressed the button (Maildev keeps older messages). Open the newest **Reset your password** email, read its 6-digit code. Back on the reset page enter Email, Verification Code, a new password (at least 10 characters), Confirm Password, press **Reset password**. Then sign in with the email and your new password; when the **Verification code** screen appears, open Maildev again, wait for a newer **Your sign-in code** email, read the 6-digit code and press **Verify**.
3. **Enter:** email `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`; the 6-digit reset code; your private new password; the 6-digit sign-in code. Never write the password or codes into a file or screenshot.
4. **See:** the reset returns to sign-in; after the email code the Merchant portal opens `/portal/dashboard` signed in with role `MERCHANT_ADMIN`. The header shows the account name/email, not the trade name.
5. **Meaning:** you hold the third viewpoint — the person the case is about — without any synthetic password being handed out or written down.
6. **If not:** no email in Maildev → refresh and wait up to ~10 s; check Maildev is at `http://127.0.0.1:1080/`. `unexpected error occurred` with POST `.../password/reset` 401 → you used an older email's code; wait for a newer timestamp and use only that code. `429 MFA_RATE_LIMITED` → too many codes requested; wait for the cooldown and use the already-issued code within its 5-minute window, or use the handed-over fallback account `uat.caseb.owner@uat.local` (same merchant).

---

## R8 — Read a Sandbox journal entry for one attempt (read-only verification recipe)

1. **Where:** Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local`; menu **Sandbox Live Mirror → Sandbox Journal Entries** (`http://127.0.0.1:8080/sandbox/mirror/finance/journal-entries`).
2. **Do:** find the entry whose **Reference** is your attempt UUID (use the verifier card's “Check now” for an exact leaf entry; or filter `search=<attemptId>` through the page's search if shown). Open the entry's T-account detail.
3. **Enter:** your attempt UUID (for example `01a2a003-7b68-7618-8118-f84379df8400`).
4. **See:** one row for your attempt with **Lines 5**, **Total debit 126.500 LYD**, **Total credit 126.500 LYD**, badge **Balanced**, memo **Platform-held confirmation with gateway fee accrual**. The T-account drawer shows: `GATEWAY_CLEARING` debit `125.000`; `GATEWAY_FEE_EXPENSE` debit `1.500`; `MERCHANT_WALLET` credit `121.250`; `PLATFORM_INCOME` credit `3.750`; `GATEWAY_FEE_ACCRUAL` credit `1.500`; totals `126.500 / 126.500`.
5. **Meaning:** the shop receives 121.250 after the 3.750 commission; the 1.500 gateway fee is expense/accrual; debits equal credits.
6. **If not:** no row after the attempt is `SUCCEEDED` → the finalize transaction failed to post (P0); record the attempt id and stop. Searching by the `PA-…` reference may return 0 because the list searches the attempt UUID/description, not the human reference; search by attempt UUID instead. Reset keeps Journal history, so older entries remain.
