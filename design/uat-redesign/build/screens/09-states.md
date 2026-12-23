# Screen 09 — If something goes wrong (`/states`)

**Purpose:** one reference page reachable at any time for every status block, blocked condition
and recovery path. It is not a demo toggle: nothing on this page runs actions or changes state.

H1: `If something goes wrong`
Lead: `Read the exact label the server or product app showed, find it below, and follow the one fix. If a failure names a money defect, record the ids and stop — do not retry money steps.`

## The four verification states

| Label (exact) | Meaning | What to do |
|---|---|---|
| `Passed` | The server read the real state and every expected fact matched. | Continue to the next action. No manual tick is needed or possible. |
| `Failed` | The product answered and at least one expected fact did not match. | Read the observed lines. They show the live status/values the server saw. Fix the cause (almost always a preparation action), then press **Check now** again. |
| `Blocked` | The check could not run: missing server credential, product service unreachable, or wrong plane. | Read the reason and fix line. If it names a missing credential or seed fixture, report it to the operator; do not substitute a wildcard admin or paste a token. |
| `NOT VERIFIED` | The check is intentionally impossible from this seat on this host (for example direct mTLS health, two-host restore drill, client-only Guide counts). | It is not a pass and not a failure. Record it as `NOT VERIFIED` in Notes; never claim it passed. |

Exact status line rendered for a result (the status badge followed by this sentence):
- `Passed. The server read the real state and every expected fact matched.`
- `Failed. The server read the real state and one or more expected facts did not match. Read the observed lines below, fix the cause, then press Check now again.`
- `Blocked. The check could not run. Read the reason and fix, then press Check now again.`
- `NOT VERIFIED. This cannot be checked from this seat on this test server. It is not a pass.`

## Common blocked and failure wording (exact, with fixes)

- **`Missing server credential: UAT_DATA_LAB_PASSWORD (systemd LoadCredential uat_data_lab_password). Ask the operator to redeploy the UAT service with the credential.`** — The UAT service was deployed without its Data Lab credential. Operator fix: deploy with WP-03 `pgctl up`/`deploy.sh`; no browser workaround.
- **`Admin login failed for uat.datalab@pg.dev (HTTP 401 AUTH_INVALID). Check the credential value and that the Admin edge is reachable on 127.0.0.1:4101.`** — Credential value wrong or Admin edge down. Check `http://127.0.0.1:4101/health` returns 200 and `uat.datalab@pg.dev` exists (`core-rs admin seed-uat`). Do not use `dev-admin` as a workaround.
- **`Merchant login failed for uat.caseb.owner@uat.local (HTTP 401 AUTH_INVALID). Check the credential value and that the Merchant edge is reachable on 127.0.0.1:4102.`** — Credential value wrong or Merchant edge down; check the Merchant edge health and the seeded Case B owner account.
- **`The admin sandbox overview did not report plane SANDBOX. Stop; do not run preparation against another plane.`** — The core is on the wrong plane or the Sandbox pool is unconfigured (`503 SANDBOX_NODE_UNAVAILABLE`). Stop; report.
- **`Preflight failed — Run is disabled until the failed check is fixed.`** — A preflight check returned false. Fix the named check, press **Preflight** again.
- **`Not ready yet — the bank is not quiet, or the link is not a fresh 125.0000 LYD Sandbox link.`** — Either Edfali is not on `timeout_on_confirm` (run R3) or the link is not a fresh payable 125.0000 LYD Sandbox link (run R1/R2 or Data Lab prepare).
- **`attempt is VERIFYING: the poll-race fix from WP-08 is not deployed or a concurrent inquiry won.`** — The server saw `VERIFYING` instead of `UNKNOWN` after the confirm timeout. Record it in Notes; do not resend confirm. Continue with no-charge checks if the bank holds `125.0000` and there are 0 journal entries.
- **`No ledger entry for the attempt; Fake Rails holds 125.0000 LYD in status AWAITING_ACTION.`** — Expected state after a timeout; not an error.
- **`A second journal entry or attempt exists.`** — P0 money defect. Record link key, attempt id, both entry ids, time; stop; do not retry.
- **`AML detail returned HTTP 500 (SERVER_ERROR).`** — WP-05 not deployed (enum decode `ref_type`). Use the queue row as visibility proof and report it; do not claim the drawer worked.
- **`Search returned 0 rows for AML-00021565.`** — WP-05 case-ref mapping not deployed; clear filters and scan the 5-row open queue; report it.
- **`AML screen visible to OPERATOR or API returned 200.`** — P1 confidentiality defect. Record account, role, authorities, response body; stop.
- **`Merchant API row returns confidential keys.`** — P1 confidentiality defect. Record keys and endpoint; stop.
- **`Redirected to the old hardcoded loopback host on port 5103` or status page shows Network error.** — WP-06 return/status fix not deployed. Verify through `GET /api/v1/pay/<linkKey>/logs/<attemptId>` and the journal verifier; report it.
- **`429 MFA_RATE_LIMITED`.** — Too many verification codes requested. Wait for the cooldown; use the newest Maildev email; for Case B you may use the handed fallback merchant account `uat.caseb.owner@uat.local`.
- **`Please login again` / 401 on a product portal.** — Session expired or wrong audience. Sign in again by hand in that portal; the UAT never signs you in and never stores sessions.
- **`PAYMENT_LINK_NOT_AVAILABLE` / `PAYMENT_LINK_NOT_FOUND`.** — The link is used, expired, cancelled or on another plane. Get a fresh Sandbox link with R1/R2 or Data Lab prepare.
- **`PAYMENT_ATTEMPT_NOT_FOUND` on Admin inquire for a Sandbox attempt.** — Expected: the admin inquiry route sees Live attempts only. Use the Checkout status page (`/pay/status`) or `GET /api/v1/return/<reference>`.
- **`HTTP 403 EDGE_AUTHORITY_DENIED` with required `["COMPLIANCE","MLRO","aml:read","aml:write"]`.** — Correct refusal for the wrong-role staff account; not a bug in Case B.
- **`XLSX_PARSER_UNAVAILABLE`.** — Product limit: Excel statement upload is unavailable; use CSV, MT940 or CAMT.053.
- **`501 SERVER_PDF_NOT_CONFIGURED`.** — Product limit: no server-side PDF renderer; reports print in the browser via Paged.js.
- **`409 REPORT_SCHEMA_NOT_CONFIRMED`.** — Correct gate: a provisional regulatory schema cannot be filed until a person confirms it.
- **`The wall could not load. Reload the page.`** — The SPA bundle or API failed to load. Reload once; if it repeats, check UAT Studio `GET /api/health` and the UAT service status.
- **`Checking the real server state…` stays for more than 30 seconds.** — The verifier request did not return. Reload the page and press **Check now** once; if it repeats, record the verifier id and check the UAT service log. Do not assume it passed.

## Money-defect stop rule

If you see any of the following, stop the walkthrough and report: a second journal entry or second attempt for the same request; `SUCCEEDED` with no balanced journal entry; unbalanced journal lines; a provider not PAID while the attempt is SUCCEEDED; a second attempt id from an exact replay; or a merchant/wrong-role user seeing confidential AML data. Record the timestamp (UTC), ids (link key, attempt id, reference, entry ids), the exact screen text and the verifier output, redacting secrets.
