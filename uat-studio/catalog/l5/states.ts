import type { StatesContent } from "./types.ts";

// Transcribed verbatim from design/16-uat-redesign/build/screens/09-states.md.
export const STATES_CONTENT: StatesContent = {
  "h1": "If something goes wrong",
  "lead": "Read the exact label the server or product app showed, find it below, and follow the one fix. If a failure names a money defect, record the ids and stop — do not retry money steps.",
  "statusLines": [
    "Passed. The server read the real state and every expected fact matched.",
    "Failed. The server read the real state and one or more expected facts did not match. Read the observed lines below, fix the cause, then press Check now again.",
    "Blocked. The check could not run. Read the reason and fix, then press Check now again.",
    "NOT VERIFIED. This cannot be checked from this seat on this test server. It is not a pass."
  ],
  "states": [
    {
      "label": "Passed",
      "meaning": "The server read the real state and every expected fact matched.",
      "advice": "Continue to the next action. No manual tick is needed or possible."
    },
    {
      "label": "Failed",
      "meaning": "The product answered and at least one expected fact did not match.",
      "advice": "Read the observed lines. They show the live status/values the server saw. Fix the cause (almost always a preparation action), then press Check now again."
    },
    {
      "label": "Blocked",
      "meaning": "The check could not run: missing server credential, product service unreachable, or wrong plane.",
      "advice": "Read the reason and fix line. If it names a missing credential or seed fixture, report it to the operator; do not substitute a wildcard admin or paste a token."
    },
    {
      "label": "NOT VERIFIED",
      "meaning": "The check is intentionally impossible from this seat on this host (for example direct mTLS health, two-host restore drill, client-only Guide counts).",
      "advice": "It is not a pass and not a failure. Record it as NOT VERIFIED in Notes; never claim it passed."
    }
  ],
  "wording": [
    {
      "text": "Missing server credential: UAT_DATA_LAB_PASSWORD (systemd LoadCredential uat_data_lab_password). Ask the operator to redeploy the UAT service with the credential.",
      "fix": "The UAT service was deployed without its Data Lab credential. Operator fix: deploy with WP-03 pgctl up/deploy.sh; no browser workaround."
    },
    {
      "text": "Admin login failed for uat.datalab@pg.dev (HTTP 401 AUTH_INVALID). Check the credential value and that the Admin edge is reachable on 127.0.0.1:4101.",
      "fix": "Credential value wrong or Admin edge down. Check http://127.0.0.1:4101/health returns 200 and uat.datalab@pg.dev exists (core-rs admin seed-uat). Do not use dev-admin as a workaround."
    },
    {
      "text": "Merchant login failed for uat.caseb.owner@uat.local (HTTP 401 AUTH_INVALID). Check the credential value and that the Merchant edge is reachable on 127.0.0.1:4102.",
      "fix": "Credential value wrong or Merchant edge down; check the Merchant edge health and the seeded Case B owner account."
    },
    {
      "text": "The admin sandbox overview did not report plane SANDBOX. Stop; do not run preparation against another plane.",
      "fix": "The core is on the wrong plane or the Sandbox pool is unconfigured (503 SANDBOX_NODE_UNAVAILABLE). Stop; report."
    },
    {
      "text": "Preflight failed — Run is disabled until the failed check is fixed.",
      "fix": "A preflight check returned false. Fix the named check, press Preflight again."
    },
    {
      "text": "Not ready yet — the bank is not quiet, or the link is not a fresh 125.0000 LYD Sandbox link.",
      "fix": "Either Edfali is not on timeout_on_confirm (run R3) or the link is not a fresh payable 125.0000 LYD Sandbox link (run R1/R2 or Data Lab prepare)."
    },
    {
      "text": "attempt is VERIFYING: the poll-race fix from WP-08 is not deployed or a concurrent inquiry won.",
      "fix": "The server saw VERIFYING instead of UNKNOWN after the confirm timeout. Record it in Notes; do not resend confirm. Continue with no-charge checks if the bank holds 125.0000 and there are 0 journal entries."
    },
    {
      "text": "No ledger entry for the attempt; Fake Rails holds 125.0000 LYD in status AWAITING_ACTION.",
      "fix": "Expected state after a timeout; not an error."
    },
    {
      "text": "A second journal entry or attempt exists.",
      "fix": "P0 money defect. Record link key, attempt id, both entry ids, time; stop; do not retry."
    },
    {
      "text": "AML detail returned HTTP 500 (SERVER_ERROR).",
      "fix": "WP-05 not deployed (enum decode ref_type). Use the queue row as visibility proof and report it; do not claim the drawer worked."
    },
    {
      "text": "Search returned 0 rows for AML-00021565.",
      "fix": "WP-05 case-ref mapping not deployed; clear filters and scan the 5-row open queue; report it."
    },
    {
      "text": "AML screen visible to OPERATOR or API returned 200.",
      "fix": "P1 confidentiality defect. Record account, role, authorities, response body; stop."
    },
    {
      "text": "Merchant API row returns confidential keys.",
      "fix": "P1 confidentiality defect. Record keys and endpoint; stop."
    },
    {
      "text": "Redirected to the old hardcoded loopback host on port 5103 or status page shows Network error.",
      "fix": "WP-06 return/status fix not deployed. Verify through GET /api/v1/pay/<linkKey>/logs/<attemptId> and the journal verifier; report it."
    },
    {
      "text": "429 MFA_RATE_LIMITED.",
      "fix": "Too many verification codes requested. Wait for the cooldown; use the newest Maildev email; for Case B you may use the handed fallback merchant account uat.caseb.owner@uat.local."
    },
    {
      "text": "Please login again / 401 on a product portal.",
      "fix": "Session expired or wrong audience. Sign in again by hand in that portal; the UAT never signs you in and never stores sessions."
    },
    {
      "text": "PAYMENT_LINK_NOT_AVAILABLE / PAYMENT_LINK_NOT_FOUND.",
      "fix": "The link is used, expired, cancelled or on another plane. Get a fresh Sandbox link with R1/R2 or Data Lab prepare."
    },
    {
      "text": "PAYMENT_ATTEMPT_NOT_FOUND on Admin inquire for a Sandbox attempt.",
      "fix": "Expected: the admin inquiry route sees Live attempts only. Use the Checkout status page (/pay/status) or GET /api/v1/return/<reference>."
    },
    {
      "text": "HTTP 403 EDGE_AUTHORITY_DENIED with required [\"COMPLIANCE\",\"MLRO\",\"aml:read\",\"aml:write\"].",
      "fix": "Correct refusal for the wrong-role staff account; not a bug in Case B."
    },
    {
      "text": "XLSX_PARSER_UNAVAILABLE.",
      "fix": "Product limit: Excel statement upload is unavailable; use CSV, MT940 or CAMT.053."
    },
    {
      "text": "501 SERVER_PDF_NOT_CONFIGURED.",
      "fix": "Product limit: no server-side PDF renderer; reports print in the browser via Paged.js."
    },
    {
      "text": "409 REPORT_SCHEMA_NOT_CONFIRMED.",
      "fix": "Correct gate: a provisional regulatory schema cannot be filed until a person confirms it."
    },
    {
      "text": "The wall could not load. Reload the page.",
      "fix": "The SPA bundle or API failed to load. Reload once; if it repeats, check UAT Studio GET /api/health and the UAT service status."
    },
    {
      "text": "Checking the real server state… stays for more than 30 seconds.",
      "fix": "The verifier request did not return. Reload the page and press Check now once; if it repeats, record the verifier id and check the UAT service log. Do not assume it passed."
    }
  ],
  "moneyDefectRule": "If you see any of the following, stop the walkthrough and report: a second journal entry or second attempt for the same request; SUCCEEDED with no balanced journal entry; unbalanced journal lines; a provider not PAID while the attempt is SUCCEEDED; a second attempt id from an exact replay; or a merchant/wrong-role user seeing confidential AML data. Record the timestamp (UTC), ids (link key, attempt id, reference, entry ids), the exact screen text and the verifier output, redacting secrets."
};
