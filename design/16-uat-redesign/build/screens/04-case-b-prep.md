# Screen 04 — Case B preparation and ready check (`/case-b`)

**Wall caption:** `the red room`
**Red tag:** “A suspicious-payment file could reach the wrong person — or tip off the shop”
**H1:** `Case B — The confidential file`
**Lead:** `A confidential anti-money-laundering case must be visible to an authorised compliance reviewer, refused to staff without AML confidential authority, and stripped to an ordinary on-hold payment row for the shop it concerns.`

## What you will prove (surface)

> A confidential anti-money-laundering case exists and is visible to an authorised compliance reviewer. A staff member without AML confidential authority (role `OPERATOR`) cannot see the AML menu, is bounced from the AML route, and is refused by the API. The merchant that owns the held payment sees only its own ordinary payment status: the API row carries `status:"CREATED"` and `substatus:"AML_HOLD"`; the merchant screen shows only **Created**. It cannot read the confidential case, the rule that triggered it, the reviewer notes, or the admin API, and the shop is never told why the payment is on hold.

## Prediction — Name the missing part before you act

Question: `A suspicious-payment case is opened. What must stand between the file and everyone else?`
Options (exact):
- `A — A note asking staff not to tell anyone.`
- `B — A locked room with named key-holders, a second lock at every door, and a one-way mirror that shows the shop only its own payment row.`
- `C — Delete the case so nobody can see it.`
Button: `Show answer`
Revealed answer: `B. The lock is enforced twice (edge and core), on the menu, on the route and on the API; the shop sees only its own ordinary payment row and is never told why.`
Note: `Prediction only; nothing is recorded as a product result.`

## You will need three viewpoints and one existing confidential case

| Who | Account / evidence | Why |
|---|---|---|
| Authorised reviewer | `dev-admin@payment-gateway.local` — role `COMPLIANCE`, has `aml.read_confidential`, `aml:read`, `aml:write` (wildcard `*`). MFA off. | The legitimate viewer. |
| Unauthorised staff | `uat.operator@pg.dev` — role `OPERATOR`, ACTIVE, MFA off, 8 non-AML authorities: `attempt:inquire`, `attempt:read`, `case:read`, `case:write`, `kyb:read`, `kyb:write`, `merchant:read`, `report_engine:run`. No `aml:*`, no `aml.read_confidential`, no `*`. | The wrong-role colleague. |
| Owning merchant | Merchant owner of the case's subject merchant: `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly` (role `MERCHANT_ADMIN`), merchant trade name `زينب الغرياني للمواد الغذائية - مصراتة` (English legal name `Zainab Al-Ghariani Foodstuffs - Misrata`, secondary/legal text only). Fallback for the same merchant if email is rate-limited: `uat.caseb.owner@uat.local` (role `MERCHANT_ADMIN`, MFA off, handed password privately). | The person the case is about. |
| The confidential case (seed; re-check live) | Case reference `AML-00021565`, id `10be6c18-d37b-747e-8889-000000021565`; subject `PAYMENT_ATTEMPT` `10be6c18-d37b-747e-8889-0000000137a4`, attempt reference `PA-MXVMDH1X-9D1A69552A`; merchant trade name `زينب الغرياني للمواد الغذائية - مصراتة` (English legal name `Zainab Al-Ghariani Foodstuffs - Misrata`, secondary); amount `19530.0000 LYD`; rule `AML-SINGLE-LARGE-SYNTHV1` (`trigger_reason: "AML_RULE:AML-SINGLE-LARGE-SYNTHV1"`); severity `HIGH`; status `IN_REVIEW`; `confidential: true`; `reviewer_notes` key exists (value null or text). | The record. |

Passwords are handed privately and never written into a file or screenshot. Never substitute
`dev-admin`, `dev-checker` or a super-admin for the operator: they carry wildcard `*` and
`aml.read_confidential` and would legitimately see the case.

## Get ready — two ways, one check

Switch: two `<button type="button">` controls `By hand` (opens first) · `Data Lab (quick)` — both buttons stay visible, the selected branch is the one visible (shared control markup in `screens/00`).

### By hand (opens first)

**Step B0 — Make the owning merchant's sign-in usable (Recipe R7; only if its password is unknown)**

- **Where:** Merchant portal `http://127.0.0.1:8085/` (or `:8082`), signed out; sign-in link **Forgot password?** → `/forgot-password`; Maildev inbox `http://127.0.0.1:1080/`. Fallback account: `uat.caseb.owner@uat.local` at the same sign-in page.
- **Do:** press **Forgot password?**, enter `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly` in **Email**, press **Send reset code**. In Maildev wait for a **Reset your password** email whose timestamp is **newer** than the moment you pressed the button; read its 6-digit code. On `/reset-password` enter Email, Verification Code, a private new password (at least 10 characters), Confirm Password, press **Reset password**. Sign in with the email and new password. When the **Verification code** screen appears, open Maildev again, wait for a newer **Your sign-in code** email, read the 6-digit code, press **Verify**.
- **Enter:** the merchant email; the 6-digit reset code; your private new password; the 6-digit sign-in code. Never write the password or codes into a file or screenshot.
- **See:** reset returns to sign-in; after the code, `/portal/dashboard` opens with role `MERCHANT_ADMIN`. The header shows the account email/name, not the trade name.
- **Meaning:** you hold the third viewpoint — the person the case is about — without any synthetic password being handed out.
- **If not:** no email → refresh Maildev and wait up to ~10 s; check Maildev at `http://127.0.0.1:1080/`. `unexpected error occurred` with `POST /api/v1/merchant/auth/password/reset` 401 → an older email's code was used; wait for a newer timestamp, use only the newest. `429 MFA_RATE_LIMITED` → wait for the cooldown and use the already-issued code within its 5-minute window, or sign in with the handed-over fallback `uat.caseb.owner@uat.local` (same merchant). Wrong code → request a fresh one and use the newest email only.

**Step B1 preparation — Sign in as the authorised reviewer**

- **Where:** Admin portal `http://127.0.0.1:8080/`, signed out; sign-in fields **Email or phone**, **Password**, button **Login**.
- **Do:** enter `dev-admin@payment-gateway.local` and the handed password, press **Login**.
- **Enter:** email and password.
- **See:** lands on `/dashboard`; header shows role `COMPLIANCE`, user `dev-admin`. Left-nav groups: **Overview, Reporting, Onboarding, Governance, Operations, Finance, Gateways, Sandbox & Fake Rails, Sandbox Live Mirror, Learning** (group names appear uppercase through styling). **Governance** contains **AML Cases, AML Screenings, AML Rules, AML Reports, Reporting Studio, Incidents, Filing Adapters**.
- **Meaning:** the authorised reviewer is ready for Step B1.
- **If not:** login fails → verify the email exactly and the handed password; admin login has no MFA for this dev account. Redirected to a workspace without Governance → wrong account.

**Step B2 preparation — Open a separate browser profile for the wrong-role staff member**

- **Where:** a separate browser context or private window at `http://127.0.0.1:8080/`.
- **Do:** sign in with `uat.operator@pg.dev` and the handed password (button **Login**).
- **Enter:** email and password.
- **See:** lands on `/dashboard`; role `OPERATOR`, user `uat.operator`. Left nav has **no Governance section and no AML items** (observed: Overview, Reporting, Onboarding, Operations, Learning). The operator dashboard "Open Action Queues" strip shows an aggregate count only, no case data or links.
- **Meaning:** the wrong-role colleague is ready; keep this session separate from the reviewer session.
- **If not:** `uat.operator@pg.dev` does not exist after a database reset → BLOCKED for this step: ask the operator to run `core-rs admin seed-uat` (Phase 4 fixture) and never substitute a wildcard admin. Repeated failed logins 429 → wait for the rate-limit cooldown.

**Step B3 preparation — Keep the owning merchant signed in**

- **Where:** Merchant portal session from B0.
- **Do:** open **Payments** (`http://127.0.0.1:8085/portal/payments`).
- **Enter:** nothing.
- **See:** the merchant's own payments table loads (57 records in the seed); each row shows its reference (truncated on screen), rail, provider, status, amount, commission, net, customer and application. The status column uses title case (`Created`).
- **Meaning:** the third viewpoint is ready to inspect its own row in Step B3.
- **If not:** payments list empty or 403 → the account belongs to another merchant or the session lost authority; sign out and back in, or use the fallback `uat.caseb.owner@uat.local`.

### Data Lab (quick) — one click away

Action page: `/data-lab/actions/find-case-b`, titled **Find one confidential AML case**. Banner: `Preparation only — Data Lab never performs the behaviour under test.` This action is **read-only** and repeatable; it changes no data.

Exact page copy: `screens/08-data-lab.md`. What the tester does:

- **Where:** UAT Studio → **Data Lab** → **Find one confidential AML case** (`/data-lab/actions/find-case-b`).
- **Do:** press **Preflight** and wait until all four checks are green (`Preflight passed — ready to run.`). This action has no confirmation phrase; then press **Run**.
- **Enter:** nothing (read-only action; no confirmation phrase; Preflight is still required on the action page before Run enables).
- **See:** before Run, this preparation screen lists the three lookup results under **What Run will do:**. After Run succeeds, a result card with non-confidential identifiers only: case id, case reference (`AML-…`), subject attempt reference (`PA-…`), owning merchant email, `confidential: true`, allowed role (`COMPLIANCE`/`MLRO`), denied role (`OPERATOR`), and the completed list:
  > **Data Lab just did these for you:**
  > 1. Found one seeded confidential open AML case and returned only its non-confidential identifiers.
  > 2. Confirmed the owning merchant account and the non-AML `OPERATOR` account exist.
  > 3. Pre-filled the reviewer, operator and merchant comparisons for the shared ready check.
  The result card never shows `trigger_reason`, `reviewer_notes`, evidence rows, amount, subject name or case narrative.
- **Meaning:** removes the lookup and account check, not the proof: you still sign in by hand at all three viewpoints and perform every comparison yourself.
- **If not:** missing operator/merchant fixture → the result says `Blocked` with the missing account name; run `core-rs admin seed-uat` (server-side) or use the By hand accounts; do not substitute a wildcard admin. No confidential case in the seed → report seed missing; do not create data by hand.

### You are ready when — the same check for both ways

Both ways end here; all three viewpoints must be visibly ready:

1. `As dev-admin@payment-gateway.local, Governance → AML Cases opens with the AML-CONFIDENTIAL badge and the admin list shows the case row.`
2. `As uat.operator@pg.dev, the left nav has no Governance/AML section, and opening http://127.0.0.1:8080/aml/cases lands on Dashboard.`
3. `As the owning merchant, the Payments page loads and the payment row for the case's attempt is present.`

Read-only verification card (`case-b-lookup`):
- Button `Check now`.
- Expected lines:
  - `One confidential open AML case (AML-00021565) is found and only non-confidential identifiers are returned.`
- Failure message: `Not ready yet — the case, the accounts or the seed is missing or the AML detail fix is not deployed. Read the red items and fix them, then press Check now again.`

## Notes on second runs

Case B changes no product data unless you reset the merchant password in B0. It is repeatable at
any time by signing the three accounts in again. The Data Lab lookup is read-only and repeatable.
