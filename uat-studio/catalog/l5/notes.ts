import type { NotesContent } from "./types.ts";

// Transcribed verbatim from design/16-uat-redesign/build/screens/10-reset-help-notes.md.
export const NOTES_CONTENT: NotesContent = {
  "h1": "Notes and limits",
  "purpose": "Records what the UAT cannot prove or that product seeds cannot be assumed. It is a read-only list; the tester records observations in their own notes outside the app (no “mark done” boxes).",
  "sections": [
    {
      "title": "Honest product limits",
      "lines": [
        "Excel (XLSX) statement upload is unavailable and returns XLSX_PARSER_UNAVAILABLE; CSV, MT940 and CAMT.053 are supported.",
        "Server-side PDF rendering is not configured; renderMode SERVER_PDF returns 501 SERVER_PDF_NOT_CONFIGURED. Report PDFs print from the browser via Paged.js.",
        "Regulatory baseline schemas are provisional and cannot be filed (409 REPORT_SCHEMA_NOT_CONFIRMED) until a person confirms the schema.",
        "The Sandbox dispute simulator resolves WON/LOST with notes only; it does not upload evidence; some partial-refund paths return PARTIAL_REFUND_NOT_SUPPORTED.",
        "SMS delivery and Google sign-in exist in code but are switched off on this test server.",
        "Official-provider sandbox on Live is off by default; external official-provider certification is NOT VERIFIED.",
        "The merchant payments UI shows only Created and does not render the API substatus AML_HOLD.",
        "Admin attempt inquiry (POST /api/v1/admin/attempts/:id/inquire) sees Live attempts only; Sandbox attempts use the payer status/return path.",
        "Admin Fake Rails Chaos exposes only Healthy/Flaky/Outage; use the Fake Rails portal per-rail drawer or the control API for clean/timeout_on_confirm/outage/all presets.",
        "The Sandbox seeded 125 LYD link is infinite-use (uses shown n/1000000); a fresh link per run comes from reset+seed or Data Lab prepare-case-a."
      ]
    },
    {
      "title": "Single-host limits (A13)",
      "lines": [
        "Direct mTLS health of the object vault (:4095) and backup daemon (:4090) from an unprivileged seat is NOT VERIFIED; use the Admin summaries.",
        "Deploy control-host state backup (including its configured Google Drive mirror) is not exposed by any product API receipt; a two-host restore drill, cross-host recovery and a separate Sandbox-plane backup/restore drill are NOT VERIFIED on this single host.",
        "The running object-storage and backup daemon binary hashes are NOT VERIFIED because their start time precedes the installed release binary timestamp.",
        "A scheduled delta reads FAILED with \"delta backup needs summarize_wal = on ... (it is \\\"off\\\")\" until the operator enables summarize_wal on PostgreSQL; full copies, drills and WAL streaming still pass. Counts and timestamps are point-in-time."
      ]
    },
    {
      "title": "Seed notes",
      "lines": [
        "Seed snapshot (2026-12-22): 66 merchants, 14,915 attempts, 8,500 links, 13,546 journal entries, 57,796 journal lines, 608 ACTIVE vault objects, 160 cash-outs, 203 disputes, 1,176 operator cases, 1,000 approvals, 6 regulatory reports, 133 AML cases, 173 users. Live schema 54, 83 migrations. All counts and ids move as sessions run; read the live screen and record drift in your notes.",
        "Case B seed identifiers: case AML-00021565 / 10be6c18-d37b-747e-8889-000000021565; attempt PA-MXVMDH1X-9D1A69552A; merchant trade name زينب الغرياني للمواد الغذائية - مصراتة (English legal name Zainab Al-Ghariani Foodstuffs - Misrata, secondary).",
        "Operator account uat.operator@pg.dev is created by core-rs admin seed-uat (deploy). If missing, Case B cannot prove the wrong-role refusal; report it."
      ]
    },
    {
      "title": "What the tester does with findings",
      "lines": [
        "Record your own notes in your working document. If a product or UAT screen contradicts this UAT, record the exact screen, URL, timestamp and text and report it; do not edit the UAT or product data to make a step pass."
      ]
    }
  ]
};
