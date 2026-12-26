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
    estimatedMinutes: 20,
    termIds: ["report-engine", "authority-override", "transcript"],
    optionalDataLab: [],
    behindTheScenes: [
      "pg-report-engine runs 5 ordered security layers: Zod + EN/AR i18n, read-only SQL AST + EXPLAIN cost, authority inference + conflict check, HTML/CSS/SVG + zip sanitization, and read-only dry-run simulation.",
      "Granting a confidential AML bypass cannot be done unilaterally; it creates a dedicated REPORT_AML_BYPASS request that a different MLRO or Security Admin must approve.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms the Admin portal serves cleanly for Report Studio verification.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "five-layers", label: "I ran Verify Spec (5 Layers) and confirmed Layer 2 rejects forbidden SQL mutations." },
      { id: "override-and-aml", label: "I inspected Security Admin Authority Override, AML bypass four-eyes approval, and the Publish report checklist." },
      { id: "mock-preview", label: "I generated a database-free Mock data preview in both EN and AR." },
    ],
    failureHints: [
      { symptom: "Layer 2 rejects a query with model not reportable.", fix: "Expected safeguard: internal engine and secret tables are excluded from the reportable catalog." },
      { symptom: "Security Admin Authority Override button is hidden.", fix: "Authority overrides require SECURITY_ADMIN authority." },
    ],
    engineeringReference: {
      title: "Admin Report Studio & 5-Layer Verifier",
      lines: [
        "admin-front /reports/studio — Report Studio; crate: pg-report-engine.",
        "Dialogs: admin-front AuthorityOverrideModal, admin-front inline dialog Publish report.",
        "Dedicated AML bypass route: /report-engine/aml-bypass/:id/* (REPORT_AML_BYPASS).",
      ],
    },
  },
  "act14-s03": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["report-engine", "migration", "transcript"],
    optionalDataLab: [],
    behindTheScenes: [
      "Released report and chrome specs are immutable; schema upgrades surface in the two Needs Migration queues with generated prompts so authors publish a new version.",
      "Suspending a merchant's Report Studio requires a reason of at least 5 characters plus checklist confirmation and stops merchant authoring without altering historical executions.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Admin portal responds HTTP 200",
      description: "Confirms Admin serves cleanly for chrome, migration queues, and merchant report oversight.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "chrome-preview", label: "I inspected /reports/chrome and previewed an existing bilingual header or footer." },
      { id: "migration-queues", label: "I inspected /reports/needs-migration (All/Staff/Merchant) and /reports/chrome/needs-migration." },
      { id: "merchant-oversight", label: "I inspected /reports/merchant-reports and cancelled Suspend Studio without modifying Live merchants." },
    ],
    failureHints: [
      { symptom: "Needs Migration queues show zero rows.", fix: "Expected healthy state when all published reports and chrome presets already match the current SDK version." },
    ],
    engineeringReference: {
      title: "Chrome, Migration Queues & Merchant Oversight",
      lines: [
        "admin-front /reports/chrome — Report Headers & Footers; admin-front /reports/needs-migration — Reports Needing Migration.",
        "admin-front /reports/chrome/needs-migration — Headers & Footers Needing Migration; admin-front /reports/merchant-reports — Merchant Report Studio oversight.",
        "Migration prompt fixtures: mig-report, mig-report-merchant, mig-chrome, mig-report-empty-version, mig-chrome-no-issues, mig-report-full-transcript.",
      ],
    },
  },
  "act14-s04": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["report-engine", "transcript"],
    optionalDataLab: [],
    behindTheScenes: [
      "All five Merchant Portal reporting routes enforce strict single-merchant scoping server-side so a merchant can never query another shop's records or internal admin tables.",
      "vr-verify-transcripts verifies all 5 frozen transcript groups and 6 migration prompt fixtures against their committed snapshots byte-for-byte.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Merchant portal responds HTTP 200",
      description: "Confirms the Merchant portal serves cleanly for all five report pages.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "merchant-run-lang", label: "I ran a merchant report on /portal/reports, saw Select Report Language, and verified single-merchant scoping." },
      { id: "merchant-studio-chrome", label: "I visited /portal/reports/studio, /portal/reports/chrome, and both merchant migration pages." },
      { id: "transcripts-verified", label: "I ran or inspected vr-verify-transcripts on /signoff." },
    ],
    failureHints: [
      { symptom: "Select Report Language did not appear when clicking Generate Report.", fix: "The prompt opens only for reports that declare more than one supported language; pick a bilingual EN+AR report." },
      { symptom: "Data from other merchants is missing in preview.", fix: "Expected strict merchant isolation." },
    ],
    engineeringReference: {
      title: "Merchant Reports & Frozen Transcripts",
      lines: [
        "merchant-front /portal/reports — Reports; merchant-front /portal/reports/studio — Report Studio; merchant-front /portal/reports/chrome — Report Branding.",
        "merchant-front /portal/reports/needs-migration — Reports Needing Migration; merchant-front /portal/reports/chrome/needs-migration — Needs Migration.",
        "Dialogs: merchant-front ReportLanguagePromptDialog, merchant-front inline dialog Select Report Language.",
        "Frozen snapshots: transcript-admin-report, transcript-admin-chrome, transcript-merchant-assets, transcript-merchant-no-assets, transcript-merchant-chrome; runner: vr-verify-transcripts.",
      ],
    },
  },
};
