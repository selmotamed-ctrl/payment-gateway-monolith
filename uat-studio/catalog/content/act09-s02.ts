// Authored timeout / UNKNOWN / inquiry / idempotent replay drill for WP-04 (act09-s02).
// Prose lives in ./act09-s02.md; checks, confirmations, failure hints, behind-the-scenes notes and engineering references stay typed here.
import type { StepContent } from "../types.ts";

export const ACT09_S02_CONTENT: StepContent = {
  "shape": "Fault & Chaos Drill",
  "estimatedMinutes": 30,
  "termIds": [
    "idempotency-key",
    "timeout",
    "awaiting-action",
    "held-amount",
    "inquiry",
    "poll-worker",
    "release-hold",
    "operator-case",
    "platform-monitor"
  ],
  "optionalDataLab": [
    {
      "actionId": "dl-prep-edfali-timeout",
      "label": "Prepare Edfali timeout link",
      "note": "Resets the fixed Sandbox lab merchant workspace, seeds a fresh 125.0000 LYD link and sets Edfali timeout-on-confirm. It never pays the link; you still run checkout and recovery yourself. Confirm phrase: PREPARE CASE A."
    },
    {
      "actionId": "dl-fr-chaos-preset",
      "label": "Apply Fake Rails scenarios & chaos preset",
      "note": "Optional shortcut for the rail preset (scope rail, railCode edfali, preset timeout_on_confirm or healthy). Confirm phrase: APPLY FAKE RAILS PRESET."
    },
    {
      "actionId": "dl-reset-edfali-timeout",
      "label": "Reset Edfali timeout preparation",
      "note": "Cleanup action: resets the fixed practice merchant Sandbox workspace and restores the Edfali healthy baseline. Keeps Sandbox journal history. Confirm phrase: RESET CASE A."
    }
  ],
  "behindTheScenes": [
    "Money-moving steps (SUBMIT) are never automatically retried on a timeout or 5xx because a retry could charge the payer twice. The flow engine (crates `pg-flow-engine` and `pg-domain-flow`) marks the attempt `UNKNOWN`, posts nothing to the ledger, and records a platform wire log entry for the confirm call: HTTP 504/timeout to `/providers/edfali/v1/confirm`.",
    "`PollWorker` (one of the registered background loops) later asks the bank safely with a status inquiry, waiting longer between checks, starting around 5 seconds up to 300 seconds for a default maximum of about 15 minutes. When it resolves the inquiry, the normal finalize path posts the single balanced entry.",
    "If the attempt stays unresolved past PollWorker's polling window, PollWorker itself opens a keyed P1 **UNKNOWN** Operator Case (`attempt.unknown:<id>`, 24-hour SLA). Separately, `PlatformMonitorWorker` runs its `stale_unknown` check and raises a P1 `ManualReview` case when an `UNKNOWN` attempt is older than the 24-hour threshold; it does not open the PollWorker case.",
    "Idempotency: initiate looks up an existing attempt for the same `(linkId, idempotencyKey)` and replays it (returning `clientAction: null`); confirm requires an `idempotencyKey` of 8–128 characters matching `^[A-Za-z0-9_.:-]+$`, claims the attempt with a hash of that key, and on success replays only `{attemptId, status: \"SUCCEEDED\"}`. The database also enforces a single successful attempt per link/customer slot (`attempt_groups` success count ≤ 1), so even a race cannot produce two charges.",
    "Late success after an attempt was marked FAILED or EXPIRED still books the money safely into the `SUSPENSE` account rather than dropping it; the balanced-entry invariant and append-only ledger guarantee every posted movement has equal debit and credit sides.",
    "The Admin `POST /api/v1/admin/attempts/:id/inquire` route is Live-plane only; Sandbox attempts are inquired through the payer return/status route. Fake Rails approval keeps the `held_amount_lyd` field populated while setting status `PAID` and `settled_amount_lyd`."
  ],
  "checks": [
    {
      "id": "case-a-timeout",
      "kind": "system",
      "verifierId": "case-a-timeout",
      "label": "Attempt is UNKNOWN with zero books",
      "description": "Checks the checkout log, Sandbox attempt and step logs right after the time-out confirm, before recovery.",
      "expected": "Checkout log status UNKNOWN, attempt status UNKNOWN, canonicalError starting MISSING_REQUIRED_OUTPUT, and a SUBMIT step log with HTTP 504 outcome UNKNOWN."
    },
    {
      "id": "case-a-no-charge",
      "kind": "system",
      "verifierId": "case-a-no-charge",
      "label": "No charge while bank holds funds",
      "description": "Checks the attempt has no ledger entry, the journal has zero entries and Fake Rails holds 125.0000 LYD in AWAITING_ACTION with no settled amount.",
      "expected": "No ledger entry; zero journal entries; one Fake Rails row AWAITING_ACTION held 125.0000 LYD settled empty."
    },
    {
      "id": "case-a-healthy-scenario",
      "kind": "system",
      "verifierId": "case-a-healthy-scenario",
      "label": "Edfali scenario is healthy baseline",
      "description": "Checks the Sandbox Edfali scenario weights and latency after restoring Healthy baseline.",
      "expected": "Failure 0%, latency 20–120 ms, default SUBMIT weight 40 and timeout-hang weight 14."
    },
    {
      "id": "case-a-bank-approve",
      "kind": "system",
      "verifierId": "case-a-bank-approve",
      "label": "Bank approved the held payment",
      "description": "Checks the Fake Rails transaction is PAID with settled_amount_lyd 125.0000 and the attempt detail is readable.",
      "expected": "Fake Rails PAID with settled amount 125.0000 (held may remain populated); attempt exists."
    },
    {
      "id": "case-a-resolved",
      "kind": "system",
      "verifierId": "case-a-resolved",
      "label": "Attempt resolved with exactly one balanced entry",
      "description": "Checks the attempt is SUCCEEDED with a ledger entry and exactly one balanced five-line journal entry totaling 126.5000 LYD.",
      "expected": "Attempt SUCCEEDED, ledgerEntryId present, requestedAmount 125.0000, one balanced 5-line entry (126.5000)."
    },
    {
      "id": "case-a-replay",
      "kind": "system",
      "verifierId": "case-a-replay",
      "label": "Idempotent replay never double-charges",
      "description": "Checks after replay: same attempt SUCCEEDED, one journal entry, attemptGroup.successCount 1, one link transaction row, one Fake Rails transaction.",
      "expected": "One attempt, one balanced entry, successCount 1, one link transaction row, one Fake Rails transaction."
    }
  ],
  "confirmations": [
    {
      "id": "conf-unknown-pending",
      "label": "Before recovery I saw Admin Sandbox Transactions show UNKNOWN (or VERIFYING) with Ledger entry —, and Fake Rails show Awaiting action with Held amount 125.0000 and Settled amount —."
    },
    {
      "id": "conf-healthy-approved",
      "label": "I restored Edfali to Healthy baseline and pressed Approve under Manual FSM-safe actions in Fake Rails; the transaction became Paid."
    },
    {
      "id": "conf-inquiry-succeeded",
      "label": "I resolved the attempt through the payer /pay/status page or return inquiry and saw Succeeded / Payment Complete plus a raw SUCCEEDED Admin row with one balanced entry."
    },
    {
      "id": "conf-replay-same-result",
      "label": "I replayed the exact confirm request with the same CONFIRM_KEY, got the same attemptId with status SUCCEEDED, and saw no second charge or journal entry."
    }
  ],
  "failureHints": [
    {
      "symptom": "Check Now `case-a-timeout` fails.",
      "fix": "Read the observed lines in the result. If it reports the attempt is VERIFYING because a background poll ran before the check, that is the documented poll-race failure: do not resend confirm; reset (Data Lab `dl-reset-edfali-timeout`) and prepare a fresh link (`dl-prep-edfali-timeout`), then re-export `LINK_KEY` with the new `sbx_…` key, initiate again to get and re-export a new `ATTEMPT_ID`/`REFERENCE`, generate fresh `INIT_KEY` and `CONFIRM_KEY` values, run confirm again from walkthrough step 2, and press Check Now immediately after the confirm response. For any other failed line (missing SUBMIT 504 outcome `UNKNOWN`, wrong `canonicalError`, wrong HTTP status, or an unexpected ledger/journal link), stop and tell the operator the check id, `linkKey`, `attemptId`, your `PA-…` reference and the exact observed lines; do not resend confirm or fake a pass."
    },
    {
      "symptom": "The Admin transaction status is `UNKNOWN` but `Fake Rails` has no row for your `PA-…` reference.",
      "fix": "Check you copied the exact reference from the initiate response and that the Fake Rails portal is on the Sandbox plane; search with the Reference field and press Search. If there is still no row for that exact reference, stop and tell the operator: the transaction may not have reached the pretend bank. Include `attemptId`, the `PA-…` reference, the observed checkout/Admin status and the time; do not edit database rows or resend confirm."
    },
    {
      "symptom": "Approve cannot be pressed in Fake Rails because the transaction is not Awaiting action.",
      "fix": "Approve appears under **Manual FSM-safe actions** only for a transaction in **Awaiting action**. Make sure the timeout preset was applied before initiating and that you did not already approve it."
    },
    {
      "symptom": "Preflight fails for a Data Lab action in act09-s02 (for example `dl-prep-edfali-timeout`).",
      "fix": "Read each failed check's code and detail: `CREDENTIALS_PRESENT` or `ADMIN_LOGIN` means the server's Data Lab credential or Admin sign-in is missing or broken; `SANDBOX_PLANE` means the target database did not report the SANDBOX plane; `FAKE_RAILS_REACHABLE` means the Sandbox Fake Rails control is down; `API_CONTRACT` means the Sandbox scenarios/control endpoint did not return the `edfali` scenario. Wait a few seconds and press **Preflight** once more; if it still fails, stop and give the operator the action id, check code and detail, and do not press **Run action**."
    },
    {
      "symptom": "A Data Lab action fails at **Run action** after Preflight showed PASSED (the panel shows **Result · Run failed** instead of **Run succeeded**).",
      "fix": "Read the error code, step and message shown in the failed Result box. If it says `PREFLIGHT_REQUIRED` or `PREFLIGHT_FAILED`, press **Preflight** again (preflight expires and must be re-run), fix any failed check, then retry Run once. For any other error, or if the **Run succeeded** JSON lacks `linkKey`/`checkoutUrl`, stop and tell the operator the action id, confirmation phrase used, error code/step/message and the log id shown under the Result box; do not repeat a destructive action blindly, guess a `sbx_…` link key or edit rows by hand."
    },
    {
      "symptom": "Admin inquiry call fails with 404 for your Sandbox attempt.",
      "fix": "`POST /api/v1/admin/attempts/:id/inquire` is Live-only. Use the payer page `/pay/status?attempt_token=<PA-…>&reference=<PA-…>` (`attempt_token` required, `reference` optional duplicate) or `GET /api/v1/return/<PA-…>` for Sandbox inquiries."
    },
    {
      "symptom": "After Approve, Fake Rails still shows Held amount 125.0000.",
      "fix": "Expected: approval sets status Paid and Settled amount 125.0000 but does not clear the held_amount_lyd field. Do not wait for it to become empty."
    },
    {
      "symptom": "Replaying the confirm request returns 409 ATTEMPT_NOT_CONFIRMABLE.",
      "fix": "You changed CONFIRM_KEY to a different key against the already terminal attempt. Reuse the exact same CONFIRM_KEY for the replay; a different key is correctly refused."
    },
    {
      "symptom": "The Data Lab prepare action reset the workspace unexpectedly.",
      "fix": "**Prepare Edfali timeout link** (`dl-prep-edfali-timeout`) resets the fixed Sandbox lab merchant workspace before seeding a new 125.0000 LYD link. Run **Reset Edfali timeout preparation** (`dl-reset-edfali-timeout`) when finished."
    },
    {
      "symptom": "Check Now `case-a-no-charge` fails.",
      "fix": "Read the observed lines in the result. If a journal entry already exists, the attempt was resolved (for example PollWorker or an inquiry succeeded after you approved the bank): reset and repeat on a fresh attempt and check Admin **Sandbox Live Mirror → Sandbox Journal Entries** (`/sandbox/mirror/finance/journal-entries`) for your `PA-…` reference. For any other mismatch (no ledger link/zero entries not matching, or a Fake Rails row whose status is not `AWAITING_ACTION`, whose held amount is not `125.0000`, or whose settled amount is not empty), confirm your `attemptId` and `PA-…` reference and rerun Check Now once; if it still fails, stop and tell the operator the check id, `attemptId`, reference and exact observed lines; do not edit rows."
    },
    {
      "symptom": "Check Now `case-a-healthy-scenario` still fails after choosing Healthy baseline.",
      "fix": "Reopen Fake Rails **Behaviour → Scenarios & chaos** (`/scenarios`) → **Edit scenario** on Edfali and check **Overall failure chance** is 0%, latency is 20–120 ms, SUBMIT weight 40 and Timeout hang weight 14; press **Save scenario** if you edited manually. Or run Data Lab **Apply Fake Rails scenarios & chaos preset** (`dl-fr-chaos-preset`, phrase `APPLY FAKE RAILS PRESET`) with **Preset scope** `rail`, **Provider rail code** `edfali` and **Bank preset** `healthy`. Press Check Now again. If it still fails after those values are saved (or after the preset action reports success), stop and tell the operator the check id, your `PA-…` reference/attempt id and the exact observed lines; do not edit Fake Rails rows by hand."
    },
    {
      "symptom": "Check Now `case-a-bank-approve` fails after you pressed Approve.",
      "fix": "In Fake Rails **Transactions** search the exact `PA-…` reference and check the row status is **Paid** with **Settled amount** `125.0000`; if it is still **Awaiting action**, open **Inspect** → **Manual FSM-safe actions** → **Approve** again. Ensure you pasted the right `attemptId` and `reference`, then press Check Now again. If the row already shows **Paid** with **Settled amount** `125.0000` and the parameters are exact but `case-a-bank-approve` still fails, stop and tell the operator the check id, `attemptId`, reference and exact observed lines; do not edit Fake Rails or ledger rows by hand."
    },
    {
      "symptom": "Check Now `case-a-resolved` fails after the status page shows Succeeded.",
      "fix": "Read the observed lines in the result: it names whether the attempt, ledger link, balanced entry or five journal lines differ. If the Admin Sandbox Transactions row is not yet `SUCCEEDED` (for example `UNKNOWN` or `VERIFYING`), trigger the safe inquiry again: on the payer status page press **Check status now** after the 10-second cooldown, or if you used the shell path rerun the return-inquiry command in walkthrough step 7; neither is a second charge. Then return to this UAT Studio step, scroll to **Check Now**, and press **Check Now** on `case-a-resolved` again. If the Admin Sandbox Transactions row shows raw `SUCCEEDED` but **Ledger entry** is `—` (no ledger link), stop and tell the operator immediately with your `PA-…` reference, `attemptId` and observed lines: a terminal SUCCEEDED attempt is missing its ledger link; do not post adjustments or edit rows. If the Admin row already shows raw `SUCCEEDED` with a **Ledger entry** and the check still reports differing lines (unbalanced entry, wrong line count/account/direction/amount, or wrong memo), stop and tell the operator your `PA-…` reference, `attemptId` and the exact observed lines; do not post adjustments or edit rows by hand."
    },
    {
      "symptom": "Check Now `case-a-replay` fails after the replay command returned HTTP 200.",
      "fix": "Use the original `attemptId` and `reference` and confirm the replay used the exact same `CONFIRM_KEY` (a different key correctly returns 409 `ATTEMPT_NOT_CONFIRMABLE`). Read the observed lines: if it reports more than one link attempt row, `attemptGroup.successCount` not `1`, a missing or extra journal entry, an unbalanced or wrong total, or more than one/missing Fake Rails row, stop and report the check id, `attemptId`, `PA-…` reference and exact observed lines to the operator; do not edit rows, delete entries or resend confirm."
    },
    {
      "symptom": "The initiate or confirm shell command fails, prints a shell quoting error, or never returns a response.",
      "fix": "Each command prints `HTTP <status>` after the JSON: expected initiate `HTTP 201`, confirm/replay `HTTP 200`, wrong confirm key `HTTP 409` (`ATTEMPT_NOT_CONFIRMABLE`), and Sandbox Admin inquiry `HTTP 404`. If you see `HTTP 4xx/5xx`, read the JSON `code`/`message` before retrying: `400`/`422` means a malformed body or parameter (check the JSON quotes, `customer_mobile` `0912345678`, `idempotencyKey` format, and the expected body fields: initiate uses `railCode` and `formData`; confirm uses `otp` and `idempotencyKey`; the amount comes from the link, not the request body); `403` with `PAYMENT_CANNOT_BE_PROCESSED` means a payment guard check blocked the attempt (read the Admin Sandbox Transactions row and tell the operator); `404` with `PAYMENT_LINK_NOT_FOUND` means the wrong `LINK_KEY`. For any other `4xx` or `5xx` status (including `500`, `502`, `503` or `504`), stop and tell the operator the command, HTTP status, JSON code/message, `linkKey`, `attemptId` and timestamp; do not retry with a new key, resend confirm or edit rows. Check `CHECKOUT_BASE` is the Checkout portal URL (`http://127.0.0.1:8083` on this test server), `LINK_KEY` starts with `sbx_`, and the JSON body keeps its inner quotes. A timed-out confirm command may still have reached the platform: do not blindly resend with a new key; read `/api/v1/pay/<linkKey>/logs/<attemptId>` and Admin Sandbox Transactions first. If those show an unexpected state (a status other than `UNKNOWN`/`VERIFYING`/`SUCCEEDED`, or a ledger entry appears while the attempt is not `SUCCEEDED`), stop and report the `linkKey`, `attemptId`, `PA-…` reference, logs and Admin row to the operator; do not send another confirm. If the shell command itself failed before sending, reset and repeat on a fresh link using the Data Lab reset/prepare actions above."
    }
  ],
  "engineeringReference": {
    "title": "UNKNOWN recovery, replayed confirm and status model",
    "lines": [
      "Covered crates and background loop: `pg-domain-flow`, `pg-flow-engine`, `PollWorker`.",
      "Covered attempt status labels: `AttemptStatus CREATED`, `AttemptStatus INITIATING`, `AttemptStatus AWAITING_CUSTOMER`, `AttemptStatus AUTHORIZING`, `AttemptStatus VERIFYING`, `AttemptStatus UNKNOWN`, `AttemptStatus SUCCEEDED`, `AttemptStatus FAILED`, `AttemptStatus EXPIRED`, `AttemptStatus CANCELLED`, `AttemptStatus BLOCKED`, `AttemptStatus PARTIALLY_REFUNDED`, `AttemptStatus REFUNDED`, `AttemptStatus DISPUTED`.",
      "Covered Data Lab actions: `dl-prep-edfali-timeout`, `dl-reset-edfali-timeout`, `dl-fr-chaos-preset`.",
      "Covered failure paths: `Admin attempt inquiry 404 for Sandbox attempt`; `Fake Rails approved transaction keeps Held amount populated`.",
      "Public Checkout endpoints: `POST /api/v1/pay/<linkKey>/initiate` (body railCode, formData.customer_mobile, idempotencyKey 8–128 chars matching `^[A-Za-z0-9_.:-]+$`); `POST /api/v1/pay/<linkKey>/logs/<attemptId>/confirm` (body otp, idempotencyKey); `GET /api/v1/pay/<linkKey>/logs/<attemptId>`; status inquiry `GET /api/v1/return/<reference>?format=json` and page `/pay/status?attempt_token=<reference>&reference=<reference>` (`attempt_token` required; `reference` optional duplicate for display).",
      "Timeout confirm response: HTTP 200 `{attemptId, reference, status:\"UNKNOWN\", canonicalError:\"MISSING_REQUIRED_OUTPUT: status, provider_reference\", clientAction:null}`; wire log: `POST /providers/edfali/v1/confirm` HTTP 504; step logs include SUBMIT HTTP 504 outcome UNKNOWN. Query `gateway_wire_logs` read-only for `phase, method, url, response_status, error_code, latency_ms` by `attempt_id`.",
      "Resolved journal entry for 125.000 LYD: Dr GATEWAY_CLEARING 125.0000, Dr GATEWAY_FEE_EXPENSE 1.5000, Cr MERCHANT_WALLET 121.2500, Cr PLATFORM_INCOME 3.7500, Cr GATEWAY_FEE_ACCRUAL 1.5000; debit=credit=126.5000; memo `Platform-held confirmation with gateway fee accrual`. Replay confirm response on terminal success: HTTP 200 `{attemptId, status:\"SUCCEEDED\"}`; different key on terminal attempt: `409 ATTEMPT_NOT_CONFIRMABLE`.",
      "Source areas: `backend-rs/crates/pg-flow-engine/src/step.rs`, `backend-rs/crates/pg-workers/src/poll.rs`, `backend-rs/crates/pg-domain-flow/src/status.rs`, `backend-rs/crates/pg-workers/src/lifecycle_workers/deadline.rs` and `backend-rs/crates/pg-workers/src/monitor.rs`."
    ]
  }
};
