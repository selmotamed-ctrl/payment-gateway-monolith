// Reusable setup recipes (fresh text for UAT Studio v3.2).
import type { Recipe } from "./types.ts";

export const RECIPES: Recipe[] = [
  {
    id: "R1",
    title: "Sign in to the Admin portal for the first time",
    purpose: "Open a staff session in the Admin portal so later chapters can inspect and operate the gateway.",
    whenToUse: "At the start of Chapter 1 and whenever the Admin portal asks you to sign in.",
    steps: [
      "Open the Admin portal at http://127.0.0.1:8080/ (the owner may give another base URL for a remote test server).",
      "On the sign-in card titled Admin Back Office, enter the handed admin email in the Email or phone field and the handed password in the Password field.",
      "Press Login. If the account has MFA switched on, the screen changes to MFA code; enter the newest six-digit code sent to the registered email address or phone, then press Verify. The code is valid for five minutes.",
      "You land on the Dashboard, with a header role badge and a left navigation where Overview is the first section.",
    ],
    notes: [
      "The dev test accounts (dev-admin@payment-gateway.local, dev-checker@payment-gateway.local) have MFA off and are handed privately for first-day testing. The four UAT fixture accounts (uat.datalab, uat.operator, uat.verifier, uat.caseb.owner) also have MFA off and are used by UAT Studio server tasks and specific chapters.",
      "The six-digit code is an email/SMS code, not an authenticator-app TOTP code. If no delivery channel is configured, login returns NO_DELIVERY_CHANNEL.",
      "Never type a password or code into UAT Studio notes, a screenshot, or a chat message.",
    ],
    relatedStepIds: ["act01-s02", "act01-s04", "act01-s05", "act12-s01"],
  },
  {
    id: "R2",
    title: "Sign in to the Merchant portal as the practice shop",
    purpose: "Open the shop's workspace so you can create Sandbox links and see its wallet and payments.",
    whenToUse: "Before using Sandbox Studio or checking a payment from the merchant side.",
    steps: [
      "Open the Merchant portal at http://127.0.0.1:8085/ and choose Login in the header if the landing page appears.",
      "Enter the handed practice-merchant email (dev-merchant@payment-gateway.local) in the Email field and its password in Password.",
      "Press Login. If the account requires MFA, enter the newest six-digit email code and press Verify.",
      "The portal opens at /portal/dashboard. The left navigation shows sections named Overview, Money, Commerce, Sandbox Studio (Testing & Training), Sandbox Live Mirror and Developer.",
    ],
    notes: [
      "The practice shop is the Development Test Merchant; its application is Development Store.",
      "Merchant Sandbox Studio starts at Sandbox Overview (/portal/sandbox/overview). The amber banner reads Sandbox execution plane and has an Exit sandbox button that returns to /portal/dashboard?live=1.",
      "Create link in Sandbox Checkout Links works for a custom Sandbox link when the non-production deploy setting DEV_MERCHANT_UNSCOPED=true is applied by the dev-users bootstrap. If that flag is off, the practice shop login token stays scoped to its Live application and Create link answers 403 APP_SCOPE_VIOLATION: the fixed seeded links (125.0000, 1500.0000 and 25000.0000 LYD) cannot replace a custom amount, so ask the operator to enable DEV_MERCHANT_UNSCOPED=true and re-run the dev-users bootstrap, then sign in again. Never change scope rows by hand.",
    ],
    relatedStepIds: ["act01-s02", "act06-s01", "act06-s03", "act07-s02"],
  },
  {
    id: "R3",
    title: "Sign in to the Fake Rails tester portal",
    purpose: "Open the pretend bank console so you can inspect transactions, accounts and scenarios.",
    whenToUse: "Before any step that sets a bank fault, checks a held transaction or approves a payment in Fake Rails.",
    steps: [
      "Open https://127.0.0.1:8447/ and accept the internal test certificate if the browser warns about it. Keep https; do not switch to plain http.",
      "On the card Sign in to the tester portal, enter the handed tester username (tester_admin is prefilled) and password.",
      "Press Sign in. You land on Dashboard & readiness.",
      "The left navigation groups are Overview, Emulator, Behaviour and System.",
    ],
    notes: [
      "The tester password comes from the deployment secret (FAKE_RAILS_ADMIN_PASSWORD) and is never shown in the portal.",
      "The deployed emulator is configured to the Sandbox execution plane, so its scenarios and transactions are Sandbox test data.",
      "This portal is only for the emulator; real providers are never contacted.",
    ],
    relatedStepIds: ["act01-s02", "act03-s02", "act03-s03", "act09-s02"],
  },
  {
    id: "R4",
    title: "Get a fresh Sandbox demo workspace and links",
    purpose: "Create or reset a clean practice workspace with a funded wallet, an application and payable links.",
    whenToUse: "Before a Sandbox payment walkthrough when the workspace is empty or needs to be clean.",
    steps: [
      "Sign in to the Merchant portal (R2) and open Sandbox Studio (Testing & Training) → Sandbox Overview (/portal/sandbox/overview).",
      "Press Reset my sandbox data, read the confirmation text, and press Reset. The alert Sandbox data reset appears; wallet, application, link and payment counts return to zero, while Sandbox journal history remains.",
      "Press Seed demo workspace. The alert Sandbox demo workspace is ready appears, and a Test token (shown once) notice may appear. Dismiss the token notice without copying it unless a step asks for an API token.",
      "The page shows one wallet, one application, three payment links for 125.000, 1500.000 and 25000.000 LYD, and 500.000 LYD available.",
      "Open Sandbox Checkout Links to see the links. Press Copy checkout URL on the 125.000 LYD link (or the amount your step names) and open it at http://127.0.0.1:8083/pay/<key>.",
    ],
    notes: [
      "Create link works for a custom Sandbox link (for example the 25.0000 LYD link in act07-s02) when DEV_MERCHANT_UNSCOPED=true is enabled in the local deploy config and applied by the dev-users bootstrap. If the flag is off, the practice shop stays scoped to its Live application and Create link answers 403 APP_SCOPE_VIOLATION; ask the operator to enable the approved non-production setting and sign in again instead of changing scope rows by hand.",
      "A link key starts with sbx_ and belongs only to the Sandbox plane.",
      "The seed requires Sandbox authority; if the buttons are missing, check that you are signed in as the practice merchant and that Sandbox is enabled on this deployment.",
    ],
    relatedStepIds: ["act03-s01", "act06-s03", "act07-s02", "act09-s02"],
  },
  {
    id: "R5",
    title: "Set Edfali to time out on confirm in Fake Rails",
    purpose: "Make the pretend Edfali bank accept a confirm request and then wait longer than the gateway will wait.",
    whenToUse: "Before running the silent-bank drill in act09-s02 or act07-s09.",
    steps: [
      "Sign in to the Fake Rails portal (R3). Open Behaviour → Scenarios & chaos (/scenarios).",
      "Find the Edfali row in the Rail scenarios table and press Edit scenario.",
      "In the drawer titled Edfali, under Rail presets, press Timeout on confirm. The preset sets Overall failure chance to 100, Submission phase · SUBMIT weight to 100, Timeout hang above step TTL weight to 100 and latency to 40–250 ms.",
      "Optionally adjust nothing else; press Save scenario (the preset call already saved the scenario). The toast Preset applied: Timeout on confirm appears.",
      "Press Close and reload the page. The Edfali row now shows 100% and the badge Faults possible; Rails with scripted failures is 1.",
    ],
    notes: [
      "Do not use the Global presets card at the top unless the chapter explicitly wants every rail changed.",
      "Choosing only the single field Timeout hang above step TTL is not enough: the overall failure chance and the SUBMIT phase weight must also make a failure likely. Use the Timeout on confirm preset or set all three values.",
      "The Admin portal's Fake Rails Chaos tab exposes only Healthy preset, Flaky preset and Outage preset; use this Fake Rails portal drawer for the full set of five presets.",
    ],
    relatedStepIds: ["act09-s02", "act07-s09", "act03-s03"],
  },
  {
    id: "R6",
    title: "Restore Edfali to the Healthy baseline in Fake Rails",
    purpose: "Let the pretend bank answer normally again before asking it for a payment result.",
    whenToUse: "After triggering a fault and before an inquiry or a fresh payment.",
    steps: [
      "In Fake Rails portal open Behaviour → Scenarios & chaos (/scenarios).",
      "Press Edit scenario on the Edfali row.",
      "Under Rail presets press Healthy baseline. Overall failure chance becomes 0%, latency becomes 20–120 ms, and the failure weights return to their baseline (SUBMIT 40, timeout-hang 14).",
      "Press Save scenario (or Close if the preset already saved it) and reload the page. The Edfali row shows 0% and the top summary shows Rails with scripted failures 0.",
    ],
    notes: [
      "Restoring Healthy does not approve a transaction that is already Awaiting action; use R7 separately.",
      "Existing transactions keep their assigned failure mode; the scenario affects future calls and inquiries.",
    ],
    relatedStepIds: ["act09-s02", "act07-s09", "act03-s03"],
  },
  {
    id: "R7",
    title: "Approve a held Fake Rails transaction",
    purpose: "Give the pretend bank a final paid answer for a transaction that timed out and is holding funds.",
    whenToUse: "After a payment timed out and the Fake Rails transaction shows Awaiting action.",
    steps: [
      "In the Fake Rails portal open Emulator → Transactions (/transactions).",
      "Find the row whose Reference is your PA-… reference and whose Status is Awaiting action. Press Inspect to open the transaction detail drawer.",
      "Under Manual FSM-safe actions press Approve. A toast confirms the action; the drawer header changes to Paid, Settled amount shows the amount, and the gateway attempt is still unresolved until an inquiry runs.",
      "Close the drawer and reload the table to see Paid in the row.",
    ],
    notes: [
      "The approved transaction shows Paid (not Settled); Settled amount is the money field in the detail drawer.",
      "After approval the Held amount field can still display the original held amount in the API/detail; the status and settled amount are the proof that the bank approved.",
      "The Admin Fake Rails page /sandbox/fake-rails has a second honest path: open its Transactions tab, use the row actions Approve, and complete the three checklist items in the Run Fake Rails transaction action dialog before pressing Run action.",
    ],
    relatedStepIds: ["act09-s02", "act07-s09", "act03-s02"],
  },
  {
    id: "R8",
    title: "Use the confirm API with a chosen idempotency key",
    purpose: "Run the timeout drill and replay the exact same confirm request so idempotency can be proven.",
    whenToUse: "For act09-s02, because the Checkout page generates its own hidden idempotency key and has no field for a custom key.",
    steps: [
      "Prepare a Sandbox link (R4 or Data Lab dl-prep-edfali-timeout) and note its linkKey and amount. The link must still be PENDING.",
      "Send initiate with an idempotency key you choose (8–128 characters from letters, digits and . _ : -, for example init-act09-0001): POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/initiate with JSON body {\"railCode\":\"edfali\",\"formData\":{\"customer_mobile\":\"0912345678\"},\"idempotencyKey\":\"init-act09-0001\"}.",
      "Copy the attemptId and reference (PA-…) from the HTTP 201 response. Treat the response field status:\"SUCCEEDED\" as the INITIATE step's outcome only; GET /api/v1/pay/<linkKey>/logs/<attemptId> shows the attempt is AWAITING_CUSTOMER.",
      "Set Edfali to Timeout on confirm (R5). Send the confirm request with OTP 1234 and a confirm key you choose: POST http://127.0.0.1:8083/api/v1/pay/<linkKey>/logs/<attemptId>/confirm with JSON body {\"otp\":\"1234\",\"idempotencyKey\":\"confirm-act09-0001\"}. Wait about twenty seconds for the gateway step timeout.",
      "The response is HTTP 200 with status UNKNOWN and canonicalError MISSING_REQUIRED_OUTPUT: status, provider_reference. Do not click Verify & Pay again during this wait.",
      "Follow the chapter steps to restore Healthy (R6), approve the held transaction (R7) and open the status page http://127.0.0.1:8083/pay/status?attempt_token=<reference>&reference=<reference>, pressing Check status now once the cooldown allows.",
      "After the attempt is SUCCEEDED, replay the exact same confirm request (same URL, same JSON body, same idempotency key). The response is HTTP 200 containing only attemptId and status SUCCEEDED. Count the attempts and journal entries to prove there is still one of each.",
    ],
    notes: [
      "Both checkout endpoints reject unknown JSON fields (strict validation). Use only the allowed fields shown above.",
      "In this timeout drill OTP 1234 passes only because the Fake Rails timeout fault returns HTTP 504 before OTP validation. Normal Edfali payments use a live per-transaction OTP shown in the Sandbox Test Assistant; do not treat 1234 as a universal code.",
      "An idempotency key must be 8 to 128 characters matching [A-Za-z0-9_.:-]+. Write down your keys for the replay.",
      "If you use a different idempotency key on a terminal attempt, a 409 ATTEMPT_NOT_CONFIRMABLE refusal is correct protection, not a second charge.",
      "The status can show VERIFYING briefly while PollWorker runs its own inquiry. Judge the result by the attempt status, the zero/one journal entries and the lack of a second charge.",
    ],
    relatedStepIds: ["act09-s02", "act07-s02"],
  },
  {
    id: "R9",
    title: "Read a six-digit email code from the local mail sink",
    purpose: "Find the newest verification or password-reset code for an account whose MFA or reset is sent by email.",
    whenToUse: "When a sign-in, invitation or password reset says a six-digit code was emailed on the test server.",
    steps: [
      "Open the mail sink web inbox. On the loopback test server it is http://127.0.0.1:1080/; on the deployed UAT vhost it is under /mail/ with the same basic-auth credentials as UAT Studio, or use the URL the owner gives you.",
      "Find the message whose timestamp is newer than the moment you pressed the button, and open it. Older messages stay in the list; only the newest code works.",
      "Type the six-digit code into the Verification Code or MFA code field and press Verify or submit the form.",
      "If no message appears, wait a few seconds and refresh once. Repeated requests are rate-limited.",
    ],
    notes: [
      "Never copy a password or code into a note or screenshot.",
      "The mail sink is in memory; restarting it clears old messages.",
      "Seeded dev accounts and UAT fixtures have MFA off, so they do not trigger a code. To see this flow, use an account with MFA enabled or the Forgot password? flow.",
    ],
    relatedStepIds: ["act01-s02", "act01-s04", "act02-s02", "act05-s01"],
  },
  {
    id: "R10",
    title: "Start and confirm a normal Edfali Sandbox payment",
    purpose: "Complete a clean practice payment from the Checkout page and keep its reference.",
    whenToUse: "For the first payment in Chapter 1 and any happy-path Sandbox payment.",
    steps: [
      "Open the Sandbox payment link at http://127.0.0.1:8083/pay/<sbx_key>. Check the merchant name, amount, test-mode notice and that Edfali appears under Choose Payment Method.",
      "Choose Edfali, enter the mobile number 0912345678 in the phone field, and press Pay Now.",
      "The screen changes to Enter Verification Code with a One Time Password field. Read the live code in the Sandbox Test Assistant → Live OTP & Simulator and enter it (or press Auto-fill & confirm OTP), then press Verify & Pay.",
      "Wait for the receipt: the badge says Payment Complete and the Payment Reference starts with PA-…. Write the reference in your notes (not in UAT Studio as a secret).",
      "Open Admin Sandbox Live Mirror → Sandbox Transactions and find the same PA-… row; open it to reach its journal entry after it links to Ledger entry.",
    ],
    notes: [
      "Edfali derives a live OTP for each transaction; 1234 is not the general code and will normally be rejected. Read the value in Sandbox Test Assistant → Live OTP & Simulator or Fake Rails transaction detail Expected OTP. (In the timeout drill only, 1234 reaches syntactic validation because the fault fails before OTP checking.)",
      "After pressing Pay Now, the initiate response can say status SUCCEEDED; ignore that wording and judge the payment by the receipt and the attempt status after Verify & Pay.",
      "Never verify a Live-plane payment as a practice step.",
    ],
    relatedStepIds: ["act07-s02", "act07-s08"],
  },
  {
    id: "R11",
    title: "Find the same payment in the four places",
    purpose: "Cross-check one sale across Checkout, Merchant Sandbox, Admin Sandbox Mirror and Fake Rails.",
    whenToUse: "Immediately after a clean Sandbox payment so the trail is fresh.",
    steps: [
      "Checkout: keep the receipt open; note Payment Reference PA-… and Payment Complete.",
      "Merchant portal: open Sandbox Studio → Sandbox Payments & Ledger (/portal/sandbox/payments), find the PA-… row, open its detail and read Gateway fee, Platform commission and Net to merchant.",
      "Merchant wallet: open Sandbox Wallets (/portal/sandbox/wallets), note the Available balance and open the wallet Ledger tab to see the lines posted by the payment.",
      "Admin Sandbox Live Mirror: open /sandbox/mirror/transactions, find the PA-… row and confirm Status is SUCCEEDED and Ledger entry is a link. Open the link to read the balanced Journal entry; also open /sandbox/mirror/finance/invariant and check Drift is zero.",
      "Fake Rails portal: open Transactions (/transactions), find the PA-… row and open Inspect; confirm Status is Paid and read Amount, Settled amount and the step events.",
    ],
    notes: [
      "The main Admin Dashboard reads the Live plane. A Sandbox payment must not change its Gross Volume, Unknown Backlog or other Live metrics; use Sandbox Live Mirror → Sandbox Dashboard for Sandbox figures.",
      "The shop's wallet rises by the amount minus the platform commission. The gateway fee is a separate expense and accrual, not a deduction from the shop's credited amount.",
      "The Admin transactions column is labelled Ledger entry; an unresolved attempt shows an em dash (—) instead of a link.",
    ],
    relatedStepIds: ["act07-s08", "act01-s03", "act10-s02"],
  },
  {
    id: "R12",
    title: "Read a Check status now result on the payer status page",
    purpose: "Ask the bank for the real outcome of an unresolved Sandbox payment safely.",
    whenToUse: "After the bank has approved a held transaction and you need the gateway to resolve UNKNOWN.",
    steps: [
      "Open http://127.0.0.1:8083/pay/status?attempt_token=<reference>&reference=<reference>, or follow the return URL from the payment.",
      "The page title is Returning from the payment provider. It polls automatically; the manual button is Check status now.",
      "Press Check status now once if needed. A short cooldown (about ten seconds) prevents repeated inquiries; wait if the button does not trigger a new check yet.",
      "When the bank answers PAID, the page shows Payment Complete with the Payment Reference and the message You can close this page and return to the merchant. The attempt moves through VERIFYING to SUCCEEDED and exactly one journal entry appears.",
    ],
    notes: [
      "An inquiry never moves money again; it only asks the bank for the status of the existing transaction.",
      "Admin POST /api/v1/admin/attempts/<id>/inquire looks at Live attempts only and returns 404 for a Sandbox attempt; use this payer status page for Sandbox payments.",
      "If the page still says Your payment is still being processed, confirm the Fake Rails transaction is Paid and Edfali is Healthy baseline, wait for the cooldown and press Check status now once more.",
    ],
    relatedStepIds: ["act09-s02", "act08-s04"],
  },
];

export const RECIPE_BY_ID: ReadonlyMap<string, Recipe> = new Map(RECIPES.map((recipe) => [recipe.id, recipe]));

export function getRecipe(id: string): Recipe | null {
  return RECIPE_BY_ID.get(id) ?? null;
}

export function recipesForStep(stepId: string): Recipe[] {
  return RECIPES.filter((recipe) => recipe.relatedStepIds.includes(stepId));
}
