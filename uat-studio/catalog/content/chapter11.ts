import type { StepContent } from "../types.ts";

export const CHAPTER11_CONTENT: Record<string, StepContent> = {
  "act13-s01": {
    shape: "Investigation",
    estimatedMinutes: 20,
    termIds: ["screening", "aml"],
    dataLabGuidance: "The Data Lab lookup is optional. It only finds the confidential fixtures; it never supplies the evidence you record.",
    optionalDataLab: [{
      actionId: "dl-find-kyb-aml-merchant",
      label: "Find confidential AML case/merchant fixtures",
      note: "Read-only lookup through the operator session. It confirms one open AML case and the merchant fixture without showing case narratives.",
    }],
    behindTheScenes: [
      "The Admin edge guard for every /aml/screenings route accepts only COMPLIANCE, MLRO, aml:read or aml:write; other staff roles are refused before core-rs runs the query.",
      "PeriodicScreeningWorker re-screens active merchants every 24 hours (WORKER_RESCREEN_INTERVAL_MS) and also on LIST_UPDATE and OWNER_CHANGE. It keeps the aml.list_sweep cursor so a sweep resumes after a restart.",
      "Only CONFIRMED_MATCH has an automatic effect: one open SCREENING_CONFIRMED_MATCH AML case (CRITICAL for sanctions, HIGH otherwise) and the suspension of an ACTIVE merchant with the closed reason AML. POTENTIAL_MATCH waits in the queue and ERROR is never folded as clear.",
    ],
    checks: [{
      id: "v3-aml-screenings", kind: "system", verifierId: "v3-aml-screenings",
      label: "Read the screening summary and the first queue page",
      description: "Read-only call to the Admin screening summary and list. It checks summary consistency and queue fields without saving counts or outcomes.",
      expected: "HTTP 200 for both calls, numeric total, 24-hour volume and unresolved count, and at least one row, each carrying a known result, a provider and a screening time.",
    }],
    confirmations: [
      { id: "boundary", label: "I read the AML-CONFIDENTIAL alert and kept personal data out of my evidence." },
      { id: "queue", label: "I compared one row of each result value with its documented effect." },
      { id: "refusal", label: "A staff account without AML authority was refused with HTTP 403." },
      { id: "tipping", label: "The merchant saw a neutral status for an AML-held payment, with no compliance reason." },
      { id: "mirror", label: "I confirmed the Sandbox Live Mirror has no AML page and the Live AML page still loads." },
    ],
    failureHints: [
      { symptom: "The page returns 403 or the navigation entry is missing.", fix: "Your account has no AML authority. Use a Compliance, MLRO or authorised reviewer account; do not change roles to make the page open." },
      { symptom: "The queue is empty.", fix: "A fresh environment has no screening yet. Wait for onboarding or PeriodicScreeningWorker, or record the empty result as a limitation instead of adding watchlist data." },
      { symptom: "The screening queue is empty.", fix: "Clear filters in Admin. Ask the operator for an authorised test fixture. Never copy a case into Studio." },
      { symptom: "The export button refuses to run.", fix: "Complete the export checklist, or confirm that this deploy shows no checklist and record which mode you saw." },
    ],
    engineeringReference: {
      title: "Where to investigate a discrepancy",
      lines: [
        "admin-front /aml/screenings — AML Screenings reads /api/v1/admin/aml/screenings, /aml/screenings/summary and the two export routes. All four use the same AML guard.",
        "A row edge is coloured from the result: CONFIRMED_MATCH and ERROR take the danger colour, POTENTIAL_MATCH the warning colour.",
        "admin-aml-sandbox-mirror-absence is a confirmed boundary: the mirror exposes 35 routes and no AML route or navigation entry, so AML pages exist only on the Live plane.",
      ],
    },
  },
  "act13-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["aml", "aml-hold", "object-storage"],
    optionalDataLab: [],
    behindTheScenes: [
      "AmlMonitoringWorker runs ongoing rule checks; confirmed hits open confidential AML cases and pause affected payments with AML_HOLD.",
      "Merchants never see internal AML reasons, scores, or rule names (anti-tipping-off).",
    ],
    checks: [{
      id: "v3-aml-screenings", kind: "system", verifierId: "v3-aml-screenings",
      label: "Verify AML screening endpoints respond",
      description: "Confirms AML guard and screening summary respond cleanly for authorized staff.",
      expected: "AML screening summary and queue respond HTTP 200.",
    }],
    confirmations: [
      { id: "aml-cases-rules", label: "I reviewed /aml/cases and /aml/rules while keeping all confidential details inside Admin." },
    ],
    failureHints: [
      { symptom: "403 when opening /aml/cases.", fix: "Requires Compliance, MLRO, or AML authority." },
    ],
    engineeringReference: {
      title: "AML Cases & Rules",
      lines: [
        "admin-front /aml/cases — AML Cases",
        "admin-front /aml/rules — AML Rules",
        "Worker: AmlMonitoringWorker",
      ],
    },
  },
  "act13-s03": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["cbl", "provisional-schema", "aml"],
    optionalDataLab: [],
    behindTheScenes: [
      "pg-compliance and pg-office generate all 7 baseline CBL schemas.",
      "PROVISIONAL schemas support validation and dry-run only; formal filing refuses with REPORT_SCHEMA_NOT_CONFIRMED.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for Reporting Studio.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "schemas-7", label: "I verified all 7 CBL baseline schemas and recorded the PROVISIONAL boundary." },
    ],
    failureHints: [
      { symptom: "Filing returns REPORT_SCHEMA_NOT_CONFIRMED.", fix: "Expected safeguard for PROVISIONAL schemas." },
    ],
    engineeringReference: {
      title: "CBL Reporting Studio",
      lines: [
        "admin-front /aml/reporting-studio — Reporting Studio",
        "Crates: pg-compliance, pg-office (7 baseline schemas)",
      ],
    },
  },
  "act13-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["cbl", "aml", "maker-checker"],
    optionalDataLab: [],
    behindTheScenes: [
      "RegulatoryReportWorker builds scheduled reports and flags overdue filings with REPORT_OVERDUE.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for AML Reports, Filing Adapters, and Incidents.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "filing-pages", label: "I inspected /aml/reports, /filing-adapters, and /incidents without sending external filings." },
    ],
    failureHints: [
      { symptom: "External adapter shows disabled or dry-run.", fix: "Expected on test deployments to avoid sending test filings externally." },
    ],
    engineeringReference: {
      title: "Filing & Incidents",
      lines: [
        "admin-front /aml/reports — AML Reports",
        "admin-front /filing-adapters — Filing Adapters",
        "admin-front /incidents — Incidents",
        "Worker: RegulatoryReportWorker",
      ],
    },
  },
};
