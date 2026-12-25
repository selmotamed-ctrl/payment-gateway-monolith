import type { StepContent } from "../types.ts";

export const CHAPTER12_CONTENT: Record<string, StepContent> = {
  "act14-s01": {
    shape: "Investigation",
    estimatedMinutes: 20,
    termIds: ["report-engine", "migration"],
    optionalDataLab: [],
    behindTheScenes: [
      "The report engine resolves the published version and enforces the caller's access. Two accounts can see different catalog rows.",
      "The browser uses the generated datasets to produce both the preview and workbook. The shared XLSX pipeline skips empty datasets and escapes formula-like text.",
    ],
    checks: [{
      id: "v3-report-catalog", kind: "system", verifierId: "v3-report-catalog",
      label: "Find the exact published report and its default language",
      description: "Use Copy code on the selected row. This read does not execute or export the report.",
    }],
    confirmations: [
      { id: "catalog-scope", label: "I confirmed the version, audience, language and input values before generating." },
      { id: "preview-row", label: "The preview matched the expected test record and amount." },
      { id: "xlsx-row", label: "I compared the non-empty sheets with the preview and removed the local workbook." },
      { id: "print-layout", label: "I checked page breaks and text direction in print preview." },
    ],
    failureHints: [
      { symptom: "The report is missing.", fix: "Reset the audience and search by code. Check publication and reader access with the owner. Never broaden permissions to force a pass." },
      { symptom: "Generate Report is disabled.", fix: "Check the visible run checklist. After submission, fix any highlighted inputs." },
      { symptom: "Print and Excel are disabled.", fix: "Check for an empty result. Choose the agreed test period containing the known row and generate again." },
    ],
    engineeringReference: {
      title: "Catalog and output paths",
      lines: [
        "admin-front /reports/catalog — Report Catalog reads GET /report-engine/catalog. The admin-front ReportInputForm validates before execution.",
        "The admin-front ReportLanguagePromptDialog can precede execution for a multilingual report. SERVER_PDF returns 501 SERVER_PDF_NOT_CONFIGURED on the separate server rendering path.",
      ],
    },
  },
  "act14-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["report-engine", "authority-override", "transcript"],
    optionalDataLab: [],
    behindTheScenes: [
      "pg-report-engine enforces 5-layer security checks, read-only SQL, and AML bypass protection.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for Report Studio.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "studio-checked", label: "I ran a MOCK preview in /reports/studio and inspected Publish report and AuthorityOverrideModal." },
    ],
    failureHints: [
      { symptom: "Model not reportable error.", fix: "Internal engine/secret tables are blocked from reporting by design." },
    ],
    engineeringReference: {
      title: "Admin Report Studio",
      lines: [
        "admin-front /reports/studio — Report Studio",
        "pg-report-engine, AuthorityOverrideModal, inline dialog Publish report",
      ],
    },
  },
  "act14-s03": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["report-engine", "migration", "transcript"],
    optionalDataLab: [],
    behindTheScenes: [
      "Released transcript snapshots are immutable; migrations always publish a new version.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin is reachable for chrome and migration queues.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "chrome-checked", label: "I inspected /reports/chrome, both Needs Migration queues, and /reports/merchant-reports." },
    ],
    failureHints: [
      { symptom: "Empty Needs Migration queue.", fix: "Expected when all published reports and chrome presets are already current." },
    ],
    engineeringReference: {
      title: "Chrome & migration queues",
      lines: [
        "admin-front /reports/chrome, /reports/needs-migration, /reports/chrome/needs-migration, /reports/merchant-reports",
        "Migration fixtures: mig-report, mig-report-merchant, mig-chrome, mig-report-empty-version, mig-chrome-no-issues, mig-report-full-transcript",
      ],
    },
  },
  "act14-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["report-engine", "transcript"],
    optionalDataLab: [],
    behindTheScenes: [
      "vr-verify-transcripts checks all 5 frozen transcript groups against committed snapshots.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Merchant portal responds HTTP 200",
      description: "Confirms Merchant portal is reachable for report pages.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "merchant-reports", label: "I visited all 5 Merchant report pages and verified Select Report Language." },
    ],
    failureHints: [
      { symptom: "Cross-merchant report data missing.", fix: "Expected strict merchant scoping." },
    ],
    engineeringReference: {
      title: "Merchant reports & frozen transcripts",
      lines: [
        "merchant-front /portal/reports, /studio, /chrome, /chrome/needs-migration, /needs-migration",
        "Runner: vr-verify-transcripts",
      ],
    },
  },
};
