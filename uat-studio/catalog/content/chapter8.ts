import type { StepContent } from "../types.ts";

export const CHAPTER8_CONTENT: Record<string, StepContent> = {
  "act10-s01": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act10-s01-topic", "commission-profile"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "area-a06-journal-entry", kind: "system", verifierId: "area-a06-journal-entry",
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
  "act10-s02": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act10-s02-topic"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "area-a06-journal-entry", kind: "system", verifierId: "area-a06-journal-entry",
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
  "act10-s03": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act10-s03-topic"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "area-a06-journal-entry", kind: "system", verifierId: "area-a06-journal-entry",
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
  "act10-s04": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act10-s04-topic"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "area-a06-journal-entry", kind: "system", verifierId: "area-a06-journal-entry",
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
  "act10-s05": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act10-s05-topic", "statement-schedule"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "area-a06-journal-entry", kind: "system", verifierId: "area-a06-journal-entry",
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
  "act16-s06": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["step-act16-s06-topic"],
    optionalDataLab: [],
    behindTheScenes: [
      "This page follows the same source-verified controls as the benchmark page.",
    ],
    checks: [{
      id: "area-a06-journal-entry", kind: "system", verifierId: "area-a06-journal-entry",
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
