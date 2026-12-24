# Incident Report — UAT Studio v3.2 `act03-s01` Setup/Walkthrough Misleading on Sandbox Merchants

- **Incident ID:** INC-2026-12-24-UAT-ACT03-S01-01
- **Date reported:** 2026-12-24
- **Reported by:** Owner
- **Status:** Open — owner review; further WP execution paused (WP-05 not started)
- **Area:** UAT Studio v3.2 WP-04 — Chapter 1, `act03-s01`
- **Repository state:** `master` at `dce1937f` (WP-04 content/verifiers plus WP-03 vault diagnostics fix pulled from `origin/master`)
- **Local deployment context:** `v0.1.0-dce1937f` on this workstation (`payment_gateway_monolith.merchants` = 66; `payment_gateway_sandbox.merchants` = 0 before any Sandbox merchant seeding/use)

## 1. Reporter's exact words (verbatim)

````text
ok, i understand now, i was confused first since i was following the act03-s01, and in setup by hand steps it had those two points right after each other ```The practice merchant used by the Admin Sandbox checks is Sandbox Merchant 0192f6a0 with id 0192f6a0-1111-7111-8111-111111111111. Find it in Sandbox Merchants (/sandbox/merchants).
Read every checklist item in the dialogs. The two seed dialogs (Seed sandbox demo workspace and Seed sandbox payment history) have no confirmation-phrase field: tick the three seed checklist items and press Seed demo or Seed history. The two reset dialogs also require the checklist plus the exact typed phrase in Type RESET to confirm (RESET for one merchant) or Type RESET SANDBOX to confirm (RESET SANDBOX for the whole Sandbox plane). ``` the first point confused me since the merchant record was not there in sandbox, and it was not clear where they came from in the first place or whats the porpuse of them like you did explain to me now, reading more i found that also Walkthrough section is completely misleading, the seed action in ```Seed demo workspace by hand: after step 2 you are on the merchant detail page; press Seed demo in its page header (or press Back to return to Sandbox Merchants and use the row's Actions menu → Seed demo workspace; or use Seed demo workspace on the Merchant portal's Sandbox Overview card — all target the same Sandbox plane per merchant). In the dialog titled Seed sandbox demo workspace, tick the three checklist items — Sandbox merchant scope verified, Demo data behavior understood, No Live-data impact confirmed — and press Seed demo. Success shows the toast Sandbox demo workspace ready (Admin) or Sandbox demo workspace is ready (Merchant). Seeding creates or refreshes a funded LYD wallet named Sandbox Primary LYD Wallet (topped up to 500.0000 LYD if below on this test server), an application, three fixed Sandbox payment links for 125.0000, 1500.0000 and 25000.0000 LYD, a POS terminal (a point-of-sale checkout screen a cashier can open for a payment), and a Sandbox API token shown only once. Never paste that token into notes or UAT Studio. ``` does not exist in the admin portal at all, so these information is not accurate, uat is the gate for acceptance for production if its misleading and not clear than whats the porpuse of this, this action was available in the merchant portal sandbox overview page. im afraid if i tell you to continue more of this will happen, lets start by creating a report of this incident and poutting my exact words in it so i can research it forthur before we continue  place this incident report in and md file and let me handle it from there
````

## 2. Reported problem

1. **Setup-by-hand contradiction / missing precondition:** `act03-s01` tells the tester to find the fixed practice merchant **Sandbox Merchant 0192f6a0** (`0192f6a0-1111-7111-8111-111111111111`) in **Sandbox Merchants** (`/sandbox/merchants`), but on a fresh Sandbox database that merchant record does not exist and the page is empty. The step does not explain where Sandbox merchant records come from or why they exist.
2. **Walkthrough is not executable as written on a fresh server:** Step 3 says "after step 2 you are on the merchant detail page; press **Seed demo** in its page header (or press **Back** to return to **Sandbox Merchants** and use the row's **Actions** menu → **Seed demo workspace**...)". Step 2 cannot open a merchant detail page because there is no row to open, and when the Admin **Sandbox Merchants** list is empty there is no visible Admin action to create or seed the fixed lab merchant. On this server the seed action was found in **Merchant portal → Sandbox Overview** instead.
3. **Acceptance-gate trust impact:** UAT Studio is intended as the acceptance gate for production. Content that describes non-existent UI state or omits a prerequisite is misleading and undermines that purpose. The owner has paused further work until this incident is researched.

## 3. Verified implementation context (separate from the verbatim report)

- Content source: `uat-studio/catalog/content/chapter1.ts` (`act03-s01` `setupByHand` and `walkthrough` steps 2–3).
- Merchant Sandbox Overview (`merchant-front/src/pages/sandbox/overview/index.tsx`) has **Seed demo workspace**, **Seed 20 historical payments**, **Reset my sandbox data**, and **Fake Rails accounts**.
- Admin **Sandbox & Fake Rails → Sandbox Merchants** (`admin-front/src/pages/sandbox/merchants/index.tsx` and `[id].tsx`) reads the Sandbox portfolio from `/api/v1/admin/sandbox/merchants` (Sandbox core `/internal/sandbox/admin/merchants`, table `payment_gateway_sandbox.merchants`). Row actions and the detail-page **Seed demo**/**Seed history** buttons only exist for an existing merchant row; the empty list has no create/seed-row control.
- Sandbox merchant rows are created lazily/on demand, not copied from Live:
  - `backend-rs/bins/core-rs/src/routes/sandbox/support.rs` — `ensure_merchant_envelope()` inserts a Sandbox `merchants` row for a merchant id (default name `Sandbox Merchant <first 8 UUID chars>`, `onboarding_channel='SANDBOX'`, `kyb_status='VERIFIED'`) when Merchant Sandbox Studio endpoints or seed/history operations are first called.
  - `backend-rs/bins/core-rs/src/auth/sandbox_mirror.rs` — mirrors Live merchant/user identity into the Sandbox core and upserts the Sandbox merchant envelope with the same merchant UUID.
  - `backend-rs/bins/core-rs/src/routes/sandbox/writes.rs` — `seed_demo` / `seed_history` call `ensure_merchant_envelope()` before creating wallet/application/links/POS/token/history.
  - `backend-rs/bins/admin-edge/src/sandbox.rs` — Admin `/api/v1/admin/sandbox/merchants/:id/seed` and `/seed-history` map to Sandbox core `seed-demo`/`seed-history` with `merchantId`, which creates the envelope if the specific UUID is supplied (e.g., UAT Data Lab `dl-sbx-seed-demo` for the fixed lab merchant id).
- Deployment Stage 13c (`core-rs seed synthetic`) runs against the **Live** database; Sandbox gets reference/provider seeds only (`seed sandbox-providers`), so Live synthetic merchants and the Live dev merchant do not appear automatically in Sandbox. On this local deployment, `payment_gateway_sandbox.merchants` was empty until a merchant opens Sandbox Studio/seeds or the lab merchant is seeded via UAT Data Lab/admin seed API.
- Admin **Sandbox Live Mirror → Merchants** is the normal Admin Merchants screen routed to the Sandbox core/database (mirror rewrite `/api/v1/admin/sandbox/mirror/merchants`), so it also shows that same Sandbox `merchants` table and is empty on a fresh Sandbox until a Sandbox merchant envelope exists.

## 4. Open questions for owner research

- What should the intended first-run flow be: seed the fixed lab merchant from Admin/UAT Data Lab before `act03-s01` visits `/sandbox/merchants`, or change the first action to Merchant portal **Seed demo workspace** / explicit prerequisites?
- Should Admin **Sandbox Merchants** provide an explicit create/seed-lab-merchant action on an empty portfolio, or should the content explain that Sandbox merchant rows are created lazily from the merchant plane / seeded via UAT Data Lab?
- Clarify relationship between the signed-in Live merchant’s lazily created Sandbox workspace (same merchant UUID, `Sandbox Merchant <short>`) and the fixed admin lab merchant `0192f6a0-1111-7111-8111-111111111111`, and which checks/data each one owns.
- Review why WP-04’s screen-only clarity rounds did not catch this: transcript-only reviewers treated the stated merchant row/detail screen as existing, without verifying fresh-server empty-state portal behavior.

## 5. Handling status

- No content, code, or deployment changes were made for this incident after the report.
- WP-05 and later are paused until the owner completes review.
- This report file is uncommitted and left in the working tree for owner handling.
