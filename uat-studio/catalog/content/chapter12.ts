import type { StepContent } from "../types.ts";

export const CHAPTER12_CONTENT: Record<string, StepContent> = {
  "act14-s01": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act14-s01-topic"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "area-a04-pay-summary", kind: "system", verifierId: "area-a04-pay-summary",
      label: "Run the mapped verifier for this step",
      description: "Read-only check against the product.",
      expected: "The mapped verifier reports the expected state.",
    }],
    confirmations: [
      { id: "done", label: "I completed this walkthrough and recorded the observed result." },
    ],
    failureHints: [
      { symptom: "A control or label is missing.", fix: "Check the route, role and plane, then retry the step." },
    ],
    engineeringReference: {
      title: "Source references",
      lines: [
        "Follow the routes and labels in the walkthrough; keep evidence and cleanup notes in BUILD_TRACKER.md.",
      "Repeat the check after any change to the environment or data.",
      ],
    },
  },
  "act14-s02": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act14-s02-topic", "authority-override"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "area-a04-pay-summary", kind: "system", verifierId: "area-a04-pay-summary",
      label: "Run the mapped verifier for this step",
      description: "Read-only check against the product.",
      expected: "The mapped verifier reports the expected state.",
    }],
    confirmations: [
      { id: "done", label: "I completed this walkthrough and recorded the observed result." },
    ],
    failureHints: [
      { symptom: "A control or label is missing.", fix: "Check the route, role and plane, then retry the step." },
    ],
    engineeringReference: {
      title: "Source references",
      lines: [
        "Follow the routes and labels in the walkthrough; keep evidence and cleanup notes in BUILD_TRACKER.md.",
      "Repeat the check after any change to the environment or data.",
      ],
    },
  },
  "act14-s03": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act14-s03-topic"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "area-a04-pay-summary", kind: "system", verifierId: "area-a04-pay-summary",
      label: "Run the mapped verifier for this step",
      description: "Read-only check against the product.",
      expected: "The mapped verifier reports the expected state.",
    }],
    confirmations: [
      { id: "done", label: "I completed this walkthrough and recorded the observed result." },
    ],
    failureHints: [
      { symptom: "A control or label is missing.", fix: "Check the route, role and plane, then retry the step." },
    ],
    engineeringReference: {
      title: "Source references",
      lines: [
        "Follow the routes and labels in the walkthrough; keep evidence and cleanup notes in BUILD_TRACKER.md.",
      "Repeat the check after any change to the environment or data.",
      ],
    },
  },
  "act14-s04": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act14-s04-topic"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "area-a04-pay-summary", kind: "system", verifierId: "area-a04-pay-summary",
      label: "Run the mapped verifier for this step",
      description: "Read-only check against the product.",
      expected: "The mapped verifier reports the expected state.",
    }],
    confirmations: [
      { id: "done", label: "I completed this walkthrough and recorded the observed result." },
    ],
    failureHints: [
      { symptom: "A control or label is missing.", fix: "Check the route, role and plane, then retry the step." },
    ],
    engineeringReference: {
      title: "Source references",
      lines: [
        "Follow the routes and labels in the walkthrough; keep evidence and cleanup notes in BUILD_TRACKER.md.",
      "Repeat the check after any change to the environment or data.",
      ],
    },
  },
};
