import type { StoryAct } from "./types.ts";

export const ACTS_13_16: StoryAct[] = [
  {
    id: "act-13",
    number: 13,
    title: "Dynamic Report Engine SDK, Studio, Institutional Chrome & AI Transcripts",
    subtitle:
      "Declarative bilingual reporting, 5-layer offline verification, A4 Paged.js vector output, institutional chrome, and merchant self-service reporting",
    chapterTag: "Chapter XIII · Dynamic Reporting",
    storyPrologue:
      "Finance, Risk, and Merchants all demand custom institutional reports without handing raw SQL to humans or LLMs. In this act you run catalog reports through the read-only PostgreSQL executor, author and 5-layer-verify AI-generated ReportDescriptorSpec v1.0 bundles in Admin Studio, manage CBL institutional headers/footers and migration queues, and prove tenant-isolated Merchant Studio output down to the last byte of all 31 report-transcript golden artefacts.",
    storyEpilogue:
      "You have verified the entire declarative reporting lifecycle across both portals: zero raw SQL, strict REPEATABLE READ READ ONLY execution, 5-layer verification with deterministic AI repair prompts, institutional A4 Paged.js pagination, multi-dataset XLSX exports, merchant 6-model isolation, and byte-exact frozen transcript snapshots.",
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
        title: "Admin Report Catalog, A4 Paged.js Vector Preview, Multi-Dataset XLSX & Print",
        narrative:
          "Open the Admin Report Catalog, filter by Audience tabs, choose bilingual EN/AR presentation, run a parameterized report through the 720px Run Drawer with live autocomplete sources and runtime institutional chrome, verify the Paged.js A4 mixed portrait/landscape preview and verification SHA-256 hash, export multi-dataset XLSX, and confirm SERVER_PDF fails closed with 501.",
        portal: "admin-front",
        routePath: "/reports/catalog",
        persona: "FINANCE_ANALYST (report_engine:run + finance:read)",
        requiredAuthorities: ["report_engine:run", "finance:read"],
        estimatedMinutes: 14,
        learning: {
          whyItExists:
            "Gives finance, operations, and compliance teams instant, reproducible, bilingual institutional reports backed by a read-only PostgreSQL pool without engineering deploys or raw SQL risk.",
          underTheHood:
            "QueryAstToSqlCompiler turns declarative ReportDescriptorSpec datasets into parameterized SELECT statements executed inside BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY with statement/lock/idle timeouts. The browser renders A4 vector pages with Paged.js (ReportPagedPreviewSurface) and exports all datasets via the shared XLSX pipeline.",
          keyInvariants: [
            "assertPureSelectSql blocks INSERT/UPDATE/DELETE/DDL/COPY/DO/pg_sleep before execution",
            "Every execution runs inside REPEATABLE READ READ ONLY and rolls back cleanly",
            "Every rendered report carries a deterministic verificationSha256 hash over spec, inputs, and dataset rows",
            "SERVER_PDF is unconfigured by design and returns 501 SERVER_PDF_NOT_CONFIGURED on core-rs",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/12-report-engine-sdk.md",
            "/guide/book/reporting",
          ],
          academyRefs: ["track-finance-ops", "track-platform-ops"],
          watchOutFor: [
            "journal_lines and payment_attempts datasets enforce bounded date ranges at Layer 2",
            "Paged.js mixed portrait/landscape rules rely on named @page CSS classes emitted by the sanitizer",
          ],
        },
        checks: [
          {
            id: "act13-s01-c1",
            kind: "UI_BUTTON",
            label: "Switch Audience tabs (ALL / BACKOFFICE_INTERNAL / MERCHANT_FACING)",
            detail:
              "On /reports/catalog, click each audience tab and confirm the visible published reports filter cleanly by audience classification.",
            expectedOutcome:
              "ALL shows both internal and merchant-facing templates; BACKOFFICE_INTERNAL hides merchant templates; MERCHANT_FACING lists only merchant-eligible templates.",
          },
          {
            id: "act13-s01-c2",
            kind: "DIALOG",
            label: "Trigger ReportLanguagePromptDialog (EN vs AR)",
            detail:
              "Click Run on a bilingual report to open ReportLanguagePromptDialog, select English or Arabic, and confirm the 720px Run Drawer opens in the chosen locale.",
            expectedOutcome:
              "Drawer labels, input descriptions, and section headers reflect the selected EN or AR i18n dictionary (with RTL alignment in AR).",
          },
          {
            id: "act13-s01-c3",
            kind: "API",
            label: "Exercise all 8 Run Drawer autocomplete sources",
            detail:
              "Search entity_autocomplete / entity_multi_autocomplete inputs backed by GET /api/v1/report-engine/autocomplete/:sourceKey across merchants, applications, payment_links, pos_terminals, gateways, payment_rails, gl_accounts, and currencies.",
            expectedOutcome:
              "Each sourceKey returns scoped { value, label } candidates from the read-only pool with zero 500 errors and parameterised ILIKE filtering.",
          },
          {
            id: "act13-s01-c4",
            kind: "UI_BUTTON",
            label: "Select runtime institutional chrome header & footer",
            detail:
              "In the 720px Run Drawer, select explicit runtime header/footer chrome templates (or default institutional chrome) before clicking Run Report.",
            expectedOutcome:
              "POST /api/v1/report-engine/execute receives chromeHeaderId/chromeFooterId and returns compiled chrome slots.",
          },
          {
            id: "act13-s01-c5",
            kind: "INVARIANT",
            label: "Inspect ReportPagedPreviewSurface A4 mixed orientation & verification hash",
            detail:
              "Confirm Paged.js paginates sections into A4 sheets (including portrait-to-landscape page break transitions where defined) and displays the deterministic verificationSha256 stamp.",
            expectedOutcome:
              "All KPI_GRID, DATA_TABLE, CHART, and VECTOR_DRAW sections render crisply at vector resolution with page numbers and matching verificationSha256.",
          },
          {
            id: "act13-s01-c6",
            kind: "UI_BUTTON",
            label: "Export multi-dataset Excel workbook",
            detail:
              "Click Export Excel in the preview toolbar to trigger the shared XLSX pipeline across all returned datasets.",
            expectedOutcome:
              "Browser downloads a valid .xlsx workbook containing one formatted worksheet per dataset plus metadata sheet with exact decimal strings/numbers.",
          },
          {
            id: "act13-s01-c7",
            kind: "UI_BUTTON",
            label: "Invoke Print vector PDF flow",
            detail:
              "Click Print to trigger the browser print dialog using the Paged.js A4 print stylesheet.",
            expectedOutcome:
              "Print preview matches the paginated A4 surface with institutional header/footer margins intact and chrome UI hidden.",
          },
          {
            id: "act13-s01-c8",
            kind: "API",
            label: "Verify 501 SERVER_PDF_NOT_CONFIGURED fail-closed contract",
            detail:
              "Call POST /api/v1/report-engine/execute with renderMode: 'SERVER_PDF' (via API client or dev tools).",
            expectedOutcome:
              "Server responds HTTP 501 with error code SERVER_PDF_NOT_CONFIGURED on the Rust stack, directing clients to the Paged.js vector path.",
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
          note: "pg-report-engine matches AST SQL compilation, 39 transforms, REPEATABLE READ READ ONLY execution, verificationSha256, host chrome resolution and .zip asset bundles; only SERVER_PDF returns the intentional 501.",
          deviationIds: ["RUST-501-SERVER-PDF"],
        },
      },
      {
        id: "act13-s02",
        actId: "act-13",
        sceneTitle: "Scene 13.2 — Authoring, 5-Layer Verification & AML Bypass Governance",
        title: "Admin Report Studio — 5-Layer Verification, Transcripts, Authority Overrides & AML Bypass",
        narrative:
          "Enter Admin Report Studio to download the v1.1 Report and Chrome AI transcripts, upload a ReportDescriptorSpec JSON plus partnered .zip asset bundle, step through all 5 verification layers (including Copy AI Repair Prompt on intentional defects), toggle MOCK vs LIVE preview, apply a Security Admin AuthorityOverrideModal, enforce maker-checker on Pending AML Bypass requests, and publish/archive versions with full execution audit logs.",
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
        learning: {
          whyItExists:
            "Allows external AI tools to draft complex financial reports offline while the gateway enforces every structural, SQL-safety, authority-conflict, XSS/ZIP-bomb, and dry-run invariant deterministically on upload.",
          underTheHood:
            "Five sequential validators run before a draft can be saved or published: Layer 1 (Zod + EN/AR dictionary completeness), Layer 2 (read-only AST + partition filter + EXPLAIN seq-scan guard), Layer 3 (automatic authority inference & cross-domain conflict matrix requiring SECURITY_ADMIN override or AML bypass maker-checker), Layer 4 (DOM/CSS/SVG sanitizer & .zip magic-byte/traversal/zip-bomb checks), and Layer 5 (synthesized-input read-only dry run).",
          keyInvariants: [
            "GET /report-engine/transcript emits deterministic v1.1 Markdown across all 12 staff golden cases (full, brief-only, combined, domain/model filters, chrome)",
            "A spec touching confidential AML models alongside non-AML domains triggers cross-domain conflict & Pending AML Bypass maker-checker (maker != checker)",
            "AuthorityOverrideModal requires SECURITY_ADMIN role and persists an immutable audit justification",
            "buildReportRepairPrompt outputs deterministic Markdown diagnostics with exact JSON paths and aiFixHint",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/12-report-engine-sdk.md",
            "/guide/book/reporting",
          ],
          academyRefs: ["track-security-admin", "track-aml-compliance"],
          watchOutFor: [
            "Raw body limit for .zip asset bundle uploads is 24 MiB (25,165,824 bytes)",
            ".zip asset bundle persistence is native in Rust (`pg-report-engine`), with ZIP-bomb and traversal guards.",
          ],
        },
        checks: [
          {
            id: "act13-s02-c1",
            kind: "TRANSCRIPT",
            label: "Download Report & Chrome AI transcripts (v1.1) with domain/model filters",
            detail:
              "Call GET /api/v1/report-engine/transcript for full staff report, filtered domains/models, brief-only, and chrome kinds, matching the 12 staff golden cases.",
            expectedOutcome:
              "Markdown downloads with transcriptVersion 1.1, exact model order, optimization rules, and forbidden column annotations.",
          },
          {
            id: "act13-s02-c2",
            kind: "UI_BUTTON",
            label: "Upload JSON spec + partnered .zip asset bundle & run 5-layer Verify",
            detail:
              "Upload a valid ReportDescriptorSpec JSON and partnered .zip containing PNG/JSON/CSV assets, then click Verify.",
            expectedOutcome:
              "All 5 layers (Structural, Query Safety/EXPLAIN, Authority Inference, Sanitizer/Asset ZIP, Dry Run) report PASS with inferred authorities and estimated query cost.",
          },
          {
            id: "act13-s02-c3",
            kind: "UI_BUTTON",
            label: "Trigger deliberate verification failure & Copy AI Repair Prompt",
            detail:
              "Introduce an unbounded journal_lines query or missing Arabic i18n key, click Verify, then click Copy AI Repair Prompt.",
            expectedOutcome:
              "Layer 1/2 flags exact diagnostic codes and paths; clipboard receives the deterministic Markdown repair prompt containing original JSON and aiFixHint.",
          },
          {
            id: "act13-s02-c4",
            kind: "UI_BUTTON",
            label: "Toggle MOCK vs LIVE preview inside Studio",
            detail:
              "Switch between synthesized MOCK rows and LIVE read-only PostgreSQL preview inside the Studio preview pane.",
            expectedOutcome:
              "MOCK preview renders deterministic synthetic rows without hitting live tables; LIVE preview runs inside REPEATABLE READ READ ONLY with row caps.",
          },
          {
            id: "act13-s02-c5",
            kind: "DIALOG",
            label: "Apply Security Admin AuthorityOverrideModal",
            detail:
              "Open AuthorityOverrideModal on a verified draft, adjust inferred authorities with a mandatory justification note, and save.",
            expectedOutcome:
              "Override is persisted only for SECURITY_ADMIN actors and recorded in audit_log with before/after authorities.",
          },
          {
            id: "act13-s02-c6",
            kind: "DIALOG",
            label: "Exercise Maker-Checker Pending AML Bypass (Approve & Reject)",
            detail:
              "Submit a report touching confidential AML tables to generate a Pending AML Bypass request; attempt self-approval (expect 409), then Approve or Reject with a distinct compliance checker.",
            expectedOutcome:
              "Maker cannot approve own bypass (409); distinct checker approval unblocks publishing while rejection keeps the draft blocked.",
          },
          {
            id: "act13-s02-c7",
            kind: "UI_BUTTON",
            label: "Publish, Archive & inspect Executions audit tab",
            detail:
              "Publish the verified version from Version History, confirm prior version supersedes cleanly, test Archive, and inspect the Executions audit log.",
            expectedOutcome:
              "Version status transitions DRAFT -> PUBLISHED -> ARCHIVED; Executions tab records actor, scope, duration, row counts, and verificationSha256.",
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
          note: "Admin report & chrome transcripts are byte-exact in Rust (pg-report-engine::transcript); 5-layer verify/save/publish/archive and .zip asset bundle persistence are wired.",
        },
      },
      {
        id: "act13-s03",
        actId: "act-13",
        sceneTitle: "Scene 13.3 — Institutional Chrome, Migration Queues & Merchant Oversight",
        title: "Institutional Chrome Studio, Migration Queues & Merchant Report Oversight",
        narrative:
          "Manage seeded CBL institutional header (22mm) and footer (16mm) chrome templates, preview them in the A4 Chrome Preview Drawer, set defaults and archive old variants, work through both Report and Chrome Needs-Migration queues with golden migration prompts, run Reconcile Defaults, and supervise merchant-authored reports from /reports/merchant-reports.",
        portal: "admin-front",
        routePath: "/reports/chrome",
        persona: "REPORT_AUTHOR / OPERATIONS_ADMIN",
        requiredAuthorities: ["report_engine:author", "report_engine:publish", "merchant:write"],
        estimatedMinutes: 13,
        learning: {
          whyItExists:
            "Separates institutional branding (Central Bank / gateway letterhead and footer blocks) from report logic, keeps legacy specs upgradeable when the SDK schema evolves, and gives ops an emergency kill switch over merchant-authored reports.",
          underTheHood:
            "Seeded templates cbl-institutional-header-v1 (22mm height) and cbl-institutional-footer-v1 (16mm height) bind into Paged.js @page margin boxes. Compatibility checkers flag outdated specs into /reports/needs-migration and /reports/chrome/needs-migration, emitting deterministic migration prompts tested against 6 golden fixtures.",
          keyInvariants: [
            "At most one active default header and one active default footer per slot (enforced by Reconcile defaults)",
            "Migration prompts reproduce the 6 golden prompt fixtures byte-for-byte",
            "Suspending a merchant's Report Studio immediately blocks merchant verify/publish/execute while preserving audit history",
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
            label: "Verify seeded CBL institutional chrome templates",
            detail:
              "Open /reports/chrome and inspect cbl-institutional-header-v1 (22mm) and cbl-institutional-footer-v1 (16mm).",
            expectedOutcome:
              "Both seeded templates appear as PUBLISHED with exact height metrics (22mm header, 16mm footer) and sanitized HTML/CSS/SVG slots.",
          },
          {
            id: "act13-s03-c2",
            kind: "DIALOG",
            label: "Open A4 Chrome Preview Drawer",
            detail:
              "Click Preview on both header and footer chrome templates to open the A4 Chrome Preview Drawer.",
            expectedOutcome:
              "Drawer renders realistic A4 top/bottom margin boxes with dynamic chrome variables (title, page/pages, verification hash, timestamp) in EN and AR.",
          },
          {
            id: "act13-s03-c3",
            kind: "UI_BUTTON",
            label: "Test Set Default, Archive & Reconcile defaults",
            detail:
              "Clone or author a chrome variant, click Set Default, then click Archive on a non-default variant, and execute Reconcile defaults.",
            expectedOutcome:
              "Default flag moves atomically without leaving duplicate defaults; Reconcile defaults restores baseline defaults cleanly if none are active.",
          },
          {
            id: "act13-s03-c4",
            kind: "ROUTE",
            label: "Inspect /reports/needs-migration & /reports/chrome/needs-migration",
            detail:
              "Navigate to both migration queues and inspect compatibility diagnostics on outdated or legacy specs.",
            expectedOutcome:
              "Queues list specs whose transcriptVersion or schema rules lag behind current SDK v1.1 with exact compatibility issue breakdowns.",
          },
          {
            id: "act13-s03-c5",
            kind: "TRANSCRIPT",
            label: "Copy/Download migration prompt matching the 6 golden fixtures",
            detail:
              "Click Copy migration prompt and Download migration prompt for report, merchant-report, chrome, no-issues, empty-target-version, and full-transcript scenarios.",
            expectedOutcome:
              "Emitted Markdown matches the 6 golden fixtures under backend-rs/tests/golden-vectors/report-transcripts/prompts/*.md.",
          },
          {
            id: "act13-s03-c6",
            kind: "ROUTE",
            label: "Oversee Merchant Reports — Suspend/Resume & Executions export",
            detail:
              "Open /reports/merchant-reports, inspect merchant-authored templates and quotas, toggle Suspend and Resume on a merchant's Studio capability, and export the Merchant Executions XLSX.",
            expectedOutcome:
              "Suspend blocks merchant studio actions with 403/409 until Resume is clicked; Executions export produces a valid XLSX audit sheet.",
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
          note: "All 3 admin migration prompt builders and chrome management endpoints are ported and verified against the 6 committed golden prompt fixtures.",
        },
      },
      {
        id: "act13-s04",
        actId: "act-13",
        sceneTitle: "Scene 13.4 — Merchant Self-Service Reporting & Byte-Exact Transcript Snapshots",
        title: "Merchant Report Runner, Merchant Report Studio & Byte-Exact Transcript Snapshots",
        narrative:
          "Switch to the Merchant Portal to run MERCHANT_FACING templates, clone a template into Merchant Report Studio, verify strict 6-model tenant isolation and hourly rate quotas (30 verify/h, 60 exec/h), manage merchant chrome with fallback to platform chrome, inspect the 3 merchant golden transcripts, and run the automated 31-artefact byte-exact transcript parity check.",
        portal: "merchant-front",
        routePath: "/portal/reports",
        persona: "MERCHANT_ADMIN (report_engine:run + report_engine:author)",
        requiredAuthorities: ["report_engine:run", "report_engine:author"],
        estimatedMinutes: 12,
        learning: {
          whyItExists:
            "Empowers merchants to build custom settlement, wallet, and payment-attempt reports safely inside a hardened tenant sandbox that can never leak another merchant's rows or internal platform tables.",
          underTheHood:
            "merchantHostConfig.ts restricts the schema catalog to exactly 6 allow-listed models (merchants, applications, wallets, payment_attempts, cashout_requests, rm_merchant_daily_stats), forcibly injects merchant_id = :actorMerchantId into every compiled AST query, enforces per-merchant quotas (30 verifications/hour, 60 executions/hour), and falls back to platform institutional chrome when no merchant default exists.",
          keyInvariants: [
            "Only 6 allow-listed models exist in the merchant catalog; any reference to gl_accounts, users, aml_cases, or audit_log fails Layer 2 immediately",
            "Every executed query is unconditionally scoped to the authenticated merchant_id",
            "Per-merchant quotas enforce max 30 verify/hour and max 60 execute/hour (429 on breach)",
            "cargo test -p core-rs --test report_transcripts verifies all 31 frozen transcript and prompt artefacts are byte-identical",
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
            label: "Run a MERCHANT_FACING catalog report on /portal/reports",
            detail:
              "Open /portal/reports, select a platform MERCHANT_FACING report, run it, and verify only the authenticated merchant's rows appear.",
            expectedOutcome:
              "Report executes cleanly under REPEATABLE READ READ ONLY and never surfaces another merchant's records.",
          },
          {
            id: "act13-s04-c2",
            kind: "UI_BUTTON",
            label: "Clone Template into /portal/reports/studio & run 5-layer Verify",
            detail:
              "Click Clone Template on a published merchant-facing report, open /portal/reports/studio, edit a label or KPI section, and run 5-layer Verify.",
            expectedOutcome:
              "Draft clones into the merchant's private studio and passes all 5 verification layers.",
          },
          {
            id: "act13-s04-c3",
            kind: "INVARIANT",
            label: "Confirm strict 6-model allow-list enforcement",
            detail:
              "Submit a spec in Merchant Studio referencing a forbidden table (e.g., audit_log, aml_cases, or gl_accounts) instead of the 6 allowed models (merchants, applications, wallets, payment_attempts, cashout_requests, rm_merchant_daily_stats).",
            expectedOutcome:
              "Layer 2 rejects the spec deterministically with MODEL_NOT_ALLOWED / UNKNOWN_MODEL; zero SQL is executed.",
          },
          {
            id: "act13-s04-c4",
            kind: "INVARIANT",
            label: "Verify hourly quota counters (30 verify/h & 60 exec/h)",
            detail:
              "Inspect quota metadata returned by Merchant Studio and confirm the 30 verify/hour and 60 execute/hour limits are tracked per merchant.",
            expectedOutcome:
              "Quota usage increments per call and rejects excess requests with HTTP 429.",
          },
          {
            id: "act13-s04-c5",
            kind: "ROUTE",
            label: "Check Merchant Chrome & Migration routes",
            detail:
              "Visit /portal/reports/chrome, /portal/reports/needs-migration, and /portal/reports/chrome/needs-migration; verify platform chrome fallback when no merchant default is set.",
            expectedOutcome:
              "All three routes load cleanly; reports fall back to platform CBL institutional chrome when merchant chrome has no default.",
          },
          {
            id: "act13-s04-c6",
            kind: "TRANSCRIPT",
            label: "Download the 3 merchant golden transcripts",
            detail:
              "Download report-merchant-assets.md, report-merchant-no-assets.md, and chrome-merchant.md via the merchant transcript endpoints.",
            expectedOutcome:
              "Transcripts list only the 6 allow-listed models, preserve exact section key ordering, and toggle asset instructions according to host config.",
          },
          {
            id: "act13-s04-c7",
            kind: "PARITY",
            label: "Run cli-verify-transcripts gate (31 byte-exact artefacts)",
            detail:
              "Execute `cd backend-rs && cargo test -p core-rs --test report_transcripts` via Data Lab or CLI.",
            expectedOutcome:
              "Test binary passes, confirming every frozen transcript/prompt artefact is reproduced byte-for-byte (released snapshots are never overwritten).",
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
          note: "All 3 merchant transcripts (report-merchant-assets, report-merchant-no-assets, chrome-merchant) and merchant 6-model execution/verification are byte-exact in Rust (verified by report_transcripts.rs).",
        },
      },
    ],
  },
  {
    id: "act-14",
    number: 14,
    title: "Infrastructure Operations — Backups, PITR Restore Drills, Object Storage Vault & Platform Monitor",
    subtitle:
      "mTLS backup orchestration, 4-invariant scratch PITR drills, pgos1 encrypted vault maintenance, all 14 autonomous platform checks, and the 5-layer synthetic seeder gate",
    chapterTag: "Chapter XIV · Infrastructure & SRE",
    storyPrologue:
      "A payment gateway is only as trustworthy as its disaster recovery, encrypted evidence vault, and autonomous self-monitoring. In this act you drive the mTLS backup daemon (:4090) through full/delta backups, 4-invariant scratch PITR restore drills, and maker-checker policy updates; operate the pgos1 shared object storage daemon (:4095) across all 6 maintenance jobs and legal holds; validate all 14 PlatformMonitorWorker checks auto-opening and auto-clearing operator cases; and verify the 5-layer SeederSafetyGate protecting production.",
    storyEpilogue:
      "You have proven end-to-end operational resilience: verified PITR recovery with zero ledger drift, immutable pgos1 object custody with guard triggers, autonomous 14-check platform monitoring, and fail-closed production safety around multi-year synthetic seeding.",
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
        title: "Backups, WAL Lag & 4-Invariant Scratch Restore Drills",
        narrative:
          "Inspect the mTLS backup daemon (:4090) health and WAL archive lag LSN on /system/backups, trigger an idempotent Full/Delta backup, run a Scratch Restore Drill proving all 4 invariants (doubleEntry, balanceParity, auditChain, objectStorage), submit a Backup Policy change producing a 202 BACKUP_POLICY maker-checker approval, and verify Rust's fail-closed boundaries (DEV-049, DEV-050).",
        portal: "admin-front",
        routePath: "/system/backups",
        persona: "SECURITY_ADMIN (Maker) + SECURITY_ADMIN_CHECKER (approval:check)",
        requiredAuthorities: ["security:read", "gateway:read", "security:write", "approval:check"],
        estimatedMinutes: 15,
        learning: {
          whyItExists:
            "Automates point-in-time recovery for PostgreSQL 18 core, dedicated audit DB, Redis, and object storage while proving backup recoverability through regular scratch restore drills rather than hope.",
          underTheHood:
            "core-rs calls backup-daemon-rs on :4090 over TLS 1.3 mTLS, syncing daemon catalog JSON into backup_catalog_runs and backup_restore_drills. RestoreDrillRunner restores latest base backup + WAL into scratch instances and verifies double-entry zero drift, shard balance parity, audit hash chain, and object storage parity. Policy changes go through 202 BACKUP_POLICY maker-checker with atomic claim-before-apply.",
          keyInvariants: [
            "walArchiveHealthy requires healthy daemon AND archiveLagSeconds <= alertLagSeconds",
            "Triggering backups accepts Idempotency-Key and targets all/postgres_core/audit_db/redis without blocking request threads",
            "Scratch restore drill verifies 4 invariants (doubleEntry, balanceParity, auditChain, objectStorage) and signs the drill report",
            "PUT /policy returns 202 BACKUP_POLICY approval; maker != checker and approval:check are enforced server-side",
            "Rust backup-daemon-rs fails closed on S3/SSH tiers (DEV-049) and has no continuous pg_receivewal supervisor yet (DEV-050)",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/09-backup-control.md",
            "/guide/cards/sg-trigger-backup",
            "/guide/cards/sg-run-restore-drill",
            "/guide/cards/sg-update-backup-policy",
          ],
          academyRefs: ["track-platform-ops", "track-security-admin"],
          watchOutFor: [
            "All backup scheduler cron expressions are evaluated in UTC, not Africa/Tripoli",
            "sg-trigger-backup, sg-run-restore-drill, and sg-update-backup-policy are wired into the /system/backups modals",
          ],
        },
        checks: [
          {
            id: "act14-s01-c1",
            kind: "ROUTE",
            label: "Inspect daemon mTLS health, WAL archive lag LSN & target cards",
            detail:
              "Open /system/backups and inspect daemonReachable, engineMode, walArchiveHealthy, WAL archive lag LSN/seconds, and configured storage target cards.",
            expectedOutcome:
              "GET /api/v1/system/backups/overview returns merged daemon overview and localCatalog runs/drills without leaking credentials.",
          },
          {
            id: "act14-s01-c2",
            kind: "UI_BUTTON",
            label: "Trigger Full and Delta backups with Idempotency-Key",
            detail:
              "Trigger a full or delta backup (target=all or postgres_core) sending an Idempotency-Key header, then replay the same key to confirm idempotency.",
            expectedOutcome:
              "POST /api/v1/system/backups/trigger returns 202 with QUEUED run id; replaying the same Idempotency-Key does not spawn a duplicate run (review sg-trigger-backup).",
          },
          {
            id: "act14-s01-c3",
            kind: "UI_BUTTON",
            label: "Run 4-Invariant Scratch Restore Drill",
            detail:
              "Click Run Restore Drill (reviewing sg-run-restore-drill) and monitor the drill entry until completion.",
            expectedOutcome:
              "Drill restores to scratch clusters and reports PASS across all 4 invariants: doubleEntry (0.0000 drift), balanceParity, auditChain, and objectStorage.",
          },
          {
            id: "act14-s01-c4",
            kind: "DIALOG",
            label: "Edit Backup Policy -> 202 BACKUP_POLICY Maker-Checker",
            detail:
              "Modify one of the 3 UTC cron schedules or retention/alertLagSeconds values (reviewing sg-update-backup-policy) and submit.",
            expectedOutcome:
              "PUT /api/v1/system/backups/policy returns HTTP 202 with checkerRequired: true and creates a PENDING_REVIEW ApprovalRequest (subjectType=BACKUP_POLICY).",
          },
          {
            id: "act14-s01-c5",
            kind: "INVARIANT",
            label: "Approve BACKUP_POLICY with distinct checker & verify audit row",
            detail:
              "Confirm self-approval returns 409 APPROVAL_MAKER_EQUALS_CHECKER, then approve with a second user holding approval:check.",
            expectedOutcome:
              "Daemon policy updates without restart, approval transitions to EXECUTED, and BACKUP_POLICY_UPDATED is recorded in audit_log.",
          },
          {
            id: "act14-s01-c6",
            kind: "PARITY",
            label: "Verify Rust backup destinations and continuous WAL streaming",
            detail:
              "On Rust backup-daemon-rs, inspect handling of s3:// and ssh:// tiers, continuous WAL streaming status, and object-storage blob copy.",
            expectedOutcome:
              "Configured S3/SSH tiers work; an unconfigured tier fails closed with a typed error. Continuous pg_receivewal supervision and object-storage copy/KEK escrow are implemented.",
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
          note: "backup-daemon-rs implements mTLS control/WAL planes, queue/idempotency, PGBKv2, pg-native full/delta/WAL and PITR drills, S3/SigV4 and SSH/rclone tiers, continuous pg_receivewal and object-storage blob copy/KEK escrow.",
        },
      },
      {
        id: "act14-s02",
        actId: "act-14",
        sceneTitle: "Scene 14.2 — pgos1 Encrypted Vault, 6 Maintenance Jobs & Legal Holds",
        title: "Shared Object & Asset Storage Vault — pgos1, Maintenance Jobs & Legal Holds",
        narrative:
          "Operate the shared encrypted object storage plane (:4095) across all 4 tabs on /system/object-storage: inspect cluster health and manually run all 6 maintenance jobs (gc, sweep, scrub, reconcile-locks, rewrap, av-scan), browse encrypted pgos1 objects and append-only lock ledgers, review Quarantine & AV Queue, verify append-only Access Audit Trail, and test immediate Place Legal Hold versus 202 STORAGE_LEGAL_HOLD Lift Legal Hold.",
        portal: "admin-front",
        routePath: "/system/object-storage",
        persona: "SECURITY_ADMIN (Maker) + APPROVAL_CHECKER (Legal Hold Lift Checker)",
        requiredAuthorities: ["security:read", "security:write", "approval:check"],
        estimatedMinutes: 15,
        learning: {
          whyItExists:
            "Replaces insecure database bytea blobs and local-disk files with a single mTLS-authenticated, chunk-encrypted vault backed by PostgreSQL guard triggers that prevent premature deletion or retention shortening.",
          underTheHood:
            "Every blob is written in the pgos1 wire format ('pgos1' magic + uint32be plaintextLength + AES-256-GCM 64 KiB frames + 16-byte tag) with a per-object random 32-byte DEK wrapped by a KEK. storage_objects_guard_trg forbids DELETE, cryptographic field mutation, shortening retain_until, and purging while a legal hold or active lock exists. ObjectStorageMaintenanceWorker automates all 6 housekeeping passes.",
          keyInvariants: [
            "pgos1 framing uses plaintextLength in the 4-byte length prefix (validated by golden vector suite pgos1)",
            "storage_objects_guard_trg and storage_object_locks_guard_trg block DELETE and retention shortening with zero GUC backdoors",
            "Every readAuthorized attempt (allowed or denied) appends an immutable row to storage_object_access_logs",
            "Place Legal Hold applies immediately (security:write); Lift Legal Hold requires 202 STORAGE_LEGAL_HOLD maker-checker and executes natively in `pg-gov-exec::storage`.",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/13-object-storage.md",
            "/guide/cards/sg-place-legal-hold",
          ],
          academyRefs: ["track-security-admin", "track-platform-ops"],
          watchOutFor: [
            "In Rust core-rs, executing a STORAGE_LEGAL_HOLD lift approval is native and audited; a second checker is still required.",
            "sg-place-legal-hold is wired into the /system/object-storage legal-hold flow.",
          ],
        },
        checks: [
          {
            id: "act14-s02-c1",
            kind: "ROUTE",
            label: "Inspect Cluster Health tab & daemon :4095 mTLS connectivity",
            detail:
              "Open /system/object-storage Tab 1 (Cluster Health) and verify pg-object-storage-daemon / object-storage-daemon-rs :4095 health, active KEK version, namespace quotas, and ObjectStorageMaintenanceWorker status.",
            expectedOutcome:
              "Health card shows reachable mTLS vault, object/lock counts per namespace, and active KEK version.",
          },
          {
            id: "act14-s02-c2",
            kind: "UI_BUTTON",
            label: "Trigger all 6 manual maintenance jobs (gc, sweep, scrub, reconcile-locks, rewrap, av-scan)",
            detail:
              "Invoke each of the 6 maintenance endpoints/buttons: gc, sweep, scrub, reconcile-locks, rewrap, and av-scan.",
            expectedOutcome:
              "Each job runs bounded batches, returns structured counters (scanned, purged, rewrapped, verified, discrepancies), and emits an audit log entry.",
          },
          {
            id: "act14-s02-c3",
            kind: "ROUTE",
            label: "Inspect Object Explorer tab (locks, retention floor & pgos1 metadata)",
            detail:
              "Open Tab 2 (Object Explorer), filter by namespace (e.g., KYB_DOCUMENTS, RECONCILIATION_STATEMENTS, REPORT_STUDIO), and inspect an object's storage_object_locks and retain_until timestamp.",
            expectedOutcome:
              "Object detail displays SHA-256 checksum, chunk count, KEK version, active holder locks, and immutable retain_until floor.",
          },
          {
            id: "act14-s02-c4",
            kind: "ROUTE",
            label: "Inspect Quarantine & AV Queue tab",
            detail:
              "Open Tab 3 (Quarantine & AV Queue) and inspect objects in QUARANTINE_PENDING_AV or INFECTED states processed by KybScanWorker and ObjectStorageMaintenanceWorker.",
            expectedOutcome:
              "Quarantined blobs cannot be downloaded through normal readAuthorized routes and retain forensic metadata.",
          },
          {
            id: "act14-s02-c5",
            kind: "ROUTE",
            label: "Verify append-only Access Audit Trail tab",
            detail:
              "Open Tab 4 (Access Audit Trail) after performing an authorized read (and an unauthorized read attempt if testable).",
            expectedOutcome:
              "storage_object_access_logs displays both ALLOWED and DENIED access records with actor, authority, objectId, and timestamp.",
          },
          {
            id: "act14-s02-c6",
            kind: "UI_BUTTON",
            label: "Place Legal Hold (immediate) vs Lift Legal Hold (202 maker-checker)",
            detail:
              "Place a legal hold on an active object (reviewing sg-place-legal-hold) confirming immediate effect and GC immunity, then request Lift Legal Hold.",
            expectedOutcome:
              "Place Legal Hold activates immediately and blocks GC purge; Lift Legal Hold returns 202 STORAGE_LEGAL_HOLD and executes natively after a second checker approves.",
          },
          {
            id: "act14-s02-c7",
            kind: "WORKER",
            label: "Confirm ObjectStorageMaintenanceWorker singleton registration",
            detail:
              "Check /system/jobs-outbox or /health worker snapshot for ObjectStorageMaintenanceWorker leader lock and last tick timestamp.",
            expectedOutcome:
              "ObjectStorageMaintenanceWorker is active as a cluster singleton and drains maintenance passes without error.",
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
          note: "object-storage-daemon-rs (:4095), pgos1 framing, all 6 maintenance jobs, immediate Place Legal Hold and the STORAGE_LEGAL_HOLD lift approval are native in Rust.",
        },
      },
      {
        id: "act14-s03",
        actId: "act-14",
        sceneTitle: "Scene 14.3 — Autonomous 14-Check Platform Monitor & Core Storage Timers",
        title: "Platform Monitor Worker — All 14 Autonomous Health Checks",
        narrative:
          "Inspect PlatformMonitorWorker (60s leader-elected singleton) as it evaluates all 14 autonomous platform checks plus the meta self-failure check (platform.monitor_check_failed:<id>), verify keyed deduplicated case auto-open and source-cleared auto-resolve on /operator-cases, and observe the two core in-process storage timers (DedicatedPostgresLogSink and PostgresReplicaReadStore).",
        portal: "admin-front",
        routePath: "/operator-cases",
        persona: "PLATFORM_SRE / OPERATIONS_ADMIN",
        requiredAuthorities: ["operator_case:read", "operator_case:write", "security:read"],
        estimatedMinutes: 13,
        learning: {
          whyItExists:
            "Converts silent infrastructure degradation—stalled workers, lagging checkpoints, unshipped outboxes, expiring mTLS certs, Redis outages, stuck UNKNOWN attempts, unscheduled refunds, or failing backup/object daemons—into exactly one actionable, self-healing operator case per condition.",
          underTheHood:
            "PlatformMonitorWorker runs every 60s under a PostgreSQL session advisory lock. Each check emits keyed findings (`platform.<check>[:<key>]`). Tripped findings open a single deduplicated operator case; when the condition clears, the worker auto-resolves the case with a system resolution event; if a check itself throws 3 consecutive times, a meta case `platform.monitor_check_failed:<id>` opens. Meanwhile DedicatedPostgresLogSink flushes access/request logs to the dedicated log DB and PostgresReplicaReadStore probes replica lag for LSN read-after-write routing.",
          keyInvariants: [
            "All 14 check IDs are registered: worker_stale, checkpoint_stale, outbox_age, audit_outbox_age, background_job_age, kyb_scan_backlog, journal_default_rows, cert_expiry, redis_unreachable, stale_unknown, refund_unscheduled, communication, object_storage, backup",
            "Repeated ticks for an ongoing incident never spawn duplicate operator cases for the same key",
            "Clearing the underlying condition auto-resolves the keyed case; a later recurrence opens a fresh case",
            "3 consecutive check exceptions raise platform.monitor_check_failed:<id>",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/05-workers.md",
            "project-design/parts/01-core-back/06-storage-engine.md",
          ],
          academyRefs: ["track-platform-ops"],
          watchOutFor: [
            "In Rust (DEV-039), cert_expiry/Redis/backup/communication/object-storage probes are trait-injected and communication readiness fans out COMMUNICATION_ALERT notices",
            "Only replica-routed read paths emit x-pg-served-by; core-rs read routes use the replica-aware read pool (`routes::common::read_pool`, DEV-076)",
          ],
        },
        checks: [
          {
            id: "act14-s03-c1",
            kind: "WORKER",
            label: "Confirm PlatformMonitorWorker 60s leader-elected registration",
            detail:
              "Inspect /system/jobs-outbox and /health worker metrics to verify PlatformMonitorWorker is running on a 60s cadence under PostgreSQL advisory leader election.",
            expectedOutcome:
              "PlatformMonitorWorker shows healthy ticks, tick latency, and active leader ownership.",
          },
          {
            id: "act14-s03-c2",
            kind: "INVARIANT",
            label: "Audit queue & worker checks (worker_stale, checkpoint_stale, outbox_age, audit_outbox_age, background_job_age, kyb_scan_backlog)",
            detail:
              "Verify the 6 throughput/backlog checks evaluate worker heartbeat staleness, ledger checkpoint lag, outbox/audit_outbox age, background_jobs age, and KYB scan queue age.",
            expectedOutcome:
              "All 6 checks report green under healthy load and trip keyed cases (platform.<id>) when thresholds are exceeded.",
          },
          {
            id: "act14-s03-c3",
            kind: "INVARIANT",
            label: "Audit storage, crypto & infra checks (journal_default_rows, cert_expiry, redis_unreachable, object_storage, backup)",
            detail:
              "Verify the 5 infrastructure checks inspect default-partition spillover rows, mTLS certificate renewal window, Redis ping health, object storage daemon health, and backup WAL health.",
            expectedOutcome:
              "All 5 infrastructure checks evaluate cleanly and surface actionable diagnostics on failure.",
          },
          {
            id: "act14-s03-c4",
            kind: "INVARIANT",
            label: "Audit money-path & comms checks (stale_unknown, refund_unscheduled, communication)",
            detail:
              "Verify the 3 domain checks detect aged UNKNOWN attempts, approved refunds without scheduled execution, and broken notification transport configuration.",
            expectedOutcome:
              "Money-path stalls and broken notification transports automatically raise keyed operator cases.",
          },
          {
            id: "act14-s03-c5",
            kind: "ROUTE",
            label: "Verify keyed deduplicated auto-open & source-cleared auto-resolve on /operator-cases",
            detail:
              "Trigger a controlled fault (e.g., temporarily stop a secondary daemon or seed a stale condition), wait one 60s tick to observe one keyed case open on /operator-cases, then restore health and wait another tick.",
            expectedOutcome:
              "Exactly one case opens per key (no duplicates across ticks) and auto-resolves with a system event once the source condition clears.",
          },
          {
            id: "act14-s03-c6",
            kind: "INVARIANT",
            label: "Verify meta check platform.monitor_check_failed:<id> behavior",
            detail:
              "Verify via unit/integration evidence or fault injection that 3 consecutive exceptions in a check raise platform.monitor_check_failed:<id> without crashing the worker loop.",
            expectedOutcome:
              "Error isolation keeps remaining 13 checks ticking while surfacing the broken check as a keyed operator case.",
          },
          {
            id: "act14-s03-c7",
            kind: "WORKER",
            label: "Inspect DedicatedPostgresLogSink & PostgresReplicaReadStore in-process timers",
            detail:
              "Check storage-engine diagnostics and response headers (x-pg-served-by, x-pg-min-lsn) on replica-routed endpoints (GET /api/v1/merchants, global search).",
            expectedOutcome:
              "DedicatedPostgresLogSink batches logs asynchronously without blocking HTTP latency; PostgresReplicaReadStore probes replica lag and falls back to primary when lag exceeds threshold or read-after-write LSN is unmet.",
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
          note: "PlatformMonitorWorker is native in pg-workers with trait-injected probes; Rust read routes use the replica-aware read pool (`routes::common::read_pool`, DEV-076).",
          deviationIds: ["DEV-076"],
        },
      },
      {
        id: "act14-s04",
        actId: "act-14",
        sceneTitle: "Scene 14.4 — Multi-Year Synthetic History & Production Kill-Switch Gate",
        title: "Multi-Year Synthetic Seeder & 5-Layer Production Safety Gate",
        narrative:
          "Run and audit the deterministic multi-year synthetic seeder (COMPACT profile) from the Data Lab / CLI, verify every layer of the 5-layer SeederSafetyGate fails closed when misconfigured, trace all 9 chronological generators across Libyan market seasonality, validate 78 FK edges and 0.0000 ledger drift via postSeedAudit, and prove idempotent skip via the platform_settings completion marker.",
        portal: "cli-backend",
        routePath: "backend-rs/bins/core-rs/src/synthetic_seed",
        persona: "PLATFORM_SRE / QA_LEAD (Local CLI)",
        requiredAuthorities: ["CLI_LOCAL_OPERATOR"],
        estimatedMinutes: 12,
        learning: {
          whyItExists:
            "Generates 3.5–4 years of realistic Libyan payment-gateway history (Ramadan/Eid peaks, salary spikes, Friday prayer windows, disputes, AML holds, reconciliation sweeps, and Vault-encrypted KYB files) so every portal screen and benchmark is tested against production-like volume while guaranteeing the seeder can never touch production.",
          underTheHood:
            "SeederSafetyGate runs 5 fail-closed checks before allocating context. Nine chronological generators populate 56 in-memory collections (50 written in topological FK order across 78 FK edges), sync transactions to Fake Rails, upload encrypted KYB/statement objects through pgos1 Vault, run postSeedAudit verifying 0 invariant violations and 0.0000 drift, and stamp a completion marker in platform_settings.",
          keyInvariants: [
            "All 5 SeederSafetyGate checks must pass: IS_TEST_SERVER=true, FAKE_RAILS_ENABLED=true, FAKE_RAILS_ALLOW_IN_PRODUCTION=true (in prod NODE_ENV), FAKE_RAILS_ALLOWED_HOSTS covering all gateway_environments.baseUrls, and a live 10s seeder handshake",
            "Profiles scale deterministically: COMPACT (65 merchants / 15k attempts / 3.5y), STANDARD (250 / 120k / 3.5y), STRESS (1,200 / 500k / 4.0y)",
            "postSeedAudit proves 0 database/invariant violations and exact 0.0000 ledger drift across all 19 audited tables",
            "Re-running with the same SYNTHETIC_SEED_KEY is cleanly skipped via the platform_settings completion marker",
          ],
          guideRefs: [
            "project-design/parts/01-core-back/10-synthetic-seeder.md",
          ],
          academyRefs: ["track-platform-ops"],
          watchOutFor: [
            "SeederSafetyGate verifies test flags and gateway hosts, not DATABASE_URL hostname directly—always confirm target DB before running",
            "Bulk writer is non-transactional across 50 tables; use a clean or namespaced seed key for fresh runs",
          ],
        },
        checks: [
          {
            id: "act14-s04-c1",
            kind: "INVARIANT",
            label: "Verify all 5 layers of SeederSafetyGate fail closed",
            detail:
              "Confirm the seeder refuses to run if any of IS_TEST_SERVER, FAKE_RAILS_ENABLED, FAKE_RAILS_ALLOW_IN_PRODUCTION (under NODE_ENV=production), FAKE_RAILS_ALLOWED_HOSTS, or the live POST /portal-api/internal/seeder-handshake fails.",
            expectedOutcome:
              "Each violated layer aborts immediately with its typed error (SEEDER_BLOCKED_NOT_TEST_SERVER, SEEDER_BLOCKED_FAKE_RAILS_DISABLED, etc.) before writing a single row.",
          },
          {
            id: "act14-s04-c2",
            kind: "API",
            label: "Execute COMPACT profile via cli-seed-synthetic-compact",
            detail:
              "Run the COMPACT synthetic seeder profile (65 merchants, 8,500 links, 15,000 attempts, 3.5 years) against the test PostgreSQL 18 + Fake Rails stack.",
            expectedOutcome:
              "All 9 generators (01_adminAndStaff through 09_operatorCases) complete deterministically, syncing transactions to Fake Rails and staging encrypted KYB/statement blobs.",
          },
          {
            id: "act14-s04-c3",
            kind: "INVARIANT",
            label: "Verify topological FK order (50 written collections / 78 FK edges)",
            detail:
              "Confirm bulkDataWriter commits all 50 writable collections cleanly without FK constraint violations, including circular dispute/adjustment linking and monthly journal_lines partitions.",
            expectedOutcome:
              "Zero PostgreSQL FK or CHECK constraint errors across all 78 edges.",
          },
          {
            id: "act14-s04-c4",
            kind: "INVARIANT",
            label: "Inspect postSeedAudit report (0 violations, 0.0000 drift)",
            detail:
              "Read the final postSeedAudit output comparing in-memory expectations against real PostgreSQL totals and shard invariants.",
            expectedOutcome:
              "postSeedAudit prints 0 invariant violations, 0 DB violations, maker != checker on all approvals, and exact 0.0000 ledger drift.",
          },
          {
            id: "act14-s04-c5",
            kind: "INVARIANT",
            label: "Verify COMPACT / STANDARD / STRESS profile definitions & Tripoli seasonality",
            detail:
              "Inspect generated timestamps and volume curves across Ramadan (1.8x), Eid trough (0.55x), Friday prayer skip (11:30–14:30 Tripoli), and salary spikes (1.35x).",
            expectedOutcome:
              "Attempt timestamps reflect Africa/Tripoli business hours and seasonal multipliers accurately.",
          },
          {
            id: "act14-s04-c6",
            kind: "INVARIANT",
            label: "Confirm idempotent completion marker in platform_settings",
            detail:
              "Re-invoke the seeder with the exact same SYNTHETIC_SEED_KEY and observe platform_settings marker detection.",
            expectedOutcome:
              "Second run detects the completed marker in platform_settings and exits cleanly without duplicating rows.",
          },
        ],
        apis: [
          "POST /portal-api/internal/seeder-handshake",
          "POST /portal-api/internal/seeder-sync",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-seed-synthetic-compact", "cli-seed-fake-rails"],
        rustParity: {
          status: "EXACT",
          note: "core-rs seed synthetic ports all 9 generators, all 56 collections, Vault/Fake Rails/KYB/statement enrichment, and real-SQL post-seed audit with 0.0000 drift (DEV-087/DEV-090).",
        },
      },
    ],
  },
  {
    id: "act-15",
    number: 15,
    title: "Mastery & Certification — Interactive Guide v2, Employee Academy, Merchant Guide & Offline Companion",
    subtitle:
      "137 interactive articles, 5 decimal.js simulators, 16 browser-graded labs, server-graded certification exams, public certificate verification, and offline Android companion parity",
    chapterTag: "Chapter XV · Knowledge & Certification",
    storyPrologue:
      "Institutional payment operations fail when staff memorize folklore instead of exact state machines, accounting equations, and compliance rules. In this act you explore the 14-book Admin Interactive Guide v2 and all 5 decimal.js simulators, complete lessons, browser-graded labs, and a server-graded certification exam in the Employee Academy, verify and revoke certificates across the public verifier and SECURITY_ADMIN team console, and validate both the Merchant Developer Studio and the offline Android Companion snapshot integrity.",
    storyEpilogue:
      "You have validated the entire training and certification ecosystem across admin-front, merchant-front, checkout-front, and companion-app—including optimistic concurrency progress syncing, zero official exam-bank leakage into the offline APK, and instant public certificate revocation.",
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
        sceneTitle: "Scene 15.1 — Admin Interactive Guide v2 & All 5 decimal.js Simulators",
        title: "Admin Interactive Guide v2 & All 5 decimal.js Simulators",
        narrative:
          "Tour Admin Interactive Guide v2 across its 14 books, 137 articles with inline glossary popovers and read-sync, 154 glossary terms, 32 operational playbooks, 25 safeguard cards (111 checks), 140 edge cases (A–I), and execute live scenarios in all 5 client-side decimal.js simulators.",
        portal: "admin-front",
        routePath: "/guide",
        persona: "STAFF_LEARNER (Any Authenticated Admin Staff)",
        requiredAuthorities: [],
        estimatedMinutes: 12,
        learning: {
          whyItExists:
            "Embeds canonical, versioned domain documentation, pre-action safeguard checklists, and interactive math/crypto/state-machine sandboxes directly inside the admin portal.",
          underTheHood:
            "Compiled content JSON under admin-front/src/content/guide/generated/ drives 14 books, 137 articles, 154 glossary terms, 32 playbooks, 25 safeguard cards (111 items), and 140 edge cases. All 5 simulators run locally in the browser using decimal.js (zero floating-point drift) mirroring core-rs's exact transform, crypto, ledger, visible-rails, and attempt-state rules.",
          keyInvariants: [
            "Exact compiled corpus counts: 14 books, 137 articles, 154 glossary terms, 32 playbooks, 25 safeguard cards (111 checks), 140 edge cases",
            "All money calculations inside LedgerExplorer and TransformSandbox use decimal.js, never IEEE-754 floats",
            "Article read-state syncs with backend user progress without blocking offline/local navigation",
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
            label: "Browse /guide, /guide/book/:bookId & /guide/a/:articleId",
            detail:
              "Verify all 14 books and sample from the 137 articles; hover/click inline glossary popovers and confirm article read-sync marks completion.",
            expectedOutcome:
              "All 14 books and articles render cleanly with working inline glossary popovers and persisted read-sync checkmarks.",
          },
          {
            id: "act15-s01-c2",
            kind: "ROUTE",
            label: "Search 154 glossary terms on /guide/glossary",
            detail:
              "Open /guide/glossary, filter by search term and category, and deep-link to a specific term (/guide/glossary/:slug).",
            expectedOutcome:
              "All 154 terms filter instantaneously and deep-links scroll/highlight the exact term definition.",
          },
          {
            id: "act15-s01-c3",
            kind: "ROUTE",
            label: "Inspect 32 operational playbooks on /guide/playbook",
            detail:
              "Open /guide/playbook and step through operational incident/situation playbooks.",
            expectedOutcome:
              "All 32 situation playbooks display decision trees, required authorities, and linked portal routes.",
          },
          {
            id: "act15-s01-c4",
            kind: "ROUTE",
            label: "Audit 25 safeguard cards (111 checks) on /guide/cards",
            detail:
              "Open /guide/cards and inspect safeguard cards from sg-approve-request through sg-place-legal-hold.",
            expectedOutcome:
              "All 25 safeguard cards and their 111 individual checklist items render with severity badges and action context.",
          },
          {
            id: "act15-s01-c5",
            kind: "ROUTE",
            label: "Filter 140 edge cases (A–I) on /guide/edge-cases",
            detail:
              "Open /guide/edge-cases and filter across categories A through I (concurrency, ledger, AML, webhooks, expiry, etc.).",
            expectedOutcome:
              "All 140 cataloged edge cases display expected system invariant and failure behavior.",
          },
          {
            id: "act15-s01-c6",
            kind: "UI_BUTTON",
            label: "Exercise TransformSandbox & CryptoLab on /guide/tools",
            detail:
              "Run decimal/string/date transform chains in TransformSandbox and canonical HMAC/SHA-256 signing vectors in CryptoLab.",
            expectedOutcome:
              "TransformSandbox evaluates decimal.js precision accurately; CryptoLab outputs exact deterministic signatures.",
          },
          {
            id: "act15-s01-c7",
            kind: "UI_BUTTON",
            label: "Exercise LedgerExplorer, VisibleRailsExplainer & AttemptStateExplorer",
            detail:
              "Simulate balanced double-entry postings in LedgerExplorer, route health/canary filtering in VisibleRailsExplainer, and valid/invalid state transitions in AttemptStateExplorer.",
            expectedOutcome:
              "LedgerExplorer enforces DR == CR to 4dp; VisibleRailsExplainer explains exclusion reasons; AttemptStateExplorer highlights legal vs illegal transitions including point-of-no-return.",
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
          note: "Guide content is compiled client-side JSON and progress sync routes are fully ported in core-rs.",
        },
      },
      {
        id: "act15-s02",
        actId: "act-15",
        sceneTitle: "Scene 15.2 — Employee Academy: Lessons, 16 Labs & Server-Graded Exams",
        title: "Employee Academy — Tracks, Lessons, 16 Browser-Graded Labs & Server-Graded Certification Exams",
        narrative:
          "Progress through the Employee Academy's 8 tracks, 11 modules, 51 lessons (102 checks), and 16 browser-graded labs (92 tasks across 6 interactive kinds), verify optimistic concurrency (baseRev) on progress saves, complete a server-graded certification exam (eligibility, 3 integrity acknowledgements, server timer, 80% pass / 0 critical missed / 30m fail cooldown), and inspect the 11 live staging drills on /academy/help.",
        portal: "admin-front",
        routePath: "/academy",
        persona: "STAFF_LEARNER (Any Authenticated Admin Staff)",
        requiredAuthorities: [],
        estimatedMinutes: 16,
        learning: {
          whyItExists:
            "Certifies operational staff before granting high-privilege production responsibilities, ensuring critical safety rules (maker-checker, tipping-off prohibition, point-of-no-return, ledger immutability) are never missed.",
          underTheHood:
            "Progress syncs via GET/PUT /api/v1/academy/progress with optimistic concurrency (`baseRev` mismatch returns 409). Labs grade 92 deterministic tasks locally against lab-vectors.json. Certification exams pull randomized questions from a server-only 224-question pool (44 critical); passing requires >= 80% overall AND 0 critical questions missed, with a 30-minute cooldown on failed attempts.",
          keyInvariants: [
            "8 tracks, 11 modules, 51 lessons (102 checks), 16 labs (92 tasks across 6 kinds), 8 exams, 11 live staging drills",
            "PUT /academy/progress enforces optimistic concurrency via baseRev (409 on stale revision)",
            "Official 224-question exam bank never leaves core-rs before POST .../start and answer keys are never sent to the browser",
            "Passing an exam requires score >= 80% AND criticalMissed === 0; failure imposes a 30-minute cooldown",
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
            label: "Navigate 8 tracks, 11 modules & 51 lessons (/academy/tracks -> /lesson/:id)",
            detail:
              "Open /academy, drill into /academy/tracks -> /academy/track/:trackId -> /academy/module/:moduleId -> /academy/lesson/:lessonId and answer embedded knowledge checks.",
            expectedOutcome:
              "All 8 tracks, 11 modules, 51 lessons, and 102 checks load with accurate completion percentages.",
          },
          {
            id: "act15-s02-c2",
            kind: "UI_BUTTON",
            label: "Complete interactive browser-graded labs across the 6 task kinds",
            detail:
              "Open /academy/lab/:labId across representative labs from the 16-lab / 92-task catalog and submit answers for deterministic local grading.",
            expectedOutcome:
              "Browser grades each task against lab-vectors.json, showing exact feedback and recording lab completion.",
          },
          {
            id: "act15-s02-c3",
            kind: "API",
            label: "Verify optimistic concurrency baseRev on GET/PUT /academy/progress",
            detail:
              "Save progress normally (observing rev increment), then submit a PUT /api/v1/academy/progress with a stale baseRev.",
            expectedOutcome:
              "Valid baseRev updates cleanly and returns new rev; stale baseRev fails closed with HTTP 409 conflict so two tabs cannot clobber each other.",
          },
          {
            id: "act15-s02-c4",
            kind: "DIALOG",
            label: "Check exam eligibility & accept all 3 integrity acknowledgements",
            detail:
              "Open /academy/exam/:examId, verify GET .../eligibility reports prerequisite status, and check all 3 integrity acknowledgements before Start Exam activates.",
            expectedOutcome:
              "Start button stays disabled until eligible AND all 3 integrity checkboxes are confirmed.",
          },
          {
            id: "act15-s02-c5",
            kind: "API",
            label: "Start timed exam & test server-side grading (80% pass, 0 critical missed, 30m cooldown)",
            detail:
              "Call POST .../start, observe server-issued question set and countdown timer, then submit answers via POST .../submit (testing both a failing/critical-miss attempt triggering 30m cooldown and a passing >=80% / 0-critical attempt).",
            expectedOutcome:
              "Missing any critical question fails the exam regardless of raw score and enforces a 30-minute cooldown; >=80% with 0 critical missed issues a signed certificate badge.",
          },
          {
            id: "act15-s02-c6",
            kind: "ROUTE",
            label: "Inspect all 11 live staging drills on /academy/help",
            detail:
              "Navigate to /academy/help and review the 11 guided staging drills.",
            expectedOutcome:
              "All 11 drills render with step-by-step staging instructions and verification checklists.",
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
          note: "pg-domain-academy and core-rs admin_academy routes implement identical baseRev concurrency, exam eligibility/start/submit scoring, critical-miss fail rule, and 30m cooldown.",
        },
      },
      {
        id: "act15-s03",
        actId: "act-15",
        sceneTitle: "Scene 15.3 — Public Certificate Verification & Team Governance",
        title: "Public Certificate Verification & SECURITY_ADMIN Team Governance",
        narrative:
          "Open an earned formal certificate on /academy/certificate/:badgeId, verify its opaque publicId anonymously on checkout-front (/verify/certificate/:publicId), then switch to a SECURITY_ADMIN account on /academy/team to inspect team compliance, export CSV/XLSX, and revoke a certificate—confirming immediate flip to 'revoked' on the public verifier.",
        portal: "admin-front",
        routePath: "/academy/team",
        persona: "SECURITY_ADMIN + Unauthenticated Public Verifier",
        requiredAuthorities: ["security:read", "security:write"],
        estimatedMinutes: 10,
        learning: {
          whyItExists:
            "Allows regulators, auditors, and partner banks to verify staff certifications via an unauthenticated public link without exposing internal staff PII, while giving Security Admins instant revocation power.",
          underTheHood:
            "Each passed certification exam mints a certificate with an opaque publicId. checkout-front's /verify/certificate/:publicId calls the unauthenticated public verification endpoint returning only { status: 'valid' | 'expired' | 'revoked', holderName, trackTitle, issuedAt, expiresAt }. /academy/team is gated to SECURITY_ADMIN and provides CSV/XLSX roster export plus POST /academy/certificates/:identifier/revoke.",
          keyInvariants: [
            "Public verification requires zero authentication and leaks no staff email, userId, or internal role",
            "/academy/team is strictly restricted to SECURITY_ADMIN (403 for non-Security-Admin staff)",
            "Revoking a certificate takes effect immediately on the public verifier (valid -> revoked) and writes an audit_log entry",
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
            label: "Render printable formal certificate on /academy/certificate/:badgeId",
            detail:
              "Open an earned certificate at /academy/certificate/:badgeId and verify badge metadata, opaque publicId, issue/expiry dates, and print layout.",
            expectedOutcome:
              "Certificate displays holder name, track title, badge ID, opaque publicId, and clean A4 printable styling.",
          },
          {
            id: "act15-s03-c2",
            kind: "ROUTE",
            label: "Verify opaque publicId without auth on checkout-front /verify/certificate/:publicId",
            detail:
              "Open checkout-front at /verify/certificate/:publicId in an incognito/logged-out browser tab.",
            expectedOutcome:
              "Public verifier returns status 'valid' with certificate summary and zero internal PII or auth prompts; unknown IDs return safe not-found state.",
          },
          {
            id: "act15-s03-c3",
            kind: "INVARIANT",
            label: "Enforce SECURITY_ADMIN gate on /academy/team",
            detail:
              "Attempt to access /academy/team as a non-SECURITY_ADMIN staff user, then open it as SECURITY_ADMIN.",
            expectedOutcome:
              "Non-SECURITY_ADMIN receives 403 / access denied; SECURITY_ADMIN loads the full staff certification matrix.",
          },
          {
            id: "act15-s03-c4",
            kind: "UI_BUTTON",
            label: "Export Team Governance table to CSV/XLSX",
            detail:
              "Click Export on /academy/team to download the team progress and certification roster.",
            expectedOutcome:
              "Valid CSV/XLSX downloads with staff names, tracks completed, exam status, and certificate expiry dates.",
          },
          {
            id: "act15-s03-c5",
            kind: "DIALOG",
            label: "Revoke certificate & confirm immediate 'revoked' flip on public verifier",
            detail:
              "Click Revoke on a valid certificate (POST /api/v1/academy/certificates/:identifier/revoke) with a reason, then reload checkout-front /verify/certificate/:publicId.",
            expectedOutcome:
              "Revocation succeeds immediately and public verifier flips from 'valid' to 'revoked' (and accurately reports 'expired' for past-expiry certificates).",
          },
          {
            id: "act15-s03-c6",
            kind: "INVARIANT",
            label: "Verify revocation audit trail & zero PII leak across public responses",
            detail:
              "Inspect /audit-logs for the certificate revocation entry and inspect the raw JSON payload returned by GET /api/v1/academy/verify/:publicId.",
            expectedOutcome:
              "Immutable audit_log row records revoking SECURITY_ADMIN, certificate identifier, and reason; public verifier JSON omits staff email, userId, and role list.",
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
          note: "Public certificate verification, SECURITY_ADMIN team table, and immediate revocation are fully ported in core-rs.",
        },
      },
      {
        id: "act15-s04",
        actId: "act-15",
        sceneTitle: "Scene 15.4 — Merchant Guide, Developer API Studio & Offline Android Companion",
        title: "Merchant Guide, Developer API Studio & Offline Android Companion",
        narrative:
          "Explore the Merchant Portal Guide (First-5 onboarding checklist, 10 Ops chapters M-01..M-10, 5 Dev chapters D-01..D-05, decimal.js MerchantFeeCalculator, 4-language Code Generator for TS/PHP/Python/cURL, and Standard Webhooks 6-check workbench), then run the Offline Android Companion content check confirming snapshot parity and zero leakage of the 224-question official exam bank.",
        portal: "merchant-front",
        routePath: "/portal/guide",
        persona: "MERCHANT_DEVELOPER + Companion App Release Engineer",
        requiredAuthorities: [],
        estimatedMinutes: 12,
        learning: {
          whyItExists:
            "Reduces merchant integration time with copy-pasteable 4-language SDK snippets, exact fee previews, and live Standard Webhooks signature verification, while giving field staff an offline Android Guide + Academy companion with zero exam-answer leakage.",
          underTheHood:
            "merchant-front ships M-01..M-10 and D-01..D-05 chapters plus browser-side decimal.js fee calculators and Standard Webhooks verifiers. companion-app compiles a signed canonical content snapshot from admin-front content, strictly stripping the 224-question official exam pool (keeping only practice questions), and supports Ed25519-verified OTA content updates.",
          keyInvariants: [
            "MerchantFeeCalculator computes exact LYD commission and net settlement via decimal.js (no floating point)",
            "Code Generator produces valid TypeScript, PHP, Python, and cURL requests matching live merchant-edge contracts",
            "Standard Webhooks workbench verifies all 6 checks (headers, base64 secret, timestamp skew, HMAC-SHA256 signature, constant-time compare, multi-signature rotation)",
            "companion-app bun run content:check proves snapshot SHA-256 parity and ZERO presence of the 224-question official exam bank",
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
            label: "Verify First-5 checklist & 10 Ops chapters (M-01..M-10) on /portal/guide",
            detail:
              "Open /portal/guide, review the First-5 onboarding checklist, and navigate across all 10 merchant operations chapters M-01 through M-10.",
            expectedOutcome:
              "All 10 Ops chapters render cleanly in EN and AR with deep links to corresponding merchant portal screens.",
          },
          {
            id: "act15-s04-c2",
            kind: "ROUTE",
            label: "Verify 5 Developer chapters (D-01..D-05) on /portal/guide/developers",
            detail:
              "Open /portal/guide/developers and inspect API auth, payment link creation, webhooks, idempotency, and sandbox testing chapters D-01..D-05.",
            expectedOutcome:
              "All 5 Dev chapters display accurate endpoint paths, headers, and error envelopes.",
          },
          {
            id: "act15-s04-c3",
            kind: "UI_BUTTON",
            label: "Run MerchantFeeCalculator with decimal.js precision",
            detail:
              "Test LYD amounts (including fractional dirhams like 125.750 LYD), MERCHANT vs CUSTOMER fee bearer modes, and min/max caps.",
            expectedOutcome:
              "Gross, fee, VAT/commission split, and net wallet credit reconcile to 0.0000 drift using decimal.js.",
          },
          {
            id: "act15-s04-c4",
            kind: "UI_BUTTON",
            label: "Switch 4-language Code Generator (TS / PHP / Python / cURL)",
            detail:
              "Toggle between TypeScript, PHP, Python, and cURL tabs in the Developer API Studio and copy snippets.",
            expectedOutcome:
              "All 4 languages generate syntactically valid code with Idempotency-Key and Bearer token headers.",
          },
          {
            id: "act15-s04-c5",
            kind: "INVARIANT",
            label: "Validate Standard Webhooks 6-check workbench",
            detail:
              "Paste a sample webhook payload, whsec_ secret, webhook-id, webhook-timestamp, and webhook-signature header into the workbench and test valid, tampered, and expired-timestamp cases.",
            expectedOutcome:
              "All 6 Standard Webhooks checks pass on valid payloads and identify the exact failed check on tampered or stale timestamps.",
          },
          {
            id: "act15-s04-c6",
            kind: "PARITY",
            label: "Run cli-verify-companion (content:check + zero 224-question exam leak)",
            detail:
              "Execute cd companion-app && bun run content:check (via Data Lab cli-verify-companion) and inspect offline routes (/today, /guide, /academy, /academy/practice-exam, /search, /settings).",
            expectedOutcome:
              "content:check exits 0 confirming canonical snapshot parity, ZERO official 224-question exam-bank files in the bundle, and valid Ed25519 OTA verification pipeline.",
          },
        ],
        apis: [],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-verify-companion"],
        rustParity: {
          status: "CLI_GATE",
          note: "Static frontend content and companion-app offline bundle verified by bun run content:check & companion-app unit/build suite.",
        },
      },
    ],
  },
  {
    id: "act-16",
    number: 16,
    title: "The Rust/ntex Crucible — Stack Verification, Golden Vectors & Go-Live Sign-Off",
    subtitle:
      "Automated codegen & route-policy gates, frozen cryptographic/decimal golden vectors, pgctl-managed deploy with live-shadow smoke, and full deviation & SERVER_PDF boundary sign-off",
    chapterTag: "Chapter XVI · Rust Stack Crucible",
    storyPrologue:
      "Go-live demands mathematical proof—not guesswork—that the Rust/ntex backend (core-rs, 3 edges, backup-daemon-rs, object-storage-daemon-rs, fake-rails-rs) honours its documented contracts byte-for-byte on money, cryptography, routing, and persistence. In this final act you run every automated codegen, route-policy, golden-vector, and transcript gate; validate the single pgctl-managed Rust deployment and its live-shadow smoke run; and conduct the formal audit sign-off across all 9 accepted behavioral notes and the single intentional SERVER_PDF 501 boundary.",
    storyEpilogue:
      "Congratulations—you have completed the full 17-act Payment Gateway UAT journey! Every portal route, 70 story steps, 485 sub-checks, 33 background workers/timers, 26 AI/regulatory transcripts, 25 safeguard cards, 27 Data Lab actions, 9 Evolution v2 features, 148 golden vectors, and 10 documented codebase bugs have been systematically verified and captured in your final UAT Sign-Off Report.",
    personas: [
      "PRINCIPAL_ENGINEER (Rust Stack Verification Auditor)",
      "RELEASE_MANAGER (Go-Live Sign-Off Authority)",
    ],
    estimatedMinutes: 45,
    steps: [
      {
        id: "act16-s01",
        actId: "act-16",
        sceneTitle: "Scene 16.1 — Automated Codegen, Route Inventory & 148 Golden Vector Gates",
        title: "Automated Codegen, Route Inventory & 148 Golden Vector Gates",
        narrative:
          "Run all four deterministic verification gates from the Data Lab / CLI: `core-rs schema codegen --check` against live PostgreSQL 18, `core-rs routes check` against routes-policy.json, the SHA-256 golden-vector manifest, and the byte-exact report transcript test, alongside workspace fmt, clippy and cargo test.",
        portal: "cli-backend",
        routePath: "backend-rs/tools",
        persona: "PRINCIPAL_ENGINEER (Local CLI)",
        requiredAuthorities: ["CLI_LOCAL_OPERATOR"],
        estimatedMinutes: 15,
        learning: {
          whyItExists:
            "Catches silent drift from the frozen contracts at build time—from FNV-1a UTF-16 shard routing and HALF_UP Money4 rounding to pgos1 AES-GCM framing and canonical JSON key order.",
          underTheHood:
            "core-rs CLI gates compare generated pg-types metadata against live PostgreSQL introspection and the mounted router against routes-policy.json; backend-rs/tests/golden-vectors/MANIFEST.sha256 pins every frozen JSON vector, and Rust integration tests (inventory_parity, report_transcripts) replay them through pg-types, pg-crypto, and pg-objstore.",
          keyInvariants: [
            "Generated models, sqlx enums, metadata, and report catalog match live PostgreSQL 18 introspection",
            "Every mounted core-rs route has a routes-policy.json entry and the frozen route inventory (golden-vectors/route-inventory/routes.json) is never contradicted",
            "Every file listed in golden-vectors/MANIFEST.sha256 verifies OK (canonical, money, webhooks, vault, pgos1, cursor, api-token, audit-hash, and more)",
            "All 31 report-transcript artefacts match byte-for-byte",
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
            label: "Run cli-verify-codegen (pg-types vs live PostgreSQL)",
            detail:
              "Execute `cd backend-rs && cargo run -p core-rs -- schema codegen --check`.",
            expectedOutcome:
              "Exits 0 confirming Rust generated models, quoted sqlx enum types, metadata, and report catalog are 100% in sync with the migrated PostgreSQL 18 schema.",
          },
          {
            id: "act16-s01-c2",
            kind: "PARITY",
            label: "Run cli-verify-route-inventory (routes-policy.json coverage)",
            detail:
              "Execute `cd backend-rs && cargo run -p core-rs -- routes check`.",
            expectedOutcome:
              "Exits 0 confirming every mounted core-rs route carries a policy entry in bins/core-rs/routes-policy.json (authority, guard, audit class).",
          },
          {
            id: "act16-s01-c3",
            kind: "PARITY",
            label: "Run cli-verify-golden (SHA-256 manifest of frozen vectors)",
            detail:
              "Execute `cd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256`.",
            expectedOutcome:
              "Every manifest entry reports OK with zero mismatches; the Rust suites consuming them (Money4 HALF_UP, -0 normalization, canonical key order, pgos1 plaintextLength framing) stay green.",
          },
          {
            id: "act16-s01-c4",
            kind: "PARITY",
            label: "Run cli-verify-transcripts (31 byte-exact artefacts)",
            detail:
              "Execute `cd backend-rs && cargo test -p core-rs --test report_transcripts`.",
            expectedOutcome:
              "All 31 report/chrome transcripts, catalog JSONs, and migration prompt fixtures verify byte-identical.",
          },
          {
            id: "act16-s01-c5",
            kind: "PARITY",
            label: "Verify Rust workspace fmt, clippy (-D warnings) & cargo test",
            detail:
              "Confirm cd backend-rs && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace passes cleanly.",
            expectedOutcome:
              "Zero compiler/clippy warnings and 100% passing workspace test binaries (including golden suites, inventory_parity, and DB-gated suites when PostgreSQL 18 + Redis are available).",
          },
          {
            id: "act16-s01-c6",
            kind: "INVARIANT",
            label: "Verify project-design generator check passes",
            detail:
              "Run bun scripts/project-design/build.ts --check to ensure canonical design docs and appendices are clean.",
            expectedOutcome:
              "Exits 0 with zero stale generated design files.",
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
          note: "Primary automated CI verification gate suite for the Rust stack.",
        },
      },
      {
        id: "act16-s02",
        actId: "act-16",
        sceneTitle: "Scene 16.2 — pgctl Deployment, Worker Controls & Live-Shadow Smoke",
        title: "pgctl Deployment & Live-Shadow Smoke",
        narrative:
          "Validate the single Rust deployment managed by `pgctl` (`pgctl config validate`, `pgctl release build/verify`, `pgctl local up` + `pgctl local smoke`), verify worker controls (WORKER_DISABLED and the Workers Ops pause/resume surface), and execute the live-shadow smoke runner `bun backend-rs/tools/live/run.ts` against release binaries on a scratch PostgreSQL 18 + Redis.",
        portal: "cli-backend",
        routePath: "backend-rs/tools/live/run.ts",
        persona: "PRINCIPAL_ENGINEER (Local CLI)",
        requiredAuthorities: ["CLI_LOCAL_OPERATOR"],
        estimatedMinutes: 15,
        learning: {
          whyItExists:
            "Proves the exact release artefacts behave as documented before go-live: one signed, minisign-verified release per host, rendered from pgctl.toml, smoke-tested end to end over the real mTLS channels.",
          underTheHood:
            "pgctl renders configuration from pgctl.toml, builds/signs/verifies the tar.zst release, and supervises core-rs (Live :4000 / Sandbox :4005), the three edges, fake-rails-rs, object-storage-daemon-rs and backup-daemon-rs. WORKER_DISABLED removes selected core-rs workers at boot. tools/live/run.ts creates pgw_shadow* databases, applies the Rust migrators, generates an internal CA with openssl, starts the release binaries, waits for /health and drives collection.ts through the edges and internal mTLS channels, writing report.json / report.md.",
          keyInvariants: [
            "One core-rs per plane: Live :4000 and Sandbox :4005; edges on :4101/:4102/:4103",
            "WORKER_DISABLED removes listed workers from /health.workers; singleton workers hold a cluster lease so background_jobs drain exactly once",
            "Live-shadow responses match documented status codes, error envelopes, and Decimal money strings",
            "After the smoke run the ledger invariant holds: zero drift across gl_account_shards and balanced journal totals",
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
            label: "Verify pgctl local up / local smoke baseline health",
            detail:
              "Run `cargo run -p pgctl -- local up --profile full` then `cargo run -p pgctl -- local smoke`; confirm core (:4000/:4005), edges (:4101/:4102/:4103), fake-rails (:4104), backup (:4090), and object storage (:4095).",
            expectedOutcome:
              "Every listener answers 200 OK with expected service identity and PostgreSQL/Redis readiness; local smoke exits 0.",
          },
          {
            id: "act16-s02-c2",
            kind: "PARITY",
            label: "Verify signed release build & config validation",
            detail:
              "Run `cargo run -p pgctl -- config validate`, then `pgctl release build --out <dir>`, `pgctl release sign` and `pgctl release verify` on the produced archive.",
            expectedOutcome:
              "Config validation reports zero findings; the archive, manifest, SBOM and minisign signature verify cleanly.",
          },
          {
            id: "act16-s02-c3",
            kind: "WORKER",
            label: "Verify WORKER_DISABLED & Workers Ops pause controls",
            detail:
              "Boot one core-rs node with WORKER_DISABLED=BackgroundJobWorker and pause/resume a worker (pausedUntil) from System → Jobs & Outbox → Runtime Workers.",
            expectedOutcome:
              "The node omits BackgroundJobWorker from /health.workers, another node drains queued jobs exactly once, and the paused worker resumes at pausedUntil.",
          },
          {
            id: "act16-s02-c4",
            kind: "PARITY",
            label: "Execute live-shadow smoke (cli-live-shadow-smoke)",
            detail:
              "Run `bun backend-rs/tools/live/run.ts` (optionally `--only health,guards,admin,merchant,checkout,object-storage`) against release binaries in backend-rs/target/release.",
            expectedOutcome:
              "report.md shows every request in the matrix green with zero unexpected status, error-code, header, or JSON payload failures.",
          },
          {
            id: "act16-s02-c5",
            kind: "PARITY",
            label: "Verify post-smoke ledger & outbox invariants (gl_account_shards, journal totals, outbox)",
            detail:
              "With `--keep-db`, inspect the pgw_shadow* databases: gl_account_shards balances, journal_entries/journal_lines totals, and outbox_events topics/payloads.",
            expectedOutcome:
              "Zero balance drift, journal postings matching the documented templates, and outbox event envelopes matching the documented event catalogue.",
          },
          {
            id: "act16-s02-c6",
            kind: "INVARIANT",
            label: "Confirm non-money and money-path mTLS & error-redaction boundaries",
            detail:
              "Verify core-rs and the edges reject unauthenticated/wrong-CN mTLS requests with 403 and strip PAN/CVV/secrets from error envelopes and logs.",
            expectedOutcome:
              "Every service fails closed on security boundaries with no secret material in responses or logs.",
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
          note: "Verified by pgctl local smoke and the live-shadow runner backend-rs/tools/live/run.ts against the release binaries.",
        },
      },
      {
        id: "act16-s03",
        actId: "act-16",
        sceneTitle: "Scene 16.3 — Complete Deviation & 501 Boundary Audit & Final UAT Sign-Off",
        title: "Full Deviation & 501 Boundary Sign-Off",
        narrative:
          "Conduct the formal go-live audit reviewing every accepted behavioral note (DEV-019, DEV-037, DEV-046, DEV-047, DEV-049, DEV-050, DEV-053, DEV-063, DEV-076) and the single intentional SERVER_PDF 501 boundary, then export the final UAT Studio Sign-Off Report.",
        portal: "cli-backend",
        routePath: "backend-rs/DEVIATIONS.md",
        persona: "PRINCIPAL_ENGINEER + RELEASE_MANAGER",
        requiredAuthorities: ["CLI_LOCAL_OPERATOR"],
        estimatedMinutes: 15,
        learning: {
          whyItExists:
            "Ensures zero surprises in production cutover: every accepted Rust behavioral note and the single intentional SERVER_PDF 501 boundary are explicitly acknowledged, verified to fail closed safely, and signed off in the exported UAT report.",
          underTheHood:
            "backend-rs/DEVIATIONS.md documents every accepted Rust behavioral note. Every approval subject, the AI Spec Importer, Regulatory Studio authoring and the report engine are implemented natively; only SERVER_PDF intentionally returns 501.",
          keyInvariants: [
            "All 9 accepted behavioral notes (DEV-019, DEV-037, DEV-046, DEV-047, DEV-049, DEV-050, DEV-053, DEV-063, DEV-076) are reviewed with known mitigations",
            "Every approval subject executes natively in pg-gov-exec; unknown subjects fail closed with 409 NO_EXECUTABLE_SUBJECT",
            "AI Spec Importer and Regulatory Studio authoring are native; only SERVER_PDF fails closed with a typed 501",
            "Final UAT Studio report captures verdicts across all 17 Acts, 70 steps, 485 checks, 33 workers/timers, 26 transcripts, 25 safeguard cards, 27 Data Lab actions, 9 Evolution features, and 10 known bugs",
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
            label: "Audit routing, read-model & ledger deviations (DEV-019, DEV-037, DEV-063)",
            detail:
              "Review DEV-019 (mounted resolver supports EFFECTIVE_COST/STRICT_PRIORITY/WEIGHTED; the pure crate stays weight+id), DEV-037 (OutboxRelayWorker writes the rm_* projection in the relay transaction), and DEV-063 (raw-SQL-only ledger, always currency-scoped, CAS shard repair).",
            expectedOutcome:
              "Risk assessment confirmed: money integrity is preserved and the accepted implementation notes are documented.",
          },
          {
            id: "act16-s03-c2",
            kind: "PARITY",
            label: "Audit Fake Rails & Backup Daemon deviations (DEV-046, DEV-047, DEV-049, DEV-050)",
            detail:
              "Review DEV-046 (Fake Rails real TCP reset, optional TLS/mTLS, HMAC control auth), DEV-047 (numeric XLSX amount/fee cells), DEV-049 (backup engines and S3/SSH tiers implemented), and DEV-050 (continuous pg_receivewal and object-storage copy/KEK escrow implemented).",
            expectedOutcome:
              "All four operational boundaries are confirmed working as documented and acceptable for staged rollout.",
          },
          {
            id: "act16-s03-c3",
            kind: "PARITY",
            label: "Audit Edge & Input-Validation deviations (DEV-053, DEV-076)",
            detail:
              "Review DEV-053 (admin-edge byte-for-byte relay, flat query parsing, post-auth multipart) and DEV-076 (malformed UUIDs return typed 404/400 instead of an untyped 500; replica-safe reads use the read pool).",
            expectedOutcome:
              "Confirmed safe, documented behaviors covered by the edge contract tests.",
          },
          {
            id: "act16-s03-c4",
            kind: "PARITY",
            label: "Audit native approval execution across every subject family",
            detail:
              "Approve representative commerce, finance, compliance, storage, gateway and Evolution subjects in Rust and inspect the resulting entity states, audit rows and approval rows.",
            expectedOutcome:
              "Every subject executes atomically with maker ≠ checker enforcement; an unknown subject returns 409 NO_EXECUTABLE_SUBJECT with zero mutation.",
          },
          {
            id: "act16-s03-c5",
            kind: "PARITY",
            label: "Audit AI Spec Importer, Regulatory Studio & SERVER_PDF boundaries",
            detail:
              "Confirm the gateway AI transcript/verify/import routes, Regulatory Studio XSD/XLSX/DOCX authoring and output routes, and RUST-501-SERVER-PDF behave as documented.",
            expectedOutcome:
              "The importer and Regulatory Studio are native; only SERVER_PDF returns 501 SERVER_PDF_NOT_CONFIGURED with zero state corruption.",
          },
          {
            id: "act16-s03-c6",
            kind: "INVARIANT",
            label: "Cross-check all 10 known codebase bugs (BUG-01..BUG-10) in Coverage Matrix",
            detail:
              "Review the UAT Studio Coverage Matrix Known Bugs tab to confirm each documented codebase defect was observed/accounted for rather than misdiagnosed as a test failure.",
            expectedOutcome:
              "All 10 real codebase bugs are documented with stack impact (BOTH / BACKEND_ONLY / FRONTEND_ONLY).",
          },
          {
            id: "act16-s03-c7",
            kind: "UI_BUTTON",
            label: "Export Final UAT Studio Sign-Off Report",
            detail:
              "Click Export Sign-Off Report in UAT Studio to generate the complete JSON/Markdown UAT dossier for this session.",
            expectedOutcome:
              "Exported report contains per-act/per-step verdicts, notes, timestamps, active stack profile, coverage percentages, and deviation sign-off summary.",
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
          note: "Final governance sign-off step explicitly auditing all 9 accepted Rust behavioral notes and the single intentional SERVER_PDF 501 boundary.",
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
        knownBugIds: ["BUG-01", "BUG-02", "BUG-03", "BUG-04", "BUG-05", "BUG-06", "BUG-07", "BUG-08", "BUG-09", "BUG-10"],
      },
    ],
  },
];
