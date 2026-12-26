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
        "Worker: PeriodicScreeningWorker; optional lookup: dl-find-kyb-aml-merchant.",
        "A row edge is coloured from the result: CONFIRMED_MATCH and ERROR take the danger colour, POTENTIAL_MATCH the warning colour.",
        "Admin AML Sandbox mirror absence: the mirror exposes 35 routes and no AML route or navigation entry, so AML pages exist only on the Live plane.",
      ],
    },
  },
  "act13-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["aml", "aml-hold", "object-storage"],
    optionalDataLab: [],
    behindTheScenes: [
      "AmlMonitoringWorker sweeps settled attempts every 24 hours for SINGLE_AMOUNT, CUMULATIVE_WINDOW, and STRUCTURING rules and opens idempotent confidential AML cases under an advisory lock.",
      "Proposing a case resolution (Release, Void and return, Freeze, or Escalate to STR) never posts ledger entries until an independent MLRO checker approves the AML_CASE request.",
      "Merchants never see internal AML reasons, scores, or rule names (anti-tipping-off).",
    ],
    checks: [{
      id: "area-a09-aml-queue", kind: "system", verifierId: "area-a09-aml-queue",
      label: "Verify AML Cases queue API responds for authorised reviewer",
      description: "Confirms the confidential AML Cases queue and summary endpoints respond cleanly under AML authority.",
      expected: "AML Cases queue responds HTTP 200 with valid confidential guard enforcement.",
    }],
    confirmations: [
      { id: "cases-and-evidence", label: "I inspected /aml/cases, its encrypted evidence section, and the four Propose resolution options without leaking confidential data." },
      { id: "rules-governance", label: "I inspected /aml/rules and confirmed Draft AML rule stays inactive until independent MLRO approval." },
    ],
    failureHints: [
      { symptom: "HTTP 403 when opening /aml/cases or /aml/rules.", fix: "Both pages require COMPLIANCE, MLRO, or explicit AML authority." },
      { symptom: "Propose resolution button is missing on a case.", fix: "Only OPEN and IN_REVIEW cases accept new resolution proposals; resolved or pending-checker cases are read-only." },
    ],
    engineeringReference: {
      title: "AML Cases, Rules & Monitoring",
      lines: [
        "admin-front /aml/cases — AML Cases; admin-front /aml/rules — AML Rules.",
        "Worker: AmlMonitoringWorker (compliance_workers/aml_monitoring.rs, 24h sweep).",
      ],
    },
  },
  "act13-s03": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["cbl", "provisional-schema", "aml"],
    optionalDataLab: [],
    behindTheScenes: [
      "pg-compliance seeds all 7 baseline CBL schemas in PROVISIONAL status; pg-office validates and renders XML, XLSX (7-sheet PSP monthly and LTR/AML returns), and DOCX incident reports.",
      "Simulation works on PROVISIONAL schemas, but formal filing fails closed with HTTP 409 REPORT_SCHEMA_NOT_CONFIRMED (or REPORTING_RULE_PROVISIONAL) until promoted and confirmed via four-eyes approval.",
    ],
    checks: [{
      id: "area-a10-aml-reports", kind: "system", verifierId: "area-a10-aml-reports",
      label: "Verify AML regulatory reporting endpoints respond",
      description: "Confirms compliance reporting endpoints respond cleanly for authorised staff.",
      expected: "AML reporting API responds HTTP 200.",
    }],
    confirmations: [
      { id: "schemas-7", label: "I verified all 7 baseline CBL schemas appear as PROVISIONAL on /aml/reporting-studio." },
      { id: "studio-simulate", label: "I ran a dry-run simulation inside the Studio drawer and inspected the Promote four-eyes gate." },
      { id: "provisional-gate", label: "I recorded the HTTP 409 REPORT_SCHEMA_NOT_CONFIRMED boundary without promoting baseline schemas." },
    ],
    failureHints: [
      { symptom: "Set default button is absent on a baseline schema card.", fix: "Expected: only CONFIRMED schemas can be set as the default binding." },
      { symptom: "Filing returns HTTP 409 REPORT_SCHEMA_NOT_CONFIRMED.", fix: "Expected safeguard for PROVISIONAL schemas; validate and simulate only until formally promoted." },
    ],
    engineeringReference: {
      title: "CBL Reporting Studio & 7 Baseline Schemas",
      lines: [
        "admin-front /aml/reporting-studio — Reporting Studio; crates: pg-compliance, pg-office.",
        "Baseline schemas: cbl-goaml-str-v1, cbl-goaml-ltr-v1, cbl-goaml-ltr-xlsx-v1, cbl-psp-m-v1, cbl-aml-q-v1, cbl-aml-a-v1, cbl-incident-docx-v1.",
        "Honest boundary: CBL PROVISIONAL schemas (REPORT_SCHEMA_NOT_CONFIRMED).",
      ],
    },
  },
  "act13-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["cbl", "aml", "maker-checker"],
    optionalDataLab: [],
    behindTheScenes: [
      "RegulatoryReportWorker runs hourly to create idempotent encrypted DRAFT reports for closed monthly, quarterly, annual, and business-day LTR periods; it never approves or transmits filings automatically.",
      "Filing adapter secrets are write-only (displaying Stored/None in the table), and creating, editing, or toggling an adapter goes through four-eyes FILING_ADAPTER approval.",
    ],
    checks: [{
      id: "area-a10-aml-reports", kind: "system", verifierId: "area-a10-aml-reports",
      label: "Verify AML Reports endpoint responds",
      description: "Confirms the regulatory reports queue responds HTTP 200 under compliance authority.",
      expected: "AML Reports API responds HTTP 200.",
    }],
    confirmations: [
      { id: "reports-lifecycle", label: "I inspected /aml/reports and a report drawer's outputs, SHA-256 digest, and filing controls." },
      { id: "adapters-masked", label: "I inspected /filing-adapters and confirmed secrets show Stored/None and edits submit for MLRO approval." },
      { id: "incidents-linked", label: "I inspected /incidents, its severity/transition controls, and regulatory report linkage." },
    ],
    failureHints: [
      { symptom: "External HTTP filing adapter shows DISABLED or MANUAL.", fix: "Expected on non-production test servers so test filings are never transmitted to external authorities." },
      { symptom: "Cannot close an incident in /incidents.", fix: "Check whether the incident requires a completed Postmortem tab before transitioning to CLOSED." },
    ],
    engineeringReference: {
      title: "AML Reports, Filing Adapters & Incidents",
      lines: [
        "admin-front /aml/reports — AML Reports; admin-front /filing-adapters — Filing Adapters; admin-front /incidents — Incidents.",
        "Worker: RegulatoryReportWorker (compliance_workers/regulatory_report.rs).",
      ],
    },
  },
};
