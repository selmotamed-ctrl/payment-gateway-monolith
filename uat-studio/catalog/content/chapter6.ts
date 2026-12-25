import type { StepContent } from "../types.ts";

export const CHAPTER6_CONTENT: Record<string, StepContent> = {
  "act08-s01": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act08-s01-topic"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "v3-edfali-chain", kind: "system", verifierId: "v3-edfali-chain",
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
  "act08-s02": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act08-s02-topic", "guard-pipeline", "velocity-rule"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "v3-edfali-chain", kind: "system", verifierId: "v3-edfali-chain",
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
  "act08-s03": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act08-s03-topic", "collection-mode"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "v3-edfali-chain", kind: "system", verifierId: "v3-edfali-chain",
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
  "act08-s04": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act08-s04-topic"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "v3-edfali-chain", kind: "system", verifierId: "v3-edfali-chain",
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
  "act06-s03": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act06-s03-topic", "event-feed"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "v3-edfali-chain", kind: "system", verifierId: "v3-edfali-chain",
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
  "act06-s02": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act06-s02-topic", "webhook-signature"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "v3-edfali-chain", kind: "system", verifierId: "v3-edfali-chain",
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
  "act16-s05": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act16-s05-topic", "event-feed"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "v3-edfali-chain", kind: "system", verifierId: "v3-edfali-chain",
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
