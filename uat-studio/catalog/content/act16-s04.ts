import type { StepContent } from "../types.ts";

export const ACT16_S04_CONTENT: StepContent = {
  shape: "Command Runbook",
  estimatedMinutes: 15,
  termIds: ["sandbox-plane", "live-plane", "execution-plane"],
  dataLabGuidance: "Use the terminal for this exercise. A second execution would move the revision again.",
  optionalDataLab: [{
    actionId: "dl-cli-pgctl-sandbox-sync",
    label: "LIVE → SANDBOX reference sync (pgctl sandbox sync)",
    note: "For a separate operator run, replace the default table list with currencies alone. After Preflight · PASSED, verify the preview before confirming.",
  }],
  behindTheScenes: [
    "The tool checks both database identities and plane stamps. The Sandbox merge, audit and counter change commit together.",
  ],
  checks: [{
    id: "v3-currency-sync", kind: "system", verifierId: "v3-currency-sync",
    label: "Match the currency merge to the current Sandbox revision",
    expected: "A pgctl reference sync merged currencies alone with positive rows, no skips and one new revision.",
    description: "Read the latest reference sync visible in Sandbox Overview.",
  }],
  confirmations: [
    { id: "plan", label: "I saw the full plan narrow to currencies alone." },
    { id: "refusal", label: "All three protected tables were rejected and the revision stayed unchanged." },
    { id: "execution", label: "I matched the new event time and both revision numbers to this run." },
  ],
  failureHints: [
    { symptom: "A connection or plane check fails.", fix: "Stop and have the operator verify the approved connections. Never change a plane stamp to make this pass." },
    { symptom: "A merge was skipped or the latest event belongs to someone else.", fix: "Compare the skipped reason and event time with the command. Keep the evidence and coordinate a new window before repeating." },
  ],
  engineeringReference: {
    title: "Reference sync evidence",
    lines: [
      "EVO-SANDBOX-SYNC uses pgctl sandbox sync. The optional dl-cli-pgctl-sandbox-sync runner uses server-held connections.",
      "The verifier reads syncAudits and liveSyncRevision from Admin Sandbox Overview. It compares the newest REFERENCE_SYNC summary with the current counter and never displays database identities.",
    ],
  },
};
