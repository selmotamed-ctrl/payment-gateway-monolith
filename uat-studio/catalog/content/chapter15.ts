import type { StepContent } from "../types.ts";

export const CHAPTER15_CONTENT: Record<string, StepContent> = {
  "act18-s01": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["golden-vector", "migration", "verification-runner"],
    optionalDataLab: [],
    behindTheScenes: [
      "vr-verify-golden checks 55 SHA-256 golden vectors; vr-verify-route-contract verifies all 672 routes; vr-verify-codegen verifies DB metadata matches generated types.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify stack health before contract audit",
      description: "Confirms deployed services are healthy.",
      expected: "All health checks report ok.",
    }],
    confirmations: [
      { id: "contracts-checked", label: "I ran or inspected vr-verify-golden, vr-verify-codegen, vr-verify-route-contract, and vr-evolution-e2e." },
    ],
    failureHints: [
      { symptom: "vr-evolution-e2e reports preflight failure.", fix: "Record honestly when the packaged binary is not installed on this test server." },
    ],
    engineeringReference: {
      title: "Codegen, route contract & golden vectors",
      lines: [
        "core-rs schema, core-rs routes (export|check), core-rs migrate, pg-types",
        "Runners: vr-verify-route-contract, vr-verify-golden, vr-verify-codegen, vr-evolution-e2e",
      ],
    },
  },
  "act18-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["mtls", "backup"],
    optionalDataLab: [],
    behindTheScenes: [
      "pgctl hard-refuses --fast when ENVIRONMENT=production and never bypasses missing PKI, state backups, or secrets.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify stack health",
      description: "Confirms deployed services managed by pgctl are healthy.",
      expected: "All health checks report ok.",
    }],
    confirmations: [
      { id: "pgctl-audited", label: "I audited the pgctl command families and verified production safety guards." },
    ],
    failureHints: [
      { symptom: "pgctl stops on missing prerequisite.", fix: "Supply the missing credential or state backup; never disable safety checks." },
    ],
    engineeringReference: {
      title: "pgctl lifecycle CLI",
      lines: [
        "pgctl, core-rs admin, pg-deploy-config, pg-deploy-plan",
        "Full command families documented in walkthrough table.",
      ],
    },
  },
  "act18-s03": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["verification-runner"],
    optionalDataLab: [],
    behindTheScenes: [
      "vr-bench-smoke requires UAT_BENCH_TARGET_ENV; when unconfigured it reports preflight failure honestly.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify stack health",
      description: "Confirms services are healthy before reviewing benchmark gates.",
      expected: "All health checks report ok.",
    }],
    confirmations: [
      { id: "bench-reviewed", label: "I inspected pg-bench, fake-rails-load, and vr-bench-smoke status." },
    ],
    failureHints: [
      { symptom: "vr-bench-smoke preflight fails.", fix: "Set UAT_BENCH_TARGET_ENV only on an isolated benchmark target." },
    ],
    engineeringReference: {
      title: "Performance & stress tooling",
      lines: [
        "pg-bench, fake-rails-load",
        "Runner: vr-bench-smoke",
      ],
    },
  },
  "act18-s05": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["go-live-gates", "checknow", "data-lab"],
    optionalDataLab: [],
    behindTheScenes: [
      "The Go-Live Gate requires all 86 steps authored and verified, every required system check PASSED, every confirmation checked, and zero open defects.",
    ],
    checks: [{
      id: "v3-stack-health", kind: "system", verifierId: "v3-stack-health",
      label: "Verify final stack health before sign-off export",
      description: "Confirms all services remain healthy at sign-off time.",
      expected: "All health checks report ok.",
    }],
    confirmations: [
      { id: "coverage-713", label: "I confirmed 713 of 713 surface items are mapped in /coverage." },
      { id: "signoff-exported", label: "I exported the sign-off packet in Markdown, JSON, and CSV from /signoff." },
    ],
    failureHints: [
      { symptom: "Go-Live Gate remains BLOCKED.", fix: "Expected until every required check, confirmation, and defect triage item is genuinely complete." },
    ],
    engineeringReference: {
      title: "Coverage audit & sign-off exports",
      lines: [
        "/coverage — 12-tab Coverage Matrix (713 items)",
        "/signoff — Go-Live Gate & Markdown/JSON/CSV exports",
      ],
    },
  },
};
