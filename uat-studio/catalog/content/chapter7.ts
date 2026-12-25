import type { StepContent } from "../types.ts";

export const CHAPTER7_CONTENT: Record<string, StepContent> = {
  "act09-s01": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act09-s01-topic"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "v3-four-way-match", kind: "system", verifierId: "v3-four-way-match",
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
  "act09-s03": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act09-s03-topic"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "v3-four-way-match", kind: "system", verifierId: "v3-four-way-match",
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
  "act09-s04": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act09-s04-topic", "expiry-housekeeping", "expiry-sweeper", "outbox-relay"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "v3-four-way-match", kind: "system", verifierId: "v3-four-way-match",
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
  "act07-s09": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act07-s09-topic"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "v3-four-way-match", kind: "system", verifierId: "v3-four-way-match",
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
  "act02-s04": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act02-s04-topic", "service-worker", "outbox-relay"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "v3-four-way-match", kind: "system", verifierId: "v3-four-way-match",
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
  "act16-s03": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act16-s03-topic", "service-worker"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "v3-four-way-match", kind: "system", verifierId: "v3-four-way-match",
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
