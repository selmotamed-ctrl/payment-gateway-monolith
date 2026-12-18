import type { StoryAct } from "./types.ts";

export const ACTS_13_16: StoryAct[] = [
  {
    id: "act-13",
    number: 13,
    title: "Dynamic Report Engine SDK, Studio, Institutional Chrome & AI Transcripts",
    subtitle:
      "Declarative bilingual reporting, 5-layer offline verification, A4 Paged.js vector output, institutional headers/footers, and merchant self-service reporting",
    chapterTag: "Chapter XIII · Dynamic Reporting",
    storyPrologue:
      "Finance, Risk, and Merchants all need custom institutional reports without handing raw database SQL to humans or external AI assistants. In this act you run published reports from the Admin Catalog through the read-only PostgreSQL executor, author and 5-layer-verify AI-generated report specifications in Admin Report Studio, manage Central Bank of Libya (CBL) institutional headers/footers and migration queues, and verify tenant-isolated Merchant Studio output plus all frozen report-transcript artefacts.",
    storyEpilogue:
      "You have verified the entire declarative reporting lifecycle across the Admin and Merchant portals: zero raw SQL, strict read-only database transactions, 5-layer safety checks with deterministic AI repair prompts, A4 vector pagination, multi-worksheet Excel exports, strict 6-model merchant isolation, and byte-exact frozen transcript snapshots.",
    personas: [
      "FINANCE_ANALYST (Admin Catalog Runner)",
      "REPORT_AUTHOR / SECURITY_ADMIN (Admin Report Studio & Chrome)",
      "COMPLIANCE_CHECKER (AML Bypass Checker)",
      "MERCHANT_ADMIN (Merchant Report Runner & Studio)",
    ],
    estimatedMinutes: 55,
    steps: [
      {
        id: "act13-s01",
        actId: "act-13",
        sceneTitle: "Scene 13.1 — Running Institutional Reports from the Catalog",
        title: "Admin Report Catalog, A4 Vector Preview, Multi-Worksheet Excel & Print",
        narrative:
          "Open the Admin Report Catalog, filter reports by audience, choose English or Arabic presentation, fill in live autocomplete parameters and institutional header/footer selections inside the Run Drawer, inspect the paginated A4 vector preview and SHA-256 verification stamp, export a multi-worksheet Excel workbook, print to vector PDF, and confirm that server-side PDF rendering intentionally fails closed with HTTP 501.",
        portal: "admin-front",
        routePath: "/reports/catalog",
        persona: "FINANCE_ANALYST (report_engine:run + finance:read)",
        requiredAuthorities: ["report_engine:run", "finance:read"],
        estimatedMinutes: 14,
        beforeYouStart: [
          "Confirm your target environment URLs are configured in UAT Studio's **Run Settings** and that the deployed Admin Portal (`{{adminFront}}`) is reachable.",
          "Sign in to the Admin Portal at `{{adminFront}}` using an Admin account provisioned for your target environment with `report_engine:run` and `finance:read` authorities.",
          "Optional (non-production / staging environments only) for richer report rows: run the Data Lab action **Run Multi-Year Synthetic Seeder (COMPACT)** so financial charts and tables show realistic multi-year volume.",
          "In the left sidebar, expand **Reporting** and click **Report Catalog** (`/reports/catalog`).",
        ],
        glossary: [
          {
            term: "Report Spec (ReportDescriptorSpec v1.0)",
            meaning:
              "A declarative JSON document describing a report's inputs, safe read-only queries, bilingual English/Arabic labels, and visual sections (KPI cards, tables, charts, vector graphics) with zero raw SQL.",
          },
          {
            term: "Paged.js Vector PDF",
            meaning:
              "Browser-side A4 pagination that lays out report sections into crisp portrait or landscape pages with running headers/footers and page numbers, printed directly via the browser's Print to PDF flow.",
          },
          {
            term: "Institutional Chrome",
            meaning:
              "Reusable letterhead headers (22mm) and footers (16mm) attached to reports at run time, carrying Central Bank / gateway branding, run timestamp, page numbers, and verification hash.",
          },
          {
            term: "Verification SHA-256 Hash",
            meaning:
              "A tamper-evident cryptographic fingerprint stamped on every rendered report, computed deterministically from the report specification, filter inputs, and returned dataset rows.",
          },
          {
            term: "Read-Only Snapshot Transaction",
            meaning:
              "A PostgreSQL `REPEATABLE READ READ ONLY` transaction that guarantees a report sees one consistent point-in-time snapshot across multiple queries and can never modify data.",
          },
        ],
        learning: {
          whyItExists:
            "Gives finance, operations, and compliance staff instant, reproducible, bilingual institutional reports backed by a read-only database pool without engineering deployments or raw SQL injection risk.",
          underTheHood:
            "The backend query compiler translates each declarative dataset definition into parameterized SELECT statements, validates that no write/DDL/sleep statements exist, and runs them inside a read-only PostgreSQL snapshot transaction with strict statement and lock timeouts. The Admin Portal then paginates the output into A4 vector sheets in the browser and exports all datasets through the shared Excel workbook pipeline.",
          keyInvariants: [
            "The SQL safety guard rejects any INSERT, UPDATE, DELETE, DDL, COPY, DO block, or pg_sleep call before touching PostgreSQL.",
            "Every report executes inside `REPEATABLE READ READ ONLY` and rolls back cleanly when finished.",
            "Every rendered report displays a deterministic SHA-256 verification hash covering the spec, inputs, and result rows.",
            "Server-side PDF generation is intentionally unconfigured and fails closed with HTTP 501 `SERVER_PDF_NOT_CONFIGURED` so clients use the Paged.js vector print path.",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/12-report-engine-sdk.md",
            "/guide/book/reporting",
          ],
          academyRefs: ["track-finance-ops", "track-platform-ops"],
          watchOutFor: [
            "High-volume datasets such as ledger journal lines and payment attempts enforce bounded date ranges so nobody can trigger an unbounded multi-year scan.",
            "Mixed portrait and landscape sections rely on sanitized `@page` CSS rules; avoid disabling background graphics in the browser print dialog when inspecting print output.",
          ],
        },
        checks: [
          {
            id: "act13-s01-c1",
            kind: "UI_BUTTON",
            label: "Filter published reports across all three Audience tabs",
            detail:
              "Verify that the catalog audience tabs cleanly separate internal back-office reports from merchant-facing reports.",
            howTo: [
              "Open `{{adminFront}}/reports/catalog` (left sidebar: **Reporting → Report Catalog**).",
              "Locate the Audience filter tabs at the top of the catalog (**All**, **Back-Office Internal**, and **Merchant-Facing**).",
              "Click **All** and note the total count of published reports.",
              "Click **Back-Office Internal** and confirm merchant-only templates disappear, then click **Merchant-Facing** and confirm only merchant-eligible templates remain.",
            ],
            expectedOutcome:
              "All shows both audiences; Back-Office Internal hides merchant-facing templates; Merchant-Facing lists only templates eligible for the Merchant Portal.",
          },
          {
            id: "act13-s01-c2",
            kind: "DIALOG",
            label: "Choose English or Arabic in the report language picker",
            detail:
              "Verify that starting a bilingual report prompts for output language and renders the 720px Run Drawer in the chosen locale.",
            howTo: [
              "On `{{adminFront}}/reports/catalog`, pick any published bilingual report card and click **Run**.",
              "When the language prompt dialog appears, first select **English (EN)** and inspect the 720px Run Drawer that slides open on the right.",
              "Close the drawer, click **Run** on the same report again, and this time choose **Arabic (AR)**.",
            ],
            expectedOutcome:
              "All form labels, input helper descriptions, and section headings switch cleanly to the selected language, with right-to-left (RTL) layout active when Arabic is chosen.",
          },
          {
            id: "act13-s01-c3",
            kind: "API",
            label: "Verify live search across all 8 report parameter autocomplete sources",
            detail:
              "Verify that the Run Drawer's entity pickers query the read-only autocomplete endpoint cleanly across all 8 supported entity types.",
            howTo: [
              "Inside the open Run Drawer (or in your browser's DevTools Network tab while typing into entity filters), search for a merchant, application, or currency.",
              "To verify all 8 supported autocomplete sources (`merchants`, `applications`, `payment_links`, `pos_terminals`, `gateways`, `payment_rails`, `gl_accounts`, `currencies`), copy your Admin Portal session cookie from DevTools (or log in via the Admin Edge BFF) and run the command below.",
              "Confirm each source returns HTTP 200 with a JSON array of `{ value, label }` items and zero 500 errors.",
            ],
            command:
              "for src in merchants applications payment_links pos_terminals gateways payment_rails gl_accounts currencies; do echo \"=== $src ===\"; curl -k -sS -b cookies.txt \"{{adminApi}}/api/v1/admin/report-engine/autocomplete/$src?q=a\" | head -c 200; echo; done",
            expectedOutcome:
              "Every one of the 8 autocomplete sources returns HTTP 200 with scoped `{ value, label }` candidates using parameterized search and zero server errors.",
          },
          {
            id: "act13-s01-c4",
            kind: "UI_BUTTON",
            label: "Select runtime institutional header and footer chrome before running",
            detail:
              "Verify that the Run Drawer lets you choose explicit institutional header and footer templates (or keep the default CBL letterhead) and sends those IDs on execution.",
            howTo: [
              "In the 720px Run Drawer, fill in any required date range or filter inputs.",
              "Open the **Header Chrome** and **Footer Chrome** dropdowns and select explicit templates (such as the seeded CBL institutional header and footer, or leave default selected).",
              "Open DevTools → **Network**, click **Run Report**, and inspect the `POST /api/v1/report-engine/execute` request payload and response.",
            ],
            expectedOutcome:
              "The execute request includes your chosen header/footer IDs (when explicitly picked) and returns HTTP 200 with compiled header/footer slots ready for the preview surface.",
          },
          {
            id: "act13-s01-c5",
            kind: "INVARIANT",
            label: "Inspect the A4 paginated vector preview and SHA-256 verification stamp",
            detail:
              "Verify that Paged.js renders crisp A4 pages—including portrait-to-landscape transitions where configured—and displays the deterministic verification hash.",
            howTo: [
              "After clicking **Run Report**, wait for the A4 paginated preview surface to finish rendering.",
              "Scroll through every generated page and inspect KPI cards, data tables, charts, vector drawings, and page numbers (`Page X of Y`).",
              "Locate the `verificationSha256` stamp in the report header/footer or metadata bar and confirm a 64-character hex SHA-256 hash is shown.",
              "Re-run the exact same report with the same inputs (assuming no new transactions landed) and verify the hash remains stable.",
            ],
            expectedOutcome:
              "All report sections render cleanly at crisp vector quality on A4 pages (respecting mixed portrait/landscape rules where defined) with accurate page numbering and a deterministic 64-char SHA-256 stamp.",
          },
          {
            id: "act13-s01-c6",
            kind: "UI_BUTTON",
            label: "Export a multi-worksheet Excel workbook (.xlsx)",
            detail:
              "Verify that clicking Export Excel downloads a formatted workbook containing one sheet per dataset plus report metadata.",
            howTo: [
              "In the rendered report preview toolbar, click **Export Excel**.",
              "Wait for the browser download of the `.xlsx` file to finish.",
              "Open the downloaded `.xlsx` file in LibreOffice Calc, Excel, or inspect its sheet names via a quick unzip/Python check.",
            ],
            expectedOutcome:
              "A valid `.xlsx` workbook downloads cleanly, with one properly formatted worksheet per dataset plus a metadata tab and exact 4-decimal monetary figures (no floating-point artifacts).",
          },
          {
            id: "act13-s01-c7",
            kind: "UI_BUTTON",
            label: "Open the browser Print flow to produce a vector PDF",
            detail:
              "Verify that the Print toolbar button triggers the browser's A4 print layout with app navigation hidden and institutional margins intact.",
            howTo: [
              "In the report preview toolbar, click **Print**.",
              "Inspect the browser's Print Preview modal (set Destination to **Save as PDF** and make sure **Background graphics** is enabled).",
              "Verify that the sidebar, top bar, and toolbar buttons are hidden while the A4 pages, institutional header/footer, and page breaks match the on-screen preview.",
            ],
            expectedOutcome:
              "Print Preview matches the paginated A4 vector surface cleanly with institutional header/footer boxes preserved and portal navigation chrome completely hidden.",
          },
          {
            id: "act13-s01-c8",
            kind: "API",
            label: "Confirm server-side PDF mode intentionally returns HTTP 501",
            detail:
              "Verify the fail-closed contract when a caller requests `renderMode: 'SERVER_PDF'` instead of client-side Paged.js printing.",
            howTo: [
              "With an authenticated Admin session cookie saved to `cookies.txt` (or using `fetch` inside the browser DevTools Console on `{{adminFront}}`), send a `POST /api/v1/report-engine/execute` request with `renderMode` set to `SERVER_PDF`.",
              "Use any published template code from the catalog (replace `<TEMPLATE_CODE>` below).",
              "Inspect the HTTP status code and JSON error body.",
            ],
            command:
              "curl -k -i -sS -b cookies.txt -X POST \"{{adminApi}}/api/v1/admin/report-engine/execute\" -H 'Content-Type: application/json' -d '{\"templateCode\":\"<TEMPLATE_CODE>\",\"locale\":\"en\",\"inputs\":{},\"renderMode\":\"SERVER_PDF\"}'",
            expectedOutcome:
              "The server responds with HTTP 501 and error code `SERVER_PDF_NOT_CONFIGURED`, confirming server-side PDF rendering fails closed by design in favor of browser Paged.js vector PDF.",
          },
        ],
        apis: [
          "GET /api/v1/report-engine/catalog",
          "GET /api/v1/report-engine/catalog/:code",
          "GET /api/v1/report-engine/autocomplete/:sourceKey",
          "POST /api/v1/report-engine/execute",
          "POST /api/v1/report-engine/export-xlsx",
        ],
        workers: [],
        transcripts: ["transcript-admin-report"],
        safeguardCards: [],
        dataActionIds: ["cli-seed-synthetic-compact"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "The Rust report engine supports full declarative query compilation, all 39 transforms, read-only snapshot execution, SHA-256 verification hashes, host chrome resolution, and .zip asset bundles. Only server-side PDF rendering (`SERVER_PDF`) intentionally returns HTTP 501 (`SERVER_PDF_NOT_CONFIGURED`) because browser Paged.js vector PDF is the supported output path.",
          deviationIds: ["RUST-501-SERVER-PDF"],
        },
      },
      {
        id: "act13-s02",
        actId: "act-13",
        sceneTitle: "Scene 13.2 — Authoring, 5-Layer Verification & AML Bypass Governance",
        title: "Admin Report Studio — AI Transcripts, 5-Layer Checks, Authority Overrides & AML Bypass",
        narrative:
          "Open Admin Report Studio to download the v1.1 AI authoring transcripts, upload a report specification JSON plus an optional partnered `.zip` asset bundle, run all 5 verification layers (including copying the deterministic AI Repair Prompt on deliberate errors), compare Mock vs Live previews, record a Security Admin authority override, enforce two-person maker-checker on confidential AML bypass requests, and publish/archive versions with full execution history.",
        portal: "admin-front",
        routePath: "/reports/studio",
        persona: "SECURITY_ADMIN (Maker) + COMPLIANCE_CHECKER (AML Bypass Checker)",
        requiredAuthorities: [
          "report_engine:author",
          "report_engine:publish",
          "security:write",
          "compliance:approve",
        ],
        estimatedMinutes: 16,
        beforeYouStart: [
          "Confirm your target environment URLs are configured in UAT Studio's **Run Settings** and have credentials ready for two distinct admin users provisioned in your target environment: an Admin (Maker) with Security Admin / Report Author authorities and an Admin (Checker) with `compliance:approve`.",
          "Sign in to the Admin Portal (`{{adminFront}}`) as your Admin (Maker) account.",
          "Open a second browser window (Incognito/Private) and sign in to `{{adminFront}}` as your Admin (Checker) account so you can test two-person AML bypass approval.",
          "In the Maker window, navigate to **Reporting → Report Studio** (`/reports/studio`).",
        ],
        glossary: [
          {
            term: "AI Authoring Transcript (v1.1)",
            meaning:
              "A deterministic Markdown briefing you download from Report Studio and paste into an external LLM so it knows the exact allowed tables, columns, forbidden fields, and JSON schema rules to author a valid report offline.",
          },
          {
            term: "5-Layer Verification Pipeline",
            meaning:
              "Five sequential backend checks every uploaded report must pass: (1) JSON schema & EN/AR translations, (2) read-only SQL & query-plan safety, (3) automatic permission inference & cross-domain conflict detection, (4) HTML/CSS/SVG & `.zip` asset sanitization, and (5) read-only dry-run execution.",
          },
          {
            term: "AI Repair Prompt",
            meaning:
              "A copy-pasteable Markdown diagnostic report generated when verification fails, listing exact JSON paths, error codes, and fix hints so an external LLM can repair the spec in one shot.",
          },
          {
            term: "Authority Override",
            meaning:
              "A Security Admin-only control that adjusts the permissions automatically inferred by Layer 3 for a report template, requiring a mandatory written justification stored in the audit log.",
          },
          {
            term: "AML Bypass Maker-Checker",
            meaning:
              "A mandatory two-person compliance sign-off triggered whenever a report combines confidential Anti-Money-Laundering (AML) tables with non-AML domains; the author (Maker) can never approve their own bypass.",
          },
        ],
        learning: {
          whyItExists:
            "Lets teams use external AI tools to draft rich financial and compliance reports offline while the gateway enforces every schema, SQL-safety, permission, XSS/ZIP-bomb, and dry-run invariant deterministically on upload.",
          underTheHood:
            "Uploading a spec triggers five sequential server-side validators before a draft can be saved or published: Layer 1 validates JSON structure and complete English/Arabic strings; Layer 2 compiles read-only queries, enforces date bounds on large tables, and runs PostgreSQL EXPLAIN checks; Layer 3 infers required staff authorities and flags confidential AML cross-domain joins; Layer 4 sanitizes HTML/CSS/SVG and verifies `.zip` magic bytes, paths, and compression ratios; Layer 5 executes a read-only dry run with synthesized inputs.",
          keyInvariants: [
            "Downloading transcripts via `GET /api/v1/report-engine/transcript` emits deterministic v1.1 Markdown across all 12 staff filter combinations (full, brief-only, combined, domain/model subsets, and chrome).",
            "Any report touching confidential AML tables alongside non-AML models triggers a cross-domain conflict requiring a Pending AML Bypass approved by a distinct checker (maker ≠ checker).",
            "Manual permission overrides are restricted exclusively to Security Admins and write an immutable before/after audit log record.",
            "Failed verifications produce a deterministic Markdown AI Repair Prompt containing exact JSON paths and structured fix hints.",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/12-report-engine-sdk.md",
            "/guide/book/reporting",
          ],
          academyRefs: ["track-security-admin", "track-aml-compliance"],
          watchOutFor: [
            "Partnered `.zip` asset bundles have a hard raw upload cap of 24 MiB (25,165,824 bytes) and reject path traversal (`../`) or zip-bomb expansion ratios.",
            "Do not use the same admin account to both request and approve an AML bypass—the backend enforces maker ≠ checker and returns HTTP 409.",
          ],
        },
        checks: [
          {
            id: "act13-s02-c1",
            kind: "TRANSCRIPT",
            label: "Download v1.1 Report and Chrome AI transcripts with domain/model filters",
            detail:
              "Verify that Admin Report Studio downloads deterministic v1.1 Markdown transcripts for both full schemas and filtered domain/model subsets.",
            howTo: [
              "Open `{{adminFront}}/reports/studio` and locate the **AI Transcript / Download Transcript** controls.",
              "Download the full staff Report transcript (Markdown) and confirm the header specifies transcript version `1.1`.",
              "Select a subset of domains or specific models (and toggle brief-only or Chrome transcript mode) and download again.",
              "Open the downloaded `.md` files and confirm they list allowed models in deterministic order, query optimization rules, and forbidden columns.",
            ],
            expectedOutcome:
              "Each transcript downloads cleanly as Markdown with `transcriptVersion: 1.1`, exact filtered model coverage, optimization guidance, and forbidden-column annotations.",
          },
          {
            id: "act13-s02-c2",
            kind: "UI_BUTTON",
            label: "Upload a report JSON spec and partnered .zip asset bundle, then run 5-layer Verify",
            detail:
              "Verify that uploading a valid spec JSON alongside a `.zip` bundle of static assets (PNG/JSON/CSV) passes all five verification layers.",
            howTo: [
              "In **Reporting → Report Studio**, start a new draft (or clone an existing catalog template's JSON).",
              "Upload or paste a valid `ReportDescriptorSpec` JSON file, and attach a small `.zip` file containing a clean PNG logo or CSV/JSON asset.",
              "Click **Verify** and wait for all 5 verification cards/steps to complete.",
            ],
            expectedOutcome:
              "All 5 layers (1: Structural & i18n, 2: Query Safety & EXPLAIN, 3: Authority Inference, 4: Sanitizer & ZIP Safety, 5: Dry Run) display PASS along with inferred staff permissions and estimated query cost.",
          },
          {
            id: "act13-s02-c3",
            kind: "UI_BUTTON",
            label: "Trigger a deliberate verification failure and copy the AI Repair Prompt",
            detail:
              "Verify that introducing a schema or query-safety defect produces exact diagnostic paths and a copy-pasteable AI Repair Prompt.",
            howTo: [
              "In your draft JSON inside Report Studio, introduce a deliberate defect—for example, remove an Arabic (`ar`) translation key or remove the date-range filter on a `journal_lines` dataset.",
              "Click **Verify** and observe Layer 1 or Layer 2 fail with structured error codes and JSON paths.",
              "Click **Copy AI Repair Prompt**, then paste your clipboard into a scratch text editor to inspect its contents.",
            ],
            expectedOutcome:
              "The failing layer highlights the exact diagnostic code and JSON path, and the clipboard contains a structured Markdown repair prompt with the original spec, failing diagnostics, and fix hints.",
          },
          {
            id: "act13-s02-c4",
            kind: "UI_BUTTON",
            label: "Toggle between Mock and Live read-only preview inside Report Studio",
            detail:
              "Verify that Studio can render both synthetic Mock rows (no database query) and Live read-only PostgreSQL rows before publishing.",
            howTo: [
              "Restore your draft to a valid state so all 5 verification layers pass, then open the **Preview** tab/pane inside Report Studio.",
              "Select **MOCK** preview mode and inspect the rendered A4 layout populated with deterministic synthetic rows.",
              "Switch the preview toggle to **LIVE** mode and confirm it renders actual database rows safely inside a read-only transaction.",
            ],
            expectedOutcome:
              "MOCK preview renders instant synthetic data without querying live tables; LIVE preview returns real read-only rows subject to row caps with zero database mutations.",
          },
          {
            id: "act13-s02-c5",
            kind: "DIALOG",
            label: "Apply a Security Admin permission override with mandatory justification",
            detail:
              "Verify that a Security Admin can adjust the inferred permissions on a verified draft and that the change is recorded in the immutable audit log.",
            howTo: [
              "While signed in as your Admin (Maker) account (Security Admin), open a verified draft in Report Studio.",
              "Click **Override Authorities** to open the authority override dialog.",
              "Modify the required authority list, enter a clear audit justification note (try submitting blank first to verify justification is required), and click **Save Override**.",
              "Navigate to **Governance → Audit Log** (`/audit-logs`) and verify the override entry shows both the before and after authority lists.",
            ],
            expectedOutcome:
              "The override succeeds only for Security Admin users with a non-empty justification and writes an immutable audit log record showing previous and updated authorities.",
          },
          {
            id: "act13-s02-c6",
            kind: "DIALOG",
            label: "Test two-person Maker-Checker for a Pending AML Bypass (Approve and Reject)",
            detail:
              "Verify that a report mixing confidential AML tables with non-AML tables cannot be self-approved by its author and requires a second compliance checker.",
            howTo: [
              "As your Admin (Maker) account, verify/save a draft that queries both a confidential AML model (e.g., `aml_cases`) and a non-AML model (e.g., `merchants`) so Layer 3 creates a **Pending AML Bypass** request.",
              "Attempt to approve your own bypass request as the same Admin (Maker) account and confirm the backend rejects it with HTTP 409 (maker cannot equal checker).",
              "Switch to your second browser window signed in as your Admin (Checker) account, open Report Studio's Pending AML Bypass queue, and test **Reject** (draft stays blocked) and/or **Approve** (draft becomes publishable).",
            ],
            expectedOutcome:
              "Self-approval fails closed with HTTP 409; a distinct compliance checker rejecting keeps publishing blocked, while approving unblocks publishing cleanly.",
          },
          {
            id: "act13-s02-c7",
            kind: "UI_BUTTON",
            label: "Publish a report version, archive it, and inspect the Executions audit tab",
            detail:
              "Verify version lifecycle transitions (`DRAFT → PUBLISHED → ARCHIVED`) and confirm every report execution is logged with actor, timing, row counts, and verification hash.",
            howTo: [
              "On your verified draft in Report Studio, open **Version History** and click **Publish**.",
              "Confirm the version status changes from `DRAFT` to `PUBLISHED` (and supersedes any prior published version of the same template code).",
              "Run the newly published report once from `/reports/catalog`, then return to Report Studio and test **Archive** on a non-active or published version.",
              "Click the **Executions** tab in Report Studio and inspect the recorded execution entry.",
            ],
            expectedOutcome:
              "Version status transitions cleanly (`DRAFT → PUBLISHED → ARCHIVED`), and the Executions tab displays actor identity, scope, execution duration, row counts, and matching `verificationSha256`.",
          },
        ],
        apis: [
          "GET /api/v1/report-engine/transcript",
          "POST /api/v1/report-engine/studio/verify",
          "POST /api/v1/report-engine/studio/drafts",
          "POST /api/v1/report-engine/studio/templates/:id/preview",
          "POST /api/v1/report-engine/studio/templates/:id/authority-override",
          "POST /api/v1/report-engine/studio/templates/:id/aml-bypass/approve",
          "POST /api/v1/report-engine/studio/templates/:id/aml-bypass/reject",
          "POST /api/v1/report-engine/studio/templates/:id/publish",
          "POST /api/v1/report-engine/studio/templates/:id/archive",
          "GET /api/v1/report-engine/studio/executions",
        ],
        workers: [],
        transcripts: ["transcript-admin-report", "transcript-admin-chrome"],
        safeguardCards: [],
        dataActionIds: ["cli-verify-transcripts"],
        rustParity: {
          status: "EXACT",
          note: "Admin report and chrome AI transcripts are byte-exact, and 5-layer verification, draft persistence, `.zip` asset bundles, authority overrides, AML bypass approvals, and publish/archive flows are natively implemented.",
        },
      },
      {
        id: "act13-s03",
        actId: "act-13",
        sceneTitle: "Scene 13.3 — Institutional Chrome, Migration Queues & Merchant Oversight",
        title: "Institutional Headers/Footers, Needs-Migration Queues & Merchant Report Oversight",
        narrative:
          "Inspect the seeded Central Bank of Libya (CBL) institutional header (22mm) and footer (16mm) templates, preview them on realistic A4 margins, manage defaults and archiving, review the Report and Chrome Needs-Migration queues with copyable migration prompts, run Reconcile Defaults, and supervise merchant-authored reports with suspend/resume kill switches and Excel execution exports.",
        portal: "admin-front",
        routePath: "/reports/chrome",
        persona: "REPORT_AUTHOR / OPERATIONS_ADMIN",
        requiredAuthorities: ["report_engine:author", "report_engine:publish", "merchant:write"],
        estimatedMinutes: 13,
        beforeYouStart: [
          "Confirm the deployed Admin Portal (`{{adminFront}}`) is configured in UAT Studio's **Run Settings** and sign in as your Admin (Maker) account with `report_engine:author`, `report_engine:publish`, and `merchant:write` authorities.",
          "In the left sidebar under **Reporting**, note the three pages you will visit: **Report Headers & Footers** (`/reports/chrome`), **Needs Migration** (`/reports/needs-migration`), and **Merchant Reports** (`/reports/merchant-reports`).",
          "Start by opening **Reporting → Report Headers & Footers** (`{{adminFront}}/reports/chrome`).",
        ],
        glossary: [
          {
            term: "Institutional Chrome (Header & Footer)",
            meaning:
              "Sanitized HTML/CSS/SVG page-margin templates (22mm top header and 16mm bottom footer) that wrap every A4 report with dynamic placeholders like report title, timestamp, page numbers, and SHA-256 stamp.",
          },
          {
            term: "Needs-Migration Queue",
            meaning:
              "An automatic admin queue listing any published report or chrome template whose spec version lags behind the current SDK version (v1.1) or triggers compatibility warnings.",
          },
          {
            term: "Migration Prompt",
            meaning:
              "A deterministic Markdown prompt you can copy or download for an outdated template, giving an external AI tool the exact breaking changes needed to upgrade it cleanly.",
          },
          {
            term: "Reconcile Defaults",
            meaning:
              "A self-healing admin action guaranteeing that exactly one active default header and one active default footer exist for the platform (restoring baseline CBL defaults if none are active).",
          },
          {
            term: "Merchant Studio Kill Switch",
            meaning:
              "An operations toggle on `/reports/merchant-reports` that immediately suspends a specific merchant's self-service report studio (blocking verify, publish, and execute) without deleting their audit trail.",
          },
        ],
        learning: {
          whyItExists:
            "Separates official institutional branding from report data logic, provides a safe upgrade path whenever the reporting schema evolves, and gives operations staff an immediate kill switch over merchant-authored reports.",
          underTheHood:
            "Seeded templates `cbl-institutional-header-v1` (22mm) and `cbl-institutional-footer-v1` (16mm) inject into Paged.js `@page` margin boxes. Compatibility inspectors scan stored specs against SDK v1.1 rules, routing outdated templates into `/reports/needs-migration` and `/reports/chrome/needs-migration` with deterministic migration prompt builders verified against 6 frozen golden fixtures.",
          keyInvariants: [
            "At most one active default header and one active default footer exist per slot at any time.",
            "All 6 migration prompt variants match the frozen golden prompt fixtures byte-for-byte.",
            "Suspending a merchant's Report Studio immediately blocks merchant verify, publish, and execute calls while preserving historical execution audit records.",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/12-report-engine-sdk.md",
          ],
          academyRefs: ["track-platform-ops"],
        },
        checks: [
          {
            id: "act13-s03-c1",
            kind: "ROUTE",
            label: "Verify seeded CBL institutional header (22mm) and footer (16mm) templates",
            detail:
              "Verify that both baseline CBL letterhead templates are present, published, and configured with exact A4 margin heights.",
            howTo: [
              "Open `{{adminFront}}/reports/chrome` (sidebar: **Reporting → Report Headers & Footers**).",
              "Locate `cbl-institutional-header-v1` and `cbl-institutional-footer-v1` in the template list.",
              "Check their status badges, slot types (Header vs Footer), and declared heights (`22mm` for header, `16mm` for footer).",
            ],
            expectedOutcome:
              "Both seeded CBL templates appear as `PUBLISHED` with exact heights (22mm header, 16mm footer) and sanitized HTML/CSS/SVG markup.",
          },
          {
            id: "act13-s03-c2",
            kind: "DIALOG",
            label: "Preview header and footer templates in the A4 Chrome Preview Drawer",
            detail:
              "Verify that the preview drawer renders realistic A4 top/bottom margin boxes with dynamic variables in both English and Arabic.",
            howTo: [
              "On `{{adminFront}}/reports/chrome`, click **Preview** on `cbl-institutional-header-v1`.",
              "Inspect the A4 Preview Drawer that slides open, checking placeholder rendering (report title, generation timestamp, page/total pages, verification hash) and switching between English and Arabic.",
              "Close the drawer and repeat for `cbl-institutional-footer-v1`.",
            ],
            expectedOutcome:
              "The A4 Chrome Preview Drawer renders crisp top and bottom margin boxes with live placeholder substitution in both LTR (English) and RTL (Arabic) layouts.",
          },
          {
            id: "act13-s03-c3",
            kind: "UI_BUTTON",
            label: "Test Set Default, Archive, and Reconcile Defaults on chrome variants",
            detail:
              "Verify that moving the platform default is atomic (never creating duplicate defaults) and that Reconcile Defaults restores baseline defaults cleanly.",
            howTo: [
              "On `{{adminFront}}/reports/chrome`, clone or create a secondary header chrome variant and publish it.",
              "Click **Set Default** on the new variant and confirm the Default badge moves off the previous default atomically.",
              "Restore the baseline CBL header as default, then click **Archive** on your test variant.",
              "Click **Reconcile Defaults** and inspect the confirmation toast/summary.",
            ],
            expectedOutcome:
              "Default assignment transfers atomically with at most one default header and one default footer active; archiving hides the test variant cleanly; Reconcile Defaults succeeds without error.",
          },
          {
            id: "act13-s03-c4",
            kind: "ROUTE",
            label: "Inspect the Report and Chrome Needs-Migration queues",
            detail:
              "Verify that both migration queue routes load cleanly and display compatibility diagnostics for any template lagging behind SDK v1.1.",
            howTo: [
              "Click **Reporting → Needs Migration** in the sidebar (`{{adminFront}}/reports/needs-migration`).",
              "Inspect the compatibility table (or empty healthy state if all templates are already on SDK v1.1) and any listed issue breakdowns.",
              "Navigate directly to `{{adminFront}}/reports/chrome/needs-migration` to inspect the companion Chrome migration queue.",
            ],
            expectedOutcome:
              "Both migration routes load with zero errors and display per-template schema version and compatibility diagnostics for any legacy specs.",
          },
          {
            id: "act13-s03-c5",
            kind: "TRANSCRIPT",
            label: "Verify Copy and Download migration prompts match the 6 frozen golden fixtures",
            detail:
              "Verify that migration prompt generation works from the UI (when a legacy spec is queued) and matches all 6 committed golden prompt files byte-for-byte.",
            howTo: [
              "If a template is listed in `/reports/needs-migration` or `/reports/chrome/needs-migration`, click **Copy Migration Prompt** and **Download Migration Prompt** to verify the Markdown output.",
              "From your operator workstation / repo checkout, run the automated transcript and migration prompt verification suite below to validate all 6 golden prompt scenarios (report, merchant-report, chrome, no-issues, empty-target-version, and full-transcript).",
            ],
            command:
              "cd backend-rs && cargo test -p core-rs --test report_transcripts",
            expectedOutcome:
              "Every generated migration prompt matches its committed golden fixture under `backend-rs/tests/golden-vectors/report-transcripts/prompts/*.md` byte-for-byte.",
          },
          {
            id: "act13-s03-c6",
            kind: "ROUTE",
            label: "Supervise Merchant Reports — test Suspend/Resume and export Executions XLSX",
            detail:
              "Verify that operations staff can inspect merchant-authored templates, temporarily suspend and resume a merchant's Report Studio, and export the merchant execution audit log.",
            howTo: [
              "In the left sidebar, click **Reporting → Merchant Reports** (`{{adminFront}}/reports/merchant-reports`).",
              "Inspect the list of merchants, their authored templates, and hourly quota usage.",
              "Pick a test merchant and click **Suspend** (confirming the merchant's Studio status flips to Suspended, which blocks merchant verify/publish/execute with HTTP 403/409).",
              "Click **Resume** to restore the merchant's access so Scene 13.4 is unblocked, then click **Export Executions** to download the `.xlsx` audit workbook.",
            ],
            expectedOutcome:
              "Suspend immediately disables the merchant's Studio capability until Resume is clicked, and the Executions export downloads a valid `.xlsx` audit workbook.",
          },
        ],
        apis: [
          "GET /api/v1/report-engine/chrome",
          "POST /api/v1/report-engine/chrome/:id/set-default",
          "POST /api/v1/report-engine/chrome/:id/archive",
          "POST /api/v1/report-engine/chrome/reconcile-defaults",
          "GET /api/v1/report-engine/needs-migration",
          "GET /api/v1/report-engine/chrome/needs-migration",
          "GET /api/v1/report-engine/templates/:id/migration-prompt",
          "GET /api/v1/report-engine/merchant-reports",
          "POST /api/v1/report-engine/merchant-reports/:merchantId/suspend",
          "POST /api/v1/report-engine/merchant-reports/:merchantId/resume",
        ],
        workers: [],
        transcripts: [
          "transcript-admin-chrome",
          "mig-report",
          "mig-report-merchant",
          "mig-chrome",
          "mig-report-empty-version",
          "mig-chrome-no-issues",
          "mig-report-full-transcript",
        ],
        safeguardCards: [],
        dataActionIds: ["cli-verify-transcripts"],
        rustParity: {
          status: "EXACT",
          note: "All institutional chrome management endpoints, Reconcile Defaults, Merchant Reports oversight controls, and all 6 migration prompt builders are natively implemented and verified byte-for-byte against golden fixtures.",
        },
      },
      {
        id: "act13-s04",
        actId: "act-13",
        sceneTitle: "Scene 13.4 — Merchant Self-Service Reporting & Byte-Exact Transcript Snapshots",
        title: "Merchant Report Runner, Merchant Studio Isolation & 31 Frozen Transcript Checks",
        narrative:
          "Switch to the Merchant Portal to run published merchant-facing reports, clone a template into Merchant Report Studio, prove that the backend strictly enforces the 6-model tenant allow-list and hourly quotas (30 verifications/hour and 60 executions/hour), check Merchant Report Branding with automatic fallback to platform CBL headers/footers, download the 3 merchant AI transcripts, and execute the automated 24-artefact frozen transcript gate.",
        portal: "merchant-front",
        routePath: "/portal/reports",
        persona: "MERCHANT_ADMIN (report_engine:run + report_engine:author)",
        requiredAuthorities: ["report_engine:run", "report_engine:author"],
        estimatedMinutes: 12,
        beforeYouStart: [
          "Confirm your target environment's Merchant Portal (`{{merchantFront}}`) is configured in UAT Studio's **Run Settings** and have credentials ready for a Merchant account provisioned in your target environment.",
          "Sign in to the Merchant Portal at `{{merchantFront}}` using your target environment's Merchant account.",
          "Make sure the merchant's Report Studio was resumed at the end of Scene 13.3 (not left suspended).",
          "In the Merchant Portal sidebar under **Developer**, open **Reports** (`/portal/reports`).",
        ],
        glossary: [
          {
            term: "6-Model Merchant Allow-List",
            meaning:
              "The strict set of 6 database models merchants are allowed to query in custom reports: `merchants`, `applications`, `wallets`, `payment_attempts`, `cashout_requests`, and `rm_merchant_daily_stats`. Every internal table (like `audit_log`, `aml_cases`, or `gl_accounts`) is forbidden.",
          },
          {
            term: "Tenant Row Isolation",
            meaning:
              "Automatic server-side filter injection that forces `merchant_id = <authenticated merchant>` into every compiled query so a merchant can never see another merchant's records.",
          },
          {
            term: "Hourly Studio Quota",
            meaning:
              "Per-merchant rate limits capping custom reporting load at 30 verifications per hour and 60 report executions per hour (returning HTTP 429 when exceeded).",
          },
          {
            term: "Platform Chrome Fallback",
            meaning:
              "When a merchant has not configured their own custom Report Branding header or footer, their reports automatically inherit the platform's default CBL institutional chrome.",
          },
          {
            term: "Frozen Transcript Snapshot",
            meaning:
              "committed golden Markdown and JSON files under `backend-rs/tests/golden-vectors/report-transcripts/` that lock down exact transcript formatting and must never be overwritten once released.",
          },
        ],
        learning: {
          whyItExists:
            "Gives merchants self-service financial and payment analytics inside a hardened tenant sandbox that can never leak cross-merchant data or internal platform tables.",
          underTheHood:
            "The merchant host configuration narrows the report schema catalog to exactly 6 allow-listed models, unconditionally binds the authenticated `merchant_id` filter into every compiled SQL AST, tracks per-merchant hourly verification and execution counters, and falls back to platform institutional chrome whenever the merchant has no default branding.",
          keyInvariants: [
            "Only 6 models exist in the merchant catalog; referencing `gl_accounts`, `users`, `aml_cases`, or `audit_log` fails Layer 2 immediately without running SQL.",
            "Every merchant report query is unconditionally scoped to the signed-in merchant's ID.",
            "Per-merchant quotas enforce at most 30 verifications/hour and 60 executions/hour (returning HTTP 429 on breach).",
            "`cargo test -p core-rs --test report_transcripts` verifies all frozen transcript, catalog, and migration-prompt artefacts are byte-identical.",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/12-report-engine-sdk.md",
            "/portal/guide",
          ],
          academyRefs: ["track-merchant-ops"],
        },
        checks: [
          {
            id: "act13-s04-c1",
            kind: "ROUTE",
            label: "Run a published merchant-facing report on /portal/reports",
            detail:
              "Verify that a merchant can run platform-published merchant-facing reports and sees only their own tenant's data.",
            howTo: [
              "Open `{{merchantFront}}/portal/reports` (sidebar: **Developer → Reports**).",
              "Select any published merchant-facing report template and click **Run**.",
              "Pick a date range, click **Run Report**, and inspect the returned rows and totals.",
            ],
            expectedOutcome:
              "The report executes cleanly in read-only mode and displays only rows belonging to the signed-in merchant account.",
          },
          {
            id: "act13-s04-c2",
            kind: "UI_BUTTON",
            label: "Clone a published template into Merchant Report Studio and run 5-layer Verify",
            detail:
              "Verify that a merchant can clone a platform template into their own private Studio, edit it, and pass all 5 verification layers.",
            howTo: [
              "On `{{merchantFront}}/portal/reports`, click **Clone Template** on a published merchant-facing report.",
              "Open **Developer → Report Studio** (`{{merchantFront}}/portal/reports/studio`) and open your cloned draft.",
              "Edit a display title or KPI label in the spec JSON and click **Verify**.",
            ],
            expectedOutcome:
              "The cloned draft appears in Merchant Report Studio and passes all 5 verification layers cleanly.",
          },
          {
            id: "act13-s04-c3",
            kind: "INVARIANT",
            label: "Prove strict 6-model allow-list enforcement blocks internal tables",
            detail:
              "Verify that attempting to query a forbidden platform table from Merchant Studio is rejected deterministically at Layer 2 with zero SQL executed.",
            howTo: [
              "In Merchant Report Studio (`{{merchantFront}}/portal/reports/studio`), edit a dataset's `model` field in your draft JSON to a forbidden internal table such as `audit_log`, `aml_cases`, or `gl_accounts`.",
              "Click **Verify**.",
              "Inspect the Layer 2 failure diagnostics, then revert the model back to one of the 6 allowed models (`merchants`, `applications`, `wallets`, `payment_attempts`, `cashout_requests`, `rm_merchant_daily_stats`).",
            ],
            expectedOutcome:
              "Layer 2 immediately rejects the spec with `MODEL_NOT_ALLOWED` or `UNKNOWN_MODEL` and executes zero SQL against PostgreSQL.",
          },
          {
            id: "act13-s04-c4",
            kind: "INVARIANT",
            label: "Verify hourly quota tracking (30 verifications/hour and 60 executions/hour)",
            detail:
              "Verify that Merchant Studio displays and increments the per-merchant hourly quota counters and rejects excess calls with HTTP 429.",
            howTo: [
              "In Merchant Report Studio (`{{merchantFront}}/portal/reports/studio`), inspect the quota indicator (or the response payload from `POST /api/v1/merchant/report-engine/studio/verify` in DevTools → Network).",
              "Run **Verify** once and observe the verification quota usage increment against the `30 / hour` limit.",
              "Run a report once on `/portal/reports` and confirm the execution quota increments against the `60 / hour` limit.",
            ],
            expectedOutcome:
              "Quota counters accurately track usage per merchant against the 30 verify/h and 60 execute/h ceilings, failing closed with HTTP 429 if breached.",
          },
          {
            id: "act13-s04-c5",
            kind: "ROUTE",
            label: "Check Merchant Report Branding, Needs-Migration routes, and platform chrome fallback",
            detail:
              "Verify that all three merchant chrome/migration pages load cleanly and that reports fall back to platform CBL branding when no custom merchant default is set.",
            howTo: [
              "Click **Developer → Report Branding** (`{{merchantFront}}/portal/reports/chrome`) and confirm the page loads cleanly.",
              "Click **Developer → Needs Migration** (`{{merchantFront}}/portal/reports/needs-migration`) and also visit `{{merchantFront}}/portal/reports/chrome/needs-migration`.",
              "With no custom merchant default header/footer set, run a report on `/portal/reports` and inspect its A4 header and footer.",
            ],
            expectedOutcome:
              "All three merchant routes render with zero errors, and rendered merchant reports automatically inherit the platform's default CBL institutional header and footer.",
          },
          {
            id: "act13-s04-c6",
            kind: "TRANSCRIPT",
            label: "Download the 3 merchant AI transcripts (with assets, without assets, and chrome)",
            detail:
              "Verify that the merchant transcript downloads list only the 6 allowed models, preserve exact section ordering, and toggle asset bundle instructions accurately.",
            howTo: [
              "In Merchant Report Studio (`{{merchantFront}}/portal/reports/studio`), click **Download Transcript** for the standard merchant report transcript.",
              "Download the merchant chrome transcript from **Report Branding** (`/portal/reports/chrome`).",
              "Open the downloaded Markdown files and confirm only the 6 merchant models appear (never `gl_accounts`, `users`, `aml_cases`, or `audit_log`).",
            ],
            expectedOutcome:
              "Merchant transcripts match `report-merchant-assets.md`, `report-merchant-no-assets.md`, and `chrome-merchant.md`, exposing only the 6 allow-listed models.",
          },
          {
            id: "act13-s04-c7",
            kind: "PARITY",
            label: "Run the automated 24-artefact frozen transcript verification test",
            detail:
              "Run the Rust integration test (or Data Lab action **Verify 31 Report & Chrome Transcript Artefacts**) to prove every released transcript and migration prompt is reproduced byte-for-byte.",
            howTo: [
              "From your operator workstation / repo checkout, open a terminal at the repository root (or trigger **Verify 31 Report & Chrome Transcript Artefacts** in UAT Studio's Data Lab).",
              "Run the command below.",
              "Confirm every test case passes with zero diff and zero modified snapshot files.",
            ],
            command:
              "cd backend-rs && cargo test -p core-rs --test report_transcripts",
            expectedOutcome:
              "The `report_transcripts` test suite exits 0, proving all frozen transcript, schema catalog, and migration-prompt artefacts match byte-for-byte.",
          },
        ],
        apis: [
          "GET /api/v1/merchant/report-engine/catalog",
          "POST /api/v1/merchant/report-engine/execute",
          "GET /api/v1/merchant/report-engine/transcript",
          "POST /api/v1/merchant/report-engine/studio/clone",
          "POST /api/v1/merchant/report-engine/studio/verify",
          "GET /api/v1/merchant/report-engine/chrome",
          "GET /api/v1/merchant/report-engine/needs-migration",
        ],
        workers: [],
        transcripts: [
          "transcript-merchant-assets",
          "transcript-merchant-no-assets",
          "transcript-merchant-chrome",
        ],
        safeguardCards: [],
        dataActionIds: ["cli-verify-transcripts"],
        rustParity: {
          status: "EXACT",
          note: "All 3 merchant AI transcripts (`report-merchant-assets`, `report-merchant-no-assets`, `chrome-merchant`), strict 6-model allow-listing, tenant isolation, and hourly quotas are verified byte-for-byte by `report_transcripts`.",
        },
      },
    ],
  },
  {
    id: "act-14",
    number: 14,
    title: "Infrastructure Operations — Backups, PITR Restore Drills, Object Storage Vault & Platform Monitor",
    subtitle:
      "mTLS backup orchestration, 4-invariant scratch PITR restore drills, plane-scoped encrypted pgos2 object vault maintenance, all 14 autonomous platform checks, and the 5-layer synthetic seeder safety gate",
    chapterTag: "Chapter XIV · Infrastructure & SRE",
    storyPrologue:
      "A payment gateway is only as trustworthy as its disaster recovery, encrypted evidence vault, and autonomous self-monitoring. In this act you operate the mTLS backup daemon (`{{backupDaemon}}`) through full/delta backups, 4-invariant scratch PITR restore drills, and maker-checker backup policy updates; manage the plane-scoped encrypted `pgos2` object storage vault (`{{objectStorage}}`) across all 6 maintenance jobs and legal holds; validate all 14 autonomous Platform Monitor health checks auto-opening and auto-clearing operator cases; and verify the 5-layer production safety gate protecting the multi-year synthetic seeder.",
    storyEpilogue:
      "You have verified end-to-end operational resilience: automated PITR restore drills with 0.0000 ledger drift, immutable plane-scoped encrypted `pgos2` object custody guarded by database triggers, autonomous 14-check incident detection and self-healing, and a fail-closed production kill-switch around synthetic test seeding.",
    personas: [
      "SECURITY_ADMIN (Backup & Storage Maker)",
      "APPROVAL_CHECKER (Backup Policy & Legal Hold Lift Checker)",
      "PLATFORM_SRE (Platform Monitor & Synthetic Seeder Operator)",
    ],
    estimatedMinutes: 55,
    steps: [
      {
        id: "act14-s01",
        actId: "act-14",
        sceneTitle: "Scene 14.1 — Backup Daemon, WAL Archive Health & 4-Invariant PITR Drills",
        title: "Backups, WAL Lag & 4-Invariant Scratch PITR Restore Drills",
        narrative:
          "Inspect the mTLS backup daemon (`{{backupDaemon}}`) health and PostgreSQL Write-Ahead Log (WAL) archive lag on `/system/backups`, trigger an idempotent Full or Delta backup, execute a 4-invariant Scratch Restore Drill proving recoverability with zero ledger drift, submit a Backup Policy schedule change through two-person maker-checker approval, and confirm remote destination and continuous WAL streaming capabilities.",
        portal: "admin-front",
        routePath: "/system/backups",
        persona: "SECURITY_ADMIN (Maker) + SECURITY_ADMIN_CHECKER (approval:check)",
        requiredAuthorities: ["security:read", "gateway:read", "security:write", "approval:check"],
        estimatedMinutes: 15,
        beforeYouStart: [
          "Confirm your deployed Admin Portal (`{{adminFront}}`) and Backup Daemon (`{{backupDaemon}}`) endpoints are configured in UAT Studio's **Run Settings**.",
          "Have credentials ready for two distinct admin users provisioned in your target environment: an Admin (Maker) with `security:write` and an Admin (Checker) with `approval:check`.",
          "Sign in to the Admin Portal (`{{adminFront}}`) as Maker in one browser window and Checker in an Incognito/Private window.",
          "In the Maker window, click **Operations → Backups** (`/system/backups`).",
        ],
        glossary: [
          {
            term: "mTLS (Mutual TLS)",
            meaning:
              "Two-way TLS 1.3 authentication where both client (`core-rs`) and server (`backup-daemon-rs` at `{{backupDaemon}}`) present cryptographic certificates issued by the internal CA; plain HTTP or missing client certs are rejected.",
          },
          {
            term: "WAL (Write-Ahead Log) & LSN",
            meaning:
              "PostgreSQL's sequential transaction log (`WAL`) and Log Sequence Number (`LSN`) position. Archiving WAL continuously lets the gateway recover to any exact second between base backups.",
          },
          {
            term: "PITR (Point-in-Time Recovery)",
            meaning:
              "Restoring a base backup plus replaying archived WAL segments up to a target timestamp or transaction.",
          },
          {
            term: "4-Invariant Scratch Restore Drill",
            meaning:
              "An automated recovery test that restores the latest backup + WAL into isolated scratch databases and mathematically proves 4 checks: double-entry zero drift, shard balance parity, unbroken audit hash chain, and object storage parity.",
          },
          {
            term: "Idempotency-Key",
            meaning:
              "A unique client-supplied HTTP header ensuring that retrying a backup trigger request returns the existing queued run instead of launching duplicate backups.",
          },
        ],
        learning: {
          whyItExists:
            "Automates point-in-time recovery for PostgreSQL 18 core, the dedicated audit database, Redis, and object storage—and proves recoverability with automated scratch restore drills instead of trusting untested backups.",
          underTheHood:
            "`core-rs` communicates with `backup-daemon-rs` at `{{backupDaemon}}` over TLS 1.3 mTLS and syncs run and drill catalog history into PostgreSQL. A Scratch Restore Drill restores the latest base backup and archived WAL into temporary scratch instances and checks double-entry balance (0.0000 drift), ledger shard parity, audit hash-chain continuity, and object storage parity. Backup policy edits return HTTP 202 and require a distinct checker to approve before the daemon reloads its schedule.",
          keyInvariants: [
            "`walArchiveHealthy` is true only when the backup daemon is reachable AND WAL archive lag is within the configured alert threshold.",
            "Backup trigger requests honor `Idempotency-Key` and run asynchronously for `all`, `postgres_core`, `audit_db`, or `redis` without blocking API threads.",
            "Every Scratch Restore Drill verifies all 4 invariants (`doubleEntry`, `balanceParity`, `auditChain`, `objectStorage`) and signs the drill report.",
            "Updating the backup policy returns HTTP 202 (`BACKUP_POLICY` approval) and enforces maker ≠ checker server-side.",
            "Configured S3 (SigV4) and SSH/rclone remote storage tiers, continuous `pg_receivewal` streaming, and object-storage blob copy/KEK escrow are implemented natively, while unconfigured tiers fail closed with typed errors.",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/09-backup-control.md",
            "/guide/cards/sg-trigger-backup",
            "/guide/cards/sg-run-restore-drill",
            "/guide/cards/sg-update-backup-policy",
          ],
          academyRefs: ["track-platform-ops", "track-security-admin"],
          watchOutFor: [
            "All three backup scheduler cron expressions are evaluated in UTC, not Africa/Tripoli local time.",
            "Triggering a backup, starting a restore drill, and editing the backup policy each display an inline Safeguard Checklist modal before proceeding.",
          ],
        },
        checks: [
          {
            id: "act14-s01-c1",
            kind: "ROUTE",
            label: "Inspect mTLS backup daemon health, WAL archive lag, and target status cards",
            detail:
              "Verify that the Backups dashboard connects to the mTLS backup daemon (`{{backupDaemon}}`) and reports live WAL archive lag and storage targets.",
            howTo: [
              "Open `{{adminFront}}/system/backups` (sidebar: **Operations → Backups**).",
              "Inspect the top health summary cards: daemon reachability, active backup engine mode, WAL archive health badge, current WAL lag (seconds and LSN), and configured backup targets.",
              "Open DevTools → **Network** and inspect `GET /api/v1/system/backups/overview` to confirm no storage credentials or secret keys appear in the JSON payload.",
              "Optional deployed-daemon check: SSH into `{{serverHost}}` (`ssh <user>@{{serverHost}}`) and run the command below to verify the Backup Daemon `/health` endpoint directly over mTLS using credentials and URL discovered dynamically from the running `pg-core-back*` `systemd` unit.",
            ],
            command:
              "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-ca://p' | tail -n1)\nCERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=backup-client-cert://p' | tail -n1)\nKEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=backup-client-key://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nBACKUP_URL=$(sudo grep -h '^BACKUP_DAEMON_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nsudo curl -sf --cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\" \"${BACKUP_URL:-{{backupDaemon}}}/health\" && echo \"\"",
            expectedOutcome:
              "The page loads cleanly showing reachable mTLS daemon health, WAL archive status, merged run/drill history, and zero leaked credentials.",
          },
          {
            id: "act14-s01-c2",
            kind: "UI_BUTTON",
            label: "Trigger an idempotent Full or Delta backup and verify Safeguard Card",
            detail:
              "Verify that triggering a backup shows the `sg-trigger-backup` safeguard checklist, queues the run with HTTP 202, and honors `Idempotency-Key` on replay.",
            howTo: [
              "On `{{adminFront}}/system/backups`, click **Trigger Backup**.",
              "Review and acknowledge the inline Safeguard Checklist (`sg-trigger-backup`), choose **Delta** (or **Full**) and target `postgres_core` (or `all`), and submit.",
              "In DevTools → **Network**, verify `POST /api/v1/system/backups/trigger` returned HTTP 202 with a `QUEUED` run ID and an `Idempotency-Key` request header.",
              "Optional API check: replay the exact same request with the same `Idempotency-Key` and confirm it returns the existing run rather than spawning a second backup.",
            ],
            expectedOutcome:
              "Backup request returns HTTP 202 with a queued run ID, appears in the Backup Runs table, and replaying the same `Idempotency-Key` never spawns a duplicate run.",
          },
          {
            id: "act14-s01-c3",
            kind: "UI_BUTTON",
            label: "Run a 4-Invariant Scratch PITR Restore Drill",
            detail:
              "Verify that launching a scratch restore drill displays the `sg-run-restore-drill` checklist and proves all four data-integrity invariants.",
            howTo: [
              "On `{{adminFront}}/system/backups`, click **Run Restore Drill**.",
              "Review and acknowledge the inline Safeguard Checklist (`sg-run-restore-drill`) and confirm to start the drill.",
              "Watch the **Restore Drills** table refresh until the drill completes (typically 15–60 seconds depending on database size).",
              "Click the completed drill row to inspect the signed drill verification summary.",
            ],
            expectedOutcome:
              "The scratch restore drill completes and reports PASS across all 4 invariants: `doubleEntry` (0.0000 drift), `balanceParity`, `auditChain`, and `objectStorage`.",
          },
          {
            id: "act14-s01-c4",
            kind: "DIALOG",
            label: "Submit a Backup Policy edit and confirm HTTP 202 Maker-Checker queuing",
            detail:
              "Verify that changing backup schedules or retention rules does not apply immediately, instead creating a pending `BACKUP_POLICY` approval request.",
            howTo: [
              "On `{{adminFront}}/system/backups`, click **Edit Backup Policy**.",
              "Review the Safeguard Checklist (`sg-update-backup-policy`), make a minor safe change (for example, adjust `alertLagSeconds` or one of the 3 UTC cron schedules), and click **Submit Change**.",
              "Verify in DevTools → **Network** that `PUT /api/v1/system/backups/policy` returns HTTP 202 with `checkerRequired: true`.",
            ],
            expectedOutcome:
              "The policy change is NOT applied immediately; HTTP 202 creates a `PENDING_REVIEW` approval request (`subjectType: BACKUP_POLICY`) visible in **Governance → Approvals**.",
          },
          {
            id: "act14-s01-c5",
            kind: "INVARIANT",
            label: "Enforce Maker ≠ Checker on BACKUP_POLICY approval and verify audit trail",
            detail:
              "Verify that the Maker cannot self-approve the backup policy change, while a distinct Checker approving updates the daemon live and writes an audit entry.",
            howTo: [
              "As your Admin (Maker) account, open **Governance → Approvals** (`{{adminFront}}/approvals`), open the pending `BACKUP_POLICY` request, and confirm self-approval is blocked (or returns HTTP 409 `APPROVAL_MAKER_EQUALS_CHECKER` via API).",
              "Switch to your Checker browser window (signed in as your Admin Checker account), open **Governance → Approvals**, select the `BACKUP_POLICY` request, and click **Approve**.",
              "Open **Governance → Audit Log** (`/audit-logs`) and verify a `BACKUP_POLICY_UPDATED` entry was written.",
            ],
            expectedOutcome:
              "Self-approval is rejected (409); Checker approval transitions the request to `EXECUTED`, reloads the backup daemon policy without restarting it, and appends a `BACKUP_POLICY_UPDATED` audit row.",
          },
          {
            id: "act14-s01-c6",
            kind: "PARITY",
            label: "Verify remote S3/SSH tier fail-closed behavior and continuous WAL streaming status",
            detail:
              "Verify that `backup-daemon-rs` exposes continuous `pg_receivewal` status, supports configured S3/SSH tiers, and fails closed cleanly for unconfigured remote destinations.",
            howTo: [
              "On `{{adminFront}}/system/backups`, inspect the **Storage Destinations** / **WAL Streaming** panel.",
              "Confirm that local storage is active, continuous WAL streaming (`pg_receivewal`) status and object-storage blob copy / KEK escrow indicators are reported accurately.",
              "Check that any unconfigured `s3://` or `ssh://` remote tier is clearly marked unconfigured and fails closed with a typed error rather than silently succeeding.",
            ],
            expectedOutcome:
              "Configured S3 (SigV4) and SSH/rclone tiers work when credentials are present; unconfigured tiers fail closed with a typed error; continuous WAL streaming and object-storage copy/KEK escrow status are visible.",
          },
        ],
        apis: [
          "GET /api/v1/system/backups/overview",
          "POST /api/v1/system/backups/trigger",
          "POST /api/v1/system/backups/drill",
          "PUT /api/v1/system/backups/policy",
          "POST /api/v1/approvals/:id/approve",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: ["sg-trigger-backup", "sg-run-restore-drill", "sg-update-backup-policy"],
        dataActionIds: [],
        rustParity: {
          status: "EXACT",
          note: "The Rust backup daemon (`backup-daemon-rs`) implements mTLS control and WAL planes, idempotent job queuing, encrypted archive framing, PostgreSQL native full/delta/WAL backups, 4-invariant PITR restore drills, S3/SigV4 and SSH/rclone tiers, continuous `pg_receivewal`, and object-storage blob copy/KEK escrow.",
        },
      },
      {
        id: "act14-s02",
        actId: "act-14",
        sceneTitle: "Scene 14.2 — pgos2 Plane-Scoped Vault, 6 Maintenance Jobs & Legal Holds",
        title: "Object & Asset Storage Vault — pgos2 Plane Isolation & Framing, 6 Maintenance Jobs & Legal Holds",
        narrative:
          "Operate the shared encrypted object storage vault (`{{objectStorage}}`) across all four tabs on `/system/object-storage`: verify mTLS cluster health and manually run all 6 maintenance jobs (`gc`, `sweep`, `scrub`, `reconcile-locks`, `rewrap`, `av-scan`), browse plane-scoped encrypted `pgos2` objects and their append-only lock ledgers, inspect the Quarantine & AV Queue, confirm the append-only Access Audit Trail, and test immediate Place Legal Hold versus two-person maker-checker Lift Legal Hold.",
        portal: "admin-front",
        routePath: "/system/object-storage",
        persona: "SECURITY_ADMIN (Maker) + APPROVAL_CHECKER (Legal Hold Lift Checker)",
        requiredAuthorities: ["security:read", "security:write", "approval:check"],
        estimatedMinutes: 15,
        beforeYouStart: [
          "Confirm your deployed Admin Portal (`{{adminFront}}`) and Object Storage Daemon (`{{objectStorage}}`) endpoints are configured in UAT Studio's **Run Settings**.",
          "Have your Admin (Maker) account signed in on one browser window and a distinct Admin (Checker) account signed in on an Incognito window.",
          "In the Maker window, click **Operations → Object & Asset Storage** (`{{adminFront}}/system/object-storage`).",
        ],
        glossary: [
          {
            term: "Object Storage Vault (`pgos2`)",
            meaning:
              "A dedicated mTLS-only file vault (`{{objectStorage}}`) that stores KYB documents, bank statements, and report assets in encrypted 64 KiB AES-256-GCM chunks using the plane-bound `pgos2` wire format (legacy `pgos1` blobs are readable only on LIVE).",
          },
          {
            term: "DEK / KEK Envelope Encryption",
            meaning:
              "Each stored file gets its own random 32-byte Data Encryption Key (`DEK`), which is encrypted ('wrapped') by a versioned Key Encryption Key (`KEK`). Rotating a KEK only re-wraps small DEKs via the `rewrap` job.",
          },
          {
            term: "Database Guard Triggers",
            meaning:
              "PostgreSQL triggers (`storage_objects_guard_trg` and `storage_object_locks_guard_trg`) that unconditionally block deleting metadata rows, shortening retention dates, or tampering with hashes—with zero override backdoors.",
          },
          {
            term: "Legal Hold",
            meaning:
              "A compliance freeze placed immediately on an object so garbage collection can never purge it. Lifting a legal hold is high-risk and requires two-person maker-checker approval.",
          },
          {
            term: "Quarantine & AV Queue",
            meaning:
              "The holding state for newly uploaded files awaiting antivirus scanning (`QUARANTINE_PENDING_AV`) or flagged as malicious (`INFECTED`), blocking normal downloads until cleared.",
          },
        ],
        learning: {
          whyItExists:
            "Replaces risky database blobs and unencrypted local files with a single mTLS-protected, chunk-encrypted vault enforced by immutable PostgreSQL triggers so regulated evidence can never be silently deleted.",
          underTheHood:
            "Every new object is written in `pgos2` plane-bound wire framing (`pgos2` magic + plane tag + 4-byte plaintext length + AES-256-GCM 64 KiB chunks + 16-byte authentication tags) with a per-object random DEK wrapped by a plane-derived active KEK; legacy `pgos1` blobs are readable only on LIVE. PostgreSQL triggers prevent deleting rows, mutating cryptographic fields, shortening `retain_until`, or purging locked/held objects. The background maintenance worker automates all 6 housekeeping passes on schedule.",
          keyInvariants: [
            "`pgos2` plane-bound wire framing encodes `plaintextLength` in the 4-byte prefix and binds the execution plane in the envelope tag and chunk AAD; Rust `pg-objstore` tests cover cross-plane rejection while the frozen golden vectors retain the legacy `pgos1` format.",
            "PostgreSQL guard triggers forbid DELETE and retention shortening with zero bypass flags.",
            "Every authorized or denied object read attempt appends an immutable row to the Access Audit Trail (`storage_object_access_logs`).",
            "Placing a Legal Hold takes effect immediately; lifting a Legal Hold returns HTTP 202 (`STORAGE_LEGAL_HOLD`) and executes natively only after a second checker approves.",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/13-object-storage.md",
            "/guide/cards/sg-place-legal-hold",
          ],
          academyRefs: ["track-security-admin", "track-platform-ops"],
          watchOutFor: [
            "Placing a legal hold opens the inline `sg-place-legal-hold` safeguard checklist dialog; lifting a legal hold always requires signing in as a second Checker on `/approvals`.",
          ],
        },
        checks: [
          {
            id: "act14-s02-c1",
            kind: "ROUTE",
            label: "Inspect Cluster Health tab and mTLS vault connectivity",
            detail:
              "Verify that Tab 1 reports healthy mTLS connectivity to `object-storage-daemon-rs` at `{{objectStorage}}`, active KEK version, and per-namespace storage counts.",
            howTo: [
              "Open `{{adminFront}}/system/object-storage` (sidebar: **Operations → Object & Asset Storage**).",
              "Stay on **Tab 1: Cluster Health**.",
              "Verify the mTLS vault status shows healthy/reachable, inspect the active KEK version badge, per-namespace object and lock counts, and maintenance worker heartbeat.",
              "Optional deployed-daemon check: SSH into `{{serverHost}}` (`ssh <user>@{{serverHost}}`) and run the command below to verify the Object Storage Daemon `/v1/health` endpoint directly over mTLS using credentials and URL discovered dynamically from the running `pg-core-back*` `systemd` unit.",
            ],
            command:
              "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-ca://p' | tail -n1)\nCERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=obj-client-cert://p' | tail -n1)\nKEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=obj-client-key://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nOBJ_URL=$(sudo grep -h '^OBJECT_STORAGE_DAEMON_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nsudo curl -sf --cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\" \"${OBJ_URL:-{{objectStorage}}}/v1/health\" && echo \"\"",
            expectedOutcome:
              "Cluster Health displays a reachable mTLS vault at `{{objectStorage}}`, active KEK version, namespace usage metrics, and healthy maintenance worker status.",
          },
          {
            id: "act14-s02-c2",
            kind: "UI_BUTTON",
            label: "Manually trigger all 6 vault maintenance jobs",
            detail:
              "Verify that all 6 bounded housekeeping jobs (`gc`, `sweep`, `scrub`, `reconcile-locks`, `rewrap`, and `av-scan`) execute cleanly and return structured counters.",
            howTo: [
              "On **Tab 1: Cluster Health** of `/system/object-storage`, locate the **Maintenance Jobs** panel.",
              "Trigger each of the 6 jobs one by one: **GC (Garbage Collect)**, **Sweep**, **Scrub (Checksum Verify)**, **Reconcile Locks**, **Rewrap (KEK Rotation)**, and **AV Scan**.",
              "Inspect the returned result banner/counters for each job (scanned, purged, rewrapped, verified, discrepancies).",
            ],
            expectedOutcome:
              "All 6 maintenance jobs complete with HTTP 200, report structured batch counters with zero unexpected errors, and append audit log entries.",
          },
          {
            id: "act14-s02-c3",
            kind: "ROUTE",
            label: "Browse encrypted objects, lock ledgers, and retention floors in Object Explorer",
            detail:
              "Verify that Tab 2 displays encrypted `pgos2` metadata including SHA-256 checksum, chunk count, KEK version, active locks, and immutable retention floor.",
            howTo: [
              "Switch to **Tab 2: Object Explorer** on `/system/object-storage`.",
              "Filter by a namespace that has stored objects (for example `KYB_DOCUMENTS`, `RECONCILIATION_STATEMENTS`, or `REPORT_STUDIO`).",
              "Click any object row to open its detail panel and inspect its SHA-256 checksum, chunk count, KEK version, active holder locks, and `retain_until` timestamp.",
            ],
            expectedOutcome:
              "Object Explorer lists filtered objects cleanly and displays complete cryptographic, lock-ledger, and immutable `retain_until` retention metadata.",
          },
          {
            id: "act14-s02-c4",
            kind: "ROUTE",
            label: "Inspect the Quarantine & AV Queue tab",
            detail:
              "Verify that Tab 3 surfaces objects pending antivirus scanning or flagged as infected and prevents normal downloads of quarantined files.",
            howTo: [
              "Switch to **Tab 3: Quarantine & AV Queue** on `/system/object-storage`.",
              "Inspect any objects in `QUARANTINE_PENDING_AV` or `INFECTED` state (or confirm the empty clean-queue state if all seeded documents already passed AV scan).",
              "If a quarantined item is present, confirm normal download actions are blocked while forensic metadata remains visible.",
            ],
            expectedOutcome:
              "Quarantine & AV Queue renders cleanly, displays scan status and forensic metadata, and blocks ordinary download access for quarantined or infected blobs.",
          },
          {
            id: "act14-s02-c5",
            kind: "ROUTE",
            label: "Verify the append-only Access Audit Trail tab",
            detail:
              "Verify that every read attempt (both allowed downloads and denied attempts) is permanently recorded in `storage_object_access_logs`.",
            howTo: [
              "Download or preview an authorized object (for example a KYB document or statement) so a fresh read event is generated.",
              "Switch to **Tab 4: Access Audit Trail** on `/system/object-storage`.",
              "Inspect the newest rows and confirm actor identity, decision (`ALLOWED` or `DENIED`), authority used, object ID, and timestamp appear.",
            ],
            expectedOutcome:
              "The Access Audit Trail displays append-only `ALLOWED` and `DENIED` access rows with accurate actor, authority, object ID, and timestamp fields.",
          },
          {
            id: "act14-s02-c6",
            kind: "UI_BUTTON",
            label: "Place a Legal Hold immediately, then Lift it via two-person Maker-Checker",
            detail:
              "Verify that placing a legal hold takes immediate effect (blocking GC) while lifting a legal hold requires HTTP 202 `STORAGE_LEGAL_HOLD` approval by a second checker.",
            howTo: [
              "On **Tab 2: Object Explorer**, open an active object and click **Place Legal Hold**.",
              "Review and confirm the Safeguard Checklist (`sg-place-legal-hold`), enter a reason, and submit—confirming the Legal Hold badge activates immediately.",
              "Now click **Lift Legal Hold** on the same object and verify the API returns HTTP 202 (`STORAGE_LEGAL_HOLD` approval pending) while the hold remains active.",
              "Switch to your Checker browser window (signed in as your Admin Checker account), open **Governance → Approvals** (`/approvals`), approve the `STORAGE_LEGAL_HOLD` request, and confirm the legal hold clears on `/system/object-storage`.",
            ],
            expectedOutcome:
              "Place Legal Hold activates immediately and protects the object from GC; Lift Legal Hold queues a 202 maker-checker request and clears the hold natively once approved by a distinct checker.",
          },
          {
            id: "act14-s02-c7",
            kind: "WORKER",
            label: "Confirm the Object Storage maintenance worker is active as a cluster singleton",
            detail:
              "Verify that `ObjectStorageMaintenanceWorker` holds its leader lease and ticks cleanly on **Operations → Jobs & Outbox**.",
            howTo: [
              "Navigate to **Operations → Jobs & Outbox** (`{{adminFront}}/system/jobs-outbox`) and open the **Runtime Workers** tab.",
              "Locate `ObjectStorageMaintenanceWorker` (and `KybScanWorker`) in the worker list.",
              "Check the active leader status, last tick timestamp, and error count.",
            ],
            expectedOutcome:
              "`ObjectStorageMaintenanceWorker` appears active under cluster leader election with recent healthy ticks and zero fatal errors.",
          },
        ],
        apis: [
          "GET /api/v1/system/object-storage/health",
          "GET /api/v1/system/object-storage/objects",
          "GET /api/v1/system/object-storage/quarantine",
          "GET /api/v1/system/object-storage/access-logs",
          "POST /api/v1/system/object-storage/jobs/gc",
          "POST /api/v1/system/object-storage/jobs/sweep",
          "POST /api/v1/system/object-storage/jobs/scrub",
          "POST /api/v1/system/object-storage/jobs/reconcile-locks",
          "POST /api/v1/system/object-storage/jobs/rewrap",
          "POST /api/v1/system/object-storage/jobs/av-scan",
          "POST /api/v1/system/object-storage/objects/:id/legal-hold",
          "DELETE /api/v1/system/object-storage/objects/:id/legal-hold",
        ],
        workers: ["ObjectStorageMaintenanceWorker", "KybScanWorker"],
        transcripts: [],
        safeguardCards: ["sg-place-legal-hold"],
        dataActionIds: [],
        rustParity: {
          status: "EXACT",
          note: "The Rust object storage daemon (`object-storage-daemon-rs` at `{{objectStorage}}`), `pgos2` plane-bound encryption framing, all 6 maintenance jobs, immediate Place Legal Hold, and maker-checker `STORAGE_LEGAL_HOLD` lift execution are all natively implemented.",
        },
      },
      {
        id: "act14-s03",
        actId: "act-14",
        sceneTitle: "Scene 14.3 — Autonomous 14-Check Platform Monitor & Core Storage Timers",
        title: "Platform Monitor Worker — All 14 Autonomous Checks & Self-Healing Operator Cases",
        narrative:
          "Inspect the 60-second leader-elected Platform Monitor worker as it runs all 14 autonomous infrastructure and money-path health checks (plus its meta self-failure check), observe how tripped conditions open exactly one deduplicated case on `/operator-cases` and automatically resolve once healthy again, and inspect the two in-process storage timers handling async request logging and replica read-lag routing.",
        portal: "admin-front",
        routePath: "/operator-cases",
        persona: "PLATFORM_SRE / OPERATIONS_ADMIN",
        requiredAuthorities: ["operator_case:read", "operator_case:write", "security:read"],
        estimatedMinutes: 13,
        beforeYouStart: [
          "Confirm your deployed Admin Portal (`{{adminFront}}`) is configured in UAT Studio's **Run Settings** and sign in using an Admin account provisioned for your target environment with `operator_case:read`, `operator_case:write`, and `security:read` authorities.",
          "Optional (non-production / staging environments only): run the Data Lab action **Backfill Operator Cases** (or run `cases backfill` via the deployed `core-rs` binary on `{{serverHost}}`) if you want curated showcase cases visible alongside live monitor cases.",
          "Keep two Admin Portal tabs open: **Operations → Operator Cases** (`{{adminFront}}/operator-cases`) and **Operations → Jobs & Outbox** (`{{adminFront}}/system/jobs-outbox`).",
        ],
        glossary: [
          {
            term: "Leader-Elected Singleton Worker",
            meaning:
              "A background worker guarded by a PostgreSQL advisory lock so that even when multiple `core-rs` replicas run in production, only one node executes the 60-second monitor tick at a time.",
          },
          {
            term: "Keyed Deduplicated Operator Case",
            meaning:
              "An incident ticket tagged with a deterministic key (like `platform.redis_unreachable` or `platform.outbox_age`) so repeated 60-second failures update the same ticket instead of flooding operators with duplicates.",
          },
          {
            term: "Meta Self-Failure Check",
            meaning:
              "A safety net (`platform.monitor_check_failed:<check_id>`) that opens an operator case if a health check itself throws exceptions 3 ticks in a row, while keeping the other 13 checks running.",
          },
          {
            term: "Dedicated Log Sink",
            meaning:
              "An in-process background timer (`DedicatedPostgresLogSink`) that flushes HTTP request/access logs in batches to the dedicated log database so logging never slows down payment requests.",
          },
          {
            term: "Replica Read-After-Write LSN Routing",
            meaning:
              "A read-pool timer (`PostgresReplicaReadStore`) that monitors read-replica replication lag and routes safe read queries to a replica only when its LSN is caught up with the caller's recent write.",
          },
        ],
        learning: {
          whyItExists:
            "Turns silent operational failures—stalled workers, lagging ledger checkpoints, clogged outboxes, expiring mTLS certificates, unreachable Redis, stuck UNKNOWN payment attempts, unscheduled refunds, or unhealthy daemons—into exactly one actionable, self-healing operator case.",
          underTheHood:
            "Every 60 seconds, the leader-elected `PlatformMonitorWorker` evaluates all 14 checks. Tripped checks open a single deduplicated case keyed by `platform.<check>[:<key>]`. As soon as the underlying condition clears on a later tick, the worker automatically resolves that case with a system event. If a check throws 3 consecutive errors, the worker isolates the failure and opens `platform.monitor_check_failed:<id>`. In parallel, the dedicated log sink batches access logs asynchronously and the replica read store tracks replica lag.",
          keyInvariants: [
            "All 14 check IDs are active: `worker_stale`, `checkpoint_stale`, `outbox_age`, `audit_outbox_age`, `background_job_age`, `kyb_scan_backlog`, `journal_default_rows`, `cert_expiry`, `redis_unreachable`, `stale_unknown`, `refund_unscheduled`, `communication`, `object_storage`, and `backup`.",
            "Repeated failing ticks never create duplicate operator cases for the same incident key.",
            "Restoring health automatically resolves the open keyed case; a future recurrence opens a fresh case.",
            "Three consecutive exceptions inside any single check raise `platform.monitor_check_failed:<id>` without halting the remaining 13 checks.",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/05-workers.md",
            "project-design/parts/01-core-back/06-storage-engine.md",
          ],
          academyRefs: ["track-platform-ops"],
          watchOutFor: [
            "Infrastructure probes (certificate expiry, Redis, backup daemon, communication transport, and object storage) are injected at boot, and communication readiness alerts also fan out `COMMUNICATION_ALERT` notices.",
            "Only replica-routed read endpoints emit `x-pg-served-by` response headers; read routes also validate UUID path parameters up front and return clean HTTP 400/404 errors instead of generic 500s.",
          ],
        },
        checks: [
          {
            id: "act14-s03-c1",
            kind: "WORKER",
            label: "Confirm Platform Monitor is running every 60s under leader election",
            detail:
              "Verify that `PlatformMonitorWorker` is registered, holds the cluster advisory lease, and completes 60-second ticks without errors.",
            howTo: [
              "Open **Operations → Jobs & Outbox** (`{{adminFront}}/system/jobs-outbox`) and click the **Runtime Workers** tab.",
              "Find `PlatformMonitorWorker` in the table and note its cadence (60s), leader status, and last tick timestamp.",
              "Wait 60 seconds and refresh to confirm the last tick timestamp advances cleanly.",
            ],
            expectedOutcome:
              "`PlatformMonitorWorker` shows active leader ownership, healthy 60-second tick progression, and normal tick latency.",
          },
          {
            id: "act14-s03-c2",
            kind: "INVARIANT",
            label: "Audit the 6 worker, checkpoint, and queue backlog checks",
            detail:
              "Verify that the 6 throughput and queue health checks (`worker_stale`, `checkpoint_stale`, `outbox_age`, `audit_outbox_age`, `background_job_age`, `kyb_scan_backlog`) evaluate cleanly.",
            howTo: [
              "Open **Operations → Operator Cases** (`{{adminFront}}/operator-cases`) and filter by source or key prefix `platform.`.",
              "Confirm none of `worker_stale`, `checkpoint_stale`, `outbox_age`, `audit_outbox_age`, `background_job_age`, or `kyb_scan_backlog` are spuriously firing on a healthy deployed environment.",
              "From your operator workstation / repo checkout, run the worker crate unit tests below to confirm the threshold-tripping logic for these 6 checks is verified automatically.",
            ],
            command:
              "cd backend-rs && cargo test -p pg-workers platform_monitor",
            expectedOutcome:
              "All 6 queue/worker checks remain green on a healthy stack and pass their automated threshold-tripping tests.",
          },
          {
            id: "act14-s03-c3",
            kind: "INVARIANT",
            label: "Audit the 5 storage, certificate, Redis, vault, and backup health checks",
            detail:
              "Verify that `journal_default_rows`, `cert_expiry`, `redis_unreachable`, `object_storage`, and `backup` evaluate accurately.",
            howTo: [
              "On `{{adminFront}}/operator-cases`, confirm none of those 5 infrastructure checks have open false-positive cases while the deployed environment is healthy.",
              "Cross-check `/system/backups` and `/system/object-storage` to confirm both mTLS daemons report healthy.",
              "Inspect the `pg-workers` monitor test output from Check 2 to verify failure detection for partition spillover, expiring certificates, unreachable Redis, and unhealthy daemons.",
            ],
            expectedOutcome:
              "All 5 infrastructure checks report healthy when services are up and produce actionable diagnostic findings when faulted.",
          },
          {
            id: "act14-s03-c4",
            kind: "INVARIANT",
            label: "Audit the 3 money-path and notification checks (stale UNKNOWN, unscheduled refunds, comms)",
            detail:
              "Verify that `stale_unknown`, `refund_unscheduled`, and `communication` catch stuck payment attempts, unscheduled approved refunds, and broken notification transports.",
            howTo: [
              "On `{{adminFront}}/operator-cases`, inspect any seeded or live cases tied to aged `UNKNOWN` payment attempts, unscheduled refunds, or notification transport health.",
              "If you ran Data Lab's **Backfill Operator Cases**, verify the showcased `UNKNOWN` / reconciliation cases appear with structured context and action buttons.",
              "Verify that the `pg-workers` platform monitor test suite covers `stale_unknown`, `refund_unscheduled`, and `communication` alerts.",
            ],
            expectedOutcome:
              "Stuck money-path states and misconfigured notification transports automatically surface as keyed operator cases.",
          },
          {
            id: "act14-s03-c5",
            kind: "ROUTE",
            label: "Verify deduplicated auto-open and automatic self-resolution on /operator-cases",
            detail:
              "Verify that a fault opens exactly one case per key (never duplicating on subsequent ticks) and auto-resolves as soon as health is restored.",
            howTo: [
              "On a non-production staging target, trigger a safe, reversible condition—for example, temporarily stop a secondary backup or object-storage `systemd` service on `{{serverHost}}` (or inspect an injected fault in the automated `platform_monitor` test from your operator workstation / repo checkout).",
              "Wait one 60-second monitor tick and refresh `{{adminFront}}/operator-cases` to confirm exactly ONE open case appears for that `platform.<check>` key.",
              "Wait a second 60-second tick to prove no duplicate case is created, then restart the `systemd` service on `{{serverHost}}` and wait one more tick.",
              "Refresh `/operator-cases` (including Resolved cases) and inspect the case timeline.",
            ],
            expectedOutcome:
              "Exactly one operator case opens for the fault key (zero duplicates across ticks), and once the service recovers the case automatically flips to `RESOLVED` with a system resolution event.",
          },
          {
            id: "act14-s03-c6",
            kind: "INVARIANT",
            label: "Verify meta self-failure isolation (platform.monitor_check_failed:<id>)",
            detail:
              "Verify that 3 consecutive exceptions inside one check open a meta operator case without crashing the monitor worker or starving the other 13 checks.",
            howTo: [
              "From your operator workstation / repo checkout, run the targeted Platform Monitor failure-isolation unit tests in `pg-workers`.",
              "Confirm the test exercises 3 consecutive probe errors and asserts that `platform.monitor_check_failed:<id>` is raised while other checks continue ticking.",
            ],
            command:
              "cd backend-rs && cargo test -p pg-workers monitor_check_failed",
            expectedOutcome:
              "After 3 consecutive exceptions, the broken check raises `platform.monitor_check_failed:<id>` while the remaining 13 checks keep executing on schedule.",
          },
          {
            id: "act14-s03-c7",
            kind: "WORKER",
            label: "Verify async request log batching and replica read-routing headers",
            detail:
              "Verify that the in-process log sink flushes logs asynchronously without blocking HTTP traffic and that replica-safe read routes use the replica-aware read pool.",
            howTo: [
              "Open `{{adminFront}}/merchants` (sidebar: **Onboarding → Merchants**) with DevTools → **Network** open.",
              "Inspect the response headers on `GET /api/v1/merchants` for replica-routing metadata (`x-pg-served-by` when a read replica is configured, or primary fallback when running single-node).",
              "Test sending a malformed UUID to a read endpoint (e.g., `/api/v1/merchants/not-a-uuid`) to confirm it returns a clean typed 400/404 rather than a generic 500.",
            ],
            expectedOutcome:
              "Read requests complete briskly without waiting on log flushes, respect replica lag / primary fallback cleanly, and return typed 400/404 responses on malformed UUIDs.",
          },
        ],
        apis: [
          "GET /api/v1/operator-cases",
          "GET /api/v1/system/jobs-outbox",
          "GET /api/v1/merchants",
        ],
        workers: [
          "PlatformMonitorWorker",
          "DedicatedPostgresLogSink",
          "PostgresReplicaReadStore",
        ],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-seed-case-showcase"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "All 14 Platform Monitor checks and the meta self-failure guard run natively in `pg-workers` with injected infrastructure probes. Accepted note DEV-076: read endpoints validate malformed UUID path parameters up front (returning typed 400/404 instead of an untyped 500) and route replica-safe reads through the replica-aware read pool.",
          deviationIds: ["DEV-076"],
        },
      },
      {
        id: "act14-s04",
        actId: "act-14",
        sceneTitle: "Scene 14.4 — Multi-Year Synthetic History & Production Kill-Switch Gate",
        title: "Multi-Year Synthetic Seeder & 5-Layer Production Safety Gate",
        narrative:
          "Audit the 5-layer production safety gate protecting the synthetic data seeder, run the deterministic `COMPACT` multi-year profile (65 merchants, 15,000 payment attempts across 3.5 years of Libyan market seasonality), verify all 50 writable database tables load cleanly across 78 foreign-key edges, read the post-seed audit proving 0 violations and exact `0.0000` ledger drift, and confirm re-running with the same seed key skips cleanly via the completion marker.",
        portal: "cli-backend",
        routePath: "backend-rs/bins/core-rs/src/synthetic_seed",
        persona: "PLATFORM_SRE / QA_LEAD (Staging Operator CLI)",
        requiredAuthorities: ["CLI_LOCAL_OPERATOR"],
        estimatedMinutes: 12,
        beforeYouStart: [
          "Confirm your non-production staging target is configured in UAT Studio's **Run Settings** and that PostgreSQL 18 (`{{postgresHost}}:{{postgresPort}}`), Fake Rails (`{{fakeRailsApi}}`), and the Object Storage Vault (`{{objectStorage}}`) are reachable.",
          "Open a terminal on your operator workstation / repo checkout (or SSH into `{{serverHost}}` to invoke the deployed `core-rs` binary discovered via `systemd`).",
          "Double-check your `DATABASE_URL` points strictly to your non-production / staging PostgreSQL database at `{{postgresHost}}:{{postgresPort}}` (NEVER a production database).",
        ],
        glossary: [
          {
            term: "5-Layer Production Safety Gate",
            meaning:
              "Five mandatory environment and live-handshake checks that abort the synthetic seeder before writing a single row if any production-safety flag is missing or any configured gateway URL points outside the allowed test hosts.",
          },
          {
            term: "Seeder Profiles (COMPACT / STANDARD / STRESS)",
            meaning:
              "Deterministic dataset sizes: COMPACT (65 merchants / 15k attempts / 3.5y), STANDARD (250 / 120k / 3.5y), and STRESS (1,200 / 500k / 4.0y).",
          },
          {
            term: "Topological FK Ordering",
            meaning:
              "Writing 50 database tables in strict parent-before-child dependency order across 78 foreign-key relationships (including monthly ledger partitions and circular dispute/adjustment links) with zero constraint errors.",
          },
          {
            term: "Post-Seed Audit (0.0000 Drift)",
            meaning:
              "An automatic SQL audit executed immediately after seeding that verifies 0 invariant violations, maker ≠ checker on every approval, and exact `0.0000` double-entry ledger balance across 19 audited tables.",
          },
          {
            term: "Idempotent Completion Marker",
            meaning:
              "A stamp saved in `platform_settings` keyed by `SYNTHETIC_SEED_KEY` so accidentally re-running the same seed key exits cleanly instead of duplicating years of data.",
          },
        ],
        learning: {
          whyItExists:
            "Produces 3.5–4 years of realistic Libyan payment-gateway history (Ramadan peaks, Eid troughs, Friday prayer windows, salary-day surges, disputes, AML holds, reconciliation sweeps, and encrypted Vault files) for realistic testing and benchmarking while guaranteeing the seeder can never run against production.",
          underTheHood:
            "Before generating any data, the 5-layer safety gate validates test-server flags, allowed Fake Rails hosts, and a live 10-second handshake with Fake Rails. Nine chronological generators then build 56 in-memory collections (50 persisted in topological FK order across 78 edges), sync synthetic transactions to Fake Rails, upload encrypted KYB/statement blobs to the plane-scoped `pgos2` Vault, run a real-SQL post-seed audit checking 0.0000 drift, and record the completion marker in `platform_settings`.",
          keyInvariants: [
            "All 5 safety gate checks must pass on a non-production testing server: `TESTING_SERVER=true` (`deployment.testing_server`, carrying a valid signed deploy attestation), `FAKE_RAILS_ENABLED=true`, `FAKE_RAILS_ALLOWED_HOSTS` covering every gateway base URL, a `DATABASE_URL` whose `system_execution_plane` row allows emulated providers (`allow_fake_rails=true`), and a live seeder handshake. Production refuses the testing-server designation; `IS_TEST_SERVER` and `FAKE_RAILS_ALLOW_IN_PRODUCTION` are deprecated/ignored.",
            "Dataset volumes scale deterministically by profile: COMPACT (65 merchants / 15k attempts), STANDARD (250 / 120k), and STRESS (1,200 / 500k).",
            "Post-seed audit proves 0 database or invariant violations and exact `0.0000` ledger drift across all 19 audited tables.",
            "Re-running with the same `SYNTHETIC_SEED_KEY` detects the `platform_settings` completion marker and skips cleanly without duplicating rows.",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/10-synthetic-seeder.md",
          ],
          academyRefs: ["track-platform-ops"],
          watchOutFor: [
            "The 5-layer safety gate inspects test flags and gateway host allow-lists rather than the PostgreSQL hostname itself—always verify your `DATABASE_URL` before running.",
            "Bulk inserts span 50 tables outside a single giant transaction; always use a clean test database or a fresh `SYNTHETIC_SEED_KEY`.",
          ],
        },
        checks: [
          {
            id: "act14-s04-c1",
            kind: "INVARIANT",
            label: "Prove all 5 layers of the Production Safety Gate fail closed",
            detail:
              "Verify that missing or misconfigured safety flags abort the seeder immediately with a typed error before writing a single database row.",
            howTo: [
              "From your operator workstation / repo checkout (with `DATABASE_URL` pointed at `{{postgresHost}}:{{postgresPort}}`), run the synthetic seeder with `TESTING_SERVER=false` using the command below.",
              "Observe the immediate typed rejection (`SEEDER_BLOCKED_NOT_TEST_SERVER`) before any database writes occur.",
              "Optionally repeat with `FAKE_RAILS_ENABLED=false` (expect `SEEDER_BLOCKED_FAKE_RAILS_DISABLED`) or run the safety-gate unit tests via `cargo test -p core-rs synthetic_seed`; `IS_TEST_SERVER` and `FAKE_RAILS_ALLOW_IN_PRODUCTION` are deprecated/ignored (use `deployment.testing_server`/`TESTING_SERVER`).",
            ],
            command:
              "cd backend-rs && TESTING_SERVER=false SYNTHETIC_SEED_PROFILE=COMPACT cargo run -p core-rs -- seed synthetic",
            expectedOutcome:
              "Each violated safety layer aborts immediately with its typed `SEEDER_BLOCKED_*` error code and writes zero rows to PostgreSQL.",
          },
          {
            id: "act14-s04-c2",
            kind: "API",
            label: "Run the COMPACT multi-year synthetic seeder profile",
            detail:
              "Execute the COMPACT profile (65 merchants, 8,500 payment links, 15,000 payment attempts over 3.5 years) via CLI or Data Lab.",
            howTo: [
              "From your operator workstation / repo checkout (with `DATABASE_URL` targeting your staging PostgreSQL at `{{postgresHost}}:{{postgresPort}}`, or by triggering **Run Multi-Year Synthetic Seeder (COMPACT)** in UAT Studio's Data Lab), run the COMPACT synthetic seeder command below.",
              "Ensure Sandbox emulated providers are provisioned first if starting from a brand-new database (`core-rs seed sandbox-providers`, Sandbox database only) and run the seeder against an attested non-production testing server.",
              "Watch the progress log step through all 9 chronological generators (`01_adminAndStaff` through `09_operatorCases`), Fake Rails sync, and encrypted Vault uploads.",
            ],
            command:
              "cd backend-rs && SYNTHETIC_SEED_PROFILE=COMPACT SYNTHETIC_SEED_KEY=uat-studio-compact-v1 cargo run -p core-rs -- seed synthetic",
            expectedOutcome:
              "All 9 chronological generators complete cleanly, syncing synthetic payment attempts to Fake Rails and uploading encrypted KYB and bank statement files to the Vault.",
          },
          {
            id: "act14-s04-c3",
            kind: "INVARIANT",
            label: "Verify topological FK write order across all 50 tables and 78 edges",
            detail:
              "Confirm the bulk writer commits all 50 writable collections—including monthly `journal_lines` partitions and dispute/adjustment links—with zero constraint errors.",
            howTo: [
              "Review the bulk-write summary lines printed at the end of the COMPACT seeder run from Check 2.",
              "Confirm every one of the 50 writable tables reports inserted row counts with zero PostgreSQL foreign-key (`23503`) or check-constraint (`23514`) errors.",
            ],
            expectedOutcome:
              "All 50 collections across 78 foreign-key edges commit cleanly with zero constraint violations.",
          },
          {
            id: "act14-s04-c4",
            kind: "INVARIANT",
            label: "Inspect the Post-Seed Audit output (0 violations and exact 0.0000 drift)",
            detail:
              "Verify that the automatic real-SQL post-seed audit confirms zero invariant violations and exact 4-decimal ledger balance.",
            howTo: [
              "Read the final **Post-Seed Audit** section printed by the seeder run from Check 2.",
              "Confirm it reports `0` invariant violations, `0` database violations, maker ≠ checker on all seeded approvals, and exact `0.0000` double-entry ledger drift.",
              "Optionally open **Finance → Ledger Audit & Invariant** (`{{adminFront}}/invariant`) in the Admin Portal to confirm the UI also shows `0.0000` drift.",
            ],
            expectedOutcome:
              "Post-seed audit reports 0 invariant violations, 0 DB violations, 100% maker ≠ checker compliance, and exact `0.0000` ledger drift across all 19 audited tables.",
          },
          {
            id: "act14-s04-c5",
            kind: "INVARIANT",
            label: "Verify COMPACT/STANDARD/STRESS profiles and Africa/Tripoli market seasonality",
            detail:
              "Verify that generated transaction timestamps accurately reflect Libyan seasonality (Ramadan peaks, Eid troughs, Friday prayer dip, and salary-day spikes).",
            howTo: [
              "Open the Admin Portal at `{{adminFront}}/reports/catalog` or **Finance → Profitability** and inspect the multi-year transaction volume trend.",
              "Or, from your operator workstation / repo checkout, run the seeder unit tests below covering profile definitions (`COMPACT`, `STANDARD`, `STRESS`) and Tripoli seasonality curves (Ramadan 1.8x, Eid 0.55x, Friday 11:30–14:30 Tripoli window, salary spikes 1.35x).",
            ],
            command:
              "cd backend-rs && cargo test -p core-rs synthetic_seed",
            expectedOutcome:
              "Profile volume targets and Africa/Tripoli business-hour/seasonal curves pass verification and appear realistically across multi-year charts.",
          },
          {
            id: "act14-s04-c6",
            kind: "INVARIANT",
            label: "Confirm idempotent skip via the platform_settings completion marker",
            detail:
              "Verify that running the seeder a second time with the exact same `SYNTHETIC_SEED_KEY` skips cleanly without duplicating any rows.",
            howTo: [
              "From your operator workstation / repo checkout, re-run the exact same COMPACT seeder command with the same `SYNTHETIC_SEED_KEY=uat-studio-compact-v1`.",
              "Observe the startup output detecting the completion marker in `platform_settings`.",
            ],
            command:
              "cd backend-rs && SYNTHETIC_SEED_PROFILE=COMPACT SYNTHETIC_SEED_KEY=uat-studio-compact-v1 cargo run -p core-rs -- seed synthetic",
            expectedOutcome:
              "The second invocation detects the completion marker in `platform_settings` and exits 0 immediately without inserting duplicate records.",
          },
        ],
        apis: [
          "POST /portal-api/internal/seeder-handshake",
          "POST /portal-api/internal/seeder-sync",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-seed-synthetic-compact", "cli-seed-sandbox-providers"],
        rustParity: {
          status: "EXACT",
          note: "`core-rs seed synthetic` natively runs all 5 safety-gate checks, all 9 chronological generators across 56 collections, Vault/Fake Rails/KYB/statement enrichment, and the real-SQL post-seed audit with 0.0000 drift.",
        },
      },
    ],
  },
  {
    id: "act-15",
    number: 15,
    title: "Mastery & Certification — Interactive Guide v2, Employee Academy, Merchant Guide & Offline Companion",
    subtitle:
      "148 interactive articles, 5 exact-decimal browser simulators, 18 browser-graded labs, server-graded certification exams, public certificate verification, and offline Android companion parity",
    chapterTag: "Chapter XV · Knowledge & Certification",
    storyPrologue:
      "Institutional payment operations break down when staff rely on tribal folklore instead of exact state machines, accounting equations, and compliance rules. In this act you explore the 15-book Admin Interactive Guide v2 and all 5 client-side decimal simulators, complete lessons, interactive labs, and a server-graded certification exam in the Employee Academy, verify and revoke certificates across the public verifier and Security Admin team console, and validate both the Merchant Developer Guide and the offline Android Companion bundle.",
    storyEpilogue:
      "You have validated the entire training and certification ecosystem across the Admin, Merchant, and Checkout portals plus the offline Android Companion—including optimistic-concurrency progress syncing, zero official exam-bank leakage into offline bundles, and instant public certificate revocation.",
    personas: [
      "STAFF_LEARNER (Admin Guide & Academy Candidate)",
      "SECURITY_ADMIN (Academy Team Governance & Revocation)",
      "PUBLIC_VERIFIER (Unauthenticated Certificate Verifier)",
      "MERCHANT_DEVELOPER (Merchant Guide & API Studio)",
    ],
    estimatedMinutes: 50,
    steps: [
      {
        id: "act15-s01",
        actId: "act-15",
        sceneTitle: "Scene 15.1 — Admin Interactive Guide v2 & All 5 Exact-Decimal Simulators",
        title: "Admin Interactive Guide v2 & All 5 Exact-Decimal Browser Simulators",
        narrative:
          "Tour Admin Interactive Guide v2 across its 15 books, 148 articles with inline glossary popovers and read-state syncing, 173 searchable glossary terms, 36 operational playbooks, 27 safeguard cards (123 checklist items), 140 edge cases (categories A–I), and run hands-on scenarios inside all 5 browser-side `decimal.js` simulators.",
        portal: "admin-front",
        routePath: "/guide",
        persona: "STAFF_LEARNER (Any Authenticated Admin Staff)",
        requiredAuthorities: [],
        estimatedMinutes: 12,
        beforeYouStart: [
          "Confirm the deployed Admin Portal (`{{adminFront}}`) is configured in UAT Studio's **Run Settings** and sign in using an Admin staff account provisioned for your target environment.",
          "In the left sidebar under **Learning**, click **Interactive Guide** (`/guide`).",
        ],
        glossary: [
          {
            term: "Interactive Guide v2",
            meaning:
              "The versioned, searchable operational handbook embedded directly inside the Admin Portal (15 books, 148 articles, 173 glossary terms, 36 playbooks, 27 safeguard cards, and 140 edge cases).",
          },
          {
            term: "Safeguard Card",
            meaning:
              "A pre-action operational checklist (e.g., `sg-trigger-backup`, `sg-place-legal-hold`) embedded in high-risk admin dialogs to prevent irreversible mistakes.",
          },
          {
            term: "Operational Playbook",
            meaning:
              "A step-by-step incident response or decision-tree guide telling operators which screens, authorities, and recovery actions to use in real operational scenarios.",
          },
          {
            term: "Arbitrary-Precision Decimal Math (`decimal.js`)",
            meaning:
              "Exact base-10 arithmetic used in all browser simulators so LYD calculations match the backend's 4-decimal `NUMERIC(18,4)` ledger with zero floating-point rounding drift.",
          },
          {
            term: "Point-of-No-Return State",
            meaning:
              "The moment a payment attempt leaves local processing and hits an external payment rail, after which the gateway cannot safely cancel it locally without confirming the rail's final outcome.",
          },
        ],
        learning: {
          whyItExists:
            "Embeds canonical, versioned domain documentation, pre-action safeguard checklists, and interactive math/crypto/state-machine sandboxes right where operators work.",
          underTheHood:
            "Compiled content JSON drives the entire 15-book corpus inside the Admin Portal. All 5 interactive tools on `/guide/tools` execute locally in the browser using `decimal.js` to mirror the exact transform, cryptographic signing, double-entry ledger, route-visibility, and payment-attempt state rules of `core-rs`.",
          keyInvariants: [
            "Compiled corpus counts match exactly: 15 books, 148 articles, 173 glossary terms, 36 playbooks, 27 safeguard cards (123 checks), and 140 edge cases.",
            "Every money calculation in the Ledger and Transform simulators uses exact decimal math (`decimal.js`), never JavaScript floating-point numbers.",
            "Marking an article read syncs cleanly to backend user progress without blocking navigation.",
          ],
          guideRefs: [
            "/guide",
            "/guide/tools",
            "/guide/cards",
            "/guide/edge-cases",
          ],
          academyRefs: ["track-foundations"],
        },
        checks: [
          {
            id: "act15-s01-c1",
            kind: "ROUTE",
            label: "Browse the 15 books and 148 articles with inline glossary popovers and read-sync",
            detail:
              "Verify that the Interactive Guide home, book views, and article pages render cleanly, show inline glossary popovers, and persist read completion.",
            howTo: [
              "Open `{{adminFront}}/guide` (sidebar: **Learning → Interactive Guide**) and count the 14 listed books.",
              "Click into any book (`/guide/book/:bookId`) and open an article (`/guide/a/:articleId`).",
              "Hover or click an underlined glossary term inside the article body to confirm the inline definition popover opens.",
              "Mark the article as read (or scroll to completion), refresh the page, and confirm the read checkmark persists.",
            ],
            expectedOutcome:
              "All 15 books and sampled articles render cleanly with working inline glossary popovers and persisted read-state checkmarks.",
          },
          {
            id: "act15-s01-c2",
            kind: "ROUTE",
            label: "Search and deep-link across all 173 glossary terms on /guide/glossary",
            detail:
              "Verify instant filtering across the 173-term glossary and direct deep-linking to individual definitions.",
            howTo: [
              "Navigate to `{{adminFront}}/guide/glossary` from the Guide navigation bar.",
              "Confirm 173 glossary terms are indexed, then type a search keyword (such as `idempotency` or `maker`) and filter by category.",
              "Click a term's permalink (`/guide/glossary/:slug`) and reload that URL directly.",
            ],
            expectedOutcome:
              "All 173 glossary terms filter instantaneously and direct `/guide/glossary/:slug` links scroll to and highlight the exact definition.",
          },
          {
            id: "act15-s01-c3",
            kind: "ROUTE",
            label: "Inspect the 36 operational playbooks on /guide/playbook",
            detail:
              "Verify that all 32 situation playbooks display decision steps, required staff permissions, and deep links to portal screens.",
            howTo: [
              "Navigate to `{{adminFront}}/guide/playbook`.",
              "Confirm 36 operational playbooks are listed and open at least two (e.g., an incident or reconciliation playbook).",
              "Verify each playbook shows clear step-by-step actions, required authorities, and clickable portal route links.",
            ],
            expectedOutcome:
              "All 36 operational playbooks render cleanly with actionable decision trees, required authority badges, and working links to portal pages.",
          },
          {
            id: "act15-s01-c4",
            kind: "ROUTE",
            label: "Audit all 27 Safeguard Cards (123 checklist items) on /guide/cards",
            detail:
              "Verify that all 25 pre-action safeguard cards render with their severity badges and individual checklist items.",
            howTo: [
              "Navigate to `{{adminFront}}/guide/cards`.",
              "Confirm 27 safeguard cards are displayed (spanning from `sg-approve-request` through `sg-place-legal-hold`, totaling 123 checks).",
              "Open two cards (such as `sg-trigger-backup` and `sg-place-legal-hold`) and inspect their severity badges and checklist copy.",
            ],
            expectedOutcome:
              "All 27 safeguard cards and their 123 checklist items render cleanly with severity indicators and clear operational context.",
          },
          {
            id: "act15-s01-c5",
            kind: "ROUTE",
            label: "Filter all 140 documented edge cases (categories A–I) on /guide/edge-cases",
            detail:
              "Verify that the edge-case encyclopedia filters cleanly across all 9 categories (concurrency, ledger, AML, webhooks, expiry, and more).",
            howTo: [
              "Navigate to `{{adminFront}}/guide/edge-cases`.",
              "Confirm 140 edge cases are cataloged.",
              "Click through category filters A through I and open an entry to inspect its invariant explanation and expected failure handling.",
            ],
            expectedOutcome:
              "All 140 edge cases filter cleanly by category A–I and show exact system invariants and failure behaviors.",
          },
          {
            id: "act15-s01-c6",
            kind: "UI_BUTTON",
            label: "Test the Transform Sandbox and Crypto Lab simulators on /guide/tools",
            detail:
              "Verify that the Transform Sandbox evaluates exact decimal/string/date chains and the Crypto Lab produces deterministic HMAC and SHA-256 signatures.",
            howTo: [
              "Navigate to `{{adminFront}}/guide/tools`.",
              "Open the **Transform Sandbox** tool, enter a decimal amount (such as `125.755`) and apply a transform chain (e.g., decimal scaling/rounding or string/date formatting), then inspect the exact output.",
              "Open the **Crypto Lab** tool, enter a sample payload and signing secret, and compute the canonical HMAC-SHA256 / SHA-256 digest.",
            ],
            expectedOutcome:
              "The Transform Sandbox computes exact base-10 decimal outputs with zero floating-point drift, and the Crypto Lab emits deterministic signatures matching backend rules.",
          },
          {
            id: "act15-s01-c7",
            kind: "UI_BUTTON",
            label: "Test the Ledger Explorer, Visible Rails Explainer, and Attempt State Explorer",
            detail:
              "Verify the remaining three browser simulators: double-entry balancing, checkout route filtering explanations, and payment-attempt state transitions.",
            howTo: [
              "On `{{adminFront}}/guide/tools`, open the **Ledger Explorer** and simulate a payment posting—confirm Debits equal Credits to 4 decimal places (`0.0000` drift).",
              "Open the **Visible Rails Explainer**, toggle route health, limits, or canary weights, and confirm it explains exactly why each rail is shown or hidden at checkout.",
              "Open the **Attempt State Explorer** and test both legal and illegal state transitions, including the point-of-no-return boundary.",
            ],
            expectedOutcome:
              "Ledger Explorer enforces exact 4-decimal DR == CR balance, Visible Rails Explainer clearly states exclusion reasons, and Attempt State Explorer accurately distinguishes valid vs illegal state transitions.",
          },
        ],
        apis: [
          "GET /api/v1/academy/progress",
          "PUT /api/v1/academy/progress",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: [],
        rustParity: {
          status: "EXACT",
          note: "Guide content is compiled client-side JSON and user read-progress sync routes are natively implemented in `core-rs`.",
        },
      },
      {
        id: "act15-s02",
        actId: "act-15",
        sceneTitle: "Scene 15.2 — Employee Academy: Lessons, 16 Labs & Server-Graded Exams",
        title: "Employee Academy — Tracks, Lessons, 16 Browser-Graded Labs & Server-Graded Exams",
        narrative:
          "Work through the Employee Academy's 8 tracks, 12 modules, 58 lessons (116 knowledge checks), and 18 interactive browser-graded labs (104 tasks across 6 task kinds), verify optimistic concurrency (`baseRev`) on progress saves, complete a server-graded certification exam (checking eligibility, 3 integrity acknowledgements, countdown timer, 80% pass threshold, 0 critical questions missed, and 30-minute fail cooldown), and inspect the 13 guided live staging drills on `/academy/help`.",
        portal: "admin-front",
        routePath: "/academy",
        persona: "STAFF_LEARNER (Any Authenticated Admin Staff)",
        requiredAuthorities: [],
        estimatedMinutes: 16,
        beforeYouStart: [
          "Confirm the deployed Admin Portal (`{{adminFront}}`) is configured in UAT Studio's **Run Settings** and sign in using an Admin staff account provisioned for your target environment.",
          "If you want to start from a clean 0% learner state (or clear a 30-minute exam cooldown during testing on a non-production environment), run the Data Lab action **Scoped Reset: Academy Progress, Exams & Certificates**.",
          "In the left sidebar under **Learning**, click **Employee Academy** (`/academy`).",
        ],
        glossary: [
          {
            term: "Optimistic Concurrency (`baseRev`)",
            meaning:
              "A revision number sent when saving Academy progress (`PUT /api/v1/academy/progress`). If another browser tab already incremented the revision, the server rejects the stale write with HTTP 409 so progress is never overwritten.",
          },
          {
            term: "Browser-Graded Interactive Lab",
            meaning:
              "Hands-on exercises (18 labs, 104 tasks across 6 interactive formats) graded instantaneously in the browser against deterministic vectors (`lab-vectors.json`).",
          },
          {
            term: "Server-Graded Certification Exam",
            meaning:
              "A timed assessment drawn from a server-only 242-question bank (49 marked critical). Answer keys never leave `core-rs`.",
          },
          {
            term: "Critical Question Zero-Miss Rule",
            meaning:
              "Passing a certification exam requires BOTH an overall score of at least 80% AND zero missed critical safety questions (such as maker-checker, tipping-off prohibition, or ledger immutability).",
          },
          {
            term: "Exam Cooldown",
            meaning:
              "A mandatory 30-minute waiting period enforced server-side after a failed exam attempt before the candidate can start a retry.",
          },
        ],
        learning: {
          whyItExists:
            "Certifies operations, finance, compliance, and security staff before granting sensitive production permissions, guaranteeing critical safety rules are never misunderstood.",
          underTheHood:
            "Learner progress syncs via `GET/PUT /api/v1/academy/progress` with optimistic locking (`baseRev` mismatch returns HTTP 409). Labs grade 104 tasks deterministically on the client against `lab-vectors.json`. Certification exams pull randomized questions from a server-only 242-question pool (`core-rs`), enforce a live server timer, grade strictly on the server (requiring >= 80% and 0 critical missed), impose a 30-minute cooldown on failure, and issue a signed certificate badge on pass.",
          keyInvariants: [
            "Catalog totals match exactly: 8 tracks, 12 modules, 58 lessons (116 checks), 18 labs (104 tasks across 6 kinds), 8 exams, and 13 live staging drills.",
            "`PUT /api/v1/academy/progress` rejects stale `baseRev` values with HTTP 409 so concurrent tabs cannot clobber each other.",
            "The 242-question official exam bank and its answer keys never leave `core-rs`.",
            "Passing requires score >= 80% AND `criticalMissed === 0`; any failure enforces a 30-minute retry cooldown.",
          ],
          guideRefs: [
            "/academy",
            "/academy/help",
          ],
          academyRefs: [
            "track-foundations",
            "track-finance-ops",
            "track-aml-compliance",
            "track-security-admin",
          ],
        },
        checks: [
          {
            id: "act15-s02-c1",
            kind: "ROUTE",
            label: "Navigate the 8 tracks, 12 modules, and 58 lessons with embedded checks",
            detail:
              "Verify that the full Academy curriculum hierarchy loads cleanly and updates completion percentages as you answer lesson checks.",
            howTo: [
              "Open `{{adminFront}}/academy` (sidebar: **Learning → Employee Academy**) and click **Tracks** (`/academy/tracks`).",
              "Verify all 8 tracks are listed, open a track (`/academy/track/:trackId`), open a module (`/academy/module/:moduleId`), and open a lesson (`/academy/lesson/:lessonId`).",
              "Answer the embedded knowledge checks at the bottom of the lesson and confirm the track completion percentage updates.",
            ],
            expectedOutcome:
              "All 8 tracks, 12 modules, 58 lessons, and 116 embedded checks load cleanly with accurate live completion progress.",
          },
          {
            id: "act15-s02-c2",
            kind: "UI_BUTTON",
            label: "Complete interactive browser-graded labs across the 6 task kinds",
            detail:
              "Verify that opening labs under `/academy/lab/:labId` grades tasks deterministically in the browser and records completion.",
            howTo: [
              "From a track or module page, open representative interactive labs (`/academy/lab/:labId`) from the 16-lab / 92-task catalog.",
              "Submit both an intentionally wrong answer (to verify helpful feedback) and the correct answer across representative task kinds.",
              "Confirm the lab marks itself completed and updates your progress bar.",
            ],
            expectedOutcome:
              "Each lab grades instantaneously against deterministic vectors, shows clear per-task feedback, and persists completion to your Academy profile.",
          },
          {
            id: "act15-s02-c3",
            kind: "API",
            label: "Verify optimistic concurrency (baseRev) on Academy progress saves",
            detail:
              "Verify that saving progress with the latest `baseRev` increments the revision while submitting a stale `baseRev` fails closed with HTTP 409.",
            howTo: [
              "Complete a lesson check with DevTools → **Network** open and inspect `PUT /api/v1/academy/progress`—note the `baseRev` sent and the incremented `rev` returned.",
              "Open a second tab to `/academy`, complete a check in Tab 1 (advancing `rev`), or replay the earlier `PUT /api/v1/academy/progress` payload with the old `baseRev` via DevTools / `curl`.",
              "Inspect the HTTP status returned for the stale `baseRev` write.",
            ],
            expectedOutcome:
              "A matching `baseRev` updates cleanly and returns `rev + 1`; a stale `baseRev` is rejected with HTTP 409 Conflict so two tabs never silently overwrite each other.",
          },
          {
            id: "act15-s02-c4",
            kind: "DIALOG",
            label: "Check exam eligibility and require all 3 integrity acknowledgements",
            detail:
              "Verify that the Start Exam button stays disabled until prerequisites are satisfied AND all three academic integrity checkboxes are ticked.",
            howTo: [
              "Open a certification exam page (`/academy/exam/:examId`) for a track whose prerequisite lessons/labs you completed (or check an ineligible track first to verify the prerequisite lock message).",
              "Confirm `GET /api/v1/academy/exams/:examId/eligibility` reports your prerequisite status.",
              "Check only 2 of the 3 integrity acknowledgement boxes and confirm **Start Exam** remains disabled; then check the 3rd box.",
            ],
            expectedOutcome:
              "The **Start Exam** button unlocks only when eligibility is true AND all 3 integrity acknowledgements are checked.",
          },
          {
            id: "act15-s02-c5",
            kind: "API",
            label: "Complete a timed server-graded exam (80% pass, 0 critical missed, 30m cooldown)",
            detail:
              "Verify server-side exam delivery, countdown timer, strict critical-question zero-miss grading, 30-minute fail cooldown, and certificate issuance on pass.",
            howTo: [
              "Click **Start Exam** (`POST /api/v1/academy/exams/:examId/start`) and verify the server delivers a randomized question set with a live countdown timer (and zero answer keys in the Network response).",
              "To test the failure rule and 30-minute cooldown, submit an intentionally failing attempt on a practice/secondary track and confirm `POST .../submit` records failure and locks retries for 30 minutes (use Data Lab **Scoped Reset: Academy Progress, Exams & Certificates** if you want to clear cooldown immediately).",
              "Complete an exam with >= 80% score and 0 critical questions missed and submit.",
            ],
            expectedOutcome:
              "Missing even one critical question fails the attempt regardless of overall score and starts a 30-minute cooldown; scoring >= 80% with 0 critical missed issues a formal certificate badge.",
          },
          {
            id: "act15-s02-c6",
            kind: "ROUTE",
            label: "Inspect all 13 guided live staging drills on /academy/help",
            detail:
              "Verify that the Academy Help & Drills page renders all 11 hands-on staging practice drills.",
            howTo: [
              "Navigate to `{{adminFront}}/academy/help`.",
              "Scroll through the catalog of 13 live staging drills and expand at least two drills.",
            ],
            expectedOutcome:
              "All 13 live staging drills load cleanly with clear staging prerequisites, step-by-step instructions, and verification checklists.",
          },
        ],
        apis: [
          "GET /api/v1/academy/progress",
          "PUT /api/v1/academy/progress",
          "GET /api/v1/academy/exams/:examId/eligibility",
          "POST /api/v1/academy/exams/:examId/start",
          "POST /api/v1/academy/exams/:examId/submit",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["pg-reset-academy-progress"],
        rustParity: {
          status: "EXACT",
          note: "`pg-domain-academy` and `core-rs` implement exact `baseRev` optimistic concurrency, exam eligibility, server-only question delivery, 80% / 0-critical grading, and 30-minute cooldown enforcement.",
        },
      },
      {
        id: "act15-s03",
        actId: "act-15",
        sceneTitle: "Scene 15.3 — Public Certificate Verification & Team Governance",
        title: "Public Certificate Verification & Security Admin Team Governance",
        narrative:
          "Inspect an earned printable certificate on `/academy/certificate/:badgeId`, verify its opaque `publicId` anonymously on the Checkout Portal (`{{checkoutFront}}/verify/certificate/:publicId`) with zero authentication or staff PII exposure, then open the Security Admin Team Governance console (`/academy/team`) to export the team compliance roster and revoke a certificate—confirming an instant flip from `valid` to `revoked` on the public verifier.",
        portal: "admin-front",
        routePath: "/academy/team",
        persona: "SECURITY_ADMIN + Unauthenticated Public Verifier",
        requiredAuthorities: ["security:read", "security:write"],
        estimatedMinutes: 10,
        beforeYouStart: [
          "Confirm both the Admin Portal (`{{adminFront}}`) and Checkout Portal (`{{checkoutFront}}`) are configured in UAT Studio's **Run Settings** and reachable.",
          "Have at least one earned certification badge from Scene 15.2 (note its `badgeId` and opaque `publicId`).",
          "Sign in to the Admin Portal (`{{adminFront}}`) using a Security Admin account provisioned for your target environment, and keep a separate logged-out Incognito window ready for anonymous public verification.",
        ],
        glossary: [
          {
            term: "Opaque Public Certificate ID (`publicId`)",
            meaning:
              "A random, non-guessable token printed on a staff certificate so external auditors or banks can verify validity without ever learning internal database IDs.",
          },
          {
            term: "Public Certificate Verifier",
            meaning:
              "An unauthenticated page hosted on the Checkout Portal (`{{checkoutFront}}/verify/certificate/:publicId`) that returns only certificate status (`valid`, `expired`, or `revoked`), holder name, track title, and issue/expiry dates.",
          },
          {
            term: "Team Governance Console (`/academy/team`)",
            meaning:
              "A Security Admin-only dashboard showing every staff member's training progress, exam pass status, certificate expiry dates, roster export, and instant revocation controls.",
          },
          {
            term: "Immediate Certificate Revocation",
            meaning:
              "A Security Admin action that invalidates a certificate on the spot with a mandatory reason, immediately flipping the public verifier to `revoked` and writing an immutable audit log entry.",
          },
          {
            term: "Zero-PII Public Response",
            meaning:
              "The privacy guarantee that the public verification API never exposes internal staff emails, user IDs, phone numbers, or role assignments.",
          },
        ],
        learning: {
          whyItExists:
            "Allows regulators, auditors, and partner banks to confirm staff certifications through a public verification link with zero internal PII exposure, while giving Security Admins instant revocation power when roles change or credentials expire.",
          underTheHood:
            "Passing an exam mints a certificate carrying an opaque `publicId`. Checkout Portal's `/verify/certificate/:publicId` calls the unauthenticated verification endpoint returning only `{ status, holderName, trackTitle, issuedAt, expiresAt }`. `/academy/team` is restricted strictly to `SECURITY_ADMIN` and exposes CSV/XLSX roster export and `POST /api/v1/academy/certificates/:identifier/revoke`.",
          keyInvariants: [
            "Public verification requires zero authentication and never returns staff email, `userId`, or internal role lists.",
            "`/academy/team` rejects non-Security-Admin staff with HTTP 403.",
            "Revoking a certificate takes effect immediately on the public verifier (`valid → revoked`) and records an immutable audit log row.",
          ],
          guideRefs: [
            "/academy/team",
          ],
          academyRefs: ["track-security-admin"],
        },
        checks: [
          {
            id: "act15-s03-c1",
            kind: "ROUTE",
            label: "Inspect the printable formal certificate on /academy/certificate/:badgeId",
            detail:
              "Verify that an earned badge renders a formal printable A4 certificate displaying holder name, track title, badge ID, opaque `publicId`, and issue/expiry dates.",
            howTo: [
              "From `{{adminFront}}/academy`, click one of your earned certification badges to open `/academy/certificate/:badgeId`.",
              "Verify that holder name, track title, badge ID, opaque `publicId`, and issued/expiry timestamps all display accurately.",
              "Copy the `publicId` (or click the verification link) and open browser Print Preview briefly to verify clean A4 certificate layout.",
            ],
            expectedOutcome:
              "The formal certificate displays complete metadata, an opaque `publicId`, and clean printable A4 styling.",
          },
          {
            id: "act15-s03-c2",
            kind: "ROUTE",
            label: "Verify the opaque publicId anonymously on Checkout Portal",
            detail:
              "Verify that an unauthenticated browser can confirm certificate validity on `{{checkoutFront}}/verify/certificate/:publicId` without logging in.",
            howTo: [
              "Open a logged-out Incognito/Private browser window.",
              "Navigate to `{{checkoutFront}}/verify/certificate/<YOUR_PUBLIC_ID>` (replacing `<YOUR_PUBLIC_ID>` with the `publicId` copied in Check 1).",
              "Also test a bogus ID such as `{{checkoutFront}}/verify/certificate/nonexistent-test-id` to confirm safe not-found handling.",
            ],
            expectedOutcome:
              "The valid `publicId` displays status `valid` with holder name, track title, and dates (zero login prompts); an unknown ID displays a clean not-found state.",
          },
          {
            id: "act15-s03-c3",
            kind: "INVARIANT",
            label: "Confirm /academy/team is strictly gated to Security Admins",
            detail:
              "Verify that non-Security-Admin staff are denied access (HTTP 403) while Security Admins load the full team compliance roster.",
            howTo: [
              "In your Security Admin browser, open `{{adminFront}}/academy/team` and confirm the staff certification matrix loads cleanly.",
              "If you have a non-Security-Admin staff account provisioned in your target environment (or test via API with a non-Security-Admin token), attempt to open `/academy/team` or `GET /api/v1/academy/team`.",
            ],
            expectedOutcome:
              "Non-Security-Admin accounts receive HTTP 403 / access denied; Security Admins see the complete staff certification matrix.",
          },
          {
            id: "act15-s03-c4",
            kind: "UI_BUTTON",
            label: "Export the Team Governance certification roster to CSV/XLSX",
            detail:
              "Verify that clicking Export on `/academy/team` downloads a valid compliance spreadsheet with staff progress and certificate expiry dates.",
            howTo: [
              "On `{{adminFront}}/academy/team`, click **Export** (choose CSV or Excel `.xlsx`).",
              "Wait for the file to download and open it to inspect the columns.",
            ],
            expectedOutcome:
              "A valid CSV/XLSX roster downloads containing staff names, completed tracks, exam statuses, and certificate expiry dates.",
          },
          {
            id: "act15-s03-c5",
            kind: "DIALOG",
            label: "Revoke a certificate and confirm instant 'revoked' status on the public verifier",
            detail:
              "Verify that revoking an active certificate flips the anonymous public verifier immediately from `valid` to `revoked`.",
            howTo: [
              "On `{{adminFront}}/academy/team`, locate your test certificate and click **Revoke**.",
              "Enter a revocation reason in the confirmation dialog and submit (`POST /api/v1/academy/certificates/:identifier/revoke`).",
              "Switch to your Incognito window at `{{checkoutFront}}/verify/certificate/<YOUR_PUBLIC_ID>` and reload the page.",
            ],
            expectedOutcome:
              "Revocation succeeds immediately, and reloading the public verifier flips the status badge from `valid` to `revoked` with zero cache delay.",
          },
          {
            id: "act15-s03-c6",
            kind: "INVARIANT",
            label: "Verify the revocation audit log entry and zero PII leakage on the public API",
            detail:
              "Verify that revocation is recorded immutably in `/audit-logs` and that the raw public verification JSON omits all internal staff PII.",
            howTo: [
              "Open **Governance → Audit Log** (`{{adminFront}}/audit-logs`) and verify an audit entry shows the revoking Security Admin, certificate identifier, and revocation reason.",
              "Run the `curl` command below (replacing `<YOUR_PUBLIC_ID>`) and inspect every JSON field returned by the public verifier endpoint.",
            ],
            command:
              "curl -k -sS \"{{checkoutApi}}/api/v1/verify/certificate/<YOUR_PUBLIC_ID>\"",
            expectedOutcome:
              "An immutable audit row records the revocation details, and the public API JSON contains ONLY public certificate summary fields (zero `email`, `userId`, or `roles` fields).",
          },
        ],
        apis: [
          "GET /api/v1/academy/certificates/:badgeId",
          "GET /api/v1/academy/verify/:publicId",
          "GET /api/v1/academy/team",
          "GET /api/v1/academy/team/export",
          "POST /api/v1/academy/certificates/:identifier/revoke",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["pg-reset-academy-progress"],
        rustParity: {
          status: "EXACT",
          note: "Public certificate verification, Security Admin team governance, CSV/XLSX roster export, and immediate audited revocation are all natively implemented in `core-rs`.",
        },
      },
      {
        id: "act15-s04",
        actId: "act-15",
        sceneTitle: "Scene 15.4 — Merchant Guide, Developer API Studio & Offline Android Companion",
        title: "Merchant Guide, Developer API Studio & Offline Android Companion Parity",
        narrative:
          "Tour the Merchant Portal Guide (First-5 onboarding checklist, 10 operations chapters M-01 through M-10, 5 developer chapters D-01 through D-05, exact-decimal Fee Calculator, 4-language API Code Generator for TypeScript/PHP/Python/cURL, and Standard Webhooks 6-check verification workbench), then run the Offline Android Companion content check and build suite proving snapshot SHA-256 parity and zero leakage of the 242-question official exam bank.",
        portal: "merchant-front",
        routePath: "/portal/guide",
        persona: "MERCHANT_DEVELOPER + Companion App Release Engineer",
        requiredAuthorities: [],
        estimatedMinutes: 12,
        beforeYouStart: [
          "Confirm the deployed Merchant Portal (`{{merchantFront}}`) is configured in UAT Studio's **Run Settings** and sign in using a Merchant account provisioned for your target environment.",
          "In the Merchant Portal sidebar under **Overview**, notice **Merchant Guide** (`/portal/guide`) and **Developer API Guide** (`/portal/guide/developers`).",
          "Keep a terminal open on your operator workstation / repo checkout to run the `companion-app` snapshot integrity, typecheck, test, and build release gate.",
        ],
        glossary: [
          {
            term: "First-5 Onboarding Checklist",
            meaning:
              "A quick-start checklist at the top of the Merchant Guide walking new merchants through their first 5 live integration milestones.",
          },
          {
            term: "Fee Bearer (Merchant vs Customer)",
            meaning:
              "A pricing setting deciding whether the gateway commission is deducted from the merchant's payout (`MERCHANT`) or added on top of the customer's checkout total (`CUSTOMER`).",
          },
          {
            term: "Standard Webhooks Verification",
            meaning:
              "The 6-step cryptographic verification check (`webhook-id`, `webhook-timestamp`, `webhook-signature`, base64 `whsec_` secret decoding, timestamp replay window, and constant-time HMAC-SHA256 comparison with multi-signature rotation).",
          },
          {
            term: "Offline Companion Snapshot",
            meaning:
              "A signed static content bundle compiled from the canonical Admin Guide and Academy into `companion-app/` so field staff can study offline on Android with Ed25519-verified over-the-air updates.",
          },
          {
            term: "Official Exam-Bank Isolation",
            meaning:
              "A strict build-time security invariant ensuring the 242 official server-graded exam questions and answer keys are NEVER copied into the offline Android Companion bundle (only practice questions ship offline).",
          },
        ],
        learning: {
          whyItExists:
            "Cuts merchant integration time with copy-pasteable 4-language SDK snippets, exact fee previews, and an interactive webhook signature debugger, while giving field staff an offline Android study companion that cannot leak official certification exam answers.",
          underTheHood:
            "The Merchant Portal embeds chapters M-01..M-10 and D-01..D-05 alongside browser-side `decimal.js` fee calculation and Standard Webhooks verification tools. The `companion-app` workspace compiles a canonical offline snapshot checked by `bun run content:check`, stripping the 242-question official exam pool and signing updates with Ed25519.",
          keyInvariants: [
            "The Merchant Fee Calculator computes exact LYD commission, VAT/split, and net settlement using `decimal.js` (zero floating-point drift).",
            "The 4-language Code Generator emits valid TypeScript, PHP, Python, and cURL requests matching live Merchant Edge contracts.",
            "The Standard Webhooks workbench validates all 6 security checks including timestamp skew, tampered payload rejection, and multi-key rotation.",
            "`companion-app` `bun run content:check` proves canonical SHA-256 snapshot parity and ZERO presence of the 242-question official exam bank.",
          ],
          guideRefs: [
            "/portal/guide",
            "/portal/guide/developers",
            "project-design/parts/10-companion/00-companion-app.md",
          ],
          academyRefs: ["track-merchant-ops"],
        },
        checks: [
          {
            id: "act15-s04-c1",
            kind: "ROUTE",
            label: "Verify the First-5 onboarding checklist and 10 Ops chapters (M-01..M-10)",
            detail:
              "Verify that the Merchant Guide displays the First-5 checklist and all 10 merchant operations chapters cleanly in English and Arabic.",
            howTo: [
              "Open `{{merchantFront}}/portal/guide` (sidebar: **Overview → Merchant Guide**).",
              "Inspect the **First-5** onboarding checklist at the top of the page.",
              "Click through the 10 operations chapters (**M-01** through **M-10**) and toggle the portal language between English and Arabic to verify bilingual layout and deep links.",
            ],
            expectedOutcome:
              "The First-5 checklist and all 10 Ops chapters (M-01..M-10) render cleanly in both English (LTR) and Arabic (RTL) with working links into Merchant Portal screens.",
          },
          {
            id: "act15-s04-c2",
            kind: "ROUTE",
            label: "Verify the 5 Developer integration chapters (D-01..D-05)",
            detail:
              "Verify that `/portal/guide/developers` documents API authentication, payment link creation, webhooks, idempotency, and sandbox testing.",
            howTo: [
              "Click **Overview → Developer API Guide** (`{{merchantFront}}/portal/guide/developers`).",
              "Inspect all 5 developer chapters (**D-01** through **D-05**).",
              "Verify endpoint paths, required headers (`Authorization: Bearer ...`, `Idempotency-Key`), and JSON error envelopes match the Merchant Edge API.",
            ],
            expectedOutcome:
              "All 5 Developer chapters (D-01..D-05) render cleanly with accurate paths, headers, and error formats.",
          },
          {
            id: "act15-s04-c3",
            kind: "UI_BUTTON",
            label: "Test exact LYD arithmetic in the Merchant Fee Calculator",
            detail:
              "Verify that the interactive fee calculator reconciles gross amount, fee, caps, and net wallet credit to 4 decimal places with zero floating-point drift.",
            howTo: [
              "Open the **Fee Calculator** tool inside the Merchant Guide (`/portal/guide` or `/portal/guide/developers`).",
              "Enter a fractional Libyan Dinar amount such as `125.750` LYD.",
              "Switch between **Merchant pays fee** (`MERCHANT`) and **Customer pays fee** (`CUSTOMER`) modes, and test values hitting minimum and maximum fee caps.",
            ],
            expectedOutcome:
              "Gross amount, gateway fee, commission/VAT breakdown, and net wallet settlement reconcile to exact 4-decimal precision (`0.0000` drift).",
          },
          {
            id: "act15-s04-c4",
            kind: "UI_BUTTON",
            label: "Switch all 4 languages in the API Code Generator (TS / PHP / Python / cURL)",
            detail:
              "Verify that the Developer API Studio generates copy-pasteable request snippets across TypeScript, PHP, Python, and cURL.",
            howTo: [
              "On `{{merchantFront}}/portal/guide/developers`, open the **Code Generator** workbench.",
              "Select an endpoint (such as Create Payment Link) and click through the **TypeScript**, **PHP**, **Python**, and **cURL** tabs.",
              "Click **Copy** on one snippet and inspect that it includes proper `Authorization: Bearer` and `Idempotency-Key` headers.",
            ],
            expectedOutcome:
              "All 4 language tabs produce syntactically valid, copy-pasteable code matching the Merchant Edge API contract.",
          },
          {
            id: "act15-s04-c5",
            kind: "INVARIANT",
            label: "Validate all 6 checks in the Standard Webhooks verification workbench",
            detail:
              "Verify that the interactive webhook verifier passes valid signed payloads and pinpoints the exact failed check on tampered bodies or expired timestamps.",
            howTo: [
              "On `{{merchantFront}}/portal/guide/developers`, open the **Standard Webhooks Workbench**.",
              "Load the sample valid payload (or paste a real `whsec_` secret, `webhook-id`, `webhook-timestamp`, and `webhook-signature`) and click **Verify**—confirm all 6 checks turn green.",
              "Modify a single character in the JSON body and re-verify (confirm the HMAC signature check fails).",
              "Change `webhook-timestamp` to an old timestamp (> 5 minutes old) and re-verify (confirm the timestamp skew check fails).",
            ],
            expectedOutcome:
              "All 6 checks (required headers, base64 secret, timestamp window, HMAC-SHA256 signature, constant-time compare, multi-signature rotation) pass on valid inputs and clearly flag tampered or expired payloads.",
          },
          {
            id: "act15-s04-c6",
            kind: "PARITY",
            label: "Run the Offline Android Companion snapshot check, tests, and build",
            detail:
              "Execute the `companion-app` verification gate to confirm canonical snapshot parity, zero leakage of the 242-question official exam bank, and a clean production build.",
            howTo: [
              "From your operator workstation / repo checkout, open a terminal at the repository root (or run **Verify Companion App Snapshot & Zero Exam Leak** in Data Lab).",
              "Run the complete `companion-app` verification command below.",
              "Confirm `content:check`, `typecheck`, `bun test`, and `bun run build` all pass with exit code 0.",
            ],
            command:
              "cd companion-app && bun run content:check && bun run typecheck && bun test && bun run build",
            expectedOutcome:
              "All four commands exit 0, confirming SHA-256 canonical snapshot parity, ZERO official 242-question exam-bank files in the offline bundle, valid Ed25519 OTA verification, and a clean web/Android bundle build.",
          },
        ],
        apis: [],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-verify-companion"],
        rustParity: {
          status: "CLI_GATE",
          note: "Static Merchant Guide content and the Offline Android Companion bundle are verified automatically by `companion-app`'s `content:check`, typecheck, unit test, and build suite.",
        },
      },
    ],
  },
  {
    id: "act-16",
    number: 16,
    title: "The Rust/ntex Crucible — Automated Verification Gates, Release Smoke & Go-Live Sign-Off",
    subtitle:
      "Automated schema codegen and route-policy checks, frozen cryptographic/money golden vectors, pgctl-managed release validation with live-shadow smoke, and formal go-live sign-off",
    chapterTag: "Chapter XVI · Production Readiness Crucible",
    storyPrologue:
      "Go-live demands mathematical proof—never guesswork—that the Rust/ntex backend (`core-rs`, the 3 edge services, `backup-daemon-rs`, `object-storage-daemon-rs`, and `fake-rails-rs`) honors every frozen contract on money math, cryptography, routing, and persistence. In this final act you run every automated codegen, route-policy, migration-lint, golden-vector, and transcript gate; validate the `pgctl`-managed deployment, worker pause controls, and live-shadow smoke suite; and complete the formal go-live audit across all 9 accepted behavioral notes, the single intentional `SERVER_PDF` 501 boundary, and the known codebase bug register.",
    storyEpilogue:
      "Congratulations—you have completed the full 17-act Payment Gateway UAT journey! Every portal route, story step, sub-check, background worker, AI/regulatory transcript, safeguard card, Data Lab action, Evolution v2 feature, golden vector, and documented issue has been systematically verified and captured in your final UAT Sign-Off Report.",
    personas: [
      "PRINCIPAL_ENGINEER (Backend Verification Auditor)",
      "RELEASE_MANAGER (Go-Live Sign-Off Authority)",
    ],
    estimatedMinutes: 45,
    steps: [
      {
        id: "act16-s01",
        actId: "act-16",
        sceneTitle: "Scene 16.1 — Automated Codegen, Route Policy & Golden Vector Gates",
        title: "Automated Codegen, Route Policy, Migration Lint & 55 Frozen Golden Vector Manifest Entries",
        narrative:
          "Run the full suite of deterministic release verification gates from your operator workstation / repo checkout (and verify route-policy and migration lint directly against the deployed binary on `{{serverHost}}`): live PostgreSQL 18 schema codegen check, route-policy coverage check, SQL migration linter, SHA-256 golden-vector manifest verification, byte-exact frozen report transcript tests, Rust workspace formatting/clippy/tests, and canonical `project-design` documentation checks.",
        portal: "cli-backend",
        routePath: "backend-rs/tools",
        persona: "PRINCIPAL_ENGINEER (Workstation CI / Deployed Server Audit)",
        requiredAuthorities: ["CLI_LOCAL_OPERATOR"],
        estimatedMinutes: 15,
        beforeYouStart: [
          "These release-gate checks run from your operator workstation / repo checkout (with `cargo`, `sha256sum`, and `bun` installed on your PATH) and against the deployed binary on `{{serverHost}}`.",
          "Ensure your workstation's `DATABASE_URL` and `REDIS_URL` can reach PostgreSQL 18 (`{{postgresHost}}:{{postgresPort}}`) and Redis (`{{redisHost}}:{{redisPort}}`) with migrations applied for DB-backed checks (`schema codegen --check` and DB-gated tests).",
          "Open a terminal at the repository root on your operator workstation.",
        ],
        glossary: [
          {
            term: "Schema Codegen Check",
            meaning:
              "A read-only check (`core-rs schema codegen --check`) proving that generated Rust database models, enums, metadata, and report catalogs exactly match the live migrated PostgreSQL 18 schema.",
          },
          {
            term: "Route Policy Check (`routes-policy.json`)",
            meaning:
              "A gate (`core-rs routes check`) proving every single mounted HTTP route in `core-rs` has an explicit security policy declaring its required authority, guard, and audit classification.",
          },
          {
            term: "Golden Vectors (`MANIFEST.sha256`)",
            meaning:
              "Frozen cryptographic, money-rounding, webhook-signing, `pgos1` vault-framing, cursor, and audit-hash test files pinned by SHA-256 hashes so silent contract drift is impossible.",
          },
          {
            term: "Migration Linter (`migrate lint`)",
            meaning:
              "A static analyzer checking PostgreSQL migrations for unsafe DDL patterns, missing locks/indexes, or broken numbering before release.",
          },
          {
            term: "Canonical Design Generator",
            meaning:
              "The `scripts/project-design/build.ts` tool that verifies generated architecture summaries and appendices match the source files in `project-design/parts/**`.",
          },
        ],
        learning: {
          whyItExists:
            "Catches silent drift from frozen contracts at build time—covering ledger shard routing, exact 4-decimal `HALF_UP` money rounding, `pgos1` AES-GCM framing (plus Rust unit tests for plane-bound `pgos2` envelopes), canonical JSON key ordering, and route-level authorization coverage.",
          underTheHood:
            "CLI gates inside `core-rs` introspect live PostgreSQL 18 to validate generated types and verify every mounted ntex route against `bins/core-rs/routes-policy.json`. `backend-rs/tests/golden-vectors/MANIFEST.sha256` pins every frozen JSON/Markdown vector replayed by the Rust unit and integration test suites.",
          keyInvariants: [
            "Generated Rust models, quoted `sqlx` enums, metadata, and report catalogs match live PostgreSQL 18 introspection with zero diff.",
            "100% of mounted `core-rs` routes carry an explicit entry in `bins/core-rs/routes-policy.json`.",
            "Every file in `backend-rs/tests/golden-vectors/MANIFEST.sha256` verifies `OK`.",
            "All frozen report/chrome transcript and migration-prompt artefacts match byte-for-byte.",
          ],
          guideRefs: [
            "backend-rs/README.md",
            "backend-rs/IMPLEMENTATION_TRACKER.md",
          ],
          academyRefs: ["track-platform-ops"],
        },
        checks: [
          {
            id: "act16-s01-c1",
            kind: "PARITY",
            label: "Run Schema Codegen check against live PostgreSQL 18",
            detail:
              "Verify that generated Rust database models, enums, metadata, and report catalogs are 100% in sync with the live migrated schema.",
            howTo: [
              "From your operator workstation / repo checkout (with `DATABASE_URL` pointing to PostgreSQL 18 at `{{postgresHost}}:{{postgresPort}}`, or via Data Lab **Verify Rust Codegen Against Live PostgreSQL**), run the command below.",
              "Confirm it exits 0 with zero drift reported.",
            ],
            command:
              "cd backend-rs && cargo run -p core-rs -- schema codegen --check",
            expectedOutcome:
              "Exits 0 confirming generated `pg-types` models, `sqlx` enums, metadata, and the report catalog match live PostgreSQL 18 introspection.",
          },
          {
            id: "act16-s01-c2",
            kind: "PARITY",
            label: "Run Route Policy coverage check and SQL Migration Linter",
            detail:
              "Verify that every mounted `core-rs` route has an explicit security policy in `routes-policy.json` and that all PostgreSQL migrations pass linting.",
            howTo: [
              "To verify the exact `core-rs` binary deployed on `{{serverHost}}`, SSH into `{{serverHost}}` (`ssh <user>@{{serverHost}}`) and run the command below (which discovers the deployed binary path dynamically via `systemd`), or from your operator workstation / repo checkout run `cd backend-rs && cargo run -p core-rs -- routes check && cargo run -p core-rs -- migrate lint` (or Data Lab **Verify Core & Edge Route Policy**).",
              "Confirm both `routes check` and `migrate lint` exit 0 with zero uncovered routes or migration lint violations.",
            ],
            command:
              "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCORE_BIN=$(systemctl cat \"$UNIT\" | sed -n 's/^ExecStart=//p' | tail -n1 | awk '{print $1}')\nsudo \"$CORE_BIN\" routes check && sudo \"$CORE_BIN\" migrate lint",
            expectedOutcome:
              "Both commands exit 0, proving 100% route-policy coverage (authority, guard, audit class) and clean PostgreSQL migrations.",
          },
          {
            id: "act16-s01-c3",
            kind: "PARITY",
            label: "Verify SHA-256 integrity of all frozen Golden Vectors",
            detail:
              "Verify that none of the frozen cryptographic, money-rounding, webhook, vault, `pgos1`, cursor, or audit-hash golden vector files were tampered with.",
            howTo: [
              "From your operator workstation / repo checkout (or via Data Lab **Verify All Frozen Golden Vectors & Snapshots**), run the `sha256sum` manifest check below.",
              "Confirm every line prints `: OK` and the command exits 0.",
            ],
            command:
              "cd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256",
            expectedOutcome:
              "Every single entry in `MANIFEST.sha256` reports `OK` with zero checksum mismatches.",
          },
          {
            id: "act16-s01-c4",
            kind: "PARITY",
            label: "Run the 24-artefact byte-exact Report Transcript test gate",
            detail:
              "Verify that all frozen report transcripts, chrome transcripts, schema catalogs, and migration prompt fixtures reproduce byte-for-byte.",
            howTo: [
              "From your operator workstation / repo checkout (or via Data Lab **Verify 31 Report & Chrome Transcript Artefacts**), run the command below.",
              "Confirm every test passes with exit code 0.",
            ],
            command:
              "cd backend-rs && cargo test -p core-rs --test report_transcripts",
            expectedOutcome:
              "All 24 report/chrome transcript, catalog JSON, and migration-prompt tests pass byte-for-byte.",
          },
          {
            id: "act16-s01-c5",
            kind: "PARITY",
            label: "Run full Rust workspace formatting, Clippy (-D warnings), and cargo test",
            detail:
              "Verify zero formatting diffs, zero Clippy warnings across all targets, and 100% passing unit and integration tests across the entire workspace.",
            howTo: [
              "From your operator workstation / repo checkout, run the full Rust quality gate command below.",
              "Note any DB-gated suites that require PostgreSQL 18 (`{{postgresHost}}:{{postgresPort}}`) and Redis (`{{redisHost}}:{{redisPort}}`), which execute automatically when `DATABASE_URL` and `REDIS_URL` are reachable.",
            ],
            command:
              "cd backend-rs && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace",
            expectedOutcome:
              "`cargo fmt --check`, `cargo clippy -- -D warnings`, and `cargo test --workspace` all exit 0 with zero warnings or failures.",
          },
          {
            id: "act16-s01-c6",
            kind: "INVARIANT",
            label: "Verify canonical project-design documentation checks pass",
            detail:
              "Confirm generated canonical design docs and appendices are completely up to date and pass link/schema validation.",
            howTo: [
              "From your operator workstation / repo checkout, run the `project-design` build and check scripts below.",
              "Confirm both exit 0 with zero stale generated files.",
            ],
            command:
              "bun scripts/project-design/build.ts --check && bun scripts/project-design/check.ts",
            expectedOutcome:
              "Both commands exit 0 with zero stale generated files or broken documentation checks.",
          },
        ],
        apis: [],
        workers: [],
        transcripts: [
          "transcript-admin-report",
          "transcript-admin-chrome",
          "transcript-merchant-assets",
          "transcript-merchant-no-assets",
          "transcript-merchant-chrome",
        ],
        safeguardCards: [],
        dataActionIds: [
          "cli-verify-codegen",
          "cli-verify-route-inventory",
          "cli-verify-golden",
          "cli-verify-transcripts",
        ],
        rustParity: {
          status: "CLI_GATE",
          note: "Primary automated CI verification gate suite for the Rust/ntex backend workspace and canonical documentation.",
        },
      },
      {
        id: "act16-s02",
        actId: "act-16",
        sceneTitle: "Scene 16.2 — pgctl Deployment, Worker Controls & Live-Shadow Smoke",
        title: "pgctl Deployment, Worker Pause Controls & Release Live-Shadow Smoke",
        narrative:
          "Verify the deployed fleet on `{{serverHost}}` and the `pgctl` release-management CLI (`pgctl status`, `config validate`, and signed release bundle workflow), test runtime worker controls (`WORKER_DISABLED` at boot plus pause/resume in the Admin Portal), run the live-shadow smoke runner (`bun backend-rs/tools/live/run.ts`) from your operator workstation / repo checkout against release binaries on isolated scratch PostgreSQL 18 + Redis databases, inspect post-smoke ledger invariants, and confirm mTLS and secret-redaction boundaries.",
        portal: "cli-backend",
        routePath: "backend-rs/tools/live/run.ts",
        persona: "PRINCIPAL_ENGINEER (Deployed Server + Workstation CI)",
        requiredAuthorities: ["CLI_LOCAL_OPERATOR"],
        estimatedMinutes: 15,
        beforeYouStart: [
          "Confirm your deployed target environment endpoints (`{{adminFront}}`, `{{adminApi}}`, `{{merchantApi}}`, `{{checkoutApi}}`, `{{fakeRailsApi}}`, `{{coreLive}}`, `{{coreSandbox}}`, `{{backupDaemon}}`, `{{objectStorage}}`, and `{{serverHost}}`) are configured in UAT Studio's **Run Settings**.",
          "Have SSH access to `{{serverHost}}` and the path to your environment's `pgctl.toml` for deployed service and config checks.",
          "For Checks 4–6 (live-shadow smoke against compiled release binaries), use your operator workstation / repo checkout with release binaries built (`cd backend-rs && cargo build --release`) if not already built.",
          "Have the Admin Portal (`{{adminFront}}/system/jobs-outbox`) open using an Admin account provisioned for your target environment for testing Runtime Workers pause/resume.",
        ],
        glossary: [
          {
            term: "`pgctl`",
            meaning:
              "The single Rust operations CLI that validates `pgctl.toml`, builds and verifies signed release bundles, and manages local/production gateway services.",
          },
          {
            term: "Signed Release Bundle",
            meaning:
              "A `.tar.zst` archive containing compiled Rust binaries, a manifest, an SBOM (Software Bill of Materials), and a `minisign` cryptographic signature verified before deployment.",
          },
          {
            term: "`WORKER_DISABLED`",
            meaning:
              "A boot-time environment variable allowing operators to disable specific background workers on a given `core-rs` node without affecting other nodes.",
          },
          {
            term: "Live-Shadow Smoke Runner (`tools/live/run.ts`)",
            meaning:
              "An end-to-end verification script that creates scratch `pgw_shadow*` databases, generates an internal OpenSSL mTLS CA, boots the compiled release binaries, drives real HTTP/mTLS traffic across all three edges, and writes `report.json` / `report.md`.",
          },
          {
            term: "mTLS Common Name (CN) Verification",
            meaning:
              "Strict client-certificate identity checking inside `core-rs` ensuring only the authorized edge service certificate (for example `admin-edge` for admin internal routes) can call each internal route family.",
          },
        ],
        learning: {
          whyItExists:
            "Proves that the exact release binaries—not just dev builds—boot cleanly from validated config, honor runtime worker controls, enforce mTLS boundaries, and preserve 0.0000 ledger balance under real end-to-end traffic.",
          underTheHood:
            "`pgctl` renders runtime configuration from `pgctl.toml`, packages/signs/verifies `.tar.zst` releases, and supervises `core-rs` (Live `{{coreLive}}` / Sandbox `{{coreSandbox}}`), the 3 edge services (`{{adminApi}}`, `{{merchantApi}}`, `{{checkoutApi}}`), `fake-rails-rs` (`{{fakeRailsApi}}`), `backup-daemon-rs` (`{{backupDaemon}}`), and `object-storage-daemon-rs` (`{{objectStorage}}`). `backend-rs/tools/live/run.ts` spins up isolated `pgw_shadow*` databases and tests the release binaries end-to-end over real mTLS channels.",
          keyInvariants: [
            "Dedicated `core-rs` planes serve Live (`{{coreLive}}`) and Sandbox (`{{coreSandbox}}`), with edge BFFs at `{{adminApi}}` (Admin), `{{merchantApi}}` (Merchant), and `{{checkoutApi}}` (Checkout).",
            "`WORKER_DISABLED` removes listed workers from `/health` at boot, while singleton advisory leases ensure background jobs drain exactly once across nodes.",
            "Live-shadow smoke requests match every documented status code, error envelope, and exact 4-decimal money string.",
            "Post-smoke scratch databases maintain 0.0000 drift across ledger shards and balanced journal totals.",
            "Control-host state (`deploy.hydrated.env`, `pki/`, `known_hosts`, `.pgctl-state/`) is sealed into a `.tar.zst.age` bundle, mirrored to Google Drive, and restore-drilled in Stage 6b; `update` runs also execute a live Stage 6c `backup-daemon-rs` scratch restore drill.",
            "`AUTO_GENERATE_MISSING_SECRETS=true`, `DEPLOY_STATE_BACKUP_ENABLED=false`, `--skip-state-backup`, and `--skip-pre-deploy-drill` are hard-forbidden in production.",
          ],
          guideRefs: [
            "backend-rs/IMPLEMENTATION_TRACKER.md",
            "project-design/parts/01-core-back/05-workers.md",
          ],
          academyRefs: ["track-platform-ops"],
        },
        checks: [
          {
            id: "act16-s02-c1",
            kind: "PARITY",
            label: "Verify deployed fleet health across systemd units, edges, daemons, and pgctl status",
            detail:
              "Verify that every deployed `systemd` unit on `{{serverHost}}` and every core, edge, Fake Rails, backup, and object-storage endpoint reports healthy, and that `pgctl` status succeeds.",
            howTo: [
              "Run the SSH health check below against `{{serverHost}}` to list all running `pg-*` `systemd` services and probe the deployed edge endpoints (`{{adminApi}}`, `{{merchantApi}}`, `{{checkoutApi}}`, `{{fakeRailsApi}}`) plus the mTLS Backup (`{{backupDaemon}}`) and Object Storage (`{{objectStorage}}`) daemons using credentials discovered dynamically from `systemd`.",
              "From your operator workstation / repo checkout (with your environment's `pgctl.toml`), also run `pgctl status --config <path/to/pgctl.toml>` (or `cd backend-rs && cargo run -p pgctl -- status --config <path/to/pgctl.toml>`) to verify fleet status.",
            ],
            command:
              "# Run after: ssh <user>@{{serverHost}}\nsystemctl list-units --type=service 'pg-*' --no-pager\nfor url in \"{{adminApi}}/health\" \"{{merchantApi}}/health\" \"{{checkoutApi}}/health\" \"{{fakeRailsApi}}/health\"; do\n  echo \"=== $url ===\"\n  curl -k -sf \"$url\" && echo \"\"\ndone\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-ca://p' | tail -n1)\nBCERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=backup-client-cert://p' | tail -n1)\nBKEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=backup-client-key://p' | tail -n1)\nOCERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=obj-client-cert://p' | tail -n1)\nOKEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=obj-client-key://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nBACKUP_URL=$(sudo grep -h '^BACKUP_DAEMON_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nOBJ_URL=$(sudo grep -h '^OBJECT_STORAGE_DAEMON_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nsudo curl -sf --cacert \"$CA\" --cert \"$BCERT\" --key \"$BKEY\" \"${BACKUP_URL:-{{backupDaemon}}}/health\" && echo \"\"\nsudo curl -sf --cacert \"$CA\" --cert \"$OCERT\" --key \"$OKEY\" \"${OBJ_URL:-{{objectStorage}}}/v1/health\" && echo \"\"",
            expectedOutcome:
              "Every deployed `pg-*` `systemd` unit is active/running, all edge and mTLS daemon health probes return HTTP 200 healthy, and `pgctl status` reports the fleet online.",
          },
          {
            id: "act16-s02-c2",
            kind: "PARITY",
            label: "Validate pgctl configuration and signed release workflow",
            detail:
              "Verify that `pgctl config validate` passes with zero errors and confirm the release build, sign, and verify commands.",
            howTo: [
              "From your operator workstation / repo checkout, validate your environment's `pgctl.toml` with `pgctl config validate --file <path/to/pgctl.toml>` and inspect `pgctl release --help` using the command below.",
              "When cutting a release artefact from your operator workstation / CI pipeline, run `cargo run -p pgctl -- release build --out /tmp/pg-release`, followed by `release sign` and `release verify` against the generated `.tar.zst` archive.",
            ],
            command:
              "cd backend-rs && cargo run -p pgctl -- config validate --file \"${PGCTL_CONFIG:-pgctl.toml}\" && cargo run -p pgctl -- release --help",
            expectedOutcome:
              "`config validate` reports zero configuration errors, and the release pipeline builds, signs, and verifies the archive, manifest, SBOM, and minisign signature cleanly.",
          },
          {
            id: "act16-s02-c7",
            kind: "PARITY",
            label: "Verify control-host state backup, Google Drive mirror, and pre-deploy restore drill",
            detail:
              "Confirm `pgctl state backup` and `pgctl state drill` succeed against the configured local + Google Drive state backup store and verify production guards.",
            howTo: [
              "Ensure `DEPLOY_STATE_BACKUP_PASSPHRASE`, `DEPLOY_STATE_GDRIVE_FOLDER_ID`, and Google Drive credentials (Service Account JSON or `pgctl state gdrive-auth` OAuth 2.0 refresh token) are configured in `deploy.env`.",
              "Run `pgctl state backup --env deploy/deploy.env` followed by `pgctl state drill --env deploy/deploy.env --latest` (and `pgctl state list --env deploy/deploy.env`) to prove control-host disaster recovery works end-to-end.",
            ],
            command:
              "cd backend-rs && cargo run -p pgctl -- state list --env \"${PGCTL_ENV:-../deploy/deploy.env}\"",
            expectedOutcome:
              "`pgctl state` lists verified `.tar.zst.age` bundles, `pgctl state drill` passes all 8 checks including `pgctl pki verify`, and production configs refuse `AUTO_GENERATE_MISSING_SECRETS=true`.",
          },
          {
            id: "act16-s02-c3",
            kind: "WORKER",
            label: "Verify WORKER_DISABLED boot control and Runtime Workers pause/resume UI",
            detail:
              "Verify that operators can disable a worker at boot via `WORKER_DISABLED` and temporarily pause/resume a running worker from the Admin Portal.",
            howTo: [
              "Open **Operations → Jobs & Outbox** (`{{adminFront}}/system/jobs-outbox`) and click the **Runtime Workers** tab.",
              "Pick a non-critical worker (or `BackgroundJobWorker`), click **Pause** for a short duration (`pausedUntil`), confirm its status badge shows Paused, and then click **Resume** to restore normal ticking.",
              "Optional deployed-unit check: SSH into `{{serverHost}}` and inspect `systemctl cat` on your running `pg-core-back*` unit to verify environment configuration; when starting a secondary `core-rs` node with `WORKER_DISABLED=BackgroundJobWorker`, confirm `/health` omits `BackgroundJobWorker` on that node while the remaining node drains jobs exactly once.",
            ],
            expectedOutcome:
              "Paused workers halt ticking until `pausedUntil` or manual Resume, and `WORKER_DISABLED` omits the named worker cleanly from `/health` without double-processing jobs across nodes.",
          },
          {
            id: "act16-s02-c4",
            kind: "PARITY",
            label: "Run the release Live-Shadow Smoke matrix (tools/live/run.ts)",
            detail:
              "Execute the end-to-end live-shadow smoke runner against compiled release binaries on isolated scratch databases.",
            howTo: [
              "From your operator workstation / repo checkout, ensure release binaries exist under `backend-rs/target/release` (build first with `cd backend-rs && cargo build --release` if needed).",
              "Run the live-shadow smoke command below from the repository root (or via Data Lab **Run Rust Live-Shadow Smoke (Release Binaries)**).",
              "Wait for the runner to bootstrap scratch `pgw_shadow*` databases, mint internal mTLS certs, drive the full request matrix, and print the summary.",
            ],
            command: "bun backend-rs/tools/live/run.ts",
            expectedOutcome:
              "The runner exits 0 and `report.md` shows every request in the health, guards, admin, merchant, checkout, and object-storage matrix green with zero unexpected status, header, or JSON payload failures.",
          },
          {
            id: "act16-s02-c5",
            kind: "PARITY",
            label: "Verify post-smoke ledger shard balances and outbox invariants (--keep-db)",
            detail:
              "Confirm that after the live-shadow smoke completes, the scratch databases maintain exact 0.0000 ledger balance and valid outbox event envelopes.",
            howTo: [
              "From your operator workstation / repo checkout, run the live-shadow smoke with `--keep-db` using the command below so the scratch `pgw_shadow*` databases stay available for inspection.",
              "Inspect `gl_account_shards`, `journal_entries` / `journal_lines`, and `outbox_events` in the printed scratch database (or review the post-run invariant checks in `report.md`).",
              "Drop the temporary `pgw_shadow*` databases when finished.",
            ],
            command: "bun backend-rs/tools/live/run.ts --keep-db",
            expectedOutcome:
              "Zero balance drift across `gl_account_shards`, balanced double-entry journal totals, and properly structured outbox event payloads.",
          },
          {
            id: "act16-s02-c6",
            kind: "INVARIANT",
            label: "Confirm mTLS certificate enforcement and secret/PAN redaction on errors",
            detail:
              "Verify that `core-rs` rejects unauthenticated or wrong-CN mTLS callers with HTTP 403 and never leaks card PANs, CVVs, or secrets in error bodies or logs.",
            howTo: [
              "From your operator workstation / repo checkout, inspect the `guards` section of the live-shadow smoke report from Check 4 (or run `bun backend-rs/tools/live/run.ts --only guards`).",
              "Verify that calling an internal `core-rs` route without a valid client certificate—or using the wrong service certificate CN—returns HTTP 403.",
              "Verify against the deployed services on `{{serverHost}}` (using `journalctl -u` on running `pg-*` units) and error responses from `{{adminApi}}`, `{{merchantApi}}`, and `{{checkoutApi}}` that malformed or failed payment requests never echo card PAN, CVV, KMS keys, or raw database URLs.",
            ],
            command: "bun backend-rs/tools/live/run.ts --only guards",
            expectedOutcome:
              "Every security boundary fails closed with HTTP 403 on invalid/wrong-CN mTLS callers and strips all sensitive secret/card material from error responses and logs.",
          },
        ],
        apis: [
          "GET /health",
          "GET /internal/admin/auth/me",
        ],
        workers: ["BackgroundJobWorker", "OutboxRelayWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-live-shadow-smoke"],
        rustParity: {
          status: "CLI_GATE",
          note: "Verified by deployed `systemd`/`pgctl status` fleet health checks on `{{serverHost}}`, `pgctl config validate`, and the live-shadow smoke runner `bun backend-rs/tools/live/run.ts` against compiled release binaries.",
        },
      },
      {
        id: "act16-s03",
        actId: "act-16",
        sceneTitle: "Scene 16.3 — Final Behavioral-Notes Audit, Known Bugs & Go-Live Sign-Off",
        title: "Complete Behavioral-Notes Audit, Known Codebase Bugs Review & UAT Sign-Off Export",
        narrative:
          "Conduct the formal go-live sign-off audit: review every one of the 9 accepted Rust behavioral notes in `backend-rs/DEVIATIONS.md` in plain English, confirm native approval execution across all subject families and the single intentional HTTP 501 `SERVER_PDF_NOT_CONFIGURED` boundary, cross-check all 9 remaining entries in UAT Studio's Known Bugs register (after the retired Fake Rails alias/webhook item was removed), and export the final UAT Studio Sign-Off Report.",
        portal: "cli-backend",
        routePath: "backend-rs/DEVIATIONS.md",
        persona: "PRINCIPAL_ENGINEER + RELEASE_MANAGER",
        requiredAuthorities: ["CLI_LOCAL_OPERATOR"],
        estimatedMinutes: 15,
        beforeYouStart: [
          "Finish (or review recorded verdicts for) Acts 1–15 and Scenes 16.1–16.2 inside UAT Studio.",
          "Open `backend-rs/DEVIATIONS.md` in your editor so you can cross-check each documented behavioral note.",
          "Open UAT Studio's **Coverage Matrix** tab to inspect the **Deviations** and **Known Bugs** tables before exporting your final report.",
        ],
        glossary: [
          {
            term: "Accepted Behavioral Note (`DEV-xxx`)",
            meaning:
              "A documented, intentionally accepted implementation detail in `backend-rs/DEVIATIONS.md` that has been reviewed for safety and approved for production.",
          },
          {
            term: "Intentional 501 Boundary (`SERVER_PDF_NOT_CONFIGURED`)",
            meaning:
              "The single deliberately unimplemented endpoint option: server-side PDF rendering returns HTTP 501 because client-side A4 Paged.js vector PDF is the official renderer.",
          },
          {
            term: "Native Governance Executor (`pg-gov-exec`)",
            meaning:
              "The Rust approval execution module that atomically applies approved maker-checker requests across commerce, finance, compliance, storage, gateway, and Evolution subjects, failing closed with HTTP 409 on unknown subjects.",
          },
          {
            term: "Known Codebase Bug Register (9 active/resolved entries)",
            meaning:
              "Nine UI/service quirks tracked in UAT Studio's Coverage Matrix (three already resolved—`BUG-01`, `BUG-06`, `BUG-07`—and six remaining UI quirks). The former Fake Rails gateway alias/extra `/webhook/` entry was removed because provider manifests now document aliases and paths.",
          },
          {
            term: "UAT Sign-Off Dossier",
            meaning:
              "The JSON/Markdown report exported from UAT Studio capturing every act/step verdict, operator notes, timestamps, coverage percentages, and formal deviation sign-off.",
          },
        ],
        learning: {
          whyItExists:
            "Eliminates go-live surprises by ensuring engineering and release leadership explicitly review and sign off on every accepted architectural behavior, the single intentional 501 boundary, and all documented codebase quirks.",
          underTheHood:
            "`backend-rs/DEVIATIONS.md` is the canonical ledger of all 9 accepted behavioral notes. Every governance approval subject, the AI Gateway Spec Importer, Regulatory Studio authoring, and the Dynamic Report Engine run natively in `core-rs`; only server-side PDF rendering intentionally returns HTTP 501.",
          keyInvariants: [
            "All 9 accepted behavioral notes (`DEV-019`, `DEV-037`, `DEV-046`, `DEV-047`, `DEV-049`, `DEV-050`, `DEV-053`, `DEV-063`, `DEV-076`) are reviewed with plain-English risk confirmation.",
            "Every governance approval subject executes atomically inside `pg-gov-exec` with maker ≠ checker; unknown subjects fail closed with HTTP 409 `NO_EXECUTABLE_SUBJECT`.",
            "AI Spec Importer and Regulatory Studio authoring are fully native; only `SERVER_PDF` returns HTTP 501 `SERVER_PDF_NOT_CONFIGURED`.",
            "The exported UAT Studio Sign-Off Report captures verdicts across all 17 Acts, 70 steps, 489 sub-checks, 33 workers/timers, 26 transcripts, 27 safeguard cards, 27 Data Lab actions, 9 Evolution features, and 9 known bugs.",
          ],
          guideRefs: [
            "backend-rs/DEVIATIONS.md",
            "backend-rs/IMPLEMENTATION_TRACKER.md",
          ],
          academyRefs: ["track-platform-ops", "track-security-admin"],
        },
        checks: [
          {
            id: "act16-s03-c1",
            kind: "PARITY",
            label: "Audit checkout routing, outbox projection, and raw-SQL ledger notes (DEV-019, DEV-037, DEV-063)",
            detail:
              "Review three core money-path implementation notes and confirm zero impact on financial correctness.",
            howTo: [
              "Open `backend-rs/DEVIATIONS.md` (or UAT Studio → **Coverage Matrix → Deviations**) and review these three notes:",
              "**DEV-019 (Checkout rail ordering):** The live checkout route resolver supports `EFFECTIVE_COST`, `STRICT_PRIORITY`, and `WEIGHTED` ordering, while the standalone pure domain crate keeps weight + route-ID ordering for unit tests.",
              "**DEV-037 (Transactional read-model projection):** `OutboxRelayWorker` updates the daily merchant and route summary read models (`rm_merchant_daily_stats` / `rm_route_daily_volumes`) inside the same transaction that acknowledges `attempt.transitioned` outbox events.",
              "**DEV-063 (Raw-SQL ledger & CAS shard repair):** The ledger refuses disabling raw SQL (`LEDGER_RAW_SQL=false`), always scopes GL account lookups by currency, generates UUIDv7 in Rust, reads shard widths per posting, and repairs drifted shards via compare-and-set (CAS).",
            ],
            expectedOutcome:
              "All three notes are reviewed and confirmed safe: double-entry money integrity and checkout ordering behave as documented.",
          },
          {
            id: "act16-s03-c2",
            kind: "PARITY",
            label: "Audit Fake Rails and Backup Daemon operational notes (DEV-046, DEV-047, DEV-049, DEV-050)",
            detail:
              "Review four infrastructure and simulator operational notes and confirm they are acceptable for staged rollout.",
            howTo: [
              "In `backend-rs/DEVIATIONS.md` (or UAT Studio's **Deviations** tab), review these four notes:",
              "**DEV-046 (Fake Rails chaos & transport):** Fake Rails supports real TCP socket resets (`SOCKET_RESET` closes the socket with no HTTP response), any IANA timezone, optional TLS/mTLS, HMAC control auth, and per-provider webhook signing from the manifests (`RSA_SHA256` for `evo_pay` using the `openssl` CLI; `HMAC_SHA256` for the other 19 families).",
              "**DEV-047 (Fake Rails Excel numeric cells):** Fake Rails statement `.xlsx` exports write amount and fee columns as real numeric Excel cells (with inline strings elsewhere), while CSV and JSON exports remain byte-exact.",
              "**DEV-049 (Backup engines & remote tiers):** Native PostgreSQL, WAL-G, and Barman engines plus S3 (SigV4) and SSH/rclone tiers are implemented; running live WAL-G/Barman against an external host remains a lab verification step.",
              "**DEV-050 (Continuous WAL & Vault copy):** WAL archive push, `wal-fetch`, partial WAL PITR restore, continuous `pg_receivewal` supervision, object-storage blob copy, KEK escrow, and drill decryption are implemented natively.",
            ],
            expectedOutcome:
              "All four operational notes are confirmed accurate and acceptable for production rollout.",
          },
          {
            id: "act16-s03-c3",
            kind: "PARITY",
            label: "Audit Admin Edge relay and UUID validation notes (DEV-053, DEV-076)",
            detail:
              "Review the two HTTP edge and input-validation notes covered by the edge contract test suite.",
            howTo: [
              "In `backend-rs/DEVIATIONS.md` (or UAT Studio's **Deviations** tab), review these two notes:",
              "**DEV-053 (Admin Edge HTTP relay):** `admin-edge` streams upstream response bodies byte-for-byte, parses multipart uploads only after LAN and auth rate limiters pass, uses flat query parsing (no nested bracket syntax), and omits `RateLimit-*` response headers.",
              "**DEV-076 (Up-front UUID validation & read pool):** Read routes validate UUID path parameters up front—returning typed HTTP 400/404 instead of generic HTTP 500 errors—and route replica-safe reads through the replica-aware read pool.",
            ],
            expectedOutcome:
              "Both edge and validation notes are confirmed safe, intentional, and covered by automated contract tests.",
          },
          {
            id: "act16-s03-c4",
            kind: "PARITY",
            label: "Verify native approval execution across all subject families and 409 fail-closed guard",
            detail:
              "Confirm that every governance approval subject executes atomically with maker ≠ checker and that unknown subject types fail closed with HTTP 409.",
            howTo: [
              "Review your approved maker-checker items across prior acts (commerce, finance, compliance, backup policy, storage legal-hold lift, gateway, and Evolution v2 controls).",
              "From your operator workstation / repo checkout, run the governance executor tests below to verify atomic execution across every subject family and confirm unknown subjects return HTTP 409 `NO_EXECUTABLE_SUBJECT` with zero state mutation.",
            ],
            command: "cd backend-rs && cargo test -p pg-gov-exec",
            expectedOutcome:
              "All `pg-gov-exec` tests pass: every supported approval subject executes atomically with maker ≠ checker, and unknown subjects fail closed with HTTP 409 `NO_EXECUTABLE_SUBJECT`.",
          },
          {
            id: "act16-s03-c5",
            kind: "PARITY",
            label: "Confirm AI Spec Importer, Regulatory Studio, and intentional 501 SERVER_PDF boundary",
            detail:
              "Verify that Gateway AI Spec Importer and Regulatory Studio authoring are fully native, leaving `SERVER_PDF` as the single intentional HTTP 501 boundary.",
            howTo: [
              "Confirm from Acts 3, 12, and 13 that Gateway AI Spec Importer (transcript/verify/import) and Regulatory Studio (XSD/XLSX/DOCX authoring and exports) executed natively with zero 501 errors.",
              "Confirm from Scene 13.1 Check 8 (`RUST-501-SERVER-PDF`) that only `renderMode: 'SERVER_PDF'` on `POST /api/v1/report-engine/execute` intentionally returns HTTP 501 `SERVER_PDF_NOT_CONFIGURED` while client Paged.js vector PDF works cleanly.",
            ],
            expectedOutcome:
              "AI Spec Importer and Regulatory Studio are confirmed 100% native; `SERVER_PDF` is formally acknowledged as the single intentional HTTP 501 boundary with zero state corruption.",
          },
          {
            id: "act16-s03-c6",
            kind: "INVARIANT",
            label: "Cross-check all 9 remaining entries in the Known Bugs register",
            detail:
              "Review UAT Studio's Known Bugs tab so every known UI or service quirk is accounted for rather than misreported as an unexplained failure.",
            howTo: [
              "In UAT Studio, open the **Coverage Matrix** tab and click **Known Bugs**.",
              "Confirm the three already-resolved entries (**BUG-01** merchant wallet options routing, **BUG-06** onboarding Step 4 bank details save, **BUG-07** `/portal/statements` route guard).",
              "Review the six remaining documented quirks (**BUG-02** sandbox cross-link missing `/portal` prefix, **BUG-03** merchant dashboard period query mismatch, **BUG-04** live payment link dialog field mismatch, **BUG-05** developer token IP-whitelist toggle & scope hint, **BUG-08** checkout 404 redirect & push cancel UX, **BUG-10** Admin Ctrl+K search dead click when `merchantId` is absent). The retired Fake Rails alias/`/webhook/` item is no longer current; aliases are documented in provider manifests.",
            ],
            expectedOutcome:
              "All 9 remaining entries are reviewed, accurately classified, and accounted for in the UAT session notes; no retired Fake Rails alias item is listed as current.",
          },
          {
            id: "act16-s03-c7",
            kind: "UI_BUTTON",
            label: "Export the Final UAT Studio Sign-Off Report",
            detail:
              "Generate and archive the complete JSON/Markdown UAT Sign-Off Dossier for this verification run.",
            howTo: [
              "In the top toolbar of UAT Studio, click **Export Sign-Off Report** (or **Export Dossier**).",
              "Choose Markdown and/or JSON export and save the downloaded sign-off report file.",
              "Open the downloaded report and verify it contains per-act and per-step verdicts, notes, timestamps, active environment profile, coverage percentages, and your behavioral-notes sign-off summary.",
            ],
            expectedOutcome:
              "A complete UAT Sign-Off Report downloads cleanly with all 17 Acts, step verdicts, coverage metrics, and formal sign-off audit records intact.",
          },
        ],
        apis: [],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: [
          "cli-verify-route-inventory",
          "cli-verify-golden",
          "cli-live-shadow-smoke",
        ],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Final governance sign-off step explicitly auditing all 9 accepted Rust behavioral notes (DEV-019, DEV-037, DEV-046, DEV-047, DEV-049, DEV-050, DEV-053, DEV-063, DEV-076) and the single intentional `SERVER_PDF_NOT_CONFIGURED` HTTP 501 boundary.",
          deviationIds: [
            "DEV-019",
            "DEV-037",
            "DEV-046",
            "DEV-047",
            "DEV-049",
            "DEV-050",
            "DEV-053",
            "DEV-063",
            "DEV-076",
            "RUST-501-SERVER-PDF",
          ],
        },
        knownBugIds: [
          "BUG-01",
          "BUG-02",
          "BUG-03",
          "BUG-04",
          "BUG-05",
          "BUG-06",
          "BUG-07",
          "BUG-08",
          "BUG-10",
        ],
      },
    ],
  },
];
