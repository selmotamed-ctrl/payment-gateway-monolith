// UAT Studio v3.2 Check Now verifier specs (added for authored chapters).
// Kept separate from the legacy L5 40-verifier catalog so legacy compatibility tests stay intact.
import type { VerifierSpec } from "./l5/types.ts";

export const V3_VERIFIER_SPECS: Record<string, VerifierSpec> = {
  "v3-registration": {
    checkId: "v3-registration",
    params: [],
    requiredParams: [],
    expected: ["The Merchant Portal reports email, registration and password reset enabled with no maintenance or suspension."],
    failedReason: "Registration or password recovery is unavailable.",
    failedFixHint: "Check the public maintenance message and test email channel with the operator.",
  },
  "v3-join-submitted": {
    checkId: "v3-join-submitted",
    params: ["joinRequestId"],
    requiredParams: ["joinRequestId"],
    expected: ["This self-service request is submitted or in review, with an active owner, saved payout details and clean uploads for every required type."],
    failedReason: "The request or its saved evidence does not match the submission.",
    failedFixHint: "Open the same request in Admin and compare the channel, state, owners and required document types.",
  },
  "v3-join-approved": {
    checkId: "v3-join-approved",
    params: ["joinRequestId"],
    requiredParams: ["joinRequestId"],
    expected: ["The request was approved through an executed approval with a different checker. Its merchant is active and verified."],
    failedReason: "The selected request has no completed independent approval and activation.",
    failedFixHint: "Check the approval ID and status. A direct decision cannot prove the two-person path.",
  },
  "v3-kyb-accepted": {
    checkId: "v3-kyb-accepted",
    params: ["joinRequestId", "documentId"],
    requiredParams: ["joinRequestId", "documentId"],
    expected: ["The selected document belongs to the request, is clean, available, accepted by a reviewer and has a current expiry date."],
    failedReason: "The document is unrelated, unreviewed, unavailable, unsafe or out of date.",
    failedFixHint: "Check the two IDs and review the expiry, file and decision badges in KYB Review.",
  },
  "v3-merchant-workspace": {
    checkId: "v3-merchant-workspace",
    params: ["merchantId", "walletId"],
    requiredParams: ["merchantId", "walletId"],
    expected: ["The active verified shop owns the active LYD wallet and has an active application assigned to it."],
    failedReason: "The shop and wallet are not ready for this exercise.",
    failedFixHint: "Compare the full IDs in Admin. Check the activation decision and the application's assigned wallet.",
  },
  "v3-app-wallet": {
    checkId: "v3-app-wallet",
    params: ["merchantId", "applicationId", "walletId"],
    requiredParams: ["merchantId", "applicationId", "walletId"],
    expected: ["The active application and active LYD wallet both belong to the selected merchant. The application settles to that exact wallet."],
    failedReason: "The application and wallet do not match the selected merchant and assignment.",
    failedFixHint: "Copy all three IDs again from the same merchant, application drawer and wallet page.",
  },
  "v3-report-catalog": {
    checkId: "v3-report-catalog",
    params: ["reportCode"],
    requiredParams: ["reportCode"],
    expected: ["The reader sees the exact published report code with a positive version and a supported default language."],
    failedReason: "The published report or its language metadata could not be verified.",
    failedFixHint: "Compare Copy code with the published catalog. Ask the operator to check reader visibility if the audiences differ.",
  },
  "v3-currency-sync": {
    checkId: "v3-currency-sync",
    params: [],
    requiredParams: [],
    expected: ["The latest Sandbox REFERENCE_SYNC is a pgctl currencies-only merge with positive rows, no skips and a one-step increase to the current revision."],
    failedReason: "Recent Sandbox audits do not show the required currency merge at the current revision.",
    failedFixHint: "Compare the command summary and Admin revision. Check for another operator's sync or skipped tables before considering another run.",
  },
  "v3-communication": {
    checkId: "v3-communication",
    params: [],
    requiredParams: [],
    expected: ["Sandbox email, SMS and Google sign-in are enabled and configured. Active English and Arabic email bodies share a template code."],
    failedReason: "The observed configuration does not meet the step requirements.",
    failedFixHint: "Check Missing fields and the active languages for the same email code.",
  },
  "v3-shop-reader": {
    checkId: "v3-shop-reader",
    params: [],
    requiredParams: [],
    expected: ["The active custom uat_shop_reader role grants merchant:read alone, has no default maker or checker flags or pending change and has exactly one assigned user."],
    failedReason: "The observed configuration does not meet the step requirements.",
    failedFixHint: "Check the role slug, authority list, assigned users and both approval decisions.",
  },
  "v3-edfali-chain": {
    checkId: "v3-edfali-chain",
    params: [],
    requiredParams: [],
    expected: ["The active Edfali version links an enabled Sandbox environment, API key method, five flows, LYD OTP rail, active route and verified credentials."],
    failedReason: "The Sandbox connection does not match the expected seeded configuration.",
    failedFixHint: "Compare the active version and rail with the route. Inspect the credential status without rotating keys.",
  },
  "v3-sandbox-routes": {
    checkId: "v3-sandbox-routes",
    params: [],
    requiredParams: [],
    expected: ["All twenty expected Sandbox checkout pairs have one active emulator route with verified credentials and a reported health state."],
    failedReason: "The Sandbox connection does not match the expected seeded configuration.",
    failedFixHint: "Compare the listed gateway codes with the Sandbox route inventory and inspect health separately.",
  },
  "v3-connector-draft": {
    checkId: "v3-connector-draft",
    params: [],
    requiredParams: [],
    expected: ["Sandbox uat_edfali v1 is a draft with API key authentication, an enabled environment, linked uat_mobile rail, both payer inputs and five populated flows."],
    failedReason: "The recorded connector draft evidence does not match this exercise.",
    failedFixHint: "Check the exact gateway code and plane, then compare the observed result with the walkthrough before retrying.",
  },
  "v3-connector-import": {
    checkId: "v3-connector-import",
    params: [],
    requiredParams: [],
    expected: ["The ordinary test Admin catalog contains an unpublished uat_ai_review v1 draft."],
    failedReason: "The recorded connector import evidence does not match this exercise.",
    failedFixHint: "Check the exact gateway code and plane, then compare the observed result with the walkthrough before retrying.",
  },
  "v3-connector-credential": {
    checkId: "v3-connector-credential",
    params: [],
    requiredParams: [],
    expected: ["The Sandbox uat_edfali v1 connection includes a verified Sandbox credential."],
    failedReason: "The recorded connector credential evidence does not match this exercise.",
    failedFixHint: "Check the exact gateway code and plane, then compare the observed result with the walkthrough before retrying.",
  },
  "v3-connector-release": {
    checkId: "v3-connector-release",
    params: [],
    requiredParams: [],
    expected: ["The active Sandbox uat_edfali v2 points back to v1, has verified credentials and passes all twelve gates."],
    failedReason: "The recorded connector release evidence does not match this exercise.",
    failedFixHint: "Check the exact gateway code and plane, then compare the observed result with the walkthrough before retrying.",
  },
  "v3-connector-sale": {
    checkId: "v3-connector-sale",
    params: ["reference"],
    requiredParams: ["reference"],
    expected: ["The uat_mobile sale used uat_edfali, settled 25.000 LYD at the simulated Edfali bank and produced one balanced five-line journal."],
    failedReason: "The recorded connector sale evidence does not match this exercise.",
    failedFixHint: "Check the exact gateway code and plane, then compare the observed result with the walkthrough before retrying.",
  },
  "v3-stack-health": {
    checkId: "v3-stack-health",
    params: [],
    requiredParams: [],
    expected: [
      "Admin edge /health, Merchant edge /health, Checkout edge /health and Fake Rails /health answer HTTP 200 with status ok; Fake Rails reports executionPlane SANDBOX and ready true; Sandbox overview reports plane SANDBOX with reference.ready true and fakeRails.ok true; object-storage summary health.ok is true; backup overview reports configured, daemonReachable, healthy and walArchiveHealthy all true.",
    ],
    failedReason:
      "One of the deployed services did not answer its health probe cleanly, or the Sandbox reference catalog / object-storage / backup health flags were not true.",
    failedFixHint:
      "Check the named service on the test server (admin/merchant/checkout edge, Fake Rails, object-storage daemon, backup daemon, Sandbox core) and press Check now again.",
  },
  "v3-admin-session": {
    checkId: "v3-admin-session",
    params: [],
    requiredParams: [],
    expected: [
      "GET /api/v1/admin/auth/me answers HTTP 200 with an authenticated staff principal whose role is a non-empty string, proving the Admin edge sign-in and session-token path works for the server-held verifier account (MFA off).",
    ],
    failedReason:
      "The Admin edge /auth/me call did not return HTTP 200 with an authenticated staff principal and role.",
    failedFixHint:
      "Check the Admin edge and the server-held UAT verifier account credentials, then press Check now again.",
  },
  "v3-sandbox-demo-workspace": {
    checkId: "v3-sandbox-demo-workspace",
    params: ["merchantId"],
    requiredParams: [],
    expected: [
      "Sandbox overview reports plane SANDBOX, reference.ready true and fakeRails.ok true; a Sandbox merchant overview reports at least 1 wallet, at least 1 LYD wallet, at least 1 application and at least 3 payment links. An optional merchantId checks that specific merchant; otherwise the verifier auto-resolves dev-merchant's Sandbox merchant (same merchant ID, usually named Sandbox Merchant <first 8 chars>) when present, else the lab merchant Sandbox Merchant 0192f6a0 (0192f6a0-1111-7111-8111-111111111111), and reports the verified merchant ID and name in its evidence.",
    ],
    failedReason:
      "The Sandbox demo workspace is not seeded for the dev-merchant Sandbox merchant, the lab merchant, or the requested merchantId (missing wallet/application/links), or the Sandbox overview did not report plane SANDBOX with ready reference and Fake Rails health.",
    failedFixHint:
      "Seed the demo workspace by hand on Merchant Portal -> Sandbox Overview (/portal/sandbox/overview) using Seed demo workspace, or Admin Sandbox Merchants row Actions -> Seed demo workspace, or Data Lab dl-sbx-seed-demo (targets Sandbox Merchant 0192f6a0), then press Check now again.",
  },
  "v3-dev-merchant-scope": {
    checkId: "v3-dev-merchant-scope",
    params: [],
    requiredParams: [],
    expected: [
      "The practice merchant account dev-merchant@payment-gateway.local exists and its appScopeIds is empty (unscoped), proving the non-production deploy setting DEV_MERCHANT_UNSCOPED=true was applied by the dev-users bootstrap so Create link in Sandbox Checkout Links can create custom Sandbox payment links.",
    ],
    failedReason:
      "The practice merchant account dev-merchant@payment-gateway.local is missing or still scoped to a Live application (non-empty appScopeIds); Create link in Sandbox Checkout Links will answer 403 APP_SCOPE_VIOLATION for the Sandbox application.",
    failedFixHint:
      "Ask the operator to set DEV_MERCHANT_UNSCOPED=true in the non-production deploy config and apply the dev-users bootstrap (core-rs admin dev-users), then sign in to the Merchant portal again and press Check now. Do not edit user scope rows by hand.",
  },
  "v3-payment-settled-balanced": {
    checkId: "v3-payment-settled-balanced",
    params: ["reference"],
    requiredParams: ["reference"],
    expected: [
      "The Sandbox attempt with the supplied PA- reference is SUCCEEDED for 25.0000 LYD with a ledger entry; exactly 1 balanced journal entry exists for the attempt with 5 lines (GATEWAY_CLEARING debit 25.0000, GATEWAY_FEE_EXPENSE debit 0.3000, MERCHANT_WALLET credit 24.2500, PLATFORM_INCOME credit 0.7500, GATEWAY_FEE_ACCRUAL credit 0.3000, totals 25.3000, description Platform-held confirmation with gateway fee accrual); Fake Rails holds exactly one PAID Edfali transaction with the full reference and 25.0000 LYD settled.",
    ],
    failedReason:
      "The referenced payment is not succeeded, its journal entry is missing or unbalanced, or the Fake Rails transaction does not show one PAID row with settled_amount_lyd 25.0000.",
    failedFixHint:
      "Paste the exact PA- Payment Reference from the Payment Complete receipt, confirm the Sandbox payment settled, and press Check now again.",
  },
  "v3-four-way-match": {
    checkId: "v3-four-way-match",
    params: ["reference"],
    requiredParams: ["reference"],
    expected: [
      "The Sandbox attempt with the supplied PA- reference is SUCCEEDED for 25.0000 LYD with ledger entry and attemptGroup.successCount 1; the link has exactly 1 attempt row; exactly 1 balanced 5-line journal entry totals 25.3000 LYD with description Platform-held confirmation with gateway fee accrual; Fake Rails holds exactly one PAID Edfali transaction with the full reference and 25.0000 LYD settled.",
    ],
    failedReason:
      "The same payment does not agree across the Sandbox attempt, its link's single attempt row, the balanced 5-line journal entry and the single PAID Fake Rails transaction.",
    failedFixHint:
      "Use the exact PA- Payment Reference for the settled Sandbox payment, wait for the ledger entry if the bank was just approved, and press Check now again.",
  },
  "v3-admin-dashboard": {
    checkId: "v3-admin-dashboard",
    params: [],
    requiredParams: [],
    expected: [
      "GET /api/v1/admin/stats/overview?period=7d&currency=LYD answers HTTP 200 with numeric attemptsTotal, grossVolume, unknownBacklog, merchantsActive, approvalPending, operatorOpen and a routeHealth object; GET /api/v1/admin/finance/invariant-check answers HTTP 200 with ok true and drift 0.0000 (leftSide equals rightSide).",
    ],
    failedReason:
      "The Live dashboard overview did not return the KPI fields, or the Live ledger invariant check was not ok with zero drift.",
    failedFixHint:
      "Check the Admin edge, core Live stats and ledger invariant endpoint, then press Check now again.",
  },
  "v3-aml-screenings": {
    checkId: "v3-aml-screenings",
    params: [],
    requiredParams: [],
    expected: [
      "GET /api/v1/admin/aml/screenings/summary answers HTTP 200 with numeric total, screened24h and unresolvedMatches and a byResult object; GET /api/v1/admin/aml/screenings?page=1&pageSize=5 answers HTTP 200 with a nonempty screenings array and a numeric total. Every row must have a known result, provider and screening time.",
    ],
    failedReason:
      "The screening summary or queue did not return the expected fields. The page may be loading, or the AML query is not answering.",
    failedFixHint:
      "Press Refresh on AML Screenings, confirm your account holds AML authority, then press Check now again.",
  },
};
