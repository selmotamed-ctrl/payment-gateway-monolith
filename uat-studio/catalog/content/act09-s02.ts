// Authored timeout / UNKNOWN / inquiry / idempotent replay drill for WP-04 (act09-s02).
// Verified labels and mechanics follow uat-studio/AUDIT.md §6.3 and the WP-00 §4 audit corrections.
import type { StepContent } from "../types.ts";

export const ACT09_S02_CONTENT: StepContent = {
  shape: "Fault & Chaos Drill",
  estimatedMinutes: 30,
  whatThisIs:
    "A real payment provider's network can drop the connection after you send the confirm request, so the platform cannot tell whether the bank took the payer's money or not. In this drill you make the pretend bank **Fake Rails** hang and time out on Edfali confirm, then prove the platform refuses to guess: the payment attempt becomes `UNKNOWN`, no accounting entry (journal entry) is written, and the money-moving submit step is never retried automatically. You then restore the bank to healthy, approve the held bank transaction, resolve the attempt through a safe status inquiry, and replay the exact same confirm request with the same **idempotency key** (a caller-chosen name for one request so repeating it is harmless) to prove the platform returns the original result without charging twice. Because the Checkout page hides its internal request keys, this drill drives the public Checkout API with two small `curl` commands so you control and replay the exact key.",
  whyItMatters:
    "This is the hardest money-safety case in the platform. A timeout after the bank may have moved money is exactly where a careless system retries and double-charges the payer. Watching `UNKNOWN` leave the ledger empty, watching the platform ask the bank later instead of retrying, and watching a replayed confirm return the same single result proves the rule that protects every payment.",
  setupByHand: [
    {
      kind: "paragraph",
      text: "You need the Merchant portal session, the Admin portal session, the Fake Rails portal session and a shell on the test machine where the Checkout API is reachable. Use the Checkout portal URL shown in UAT Studio **Glossary & Environment → Portal links** as `CHECKOUT_BASE`; on this test server it is `http://127.0.0.1:8083`.",
    },
    {
      kind: "numbered",
      items: [
        "**Put Edfali into timeout mode:** open the Fake Rails portal at `https://127.0.0.1:8447/scenarios` (page **Scenarios & chaos**). In the **Rail scenarios** table find **Edfali** and press **Edit scenario**. In the drawer under **Rail presets** press **Timeout on confirm** (toast **Preset applied: Timeout on confirm**). The equivalent manual settings in the **Scenario editor** tab are **Overall failure chance** `100`, **Submission phase · SUBMIT** `100`, and under **Failure mode weights** set **Timeout hang above step TTL** `100` with all other failure-mode weights `0`, then press **Save scenario**. **Timeout hang above step TTL** is a failure-mode weight field, not the name of a preset; the one-click preset is **Timeout on confirm**. Confirm the Edfali row shows `100%` / faults possible.",
        "**Create a fresh 125.000 LYD Sandbox link by hand:** in the Merchant portal open **Sandbox Studio (Testing & Training) → Sandbox Checkout Links** (`/portal/sandbox/links`), press **Create link**, in **Create sandbox payment link** choose the **Application** named `Sandbox Store & Employee Training` (if the list is empty or does not contain that name, press **Seed demo workspace** on Merchant **Sandbox Studio → Sandbox Overview** (`/portal/sandbox/overview`) to create the Sandbox wallet/application, then reopen **Create link**; do not pick an unrelated older application), enter a required **Title** such as `Timeout drill`, an optional **Description** such as `Timeout drill`, and **Amount** `125.000`, leave **Currency** `LYD`, **Fee bearer** `MERCHANT ABSORBS`, **Infinite use** unchecked with **Max uses** `1`, **Allowed rails** blank, press **Create** (toast **Payment link created**), then row menu **Copy checkout URL** (toast **Copied**). The link key starts with `sbx_`. If Create link returns 403 `APP_SCOPE_VIOLATION`, ask the operator to enable the approved non-production setting `DEV_MERCHANT_UNSCOPED=true` and apply the dev-users bootstrap, or use the optional Data Lab setup below (`dl-prep-edfali-timeout`) which seeds the fixed lab link without the merchant scope check.",
        "**Optional Data Lab shortcut (replaces manual steps 1 and 2 above):** in the UAT Studio top navigation open **Data Lab** (`/data-lab`). In the **Data Lab actions** list on the left, click **Prepare Edfali timeout link** (`dl-prep-edfali-timeout`). In the action panel on the right, press **Preflight** and wait until it shows **Preflight · PASSED**. If Preflight reports **FAILED**, read each failed check's code and detail: `CREDENTIALS_PRESENT` or `ADMIN_LOGIN` means the server's Data Lab credential or Admin sign-in is missing or broken; `SANDBOX_PLANE` means the target database did not report the SANDBOX plane; `FAKE_RAILS_REACHABLE` means the Sandbox Fake Rails control is down; `API_CONTRACT` means the Sandbox scenarios/control endpoint did not return the `edfali` scenario. You cannot fix these from the browser: wait a few seconds and press **Preflight** once more; if it still fails, stop and send the operator the action id, failed check code(s) and detail line, and do not press **Run action**. Once Preflight shows **PASSED**, optionally press **Dry-run preview**; type `PREPARE CASE A` exactly into **Type the exact confirmation phrase**; then press **Run action**. Read the **Result · Run succeeded** box: its JSON contains `linkKey` (starting `sbx_…`) and `checkoutUrl` (ending `/pay/sbx_…`); copy `linkKey` into `LINK_KEY` in the next step. If the box instead says **Result · Run failed**, read the error code, step and message and follow the **Data Lab action fails at Run action** hint under **If something looks wrong**; do not guess a link key. This action resets the fixed Sandbox lab merchant workspace, seeds a fresh `125.0000` LYD link among three fixed links, applies the timeout-on-confirm scenario to Edfali on the Sandbox plane, and returns the fresh link. It never starts or confirms a payment; it is destructive to the lab workspace. Every Data Lab action uses the same right-hand panel (choose the action in the left list, set any parameter fields, press **Preflight** first, then type the exact phrase and press **Run action**, and read the **Result** box; earlier runs are listed in **Audit log** at the bottom right). For this drill's other Data Lab actions: **Apply Fake Rails scenarios & chaos preset** (`dl-fr-chaos-preset`, phrase `APPLY FAKE RAILS PRESET`) with **Preset scope** `rail`, **Provider rail code** `edfali` and **Bank preset** `healthy` (or `timeout_on_confirm`); **Reset Edfali timeout preparation** (`dl-reset-edfali-timeout`, phrase `RESET CASE A`, no parameters); **Reset one Sandbox merchant workspace** (`dl-sbx-reset-merchant`, phrase `RESET SANDBOX MERCHANT`, no parameters).",
        "**Prepare shell variables** in your terminal. Replace the link key with the one you created or received: `export CHECKOUT_BASE=\"http://127.0.0.1:8083\"`; `export LINK_KEY=\"sbx_…\"`; `export INIT_KEY=\"uat-init-$(date +%s)\"`; `export CONFIRM_KEY=\"uat-confirm-$(date +%s)\"`. Both keys are 8–128 characters from letters, digits, `.`, `_`, `:`, `-` (the generated values satisfy the rule). Keep `CONFIRM_KEY` unchanged through the replay.",
      ],
    },
  ],
  optionalDataLab: [
    {
      actionId: "dl-prep-edfali-timeout",
      label: "Prepare Edfali timeout link",
      note: "Resets the fixed Sandbox lab merchant workspace, seeds a fresh 125.0000 LYD link and sets Edfali timeout-on-confirm. It never pays the link; you still run checkout and recovery yourself. Confirm phrase: PREPARE CASE A.",
    },
    {
      actionId: "dl-fr-chaos-preset",
      label: "Apply Fake Rails scenarios & chaos preset",
      note: "Optional shortcut for the rail preset (scope rail, railCode edfali, preset timeout_on_confirm or healthy). Confirm phrase: APPLY FAKE RAILS PRESET.",
    },
    {
      actionId: "dl-reset-edfali-timeout",
      label: "Reset Edfali timeout preparation",
      note: "Cleanup action: resets the fixed practice merchant Sandbox workspace and restores the Edfali healthy baseline. Keeps Sandbox journal history. Confirm phrase: RESET CASE A.",
    },
  ],
  walkthrough: [
    {
      kind: "terms",
      termIds: [
        "idempotency-key",
        "timeout",
        "awaiting-action",
        "held-amount",
        "inquiry",
        "poll-worker",
        "release-hold",
        "operator-case",
        "platform-monitor",
      ],
    },
    {
      kind: "callout",
      tone: "info",
      title: "Why this drill uses curl instead of the Checkout form",
      text: "The Checkout page has no idempotency-key field: it generates its own request keys internally (initiate in sessionStorage, confirm in memory) and loses the confirm key on reload, so you could not deliberately replay the exact confirm request. The public Checkout API accepts a caller-chosen idempotencyKey, which is what makes the zero-double-charge replay provable. In this timeout drill OTP `1234` is accepted only because the timeout fault returns HTTP 504 before the bank checks the OTP; a healthy Edfali payment requires the live OTP from Sandbox Test Assistant.",
    },
    {
      kind: "numbered",
      items: [
        "**Initiate the attempt with your own key.** Run: `curl -sS -w '\\nHTTP %{http_code}\\n' -X POST \"$CHECKOUT_BASE/api/v1/pay/$LINK_KEY/initiate\" -H 'content-type: application/json' -d \"{\\\"railCode\\\":\\\"edfali\\\",\\\"formData\\\":{\\\"customer_mobile\\\":\\\"0912345678\\\"},\\\"idempotencyKey\\\":\\\"$INIT_KEY\\\"}\"`. It answers HTTP 201 with `attemptId`, `reference` (`PA-…`) and `clientAction.kind: SHOW_OTP_FORM`. The top-level `status: \"SUCCEEDED\"` is only the INITIATE step outcome; save the ids with `export ATTEMPT_ID=\"…\"` and `export REFERENCE=\"PA-…\"`. Confirm the attempt is non-terminal: `curl -sS -w '\\nHTTP %{http_code}\\n' \"$CHECKOUT_BASE/api/v1/pay/$LINK_KEY/logs/$ATTEMPT_ID\"` shows HTTP 200 and `status: AWAITING_CUSTOMER` (or `VERIFYING` if the background poll has already asked the bank), never a terminal status and with no ledger entry. Do not wait before confirming.",
        "**Confirm and wait for the timeout.** Run: `curl -sS --max-time 40 -w '\\nHTTP %{http_code}\\n' -X POST \"$CHECKOUT_BASE/api/v1/pay/$LINK_KEY/logs/$ATTEMPT_ID/confirm\" -H 'content-type: application/json' -d \"{\\\"otp\\\":\\\"1234\\\",\\\"idempotencyKey\\\":\\\"$CONFIRM_KEY\\\"}\"`. The request takes about 20 seconds and prints `HTTP 200` with `status: \"UNKNOWN\"`, `canonicalError: \"MISSING_REQUIRED_OUTPUT: status, provider_reference\"` and `clientAction: null`. Do not resend it yet. The Checkout page (if you open the link) does not say **Payment Complete**; it stays in a waiting/verifying state.",
        "**Prove the platform has not charged or guessed.** Immediately press Check Now **Attempt is UNKNOWN with zero books** (`case-a-timeout`, params `linkKey` and `attemptId`) and then **No charge while bank holds funds** (`case-a-no-charge`, params `attemptId` and `reference`). They confirm the attempt is `UNKNOWN` with `canonicalError` starting `MISSING_REQUIRED_OUTPUT`, a single SUBMIT step log with HTTP 504 outcome `UNKNOWN`, zero journal entries, no ledger link, and a Fake Rails transaction in `AWAITING_ACTION` holding `125.0000` LYD with no settled amount. If `case-a-timeout` fails with a message that the attempt is `VERIFYING`, a background poll asked the bank before the check ran; do not resend confirm. Confirm `case-a-no-charge` still passes and Admin **Sandbox Transactions** shows **Ledger entry** `—` (no money moved). You may continue the recovery steps and note that the UNKNOWN window was missed, or restart cleanly on a fresh link: run Data Lab **Reset Edfali timeout preparation** (`dl-reset-edfali-timeout`, phrase `RESET CASE A`) then **Prepare Edfali timeout link** (`dl-prep-edfali-timeout`, phrase `PREPARE CASE A`). After Prepare returns the new `sbx_…` link key, re-export `LINK_KEY` with that fresh key, run the initiate curl again to get a new `ATTEMPT_ID`/`REFERENCE` and re-export both, and generate fresh `INIT_KEY` and `CONFIRM_KEY` values (rerun the two `export` lines at a later second so they differ); then confirm and press Check Now immediately after confirm. Never send a second confirm or fake a pass.",
        "**Look at the same state in the product.** In Admin open **Sandbox Live Mirror → Sandbox Transactions** (`/sandbox/mirror/transactions`), search your `PA-…` reference: the raw status badge is **`UNKNOWN`** immediately (or **`VERIFYING`** if PollWorker already polled), and the **Ledger entry** column shows **`—`**. In Fake Rails **Transactions** (`/transactions`) search the reference and press **Inspect**: status **Awaiting action**, row amount `125.0000 LYD`, detail **Held amount** `125.0000`, **Settled amount** `—`, **Assigned fail phase** `SUBMIT`, **Assigned failure mode** `TIMEOUT_HANG_ABOVE_STEP_TTL`. Nothing was posted to the books.",
        "**Restore Edfali to the healthy baseline.** In Fake Rails open **Behaviour → Scenarios & chaos** (`/scenarios`), press **Edit scenario** on **Edfali**, then under **Rail presets** press **Healthy baseline** (toast **Preset applied: Healthy baseline**). The existing held transaction stays **Awaiting action**. Press Check Now **Edfali scenario is healthy baseline** (`case-a-healthy-scenario`; no params) and confirm failure 0%, latency 20–120 ms, default SUBMIT weight 40 and timeout-hang weight 14.",
        "**Approve the held bank transaction.** In Fake Rails **Transactions** find your `PA-…` row (status **Awaiting action**), press **Inspect**, open **Manual FSM-safe actions** and press **Approve** (toast **Transaction action applied**). The transaction becomes **Paid** with **Settled amount** `125.0000 LYD`. The **Held amount** field may still show `125.0000` after approval; that is expected because approval sets the settled amount and status without clearing the held field. Press Check Now **Bank approved the held payment** (`case-a-bank-approve`, params `attemptId` and `reference`).",
        "**Resolve with a safe inquiry.** Open the payer status page in a browser using a real URL: on this test server go to `http://127.0.0.1:8083/pay/status?attempt_token=<paste-PA-…>&reference=<paste-PA-…>` (replace both `<paste-PA-…>` placeholders with the exact same `PA-…` value; `attempt_token` is required and `reference` is an optional duplicate used to display the reference; if your Checkout URL differs use `$CHECKOUT_BASE` expanded to that address, not literal shell text). The page heading is **Returning from the payment provider**, it polls automatically every 6 seconds up to 15 times, and has button **Check status now** with a server cooldown of 10 seconds. Or trigger the same return/status query from the shell where `$CHECKOUT_BASE` and `$REFERENCE` are exported: `curl -sS -w '\\nHTTP %{http_code}\\n' \"$CHECKOUT_BASE/api/v1/return/$REFERENCE?format=json\"` (expect HTTP 200). This is an **inquiry**: a safe question to Fake Rails asking what happened, never a second charge request. The attempt moves `UNKNOWN` → `VERIFYING` → `SUCCEEDED`; the payer page shows badge **Succeeded** and heading **Payment Complete**, and the Admin row becomes raw **`SUCCEEDED`** with a **Ledger entry** link. Exactly one balanced five-line journal entry exists for the attempt, totaling `126.5000` LYD: `GATEWAY_CLEARING` debit `125.0000`, `GATEWAY_FEE_EXPENSE` debit `1.5000`, `MERCHANT_WALLET` credit `121.2500`, `PLATFORM_INCOME` credit `3.7500`, `GATEWAY_FEE_ACCRUAL` credit `1.5000`, memo **Platform-held confirmation with gateway fee accrual**. Press Check Now **Attempt resolved with exactly one balanced entry** (`case-a-resolved`, param `attemptId`).",
        "**Replay the exact confirm request.** Send the exact same confirm `curl` again with the same `CONFIRM_KEY` (do not replay initiate): it prints `HTTP 200` quickly with only `{attemptId: <same id>, status: \"SUCCEEDED\"}` — no reference, `canonicalError` or `clientAction` — and the platform does not charge or post again. Sending a different confirm key against the already terminal attempt returns `409 ATTEMPT_NOT_CONFIRMABLE`, which is the correct refusal. Press Check Now **Idempotent replay never double-charges** (`case-a-replay`, params `attemptId` and `reference`): the same attempt is `SUCCEEDED`, exactly one balanced five-line entry totals `126.5000`, `attemptGroup.successCount` is `1`, the payment link has exactly one attempt row, and Fake Rails has exactly one transaction for the reference.",
        "**Clean up.** If you used the Data Lab setup, run **Reset Edfali timeout preparation** (`dl-reset-edfali-timeout`, phrase `RESET CASE A`) to reset the fixed lab merchant workspace and restore the healthy baseline. If you created the link by hand in the practice merchant's workspace, restore Healthy baseline as in step 5 (Fake Rails **Behaviour → Scenarios & chaos → Edit scenario → Rail presets → Healthy baseline**), then either leave the workspace or clear it: in the Merchant portal open **Sandbox Studio (Testing & Training) → Sandbox Overview** (`/portal/sandbox/overview`) and press **Reset my sandbox data**; in the confirmation dialog titled **Reset my sandbox data?** read the message and press the **Reset** button (that dialog needs no typed phrase or checklist). Or run Data Lab **Reset one Sandbox merchant workspace** (`dl-sbx-reset-merchant`), which requires the typed phrase `RESET SANDBOX MERCHANT` in **Type the exact confirmation phrase** (after **Preflight** shows PASSED). Both reset the practice workspace and keep Sandbox journal history. Sandbox journal history is append-only and remains; Live was never touched.",
      ],
    },
    {
      kind: "callout",
      tone: "warning",
      title: "Sandbox inquiries use the payer status route, not the Admin inquiry endpoint",
      text: "`POST /api/v1/admin/attempts/:id/inquire` reads Live-plane attempts only. For a Sandbox attempt it does not exist (404) — this is the documented boundary **Admin attempt inquiry 404 for Sandbox attempt**. Use the payer `/pay/status` page or `GET /api/v1/return/<reference>` inquiry for Sandbox payments.",
    },
    {
      kind: "table",
      caption: "The 14 payment attempt statuses (AttemptStatus labels)",
      headers: ["Attempt status", "Plain meaning"],
      rows: [
        ["AttemptStatus CREATED", "The attempt record exists; no provider work has started."],
        ["AttemptStatus INITIATING", "The platform is creating the provider attempt / requesting the initiate step."],
        ["AttemptStatus AWAITING_CUSTOMER", "The payer must act, for example enter the one-time password or complete a redirect."],
        ["AttemptStatus AUTHORIZING", "The provider is authorising or holding the funds."],
        ["AttemptStatus VERIFYING", "The platform is confirming or asking the provider for the final outcome."],
        ["AttemptStatus UNKNOWN", "The platform cannot tell whether the bank took the money; nothing is posted and SUBMIT is never auto-retried."],
        ["AttemptStatus SUCCEEDED", "Terminal success: the payment is captured and the balanced books entry is posted once."],
        ["AttemptStatus FAILED", "Terminal failure: the payment did not succeed and no money was captured."],
        ["AttemptStatus EXPIRED", "The attempt expired or was abandoned before payment completed."],
        ["AttemptStatus CANCELLED", "The attempt was cancelled before completion."],
        ["AttemptStatus BLOCKED", "A guard, compliance rule or other boundary refused the attempt."],
        ["AttemptStatus PARTIALLY_REFUNDED", "A succeeded payment was later partly refunded."],
        ["AttemptStatus REFUNDED", "A succeeded payment was fully refunded."],
        ["AttemptStatus DISPUTED", "A formal payer claim is in progress for a succeeded payment."],
      ],
    },
    {
      kind: "callout",
      tone: "success",
      title: "What safe recovery proved",
      text: "While the bank was silent the attempt was `UNKNOWN` with `—` in the Ledger entry column, zero journal entries, and `125.0000` held (not captured) in Fake Rails. Restoring health and approving the bank transaction followed by a status inquiry produced exactly one balanced entry and `attemptGroup.successCount = 1`. Replaying the same confirm request with the same idempotency key returned the original result and left one attempt, one entry and one paid bank row. A different key was refused with 409.",
    },
  ],
  behindTheScenes: [
    "Money-moving steps (SUBMIT) are never automatically retried on a timeout or 5xx because a retry could charge the payer twice. The flow engine (crates `pg-flow-engine` and `pg-domain-flow`) marks the attempt `UNKNOWN`, posts nothing to the ledger, and records a platform wire log entry for the confirm call: HTTP 504/timeout to `/providers/edfali/v1/confirm`.",
    "`PollWorker` (one of the registered background loops) later asks the bank safely with a status inquiry, waiting longer between checks, starting around 5 seconds up to 300 seconds for a default maximum of about 15 minutes. When it resolves the inquiry, the normal finalize path posts the single balanced entry.",
    "If the attempt stays unresolved past PollWorker's polling window, PollWorker itself opens a keyed P1 **UNKNOWN** Operator Case (`attempt.unknown:<id>`, 24-hour SLA). Separately, `PlatformMonitorWorker` runs its `stale_unknown` check and raises a P1 `ManualReview` case when an `UNKNOWN` attempt is older than the 24-hour threshold; it does not open the PollWorker case.",
    "Idempotency: initiate looks up an existing attempt for the same `(linkId, idempotencyKey)` and replays it (returning `clientAction: null`); confirm requires an `idempotencyKey` of 8–128 characters matching `^[A-Za-z0-9_.:-]+$`, claims the attempt with a hash of that key, and on success replays only `{attemptId, status: \"SUCCEEDED\"}`. The database also enforces a single successful attempt per link/customer slot (`attempt_groups` success count ≤ 1), so even a race cannot produce two charges.",
    "Late success after an attempt was marked FAILED or EXPIRED still books the money safely into the `SUSPENSE` account rather than dropping it; the balanced-entry invariant and append-only ledger guarantee every posted movement has equal debit and credit sides.",
    "The Admin `POST /api/v1/admin/attempts/:id/inquire` route is Live-plane only; Sandbox attempts are inquired through the payer return/status route. Fake Rails approval keeps the `held_amount_lyd` field populated while setting status `PAID` and `settled_amount_lyd`.",
  ],
  checks: [
    {
      id: "case-a-timeout",
      kind: "system",
      verifierId: "case-a-timeout",
      label: "Attempt is UNKNOWN with zero books",
      description: "Checks the checkout log, Sandbox attempt and step logs right after the time-out confirm, before recovery.",
      expected: "Checkout log status UNKNOWN, attempt status UNKNOWN, canonicalError starting MISSING_REQUIRED_OUTPUT, and a SUBMIT step log with HTTP 504 outcome UNKNOWN.",
    },
    {
      id: "case-a-no-charge",
      kind: "system",
      verifierId: "case-a-no-charge",
      label: "No charge while bank holds funds",
      description: "Checks the attempt has no ledger entry, the journal has zero entries and Fake Rails holds 125.0000 LYD in AWAITING_ACTION with no settled amount.",
      expected: "No ledger entry; zero journal entries; one Fake Rails row AWAITING_ACTION held 125.0000 LYD settled empty.",
    },
    {
      id: "case-a-healthy-scenario",
      kind: "system",
      verifierId: "case-a-healthy-scenario",
      label: "Edfali scenario is healthy baseline",
      description: "Checks the Sandbox Edfali scenario weights and latency after restoring Healthy baseline.",
      expected: "Failure 0%, latency 20–120 ms, default SUBMIT weight 40 and timeout-hang weight 14.",
    },
    {
      id: "case-a-bank-approve",
      kind: "system",
      verifierId: "case-a-bank-approve",
      label: "Bank approved the held payment",
      description: "Checks the Fake Rails transaction is PAID with settled_amount_lyd 125.0000 and the attempt detail is readable.",
      expected: "Fake Rails PAID with settled amount 125.0000 (held may remain populated); attempt exists.",
    },
    {
      id: "case-a-resolved",
      kind: "system",
      verifierId: "case-a-resolved",
      label: "Attempt resolved with exactly one balanced entry",
      description: "Checks the attempt is SUCCEEDED with a ledger entry and exactly one balanced five-line journal entry totaling 126.5000 LYD.",
      expected: "Attempt SUCCEEDED, ledgerEntryId present, requestedAmount 125.0000, one balanced 5-line entry (126.5000).",
    },
    {
      id: "case-a-replay",
      kind: "system",
      verifierId: "case-a-replay",
      label: "Idempotent replay never double-charges",
      description: "Checks after replay: same attempt SUCCEEDED, one journal entry, attemptGroup.successCount 1, one link transaction row, one Fake Rails transaction.",
      expected: "One attempt, one balanced entry, successCount 1, one link transaction row, one Fake Rails transaction.",
    },
  ],
  confirmations: [
    {
      id: "conf-unknown-pending",
      label: "Before recovery I saw Admin Sandbox Transactions show UNKNOWN (or VERIFYING) with Ledger entry —, and Fake Rails show Awaiting action with Held amount 125.0000 and Settled amount —.",
    },
    {
      id: "conf-healthy-approved",
      label: "I restored Edfali to Healthy baseline and pressed Approve under Manual FSM-safe actions in Fake Rails; the transaction became Paid.",
    },
    {
      id: "conf-inquiry-succeeded",
      label: "I resolved the attempt through the payer /pay/status page or return inquiry and saw Succeeded / Payment Complete plus a raw SUCCEEDED Admin row with one balanced entry.",
    },
    {
      id: "conf-replay-same-result",
      label: "I replayed the exact confirm request with the same CONFIRM_KEY, got the same attemptId with status SUCCEEDED, and saw no second charge or journal entry.",
    },
  ],
  failureHints: [
    {
      symptom: "Check Now `case-a-timeout` fails.",
      fix: "Read the observed lines in the result. If it reports the attempt is VERIFYING because a background poll ran before the check, that is the documented poll-race failure: do not resend confirm; reset (Data Lab `dl-reset-edfali-timeout`) and prepare a fresh link (`dl-prep-edfali-timeout`), then re-export `LINK_KEY` with the new `sbx_…` key, initiate again to get and re-export a new `ATTEMPT_ID`/`REFERENCE`, generate fresh `INIT_KEY` and `CONFIRM_KEY` values, confirm, and press Check Now immediately after the confirm response. For any other failed line (missing SUBMIT 504 outcome `UNKNOWN`, wrong `canonicalError`, wrong HTTP status, or an unexpected ledger/journal link), stop and tell the operator the check id, `linkKey`, `attemptId`, your `PA-…` reference and the exact observed lines; do not resend confirm or fake a pass.",
    },
    {
      symptom: "The Admin transaction status is `UNKNOWN` but `Fake Rails` has no row for your `PA-…` reference.",
      fix: "Check you copied the exact reference from the initiate response and that the Fake Rails portal is on the Sandbox plane; search with the Reference field and press Search. If there is still no row for that exact reference, stop and tell the operator: the transaction may not have reached the pretend bank. Include `attemptId`, the `PA-…` reference, the observed checkout/Admin status and the time; do not edit database rows or resend confirm.",
    },
    {
      symptom: "Approve cannot be pressed in Fake Rails because the transaction is not Awaiting action.",
      fix: "Approve appears under **Manual FSM-safe actions** only for a transaction in **Awaiting action**. Make sure the timeout preset was applied before initiating and that you did not already approve it.",
    },
    {
      symptom: "Admin inquiry call fails with 404 for your Sandbox attempt.",
      fix: "`POST /api/v1/admin/attempts/:id/inquire` is Live-only. Use the payer page `/pay/status?attempt_token=<PA-…>&reference=<PA-…>` (`attempt_token` required, `reference` optional duplicate) or `GET /api/v1/return/<PA-…>` for Sandbox inquiries.",
    },
    {
      symptom: "After Approve, Fake Rails still shows Held amount 125.0000.",
      fix: "Expected: approval sets status Paid and Settled amount 125.0000 but does not clear the held_amount_lyd field. Do not wait for it to become empty.",
    },
    {
      symptom: "Replaying the confirm request returns 409 ATTEMPT_NOT_CONFIRMABLE.",
      fix: "You changed CONFIRM_KEY to a different key against the already terminal attempt. Reuse the exact same CONFIRM_KEY for the replay; a different key is correctly refused.",
    },
    {
      symptom: "The Data Lab prepare action reset the workspace unexpectedly.",
      fix: "**Prepare Edfali timeout link** (`dl-prep-edfali-timeout`) resets the fixed Sandbox lab merchant workspace before seeding a new 125.0000 LYD link. Run **Reset Edfali timeout preparation** (`dl-reset-edfali-timeout`) when finished.",
    },
    {
      symptom: "A Data Lab action fails at **Run action** after Preflight showed PASSED (the panel shows **Result · Run failed** instead of **Run succeeded**).",
      fix: "Read the error code, step and message shown in the failed Result box. If it says `PREFLIGHT_REQUIRED` or `PREFLIGHT_FAILED`, press **Preflight** again (preflight expires and must be re-run), fix any failed check, then retry Run once. For any other error, or if the **Run succeeded** JSON lacks `linkKey`/`checkoutUrl`, stop and tell the operator the action id, confirmation phrase used, error code/step/message and the log id shown under the Result box; do not repeat a destructive action blindly, guess a `sbx_…` link key or edit rows by hand.",
    },
    {
      symptom: "Check Now `case-a-no-charge` fails.",
      fix: "Read the observed lines in the result. If a journal entry already exists, the attempt was resolved (for example PollWorker or an inquiry succeeded after you approved the bank): reset and repeat on a fresh attempt and check Admin **Sandbox Live Mirror → Sandbox Journal Entries** (`/sandbox/mirror/finance/journal-entries`) for your `PA-…` reference. For any other mismatch (no ledger link/zero entries not matching, or a Fake Rails row whose status is not `AWAITING_ACTION`, whose held amount is not `125.0000`, or whose settled amount is not empty), confirm your `attemptId` and `PA-…` reference and rerun Check Now once; if it still fails, stop and tell the operator the check id, `attemptId`, reference and exact observed lines; do not edit rows.",
    },
    {
      symptom: "Check Now `case-a-healthy-scenario` still fails after choosing Healthy baseline.",
      fix: "Reopen Fake Rails **Behaviour → Scenarios & chaos** (`/scenarios`) → **Edit scenario** on Edfali and check **Overall failure chance** is 0%, latency is 20–120 ms, SUBMIT weight 40 and Timeout hang weight 14; press **Save scenario** if you edited manually. Or run Data Lab **Apply Fake Rails scenarios & chaos preset** (`dl-fr-chaos-preset`, phrase `APPLY FAKE RAILS PRESET`) with **Preset scope** `rail`, **Provider rail code** `edfali` and **Bank preset** `healthy`. Press Check Now again. If it still fails after those values are saved (or after the preset action reports success), stop and tell the operator the check id, your `PA-…` reference/attempt id and the exact observed lines; do not edit Fake Rails rows by hand.",
    },
    {
      symptom: "Check Now `case-a-bank-approve` fails after you pressed Approve.",
      fix: "In Fake Rails **Transactions** search the exact `PA-…` reference and check the row status is **Paid** with **Settled amount** `125.0000`; if it is still **Awaiting action**, open **Inspect** → **Manual FSM-safe actions** → **Approve** again. Ensure you pasted the right `attemptId` and `reference`, then press Check Now again. If the row already shows **Paid** with **Settled amount** `125.0000` and the parameters are exact but `case-a-bank-approve` still fails, stop and tell the operator the check id, `attemptId`, reference and exact observed lines; do not edit Fake Rails or ledger rows by hand.",
    },
    {
      symptom: "Check Now `case-a-resolved` fails after the status page shows Succeeded.",
      fix: "Read the observed lines in the result: it names whether the attempt, ledger link, balanced entry or five journal lines differ. If the Admin Sandbox Transactions row is not yet `SUCCEEDED` (for example `UNKNOWN` or `VERIFYING`), trigger the safe inquiry again: on the payer status page press **Check status now** after the 10-second cooldown, or if you used the shell path rerun `curl -sS -w '\\nHTTP %{http_code}\\n' \"$CHECKOUT_BASE/api/v1/return/$REFERENCE?format=json\"`; neither is a second charge. Then return to this UAT Studio step, scroll to **Check Now**, and press **Check Now** on `case-a-resolved` again. If the Admin Sandbox Transactions row shows raw `SUCCEEDED` but **Ledger entry** is `—` (no ledger link), stop and tell the operator immediately with your `PA-…` reference, `attemptId` and observed lines: a terminal SUCCEEDED attempt is missing its ledger link; do not post adjustments or edit rows. If the Admin row already shows raw `SUCCEEDED` with a **Ledger entry** and the check still reports differing lines (unbalanced entry, wrong line count/account/direction/amount, or wrong memo), stop and tell the operator your `PA-…` reference, `attemptId` and the exact observed lines; do not post adjustments or edit rows by hand.",
    },
    {
      symptom: "Check Now `case-a-replay` fails after the replay curl returned HTTP 200.",
      fix: "Use the original `attemptId` and `reference` and confirm the replay used the exact same `CONFIRM_KEY` (a different key correctly returns 409 `ATTEMPT_NOT_CONFIRMABLE`). Read the observed lines: if it reports more than one link attempt row, `attemptGroup.successCount` not `1`, a missing or extra journal entry, an unbalanced or wrong total, or more than one/missing Fake Rails row, stop and report the check id, `attemptId`, `PA-…` reference and exact observed lines to the operator; do not edit rows, delete entries or resend confirm.",
    },
    {
      symptom: "The initiate or confirm `curl` command fails, prints a shell quoting error, or never returns a response.",
      fix: "Each `curl` prints `HTTP <status>` after the JSON: expected initiate `HTTP 201`, confirm/replay `HTTP 200`, wrong confirm key `HTTP 409` (`ATTEMPT_NOT_CONFIRMABLE`), and Sandbox Admin inquiry `HTTP 404`. If you see `HTTP 4xx/5xx`, read the JSON `code`/`message` before retrying: `400`/`422` means a malformed body or parameter (check the JSON quotes, `customer_mobile` `0912345678`, `idempotencyKey` format, and the expected body fields: initiate uses `railCode` and `formData`; confirm uses `otp` and `idempotencyKey`; the amount comes from the link, not the request body); `403` with `PAYMENT_CANNOT_BE_PROCESSED` means a payment guard check blocked the attempt (read the Admin Sandbox Transactions row and tell the operator); `404` with `PAYMENT_LINK_NOT_FOUND` means the wrong `LINK_KEY`. For any other `4xx` or `5xx` status (including `500`, `502`, `503` or `504`), stop and tell the operator the command, HTTP status, JSON code/message, `linkKey`, `attemptId` and timestamp; do not retry with a new key, resend confirm or edit rows. Check `CHECKOUT_BASE` is the Checkout portal URL (`http://127.0.0.1:8083` on this test server), `LINK_KEY` starts with `sbx_`, and the JSON body keeps its inner quotes. A timed-out confirm command may still have reached the platform: do not blindly resend with a new key; read `/api/v1/pay/<linkKey>/logs/<attemptId>` and Admin Sandbox Transactions first. If those show an unexpected state (a status other than `UNKNOWN`/`VERIFYING`/`SUCCEEDED`, or a ledger entry appears while the attempt is not `SUCCEEDED`), stop and report the `linkKey`, `attemptId`, `PA-…` reference, logs and Admin row to the operator; do not send another confirm. If the shell command itself failed before sending, reset and repeat on a fresh link using the Data Lab reset/prepare actions above.",
    },
  ],
  engineeringReference: {
    title: "UNKNOWN recovery, replayed confirm and status model",
    lines: [
      "Covered crates and background loop: `pg-domain-flow`, `pg-flow-engine`, `PollWorker`.",
      "Covered attempt status labels: `AttemptStatus CREATED`, `AttemptStatus INITIATING`, `AttemptStatus AWAITING_CUSTOMER`, `AttemptStatus AUTHORIZING`, `AttemptStatus VERIFYING`, `AttemptStatus UNKNOWN`, `AttemptStatus SUCCEEDED`, `AttemptStatus FAILED`, `AttemptStatus EXPIRED`, `AttemptStatus CANCELLED`, `AttemptStatus BLOCKED`, `AttemptStatus PARTIALLY_REFUNDED`, `AttemptStatus REFUNDED`, `AttemptStatus DISPUTED`.",
      "Covered Data Lab actions: `dl-prep-edfali-timeout`, `dl-reset-edfali-timeout`, `dl-fr-chaos-preset`.",
      "Covered failure paths: `Admin attempt inquiry 404 for Sandbox attempt`; `Fake Rails approved transaction keeps Held amount populated`.",
      "Public Checkout endpoints: `POST /api/v1/pay/<linkKey>/initiate` (body railCode, formData.customer_mobile, idempotencyKey 8–128 chars matching `^[A-Za-z0-9_.:-]+$`); `POST /api/v1/pay/<linkKey>/logs/<attemptId>/confirm` (body otp, idempotencyKey); `GET /api/v1/pay/<linkKey>/logs/<attemptId>`; status inquiry `GET /api/v1/return/<reference>?format=json` and page `/pay/status?attempt_token=<reference>&reference=<reference>` (`attempt_token` required; `reference` optional duplicate for display).",
      "Timeout confirm response: HTTP 200 `{attemptId, reference, status:\"UNKNOWN\", canonicalError:\"MISSING_REQUIRED_OUTPUT: status, provider_reference\", clientAction:null}`; wire log: `POST /providers/edfali/v1/confirm` HTTP 504; step logs include SUBMIT HTTP 504 outcome UNKNOWN. Query `gateway_wire_logs` read-only for `phase, method, url, response_status, error_code, latency_ms` by `attempt_id`.",
      "Resolved journal entry for 125.000 LYD: Dr GATEWAY_CLEARING 125.0000, Dr GATEWAY_FEE_EXPENSE 1.5000, Cr MERCHANT_WALLET 121.2500, Cr PLATFORM_INCOME 3.7500, Cr GATEWAY_FEE_ACCRUAL 1.5000; debit=credit=126.5000; memo `Platform-held confirmation with gateway fee accrual`. Replay confirm response on terminal success: HTTP 200 `{attemptId, status:\"SUCCEEDED\"}`; different key on terminal attempt: `409 ATTEMPT_NOT_CONFIRMABLE`.",
      "Source areas: `backend-rs/crates/pg-flow-engine/src/step.rs`, `backend-rs/crates/pg-workers/src/poll.rs`, `backend-rs/crates/pg-domain-flow/src/status.rs`, `backend-rs/crates/pg-workers/src/lifecycle_workers/deadline.rs` and `backend-rs/crates/pg-workers/src/monitor.rs`.",
    ],
  },
};
