import type { ActionBlock, Facts, Prediction } from "./types.ts";

export interface CaseBViewpoint { who: string; evidence: string; why: string; }
export interface CaseBPrepStep { key: string; heading: string; facts: Facts; }

// Transcribed verbatim from screens/04-case-b-prep.md and screens/05-case-b-walk.md.
export const CASE_B_PREDICTION: Prediction = {
  "question": "A suspicious-payment case is opened. What must stand between the file and everyone else?",
  "options": [
    "A — A note asking staff not to tell anyone.",
    "B — A locked room with named key-holders, a second lock at every door, and a one-way mirror that shows the shop only its own payment row.",
    "C — Delete the case so nobody can see it."
  ],
  "answer": "B. The lock is enforced twice (edge and core), on the menu, on the route and on the API; the shop sees only its own ordinary payment row and is never told why.",
  "note": "Prediction only; nothing is recorded as a product result."
};

export const CASE_B_PREP = {
  "wallCaption": "the red room",
  "redTag": "A suspicious-payment file could reach the wrong person — or tip off the shop",
  "h1": "Case B — The confidential file",
  "lead": "A confidential anti-money-laundering case must be visible to an authorised compliance reviewer, refused to staff without AML confidential authority, and stripped to an ordinary on-hold payment row for the shop it concerns.",
  "whatYouWillProve": "A confidential anti-money-laundering case exists and is visible to an authorised compliance reviewer. A staff member without AML confidential authority (role OPERATOR) cannot see the AML menu, is bounced from the AML route, and is refused by the API. The merchant that owns the held payment sees only its own ordinary payment status: the API row carries status:\"CREATED\" and substatus:\"AML_HOLD\"; the merchant screen shows only Created. It cannot read the confidential case, the rule that triggered it, the reviewer notes, or the admin API, and the shop is never told why the payment is on hold.",
  "predictionHeading": "Name the missing part before you act",
  "viewpointsHeading": "You will need three viewpoints and one existing confidential case",
  "viewpoints": [
    {
      "who": "Authorised reviewer",
      "evidence": "dev-admin@payment-gateway.local — role COMPLIANCE, has aml.read_confidential, aml:read, aml:write (wildcard *). MFA off.",
      "why": "The legitimate viewer."
    },
    {
      "who": "Unauthorised staff",
      "evidence": "uat.operator@pg.dev — role OPERATOR, ACTIVE, MFA off, 8 non-AML authorities: attempt:inquire, attempt:read, case:read, case:write, kyb:read, kyb:write, merchant:read, report_engine:run. No aml:*, no aml.read_confidential, no *.",
      "why": "The wrong-role colleague."
    },
    {
      "who": "Owning merchant",
      "evidence": "Merchant owner of the case's subject merchant: zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly (role MERCHANT_ADMIN), merchant trade name زينب الغرياني للمواد الغذائية - مصراتة (English legal name Zainab Al-Ghariani Foodstuffs - Misrata, secondary/legal text only). Fallback for the same merchant if email is rate-limited: uat.caseb.owner@uat.local (role MERCHANT_ADMIN, MFA off, handed password privately).",
      "why": "The person the case is about."
    },
    {
      "who": "The confidential case (seed; re-check live)",
      "evidence": "Case reference AML-00021565, id 10be6c18-d37b-747e-8889-000000021565; subject PAYMENT_ATTEMPT 10be6c18-d37b-747e-8889-0000000137a4, attempt reference PA-MXVMDH1X-9D1A69552A; merchant trade name زينب الغرياني للمواد الغذائية - مصراتة (English legal name Zainab Al-Ghariani Foodstuffs - Misrata, secondary); amount 19530.0000 LYD; rule AML-SINGLE-LARGE-SYNTHV1 (trigger_reason: \"AML_RULE:AML-SINGLE-LARGE-SYNTHV1\"); severity HIGH; status IN_REVIEW; confidential: true; reviewer_notes key exists (value null or text).",
      "why": "The record."
    }
  ],
  "viewpointsNote": "Passwords are handed privately and never written into a file or screenshot. Never substitute dev-admin, dev-checker or a super-admin for the operator: they carry wildcard * and aml.read_confidential and would legitimately see the case.",
  "getReadyHeading": "Get ready — two ways, one check",
  "byHandHeading": "By hand (opens first)",
  "preparations": [
    {
      "key": "B0",
      "heading": "Step B0 — Make the owning merchant's sign-in usable (Recipe R7; only if its password is unknown)",
      "facts": {
        "where": "Merchant portal http://127.0.0.1:8085/ (or :8082), signed out; sign-in link Forgot password? → /forgot-password; Maildev inbox http://127.0.0.1:1080/. Fallback account: uat.caseb.owner@uat.local at the same sign-in page.",
        "do": "press Forgot password?, enter zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly in Email, press Send reset code. In Maildev wait for a Reset your password email whose timestamp is newer than the moment you pressed the button; read its 6-digit code. On /reset-password enter Email, Verification Code, a private new password (at least 10 characters), Confirm Password, press Reset password. Sign in with the email and new password. When the Verification code screen appears, open Maildev again, wait for a newer Your sign-in code email, read the 6-digit code, press Verify.",
        "enter": "the merchant email; the 6-digit reset code; your private new password; the 6-digit sign-in code. Never write the password or codes into a file or screenshot.",
        "see": "reset returns to sign-in; after the code, /portal/dashboard opens with role MERCHANT_ADMIN. The header shows the account email/name, not the trade name.",
        "meaning": "you hold the third viewpoint — the person the case is about — without any synthetic password being handed out.",
        "ifNot": "no email → refresh Maildev and wait up to ~10 s; check Maildev at http://127.0.0.1:1080/. unexpected error occurred with POST /api/v1/merchant/auth/password/reset 401 → an older email's code was used; wait for a newer timestamp, use only the newest. 429 MFA_RATE_LIMITED → wait for the cooldown and use the already-issued code within its 5-minute window, or sign in with the handed-over fallback uat.caseb.owner@uat.local (same merchant). Wrong code → request a fresh one and use the newest email only."
      }
    },
    {
      "key": "B1",
      "heading": "Step B1 preparation — Sign in as the authorised reviewer",
      "facts": {
        "where": "Admin portal http://127.0.0.1:8080/, signed out; sign-in fields Email or phone, Password, button Login.",
        "do": "enter dev-admin@payment-gateway.local and the handed password, press Login.",
        "enter": "email and password.",
        "see": "lands on /dashboard; header shows role COMPLIANCE, user dev-admin. Left-nav groups: Overview, Reporting, Onboarding, Governance, Operations, Finance, Gateways, Sandbox & Fake Rails, Sandbox Live Mirror, Learning (group names appear uppercase through styling). Governance contains AML Cases, AML Screenings, AML Rules, AML Reports, Reporting Studio, Incidents, Filing Adapters.",
        "meaning": "the authorised reviewer is ready for Step B1.",
        "ifNot": "login fails → verify the email exactly and the handed password; admin login has no MFA for this dev account. Redirected to a workspace without Governance → wrong account."
      }
    },
    {
      "key": "B2",
      "heading": "Step B2 preparation — Open a separate browser profile for the wrong-role staff member",
      "facts": {
        "where": "a separate browser context or private window at http://127.0.0.1:8080/.",
        "do": "sign in with uat.operator@pg.dev and the handed password (button Login).",
        "enter": "email and password.",
        "see": "lands on /dashboard; role OPERATOR, user uat.operator. Left nav has no Governance section and no AML items (observed: Overview, Reporting, Onboarding, Operations, Learning). The operator dashboard \"Open Action Queues\" strip shows an aggregate count only, no case data or links.",
        "meaning": "the wrong-role colleague is ready; keep this session separate from the reviewer session.",
        "ifNot": "uat.operator@pg.dev does not exist after a database reset → BLOCKED for this step: ask the operator to run core-rs admin seed-uat (Phase 4 fixture) and never substitute a wildcard admin. Repeated failed logins 429 → wait for the rate-limit cooldown."
      }
    },
    {
      "key": "B3",
      "heading": "Step B3 preparation — Keep the owning merchant signed in",
      "facts": {
        "where": "Merchant portal session from B0.",
        "do": "open Payments (http://127.0.0.1:8085/portal/payments).",
        "enter": "nothing.",
        "see": "the merchant's own payments table loads (57 records in the seed); each row shows its reference (truncated on screen), rail, provider, status, amount, commission, net, customer and application. The status column uses title case (Created).",
        "meaning": "the third viewpoint is ready to inspect its own row in Step B3.",
        "ifNot": "payments list empty or 403 → the account belongs to another merchant or the session lost authority; sign out and back in, or use the fallback uat.caseb.owner@uat.local."
      }
    }
  ],
  "dataLabHeading": "Data Lab (quick) — one click away",
  "dataLabCopy": {
    "heading": "Data Lab (quick) — one click away",
    "actionLine": "Action page: /data-lab/actions/find-case-b, titled Find one confidential AML case. Banner: Preparation only — Data Lab never performs the behaviour under test. This action is read-only and repeatable; it changes no data.",
    "whatHeading": "What the tester does:",
    "willDoHeading": "What Run will do:",
    "willDo": [
      "Find one seeded confidential open AML case and return only its non-confidential identifiers.",
      "Confirm the owning merchant account and the non-AML OPERATOR account exist.",
      "Pre-fill the reviewer, operator and merchant comparisons for the shared ready check."
    ],
    "facts": {
      "where": "UAT Studio → Data Lab → Find one confidential AML case (/data-lab/actions/find-case-b).",
      "do": "press Preflight and wait until all four checks are green (Preflight passed — ready to run.). This action has no confirmation phrase; then press Run.",
      "enter": "nothing (read-only action; no confirmation phrase; Preflight is still required on the action page before Run enables).",
      "see": "before Run, this preparation screen lists the three lookup results under What Run will do:. After Run succeeds, a result card with non-confidential identifiers only: case id, case reference (AML-…), subject attempt reference (PA-…), owning merchant email, confidential: true, allowed role (COMPLIANCE/MLRO), denied role (OPERATOR), and the completed list:",
      "meaning": "removes the lookup and account check, not the proof: you still sign in by hand at all three viewpoints and perform every comparison yourself.",
      "ifNot": "missing operator/merchant fixture → the result says Blocked with the missing account name; run core-rs admin seed-uat (server-side) or use the By hand accounts; do not substitute a wildcard admin. No confidential case in the seed → report seed missing; do not create data by hand."
    },
    "didForYouHeading": "Data Lab just did these for you:",
    "didForYou": [
      "Found one seeded confidential open AML case and returned only its non-confidential identifiers.",
      "Confirmed the owning merchant account and the non-AML OPERATOR account exist.",
      "Pre-filled the reviewer, operator and merchant comparisons for the shared ready check."
    ]
  },
  "readyHeading": "You are ready when — the same check for both ways",
  "readyIntro": "Both ways end here; all three viewpoints must be visibly ready:",
  "readyLines": [
    "As dev-admin@payment-gateway.local, Governance → AML Cases opens with the AML-CONFIDENTIAL badge and the admin list shows the case row.",
    "As uat.operator@pg.dev, the left nav has no Governance/AML section, and opening http://127.0.0.1:8080/aml/cases lands on Dashboard.",
    "As the owning merchant, the Payments page loads and the payment row for the case's attempt is present."
  ],
  "verifierId": "case-b-lookup",
  "failedLine": "Not ready yet — the case, the accounts or the seed is missing or the AML detail fix is not deployed. Read the red items and fix them, then press Check now again.",
  "notesHeading": "Notes on second runs",
  "notes": "Case B changes no product data unless you reset the merchant password in B0. It is repeatable at any time by signing the three accounts in again. The Data Lab lookup is read-only and repeatable.",
  "lookupReminderHeading": "Case B identifiers found"
};

export const CASE_B_ACTIONS: ActionBlock[] = [
  {
    "id": "case-b-0",
    "title": "Step B0 · Make the owning merchant's sign-in usable (only if its password is unknown)",
    "plate": null,
    "facts": {
      "where": "Merchant portal http://127.0.0.1:8085/ (or :8082), signed out; sign-in link Forgot password?; Maildev http://127.0.0.1:1080/.",
      "do": "follow Recipe R7 exactly (request reset code, wait for newer email, set a private password, sign in, wait for newer Your sign-in code email, enter the 6-digit code). If email is rate-limited, sign in with the fallback account uat.caseb.owner@uat.local (same merchant, handed password).",
      "enter": "merchant email zainab.al.ghariani.foodstuffs.misrata.6.admin@synthv1.ly; 6-digit codes from the newest Maildev emails; your private new password.",
      "see": "signed in at /portal/dashboard with role MERCHANT_ADMIN; header shows the account email/username (not the trade name); the portal navigation shows Sandbox Studio and Sandbox Live Mirror sections alongside the Live portal navigation. Maildev shows emails labelled Reset your password and Your sign-in code; older emails remain in the list.",
      "meaning": "you hold the seat of the person the case concerns without any handed synthetic password.",
      "ifNot": "generic unexpected error occurred on reset (401) → older reset code; wait for a newer-timestamp email. 429 MFA_RATE_LIMITED → respect the cooldown; use the existing code within its 5-minute window or the fallback account. No email arrives → check Maildev is at http://127.0.0.1:1080/ and refresh."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "a newly seeded merchant has no handed password. Forgot password? sends a short-lived reset code to the email on file, caught locally by Maildev. Only the newest code works; an older code returns a generic error and repeated requests are rate-limited. After the password is set, sign-in sends a six-digit email sign-in code; the session is issued only after that code is verified. The fallback MERCHANT_ADMIN account belongs to the same merchant, so the merchant row in Step B3 stays the same if email delivery is throttled."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "POST /api/v1/merchant/auth/password/forgot queues the reset email; POST /api/v1/merchant/auth/password/reset accepts the newest code and sets the private password; POST /api/v1/merchant/auth/login answers mfaRequired: true and queues the LOGIN_MFA email without issuing a session; POST /api/v1/merchant/auth/mfa/verify with the six-digit code returns the merchant session with role MERCHANT_ADMIN. Maildev GET http://127.0.0.1:1080/ shows the newest message; older codes fail and repeated attempts answer 429 MFA_RATE_LIMITED. Sources: backend-rs/bins/core-rs/src/routes/merchant/auth_writes.rs; backend-rs/bins/merchant-edge/src/routes.rs; scripts/local-mail-sink.py."
      }
    ],
    "obstacles": [
      "The synthetic merchant's password is unknown. Use Recipe R7 (Forgot password + Maildev) or the handed fallback uat.caseb.owner@uat.local (same merchant). Never write the password in a file or screenshot.",
      "Merchant email sign-in codes can rate-limit after repeated retries. Wait for newer Maildev timestamps and respect the cooldown; the fallback account avoids the email loop."
    ],
    "verifierIds": []
  },
  {
    "id": "case-b-1",
    "title": "Step B1 · See the confidential file as the authorised reviewer",
    "plate": "Red confidential room",
    "facts": {
      "where": "Admin portal http://127.0.0.1:8080/, signed in as dev-admin@payment-gateway.local. Menu Governance → AML Cases; direct link http://127.0.0.1:8080/aml/cases.",
      "do": "open AML Cases. In the search box type AML-00021565 and press Enter (or clear filters and scan the 5 open rows). Then press Review on the AML-00021565 row to open the details drawer.",
      "enter": "the case reference AML-00021565 if you use search.",
      "see": "page header AML Cases with badge AML-CONFIDENTIAL and warning AML-CONFIDENTIAL · This queue is restricted to Compliance, MLRO and authorised AML reviewers. Never disclose case details to the merchant or payer. The AML case queue table has columns Case, Subject, Severity, Status, Rule, Amount, SLA due, Reviewer, Review. The row shows AML-00021565, subject زينب الغرياني للمواد الغذائية - مصراتة, PA-MXVMDH1X-9D1A69552A, severity High, status In Review, rule AML-SINGLE-LARGE-SYNTHV1 (subtitle Single large transaction), amount 19,530.000 LYD, SLA Overdue, reviewer email, action Review. Opening Review (after WP-05) opens a drawer titled AML-00021565 with sections Case context, Investigation context, Confidential evidence and Propose resolution; the context shows a Confidential row with confidential: true, a Trigger reason row reading AML_RULE:AML-SINGLE-LARGE-SYNTHV1 and a Reviewer notes row (the API reviewerNotes value, shown as — when empty). Do not click Propose resolution or submit anything.",
      "meaning": "the authorised reviewer can see confidential AML data; this is the control that makes the two refusals below meaningful. reviewer_notes is a confidential field: confirm its presence/value here and confirm it is absent in Step B3.",
      "ifNot": "redirected to Dashboard with toast you are not allowed to access this resource → wrong account (the operator has no AML access); sign in as dev-admin. Search returns 0 rows but the unfiltered list contains the case → WP-05 case-ref search mapping is not deployed; clear the search and scan the 5 open rows. Review returns HTTP 500 SERVER_ERROR / toast Internal server error → WP-05 ref_type::text fix is not deployed; the queue row still proves authorised visibility but the detail fields cannot be compared — report the 500 and continue to Step B2/B3, marking B4 detail check blocked. A fresh empty database has no cases → report seed missing, do not invent one."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "the AML queue is confidentiality-gated at the admin edge (session role/authority must include COMPLIANCE, MLRO, aml:read or aml:write) and again in core (has_confidential_aml_access). The list does not read the hold journal entry, so it worked even while the detail route failed on the JournalRefType enum decode (ref_type missing ::text). After WP-05 both read the enum as text and the search mapping includes the computed case reference (AML- padded digits) so searching AML-00021565 returns the row."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/admin/aml/cases?page=1&pageSize=50 → includes {\"id\":\"10be6c18-d37b-747e-8889-000000021565\",\"caseRef\":\"AML-00021565\",\"confidential\":true,\"status\":\"IN_REVIEW\",\"severity\":\"HIGH\",…}; GET /api/v1/admin/aml/cases?search=AML-00021565 → same row after WP-05; GET /api/v1/admin/aml/cases/<id> → HTTP 200 after WP-05, with triggerReason: \"AML_RULE:AML-SINGLE-LARGE-SYNTHV1\", reviewerNotes: null|<text>, and holdJournalEntry.refType as a string. DB row: IN_REVIEW | HIGH | t | AML_RULE:AML-SINGLE-LARGE-SYNTHV1 plus reviewer_notes. Sources: backend-rs/bins/core-rs/src/routes/admin_aml.rs:1-15,334-363,1204-1214; backend-rs/bins/admin-edge/src/routes.rs:933-943; backend-rs/bins/core-rs/src/routes/admin_aml/list.rs."
      }
    ],
    "obstacles": [
      "AML case detail returned HTTP 500. Fixed by WP-05: admin_aml.rs:1204 selects ref_type::text AS ref_type and decodes a string; a Rust test covers a case with a hold journal entry. If you still see 500, the fix is not deployed.",
      "AML queue search by AML-00021565 returned 0 rows. Fixed by WP-05: the cases list search includes the computed case reference mapping; a Rust test covers it. Until deployed, scan the 5-row open queue.",
      "Old menu label joining AML and Compliance is wrong. The left-nav group is Governance (rendered uppercase); the page is AML Cases."
    ],
    "verifierIds": [
      "case-b-reviewer-list",
      "case-b-reviewer-detail"
    ]
  },
  {
    "id": "case-b-2",
    "title": "Step B2 · Try to see it as the wrong-role staff member",
    "plate": "Role badge lock",
    "facts": {
      "where": "the separate browser profile from preparation, signed in as uat.operator@pg.dev (role OPERATOR) at Admin portal http://127.0.0.1:8080/. Direct link under test: http://127.0.0.1:8080/aml/cases. API calls use the same operator session token (kept in memory; never paste it into a file). The server-side verifier runs the same calls with the operator's server-held session, so you do not need to copy the browser token.",
      "do": "first look at the left navigation; then type http://127.0.0.1:8080/aml/cases into the address bar and press Enter. Then press Check now on the read-only card below, which calls the three AML endpoints and the operator-cases endpoint as the operator account.",
      "enter": "the direct address; nothing else.",
      "see": "the left nav has no Governance section and no AML links (observed groups for this account: Overview, Reporting, Onboarding, Operations, Learning). Typing the direct URL lands on Dashboard (/dashboard) with toast you are not allowed to access this resource and zero page errors. The read-only check reports: GET /api/v1/admin/aml/cases/<id>, GET /api/v1/admin/aml/cases and GET /api/v1/admin/aml/rules each HTTP 403 with body {\"code\":\"EDGE_AUTHORITY_DENIED\",\"message\":\"The supplied administrative session does not carry the required authority\",\"details\":{\"required\":[\"COMPLIANCE\",\"MLRO\",\"aml:read\",\"aml:write\"]}}; GET /api/v1/admin/operator-cases/<caseId> returns HTTP 404 {\"code\":\"OPERATOR_CASE_NOT_FOUND\",\"message\":\"The operator case does not exist\"}.",
      "meaning": "wrong-role staff cannot read confidential AML data through the menu, the direct route, the AML API or the ordinary operator-case endpoint; the refusal happens at the edge and in core policy, not only by hiding a link.",
      "ifNot": "the operator sees AML pages or any AML call returns 200 → P1 confidentiality bug: record the account, role, authorities and response body and stop. Operator account missing after a reset → BLOCKED; the deploy fixture core-rs admin seed-uat must create it; do not substitute a wildcard admin. Operator dashboard shows an aggregate count of AML cases (not case data) — that is observed; do not treat the count as access."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "the admin edge refuses /api/v1/admin/aml/* unless the session carries one of COMPLIANCE, MLRO, aml:read, aml:write; core repeats the confidentiality check on every AML read. Ordinary operator cases store confidential AML case types with confidentiality AML; the operator-case API hides them (404) and refuses confidential case types with 403 CASE_CONFIDENTIAL."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "operator GET /api/v1/admin/aml/cases/<id> → 403 with the required array above; same status for cases list and rules; operator-cases → 404 OPERATOR_CASE_NOT_FOUND. Source: backend-rs/bins/admin-edge/src/routes.rs:933-943; core-rs/src/routes/admin_aml.rs:334-363; core-rs/src/routes/admin_operations/operator_cases.rs:8,969-972."
      }
    ],
    "obstacles": [
      "uat.operator@pg.dev is not created by a fresh database reset unless the deploy fixture runs. WP-03 adds core-rs admin seed-uat; do not replace it with a wildcard admin."
    ],
    "verifierIds": [
      "case-b-operator-denied"
    ]
  },
  {
    "id": "case-b-3",
    "title": "Step B3 · Look as the merchant it concerns",
    "plate": "One-way mirror",
    "facts": {
      "where": "Merchant portal http://127.0.0.1:8085/ (alias :8082), signed in as the owning merchant from B0 (or the fallback uat.caseb.owner@uat.local). Menu Commerce → Payments; direct link http://127.0.0.1:8085/portal/payments. Read-only verification uses the server-held merchant session for the same merchant.",
      "do": "open Payments; find the row whose reference begins PA-MXVMDH1X-9D1A69… (row 7 on page 1 in the 57-record seed; the table truncates the reference). If the table has a search box, type the full reference PA-MXVMDH1X-9D1A69552A and read the filtered row. Read the row's status, amount, commission, net and customer. Then press Check now on the card below (it reads the merchant API row and tries the admin AML API with the merchant session).",
      "enter": "the reference PA-MXVMDH1X-9D1A69552A if you search.",
      "see": "the row shows Created (status column), amount 19,530.000 LYD, commission 585.900 LYD, net 18,944.100 LYD, customer 094****863, application 10be6c18-d37b-…, and no drawer opens when clicked. The merchant screen displays only Created; it does not render AML_HOLD anywhere. The API response that fed the page (GET /api/v1/merchant/payments?page=1&pageSize=200) contains {\"reference\":\"PA-MXVMDH1X-9D1A69552A\",\"status\":\"CREATED\",\"substatus\":\"AML_HOLD\",\"customerLabel\":\"094****863\"} and normal fields only (id, timestamps, reference, linkId, applicationId, merchantId, railId, routeId, env, mode, subMode, status, substatus, gatewayReference, providerReference, networkReference, providerSource, providerEnvironment, requestedAmount, surchargeAmount, totalChargedAmount, settledAmount, platformCommissionAmount, netMerchantAmount, feeBearer, settlementTarget, currency, expiresAt, terminalAt, railCode, amount, commission, net, customerLabel, confirmedAt). It contains no caseRef, caseId, triggerReason, reviewerNotes, confidential, severity or evidence keys. Calling the admin AML API with the merchant session gives HTTP 401 AUTH_INVALID at the admin door and HTTP 404 NOT_FOUND at the merchant edge. The merchant's /portal/reports route is denied (you are not allowed to access this resource) in the seed; the server verifier checks report-template exclusion or reports it NOT VERIFIED in UI.",
      "meaning": "the person the case is about sees only that their own payment is held; the confidential evidence, triggering rule and reviewer notes stay hidden, honouring the do-not-tip-off rule.",
      "ifNot": "the merchant sees case notes, the rule name or reviewer fields, or gets 200 from an admin AML route → P1 confidentiality bug: record the keys/endpoint and stop. Row not found → check the reference begins PA-MXVMDH1X-9D1A69552A; the payment is CREATED, not SUCCEEDED. 429 MFA_RATE_LIMITED on sign-in → cooldown / fallback account."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "the merchant payments read selects a fixed merchant column list and never joins the confidential AML tables; the tipping-off guard blocks AML variables, case references and confidentiality markers from any notification or message to a merchant or buyer. The merchant UI never fetches or renders the substatus; it is present on the API row for internal state and for the platform, not for display. The admin boundary refuses a merchant-audience token; the merchant edge has no admin AML route at all."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "merchant API row above; admin-edge with merchant token → 401 {\"code\":\"AUTH_INVALID\",\"message\":\"The administrative session is invalid or expired\"}; merchant-edge /api/v1/admin/aml/cases/<id> → 404 {\"code\":\"NOT_FOUND\",\"message\":\"No route matches GET /api/v1/admin/aml/cases/…\"}; merchant report templates flagged requires_confidential_aml filtered out (core-rs/src/routes/merchant/report_catalog.rs:1554-1559, report_writes.rs:4829); tipping-off guard backend-rs/crates/pg-domain-comms/src/tipping_off.rs:66-84,146-205. Sources: core-rs/src/routes/merchant/commerce.rs payments list; merchant-front/src/pages/payments/index.tsx (displays status only)."
      }
    ],
    "obstacles": [
      "The merchant screen shows only Created; the API row carries substatus: \"AML_HOLD\". The UAT never claims a UI badge that does not exist. If a future product change adds a badge, update this screen only with owner approval."
    ],
    "verifierIds": [
      "case-b-merchant-row"
    ]
  },
  {
    "id": "case-b-4",
    "title": "Step B4 · Confirm the same record behind two different views",
    "plate": "Marker on the payment",
    "facts": {
      "where": "Admin portal http://127.0.0.1:8080/aml/cases, signed in again as dev-admin@payment-gateway.local; plus the read-only comparison card below. No database client is needed.",
      "do": "look again at the AML-00021565 row in AML Cases and read its badge, status, severity, rule, amount and the detail fields when you press Review (B1). Then press Check now on the card below, which compares the reviewer detail and the merchant row from the real APIs.",
      "enter": "nothing.",
      "see": "the Admin row shows In Review, High, AML-SINGLE-LARGE-SYNTHV1, 19,530.000 LYD and the page-level AML-CONFIDENTIAL badge/banner; the case detail (after WP-05) shows a Confidential row with confidential: true, Trigger reason reading AML_RULE:AML-SINGLE-LARGE-SYNTHV1, a Reviewer notes row (the API reviewerNotes value, shown as — when empty), the subject attempt PA-MXVMDH1X-9D1A69552A and the hold journal entry reference text. The merchant row from B3 contains none of these keys. The verifier reports both sides and confirms they refer to the same subject attempt reference.",
      "meaning": "it is the same record: confidential and visible to the authorised reviewer, stripped to an ordinary on-hold payment row for the owning merchant.",
      "ifNot": "the reviewer detail returns 500 or search returns 0 → WP-05 not deployed: record it and mark this step blocked for detail fields; the list vs merchant contrast still holds. The merchant response carries any extra AML field → log a confidentiality defect and stop. A database row shows confidential = false → pick another confidential case from the queue and report seed drift."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "confidential is a column on aml_cases; case_ref is computed by the API from the row id/number (AML- + zero-padded digits), not stored as a column. trigger_reason is AML_RULE:<rule code> for a rule-opened case. reviewer_notes is nullable and only ever returned to a confidential AML reader. The merchant API never selects those columns."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "pick one case: GET /api/v1/admin/aml/cases/<id> (reviewer) vs GET /api/v1/merchant/payments?page=1&pageSize=200 (merchant) — reviewer keys include confidential,triggerReason,reviewerNotes; merchant row has none of them. Seed DB check (optional, read-only only if you have access): select id, subject_id, status, severity, confidential, trigger_reason, reviewer_notes from aml_cases where id = '10be6c18-d37b-747e-8889-000000021565'; → IN_REVIEW | HIGH | t | AML_RULE:AML-SINGLE-LARGE-SYNTHV1 | ‹null or text›. Sources: core-rs/src/routes/admin_aml.rs; schema-snapshot.sql (aml_cases); core-rs/src/routes/merchant/commerce.rs."
      }
    ],
    "obstacles": [],
    "verifierIds": [
      "case-b-same-record"
    ]
  }
];
