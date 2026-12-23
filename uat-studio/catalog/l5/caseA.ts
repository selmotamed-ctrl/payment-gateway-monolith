import type { ActionBlock, Facts, Prediction } from "./types.ts";

export interface CaseAPrepStep { key: string; heading: string; facts: Facts; }

// Transcribed verbatim from screens/02-case-a-prep.md and screens/03-case-a-walk.md.
export const CASE_A_PREDICTION: Prediction = {
  "question": "What is missing between gateway and bank when the bank stops answering?",
  "options": [
    "A — A faster automatic retry of the same confirm call.",
    "B — An UNKNOWN lamp plus a way to ask the bank again later, and a latch that makes a repeated request harmless.",
    "C — A message to the buyer that the payment failed."
  ],
  "answer": "B. A timeout is not a refusal: the bank may already have taken the money. So the payment gateway records UNKNOWN, never retries a money step by itself, asks the bank later through an inquiry, and keeps the same request name so a repeat cannot charge twice.",
  "note": "Prediction only; nothing is recorded as a product result."
};

export const CASE_A_ACTIONS: ActionBlock[] = [
  {
    "id": "case-a-1",
    "title": "Action 1 · Start the payment at the checkout counter",
    "plate": "Pay counter",
    "facts": {
      "where": "Checkout portal, public, no sign-in. API (recommended for the full walk because it prints the attemptId and reference you need next): POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/initiate. Browser view: http://127.0.0.1:8083/pay/<linkKey>.",
      "do": "send the API request with the body below (use curl, Postman or any API client from this machine; the endpoint is public, no token). Or in the browser: choose the rail Edfali, type 0912345678 in Mobile number, and press Pay Now (the OTP field no longer appears on this first form after the Phase 4 fix); the browser then shows the OTP screen. Either way, write down the attemptId (UUID) and reference (PA-…).",
      "enter": "{\"railCode\":\"edfali\",\"formData\":{\"customer_mobile\":\"0912345678\"},\"idempotencyKey\":\"<your initiate key>\"}.",
      "see": "HTTP 201 JSON with attemptId, reference (PA-…), status: \"SUCCEEDED\" next to clientAction: {\"kind\":\"SHOW_OTP_FORM\",\"otp_length\":4,\"max_attempts\":3,\"resend_cooldown_seconds\":60,\"masked_phone\":\"5678\"}, and publicOutputs.actionType: \"SHOW_OTP_FORM\". In the browser the page changes to Enter Verification Code, One Time Password with hint Enter The Code Sent To 5678, Attempts Remaining: 3, Resend Code, Verify & Pay, and Payment Reference PA-…. The real attempt status on GET http://127.0.0.1:8083/api/v1/pay/<linkKey>/logs/<attemptId> is AWAITING_CUSTOMER; nobody has paid yet. Read carefully: the status:\"SUCCEEDED\" in the initiate response is the *initiate step's* outcome, not the payment attempt; the attempt is AWAITING_CUSTOMER until you confirm the code. This wording is a known contract quirk; the log endpoint is authoritative.",
      "meaning": "the guard pipeline passed, exactly one payment attempt exists, the bank received the phone number and is waiting for the code; no money has moved.",
      "ifNot": "PAYMENT_LINK_NOT_AVAILABLE → the link is not PENDING (used, expired or wrong plane); rerun R1/R2 or Data Lab prepare-case-a for a fresh link. Edfali missing → inspect Gateways → Routes health. WRONG_OTP/format error → use 0912345678 exactly. Blank page → wrong host; use http://127.0.0.1:8083/ or :8086. Page still shows Verification code on the first form → the OTP-field fix (WP-06) is not deployed; enter 1234 there and continue, and report the mismatch."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "the initiate request runs the 22-stage guard pipeline in one database transaction: idempotent replay → link/application/wallet checks → route/amount/limits/screening/AML → slot reserve → attempt group → attempt create + outbox → audit. Then the INITIATE flow step calls the bank's verify endpoint with the mobile number and returns SHOW_OTP_FORM. Nothing in INITIATE moves money."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "response shape above; GET /api/v1/pay/<linkKey>/logs/<attemptId> → status: \"AWAITING_CUSTOMER\", requestedAmount: 125.0000, currency: \"LYD\", clientAction.kind: \"SHOW_OTP_FORM\"; attempt detail (GET /api/v1/admin/sandbox/mirror/attempts/<attemptId> with an admin session) shows ledgerEntryId: null, providerReference: null, step log INITIATE HTTP 200 SUCCEEDED. Sources: backend-rs/bins/core-rs/src/routes/checkout/initiate_writes.rs; backend-rs/crates/pg-guard/src/pipeline.rs:1-45."
      }
    ],
    "obstacles": [
      "Initiate response says \"status\":\"SUCCEEDED\". That is the INITIATE step outcome, not the attempt; the attempt is AWAITING_CUSTOMER until confirm. Read attempt state from GET /api/v1/pay/<linkKey>/logs/<attemptId>.",
      "Data Lab is server-side only. No token, password or database URL is ever pasted into the browser; credentials live in the UAT service's systemd credentials.",
      "Old walkthrough addresses 5101–5104 are dead. Use :8080, :8085/:8082, :8083/:8086, :8447."
    ],
    "verifierIds": [
      "case-a-initiate"
    ]
  },
  {
    "id": "case-a-2",
    "title": "Action 2 · Send the code while the bank is quiet",
    "plate": "Unknown lamp",
    "facts": {
      "where": "the documented confirm endpoint from this machine: POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/logs/<attemptId>/confirm. Browser alternative: the OTP screen's Verify & Pay button (same result on screen, but the page chooses an idempotency key you cannot see, so the full walk with Action 7 uses the API).",
      "do": "send the JSON body below and wait about 20 seconds. Do not refresh or send it twice while waiting.",
      "enter": "{\"otp\":\"1234\",\"idempotencyKey\":\"<your confirm key>\"} with the same <linkKey> and <attemptId> from Action 1.",
      "see": "after about 20 seconds, HTTP 200 JSON {\"attemptId\":\"<same id>\",\"reference\":\"PA-…\",\"status\":\"UNKNOWN\",\"canonicalError\":\"MISSING_REQUIRED_OUTPUT: status, provider_reference\",\"clientAction\":null}. The attempt status in the Admin portal and payer logs is UNKNOWN. The Fake Rails transaction exists as Awaiting action, holding 125.0000 LYD (Action 3 proves this). In the browser, Verify & Pay shows Confirming your payment and then stops; nothing says Payment Complete. On the Sandbox Transactions page, the step logs tell the story: INITIATE 200 SUCCEEDED, VERIFY 200 VERIFYING, SUBMIT 504 UNKNOWN (~20.1 s, {\"error\":\"gateway_timeout\",\"message\":\"Upstream switch did not respond\"}), then periodic VERIFY 200 VERIFYING.",
      "meaning": "the money-moving call timed out. The bank may have taken the money, so the gateway must say UNKNOWN — neither success nor failure — and must not retry by itself.",
      "ifNot": "FAILED → the bank gave a definite refusal, so the timeout preset was not active; check R3 and use a fresh link. WRONG_OTP → the bank wanted the OTP on its own transaction record; read Expected OTP on the Fake Rails Inspect drawer and use that value (never write it down). Page hangs past 60 s → read GET /api/v1/pay/<linkKey>/logs/<attemptId>; the database attempt status is authoritative. Still AWAITING_CUSTOMER after 30 s → the confirm call never reached the gateway; resend once with the same key. If the response says VERIFYING with canonicalError: null: the poll-race fix (WP-08) is not deployed or a concurrent inquiry won; record it in Notes, do not retry, and continue — the verifier will flag it and Actions 3–7 still prove no charge until resolution."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "a money step (submit/confirm, capture) classifies a timeout, a 5xx or missing required output as ambiguous (GATEWAY_FAULT); the engine writes UNKNOWN and never retries a money step, because a second send could charge twice. A poll worker asks the bank again on a schedule; if an UNKNOWN stays unresolved past the window it raises a P1 operator case instead of guessing."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "attempt_step_logs row SUBMIT | HTTP 504 | UNKNOWN | ~20.1 s with {\"error\":\"gateway_timeout\",\"message\":\"Upstream switch did not respond\"}; gateway_wire_logs row POST https://127.0.0.1:8447/providers/edfali/v1/confirm → 504; attempt row status = UNKNOWN, canonical_error = MISSING_REQUIRED_OUTPUT: status, provider_reference, provider_reference = FK-EDFALI-…; Fake Rails transaction status = AWAITING_ACTION, held_amount_lyd = 125.0000. Sources: backend-rs/crates/pg-flow-engine/src/step.rs:9-12,630-662; backend-rs/crates/pg-workers/src/poll.rs:8-10,46-47,667; backend-rs/crates/pg-domain-flow/src/status.rs:20-35."
      }
    ],
    "obstacles": [],
    "verifierIds": [
      "case-a-timeout"
    ]
  },
  {
    "id": "case-a-3",
    "title": "Action 3 · Prove nobody has been charged yet",
    "plate": "Twin books",
    "facts": {
      "where": "Admin portal http://127.0.0.1:8080/, signed in as dev-admin@payment-gateway.local. Menu Sandbox Live Mirror → Sandbox Transactions; direct link http://127.0.0.1:8080/sandbox/mirror/transactions. Second window: Fake Rails portal Transactions https://127.0.0.1:8447/transactions, signed in as tester_admin. The Live list Operations → Transactions & Webhooks (/transactions) is the Live plane's list and must not contain this Sandbox attempt.",
      "do": "find your attempt by its reference PA-… in Sandbox Transactions and read its status and provider reference; open the Fake Rails Transactions row for the same reference and read its state. Then press Check now on the read-only card below (it reads the journal list for you; no database client is needed).",
      "enter": "the attempt reference PA-…, attempt id, and link key in the read-only card.",
      "see": "the Sandbox Transactions row shows UNKNOWN (or VERIFYING before WP-08), the provider reference FK-EDFALI-…, and Ledger entry —. Opening the row shows step logs (INITIATE/VERIFY/SUBMIT) and no ledger entry. In the Fake Rails portal the row shows Edfali, your reference PA-…, provider reference FK-EDFALI-…, 125.0000 LYD, OTP_PULL, status Awaiting action, button Inspect; the Inspect drawer shows Held amount 125.0000, Assigned fail phase SUBMIT, Assigned failure mode TIMEOUT_HANG_ABOVE_STEP_TTL, and an expected OTP (do not record it). The verifier reads 0 journal entries for your attempt.",
      "meaning": "no settlement exists yet. The bank is holding the buyer's money pending an answer, and the books have nothing; that is exactly why repeating a confirm blindly would be dangerous.",
      "ifNot": "attempt already SUCCEEDED → the timeout preset was not active on Edfali; apply R3 again and start a fresh attempt. Not found in Live Transactions → correct: a Sandbox attempt lives only on the Sandbox plane; use Sandbox Live Mirror → Sandbox Transactions or the payer log. POST /api/v1/admin/attempts/<attemptId>/inquire answers 404 PAYMENT_ATTEMPT_NOT_FOUND → expected for Sandbox attempts: that route sees Live attempts only; use the payer status page in Action 6. A journal entry exists while the attempt is unresolved → P1/P0 money defect: record the attempt id and entry id and stop."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "an attempt can be unresolved while the bank holds funds; nothing is booked until a verified provider answer is finalised. Fake Rails applies the fault at the SUBMIT phase and creates a held authorization (AWAITING_ACTION) instead of settling."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "attempt detail mirror shows attempt.status (UNKNOWN/VERIFYING), attempt.ledgerEntryId: null, stepLogs including SUBMIT HTTP 504 UNKNOWN; journal list GET /api/v1/admin/sandbox/mirror/finance/journal-entries?search=<attemptId> → total: 0; Fake Rails GET /api/v1/admin/sandbox/fake-rails/transactions?reference=<reference> → our_reference, status: \"AWAITING_ACTION\", held_amount_lyd: \"125.0000\", settled_amount_lyd: null. Sources: backend-rs/crates/pg-flow-engine/src/finalize.rs:1-25; backend-rs/bins/fake-rails-rs/src/portal.rs:5149-5185."
      }
    ],
    "obstacles": [
      "Admin attempt inquiry answers 404 for Sandbox attempts. Use the payer status/return inquiry; the admin route sees Live attempts only."
    ],
    "verifierIds": [
      "case-a-no-charge"
    ]
  },
  {
    "id": "case-a-4",
    "title": "Action 4 · Make the bank answer normally again",
    "plate": "Rehearsal stage",
    "facts": {
      "where": "Fake Rails portal → Scenarios & chaos (https://127.0.0.1:8447/scenarios), signed in as tester_admin.",
      "do": "press Edit scenario on the Edfali row; under Rail presets press Healthy baseline; press Close and reload the page.",
      "enter": "nothing.",
      "see": "toast Preset applied: Healthy baseline; the drawer shows Overall failure chance: 0%, latency 20–120 ms, failure weights returned to the default baseline (SUBMIT 40, timeout-hang 14). After reload the Edfali row reads 0%, 20–120 ms; top summary Rails with scripted failures 0. The held Fake Rails transaction from Action 2 is still Awaiting action — restoring Healthy does not approve it.",
      "meaning": "if the bank stayed silent, asking it again would just time out once more; the bank must be able to answer before the inquiry can succeed.",
      "ifNot": "still 100% → you may have changed the wrong plane or the page is stale; reload and edit Edfali again, or use the control API POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy with {} as admin. Do not approve the transaction yet."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "the Healthy baseline preset sets failure chance 0 and latency 20–120 ms but keeps the weighted failure modes at their baseline weights; probability 0 means no fault is injected. The already-created transaction keeps its assigned timeout mode from Action 2; changing the scenario affects future calls and inquiries only."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "scenario JSON overallFailureChancePercent: 0, enabled: true, phaseBreakdown.submitFailWeight: 40, failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL: 14; API POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/healthy returns {scenario:{…}}. Sources: backend-rs/bins/fake-rails-rs/src/chaos.rs:1232-1297; backend-rs/bins/core-rs/src/routes/sandbox/writes.rs:7214-7246."
      }
    ],
    "obstacles": [
      "Admin Chaos tab offers only Healthy/Flaky/Outage. Use the Fake Rails portal drawer (R3/R4) or the control API.",
      "Fake Rails /ready returned the web page before the fix. WP-07 proxies /ready; use /health if the old build is still deployed."
    ],
    "verifierIds": [
      "case-a-healthy-scenario"
    ]
  },
  {
    "id": "case-a-5",
    "title": "Action 5 · Make the bank approve the held payment",
    "plate": "Rehearsal bank hold/approve",
    "facts": {
      "where": "either path (both are honest; pick one): - Path A — Fake Rails portal (one click): Emulator → Transactions https://127.0.0.1:8447/transactions, signed in as tester_admin. - Path B — Admin portal (three-item checklist): http://127.0.0.1:8080/sandbox/fake-rails, signed in as dev-admin@payment-gateway.local, Transactions tab.",
      "do": "Path A: find the row for your reference PA-… showing Awaiting action, press Inspect, under Manual FSM-safe actions press Approve (one click, no checklist). Path B: open the row actions (button aria-label Row actions) for your reference, choose Approve, tick all three checklist items in the modal Run Fake Rails transaction action (Fake Rails transaction scope verified, Transaction action impact acknowledged, Sandbox-only scope confirmed), press Run action.",
      "enter": "Path B checklist only; nothing typed. API equivalent used by verification: POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/transactions/<transactionId>/action body {\"action\":\"APPROVE\"} (server-side with an admin session; not needed by hand).",
      "see": "Path A toast Transaction action applied; the drawer header changes to PA-… / edfali · OTP_PULL · Paid, Settled amount 125.0000 LYD; the row behind stays stale until reload. Path B toast Fake Rails transaction updated; the admin table row updates to Paid after reload. The gateway attempt stays UNKNOWN (or VERIFYING) until an inquiry asks for the answer; no new journal entry exists yet (a background poll can resolve it early; the verifier reports what it sees).",
      "meaning": "the bank's real answer now exists as PAID. The gateway still has not asked for it, so nothing is guessed.",
      "ifNot": "Approve missing → the row is not Awaiting action; check the reference and the Sandbox plane. Action fails → verify the transaction is still open; reload and retry once. Never approve a Live-plane transaction in this walkthrough."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "approval moves the Fake Rails authorization from AWAITING_ACTION to PAID and captures the held check; the provider reference stays the same. Only a later VERIFY inquiry can move the gateway attempt; the gateway does not poll the portal and does not assume success."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "Fake Rails transaction detail shows status: \"PAID\", settled_amount_lyd: \"125.0000\", held_amount_lyd: null, our_reference: \"PA-…\", provider_reference: \"FK-EDFALI-…\". Sources: backend-rs/bins/fake-rails-rs/src/portal.rs (transaction_action), backend-rs/bins/core-rs/src/routes/sandbox/writes.rs:7313-7395."
      }
    ],
    "obstacles": [],
    "verifierIds": [
      "case-a-bank-approve"
    ]
  },
  {
    "id": "case-a-6",
    "title": "Action 6 · Ask the bank for the real answer",
    "plate": "Inquiry window",
    "facts": {
      "where": "Checkout portal status page, public, no sign-in. Open the return redirect in the browser: http://127.0.0.1:8083/api/v1/return/<reference> (it should redirect to http://127.0.0.1:8083/pay/status?attempt_token=<reference>&reference=<reference>). The status page's button is Check status now. The raw JSON inquiry used by the status page is GET http://127.0.0.1:8083/api/v1/return/<reference>?format=json (HTTP 200 after the fix).",
      "do": "open the return URL once and wait for the status page to finish loading. Do not spam Check status now; the inquiry has a cooldown of about 10 seconds. If the page says the payment is still being processed, wait 15 seconds and press Check status now once.",
      "enter": "nothing; the URL carries the reference.",
      "see": "after the Phase 4 fix, /api/v1/return/<reference> redirects to the Checkout portal's own status page (no old hardcoded loopback port 5103 host), which loads the JSON result and shows Returning from the payment provider and then Payment Complete (with the status badge SUCCEEDED), Payment Reference PA-…, You can close this page and return to the merchant., button Check status now. In the Sandbox books (Admin portal → Sandbox Live Mirror → Sandbox Journal Entries, http://127.0.0.1:8080/sandbox/mirror/finance/journal-entries) there is now 1 journal entry with 5 journal lines, debits = credits = 126.500 LYD (126.5000 in the API/DB): GATEWAY_CLEARING debit 125.000; GATEWAY_FEE_EXPENSE debit 1.500; MERCHANT_WALLET credit 121.250; PLATFORM_INCOME credit 3.750; GATEWAY_FEE_ACCRUAL credit 1.500; memo Platform-held confirmation with gateway fee accrual. The shop receives 121.250 after the 3.750 commission; 1.500 is the gateway fee expense/accrual — never say the shop receives 125.0000.",
      "meaning": "the gateway trusts only a verified answer from the bank once the bank really has a result; it never guesses a payment into or out of existence. The ledger records the balanced five-line split exactly once.",
      "ifNot": "attempt stays VERIFYING or UNKNOWN → the bank still says pending: check Fake Rails is PAID (Action 5), Edfali is Healthy baseline (Action 4), wait out the ~10 s cooldown, press Check status now once. Status page shows Network error. Please try again. or redirects to the old hardcoded loopback host on port 5103 → the WP-06 deploy fix is missing; report it and verify through the payer log GET /api/v1/pay/<linkKey>/logs/<attemptId> and the journal verifier. Admin POST /api/v1/admin/attempts/<attemptId>/inquire answers 404 for Sandbox attempts (Live-only) — use the payer status/return path. Books show a second entry or unbalanced lines → record ids and stop."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "the allowed moves out of UNKNOWN are only to VERIFYING, SUCCEEDED, FAILED (or itself). No worker or person can jump it straight to SUCCEEDED on a guess. The inquiry sends the flow's VERIFY phase to the bank; only a verified provider answer that passes trusted-success facts (status, amount, reference) is finalised, and finalisation runs in one transaction that commits the link slot, posts the balanced entry and writes SUCCEEDED. A late success after FAILED/EXPIRED still books; if the link slot is already used the money goes to SUSPENSE_SETTLEMENT plus a refund draft and a P1 case — never silently kept."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/return/<reference> → HTTP 302 Location: http://127.0.0.1:8083/pay/status?...; status page GET /api/v1/return/<reference>?format=json → {\"attemptId\":\"…\",\"reference\":\"PA-…\",\"status\":\"SUCCEEDED\"}; attempt detail status: \"SUCCEEDED\", ledgerEntryId non-null, step log VERIFY HTTP 200 SUCCEEDED; journal list search <attemptId> → 1 entry; detail → 5 lines above; attempt_groups.successCount: 1. The old hardcoded loopback host on port 5103 came from DEFAULT_CHECKOUT_FRONT_BASE_URL in backend-rs/bins/checkout-edge/src/config.rs:44; WP-06 renders CHECKOUT_FRONT_BASE_URL=http://127.0.0.1:8083 from pg-deploy-plan/src/service_env.rs and adds the JSON branch in checkout-edge/src/service.rs:781-848; status page consumes it in checkout-front/src/pages/pay/status/index.tsx. Sources: pg-domain-flow/src/transition.rs:34-130; pg-flow-engine/src/finalize.rs:1-25,169-175; checkout/confirm_writes.rs:1978-2030."
      }
    ],
    "obstacles": [
      "Return redirect previously went to the old hardcoded loopback status host on port 5103. WP-06 renders CHECKOUT_FRONT_BASE_URL and adds the JSON inquiry branch; after deployment the redirect lands on the Checkout portal status page and shows Payment Complete. If the status page still points at the old loopback port 5103, the fix is not deployed; report it and verify with the payer log and the journal verifier."
    ],
    "verifierIds": [
      "case-a-resolved"
    ]
  },
  {
    "id": "case-a-7",
    "title": "Action 7 · Repeat the exact same confirm request",
    "plate": "Idempotency latch",
    "facts": {
      "where": "the confirm endpoint from Action 2: POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/logs/<attemptId>/confirm. Verify afterwards in Admin portal Sandbox Live Mirror → Sandbox Journal Entries (/sandbox/mirror/finance/journal-entries) and the attempt detail.",
      "do": "send exactly the same confirm body a second time. Then count: attempts on this link, journal entries and lines for this attempt, Fake Rails transactions for the reference.",
      "enter": "{\"otp\":\"1234\",\"idempotencyKey\":\"<the exact same confirm key from Action 2>\"} with the same <linkKey> and <attemptId>.",
      "see": "HTTP 200 {\"attemptId\":\"<same id>\",\"status\":\"SUCCEEDED\"} in a few tens of milliseconds (no new attempt id, no reference field in the short replay response). Still 1 payment attempt on the link, 1 journal entry, 5 journal lines, debits = credits = 126.5000 LYD, attempt_groups.successCount = 1; Fake Rails shows one transaction for the reference. No second charge, no second receipt.",
      "meaning": "the idempotency key names one request, and the single-winner rules make a repeat return the original answer instead of moving money again.",
      "ifNot": "a second journal entry or a second attempt appears → P0 money defect: do not retry further; record link key, attempt id, both entry ids and stop. A refusal such as 409 ATTEMPT_NOT_CONFIRMABLE with a different idempotency key is correct terminal-state protection, not a second charge. If the repeat times out, read GET /api/v1/pay/<linkKey>/logs/<attemptId> and confirm the attempt is still SUCCEEDED and the journal count is still 1 before doing anything else."
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "three locks work together: (1) the confirm handler looks up the existing attempt by (link, idempotency_key) and replays its stored result instead of running the flow again; (2) the attempt group enforces attempt_groups_single_success CHECK (success_count <= 1) and a unique (link_id, customer_fingerprint), so two parallel tries cannot both succeed; (3) finalisation takes a single-writer FINALIZING claim inside one transaction and either posts the balanced entry and advances the link slot or routes to SUSPENSE_SETTLEMENT."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "second POST …/confirm with identical body and key → HTTP 200 same attemptId, status: \"SUCCEEDED\"; payment_attempts count for the link unchanged; journal entries for the attempt still 1; lines still 5; sums 126.5000. Sources: backend-rs/bins/core-rs/src/routes/checkout/confirm_writes.rs:576-629; backend-rs/db/schema-snapshot.sql (attempt_groups_single_success); backend-rs/crates/pg-flow-engine/src/finalize.rs:1-25,112-175."
      }
    ],
    "obstacles": [],
    "verifierIds": [
      "case-a-replay"
    ]
  }
];

export const CASE_A_PREP = {
  "wallCaption": "the gap between gateway and bank",
  "h1": "Case A — The bank goes quiet",
  "lead": "A payment whose confirm call times out must not pretend it failed or succeeded. The gateway records UNKNOWN, asks the bank again later, and proves that repeating the exact request cannot charge twice.",
  "whatYouWillProve": "A payment whose confirm call times out becomes UNKNOWN — nobody pretends it failed or succeeded. After the bank approves the transaction, an honest inquiry resolves it to SUCCEEDED and posts one balanced journal entry. Repeating the exact same confirm request returns the original answer and never creates a second attempt, entry or charge.",
  "walkedExample": "link key sbx_KG4YmKILT2qFVzCW for 125.0000 LYD; attempt 01a29f55-9389-745d-b27e-57de0b578f0f, reference PA-MXZ4MKXE-6F84012524; rail and gateway edfali (Edfali, collection mode OTP_PULL, default OTP 1234, Sandbox emulated provider); Fake Rails transaction 01a29f55-9429-775c-ac25-eceabd9060d6, provider reference FK-EDFALI-1797969515561-72c58666. Never copy these literals as your own values; read your own from the screens.",
  "predictionHeading": "Name the missing part before you act",
  "youWillNeed": [
    "One fresh, payable Sandbox link for 125.0000 LYD.",
    "Admin portal account dev-admin@payment-gateway.local (role COMPLIANCE; wildcard authority including sandbox access). Password handed privately.",
    "Merchant portal account dev-merchant@payment-gateway.local (role MERCHANT_ADMIN; Sandbox workspace owner). Password handed privately.",
    "Fake Rails portal account tester_admin. Password handed privately.",
    "Never write a password, token or one-time test token into a note, file or screenshot."
  ],
  "getReadyHeading": "Get ready — two ways, one check",
  "byHandHeading": "By hand",
  "preparations": [
    {
      "key": "A1",
      "heading": "Preparation A1 — Make a fresh Sandbox workspace and fresh 125.0000 LYD link (Recipe R1, written once in data/recipes.md)",
      "facts": {
        "where": "Merchant portal http://127.0.0.1:8085/ (alias :8082), signed in as dev-merchant@payment-gateway.local (sign-in fields Email, Password, button Login; no email code for this dev account). Menu Sandbox Studio (Testing & Training) → Sandbox Overview & Seeder; direct link http://127.0.0.1:8085/portal/sandbox/overview.",
        "do": "press Reset my sandbox data, read and confirm the dialog Reset my sandbox data? (body This deletes your sandbox wallets, applications, links, payments and Fake Rails test accounts. Sandbox journal entries and GL history are retained; Live data is never touched.) with Reset. Then press Seed demo workspace.",
        "enter": "nothing (the reset dialog is a confirmation, not a typed value).",
        "see": "after reset, alert Sandbox data reset and counts 0 wallets, 0 applications, 0 payment links, 0 payments, 0.000 LYD, 0 active test tokens (journal history and Fake Rails accounts remain). After seed: alerts Sandbox demo workspace is ready and Test token (shown once): ‹pg_test_ value›. Dismiss the token notice without copying it; this walkthrough never needs it. Counts: 1 wallet, 1 application, 3 payment links, 0 payments, available 500.000 LYD, 1 active test token.",
        "meaning": "only the Sandbox practice workspace is cleared and recreated; Live rows are untouched. Reset first is required because Seed demo workspace is idempotent and leaves old links in place on a used workspace.",
        "ifNot": "missing Reset my sandbox data or Seed demo workspace → the signed-in account is wrong or sandboxEnabled is false in runtime-config.js; sign in as dev-merchant@payment-gateway.local, reload. Reset/seed error → admin check GET http://127.0.0.1:8080/api/v1/admin/sandbox/overview returns 200 with plane: \"SANDBOX\"; if not, the Sandbox core is blocked. Counts still 0 links after seed → sign out and back in, retry once. Do not use Create link on /portal/sandbox/links for this walkthrough: it currently answers 403 APP_SCOPE_VIOLATION (recorded; not a preparation path)."
      }
    },
    {
      "key": "A2",
      "heading": "Preparation A2 — Open the fresh 125.0000 LYD Sandbox link (Recipe R2)",
      "facts": {
        "where": "Merchant portal → Sandbox Studio (Testing & Training) → Sandbox Checkout Links (/portal/sandbox/links), signed in as dev-merchant@payment-gateway.local. Public payer page: http://127.0.0.1:8083/pay/<key>.",
        "do": "find the row whose amount is 125.000 LYD (title contains 125.000) and whose Payments count is 0; copy its sbx_… key (or use its Open checkout then replace the host with 127.0.0.1:8083 if it opens another origin); open http://127.0.0.1:8083/pay/<key>.",
        "enter": "nothing.",
        "see": "the page shows the Sandbox merchant's trade name (for example Sandbox Merchant 01a292ae — read the exact name shown), the provider badges Emulated · Fake Rails, Emulator, Sandbox plane, the notice Test mode — no real money will be charged with This is a test payment. No real money will be charged., Amount Charged 125.000 LYD (API value 125.0000), and Edfali among the visible rails. Reserve this link; do not pay it yet.",
        "meaning": "gives you the public pay counter used by the case, tied to the practice plane.",
        "ifNot": "no links → run Preparation A1 again. Blank page or wrong port → use http://127.0.0.1:8083/ (public) or http://127.0.0.1:8086/ (LAN); 5101–5104 are dead. Edfali missing → inspect Gateways → Routes; the rail's route is unhealthy or hidden."
      }
    },
    {
      "key": "A3",
      "heading": "Preparation A3 — Make Edfali time out on confirm (Recipe R3)",
      "facts": {
        "where": "Fake Rails portal https://127.0.0.1:8447/ (note https; accept the internal test certificate). Sign in with Username tester_admin, Password ‹handed›, button Sign in. Menu Behaviour → Scenarios & chaos; direct link https://127.0.0.1:8447/scenarios.",
        "do": "in the Rail scenarios table find the Edfali row and press its Edit scenario button (clicking the row does nothing). In the drawer Scenario editor, under Rail presets, press Timeout on confirm. Press Close; reload the page.",
        "enter": "nothing.",
        "see": "toast Preset applied: Timeout on confirm. The drawer shows Overall failure chance: 100%, latency min 40 / max 250 ms, phase weights INITIATE (start request) 0 / SUBMIT (money-moving confirm) 100 / VERIFY (status check) 0 / WEBHOOK (provider callback) 0 / REFUND (money back) 0, failure mode Timeout hang above step TTL weight 100. After reload the Edfali row reads 100%, Faults possible, 40–250 ms; top summary Rails with scripted failures 1. Do not use the Global presets row at the top; it changes every rail.",
        "meaning": "the pretend bank takes the confirm request and never answers within the step timeout — a dead network with no real money.",
        "ifNot": "sign-in fails → use https and accept the certificate. Preset or drawer missing → stale page or older deployment; fallback API with your admin session: POST http://127.0.0.1:8080/api/v1/admin/sandbox/fake-rails/scenarios/preset/edfali/timeout_on_confirm body {}. An Admin Chaos tab showing only Healthy/Flaky/Outage is a known limit; use this portal or the API."
      }
    }
  ],
  "dataLabHeading": "Data Lab (quick) — one click away",
  "dataLabCopy": {
    "heading": "Data Lab (quick) — one click away",
    "actionLine": "Action page: /data-lab/actions/prepare-case-a, titled Prepare timeout-on-confirm Sandbox payment. Banner: Preparation only — Data Lab never performs the behaviour under test.",
    "whatHeading": "What the tester does here:",
    "willDoHeading": "What Run will do:",
    "willDo": [
      "Reset the fixed Sandbox lab merchant workspace and seed a fresh 125.0000 LYD payment link.",
      "Apply timeout_on_confirm to edfali on the Sandbox plane.",
      "Return the link key and rail so the shared ready check can prove both facts."
    ],
    "facts": {
      "where": "UAT Studio → Data Lab → Prepare timeout-on-confirm Sandbox payment (/data-lab/actions/prepare-case-a).",
      "do": "press Preflight and wait until all five checks are green (Preflight passed — ready to run.). Then type the exact phrase PREPARE CASE A in Confirmation phrase and press Run.",
      "enter": "the exact phrase PREPARE CASE A in Confirmation phrase (Preflight is required on the action page before Run enables). Amount is fixed at 125.0000 LYD; rail fixed at Edfali; plan fixed at Sandbox; nothing else is entered.",
      "see": "before Run, this preparation screen lists the three steps under What Run will do:. After Run succeeds, a result card lists the fresh sbx_… link key, checkout URL http://127.0.0.1:8083/pay/<key>, amount 125.0000 LYD, rail edfali, plane Sandbox, scenario timeout_on_confirm active (overallFailureChancePercent 100, submit fail weight 100, TIMEOUT_HANG_ABOVE_STEP_TTL 100), workspace 1 wallet, 1 application, 3 payment links, 0 payments, and the completed list:",
      "meaning": "replaces the three preparation actions above with one server-side preparation action; it never starts, confirms or approves the payment under test — you still do every behaviour step by hand.",
      "ifNot": "action says Not available or an error → read the exact reason line (it names the missing credential or product endpoint) and use By hand. Report the action id and reason in Notes. Running it again performs a fresh reset+seed and returns a new link key."
    }
  },
  "readyHeading": "You are ready when — the same check for both ways",
  "readyLines": [
    "In the Fake Rails portal, Edfali shows 100% failure with Timeout hang above step TTL weight 100 (preset Timeout on confirm).",
    "Opening your fresh sbx_ link at http://127.0.0.1:8083/pay/<key> shows the Sandbox merchant, Amount Charged 125.000 LYD (API 125.0000), the test-mode notice, and Edfali among the visible rails."
  ],
  "verifierId": "case-a-ready",
  "fieldLabel": "Your sbx_ link key",
  "placeholder": "sbx_…",
  "failedLine": "Not ready yet — the bank is not quiet, or the link is not a fresh 125.0000 LYD Sandbox link. Read the red items and fix them, then press Check now again."
};
