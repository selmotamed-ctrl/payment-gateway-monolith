// UAT Studio v3.2 Check Now verifier specs (added for authored chapters).
// Kept separate from the legacy L5 40-verifier catalog so legacy compatibility tests stay intact.
import type { VerifierSpec } from "./l5/types.ts";

export const V3_VERIFIER_SPECS: Record<string, VerifierSpec> = {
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
      "The Sandbox attempt with the supplied PA- reference is SUCCEEDED for 25.0000 LYD with a ledger entry; exactly 1 balanced journal entry exists for the attempt with 5 lines (GATEWAY_CLEARING debit 25.0000, GATEWAY_FEE_EXPENSE debit 0.3000, MERCHANT_WALLET credit 24.2500, PLATFORM_INCOME credit 0.7500, GATEWAY_FEE_ACCRUAL credit 0.3000, totals 25.3000, description Platform-held confirmation with gateway fee accrual); Fake Rails holds exactly 1 transaction for the reference in status PAID with settled_amount_lyd 25.0000.",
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
      "The Sandbox attempt with the supplied PA- reference is SUCCEEDED for 25.0000 LYD with ledger entry and attemptGroup.successCount 1; the link has exactly 1 attempt row; exactly 1 balanced 5-line journal entry totals 25.3000 LYD with description Platform-held confirmation with gateway fee accrual; Fake Rails holds exactly 1 transaction for the reference in status PAID with settled_amount_lyd 25.0000.",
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
};
