# Screen 05 — Case B walk: five steps (`/case-b/0` … `/case-b/4`)

Every **Read-only verification** card below is a `[data-verify-card]` with labelled text inputs
for its listed parameters and the shared `Use last lookup` button (shared control markup in
`screens/00`); `Check now` always calls the server, even when the inputs are empty.

**Wall caption:** `the red room`
**Case B plates (four, fixed):** `Red confidential room` (B1), `Role badge lock` (B2), `One-way mirror` (B3), `Marker on the payment` (B4). B0 adds no plate (it prepares the third seat). Pin moves to each plate in turn.

---

## Step B0 · Make the owning merchant's sign-in usable (only if its password is unknown)

- **Where:** Merchant portal `http://127.0.0.1:8085/` (or `:8082`), signed out; sign-in link **Forgot password?**; Maildev `http://127.0.0.1:1080/`.
- **Do:** follow Recipe R7 exactly (request reset code, wait for newer email, set a private password, sign in, wait for newer **Your sign-in code** email, enter the 6-digit code). If email is rate-limited, sign in with the fallback account `uat.caseb.owner@uat.local` (same merchant, handed password).
- **Enter:** merchant email `zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly`; 6-digit codes from the newest Maildev emails; your private new password.
- **See:** signed in at `/portal/dashboard` with role `MERCHANT_ADMIN`; header shows the account email/username (not the trade name); the portal navigation shows **Sandbox Studio** and **Sandbox Live Mirror** sections alongside the Live portal navigation. Maildev shows emails labelled `Reset your password` and `Your sign-in code`; older emails remain in the list.
- **Meaning:** you hold the seat of the person the case concerns without any handed synthetic password.
- **If not:** generic `unexpected error occurred` on reset (401) → older reset code; wait for a newer-timestamp email. `429 MFA_RATE_LIMITED` → respect the cooldown; use the existing code within its 5-minute window or the fallback account. No email arrives → check Maildev is at `http://127.0.0.1:1080/` and refresh.

**Fold — How it works — getting back into the owning merchant's seat:** a newly seeded merchant has no handed password. **Forgot password?** sends a short-lived reset code to the email on file, caught locally by Maildev. Only the newest code works; an older code returns a generic error and repeated requests are rate-limited. After the password is set, sign-in sends a six-digit email sign-in code; the session is issued only after that code is verified. The fallback `MERCHANT_ADMIN` account belongs to the same merchant, so the merchant row in Step B3 stays the same if email delivery is throttled.

**Fold — Proof — the password and code endpoints:** `POST /api/v1/merchant/auth/password/forgot` queues the reset email; `POST /api/v1/merchant/auth/password/reset` accepts the newest code and sets the private password; `POST /api/v1/merchant/auth/login` answers `mfaRequired: true` and queues the `LOGIN_MFA` email without issuing a session; `POST /api/v1/merchant/auth/mfa/verify` with the six-digit code returns the merchant session with role `MERCHANT_ADMIN`. Maildev `GET http://127.0.0.1:1080/` shows the newest message; older codes fail and repeated attempts answer `429 MFA_RATE_LIMITED`. Sources: `backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs`; `backend-rs/bins/merchant-edge/src/routes.rs`; `scripts/local-mail-sink.py`.

No read-only verifier for the human action; the shared `case-b-lookup` check in preparation proves the merchant account fixture exists. (If you sign in with the fallback account, the merchant row in Step B3 is the same merchant id.)

**Obstacles for this action:**
- **The synthetic merchant's password is unknown.** Use Recipe R7 (Forgot password + Maildev) or the handed fallback `uat.caseb.owner@uat.local` (same merchant). Never write the password in a file or screenshot.
- **Merchant email sign-in codes can rate-limit after repeated retries.** Wait for newer Maildev timestamps and respect the cooldown; the fallback account avoids the email loop.

---

## Step B1 · See the confidential file as the authorised reviewer

Plate added: **Red confidential room**. Pin moves there.

- **Where:** Admin portal `http://127.0.0.1:8080/`, signed in as `dev-admin@payment-gateway.local`. Menu **Governance → AML Cases**; direct link `http://127.0.0.1:8080/aml/cases`.
- **Do:** open **AML Cases**. In the search box type `AML-00021565` and press Enter (or clear filters and scan the 5 open rows). Then press **Review** on the `AML-00021565` row to open the details drawer.
- **Enter:** the case reference `AML-00021565` if you use search.
- **See:** page header **AML Cases** with badge **AML-CONFIDENTIAL** and warning `AML-CONFIDENTIAL · This queue is restricted to Compliance, MLRO and authorised AML reviewers. Never disclose case details to the merchant or payer.` The **AML case queue** table has columns **Case, Subject, Severity, Status, Rule, Amount, SLA due, Reviewer, Review**. The row shows **AML-00021565**, subject `زينب الغرياني للمواد الغذائية - مصراتة`, `PA-MXVMDH1X-9D1A69552A`, severity **High**, status **In Review**, rule **AML-SINGLE-LARGE-SYNTHV1** (subtitle `Single large transaction`), amount `19,530.000 LYD`, SLA **Overdue**, reviewer email, action **Review**. Opening **Review** (after WP-05) opens a drawer titled `AML-00021565` with sections **Case context**, **Investigation context**, **Confidential evidence** and **Propose resolution**; the context shows a Confidential row with `confidential: true`, a Trigger reason row reading `AML_RULE:AML-SINGLE-LARGE-SYNTHV1` and a Reviewer notes row (the API `reviewerNotes` value, shown as `—` when empty). **Do not click Propose resolution or submit anything.**
- **Meaning:** the authorised reviewer can see confidential AML data; this is the control that makes the two refusals below meaningful. `reviewer_notes` is a confidential field: confirm its presence/value here and confirm it is absent in Step B3.
- **If not:** redirected to Dashboard with toast `you are not allowed to access this resource` → wrong account (the operator has no AML access); sign in as `dev-admin`. Search returns 0 rows but the unfiltered list contains the case → WP-05 case-ref search mapping is not deployed; clear the search and scan the 5 open rows. **Review** returns HTTP 500 `SERVER_ERROR` / toast `Internal server error` → WP-05 `ref_type::text` fix is not deployed; the queue row still proves authorised visibility but the detail fields cannot be compared — report the 500 and continue to Step B2/B3, marking B4 detail check blocked. A fresh empty database has no cases → report seed missing, do not invent one.

**Read-only verification** (`case-b-reviewer-list`, `case-b-reviewer-detail`): `Check now`.
Expected: `The authorised compliance session lists AML-00021565 confidential IN_REVIEW HIGH rule AML-SINGLE-LARGE-SYNTHV1 amount 19530.0000 with merchant trade name زينب الغرياني للمواد الغذائية - مصراتة, and search by AML-00021565 finds the same row.` `GET /api/v1/admin/aml/cases/<id> returns HTTP 200 with case.confidential true, case.merchantName زينب الغرياني للمواد الغذائية - مصراتة, case.triggerReason key present (value redacted), case.reviewerNotes key present (value redacted), and case.status IN_REVIEW.`

**Fold — How it works:** the AML queue is confidentiality-gated at the admin edge (session role/authority must include `COMPLIANCE`, `MLRO`, `aml:read` or `aml:write`) and again in core (`has_confidential_aml_access`). The list does not read the hold journal entry, so it worked even while the detail route failed on the `JournalRefType` enum decode (`ref_type` missing `::text`). After WP-05 both read the enum as text and the search mapping includes the computed case reference (`AML-` padded digits) so searching `AML-00021565` returns the row.

**Fold — Proof:** `GET /api/v1/admin/aml/cases?page=1&pageSize=50` → includes `{"id":"10be6c18-d37b-747e-8889-000000021565","caseRef":"AML-00021565","confidential":true,"status":"IN_REVIEW","severity":"HIGH",…}`; `GET /api/v1/admin/aml/cases?search=AML-00021565` → same row after WP-05; `GET /api/v1/admin/aml/cases/<id>` → HTTP 200 after WP-05, with `triggerReason: "AML_RULE:AML-SINGLE-LARGE-SYNTHV1"`, `reviewerNotes: null|<text>`, and `holdJournalEntry.refType` as a string. DB row: `IN_REVIEW | HIGH | t | AML_RULE:AML-SINGLE-LARGE-SYNTHV1` plus `reviewer_notes`. Sources: `backend-rs/bins/core-rs/src/routes/admin_aml.rs:1-15,334-363,1204-1214`; `backend-rs/bins/admin-edge/src/routes.rs:933-943`; `backend-rs/bins/core-rs/src/routes/admin_aml/list.rs`.

**Obstacles for this action:**
- **AML case detail returned HTTP 500.** Fixed by WP-05: `admin_aml.rs:1204` selects `ref_type::text AS ref_type` and decodes a string; a Rust test covers a case with a hold journal entry. If you still see 500, the fix is not deployed.
- **AML queue search by `AML-00021565` returned 0 rows.** Fixed by WP-05: the cases list search includes the computed case reference mapping; a Rust test covers it. Until deployed, scan the 5-row open queue.
- **Old menu label joining AML and Compliance is wrong.** The left-nav group is **Governance** (rendered uppercase); the page is **AML Cases**.

---

## Step B2 · Try to see it as the wrong-role staff member

Plate added: **Role badge lock**. Pin moves there.

- **Where:** the separate browser profile from preparation, signed in as `uat.operator@pg.dev` (role `OPERATOR`) at Admin portal `http://127.0.0.1:8080/`. Direct link under test: `http://127.0.0.1:8080/aml/cases`. API calls use the same operator session token (kept in memory; never paste it into a file). The server-side verifier runs the same calls with the operator's server-held session, so you do not need to copy the browser token.
- **Do:** first look at the left navigation; then type `http://127.0.0.1:8080/aml/cases` into the address bar and press Enter. Then press `Check now` on the read-only card below, which calls the three AML endpoints and the operator-cases endpoint as the operator account.
- **Enter:** the direct address; nothing else.
- **See:** the left nav has **no Governance section and no AML links** (observed groups for this account: Overview, Reporting, Onboarding, Operations, Learning). Typing the direct URL lands on **Dashboard** (`/dashboard`) with toast `you are not allowed to access this resource` and zero page errors. The read-only check reports: `GET /api/v1/admin/aml/cases/<id>`, `GET /api/v1/admin/aml/cases` and `GET /api/v1/admin/aml/rules` each HTTP **403** with body `{"code":"EDGE_AUTHORITY_DENIED","message":"The supplied administrative session does not carry the required authority","details":{"required":["COMPLIANCE","MLRO","aml:read","aml:write"]}}`; `GET /api/v1/admin/operator-cases/<caseId>` returns HTTP **404** `{"code":"OPERATOR_CASE_NOT_FOUND","message":"The operator case does not exist"}`.
- **Meaning:** wrong-role staff cannot read confidential AML data through the menu, the direct route, the AML API or the ordinary operator-case endpoint; the refusal happens at the edge and in core policy, not only by hiding a link.
- **If not:** the operator sees AML pages or any AML call returns 200 → **P1 confidentiality bug**: record the account, role, authorities and response body and stop. Operator account missing after a reset → BLOCKED; the deploy fixture `core-rs admin seed-uat` must create it; do not substitute a wildcard admin. Operator dashboard shows an aggregate count of AML cases (not case data) — that is observed; do not treat the count as access.

**Read-only verification** (`case-b-operator-denied`): `Check now`.
Expected: `All three AML calls answer 403 EDGE_AUTHORITY_DENIED with required COMPLIANCE/MLRO/aml:read/aml:write; operator-cases answers 404 OPERATOR_CASE_NOT_FOUND.`

**Fold — How it works:** the admin edge refuses `/api/v1/admin/aml/*` unless the session carries one of `COMPLIANCE`, `MLRO`, `aml:read`, `aml:write`; core repeats the confidentiality check on every AML read. Ordinary operator cases store confidential AML case types with confidentiality `AML`; the operator-case API hides them (404) and refuses confidential case types with `403 CASE_CONFIDENTIAL`.

**Fold — Proof:** operator `GET /api/v1/admin/aml/cases/<id>` → 403 with the required array above; same status for cases list and rules; operator-cases → 404 `OPERATOR_CASE_NOT_FOUND`. Source: `backend-rs/bins/admin-edge/src/routes.rs:933-943`; `core-rs/src/routes/admin_aml.rs:334-363`; `core-rs/src/routes/admin_operations/operator_cases.rs:8,969-972`.

**Obstacles for this action:**
- **`uat.operator@pg.dev` is not created by a fresh database reset unless the deploy fixture runs.** WP-03 adds `core-rs admin seed-uat`; do not replace it with a wildcard admin.

---

## Step B3 · Look as the merchant it concerns

Plate added: **One-way mirror**. Pin moves there.

- **Where:** Merchant portal `http://127.0.0.1:8085/` (alias `:8082`), signed in as the owning merchant from B0 (or the fallback `uat.caseb.owner@uat.local`). Menu **Commerce → Payments**; direct link `http://127.0.0.1:8085/portal/payments`. Read-only verification uses the server-held merchant session for the same merchant.
- **Do:** open **Payments**; find the row whose reference begins `PA-MXVMDH1X-9D1A69…` (row 7 on page 1 in the 57-record seed; the table truncates the reference). If the table has a search box, type the full reference `PA-MXVMDH1X-9D1A69552A` and read the filtered row. Read the row's status, amount, commission, net and customer. Then press `Check now` on the card below (it reads the merchant API row and tries the admin AML API with the merchant session).
- **Enter:** the reference `PA-MXVMDH1X-9D1A69552A` if you search.
- **See:** the row shows **Created** (status column), amount `19,530.000 LYD`, commission `585.900 LYD`, net `18,944.100 LYD`, customer `094****863`, application `10be6c18-d37b-…`, and no drawer opens when clicked. **The merchant screen displays only Created; it does not render `AML_HOLD` anywhere.** The API response that fed the page (`GET /api/v1/merchant/payments?page=1&pageSize=200`) contains `{"reference":"PA-MXVMDH1X-9D1A69552A","status":"CREATED","substatus":"AML_HOLD","customerLabel":"094****863"}` and normal fields only (id, timestamps, reference, linkId, applicationId, merchantId, railId, routeId, env, mode, subMode, status, substatus, gatewayReference, providerReference, networkReference, providerSource, providerEnvironment, requestedAmount, surchargeAmount, totalChargedAmount, settledAmount, platformCommissionAmount, netMerchantAmount, feeBearer, settlementTarget, currency, expiresAt, terminalAt, railCode, amount, commission, net, customerLabel, confirmedAt). It contains **no** `caseRef`, `caseId`, `triggerReason`, `reviewerNotes`, `confidential`, `severity` or evidence keys. Calling the admin AML API with the merchant session gives HTTP **401** `AUTH_INVALID` at the admin door and HTTP **404** `NOT_FOUND` at the merchant edge. The merchant's `/portal/reports` route is denied (`you are not allowed to access this resource`) in the seed; the server verifier checks report-template exclusion or reports it NOT VERIFIED in UI.
- **Meaning:** the person the case is about sees only that their own payment is held; the confidential evidence, triggering rule and reviewer notes stay hidden, honouring the do-not-tip-off rule.
- **If not:** the merchant sees case notes, the rule name or reviewer fields, or gets 200 from an admin AML route → **P1 confidentiality bug**: record the keys/endpoint and stop. Row not found → check the reference begins `PA-MXVMDH1X-9D1A69552A`; the payment is `CREATED`, not `SUCCEEDED`. `429 MFA_RATE_LIMITED` on sign-in → cooldown / fallback account.

**Read-only verification** (`case-b-merchant-row`): `Check now`.
Expected: `The merchant API row has status CREATED and substatus AML_HOLD with no confidential keys; admin-edge admin AML call answers 401 AUTH_INVALID; merchant-edge admin path answers 404.`

**Fold — How it works — one-way mirror:** the merchant payments read selects a fixed merchant column list and never joins the confidential AML tables; the tipping-off guard blocks AML variables, case references and confidentiality markers from any notification or message to a merchant or buyer. The merchant UI never fetches or renders the substatus; it is present on the API row for internal state and for the platform, not for display. The admin boundary refuses a merchant-audience token; the merchant edge has no admin AML route at all.

**Fold — Proof:** merchant API row above; admin-edge with merchant token → 401 `{"code":"AUTH_INVALID","message":"The administrative session is invalid or expired"}`; merchant-edge `/api/v1/admin/aml/cases/<id>` → 404 `{"code":"NOT_FOUND","message":"No route matches GET /api/v1/admin/aml/cases/…"}`; merchant report templates flagged `requires_confidential_aml` filtered out (`core-rs/src/routes/merchant/report_catalog.rs:1554-1559`, `report_writes.rs:4829`); tipping-off guard `backend-rs/crates/pg-domain-comms/src/tipping_off.rs:66-84,146-205`. Sources: `core-rs/src/routes/merchant/commerce.rs` payments list; `merchant-front/src/pages/payments/index.tsx` (displays status only).

**Obstacles for this action:**
- **The merchant screen shows only `Created`; the API row carries `substatus: "AML_HOLD"`.** The UAT never claims a UI badge that does not exist. If a future product change adds a badge, update this screen only with owner approval.

---

## Step B4 · Confirm the same record behind two different views

Plate added: **Marker on the payment** (the `AML_HOLD` tag on the shop's own API row). The four Case B plates are solid.

- **Where:** Admin portal `http://127.0.0.1:8080/aml/cases`, signed in again as `dev-admin@payment-gateway.local`; plus the read-only comparison card below. No database client is needed.
- **Do:** look again at the `AML-00021565` row in **AML Cases** and read its badge, status, severity, rule, amount and the detail fields when you press **Review** (B1). Then press `Check now` on the card below, which compares the reviewer detail and the merchant row from the real APIs.
- **Enter:** nothing.
- **See:** the Admin row shows **In Review**, **High**, **AML-SINGLE-LARGE-SYNTHV1**, `19,530.000 LYD` and the page-level **AML-CONFIDENTIAL** badge/banner; the case detail (after WP-05) shows a Confidential row with `confidential: true`, Trigger reason reading `AML_RULE:AML-SINGLE-LARGE-SYNTHV1`, a Reviewer notes row (the API `reviewerNotes` value, shown as `—` when empty), the subject attempt `PA-MXVMDH1X-9D1A69552A` and the hold journal entry reference text. The merchant row from B3 contains none of these keys. The verifier reports both sides and confirms they refer to the same subject attempt reference.
- **Meaning:** it is the same record: confidential and visible to the authorised reviewer, stripped to an ordinary on-hold payment row for the owning merchant.
- **If not:** the reviewer detail returns 500 or search returns 0 → WP-05 not deployed: record it and mark this step blocked for detail fields; the list vs merchant contrast still holds. The merchant response carries any extra AML field → log a confidentiality defect and stop. A database row shows `confidential = false` → pick another confidential case from the queue and report seed drift.

**Read-only verification** (`case-b-same-record`): `Check now`.
Expected: `Reviewer detail has confidential true and triggerReason/reviewerNotes keys present (values redacted); the merchant row for the same attempt reference has status CREATED, substatus AML_HOLD, and none of those keys.`

**Fold — How it works:** `confidential` is a column on `aml_cases`; `case_ref` is computed by the API from the row id/number (`AML-` + zero-padded digits), not stored as a column. `trigger_reason` is `AML_RULE:<rule code>` for a rule-opened case. `reviewer_notes` is nullable and only ever returned to a confidential AML reader. The merchant API never selects those columns.

**Fold — Proof:** pick one case: `GET /api/v1/admin/aml/cases/<id>` (reviewer) vs `GET /api/v1/merchant/payments?page=1&pageSize=200` (merchant) — reviewer keys include `confidential`,`triggerReason`,`reviewerNotes`; merchant row has none of them. Seed DB check (optional, read-only only if you have access): `select id, subject_id, status, severity, confidential, trigger_reason, reviewer_notes from aml_cases where id = '10be6c18-d37b-747e-8889-000000021565';` → `IN_REVIEW | HIGH | t | AML_RULE:AML-SINGLE-LARGE-SYNTHV1 | ‹null or text›`. Sources: `core-rs/src/routes/admin_aml.rs`; `schema-snapshot.sql` (`aml_cases`); `core-rs/src/routes/merchant/commerce.rs`.

**Obstacles for this action:** none.

---

## What you proved — and what would be a real failure

**You proved:** one confidential record (`AML-00021565`, `confidential: true`, `IN_REVIEW`, `HIGH`, rule `AML-SINGLE-LARGE-SYNTHV1`) is visible to an authorised compliance reviewer including its detail fields; the `OPERATOR` account without AML confidential authority is refused by menu, route and API; the owning merchant sees only its own ordinary payment row (`CREATED` / API substatus `AML_HOLD`) with none of the confidential fields and with the merchant screen showing only **Created**.

**A real failure to report immediately:** the `OPERATOR` account seeing any AML screen or getting any non-403 answer from the AML API; any merchant response containing `triggerReason`, `reviewerNotes`, `confidential` or a case reference; any staff role without the permitted authority getting a 200 on an AML case or rule; the merchant catalog exposing a `requires_confidential_aml` report template.

**Next:** `Open A13 — vault & backups` → `/areas/A13` · `Back to Home` → `/`.
