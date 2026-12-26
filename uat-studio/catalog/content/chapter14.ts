import type { StepContent } from "../types.ts";

export const CHAPTER14_CONTENT: Record<string, StepContent> = {
  "act17-s01": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["admin-portal", "merchant-portal"],
    optionalDataLab: [],
    behindTheScenes: [
      "The Admin Interactive Guide bundles 15 books, 148 articles (148/148 translated into Arabic), 173 glossary terms, 27 safeguard cards (123 checklist items), 36 playbooks, and 140 edge cases.",
      "Ctrl+K / Cmd+K opens GuideSearchPalette with Arabic text normalization; SafeguardDialog keeps Continue disabled until every safety checkbox is ticked.",
    ],
    checks: [{
      id: "area-a18-guide", kind: "system", verifierId: "area-a18-guide",
      label: "Verify Interactive Guide routes respond cleanly",
      description: "Confirms the Interactive Guide and learning endpoints are reachable.",
      expected: "Guide endpoints respond cleanly.",
    }],
    confirmations: [
      { id: "guide-routes", label: "I visited /guide, a book, an article, Glossary A–Z, Situation playbook, Safeguard cards, and The 140 edge cases." },
      { id: "search-and-ar", label: "I tested Ctrl+K search, ? contextual help, and Arabic translation/search normalization." },
    ],
    failureHints: [
      { symptom: "Pressing ? did not open contextual help.", fix: "Make sure keyboard focus is outside any text input or search box before pressing ?." },
    ],
    engineeringReference: {
      title: "Admin Interactive Guide v2 (8 routes & 4 components)",
      lines: [
        "admin-front /guide — Interactive Guide; admin-front /guide/book/:bookId — Book {id}: {title}; admin-front /guide/a/:articleId — article.title; admin-front /guide/glossary/:slug? — Glossary A–Z.",
        "admin-front /guide/tools/:tool? — Tools and simulators; admin-front /guide/playbook/:id? — Situation playbook; admin-front /guide/cards/:id? — Safeguard cards; admin-front /guide/edge-cases — The 140 edge cases.",
        "Components: admin-front GlobalGuideSearchModal, admin-front SafeguardDialog, admin-front TransformSandbox, admin-front GuideSearchPalette.",
      ],
    },
  },
  "act17-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["simulator", "companion-app"],
    optionalDataLab: [],
    behindTheScenes: [
      "Admin /guide/tools mounts 5 exact-decimal browser simulators (TransformSandbox, CryptoLab, LedgerExplorer, VisibleRailsExplainer, AttemptStateExplorer); companion-app mounts all 6, adding EvolutionPolicyLab.",
      "Every simulator executes 100% client-side with exact decimal arithmetic and never calls or mutates live servers.",
    ],
    checks: [{
      id: "area-a18-guide", kind: "system", verifierId: "area-a18-guide",
      label: "Verify Guide tools route responds cleanly",
      description: "Confirms Admin Guide and simulator routes serve cleanly.",
      expected: "Guide endpoints respond cleanly.",
    }],
    confirmations: [
      { id: "five-admin-sims", label: "I tested Transform pipeline, Signature lab, Ledger explorer, Visible rails, and Payment states on /guide/tools with zero console errors." },
      { id: "sixth-companion-sim", label: "I verified EvolutionPolicyLab's flag, retry, and Libyan SLA calculator rules in the Companion app." },
    ],
    failureHints: [
      { symptom: "Evolution policy and flag simulator is not listed on Admin /guide/tools.", fix: "Expected: Admin mounts 5 simulators while companion-app (#/guide/tools/evolution-policy) mounts all 6." },
    ],
    engineeringReference: {
      title: "All 6 Exact-Decimal Browser Simulators",
      lines: [
        "companion-app simulator AttemptStateExplorer; companion-app simulator CryptoLab; companion-app simulator EvolutionPolicyLab.",
        "companion-app simulator LedgerExplorer; companion-app simulator TransformSandbox; companion-app simulator VisibleRailsExplainer.",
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
      "The Academy ships 8 tracks, 12 modules, 58 lessons (116 checks), 18 browser-graded interactive labs (104 tasks), and 8 server-graded exams (242 pool questions, 49 critical).",
      "pg-domain-academy enforces scorePercent >= 80% AND criticalMissed == 0 server-side before issuing a 12-month PG-AC-XXXXXXXX certificate.",
    ],
    checks: [{
      id: "area-a18-guide", kind: "system", verifierId: "area-a18-guide",
      label: "Verify Academy routes respond cleanly",
      description: "Confirms Admin Academy endpoints are healthy.",
      expected: "Academy endpoints respond cleanly.",
    }],
    confirmations: [
      { id: "academy-tour", label: "I visited /academy, /academy/tracks, a track, a module, a lesson check, a browser-graded lab, and /academy/help." },
      { id: "exam-rules", label: "I verified the 80% + zero-critical-miss server grading rule and 12-month certificate lifecycle." },
    ],
    failureHints: [
      { symptom: "Certification exam shows locked or cooldown.", fix: "Complete track prerequisites or wait for the 30-minute exam cooldown to expire." },
    ],
    engineeringReference: {
      title: "Employee Academy (9 learner routes & pg-domain-academy)",
      lines: [
        "admin-front /academy — My learning; admin-front /academy/tracks — Tracks; admin-front /academy/track/:trackId — track.title; admin-front /academy/module/:moduleId — module.title; admin-front /academy/lesson/:lessonId — lesson.title.",
        "admin-front /academy/lab/:labId — lab.title; admin-front /academy/exam/:examId — exam title; admin-front /academy/certificate/:badgeId — Certificate; admin-front /academy/help — Help.",
        "Crate & Data Lab: pg-domain-academy, dl-pg-reset-academy-progress (Sandbox only).",
      ],
    },
  },
  "act17-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["academy", "certificate"],
    optionalDataLab: [],
    behindTheScenes: [
      "Team progress (/academy/team) is restricted strictly to SECURITY_ADMIN (HTTP 403 for other roles), masks emails in Copy team summary, and neutralizes spreadsheet formulas in CSV/XLSX exports.",
      "Public verification (/verify/certificate/:publicId) returns only valid, expired, revoked (also when holder is inactive), or not-found without exposing staff account details.",
    ],
    checks: [{
      id: "area-a18-guide", kind: "system", verifierId: "area-a18-guide",
      label: "Verify Academy and public verification surfaces respond",
      description: "Confirms Admin Academy and Checkout portals are healthy.",
      expected: "Academy and Checkout endpoints respond cleanly.",
    }],
    confirmations: [
      { id: "team-security-only", label: "I verified /academy/team loads for SECURITY_ADMIN (including filters, checklist export, and Revoke modal) and returns HTTP 403 for a non-security operator." },
      { id: "public-verify", label: "I tested /verify/certificate/:publicId in a signed-out window with an invalid ID (and a valid ID if present) and confirmed zero private account data leaks." },
    ],
    failureHints: [
      { symptom: "/academy/team shows You are not allowed to see this page.", fix: "Expected for any account without SECURITY_ADMIN; sign in as SECURITY_ADMIN to inspect team progress." },
    ],
    engineeringReference: {
      title: "Team Governance & Public Certificate Verification",
      lines: [
        "admin-front /academy/team — Team progress (SECURITY_ADMIN only, formula-safe CSV/XLSX export).",
        "checkout-front /verify/certificate/:publicId — Certificate verification (GET /v1/verify/certificate/:publicId).",
      ],
    },
  },
  "act17-s05": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["companion-app", "offline-mock"],
    optionalDataLab: [],
    behindTheScenes: [
      "The Merchant Guide provides role-filtered chapters, an interactive fee calculator, contextual help, Ctrl+K search, and 4-language Developer API snippets.",
      "vr-verify-companion executes bun run content:check in companion-app/ to prove the offline snapshot matches canonical content with zero exam-bank.json question IDs leaked.",
    ],
    checks: [{
      id: "area-a18-guide", kind: "system", verifierId: "area-a18-guide",
      label: "Verify Guide endpoints respond cleanly",
      description: "Confirms Merchant and Admin guide surfaces serve cleanly.",
      expected: "Guide surfaces respond cleanly.",
    }],
    confirmations: [
      { id: "merchant-guide", label: "I tested role filters, Fee Calculator, Ctrl+K search, ContextualHelpDrawer, and all 4 code languages on /portal/guide and /portal/guide/developers." },
      { id: "companion-zero-leak", label: "I ran or inspected vr-verify-companion on /signoff and verified zero exam-pool leaks." },
    ],
    failureHints: [
      { symptom: "vr-verify-companion fails with stale content or leaked exam ID.", fix: "Rebuild the companion snapshot from canonical guide/academy content and re-run bun run content:check." },
    ],
    engineeringReference: {
      title: "Merchant Guide & Offline Android Companion (35 Vue files)",
      lines: [
        "merchant-front /portal/guide — Merchant Interactive User & Developer Guide; merchant-front /portal/guide/developers — Developer & API Integration Guide; merchant-front ContextualHelpDrawer; merchant-front GlobalGuideSearchModal.",
        "companion-app App, companion-app AppIcon, companion-app MarkdownView, companion-app PageHeader, companion-app ProgressBar, companion-app ToolWidget, companion-app LabPanel, companion-app LabRunner, companion-app LessonCheck.",
        "companion-app AcademyHomePage — #/academy, companion-app HelpPage — #/academy/help, companion-app LabPage — #/academy/lab/:labId, companion-app LessonPage — #/academy/lesson/:lessonId, companion-app ModulePage — #/academy/module/:moduleId, companion-app PracticeExamPage — #/academy/practice-exam, companion-app TrackPage — #/academy/track/:trackId.",
        "companion-app ArticlePage — #/guide/article/:articleId, companion-app BookPage — #/guide/book/:bookId, companion-app CardsPage — #/guide/cards/:id?, companion-app EdgeCasesPage — #/guide/edge-cases, companion-app GlossaryPage — #/guide/glossary/:slug?, companion-app GuideHomePage — #/guide, companion-app PlaybookPage — #/guide/playbook/:id?, companion-app ReferencePage — #/guide/reference, companion-app ToolsPage — #/guide/tools/:tool?.",
        "companion-app SavedPage — #/saved, companion-app SearchPage — #/search, companion-app SettingsPage — #/settings, companion-app TodayPage — #/today; simulators: companion-app AttemptStateExplorer, companion-app CryptoLab, companion-app EvolutionPolicyLab, companion-app LedgerExplorer, companion-app TransformSandbox, companion-app VisibleRailsExplainer; runner: vr-verify-companion.",
      ],
    },
  },
};
