import type { StepContent } from "../types.ts";

export const CHAPTER14_CONTENT: Record<string, StepContent> = {
  "act17-s01": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["admin-portal", "merchant-portal"],
    optionalDataLab: [],
    behindTheScenes: [
      "The Interactive Guide v2 serves books, articles, glossary entries, playbooks, 27 safeguard cards, 140 edge cases, and interactive tools.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for /guide.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "guide-checked", label: "I visited the Guide v2 routes, search modal, SafeguardDialog, and TransformSandbox." },
    ],
    failureHints: [
      { symptom: "Guide search returns no hits.", fix: "Clear any active filter and try a common term such as ledger or idempotency." },
    ],
    engineeringReference: {
      title: "Admin Interactive Guide v2",
      lines: [
        "admin-front /guide, /guide/book/:bookId, /guide/a/:articleId, /guide/glossary/:slug?",
        "admin-front /guide/tools/:tool?, /guide/playbook/:id?, /guide/cards/:id?, /guide/edge-cases",
      ],
    },
  },
  "act17-s02": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["simulator", "companion-app"],
    optionalDataLab: [],
    behindTheScenes: [
      "All 6 simulators run entirely in the browser using exact decimal arithmetic and never mutate server state.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for /guide/tools.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "simulators-6", label: "I verified all 6 exact-decimal browser simulators run with zero console errors." },
    ],
    failureHints: [
      { symptom: "Simulator output looks blank.", fix: "Enter a sample input or select a preset scenario." },
    ],
    engineeringReference: {
      title: "Browser Simulators",
      lines: [
        "AttemptStateExplorer, CryptoLab, EvolutionPolicyLab",
        "LedgerExplorer, TransformSandbox, VisibleRailsExplainer",
      ],
    },
  },
  "act17-s03": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["academy", "certificate"],
    optionalDataLab: [
      { actionId: "dl-pg-reset-academy-progress", label: "Scoped reset academy progress/exams/certificates" },
    ],
    behindTheScenes: [
      "pg-domain-academy grades certification exams server-side so answer keys are never shipped to clients.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for /academy.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "academy-checked", label: "I inspected the Academy tracks, modules, lessons, labs, exams, and certificates." },
    ],
    failureHints: [
      { symptom: "Exam locked or unavailable.", fix: "Check track prerequisites before opening the final exam." },
    ],
    engineeringReference: {
      title: "Employee Academy",
      lines: [
        "admin-front /academy, /tracks, /track/:trackId, /module/:moduleId, /lesson/:lessonId, /lab/:labId, /exam/:examId, /certificate/:badgeId, /help",
        "Crate: pg-domain-academy; Data Lab: dl-pg-reset-academy-progress",
      ],
    },
  },
  "act17-s04": {
    shape: "Investigation",
    estimatedMinutes: 10,
    termIds: ["academy", "certificate"],
    optionalDataLab: [],
    behindTheScenes: [
      "Public certificate verification checks only the badge publicId without exposing internal staff data.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin and Checkout portals respond HTTP 200",
      description: "Confirms both portals serve cleanly.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "verify-checked", label: "I checked /academy/team and /verify/certificate/:publicId including an invalid ID." },
    ],
    failureHints: [
      { symptom: "Invalid certificate ID returns not found.", fix: "Expected behavior for unknown public IDs." },
    ],
    engineeringReference: {
      title: "Certificate verification & team progress",
      lines: [
        "admin-front /academy/team — Team progress",
        "checkout-front /verify/certificate/:publicId — Certificate verification",
      ],
    },
  },
  "act17-s05": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["companion-app", "offline-mock"],
    optionalDataLab: [],
    behindTheScenes: [
      "vr-verify-companion confirms the offline Android companion snapshot is current with zero exam-answer leaks.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Merchant portal responds HTTP 200",
      description: "Confirms Merchant portal is reachable for /portal/guide.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "companion-checked", label: "I reviewed the Merchant guide and companion-app snapshot status." },
    ],
    failureHints: [
      { symptom: "vr-verify-companion fails.", fix: "Regenerate the companion content snapshot and re-run the check." },
    ],
    engineeringReference: {
      title: "Merchant Guide & Offline Companion",
      lines: [
        "merchant-front /portal/guide, /portal/guide/developers",
        "companion-app + vr-verify-companion",
      ],
    },
  },
};
