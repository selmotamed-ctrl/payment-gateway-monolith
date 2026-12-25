import type { StepContent } from "../types.ts";

export const ACT03_S04_CONTENT: StepContent = {
  shape: "Dashboard Audit",
  estimatedMinutes: 25,
  termIds: ["operator-case", "report-engine", "migration", "dispute", "outbox", "payout-cashout", "live-mirror", "sandbox-plane", "live-plane", "execution-plane"],
  optionalDataLab: [],
  behindTheScenes: [
    "Admin reuses the familiar screens. The route tells the layout to display the warning. A successful read of your practice receipt provides a second check on the selected data.",
  ],
  checks: [{
    id: "v3-payment-settled-balanced", kind: "system", verifierId: "v3-payment-settled-balanced",
    label: "Find my practice sale in the Sandbox books",
    description: "Supply the complete PA- reference from Chapter 1.",
    expected: "A successful 25.000 LYD payment and one balanced five-line journal entry in the mirror.",
  }],
  confirmations: [
    { id: "mirror-entry", label: "The dashboard, transactions and journal kept the warning and I matched my payment." },
    { id: "mirror-shop", label: "I checked the three shop lists and both merchant and wallet details." },
    { id: "mirror-operations", label: "I checked the seven operations lists and an individual operator case." },
    { id: "mirror-finance", label: "The four remaining finance screens stayed inside the mirror." },
    { id: "mirror-gateways", label: "I checked four connection lists, the gateway detail and its draft wizard." },
    { id: "mirror-reporting", label: "All six report destinations kept the warning." },
    { id: "mirror-system", label: "All three system destinations kept the warning." },
    { id: "mirror-exit", label: "The ordinary dashboard stayed outside the mirror after reload." },
  ],
  failureHints: [
    { symptom: "A row opens outside the mirror.", fix: "Stop and record both route patterns. Do not repeat the action on the ordinary page." },
    { symptom: "A detail view has no suitable test row.", fix: "Mark the step blocked and request an existing Sandbox fixture. Keep the relevant confirmation clear." },
  ],
  engineeringReference: {
    title: "What the two checks establish",
    lines: [
      "The Admin layout displays SandboxBanner when route.meta.sandboxMirror is set. The five parameterised pages require actual Sandbox identifiers.",
      "The payment check reads /sandbox/mirror/transactions and /sandbox/mirror/finance/journal-entries through the Admin API. It cannot inspect banner visibility or rule out every possible cross-plane write.",
    ],
  },
};
