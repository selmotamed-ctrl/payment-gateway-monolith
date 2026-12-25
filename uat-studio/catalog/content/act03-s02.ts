import type { StepContent } from "../types.ts";

export const ACT03_S02_CONTENT: StepContent = {
  shape: "Investigation",
  estimatedMinutes: 12,
  termIds: ["gateway", "step-events", "statement", "timeout", "expiry", "settlement"],
  dataLabGuidance:
    "**Skip this reset during the walkthrough.** It removes every merchant's test accounts in this Sandbox and restores the shared presets. It cannot recover a missing receipt.",
  optionalDataLab: [
    {
      actionId: "dl-fr-reset-accounts",
      label: "Reset Fake Rails simulated customer accounts",
      note: "For authorized cleanup only. Check the scope in the preview. After **Preflight · PASSED**, the action still requires the exact confirmation phrase.",
    },
  ],
  behindTheScenes: [
    "The payment gateway records the attempt in Sandbox. Fake Rails keeps its own transaction history. The receipt number connects the two, even when many payments have the same amount.",
    "A bank can confirm payment before sending a separate notification. Fake Rails tracks these deliveries independently of the payment outcome.",
    "The scenario controls future bank behaviour. Changing it cannot undo a completed sale.",
  ],
  checks: [
    {
      id: "v3-four-way-match",
      kind: "system",
      verifierId: "v3-four-way-match",
      label: "Match my receipt to the bank and journal",
      description: "Use the complete PA- reference from your Chapter 1 payment.",
      expected: "One successful 25.000 LYD attempt on its link, a balanced five-line journal and one matching PAID Edfali bank transaction.",
    },
    {
      id: "case-a-healthy-scenario",
      kind: "system",
      verifierId: "case-a-healthy-scenario",
      label: "Edfali is ready for the next payment",
      description: "Read the current Edfali settings without changing the rail.",
      expected: "Enabled, 0% failure and 20–120 ms latency with the standard failure weights.",
    },
  ],
  confirmations: [
    { id: "bank-receipt", label: "I matched the full drawer reference and settled amount to my receipt." },
    { id: "bank-scope", label: "I checked the account scope, available and held amounts, and the clearing pool for the rail." },
    { id: "bank-delivery", label: "I compared the transaction's deliveries with the Webhooks tab, including any empty result." },
    { id: "bank-settings", label: "I inspected the Edfali settings and left the bank unchanged." },
  ],
  failureHints: [
    {
      symptom: "The payment is missing or Check Now reports zero Sandbox attempts.",
      fix: "Clear the transaction filters and check the full reference. If the shop was reset, repeat the Chapter 1 Edfali sale and use its new receipt. Never substitute another customer's row.",
    },
    {
      symptom: "The full reference matches but the amount, bank status or journal disagrees.",
      fix: "Refresh once and repeat Check Now for the same receipt. If the difference remains, log a defect with the reference and the mismatched figures. Do not force an approval.",
    },
    {
      symptom: "Accounts or Clearing reports a missing authority.",
      fix: "Ask the test operator for an authorized Admin session with sandbox:secrets. If you cannot inspect those tabs, record the step as blocked.",
    },
    {
      symptom: "The payer has no merchant copy or the clearing pool is empty.",
      fix: "Clear the filters and compare both the rail and gateway with the drawer. Check whether someone reset the accounts. If you cannot establish the account or pool state, leave that confirmation unchecked and record the gap.",
    },
    {
      symptom: "Edfali looks healthy but the check fails.",
      fix: "Read the observed delay and failure weights. A custom scenario can have zero failure chance and different weights. Coordinate with the tester using the bank before restoring the baseline with recipe R6.",
    },
  ],
  engineeringReference: {
    title: "How Admin reads the bank",
    lines: [
      "admin-front /sandbox/fake-rails — Fake Rails Accounts & Clearing reads the Sandbox proxy. The transaction list supports a reference query through the API. The visible filters are Rail, Gateway and Status.",
      "GET /api/v1/admin/sandbox/fake-rails/transactions returns our_reference. The detail response supplies transaction details, step events and deliveries. The verifier compares the exact receipt with the Sandbox mirror and journal.",
      "The Admin Fake Rails Chaos tab has only three presets. The admin-front inline dialog Edit rail scenario changes individual fields. The healthy check also compares the SUBMIT weight (40) and timeout weight (14). Weights divide failures by type and phase when failures are enabled.",
      "The admin-front inline dialog Create test account adds a customer. The admin-front inline dialog Run Fake Rails transaction action changes a payment. Neither is needed to inspect an existing sale.",
      "The admin-front inline dialog Reset Fake Rails accounts and dl-fr-reset-accounts both call the Sandbox account reset. The emulator rebuilds default accounts, so a successful reset can leave a nonempty list.",
    ],
  },
};
