import type { StoryAct } from "./types";

export const ACTS_01_04: StoryAct[] = [
  // ===========================================================================
  // ACT 1 — Awakening the Cluster: Boot Gates, Auth & Shell Mastery
  // ===========================================================================
  {
    id: "act-01",
    number: 1,
    title: "Awakening the Cluster — Boot Gates, Auth & Shell Mastery",
    subtitle: "Zero-trust topology, mTLS 1.3 CN binding, admin MFA authentication, shell telemetry, and maker-checker staff governance",
    chapterTag: "Act 1 · Foundation & Zero-Trust Entry",
    storyPrologue:
      "Dawn breaks over Tripoli as Al-Noor Tech prepares to become the first flagship institutional merchant on Libya's National Payment Gateway. Before a single dirham moves or a merchant application is opened, Platform Lead Tariq Al-Mansouri and Security Admin Salma Ben-Ali must awaken the zero-trust cluster, verify schema v46 boot gates and mTLS boundaries, establish authenticated MFA sessions, master the Admin Portal shell telemetry, and govern staff access under strict four-eyes maker-checker controls.",
    storyEpilogue:
      "The cluster is awake and proven zero-trust: both Live and Sandbox execution planes enforce their PostgreSQL 18 schema v46 fences, mTLS 1.3 edge CN bindings hold, staff authenticate through cookie-scoped MFA sessions with JTI revocation, global search and invariant telemetry are live, and staff access changes obey the asymmetric maker-checker governance model. Tariq and Salma are ready to lock in the house rules in Act 2.",
    personas: [
      "Tariq Al-Mansouri (GATEWAY_ADMIN / Platform Maker)",
      "Salma Ben-Ali (SECURITY_ADMIN / Security Checker)",
      "Nadia Al-Werfalli (OPERATOR / Operations Lead)",
    ],
    estimatedMinutes: 55,
    steps: [
      {
        id: "act01-s01",
        actId: "act-01",
        sceneTitle: "Scene 1.1 · Zero-Trust Topology & Boot Gates",
        title: "Zero-Trust Boot Gates, mTLS 1.3 CN Binding & Health Verification",
        narrative:
          "Tariq starts the Live core (`:4000`), Sandbox core (`:4005`), and the three edge BFFs (`admin-back :4101`, `merchant-back :4102`, `checkout-back :4103`), alongside the Rust coexistence nodes (`core-rs` Live `:4010`, Sandbox `:4015`) when validating dual-stack parity. Before opening any browser, he proves every boot invariant: PostgreSQL 18 schema v46 verification, `EXECUTION_PLANE` fencing, drainable background job queues, and mTLS 1.3 client-certificate Common Name (CN) isolation so no edge ever sees `DATABASE_URL` or `KMS_MASTER_KEY`.",
        portal: "cli-backend",
        routePath: "/health",
        persona: "Tariq Al-Mansouri (GATEWAY_ADMIN / Platform SRE)",
        requiredAuthorities: [],
        estimatedMinutes: 12,
        learning: {
          whyItExists:
            "A payment gateway cannot silently boot on a half-migrated database, a crossed Live/Sandbox connection string, or an unauthenticated internal link. Fail-closed boot gates stop catastrophic cross-plane contamination before the first HTTP socket accepts traffic.",
          underTheHood:
            "On boot, `core-back` (and `core-rs`) verifies PostgreSQL 18 migration state up to schema v46, validates that `EXECUTION_PLANE` (`LIVE` vs `SANDBOX`) matches the database's plane marker triggers, executes `assertBackgroundJobQueueDrainable()` to confirm required worker handlers exist for pending jobs, and binds its internal API to mTLS 1.3 where each edge BFF presents a distinct client certificate CN (`admin-edge`, `merchant-edge`, `checkout-edge`). Edge BFFs maintain a least-in-flight `CORE_BACK_URLS` pool and hold zero direct database or KMS credentials.",
          keyInvariants: [
            "PostgreSQL 18 is the sole runtime database; booting against a schema below v46 or mismatched plane aborts immediately.",
            "Edge BFFs (`admin-back`, `merchant-back`, `checkout-back`) never receive `DATABASE_URL`, `KMS_MASTER_KEY`, or another host's mTLS client private key.",
            "mTLS 1.3 CN binding enforces that `checkout-edge` cannot invoke `/internal/admin/*` endpoints even on the internal network.",
            "`assertBackgroundJobQueueDrainable` prevents a node from starting if queued background jobs lack registered consumers.",
            "TS (`:4000`/`:4005`) and Rust (`:4010`/`:4015`) cores can coexist side-by-side behind the edge pool without schema drift.",
          ],
          guideRefs: ["book-1-chapter-1.1", "book-1-chapter-1.2"],
          academyRefs: ["FOUNDATION", "SECURITY_ADMIN"],
          watchOutFor: [
            "In Rust (`core-rs`), `MTLS_REQUIRED=false` is a local dev/test knob only (`DEV-041`); production deployments always keep `MTLS_REQUIRED=true`.",
            "TS/Rust side-by-side coexistence applies to the core tier (`:4000/:4010` Live, `:4005/:4015` Sandbox) per `DEV-033`; edge ports remain `:4101`, `:4102`, `:4103`.",
          ],
        },
        checks: [
          {
            id: "act01-s01-c1",
            kind: "API",
            label: "Core Live & Sandbox `/health` probes",
            detail:
              "Call `GET /health` against Core Live (`:4000`, or `:4010` on Rust) and Core Sandbox (`:4005`, or `:4015` on Rust).",
            expectedOutcome:
              "HTTP 200 on both nodes with `status: \"ok\"`, distinct `executionPlane` values (`LIVE` vs `SANDBOX`), and healthy DB/Redis connectivity indicators.",
          },
          {
            id: "act01-s01-c2",
            kind: "API",
            label: "Three edge BFF `/health` probes",
            detail:
              "Call `GET /health` on `admin-back` (`:4101`), `merchant-back` (`:4102`), and `checkout-back` (`:4103`).",
            expectedOutcome:
              "All three return HTTP 200 reporting upstream core pool readiness without exposing `DATABASE_URL` or `KMS_MASTER_KEY` in environment or health payloads.",
          },
          {
            id: "act01-s01-c3",
            kind: "INVARIANT",
            label: "Schema v46 boot gate verification",
            detail:
              "Inspect core startup logs (and run schema verification / migration status) to confirm the v46 storage schema gate executed and passed before HTTP listening began.",
            expectedOutcome:
              "Startup logs confirm PostgreSQL 18 schema version v46 satisfied; no pending destructive migrations or bypass flags.",
          },
          {
            id: "act01-s01-c4",
            kind: "INVARIANT",
            label: "`EXECUTION_PLANE` fence check",
            detail:
              "Verify that Live core connects exclusively to the Live database (`EXECUTION_PLANE=LIVE`) and Sandbox core connects exclusively to the Sandbox database (`EXECUTION_PLANE=SANDBOX`), and confirm mismatched plane env vs DB fails closed at boot.",
            expectedOutcome:
              "Core refuses to boot if `EXECUTION_PLANE` disagrees with the database plane guard; Live and Sandbox remain strictly isolated.",
          },
          {
            id: "act01-s01-c5",
            kind: "WORKER",
            label: "`assertBackgroundJobQueueDrainable` boot assertion",
            detail:
              "Check startup logs for `assertBackgroundJobQueueDrainable` passing during worker bootstrap.",
            expectedOutcome:
              "All registered background job types have active handlers; boot aborts if an orphaned unhandled job type is present in the queue.",
          },
          {
            id: "act01-s01-c6",
            kind: "INVARIANT",
            label: "mTLS 1.3 CN binding & unauthorized caller rejection",
            detail:
              "Attempt a direct request to an internal core endpoint without a valid mTLS client certificate (or with the wrong edge CN, e.g., `checkout-edge` hitting `/internal/admin/*`) while `MTLS_REQUIRED=true`.",
            expectedOutcome:
              "TLS handshake or CN authorization rejects the call (403/TLS alert); only the matching edge CN is permitted per route family.",
          },
          {
            id: "act01-s01-c7",
            kind: "PARITY",
            label: "TS vs Rust coexistence ports & route inventory gate",
            detail:
              "Verify Rust core coexistence ports (`:4010` Live, `:4015` Sandbox) and run the CLI route-inventory & codegen checks (`cli-verify-route-inventory`, `cli-verify-codegen`).",
            expectedOutcome:
              "Both TS and Rust cores serve `/health` on their respective ports, `MTLS_REQUIRED` behavior matches `DEV-041`, and route-inventory/codegen gates exit 0.",
          },
        ],
        apis: [
          "GET :4000/health",
          "GET :4005/health",
          "GET :4010/health",
          "GET :4015/health",
          "GET :4101/health",
          "GET :4102/health",
          "GET :4103/health",
        ],
        workers: ["BackgroundJobWorker", "PlatformMonitorWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: [
          "cli-db-seed",
          "cli-dev-users",
          "cli-verify-route-inventory",
          "cli-verify-codegen",
        ],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Rust core binds coexistence ports `:4010` (Live) and `:4015` (Sandbox) (`DEV-033`) and supports the dev-only `MTLS_REQUIRED=false` toggle (`DEV-041`); daemon/edge CN check happens in the HTTP handler after TLS peer extraction (`DEV-003`).",
          deviationIds: ["DEV-003", "DEV-033", "DEV-041"],
        },
      },
      {
        id: "act01-s02",
        actId: "act-01",
        sceneTitle: "Scene 1.2 · Admin Public Auth & Session Lifecycle",
        title: "Admin Public Auth Flows — Login, 6-Digit SMS MFA, Invite Acceptance, Forgot/Reset Password & 404",
        narrative:
          "With the cluster green, Tariq opens the Admin Portal (`admin-front`) and exercises every public entry door before locking in his session: invalid-credential diagnostics, full email+password login followed by 6-digit SMS MFA with its 30-second resend cooldown, Maildev (`:1080`) invitation acceptance for a new operator, forgot/reset password recovery, CSRF-protected cookie mode, clean `jti` logout revocation, and the branded `/404` catch-all.",
        portal: "admin-front",
        routePath: "/login",
        persona: "Tariq Al-Mansouri (GATEWAY_ADMIN / Platform Maker)",
        requiredAuthorities: [],
        estimatedMinutes: 15,
        learning: {
          whyItExists:
            "Admin staff hold keys to national payment routing, KYB approvals, and ledger adjustments. Every public auth surface must enforce phishing-resistant MFA, prevent account enumeration on password recovery, bind browser cookies with explicit CSRF headers, and guarantee instant server-side revocation on sign-out.",
          underTheHood:
            "`POST /auth/login` verifies bcrypt credentials and issues a short-lived MFA challenge token rather than a full session. `POST /auth/mfa` validates the 6-digit OTP (with `POST /auth/mfa/resend` throttled by a 30-second cooldown) and mints a JWT containing a unique `jti`. Under `SESSION_COOKIE_MODE`, `admin-back` sets an `HttpOnly; SameSite` cookie and requires `x-pg-csrf: 1` on mutating requests. `POST /auth/logout` records the token's `jti` in the revocation store so replaying the old cookie/JWT fails immediately.",
          keyInvariants: [
            "A valid password alone never grants an Admin Portal session; 6-digit SMS MFA verification is mandatory.",
            "Under `SESSION_COOKIE_MODE`, state-changing requests without `x-pg-csrf: 1` are rejected.",
            "`POST /auth/logout` revokes the token `jti` server-side; replaying the captured JWT/cookie returns 401.",
            "Invitation links and password reset tokens are single-use and time-bounded; they are inspected locally via Maildev (`:1080`).",
            "`Copy sign-in diagnostics` never copies passwords, OTPs, cookies, or bearer tokens.",
          ],
          guideRefs: ["book-1-chapter-1.2", "book-2-chapter-2.1"],
          academyRefs: ["FOUNDATION", "SECURITY_ADMIN"],
          watchOutFor: [
            "Check `DEV-040` on Rust core: internal `admin/auth/me` probe behavior differs slightly in pre-auth state vs TS; end-to-end browser login through `admin-back` behaves identically.",
            "Check `DEV-014`: under `pg-edge` cookie mode, explicit `Authorization` headers are forwarded verbatim.",
          ],
        },
        checks: [
          {
            id: "act01-s02-c1",
            kind: "UI_BUTTON",
            label: "Login failure & `Copy sign-in diagnostics` button",
            detail:
              "Navigate to `/login`, submit a wrong password to trigger an auth error, then click `Copy sign-in diagnostics`.",
            expectedOutcome:
              "Inline error alert displays cleanly without leaking whether the email exists; clipboard payload contains correlation/request ID, timestamp, and portal version with zero secrets or password text.",
          },
          {
            id: "act01-s02-c2",
            kind: "API",
            label: "Primary login + 6-digit SMS MFA challenge (`POST /auth/login`, `/auth/mfa`)",
            detail:
              "Submit valid seeded admin credentials on `/login`, inspect the MFA challenge screen, retrieve the 6-digit OTP from dev logs/Maildev (`:1080`), and submit `POST /auth/mfa`.",
            expectedOutcome:
              "Step 1 returns MFA challenge state (no full session yet); step 2 validates the 6-digit code and redirects to `/dashboard` with active admin session.",
          },
          {
            id: "act01-s02-c3",
            kind: "UI_BUTTON",
            label: "MFA resend 30-second cooldown (`POST /auth/mfa/resend`)",
            detail:
              "During the MFA step, click `Resend code` and immediately attempt a second click before 30 seconds elapse.",
            expectedOutcome:
              "First click dispatches `POST /auth/mfa/resend` and starts a 30s countdown disabling the button; server also rejects rapid direct replay within the 30s window.",
          },
          {
            id: "act01-s02-c4",
            kind: "ROUTE",
            label: "Invitation acceptance flow (`/accept-invitation` + Maildev `:1080`)",
            detail:
              "Open an invitation email in Maildev (`http://localhost:1080`), follow the `/accept-invitation?token=...` link, set a strong password, and submit `POST /auth/accept-invitation`.",
            expectedOutcome:
              "Account transitions from `INVITED` to `ACTIVE`, token becomes single-use (revisiting link fails cleanly), and user can now sign in via `/login`.",
          },
          {
            id: "act01-s02-c5",
            kind: "ROUTE",
            label: "Forgot & Reset Password journey (`/forgot-password`, `/reset-password`)",
            detail:
              "Visit `/forgot-password`, request reset via `POST /auth/password/forgot`, open the reset link in Maildev (`:1080`), navigate to `/reset-password`, and complete `POST /auth/password/reset`.",
            expectedOutcome:
              "`/forgot-password` returns a non-enumerating success message; `/reset-password` updates the password hash and invalidates the reset token upon use.",
          },
          {
            id: "act01-s02-c6",
            kind: "INVARIANT",
            label: "`SESSION_COOKIE_MODE` + `x-pg-csrf: 1` enforcement",
            detail:
              "Inspect browser DevTools Network tab on a mutating admin call to confirm cookie transport and `x-pg-csrf: 1` header; replay a POST without `x-pg-csrf: 1`.",
            expectedOutcome:
              "Authorized requests include `x-pg-csrf: 1` and succeed; omitting `x-pg-csrf: 1` under `SESSION_COOKIE_MODE` is rejected by `admin-back`.",
          },
          {
            id: "act01-s02-c7",
            kind: "API",
            label: "Sign-out & `jti` server-side revocation (`POST /auth/logout`)",
            detail:
              "Capture the active session token/cookie, click Sign Out (`POST /auth/logout`), then replay an authenticated GET with the captured token.",
            expectedOutcome:
              "Logout clears the browser session and revokes the JWT `jti`; replaying the previously valid token returns HTTP 401.",
          },
          {
            id: "act01-s02-c8",
            kind: "ROUTE",
            label: "Fallback `/404` route rendering",
            detail:
              "Navigate to `/this-route-does-not-exist` and directly to `/404`.",
            expectedOutcome:
              "Admin Portal renders the branded `/404` page with clean navigation back to `/dashboard` or `/login` and zero uncaught Vue console errors.",
          },
        ],
        apis: [
          "POST /v1/admin/auth/login",
          "POST /v1/admin/auth/mfa",
          "POST /v1/admin/auth/mfa/resend",
          "POST /v1/admin/auth/accept-invitation",
          "POST /v1/admin/auth/password/forgot",
          "POST /v1/admin/auth/password/reset",
          "POST /v1/admin/auth/logout",
          "GET /v1/admin/auth/me",
        ],
        workers: ["OutboxNotificationWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-dev-users"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Login, MFA, cookie mode, and logout match TS; note `DEV-014` (`pg-edge` cookie forwarding), `DEV-015` (UUID v4 MFA/token entropy), and `DEV-040` (`admin/auth/me` authenticated probe in `core-rs`).",
          deviationIds: ["DEV-014", "DEV-015", "DEV-040"],
        },
      },
      {
        id: "act01-s03",
        actId: "act-01",
        sceneTitle: "Scene 1.3 · Admin Command Shell & Telemetry",
        title: "Admin Shell Mastery — Dashboard, Live Invariant Pill, Global Search (`Ctrl+K`), Guide Search (`Ctrl+Shift+K`), Context Help (`?`), Theme & EN/AR RTL",
        narrative:
          "Signed into `/dashboard`, Tariq runs a top-to-bottom check of the Admin Portal shell: switching timeframe `SegmentedTabs` and currencies, exporting an audited snapshot through its 4-item checklist, watching the 60-second Live Invariant Pill confirm double-entry solvency, probing all 21 providers inside `Ctrl+K` Global Search (spotting known `BUG-10` on `payment_attempt` routing), opening `Ctrl+Shift+K` Guide Search and `?` Context Help, and flipping both ThemeMenu and Arabic RTL.",
        portal: "admin-front",
        routePath: "/dashboard",
        persona: "Tariq Al-Mansouri (GATEWAY_ADMIN / Platform Maker)",
        requiredAuthorities: ["stats:read", "search:read"],
        estimatedMinutes: 14,
        learning: {
          whyItExists:
            "Operators spend their shift inside the Admin shell. Fast keyboard-driven discovery (`Ctrl+K` for live records, `Ctrl+Shift+K` for handbook SOPs, `?` for screen-level guidance), audited exports, continuous ledger-invariant visibility, and true bilingual EN/AR RTL support turn a dense financial back-office into a safe cockpit.",
          underTheHood:
            "`/dashboard` hydrates from `GET /stats/overview` parameterized by period (`today`, `7d`, `30d`, etc.) and currency (`LYD`, `USD`, etc.). `Export snapshot` enforces a 4-item governance checklist and logs an audit entry via `POST /stats/export-audit` while `GET /stats/recent-activity/export` uses the shared XLSX pipeline. The top-bar Live Invariant Pill polls ledger solvency every 60 seconds. `Ctrl+K` dispatches `POST /search` which fans out across 21 backend entity providers (`DEV-021`) respecting the caller's authorities.",
          keyInvariants: [
            "Global Search (`POST /search`) filters results strictly by the caller's backend authorities — never leaks AML-confidential records to non-compliance staff.",
            "Every snapshot export records an immutable audit event via `POST /stats/export-audit` after the 4-item checklist is confirmed.",
            "All spreadsheet exports (`GET /stats/recent-activity/export`) emit valid `.xlsx` via the shared XLSX pipeline.",
            "Switching language to Arabic (`ar`) flips document `dir=\"rtl\"` across navigation, tables, drawers, and modals without clipping floating overlays.",
          ],
          guideRefs: ["book-1-chapter-1.1", "book-8-chapter-8.1"],
          academyRefs: ["FOUNDATION", "OPERATOR"],
          watchOutFor: [
            "**Known Bug (`BUG-10`):** Clicking a `payment_attempt` hit in `Ctrl+K` Global Search routes to `MerchantDetail` (`?tab=transactions&reference=...`) via `targets.ts` and returns `null` (dead click) if `merchantId` is missing, rather than opening `/transactions` directly.",
            "Rust parity (`DEV-021`): Both TS and Rust wire 21 search providers (including report definitions), not the older 20-provider count.",
          ],
        },
        checks: [
          {
            id: "act01-s03-c1",
            kind: "UI_BUTTON",
            label: "Dashboard Period `SegmentedTabs` & Currency selector (`GET /stats/overview`)",
            detail:
              "On `/dashboard`, toggle across each Period `SegmentedTabs` option and switch the Currency selector (`LYD`, `USD`, etc.).",
            expectedOutcome:
              "Each switch triggers `GET /stats/overview` with updated query params; KPI cards, charts, and recent activity refresh cleanly using Decimal-formatted currency amounts.",
          },
          {
            id: "act01-s03-c2",
            kind: "DIALOG",
            label: "`Copy summary` & `Export snapshot` 4-item checklist (`POST /stats/export-audit`)",
            detail:
              "Click `Copy summary`, then click `Export snapshot`, verify the confirm button stays disabled until all 4 checklist items are ticked, then confirm export.",
            expectedOutcome:
              "`Copy summary` copies a structured KPI brief to clipboard; `Export snapshot` submits `POST /stats/export-audit` and downloads the snapshot file only after all 4 checklist boxes are checked.",
          },
          {
            id: "act01-s03-c3",
            kind: "API",
            label: "Recent activity XLSX export (`GET /stats/recent-activity/export`)",
            detail:
              "Trigger the Recent Activity export button on `/dashboard` and inspect the downloaded file.",
            expectedOutcome:
              "Endpoint returns HTTP 200 with XLSX MIME type generated by the shared XLSX pipeline; opens cleanly with headers and formatted timestamps.",
          },
          {
            id: "act01-s03-c4",
            kind: "INVARIANT",
            label: "Live Invariant Pill 60-second poll",
            detail:
              "Observe the top-bar Live Invariant Pill on `/dashboard`, inspect its tooltip/click target to `/finance/invariant`, and monitor Network traffic across 60 seconds.",
            expectedOutcome:
              "Pill shows green healthy invariant status (`SUM(debits) == SUM(credits)`), refreshes automatically every 60s, and navigates cleanly to the ledger invariant page when clicked.",
          },
          {
            id: "act01-s03-c5",
            kind: "DIALOG",
            label: "Global Search (`Ctrl+K`) across 21 providers + `BUG-10` verification",
            detail:
              "Press `Ctrl+K` (or click the search trigger), search for merchants, users, gateways, and a payment attempt reference (`POST /search`), and click a `payment_attempt` result.",
            expectedOutcome:
              "Results group across authorized providers out of the 21 registered providers; record observed `BUG-10` behavior when selecting a `payment_attempt` hit (routes to `MerchantDetail?tab=transactions` when `merchantId` exists or ignores click when absent).",
          },
          {
            id: "act01-s03-c6",
            kind: "DIALOG",
            label: "Guide Search (`Ctrl+Shift+K`) & Context Help (`?` / `ContextHelpDrawer`)",
            detail:
              "Press `Ctrl+Shift+K` to search the Admin Handbook (e.g., query `maker-checker`), then close and click the `?` button (or press `?`) to open `ContextHelpDrawer`.",
            expectedOutcome:
              "Guide Search jumps directly to matching handbook chapters; `ContextHelpDrawer` opens with contextual guidance tailored to the active `/dashboard` route.",
          },
          {
            id: "act01-s03-c7",
            kind: "UI_BUTTON",
            label: "ThemeMenu (Light / Dark) & EN/AR RTL language toggle",
            detail:
              "Toggle Light/Dark theme via `ThemeMenu` and switch locale between English (`EN`) and Arabic (`AR`).",
            expectedOutcome:
              "`--pg-*` design tokens switch cleanly with high contrast in both themes; Arabic sets `dir=\"rtl\"`, mirrors sidebar/drawers/tables, and leaves zero raw untranslated keys.",
          },
          {
            id: "act01-s03-c8",
            kind: "PARITY",
            label: "TS vs Rust `POST /search` provider parity (`DEV-021`)",
            detail:
              "Run an identical `POST /search` query against TS and Rust stacks and compare provider groups and total count.",
            expectedOutcome:
              "Both stacks query all 21 search providers and return structurally matching typed hit payloads.",
          },
        ],
        apis: [
          "GET /v1/admin/stats/overview",
          "POST /v1/admin/stats/export-audit",
          "GET /v1/admin/stats/recent-activity/export",
          "POST /v1/admin/search",
          "GET /v1/admin/finance/invariant/status",
        ],
        workers: ["LedgerInvariantWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-seed-synthetic-compact", "cli-parity-replay"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Dashboard stats, export audit, and all 21 search providers (`DEV-021`) are ported in `core-rs`; `BUG-10` is a frontend `admin-front` `targets.ts` routing defect affecting both stacks.",
          deviationIds: ["DEV-021"],
        },
        knownBugIds: ["BUG-10"],
      },
      {
        id: "act01-s04",
        actId: "act-01",
        sceneTitle: "Scene 1.4 · Staff Access Governance & Four-Eyes Invitations",
        title: "Staff Access Governance & Maker-Checker Invitations",
        narrative:
          "Before configuring payment rails, Salma (`SECURITY_ADMIN`) and Tariq test the staff governance boundary on `/users` and `/users/:id`. They verify all 7 institutional staff roles, confirm invited staff never receive plaintext passwords, prove the server blocks self-escalation (`403 AUTHORITY_ESCALATION_FORBIDDEN`), test bulk status operations, and verify the signature maker-checker asymmetry: activating a user or editing roles/authorities queues a `202 USER` approval ticket, whereas suspending/disabling a compromised account executes immediately.",
        portal: "admin-front",
        routePath: "/users",
        persona: "Salma Ben-Ali (SECURITY_ADMIN) & Tariq Al-Mansouri (GATEWAY_ADMIN)",
        requiredAuthorities: ["user:write", "security:write", "approval:check"],
        estimatedMinutes: 14,
        learning: {
          whyItExists:
            "Privilege creep and insider collusion are existential threats in a payment processor. Enforcing invite-only onboarding, blocking self-escalation at `core-back`, and requiring a second pair of eyes for privilege grants while allowing instant emergency lockouts balances security with incident response speed.",
          underTheHood:
            "Staff accounts use one of 7 backend roles (`GATEWAY_ADMIN`, `SECURITY_ADMIN`, `FINANCE`, `OPERATOR`, `COMPLIANCE`, `MLRO`, `SUPPORT`) plus fine-grained `resource:action` authorities projected to the UI via `buildUiAuthoritiesMap`. `core-back` enforces the asymmetry rule: `PATCH /users/:id` for role, authority, or activation upgrades returns `202 Accepted` creating an `ApprovalRequest` (`subjectType: USER`) where `makerId !== checkerId` is enforced server-side, while `SUSPEND`/`DISABLE` takes effect immediately with audit logging.",
          keyInvariants: [
            "Invite-without-password invariant: `POST /users` and `POST /users/:id/invite` never accept or emit a staff password; staff set their own password via single-use invite token.",
            "No self-escalation: `core-back` throws `403 AUTHORITY_ESCALATION_FORBIDDEN` if a caller tries to grant an authority they do not hold.",
            "Maker ≠ Checker: the staff member who proposes a `202 USER` role/authority/activation change can never approve their own request.",
            "Asymmetry rule: privilege expansion/activation requires four-eyes approval (`202 USER`), while emergency suspend/disable acts immediately.",
          ],
          guideRefs: ["book-2-chapter-2.1", "book-2-chapter-2.2", "book-2-chapter-2.3"],
          academyRefs: ["SECURITY_ADMIN", "FOUNDATION"],
          watchOutFor: [
            "Remember that sidebar visibility uses `authoritiesMap` projection (`uiAuthorities.ts`), which is advisory only — always verify 403 rejection directly at the API boundary when testing least-privilege roles.",
          ],
        },
        checks: [
          {
            id: "act01-s04-c1",
            kind: "ROUTE",
            label: "Staff directory & all 7 institutional roles (`/users`, `GET /users`)",
            detail:
              "Open `/users`, inspect the role filter and New User dialog role selector.",
            expectedOutcome:
              "All 7 staff roles (`GATEWAY_ADMIN`, `SECURITY_ADMIN`, `FINANCE`, `OPERATOR`, `COMPLIANCE`, `MLRO`, `SUPPORT`) are selectable and filterable cleanly without merchant roles leaking in.",
          },
          {
            id: "act01-s04-c2",
            kind: "API",
            label: "Invite-without-password creation & resend (`POST /users`, `POST /users/:id/invite`)",
            detail:
              "Create a new `OPERATOR` user from `/users` (verifying there is no password field), then open `/users/:id` and click `Resend invite`.",
            expectedOutcome:
              "`POST /users` creates the user in `INVITED` status without any password field; `POST /users/:id/invite` dispatches a fresh invite email visible in Maildev (`:1080`).",
          },
          {
            id: "act01-s04-c3",
            kind: "INVARIANT",
            label: "No self-escalation guard (`403 AUTHORITY_ESCALATION_FORBIDDEN`)",
            detail:
              "Sign in as a user lacking `security:write` or `mlro` authorities and attempt via API (`PATCH /users/:id`) to grant that missing authority to themselves or another user.",
            expectedOutcome:
              "`core-back` rejects the request with HTTP 403 `AUTHORITY_ESCALATION_FORBIDDEN` and leaves target authorities unchanged.",
          },
          {
            id: "act01-s04-c4",
            kind: "API",
            label: "Maker-checker `202 USER` approval for activation / role / authority edit",
            detail:
              "On `/users/:id`, edit an active user's role or add a new authority (or activate an account) and submit `PATCH /users/:id`.",
            expectedOutcome:
              "Backend responds with HTTP `202` creating a pending `USER` approval request; UI displays pending approval status and blocks the same maker from approving it.",
          },
          {
            id: "act01-s04-c5",
            kind: "UI_BUTTON",
            label: "Direct emergency suspend/disable & bulk status change",
            detail:
              "On `/users`, select a test staff user (or multiple users for bulk status change) and apply Suspend/Disable.",
            expectedOutcome:
              "Suspend/Disable executes immediately (HTTP 200, no `202` delay) per the emergency asymmetry rule, revoking active sessions and logging an audit trail entry.",
          },
          {
            id: "act01-s04-c6",
            kind: "UI_BUTTON",
            label: "`Copy access summary` & `Export access record` (`/users/:id`, `/users/summary/export`, `/users/export`)",
            detail:
              "On `/users/:id`, click `Copy access summary` and `Export access record`; on `/users`, trigger the staff directory XLSX export (`GET /users/export`).",
            expectedOutcome:
              "`Copy access summary` copies structured role/authority metadata; both `GET /users/export` and `GET /users/summary/export` return audited XLSX files after checklist confirmation.",
          },
          {
            id: "act01-s04-c7",
            kind: "PARITY",
            label: "TS vs Rust `USER` maker-checker execution parity",
            detail:
              "Approve a pending `202 USER` request as a second checker (`Salma`) and verify the role/authority change commits cleanly on both TS and Rust stacks.",
            expectedOutcome:
              "`pg-gov-exec` (`USER` subject family) applies the exact same role/authority mutation and audit record as TS `core-back`.",
          },
        ],
        apis: [
          "GET /v1/admin/users",
          "POST /v1/admin/users",
          "GET /v1/admin/users/:id",
          "PATCH /v1/admin/users/:id",
          "POST /v1/admin/users/:id/invite",
          "GET /v1/admin/users/export",
          "GET /v1/admin/users/summary/export",
        ],
        workers: ["OutboxNotificationWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-dev-users", "cli-parity-replay"],
        rustParity: {
          status: "EXACT",
          note: "Staff CRUD, authority escalation checks, invite dispatch, and `USER` maker-checker execution are fully ported in `core-rs` and `pg-gov-exec`.",
        },
      },
    ],
  },

  // ===========================================================================
  // ACT 2 — Setting the House Rules: Platform Settings, Comms, Templates & Outbox
  // ===========================================================================
  {
    id: "act-02",
    number: 2,
    title: "Setting the House Rules — Platform Settings, Communications, Templates & Outbox",
    subtitle: "Typed runtime configuration, backup/restore previews, SMTP/SMS/OAuth channels, bilingual templates, checkout help center, and outbox/job observability",
    chapterTag: "Act 2 · Platform Configuration & Messaging Spine",
    storyPrologue:
      "With cluster security verified, Tariq and Operations Lead Nadia Al-Werfalli configure the national gateway's operating rules before wiring any banks. They tune typed platform settings with full backup/restore safety, verify SMTP email, SMS webhook, and Google OAuth communication channels, edit bilingual Arabic/English notification templates, craft the payer-facing Checkout Help Center, and inspect the transactional outbox, audit outbox, and background job queues that keep asynchronous side-effects atomic.",
    storyEpilogue:
      "Every operational lever is calibrated and backed up: platform settings have verified JSON restore previews, SMTP and SMS test probes have landed, bilingual templates validate placeholder integrity, checkout support FAQs are live with history diffing, and the outbox/audit/job workers are draining with zero dead-letter lag. The platform is ready to connect real Libyan payment rails in Act 3.",
    personas: [
      "Tariq Al-Mansouri (GATEWAY_ADMIN / Platform Maker)",
      "Nadia Al-Werfalli (OPERATOR / Operations Lead)",
      "Salma Ben-Ali (SECURITY_ADMIN / Security Checker)",
    ],
    estimatedMinutes: 50,
    steps: [
      {
        id: "act02-s01",
        actId: "act-02",
        sceneTitle: "Scene 2.1 · Typed Platform Settings & Backup/Restore",
        title: "Platform Settings Workbench, Typed Editors & Backup/Restore",
        narrative:
          "Tariq opens `/settings/platform` to inspect all 9 configuration sections via `SettingsHealthStrip`, filter by bilingual search and status pills, create a custom runtime setting in `NewSettingDrawer`, edit values with change-note and checklist guardrails inside `SettingDetailDrawer` (verifying secret masking and `Reset form to default`), export both a JSON backup and an XLSX summary, and safely dry-run a configuration restore via `Restore preview` before applying.",
        portal: "admin-front",
        routePath: "/settings/platform",
        persona: "Tariq Al-Mansouri (GATEWAY_ADMIN)",
        requiredAuthorities: ["settings:read", "settings:write"],
        estimatedMinutes: 14,
        learning: {
          whyItExists:
            "Hardcoding operational thresholds (session TTLs, fee defaults, maintenance banners, payout windows) forces risky redeployments. A strongly typed, version-audited settings workbench lets operators adjust behavior live while protecting secrets and providing deterministic backup/restore.",
          underTheHood:
            "Settings are organized into 9 domain sections with typed schemas (boolean, number, string, JSON, secret). Secret settings are encrypted at rest and always returned masked (`••••`) to the UI; re-saving without editing preserves existing ciphertext. Every mutation requires an explicit change note and checklist confirmation, writes an immutable history version, and supports two-phase restore (`POST /settings/restore-preview` diffs proposed keys against live values before `POST /settings/restore-apply` commits).",
          keyInvariants: [
            "Secret settings are never returned in plaintext in GET responses, history diffs, JSON exports, or server logs.",
            "Every setting update captures a mandatory change note and version history entry.",
            "Restore is strictly two-phase: `restore-preview` never mutates state, and `restore-apply` validates types before committing.",
            "XLSX summary export uses the shared XLSX pipeline and excludes secret plaintext.",
          ],
          guideRefs: ["book-1-chapter-1.2", "book-2-chapter-2.2"],
          academyRefs: ["GATEWAY_ADMIN", "SECURITY_ADMIN"],
          watchOutFor: [
            "Never paste production secrets into non-secret string settings; always mark sensitive keys as secret in `NewSettingDrawer`.",
          ],
        },
        checks: [
          {
            id: "act02-s01-c1",
            kind: "ROUTE",
            label: "9 settings sections, `SettingsHealthStrip`, bilingual search & status filter pills",
            detail:
              "Open `/settings/platform`, inspect `SettingsHealthStrip` summary counters, switch across all 9 sections, search using both English and Arabic terms, and toggle status filter pills (e.g., Customized, Default, Secret).",
            expectedOutcome:
              "All 9 sections render without layout clipping; `SettingsHealthStrip` matches list counts; bilingual search and status pills filter instantaneously.",
          },
          {
            id: "act02-s01-c2",
            kind: "DIALOG",
            label: "`NewSettingDrawer` creation flow",
            detail:
              "Click `New setting` to open `NewSettingDrawer`, fill key, section, type, bilingual labels, and default value, then save.",
            expectedOutcome:
              "Drawer validates key naming and typed value, persists the new setting, and immediately displays it in the target section.",
          },
          {
            id: "act02-s01-c3",
            kind: "DIALOG",
            label: "`SettingDetailDrawer` Overview / Value / History tabs & secret masks",
            detail:
              "Click an existing secret setting and a typed non-secret setting to inspect all three tabs (`Overview`, `Value`, `History`) inside `SettingDetailDrawer`.",
            expectedOutcome:
              "Secret values display masked with zero plaintext in DOM or network payload; `History` tab lists prior versions with actor, timestamp, and change note.",
          },
          {
            id: "act02-s01-c4",
            kind: "UI_BUTTON",
            label: "`Reset form to default`, change note & checklist immediate save",
            detail:
              "Modify a typed non-secret setting in `SettingDetailDrawer`, test `Reset form to default`, then enter a valid new value, supply a change note, complete the save checklist, and save.",
            expectedOutcome:
              "`Reset form to default` restores default editor state cleanly; save button remains gated until change note + checklist are complete, then commits immediately and appends a History row.",
          },
          {
            id: "act02-s01-c5",
            kind: "UI_BUTTON",
            label: "`Export backup` (JSON) & `Export summary` (XLSX)",
            detail:
              "Click `Export backup` to download a JSON configuration snapshot and `Export summary` to download the XLSX report.",
            expectedOutcome:
              "JSON backup contains schema metadata and non-secret values (secrets redacted/flagged); XLSX summary downloads cleanly via the shared XLSX pipeline.",
          },
          {
            id: "act02-s01-c6",
            kind: "DIALOG",
            label: "`Restore preview` & `Restore apply` (`POST /settings/restore-preview`, `/restore-apply`)",
            detail:
              "Edit one test setting, upload the previously exported JSON backup into the Restore modal, run `Restore preview`, inspect the diff table, then execute `Restore apply`.",
            expectedOutcome:
              "`POST /settings/restore-preview` highlights only the modified key as a diff without mutating DB; `POST /settings/restore-apply` restores the original value and records a restore history entry.",
          },
          {
            id: "act02-s01-c7",
            kind: "PARITY",
            label: "TS vs Rust settings workbench read/write & restore parity",
            detail:
              "Compare `GET /settings`, `POST /settings/restore-preview`, and `POST /settings/restore-apply` responses across TS and Rust stacks.",
            expectedOutcome:
              "Section groupings, secret masking, and restore preview diff semantics match identically.",
          },
        ],
        apis: [
          "GET /v1/admin/settings",
          "POST /v1/admin/settings",
          "PUT /v1/admin/settings/:key",
          "GET /v1/admin/settings/:key/history",
          "GET /v1/admin/settings/backup",
          "GET /v1/admin/settings/summary/export",
          "POST /v1/admin/settings/restore-preview",
          "POST /v1/admin/settings/restore-apply",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-db-seed", "cli-parity-replay"],
        rustParity: {
          status: "EXACT",
          note: "Platform settings CRUD, history, secret masking, backup export, and two-phase restore preview/apply are ported in `core-rs`.",
        },
      },
      {
        id: "act02-s02",
        actId: "act-02",
        sceneTitle: "Scene 2.2 · Communication Channels & Bilingual Templates",
        title: "Communication Channels & Notification Templates",
        narrative:
          "Next, Tariq switches to the Communication and Notification Templates tabs inside `/settings/platform`. He verifies live channel status cards for SMTP Email, SMS Webhook, and Google OAuth, fires live test probes (`Send test email` to Maildev `:1080` and `Send test SMS`), verifies the maintenance warning banner when a channel is degraded, and edits a bilingual notification template while proving placeholder validation rejects broken `{{variables}}` before `OutboxNotificationWorker` ever tries to render them.",
        portal: "admin-front",
        routePath: "/settings/platform",
        persona: "Tariq Al-Mansouri (GATEWAY_ADMIN) & Nadia Al-Werfalli (OPERATOR)",
        requiredAuthorities: ["settings:read", "settings:write"],
        estimatedMinutes: 12,
        learning: {
          whyItExists:
            "OTP codes, merchant onboarding invites, settlement notices, and KYB status updates all flow through the notification subsystem. Catching misconfigured SMTP/SMS credentials or typo'd Arabic template placeholders at edit time prevents silent delivery outages during peak checkout.",
          underTheHood:
            "`GET /settings/communication/status` probes configured providers (SMTP Email, SMS Webhook, Google OAuth) and exposes live health plus maintenance flags. Notification templates live in PostgreSQL with paired English and Arabic subjects/bodies and an explicit allowed-placeholder schema; `PUT /settings/notification-templates/:id` rejects unknown or malformed `{{placeholder}}` tokens synchronously. At runtime, domain events enqueue outbox rows that `OutboxNotificationWorker` renders and dispatches.",
          keyInvariants: [
            "English and Arabic template catalogs stay synchronized in structure and allowed placeholder sets.",
            "Saving a template with an unknown or unclosed `{{placeholder}}` fails validation with HTTP 400 and never overwrites the live template.",
            "Test email and test SMS actions never leak SMTP passwords or webhook signing secrets in response bodies.",
            "Outbound notifications are driven through `OutboxNotificationWorker` for atomic transactional guarantees.",
          ],
          guideRefs: ["book-1-chapter-1.2"],
          academyRefs: ["GATEWAY_ADMIN", "OPERATOR"],
          watchOutFor: [
            "In local dev, SMTP emails arrive in Maildev (`http://localhost:1080`), while SMS test webhooks target the configured local stub/recorder.",
          ],
        },
        checks: [
          {
            id: "act02-s02-c1",
            kind: "API",
            label: "Communication channel status cards (`GET /settings/communication/status`)",
            detail:
              "Open the Communication tab on `/settings/platform` and inspect the SMTP Email, SMS Webhook, and Google OAuth cards.",
            expectedOutcome:
              "`GET /settings/communication/status` returns live configuration state for all 3 channels with secrets masked and clear enabled/configured badges.",
          },
          {
            id: "act02-s02-c2",
            kind: "UI_BUTTON",
            label: "`Send test email` & Maildev `:1080` delivery verification",
            detail:
              "Click `Send test email`, enter a test recipient address, submit, and inspect Maildev (`http://localhost:1080`).",
            expectedOutcome:
              "UI confirms test dispatch with a toast; a formatted test email arrives in Maildev within seconds.",
          },
          {
            id: "act02-s02-c3",
            kind: "UI_BUTTON",
            label: "`Send test SMS` probe",
            detail:
              "Click `Send test SMS`, enter a Libyan test MSISDN (`+21891...`), and submit.",
            expectedOutcome:
              "SMS webhook test endpoint fires cleanly and reports delivery status or clear transport diagnostic if webhook is pointed at a mock target.",
          },
          {
            id: "act02-s02-c4",
            kind: "INVARIANT",
            label: "Maintenance warning banner behavior",
            detail:
              "Toggle maintenance mode or simulate a degraded/unconfigured communication channel and observe the warning banner on the Communication tab.",
            expectedOutcome:
              "A prominent `PgAlert` maintenance/degraded warning banner renders clearly in both EN and AR without breaking page spacing.",
          },
          {
            id: "act02-s02-c5",
            kind: "API",
            label: "Notification Templates list & bilingual edit (`GET/PUT /settings/notification-templates/:id`)",
            detail:
              "Switch to the Notification Templates tab, open a template (e.g., staff invite or OTP), inspect both EN and AR editors, make a safe copy edit, and save.",
            expectedOutcome:
              "`PUT /settings/notification-templates/:id` persists both English and Arabic fields and increments template audit/history.",
          },
          {
            id: "act02-s02-c6",
            kind: "INVARIANT",
            label: "Bilingual placeholder validation rejection",
            detail:
              "Insert an invalid placeholder (e.g., `{{nonExistentField}}`) into the Arabic body while leaving English valid, then click Save.",
            expectedOutcome:
              "Backend rejects the request (HTTP 400) naming the offending placeholder; existing valid template remains untouched.",
          },
          {
            id: "act02-s02-c7",
            kind: "WORKER",
            label: "`OutboxNotificationWorker` template rendering check",
            detail:
              "Trigger a real notification event (such as resending a staff invite) after editing the template and inspect the rendered message in Maildev.",
            expectedOutcome:
              "`OutboxNotificationWorker` picks up the outbox row, renders the updated bilingual template with substituted placeholders, and delivers it once.",
          },
        ],
        apis: [
          "GET /v1/admin/settings/communication/status",
          "POST /v1/admin/settings/communication/test-email",
          "POST /v1/admin/settings/communication/test-sms",
          "GET /v1/admin/settings/notification-templates",
          "GET /v1/admin/settings/notification-templates/:id",
          "PUT /v1/admin/settings/notification-templates/:id",
        ],
        workers: ["OutboxNotificationWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["pg-reset-webhooks-notifs"],
        rustParity: {
          status: "EXACT",
          note: "Communication channel status, `lettre` SMTP test dispatch (`DEV-082`), and notification template CRUD/placeholder validation are ported in `core-rs`.",
          deviationIds: ["DEV-082"],
        },
      },
      {
        id: "act02-s03",
        actId: "act-02",
        sceneTitle: "Scene 2.3 · Payer-Facing Checkout Help Center",
        title: "Checkout Help Center Configuration",
        narrative:
          "Before any Libyan consumer opens a hosted checkout page, Nadia crafts the Checkout Help Center on `/settings/checkout-help`. She configures platform vs. merchant contact visibility, WhatsApp/Phone/Email channels, bilingual Tripoli working hours, and a multi-item FAQ repeater, verifying the Live Preview Card in real time, testing the unsaved `beforeunload` guard, and exercising `Compare with current` diffing and `Load into editor` from version history.",
        portal: "admin-front",
        routePath: "/settings/checkout-help",
        persona: "Nadia Al-Werfalli (OPERATOR / Operations Lead)",
        requiredAuthorities: ["settings:read", "settings:write"],
        estimatedMinutes: 12,
        learning: {
          whyItExists:
            "When a consumer's bank OTP lags at checkout, clear bilingual help (WhatsApp, hotline, FAQs, working hours) prevents duplicate payment attempts and panic chargebacks. Centralizing checkout support config lets Operations update guidance across every merchant checkout instantly.",
          underTheHood:
            "`GET/PUT /settings/checkout-support` manages the structured support payload (`enabled`, `show_platform_contact`, `show_merchant_contact`, WhatsApp/phone/email, bilingual working hours, and ordered FAQ items). Every save snapshots an immutable revision queryable via `/settings/checkout-support/history`, powers side-by-side `Compare with current` diffing and `Load into editor` rollback, and exposes an audited `/summary/export` XLSX report. Checkout Portal reads the published config at render time.",
          keyInvariants: [
            "Dirty edits trigger a `beforeunload` / route-leave guard so half-edited bilingual FAQs are never silently lost.",
            "Every save writes an immutable history snapshot that can be diffed (`Compare with current`) and restored (`Load into editor`).",
            "Live Preview Card mirrors both `show_platform_contact` and `show_merchant_contact` toggles accurately before saving.",
            "English and Arabic FAQ pairs remain structurally aligned when adding or removing repeater rows.",
          ],
          guideRefs: ["book-4-chapter-4.1"],
          academyRefs: ["SUPPORT", "OPERATOR"],
          watchOutFor: [
            "Ensure `enabled` is toggled back to `true` after testing the disabled state so Checkout Help tests in later acts see active contact channels.",
          ],
        },
        checks: [
          {
            id: "act02-s03-c1",
            kind: "API",
            label: "Load & edit core visibility switches (`GET/PUT /settings/checkout-support`)",
            detail:
              "Open `/settings/checkout-help`, toggle `enabled`, `show_platform_contact`, and `show_merchant_contact`, and update WhatsApp, Phone, Email, and EN/AR working hours.",
            expectedOutcome:
              "All fields bind cleanly via `@pg/ui` controls with zero raw HTML inputs; Live Preview Card updates immediately on every keystroke and toggle.",
          },
          {
            id: "act02-s03-c2",
            kind: "UI_BUTTON",
            label: "FAQ repeater Add / Remove & bilingual entries",
            detail:
              "Click `Add FAQ` to append a new EN/AR question & answer pair, verify it appears in the Live Preview Card, then test removing a draft FAQ row.",
            expectedOutcome:
              "Repeater adds/removes rows cleanly with instant preview synchronization and intact ordering.",
          },
          {
            id: "act02-s03-c3",
            kind: "INVARIANT",
            label: "Unsaved changes `beforeunload` & navigation guard",
            detail:
              "Make an unsaved edit to working hours and attempt to navigate away (or reload the tab).",
            expectedOutcome:
              "Unsaved-changes guard intercepts navigation and warns the operator before discarding edits.",
          },
          {
            id: "act02-s03-c4",
            kind: "API",
            label: "Save revision & inspect `/settings/checkout-support/history`",
            detail:
              "Save two distinct revisions with change notes and open the History panel.",
            expectedOutcome:
              "`GET /settings/checkout-support/history` lists both revisions in reverse chronological order with actor identity, timestamp, and change summary.",
          },
          {
            id: "act02-s03-c5",
            kind: "DIALOG",
            label: "`Compare with current` diff & `Load into editor` rollback",
            detail:
              "On an older history entry, click `Compare with current` to inspect the field-level diff, then click `Load into editor` and re-save.",
            expectedOutcome:
              "Diff clearly shows added/changed/removed values (including FAQ changes); `Load into editor` populates the form and marks it dirty for explicit re-save.",
          },
          {
            id: "act02-s03-c6",
            kind: "UI_BUTTON",
            label: "Summary XLSX export (`GET /settings/checkout-support/summary/export`)",
            detail:
              "Click `Export summary` on `/settings/checkout-help` and verify the downloaded spreadsheet.",
            expectedOutcome:
              "Returns HTTP 200 XLSX via the shared XLSX pipeline containing active support channels, hours, and bilingual FAQ entries.",
          },
          {
            id: "act02-s03-c7",
            kind: "PARITY",
            label: "TS vs Rust checkout support contract parity",
            detail:
              "Compare `GET /settings/checkout-support` and `/history` payloads between TS and Rust stacks.",
            expectedOutcome:
              "Exact JSON schema parity so `checkout-front` renders the Help Center identically under either core.",
          },
        ],
        apis: [
          "GET /v1/admin/settings/checkout-support",
          "PUT /v1/admin/settings/checkout-support",
          "GET /v1/admin/settings/checkout-support/history",
          "GET /v1/admin/settings/checkout-support/summary/export",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-db-seed"],
        rustParity: {
          status: "EXACT",
          note: "Checkout support configuration, revision history, and summary export are ported in `core-rs`.",
        },
      },
      {
        id: "act02-s04",
        actId: "act-02",
        sceneTitle: "Scene 2.4 · Transactional Outbox, Audit Shipper & Job Ops",
        title: "System Jobs, Outbox & Notification Operations",
        narrative:
          "To prove the asynchronous backbone is observable and recoverable, Tariq opens `/system/jobs-outbox`. He reads the summary health strip (including ledger shard checkpoint lag and last scaling metrics), inspects the monitor-only Outbox and Audit-Outbox tabs, verifies `OutboxRelayWorker`, `AuditShipperWorker`, and `OutboxNotificationWorker` are advancing cleanly, and tests operator recovery buttons: requeuing a failed background job and retrying a failed notification.",
        portal: "admin-front",
        routePath: "/system/jobs-outbox",
        persona: "Tariq Al-Mansouri (GATEWAY_ADMIN / Platform SRE)",
        requiredAuthorities: ["system:read", "system:write"],
        estimatedMinutes: 12,
        learning: {
          whyItExists:
            "In double-entry payment systems, you can never send an email, ship an audit record, or relay a domain event inside an open DB transaction without risking dual-write inconsistency. The transactional outbox pattern commits ledger + outbox + audit atomically, and `/system/jobs-outbox` gives operators visibility and safe replay controls when downstream transports hiccup.",
          underTheHood:
            "`GET /system/jobs-outbox/summary` aggregates queue depths, dead-letter counts, ledger shard checkpoint lag (fed by `LedgerCheckpointWorker`), and last shard scaling telemetry (`LedgerShardScalerWorker`). Four tabs query `/system/outbox`, `/system/audit-outbox`, `/system/jobs`, and `/system/notifications`. Outbox and Audit-Outbox are intentionally monitor-only (preventing manual tampering with immutable domain/audit streams), while Jobs and Notifications expose targeted recovery actions (`POST /system/jobs/:id/requeue` and `POST /system/notifications/:id/retry`).",
          keyInvariants: [
            "Ledger, outbox, and audit writes on critical paths commit inside one PostgreSQL transaction.",
            "Outbox and Audit-Outbox tabs are strictly monitor-only — operators cannot delete or mutate immutable audit/event payloads.",
            "`AuditShipperWorker` runs as a cluster singleton (`DEV-092`) shipping tamper-evident audit batches without duplicate sequence gaps.",
            "Requeuing a failed job or retrying a failed notification is idempotent and writes an operator audit event.",
          ],
          guideRefs: ["book-1-chapter-1.2", "book-8-chapter-8.1"],
          academyRefs: ["GATEWAY_ADMIN", "OPERATOR"],
          watchOutFor: [
            "Keep an eye on ledger shard checkpoint lag: sustained lag indicates `LedgerCheckpointWorker` backlog and should be resolved before running load tests.",
            "In Rust, `AuditShipperWorker` is enforced as a cluster singleton via advisory lease (`DEV-092`).",
          ],
        },
        checks: [
          {
            id: "act02-s04-c1",
            kind: "API",
            label: "Summary telemetry, ledger shard checkpoint lag & last scaling metrics",
            detail:
              "Open `/system/jobs-outbox` and inspect the summary metric strip populated by `GET /system/jobs-outbox/summary`.",
            expectedOutcome:
              "Displays pending/failed counts for outbox, audit-outbox, jobs, and notifications alongside ledger shard checkpoint lag and last shard scaling timestamp/metrics.",
          },
          {
            id: "act02-s04-c2",
            kind: "INVARIANT",
            label: "Monitor-only Outbox & Audit-Outbox tabs (`GET /system/outbox`, `/system/audit-outbox`)",
            detail:
              "Inspect the Outbox and Audit-Outbox tabs, filter by status/event type, and open a row detail view.",
            expectedOutcome:
              "Rows show event type, aggregate ID, status, and timestamps; neither tab exposes destructive edit/delete buttons (strictly monitor-only).",
          },
          {
            id: "act02-s04-c3",
            kind: "UI_BUTTON",
            label: "Background Jobs tab & `Requeue` action (`GET /system/jobs`, `POST /system/jobs/:id/requeue`)",
            detail:
              "Open the Jobs tab, locate or seed a failed/dead-lettered job, click `Requeue`, and observe status transition.",
            expectedOutcome:
              "`POST /system/jobs/:id/requeue` resets the job to runnable state (HTTP 200), increments retry metadata, and `BackgroundJobWorker` picks it up on the next poll.",
          },
          {
            id: "act02-s04-c4",
            kind: "UI_BUTTON",
            label: "Notifications tab & `Retry` action (`GET /system/notifications`, `POST /system/notifications/:id/retry`)",
            detail:
              "Open the Notifications tab, filter for a failed notification (or test a simulated failure), click `Retry`, and refresh.",
            expectedOutcome:
              "`POST /system/notifications/:id/retry` schedules immediate redelivery via `OutboxNotificationWorker` and records the retry attempt.",
          },
          {
            id: "act02-s04-c5",
            kind: "WORKER",
            label: "`OutboxRelayWorker`, `AuditShipperWorker` & `OutboxNotificationWorker` liveness",
            detail:
              "Perform a write action (e.g., update a setting) and observe the corresponding outbox, audit-outbox, and notification records transition from `PENDING` to `PROCESSED`/`SHIPPED`.",
            expectedOutcome:
              "All three workers drain fresh events within their cadence window with zero stuck rows or duplicate audit deliveries.",
          },
          {
            id: "act02-s04-c6",
            kind: "PARITY",
            label: "TS vs Rust outbox/job ops & singleton `AuditShipperWorker` parity",
            detail:
              "Verify `/system/jobs-outbox/summary` and all four tab endpoints on `core-rs`, plus singleton lease behavior (`DEV-092`).",
            expectedOutcome:
              "JSON contracts match TS; `AuditShipperWorker` acquires a cluster singleton lease cleanly on Rust.",
          },
        ],
        apis: [
          "GET /v1/admin/system/jobs-outbox/summary",
          "GET /v1/admin/system/outbox",
          "GET /v1/admin/system/audit-outbox",
          "GET /v1/admin/system/jobs",
          "POST /v1/admin/system/jobs/:id/requeue",
          "GET /v1/admin/system/notifications",
          "POST /v1/admin/system/notifications/:id/retry",
        ],
        workers: [
          "OutboxNotificationWorker",
          "OutboxRelayWorker",
          "AuditShipperWorker",
          "BackgroundJobWorker",
          "LedgerCheckpointWorker",
          "LedgerShardScalerWorker",
        ],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["pg-reset-jobs-inquiries", "pg-reset-webhooks-notifs"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "All `/system/jobs-outbox/*` read and recovery endpoints are ported; `AuditShipperWorker` is a cluster singleton (`DEV-092`) and workers use adaptive next-delay hooks (`DEV-036`).",
          deviationIds: ["DEV-036", "DEV-092"],
        },
      },
    ],
  },

  // ===========================================================================
  // ACT 3 — Building the Payment Rails: Gateways, AI Spec Importer, Wizard,
  //         Credentials, Rails & Circuit Breakers
  // ===========================================================================
  {
    id: "act-03",
    number: 3,
    title: "Building the Payment Rails — Gateways, AI Spec Importer, Wizard, Credentials, Rails & Circuit Breakers",
    subtitle: "Four-layer catalog mastery: AI Spec Importer, 8-step Gateway Wizard, AES-256-GCM vault credentials, 9 collection modes, and outcome-based circuit breakers",
    chapterTag: "Act 3 · Payment Catalog & Resilience Engineering",
    storyPrologue:
      "A national payment gateway lives or dies by how safely it integrates Libya's diverse banks and mobile wallets — Moamalat, Sadad, Edfali, MobiCash, Tadawul, LyPay, OnePay, and beyond — without deploying brittle bank-specific code. Gateway Architect Youssef El-Kikly joins Tariq to assemble the entire four-layer catalog (`Gateway -> Credential Set -> Rail -> Route`): importing a gateway spec via the AI Spec Importer, walking every step of the 8-step Gateway Version Wizard through its 15-scenario suite and 12 Go-Live Gates, locking secrets inside the write-only AES-256-GCM vault, uploading brand assets, and arming the outcome-based circuit breaker.",
    storyEpilogue:
      "The four-layer catalog is wired end-to-end: gateway specs pass 4-layer verification and deterministic dry-run suites, vault credentials are encrypted write-only with automated expiry monitoring, all 9 payer collection modes and custom field schemas are mapped, and routing rules feature live outcome-based circuit breakers with asymmetric maker-checker overrides. Now it's time to unleash the parallel Sandbox plane and 20-protocol Fake Payment Rails lab in Act 4.",
    personas: [
      "Youssef El-Kikly (GATEWAY_ADMIN / Gateway Solutions Architect)",
      "Tariq Al-Mansouri (GATEWAY_ADMIN / Platform Maker)",
      "Salma Ben-Ali (SECURITY_ADMIN / Governance Checker)",
    ],
    estimatedMinutes: 75,
    steps: [
      {
        id: "act03-s01",
        actId: "act-03",
        sceneTitle: "Scene 3.1 · Gateway Registry, Health Telemetry & Smart AI Spec Importer",
        title: "Gateway Registry, Health Telemetry & Smart AI Spec Importer",
        narrative:
          "Youssef opens `/gateways` to audit installed gateway versions, inspect live telemetry inside `GatewayHealthDrawer`, and confirm instant rollback readiness. Then he opens `/gateways/ai-import` — the Smart AI Integration Importer — pulling the official canonical AI transcript across all 8 rail kinds (`embedded`, `generic`, `hybrid`, `otp`, `otp_pull`, `push_approval`, `qr_display`, `redirect`), validating a vendor JSON spec through all 4 verification layers (with automated repair prompt generation on defects), and importing a draft version guarded by safeguard card `sg-ai-import-draft`.",
        portal: "admin-front",
        routePath: "/gateways/ai-import",
        persona: "Youssef El-Kikly (GATEWAY_ADMIN)",
        requiredAuthorities: ["gateway:read", "gateway:write"],
        estimatedMinutes: 18,
        learning: {
          whyItExists:
            "Hand-authoring complex bank integration JSON for dozens of endpoints, transforms, and error maps is slow and error-prone. The Smart AI Spec Importer gives engineers a deterministic, version-pinned prompt transcript and a 4-layer static verifier so AI-assisted specs can be drafted in minutes without ever bypassing governance or Go-Live Gates.",
          underTheHood:
            "`GET /gateways/ai-transcript?kind=...` builds a structured LLM integration guide from `TranscriptBuilder.ts` specialized for 8 rail kinds (`embedded`, `generic`, `hybrid`, `otp`, `otp_pull`, `push_approval`, `qr_display`, `redirect`). Submitting a draft to `POST /gateways/spec-verify` runs 4 deterministic layers: (1) JSON/schema structure, (2) closed `TransformPipe[]` & dot-path syntax, (3) flow/crypto/status completeness, and (4) security & secret-handling invariants — emitting a targeted repair prompt if any layer fails. `POST /gateways/spec-import` (protected by `sg-ai-import-draft`) materializes a `DRAFT` `GatewayVersion` only; it never publishes directly to Live.",
          keyInvariants: [
            "Every `payment_attempts` row pins `gateway_version_id` at creation; rolling back a gateway (`POST /gateways/:id/rollback`) never disrupts in-flight attempts.",
            "AI Spec Importer only creates `DRAFT` versions — drafts must still pass the 15-scenario simulator suite and four-eyes approval before going active.",
            "The closed `TransformPipe[]` library forbids arbitrary JS/eval expressions inside imported specs.",
            "On Rust (`core-rs`), the AI Spec Importer endpoints intentionally return `501 NOT_IMPLEMENTED_ROUTE` (`DEV-089`) rather than pretending to succeed.",
          ],
          guideRefs: ["book-3-chapter-3.1", "book-5-chapter-5.1", "book-6-chapter-6.2"],
          academyRefs: ["GATEWAY_ADMIN"],
          watchOutFor: [
            "**Expected Rust `501` (`RUST_501_DEFERRED`):** On the Rust stack, `GET /gateways/ai-transcript`, `POST /gateways/spec-verify`, and `POST /gateways/spec-import` return HTTP `501` with `code: \"NOT_IMPLEMENTED_ROUTE\"` (`DEV-089`). Mark this check `RUST_501_EXPECTED` when testing pure Rust.",
          ],
        },
        checks: [
          {
            id: "act03-s01-c1",
            kind: "ROUTE",
            label: "Gateway Registry listing & creation (`/gateways`, `GET/POST /gateways`)",
            detail:
              "Open `/gateways`, review active/draft versions, and create a new sandbox/test gateway shell via `POST /gateways`.",
            expectedOutcome:
              "Registry lists gateways with active version badge, rail kind, and health status; new gateway creates cleanly in draft state.",
          },
          {
            id: "act03-s01-c2",
            kind: "DIALOG",
            label: "`GatewayHealthDrawer` telemetry (`GET /gateways/:id/health`)",
            detail:
              "Click the Health telemetry action on an active gateway row to open `GatewayHealthDrawer`.",
            expectedOutcome:
              "Drawer displays recent success/error rates, p50/p95 latency, open-breaker routes, and recent failure breakdown from `GET /gateways/:id/health`.",
          },
          {
            id: "act03-s01-c3",
            kind: "API",
            label: "Gateway version rollback (`POST /gateways/:id/rollback`)",
            detail:
              "On a gateway with at least two published versions, test rollback to the previous known-good version via `POST /gateways/:id/rollback`.",
            expectedOutcome:
              "Active version pointer switches cleanly to the prior version while preserving historical version immutability and audit logging.",
          },
          {
            id: "act03-s01-c4",
            kind: "TRANSCRIPT",
            label: "AI Transcript generator across all 8 rail kinds (`GET /gateways/ai-transcript`)",
            detail:
              "On `/gateways/ai-import`, select and fetch the AI transcript for each of the 8 rail kinds: `embedded`, `generic`, `hybrid`, `otp`, `otp_pull`, `push_approval`, `qr_display`, and `redirect`.",
            expectedOutcome:
              "All 8 kinds return complete, non-empty canonical markdown transcripts containing valid schema rules and `TransformPipe[]` examples (TS stack).",
          },
          {
            id: "act03-s01-c5",
            kind: "API",
            label: "4-layer spec verification & repair prompt (`POST /gateways/spec-verify`)",
            detail:
              "Paste a deliberately flawed spec (e.g., invalid transform pipe + missing inquiry status rule) and click `Verify spec`; then fix the errors using the generated repair prompt and re-verify.",
            expectedOutcome:
              "First verification flags exact layer failures and renders a copyable repair prompt; corrected spec passes all 4 verification layers green.",
          },
          {
            id: "act03-s01-c6",
            kind: "DIALOG",
            label: "Safeguard card `sg-ai-import-draft` & draft import (`POST /gateways/spec-import`)",
            detail:
              "Click `Import as Draft` on a verified spec, complete the `sg-ai-import-draft` safeguard confirmation card, and submit.",
            expectedOutcome:
              "`sg-ai-import-draft` gates execution until acknowledged; `POST /gateways/spec-import` creates a new `DRAFT` `GatewayVersion` and offers direct navigation into `/gateways/wizard/:id`.",
          },
          {
            id: "act03-s01-c7",
            kind: "PARITY",
            label: "Rust `501 NOT_IMPLEMENTED_ROUTE` contract check (`DEV-089`)",
            detail:
              "When running against Rust (`core-rs`), invoke `GET /gateways/ai-transcript`, `POST /gateways/spec-verify`, and `POST /gateways/spec-import`.",
            expectedOutcome:
              "Rust core explicitly returns HTTP `501` with `{\"code\":\"NOT_IMPLEMENTED_ROUTE\", ...}` rather than a 404 or fake 200.",
          },
        ],
        apis: [
          "GET /v1/admin/gateways",
          "POST /v1/admin/gateways",
          "GET /v1/admin/gateways/:id/health",
          "POST /v1/admin/gateways/:id/rollback",
          "GET /v1/admin/gateways/ai-transcript",
          "POST /v1/admin/gateways/spec-verify",
          "POST /v1/admin/gateways/spec-import",
        ],
        workers: ["GatewayHealthWorker"],
        transcripts: [
          "gateway-ai-embedded",
          "gateway-ai-generic",
          "gateway-ai-hybrid",
          "gateway-ai-otp",
          "gateway-ai-otp_pull",
          "gateway-ai-push_approval",
          "gateway-ai-qr_display",
          "gateway-ai-redirect",
        ],
        safeguardCards: ["sg-ai-import-draft"],
        dataActionIds: ["cli-seed-fake-rails", "cli-verify-transcripts"],
        rustParity: {
          status: "RUST_501_DEFERRED",
          note: "Gateway registry, health drawer, and rollback are ported, while AI Spec Importer (`GET /gateways/ai-transcript`, `POST /gateways/spec-verify`, `POST /gateways/spec-import`) intentionally returns `501 NOT_IMPLEMENTED_ROUTE` in `core-rs` (`DEV-089`).",
          deviationIds: ["DEV-089"],
        },
      },
      {
        id: "act03-s02",
        actId: "act-03",
        sceneTitle: "Scene 3.2 · The 8-Step Gateway Version Wizard & 12 Go-Live Gates",
        title: "The 8-Step Gateway Version Wizard, Dry-Run & 12 Go-Live Gates",
        narrative:
          "Opening `/gateways/wizard/:id` on the newly drafted gateway version, Youssef walks through all 8 wizard tabs in order: Identity, Environments (running live `Credential check`), Customer Catalog, Crypto Profile (testing HMAC/RSA vectors with `Test Signature`), Flow Builder (`Preview` rendered HTTP requests), Client Action (verifying the mandatory `Must Inquire` trust rule), Status Rules + Error Maps, and finally the Simulator — executing a live `Dry Run`, passing the 15-scenario `Run Suite`, verifying all 12 Go-Live Gates, and submitting for four-eyes approval via `sg-submit-gateway-version`.",
        portal: "admin-front",
        routePath: "/gateways/wizard/:id",
        persona: "Youssef El-Kikly (GATEWAY_ADMIN) & Salma Ben-Ali (SECURITY_ADMIN)",
        requiredAuthorities: ["gateway:write", "gateway:test", "approval:check"],
        estimatedMinutes: 22,
        learning: {
          whyItExists:
            "Shipping a misconfigured bank flow to live checkout can charge consumers without crediting merchants or silently drop webhook signatures. The 8-step wizard and 12 Go-Live Gates force every integration through cryptographic signature tests, `Must Inquire` browser-distrust verification, and a 15-scenario automated test suite before any checker can approve it.",
          underTheHood:
            "Each wizard step persists its domain slice via `PUT /gateway-versions/:vid/*`. The Universal Flow Engine executes declarative HTTP steps with dot-path selectors and `TransformPipe[]` transforms, while `CryptoProfile` supports 6 canonicalization modes (`SORTED_KEY_VALUE_AMP`, `TIMESTAMP_DOT_RAW_BODY`, `SORTED_VALUES_HASH`, `RAW_BODY`, `TEMPLATE_STRING`, `JSON_CANONICAL`). `POST /gateway-versions/:vid/dry-run` renders and traces a single payment flow, `POST .../run-suite` executes the 15-scenario compliance matrix (happy path, decline, timeout/UNKNOWN, invalid signature, replay, duplicate, etc.), and `POST .../submit-approval` (gated by `sg-submit-gateway-version`) verifies all 12 Go-Live Gates before queueing a `GATEWAY_VERSION` approval ticket.",
          keyInvariants: [
            "Axis B rule (`Must Inquire`): browser return URLs are untrusted hints — the engine must confirm final payment status via server-to-server inquiry or verified signed webhook.",
            "Moamalat-style hex keys require `secret_key_encoding = HEX` in `CryptoProfile`; `Test Signature` proves canonicalization before runtime.",
            "`Submit For Approval` stays blocked until all 12 Go-Live Gates and the 15-scenario `Run Suite` pass.",
            "On Rust (`core-rs`), `GATEWAY_VERSION` approval *execution* currently returns `501 APPROVAL_SUBJECT_NOT_PORTED` (`DEV-081`), and `run-suite` uses deterministic fixtures (`DEV-088`).",
          ],
          guideRefs: [
            "book-4-chapter-4.2",
            "book-5-chapter-5.2",
            "book-5-chapter-5.3",
            "book-6-chapter-6.1",
            "book-12-chapter-12.1",
          ],
          academyRefs: ["GATEWAY_ADMIN"],
          watchOutFor: [
            "**Expected Rust `501` (`RUST_501_DEFERRED`):** Submitting a `GATEWAY_VERSION` approval works, but clicking Approve as the Checker on `core-rs` intentionally returns `501 APPROVAL_SUBJECT_NOT_PORTED` (`DEV-081`). Verify full approval activation on TS stack and assert the clean `501` guard on Rust.",
          ],
        },
        checks: [
          {
            id: "act03-s02-c1",
            kind: "ROUTE",
            label: "Steps 1 & 2 — Identity & Environments + `Credential check`",
            detail:
              "On `/gateways/wizard/:id`, configure Step 1 (Identity: code, bilingual names, rail kind, timeout budgets) and Step 2 (Environments: Sandbox/Live base URLs, credential binding) and click `Credential check`.",
            expectedOutcome:
              "Both steps persist cleanly via `PUT /gateway-versions/:vid/*`; `Credential check` verifies vault reference validity without exposing secret values.",
          },
          {
            id: "act03-s02-c2",
            kind: "UI_BUTTON",
            label: "Steps 3 & 4 — Customer Catalog & Crypto Profile + `Test Signature`",
            detail:
              "Configure Step 3 (Customer Catalog payer fields) and Step 4 (`CryptoProfile` canonicalization mode, key encoding `UTF8`/`HEX`, digest), then click `Test Signature` with sample payload.",
            expectedOutcome:
              "`Test Signature` displays the exact canonical pre-image string and computed HMAC/RSA signature matching the reference vector.",
          },
          {
            id: "act03-s02-c3",
            kind: "UI_BUTTON",
            label: "Steps 5 & 6 — Flow Builder (`Preview`) & Client Action (`Must Inquire`)",
            detail:
              "Edit initiate/confirm/inquiry steps in Step 5 (`Flow Builder`), click `Preview` to inspect resolved request templates, then configure Step 6 (`Client Action`) and verify the `Must Inquire` enforcement toggle.",
            expectedOutcome:
              "`Preview` shows fully resolved URL, headers, and body with masked secrets; `Must Inquire` rule prevents browser-only confirmation from finalizing a payment.",
          },
          {
            id: "act03-s02-c4",
            kind: "API",
            label: "Step 7 — Status Rules & Error Maps",
            detail:
              "Configure provider status-to-`AttemptStatus` mapping rules (`SUCCEEDED`, `FAILED`, `PENDING`, `UNKNOWN`) and localized EN/AR payer error maps in Step 7, then save.",
            expectedOutcome:
              "Unknown/ambiguous HTTP 5xx or timeout responses map conservatively to `UNKNOWN` (never `FAILED` prematurely), and error maps include both English and Arabic text.",
          },
          {
            id: "act03-s02-c5",
            kind: "API",
            label: "Step 8 Simulator — `Dry Run` (`POST /gateway-versions/:vid/dry-run`)",
            detail:
              "Open Step 8 (`Simulator`), enter test checkout parameters, and click `Dry Run`.",
            expectedOutcome:
              "`POST .../dry-run` executes the flow step-by-step against the target/sandbox endpoint and returns sanitized request/response traces with computed status.",
          },
          {
            id: "act03-s02-c6",
            kind: "API",
            label: "Step 8 Simulator — 15-Scenario `Run Suite` & 12 Go-Live Gates (`POST .../run-suite`)",
            detail:
              "Click `Run Suite` to execute all 15 compliance scenarios and inspect the 12 Go-Live Gates readiness checklist.",
            expectedOutcome:
              "All 15 scenarios report pass/fail breakdown clearly; all 12 Go-Live Gates turn green once suite, inquiry, crypto, and error-map prerequisites are met.",
          },
          {
            id: "act03-s02-c7",
            kind: "DIALOG",
            label: "`Submit For Approval` + safeguard card `sg-submit-gateway-version`",
            detail:
              "Click `Submit For Approval`, complete safeguard card `sg-submit-gateway-version`, and submit `POST /gateway-versions/:vid/submit-approval`.",
            expectedOutcome:
              "Draft transitions to `PENDING_APPROVAL` and creates a `GATEWAY_VERSION` approval ticket visible in `/approvals` for Checker Salma.",
          },
          {
            id: "act03-s02-c8",
            kind: "PARITY",
            label: "Rust `501 APPROVAL_SUBJECT_NOT_PORTED` & deterministic suite parity (`DEV-081`, `DEV-088`)",
            detail:
              "On Rust (`core-rs`), run `POST .../run-suite` and attempt to execute approval on the queued `GATEWAY_VERSION` request as Checker Salma.",
            expectedOutcome:
              "Rust `run-suite` returns deterministic fixture verdicts (`DEV-088`), and `GATEWAY_VERSION` approval execution fails closed with HTTP `501 APPROVAL_SUBJECT_NOT_PORTED` (`DEV-081`).",
          },
        ],
        apis: [
          "GET /v1/admin/gateway-versions/:vid",
          "PUT /v1/admin/gateway-versions/:vid/identity",
          "PUT /v1/admin/gateway-versions/:vid/environments",
          "PUT /v1/admin/gateway-versions/:vid/catalog",
          "PUT /v1/admin/gateway-versions/:vid/crypto",
          "PUT /v1/admin/gateway-versions/:vid/flows",
          "PUT /v1/admin/gateway-versions/:vid/client-action",
          "PUT /v1/admin/gateway-versions/:vid/status-rules",
          "POST /v1/admin/gateway-versions/:vid/dry-run",
          "POST /v1/admin/gateway-versions/:vid/run-suite",
          "POST /v1/admin/gateway-versions/:vid/submit-approval",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: ["sg-submit-gateway-version"],
        dataActionIds: ["cli-seed-fake-rails"],
        rustParity: {
          status: "RUST_501_DEFERRED",
          note: "Wizard editing and deterministic `run-suite` (`DEV-088`) work on `core-rs`, but executing a `GATEWAY_VERSION` approval returns `501 APPROVAL_SUBJECT_NOT_PORTED` (`DEV-081`).",
          deviationIds: ["DEV-081", "DEV-088"],
        },
      },
      {
        id: "act03-s03",
        actId: "act-03",
        sceneTitle: "Scene 3.3 · Vault Credentials, Payment Rails & Brand Assets",
        title: "Write-Only Vault Credential Sets, Rails, Customer Catalog & Brand Assets",
        narrative:
          "With the gateway blueprint verified, Youssef populates layers 2 and 3 of the payment catalog: creating AES-256-GCM write-only credential sets on `/credential-sets` (testing `EntriesEditor`, `Verify`, `Revoke`, and `ExpiryNoticeWorker` 30d/7d/1d alerts), configuring Payment Rails on `/rails` across all 9 collection modes and custom payer fields (`PUT /rails/:id/fields`), and uploading crisp bank logos through `/assets` and `LogoAssetPicker`.",
        portal: "admin-front",
        routePath: "/credential-sets",
        persona: "Youssef El-Kikly (GATEWAY_ADMIN)",
        requiredAuthorities: ["credential:write", "gateway:write"],
        estimatedMinutes: 17,
        learning: {
          whyItExists:
            "Separating Credential Sets from Gateways lets the gateway share one protocol definition across multiple bank MIDs, rotate secrets with zero downtime, and guarantee that once a bank API key or mTLS certificate is entered, no human or API call can ever read it back in plaintext.",
          underTheHood:
            "`EntriesEditor` sends secret key/value pairs over TLS to `core-back`, which encrypts them with AES-256-GCM using `KMS_MASTER_KEY` and stores only ciphertext + key metadata. `GET /credential-sets` returns entry names and masked placeholders only. `POST /credential-sets/:id/verify` executes an outbound probe (or dry-run when `CREDENTIAL_REVERIFY_DRY_RUN=true`). `ExpiryNoticeWorker` scans `expires_at` on credentials and certificates, emitting escalating notices at 30d, 7d, and 1d thresholds. On `/rails`, each rail defines one of the 9 Axis A collection modes and binds its brand logo via `POST /assets/upload` -> `GET /assets/:id/content`.",
          keyInvariants: [
            "Write-only vault invariant: once saved, secret entries in `credential_sets` can only be overwritten or revoked — never read back in plaintext via UI, API, or logs.",
            "Revoked credential sets (`POST /credential-sets/:id/revoke`) are immediately rejected by the egress flow engine.",
            "Uploaded brand assets validate MIME type and size limits via `/assets/upload` before serving through `/assets/:id/content`.",
            "All 9 Axis A collection modes (`REDIRECT`, `OTP`, `OTP_PULL`, `PUSH_APPROVAL`, `QR_DISPLAY`, `EMBEDDED_WIDGET`, `CARD_HOSTED`, `USSD_CODE`, `BANK_TRANSFER` / configured rail modes) enforce matching customer field schemas.",
          ],
          guideRefs: ["book-3-chapter-3.1", "book-4-chapter-4.1", "book-12-chapter-12.2"],
          academyRefs: ["GATEWAY_ADMIN", "SECURITY_ADMIN"],
          watchOutFor: [
            "Check `CREDENTIAL_REVERIFY_DRY_RUN` in local environments: when enabled, `Verify` validates structure and decryptability without calling live external bank hosts.",
            "In Rust (`DEV-055`), per-credential mTLS CAs augment the trust store rather than replacing system roots.",
          ],
        },
        checks: [
          {
            id: "act03-s03-c1",
            kind: "DIALOG",
            label: "Create write-only Credential Set via `EntriesEditor` (`POST /credential-sets`)",
            detail:
              "Open `/credential-sets`, click `New Credential Set`, add secret entries (API key, HMAC secret, expiration date) in `EntriesEditor`, save, then reopen the record (`GET /credential-sets`).",
            expectedOutcome:
              "Credential Set saves with AES-256-GCM encryption; reopening displays entry keys with masked write-only inputs and zero plaintext in network responses.",
          },
          {
            id: "act03-s03-c2",
            kind: "UI_BUTTON",
            label: "Credential partial rotation (`PUT /credential-sets/:id`) & `Verify` (`POST /:id/verify`)",
            detail:
              "Rotate a single secret entry without touching sibling entries, save, then click `Verify`.",
            expectedOutcome:
              "Unedited sibling secrets remain intact (not wiped by mask placeholders); `POST /credential-sets/:id/verify` returns verification telemetry respecting `CREDENTIAL_REVERIFY_DRY_RUN`.",
          },
          {
            id: "act03-s03-c3",
            kind: "UI_BUTTON",
            label: "Credential revocation (`POST /credential-sets/:id/revoke`)",
            detail:
              "Click `Revoke` on a disposable test Credential Set and confirm the dialog.",
            expectedOutcome:
              "Status transitions to `REVOKED` with audit log entry; subsequent verify or route binding against the revoked credential set is blocked.",
          },
          {
            id: "act03-s03-c4",
            kind: "WORKER",
            label: "`ExpiryNoticeWorker` 30d / 7d / 1d notice threshold verification",
            detail:
              "Inspect a credential set configured with an approaching expiry date (within 30d, 7d, or 1d) and confirm `ExpiryNoticeWorker` emits expiry notices without duplicating alerts per threshold.",
            expectedOutcome:
              "Worker records threshold-deduplicated expiry notices (30d/7d/1d) and surfaces upcoming expiry badges in `/credential-sets`.",
          },
          {
            id: "act03-s03-c5",
            kind: "ROUTE",
            label: "Payment Rails & 9 Collection Modes (`/rails`)",
            detail:
              "Open `/rails`, inspect seeded Libyan rails across all 9 collection modes, and open a rail's Customer Catalog tab to edit and save payer input fields (`PUT /rails/:id/fields`).",
            expectedOutcome:
              "All 9 collection modes render with bilingual labels; `PUT /rails/:id/fields` persists validation regexes, masks, and EN/AR labels that drive `checkout-front` inputs.",
          },
          {
            id: "act03-s03-c6",
            kind: "UI_BUTTON",
            label: "Brand Asset upload & `LogoAssetPicker` (`/assets`, `POST /assets/upload`, `GET /assets/:id/content`)",
            detail:
              "Open `/assets` (or `LogoAssetPicker` inside `/rails`), upload a PNG/SVG logo via `POST /assets/upload`, attach it to a rail, and verify image rendering via `GET /assets/:id/content`.",
            expectedOutcome:
              "Asset uploads cleanly, rejects disallowed executable MIME types, renders crisp thumbnails in both `/assets` and `/rails`, and binds to the rail record.",
          },
          {
            id: "act03-s03-c7",
            kind: "PARITY",
            label: "TS vs Rust vault decryption, mTLS trust & asset serving parity",
            detail:
              "Verify credential sets encrypted by TS can be listed/verified by Rust (`core-rs`) and `/assets/:id/content` streams identical bytes and content-type headers.",
            expectedOutcome:
              "Cross-stack AES-256-GCM interoperability holds cleanly (`DEV-055`, `DEV-078`).",
          },
        ],
        apis: [
          "GET /v1/admin/credential-sets",
          "POST /v1/admin/credential-sets",
          "PUT /v1/admin/credential-sets/:id",
          "POST /v1/admin/credential-sets/:id/verify",
          "POST /v1/admin/credential-sets/:id/revoke",
          "GET /v1/admin/rails",
          "PUT /v1/admin/rails/:id/fields",
          "POST /v1/admin/assets/upload",
          "GET /v1/admin/assets/:id/content",
        ],
        workers: ["ExpiryNoticeWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-seed-fake-rails", "cli-db-seed"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Vault credentials, rails, customer fields, and assets are ported in `core-rs`; note `DEV-055` (per-credential mTLS CA augmentation) and `DEV-078` (Tripoli UTC+2 offset in `ExpiryNoticeWorker`).",
          deviationIds: ["DEV-055", "DEV-078"],
        },
      },
      {
        id: "act03-s04",
        actId: "act-03",
        sceneTitle: "Scene 3.4 · Routing Rules & Outcome-Based Circuit Breaker",
        title: "Routing Rules & Outcome-Based Circuit Breaker (`RouteHealthDrawer`)",
        narrative:
          "Completing layer 4 of the catalog on `/routes`, Youssef configures a payment route using `CostModelBuilder`, `RouteScopeBuilder`, and `MaintenanceWindowsBuilder` (gated by `sg-edit-route`). Then he opens the 760px `RouteHealthDrawer` to inspect 5-minute `GatewayHealthWorker` outcome buckets and canary percentages, fires a live `Run probe now`, and tests the asymmetric circuit-breaker override governance: forcing `DEGRADED` or `OPEN_BREAKER` takes effect immediately to protect payers, whereas forcing `HEALTHY` or clearing an override queues a `202 ROUTE_HEALTH_OVERRIDE` maker-checker approval.",
        portal: "admin-front",
        routePath: "/routes",
        persona: "Youssef El-Kikly (GATEWAY_ADMIN) & Salma Ben-Ali (SECURITY_ADMIN)",
        requiredAuthorities: ["gateway:write", "approval:check"],
        estimatedMinutes: 18,
        learning: {
          whyItExists:
            "When an upstream bank switch starts timing out, continuing to send 100% of checkout traffic into a black hole ruins conversion and creates waves of `UNKNOWN` operator cases. Outcome-based circuit breakers automatically trip unhealthy routes, shift traffic to healthy backups or canary slices, and enforce four-eyes discipline before reopening a broken rail.",
          underTheHood:
            "Routes bind `GatewayVersion + CredentialSet + Rail` with weight, currency/merchant/amount scope (`RouteScopeBuilder`), provider cost model (`CostModelBuilder`), and scheduled maintenance windows (`MaintenanceWindowsBuilder`). `GatewayHealthWorker` aggregates payment outcomes into rolling 5-minute buckets (`route_health_buckets`), computing health state (`HEALTHY`, `DEGRADED`, `OPEN_BREAKER`) and canary traffic percentages. In `RouteHealthDrawer`, `POST /routes/:id/health/probe` triggers an active probe; forcing `DEGRADED`/`OPEN_BREAKER` executes immediately (fail-safe emergency brake), while forcing `HEALTHY` or clearing an override returns `202 ROUTE_HEALTH_OVERRIDE` requiring Checker ratification.",
          keyInvariants: [
            "Visible Rails Formula: a rail only appears at checkout if its GatewayVersion is active, CredentialSet is active, Route is enabled & in scope, and Circuit Breaker is not `OPEN_BREAKER` (unless in canary window).",
            "Asymmetry rule on circuit-breaker overrides: tightening (`DEGRADED` / `OPEN_BREAKER`) is immediate; relaxing (`HEALTHY` / clear override) requires `202 ROUTE_HEALTH_OVERRIDE` maker-checker approval.",
            "Provider cost edits (`CostModelBuilder`) use Decimal arithmetic — never floating point.",
            "Editing a live route triggers safeguard card `sg-edit-route` before submitting.",
          ],
          guideRefs: ["book-3-chapter-3.2", "book-2-chapter-2.3"],
          academyRefs: ["GATEWAY_ADMIN", "OPERATOR"],
          watchOutFor: [
            "Remember to clear or restore any forced `OPEN_BREAKER` override on your primary test route after verifying `RouteHealthDrawer`, otherwise later checkout acts will skip that rail!",
            "Check `DEV-019` on Rust: visible-rails ordering uses `weight + route_id` deterministically.",
          ],
        },
        checks: [
          {
            id: "act03-s04-c1",
            kind: "DIALOG",
            label: "Route authoring — `CostModelBuilder`, `RouteScopeBuilder`, `MaintenanceWindowsBuilder` & `sg-edit-route`",
            detail:
              "On `/routes`, create or edit a route configuring fixed+percent provider cost (`CostModelBuilder`), currency/amount/merchant scope (`RouteScopeBuilder`), and a scheduled window (`MaintenanceWindowsBuilder`), then complete `sg-edit-route`.",
            expectedOutcome:
              "`sg-edit-route` safeguard card confirms impact before `POST/PATCH /routes` commits; Decimal cost rates and maintenance windows persist cleanly.",
          },
          {
            id: "act03-s04-c2",
            kind: "UI_BUTTON",
            label: "Route state toggle (`POST /routes/:id/state`)",
            detail:
              "Toggle a test route between `ENABLED` and `DISABLED` via `POST /routes/:id/state` and observe status chips.",
            expectedOutcome:
              "Route state updates immediately with audit trail and updates checkout rail visibility accordingly.",
          },
          {
            id: "act03-s04-c3",
            kind: "DIALOG",
            label: "760px `RouteHealthDrawer` — Health & Evidence tabs",
            detail:
              "Click the health badge on a route row to open the 760px `RouteHealthDrawer`, and inspect both the `Health` and `Evidence` tabs.",
            expectedOutcome:
              "Drawer renders cleanly at 760px width; `Health` tab shows live state, canary %, and 5-minute bucket metrics from `GatewayHealthWorker`; `Evidence` tab shows recent failure/probe samples.",
          },
          {
            id: "act03-s04-c4",
            kind: "UI_BUTTON",
            label: "On-demand probe (`Run probe now` -> `POST /routes/:id/health/probe`)",
            detail:
              "Inside `RouteHealthDrawer`, click `Run probe now` and observe the probe result and updated evidence log.",
            expectedOutcome:
              "`POST /routes/:id/health/probe` executes a live probe, returns latency and verdict, and appends a fresh evidence entry.",
          },
          {
            id: "act03-s04-c5",
            kind: "INVARIANT",
            label: "Immediate force `DEGRADED` / `OPEN_BREAKER` override (Asymmetry Rule)",
            detail:
              "Inside `RouteHealthDrawer`, force the test route into `DEGRADED` and then `OPEN_BREAKER` with an incident reason.",
            expectedOutcome:
              "Both tightening overrides apply immediately (HTTP 200) without waiting for a second checker, updating the route badge to `OPEN_BREAKER`.",
          },
          {
            id: "act03-s04-c6",
            kind: "API",
            label: "Maker-checker `202 ROUTE_HEALTH_OVERRIDE` to force `HEALTHY` or clear override",
            detail:
              "Attempt to force the `OPEN_BREAKER` route back to `HEALTHY` (or clear the override), then approve the pending ticket as Checker Salma in `/approvals`.",
            expectedOutcome:
              "Initial request returns HTTP `202` creating a `ROUTE_HEALTH_OVERRIDE` approval ticket; route stays protected until Checker Salma approves, at which point health returns to `HEALTHY`.",
          },
          {
            id: "act03-s04-c7",
            kind: "WORKER",
            label: "`GatewayHealthWorker` 5-minute bucket aggregation & canary %",
            detail:
              "Verify `GatewayHealthWorker` refreshes 5-minute rolling buckets and exposes canary percentage when a route enters half-open recovery.",
            expectedOutcome:
              "Bucket counts reflect recent attempts and canary percentage displays cleanly inside `RouteHealthDrawer`.",
          },
          {
            id: "act03-s04-c8",
            kind: "PARITY",
            label: "TS vs Rust route health & `ROUTE_HEALTH_OVERRIDE` approval parity",
            detail:
              "Compare `RouteHealthDrawer` endpoints, probe output, and `ROUTE_HEALTH_OVERRIDE` approval execution across TS and Rust stacks.",
            expectedOutcome:
              "Both stacks enforce identical asymmetry rules and deterministic visible-rail ordering (`DEV-019`).",
          },
        ],
        apis: [
          "GET /v1/admin/routes",
          "POST /v1/admin/routes",
          "PATCH /v1/admin/routes/:id",
          "POST /v1/admin/routes/:id/state",
          "GET /v1/admin/routes/:id/health",
          "POST /v1/admin/routes/:id/health/probe",
          "POST /v1/admin/routes/:id/health/override",
        ],
        workers: ["GatewayHealthWorker"],
        transcripts: [],
        safeguardCards: ["sg-edit-route"],
        dataActionIds: ["cli-seed-fake-rails", "cli-parity-replay"],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "Routes, `RouteHealthDrawer`, active probes, and `ROUTE_HEALTH_OVERRIDE` governance execution are ported in `core-rs`; visible-rails tie-breaking uses `weight + route_id` (`DEV-019`).",
          deviationIds: ["DEV-019"],
        },
      },
    ],
  },

  // ===========================================================================
  // ACT 4 — Entering the Parallel Sandbox Plane & Fake Payment Rails Lab
  // ===========================================================================
  {
    id: "act-04",
    number: 4,
    title: "Entering the Parallel Sandbox Plane & Fake Payment Rails Lab",
    subtitle: "Physical Live/Sandbox isolation, Admin Sandbox Control, 20-protocol Fake Payment Rails simulator, 5 seeded personas, chaos injection, and the 34-route Admin Sandbox Mirror",
    chapterTag: "Act 4 · Parallel Sandbox & Bank Emulation Lab",
    storyPrologue:
      "Before letting Al-Noor Tech touch real Libyan Dinars, Tariq and Youssef stress-test the gateway's crown jewel for developer and QA safety: the physically isolated Sandbox Execution Plane (`EXECUTION_PLANE=SANDBOX` on `:4005`/`:4015`) paired with the 20-protocol Fake Payment Rails emulator (`fake-rails-back :4104` & `fake-rails-front :5104`). They seed synthetic sandbox history, manipulate payer wallets, clearing pools, chaos matrices, and webhooks from both Admin Control and the standalone Tester Portal, and finally step through the amber-bannered 34-route Admin Sandbox Live Mirror.",
    storyEpilogue:
      "The parallel universe is battle-tested: Sandbox operations are hermetically sealed from Live Postgres by database plane triggers, all 20 Libyan and card protocols respond realistically across 5 payer personas and chaos presets, and every admin screen is mirrored safely inside `/sandbox/mirror/*` with one-click return to Live. Al-Noor Tech is ready to apply for merchant onboarding in Act 5.",
    personas: [
      "Tariq Al-Mansouri (GATEWAY_ADMIN / Sandbox Controller)",
      "Youssef El-Kikly (GATEWAY_ADMIN / Rails & Chaos Engineer)",
      "Nadia Al-Werfalli (OPERATOR / QA Verifier)",
    ],
    estimatedMinutes: 65,
    steps: [
      {
        id: "act04-s01",
        actId: "act-04",
        sceneTitle: "Scene 4.1 · Parallel Sandbox Execution Plane & Control Center",
        title: "Parallel Sandbox Execution Plane & Admin Sandbox Control",
        narrative:
          "Tariq opens `/sandbox/overview` and `/sandbox/merchants` to prove the Sandbox plane is not a flimsy `is_test=true` boolean column — it is a separate PostgreSQL 18 database and core runtime (`EXECUTION_PLANE=SANDBOX`) protected by database triggers and clean `503 SANDBOX_NODE_UNAVAILABLE` failover. He seeds a sandbox merchant with demo fixtures and historical activity, performs a merchant-scoped reset (`\"RESET\"`), and verifies the confirmation-phrase gate (`\"RESET SANDBOX\"`) on global reset.",
        portal: "admin-front",
        routePath: "/sandbox/overview",
        persona: "Tariq Al-Mansouri (GATEWAY_ADMIN)",
        requiredAuthorities: ["sandbox:read", "sandbox:write"],
        estimatedMinutes: 15,
        learning: {
          whyItExists:
            "Mixing sandbox test payments with live money inside one database invites accidental ledger corruption, polluted AML screenings, and leaked test settlements. Running an isolated `EXECUTION_PLANE=SANDBOX` database lets merchants and QA reset data freely while Live accounting remains mathematically untouchable.",
          underTheHood:
            "`admin-back` routes `/v1/admin/sandbox/*` calls to the Sandbox core (`:4005` TS / `:4015` Rust). If the Sandbox core is down, `admin-back` fails closed with HTTP `503 SANDBOX_NODE_UNAVAILABLE` rather than falling back to Live. Inside Postgres, plane-guard triggers enforce that rows written to the Sandbox DB match `EXECUTION_PLANE=SANDBOX`. Destructive controls require explicit confirmation phrases: `\"RESET\"` for single-merchant reset (`POST /sandbox/reset`) and `\"RESET SANDBOX\"` for global reset (`POST /sandbox/global-reset`).",
          keyInvariants: [
            "Zero cross-plane leakage: seeding or resetting Sandbox never alters a single row in Live PostgreSQL.",
            "Fail-closed routing: if Sandbox core (`:4005`/`:4015`) is unreachable, requests return `503 SANDBOX_NODE_UNAVAILABLE` — never rerouted to Live.",
            "Merchant reset requires exact phrase `\"RESET\"`; global sandbox reset requires exact phrase `\"RESET SANDBOX\"`.",
            "Database `EXECUTION_PLANE=SANDBOX` triggers reject misaligned writes at the SQL layer.",
          ],
          guideRefs: ["book-1-chapter-1.2", "book-3-chapter-3.1"],
          academyRefs: ["GATEWAY_ADMIN", "OPERATOR"],
          watchOutFor: [
            "Only execute `POST /sandbox/global-reset` when you intend to wipe all sandbox merchant data and re-seed; confirm you have re-seeded (`sbx-seed-demo`) before moving to Scene 4.4.",
          ],
        },
        checks: [
          {
            id: "act04-s01-c1",
            kind: "API",
            label: "Sandbox overview telemetry (`GET /sandbox/overview`)",
            detail:
              "Navigate to `/sandbox/overview` and inspect sandbox node health, merchant counts, wallet balances, and recent synthetic activity.",
            expectedOutcome:
              "`GET /sandbox/overview` returns HTTP 200 with `executionPlane: \"SANDBOX\"` metrics and quick links into Sandbox Merchants, Fake Rails, and Mirror routes.",
          },
          {
            id: "act04-s01-c2",
            kind: "ROUTE",
            label: "Sandbox Merchants directory & detail (`/sandbox/merchants`, `/sandbox/merchants/:id`)",
            detail:
              "Open `/sandbox/merchants`, verify listing via `GET /sandbox/merchants`, and drill into a merchant detail page `/sandbox/merchants/:id`.",
            expectedOutcome:
              "Displays sandbox-scoped merchants with API keys, applications, wallets, and dedicated seed/reset controls.",
          },
          {
            id: "act04-s01-c3",
            kind: "UI_BUTTON",
            label: "Seed demo & Seed history (`POST /sandbox/merchants/:id/seed`, `/seed-history`)",
            detail:
              "On `/sandbox/merchants/:id`, click `Seed demo` and then `Seed history`, verifying generated links, transactions, and wallet movements in Sandbox.",
            expectedOutcome:
              "Both endpoints commit realistic demo records inside the Sandbox DB while Live `/dashboard` counters remain completely unchanged.",
          },
          {
            id: "act04-s01-c4",
            kind: "DIALOG",
            label: "Merchant-scoped reset confirmation phrase `\"RESET\"` (`POST /sandbox/reset`)",
            detail:
              "Click `Reset merchant` on `/sandbox/merchants/:id`, first type a wrong phrase (`\"reset\"` or `\"CLEAR\"`), then type exact `\"RESET\"` and confirm.",
            expectedOutcome:
              "Confirm button stays disabled (and server rejects wrong phrase) until exact `\"RESET\"` is supplied; upon confirmation, only that merchant's sandbox transactions/links reset cleanly.",
          },
          {
            id: "act04-s01-c5",
            kind: "DIALOG",
            label: "Global Sandbox Reset confirmation phrase `\"RESET SANDBOX\"` (`POST /sandbox/global-reset`)",
            detail:
              "On `/sandbox/overview`, open Global Reset dialog, verify wrong confirmation text is blocked, then confirm with `\"RESET SANDBOX\"` (and re-seed demo data afterward via `sbx-seed-demo`).",
            expectedOutcome:
              "`POST /sandbox/global-reset` wipes and re-initializes the Sandbox plane cleanly while Live data remains 100% untouched.",
          },
          {
            id: "act04-s01-c6",
            kind: "INVARIANT",
            label: "`EXECUTION_PLANE=SANDBOX` DB trigger & `503 SANDBOX_NODE_UNAVAILABLE` isolation",
            detail:
              "Verify Sandbox DB plane marker/triggers and (in a controlled stop test) stop the Sandbox core briefly while requesting `/sandbox/overview`.",
            expectedOutcome:
              "When Sandbox core is offline, `admin-back` returns HTTP `503` with `code: \"SANDBOX_NODE_UNAVAILABLE\"` and never falls back to Live core (`:4000`).",
          },
          {
            id: "act04-s01-c7",
            kind: "PARITY",
            label: "TS vs Rust Sandbox Control endpoints parity",
            detail:
              "Verify `/sandbox/overview`, `/sandbox/merchants`, and seed/reset actions against Sandbox `core-rs` (`:4015`).",
            expectedOutcome:
              "Same plane isolation, confirm-phrase enforcement, and response envelopes on both stacks.",
          },
        ],
        apis: [
          "GET /v1/admin/sandbox/overview",
          "POST /v1/admin/sandbox/global-reset",
          "GET /v1/admin/sandbox/merchants",
          "GET /v1/admin/sandbox/merchants/:id",
          "POST /v1/admin/sandbox/merchants/:id/seed",
          "POST /v1/admin/sandbox/merchants/:id/seed-history",
          "POST /v1/admin/sandbox/reset",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: [
          "sbx-seed-demo",
          "sbx-seed-history",
          "sbx-reset-merchant",
          "sbx-reset-global",
          "pg-reset-full-sandbox-db",
        ],
        rustParity: {
          status: "EXACT",
          note: "Sandbox plane control, isolation, seeding, and confirmation-guarded resets are ported in `core-rs` (`:4015`).",
        },
      },
      {
        id: "act04-s02",
        actId: "act-04",
        sceneTitle: "Scene 4.2 · Admin Fake Rails Control Center (5 Tabs)",
        title: "Admin Fake Rails Control Center — Accounts, Clearing, Chaos, Txns & Webhooks",
        narrative:
          "Still inside the Admin Portal, Youssef opens `/sandbox/fake-rails` — the embedded control center for Libya's 20 simulated bank & wallet rails. He exercises every single button across all 5 tabs: topping up (`+1,000 LYD`), draining, restoring, creating, resetting, and inspecting simulated payer Accounts; generating bank statements and settling Clearing pools; configuring failure %, latency, auto-approve, and Chaos presets; inspecting and approving/rejecting simulated Transactions; and firing, replaying, or disputing outbound Webhooks.",
        portal: "admin-front",
        routePath: "/sandbox/fake-rails",
        persona: "Youssef El-Kikly (GATEWAY_ADMIN)",
        requiredAuthorities: ["sandbox:read", "sandbox:write"],
        estimatedMinutes: 18,
        learning: {
          whyItExists:
            "Waiting for real Libyan banks to trigger rare failure modes — insufficient funds, 8-second timeouts, settlement statement mismatches, or duplicate webhooks — would make thorough QA impossible. Embedding the Fake Rails Control Center right inside Admin Portal gives operators deterministic, repeatable control over every simulated bank rail.",
          underTheHood:
            "`admin-back` proxies `/v1/admin/sandbox/fake-rails/*` to `fake-rails-back` (`:4104` TS or `fake-rails-rs` `:4104` per `DEV-045`). Each simulated rail maintains virtual customer accounts, per-rail clearing pools, programmable chaos rules (failure probability, fixed/jitter latency, HTTP 5xx/timeout/socket-reset faults, auto-approval toggles), transaction state machines, and a persistent `fake_webhook_deliveries` queue.",
          keyInvariants: [
            "Every simulated payer balance and clearing pool uses exact Decimal arithmetic (no JS float drift).",
            "Chaos rules apply per rail/phase so injecting faults on `sadad` never breaks unrelated `moamalat` tests unless a global preset is selected.",
            "Resetting accounts restores the exact 5 deterministic personas per rail cleanly.",
            "Dispute and webhook replay actions record full delivery attempts in the Webhooks tab.",
          ],
          guideRefs: ["book-5-chapter-5.1", "book-7-chapter-7.1"],
          academyRefs: ["GATEWAY_ADMIN", "OPERATOR"],
          watchOutFor: [
            "Always reset Chaos presets back to `Healthy / Normal` at the end of this scene so subsequent Checkout & Reconciliation acts don't hit leftover fault injection!",
          ],
        },
        checks: [
          {
            id: "act04-s02-c1",
            kind: "UI_BUTTON",
            label: "Accounts tab — `+1,000 LYD`, `Drain`, `Restore`, `Create`, `Reset` & `Inspect` drawer",
            detail:
              "On `/sandbox/fake-rails` -> Accounts tab, click `+1,000 LYD`, `Drain`, and `Restore` on a persona account, open its `Inspect` drawer, create a custom payer account via `Create`, and test `Reset`.",
            expectedOutcome:
              "Balances update accurately in Decimal LYD; `Inspect` drawer displays account status, daily limit usage, and recent ledger hits; `Create` adds a new test payer; `Reset` restores default seeded balances.",
          },
          {
            id: "act04-s02-c2",
            kind: "UI_BUTTON",
            label: "Clearing tab — Pools, `Generate Statement` & `Settle`",
            detail:
              "Switch to the Clearing tab, inspect per-rail clearing pool totals, click `Generate Statement` for a rail, then click `Settle`.",
            expectedOutcome:
              "Statement generates with downloadable CSV/XLSX/JSON artifacts; `Settle` transitions unsettled pool funds cleanly and updates pool balance.",
          },
          {
            id: "act04-s02-c3",
            kind: "DIALOG",
            label: "Chaos tab — Scenario Modal, failure %, latency, auto-approve & presets",
            detail:
              "Switch to the Chaos tab, open the Scenario Modal for a rail, adjust failure %, latency ms, and auto-approve toggle, apply a Chaos preset (e.g., Timeout Storm / Partial Degradation), then reset back to Healthy.",
            expectedOutcome:
              "Chaos parameters persist and visibly reflect in the Chaos matrix; applying a preset updates rail rules atomically and resets cleanly afterward.",
          },
          {
            id: "act04-s02-c4",
            kind: "UI_BUTTON",
            label: "Transactions tab — `Inspect`, `Approve` & `Reject`",
            detail:
              "Switch to the Transactions tab, open `Inspect` on a pending/push-approval transaction, and test manual `Approve` on one pending txn and `Reject` on another.",
            expectedOutcome:
              "`Inspect` shows full protocol payload & state history; `Approve`/`Reject` transitions the simulated transaction and enqueues the matching webhook notification.",
          },
          {
            id: "act04-s02-c5",
            kind: "UI_BUTTON",
            label: "Webhooks tab — `Fire`, `Replay` & `Dispute`",
            detail:
              "Switch to the Webhooks tab, manually `Fire` a callback for a transaction, `Replay` an existing delivery row, and trigger a simulated `Dispute` webhook.",
            expectedOutcome:
              "Each action appends a delivery row showing target URL, HTTP response code, latency, and signature headers.",
          },
          {
            id: "act04-s02-c6",
            kind: "PARITY",
            label: "TS vs Rust `fake-rails-rs` port & control API parity (`DEV-045`)",
            detail:
              "Verify `/sandbox/fake-rails` operates seamlessly against both TS `fake-rails-back` and Rust `fake-rails-rs` on default port `:4104`.",
            expectedOutcome:
              "All 5 tabs load and execute actions cleanly on port `:4104` (`DEV-045`); note `DEV-046`/`DEV-047` differences checked in Scene 4.3.",
          },
        ],
        apis: [
          "GET /v1/admin/sandbox/fake-rails/accounts",
          "POST /v1/admin/sandbox/fake-rails/accounts",
          "POST /v1/admin/sandbox/fake-rails/accounts/:id/topup",
          "POST /v1/admin/sandbox/fake-rails/accounts/:id/drain",
          "POST /v1/admin/sandbox/fake-rails/accounts/:id/restore",
          "POST /v1/admin/sandbox/fake-rails/accounts/reset",
          "GET /v1/admin/sandbox/fake-rails/clearing",
          "POST /v1/admin/sandbox/fake-rails/clearing/statement",
          "POST /v1/admin/sandbox/fake-rails/clearing/settle",
          "GET /v1/admin/sandbox/fake-rails/chaos",
          "PUT /v1/admin/sandbox/fake-rails/chaos/:rail",
          "GET /v1/admin/sandbox/fake-rails/transactions",
          "POST /v1/admin/sandbox/fake-rails/transactions/:id/approve",
          "POST /v1/admin/sandbox/fake-rails/transactions/:id/reject",
          "GET /v1/admin/sandbox/fake-rails/webhooks",
          "POST /v1/admin/sandbox/fake-rails/webhooks/fire",
          "POST /v1/admin/sandbox/fake-rails/webhooks/:id/replay",
          "POST /v1/admin/sandbox/fake-rails/webhooks/dispute",
        ],
        workers: ["AutoApprovalScheduler", "holdSweeper", "WebhookDispatcher"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: [
          "cli-seed-fake-rails",
          "fr-reset-accounts",
          "fr-chaos-preset",
          "fr-generate-statement",
          "fr-settle-clearing",
        ],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "`fake-rails-rs` runs on port `:4104` (`DEV-045`) with full Admin Control parity; see `DEV-046` (plain HTTP webhooks, 501 RSA_SHA256, 499 close instead of TCP RST) and `DEV-047` (XLSX inline strings).",
          deviationIds: ["DEV-045", "DEV-046", "DEV-047"],
        },
      },
      {
        id: "act04-s03",
        actId: "act-04",
        sceneTitle: "Scene 4.3 · Standalone Fake Rails Tester Portal, 20 Protocols & Personas",
        title: "Standalone Fake Rails Tester Portal, 20 Protocols & 5 Customer Personas",
        narrative:
          "Youssef now opens the standalone Fake Rails Tester Portal (`fake-rails-front` on `:5104`), signing into `/login` and touring `/dashboard`, `/transactions`, `/chaos-matrix`, `/statements`, and the simulated payer screens (`/hosted/redirect/:sessionId` and `/hosted/widget-frame`). He audits all 20 emulated protocols and their 5 seeded customer personas per rail (High-Balance 50k, Standard 1.5k, Low Balance 5 LYD, Near Daily Limit 45/50 LYD, Frozen), verifies the 3 hidden background loops (`AutoApprovalScheduler`, `holdSweeper`, `WebhookDispatcher`), documents `BUG-09` nuances (`ly_pay`/`cbl_lypay`, `evopay`/`evo_pay`, and default webhook `/webhook/` path segment), and checks Rust `DEV-046`/`DEV-047`.",
        portal: "fake-rails-front",
        routePath: "/dashboard",
        persona: "Youssef El-Kikly (GATEWAY_ADMIN / Rails Engineer)",
        requiredAuthorities: [],
        estimatedMinutes: 18,
        learning: {
          whyItExists:
            "Engineers debugging protocol-level flows (bank redirect pages, embedded widget iframes, 3DS/OTP handshakes, async push-approval timers, and bank statement formats) need a dedicated bank-side simulator UI completely separate from the gateway Admin Portal.",
          underTheHood:
            "`fake-rails-front` (`:5104`) talks directly to `fake-rails-back` (`:4104`). It emulates 20 realistic payment protocols (including `moamalat`, `sadad`, `edfali`, `mobicash`, `tadawul`, `ly_pay`/`cbl_lypay`, `onepay`, `tlync`, `mypay`, `dpay`, `mpgs`, `evopay`/`evo_pay`, `neompay`, etc.), seeding 5 deterministic customer personas per rail: (1) High-Balance 50,000 LYD, (2) Standard 1,500 LYD, (3) Low Balance 5 LYD, (4) Near Daily Limit 45/50 LYD, and (5) Frozen. Three internal loops keep async rails alive: `AutoApprovalScheduler` auto-approves push/QR txns after configured delay, `holdSweeper` expires stale authorizations/holds, and `WebhookDispatcher` delivers signed callbacks with retries.",
          keyInvariants: [
            "Every rail ships with all 5 canonical payer personas so happy-path, insufficient-funds, daily-limit-exceeded, and frozen-account declines are reproducible in one click.",
            "`/hosted/redirect/:sessionId` and `/hosted/widget-frame` accurately simulate bank-hosted redirect and embedded widget payer journeys.",
            "All 3 hidden loops (`AutoApprovalScheduler`, `holdSweeper`, `WebhookDispatcher`) run deterministically without leaking handles.",
          ],
          guideRefs: ["book-4-chapter-4.1", "book-5-chapter-5.1"],
          academyRefs: ["GATEWAY_ADMIN"],
          watchOutFor: [
            "**Known Bug (`BUG-09`):** Watch for gateway code aliasing & webhook URL traps: `ly_pay` vs `cbl_lypay` and `evopay` vs `evo_pay` descriptor/router alignment, plus `WebhookDispatcher.defaultUrlFor()` inserting an extra `/webhook/` segment compared to checkout's `/api/v1/inbound/:gateway/:env/:pathToken` route.",
            "**Rust Deviations (`DEV-046`, `DEV-047`):** On `fake-rails-rs`, webhook delivery is plain HTTP only, `RSA_SHA256` signing returns 501, `SOCKET_RESET` closes with HTTP 499/`Connection: close` rather than a raw TCP RST, and statement XLSX cells serialize as inline strings.",
          ],
        },
        checks: [
          {
            id: "act04-s03-c1",
            kind: "ROUTE",
            label: "Standalone Tester Portal login & dashboard (`/login`, `/dashboard` on `:5104`)",
            detail:
              "Open `http://localhost:5104/login`, authenticate with the fake-rails portal credentials, and inspect `/dashboard`.",
            expectedOutcome:
              "Portal authenticates cleanly and renders KPI summary cards across all 20 emulated protocols with active loop telemetry.",
          },
          {
            id: "act04-s03-c2",
            kind: "INVARIANT",
            label: "20 protocols & 5 seeded customer personas per rail",
            detail:
              "Verify the 20 protocol descriptors and confirm each rail seeds all 5 personas: High-Balance (50,000 LYD), Standard (1,500 LYD), Low Balance (5 LYD), Near Daily Limit (45/50 LYD), and Frozen.",
            expectedOutcome:
              "All 20 rails appear with exact 5-persona balance/limit/status presets ready for deterministic decline & approval testing.",
          },
          {
            id: "act04-s03-c3",
            kind: "ROUTE",
            label: "Transactions, Chaos Matrix & Statements screens (`/transactions`, `/chaos-matrix`, `/statements`)",
            detail:
              "Navigate through `/transactions`, `/chaos-matrix`, and `/statements` on `:5104`; filter transactions, toggle a chaos rule, and download a statement in CSV, JSON, and XLSX.",
            expectedOutcome:
              "All 3 operational screens load cleanly with zero console errors; CSV/JSON/XLSX statements download with matching totals.",
          },
          {
            id: "act04-s03-c4",
            kind: "ROUTE",
            label: "Hosted payer emulator routes (`/hosted/redirect/:sessionId`, `/hosted/widget-frame`)",
            detail:
              "Initiate a simulated redirect session and embedded widget session and load `/hosted/redirect/:sessionId` and `/hosted/widget-frame`.",
            expectedOutcome:
              "Simulated bank redirect page allows Approve/Decline/Cancel with browser return callback; widget frame renders interactive card/OTP prompt cleanly inside iframe.",
          },
          {
            id: "act04-s03-c5",
            kind: "WORKER",
            label: "3 hidden background loops (`AutoApprovalScheduler`, `holdSweeper`, `WebhookDispatcher`)",
            detail:
              "Enable auto-approve on a push/QR rail and create a pending txn (testing `AutoApprovalScheduler`), create an expiring hold (testing `holdSweeper`), and confirm `WebhookDispatcher` dispatches and logs retries.",
            expectedOutcome:
              "All three loops fire on schedule, transitioning transaction states and persisting delivery outcomes in `fake_webhook_deliveries`.",
          },
          {
            id: "act04-s03-c6",
            kind: "INVARIANT",
            label: "`BUG-09` audit — `ly_pay`/`cbl_lypay`, `evopay`/`evo_pay` & `/webhook/` path segment",
            detail:
              "Test routing and statement lookup for `ly_pay`/`cbl_lypay` and `evopay`/`evo_pay`, and inspect the default webhook target URL generated by `WebhookDispatcher.defaultUrlFor()` vs `/api/v1/inbound/:gateway/:env/:pathToken`.",
            expectedOutcome:
              "Confirm whether aliased routes (`cbl_lypay`, `evo_pay`) resolve properly and record `BUG-09` if default webhook URL includes the extra `/webhook/` segment requiring explicit target override.",
          },
          {
            id: "act04-s03-c7",
            kind: "PARITY",
            label: "Rust `fake-rails-rs` deviations (`DEV-046`, `DEV-047`)",
            detail:
              "When running `fake-rails-rs`, test `SOCKET_RESET` chaos mode, check HTTPS/RSA_SHA256 webhook error handling, and inspect generated XLSX statement cell XML.",
            expectedOutcome:
              "Matches documented deviations: `SOCKET_RESET` yields 499/`Connection: close`, `RSA_SHA256` yields 501 (`DEV-046`), and XLSX uses inline strings while CSV/JSON match byte-for-byte (`DEV-047`).",
          },
        ],
        apis: [
          "POST :4104/portal/auth/login",
          "GET :4104/portal/dashboard",
          "GET :4104/portal/transactions",
          "GET :4104/portal/chaos",
          "GET :4104/portal/statements",
          "GET :4104/hosted/redirect/:sessionId",
          "GET :4104/hosted/widget-frame",
        ],
        workers: ["AutoApprovalScheduler", "holdSweeper", "WebhookDispatcher"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: [
          "cli-seed-fake-rails",
          "fr-reset-accounts",
          "fr-chaos-preset",
          "fr-generate-statement",
        ],
        rustParity: {
          status: "KNOWN_DEVIATION",
          note: "`fake-rails-rs` implements all 20 protocols and 5 personas with documented transport & XLSX formatting deviations (`DEV-045`, `DEV-046`, `DEV-047`).",
          deviationIds: ["DEV-045", "DEV-046", "DEV-047"],
        },
        knownBugIds: ["BUG-09"],
      },
      {
        id: "act04-s04",
        actId: "act-04",
        sceneTitle: "Scene 4.4 · Admin Sandbox Live Mirror (34 Mirrored Routes)",
        title: "Admin Sandbox Live Mirror (34 Mirrored Routes)",
        narrative:
          "To wrap up Act 4, Nadia steps into the Admin Sandbox Live Mirror — opening `/sandbox/mirror/dashboard`, `/sandbox/mirror/merchants`, `/sandbox/mirror/transactions`, and representative routes across all 34 mirrored admin screens. She verifies the unmistakable amber `SandboxBanner` pinned at the top of the viewport, watches Axios automatically rewrite `v1/admin/*` API requests into `v1/admin/sandbox/mirror/*` so every screen operates live against the Sandbox core, and clicks `Exit sandbox` to prove a crisp return to `/dashboard?live=1` with zero stale Sandbox state.",
        portal: "admin-front",
        routePath: "/sandbox/mirror/dashboard",
        persona: "Nadia Al-Werfalli (OPERATOR) & Tariq Al-Mansouri (GATEWAY_ADMIN)",
        requiredAuthorities: ["sandbox:read", "stats:read"],
        estimatedMinutes: 14,
        learning: {
          whyItExists:
            "Operators should never have to learn a separate second admin portal just to inspect sandbox merchants, sandbox wallets, sandbox journal entries, or sandbox operator cases. The 34-route Live Mirror reuses the exact same Vue 3.6 screens while visually telegraphing Sandbox mode with an amber banner and automatically prefixing every API call to the isolated Sandbox plane.",
          underTheHood:
            "`admin-front/src/router/index.ts` mounts 34 `/sandbox/mirror/*` routes (`dashboard`, `merchants`, `merchants/:id`, `wallets`, `wallets/:id`, `applications`, `transactions`, `approvals`, `audit-logs`, `operator-cases`, `operator-cases/:id`, `disputes`, `adjustments`, `cashouts`, `reconciliation`, `finance/{pricing,profitability,liquidity,journal-entries,invariant}`, `credential-sets`, `gateways`, `gateways/wizard/:id`, `rails`, `routes`, `reports/{catalog,studio,chrome,needs-migration,chrome/needs-migration,merchant-reports}`, `settings/platform`, `system/{jobs-outbox,object-storage}`). While active, the Axios interceptor (`admin-front/src/state/sandbox/index.ts`) rewrites `v1/admin/*` URLs to `v1/admin/sandbox/mirror/*`, which `admin-back` forwards to Sandbox core (`:4005`/`:4015`). Clicking `Exit sandbox` clears sandbox mode and navigates to `/dashboard?live=1`.",
          keyInvariants: [
            "Every `/sandbox/mirror/*` route renders the unmistakable amber `SandboxBanner` so an operator can never mistake Sandbox data for Live production.",
            "Axios interceptor rewrites all `v1/admin/*` calls to `v1/admin/sandbox/mirror/*` (never leaking a mutating request into Live core while inside mirror mode).",
            "Clicking `Exit sandbox` routes to `/dashboard?live=1` and immediately restores plain `v1/admin/*` Live routing without requiring a full browser reload.",
            "All 34 mirrored routes mount cleanly without broken sidebar links or cross-plane cache bleed.",
          ],
          guideRefs: ["book-1-chapter-1.2"],
          academyRefs: ["OPERATOR", "GATEWAY_ADMIN"],
          watchOutFor: [
            "Verify in browser DevTools Network tab that `GET /v1/admin/sandbox/mirror/stats/overview` is called inside mirror mode, and `GET /v1/admin/stats/overview` is called immediately after clicking `Exit sandbox`.",
          ],
        },
        checks: [
          {
            id: "act04-s04-c1",
            kind: "ROUTE",
            label: "Amber `SandboxBanner` & Mirror entry (`/sandbox/mirror/dashboard`)",
            detail:
              "Enter Mirror mode from `/sandbox/overview` (or navigate directly to `/sandbox/mirror/dashboard`) and inspect the shell chrome.",
            expectedOutcome:
              "High-visibility amber `SandboxBanner` renders persistently at the top of the Admin shell with `Exit sandbox` CTA, and dashboard KPIs reflect Sandbox-only figures.",
          },
          {
            id: "act04-s04-c2",
            kind: "API",
            label: "Axios `v1/admin/*` -> `v1/admin/sandbox/mirror/*` auto-prefixing",
            detail:
              "Open browser DevTools Network tab while navigating `/sandbox/mirror/dashboard`, `/sandbox/mirror/merchants`, and `/sandbox/mirror/transactions`.",
            expectedOutcome:
              "Every admin API call is automatically rewritten to `/v1/admin/sandbox/mirror/...`; zero unprefixed `/v1/admin/...` domain requests fire while in mirror mode.",
          },
          {
            id: "act04-s04-c3",
            kind: "ROUTE",
            label: "Core operations mirror routes (`merchants`, `wallets`, `transactions`, `operator-cases`, `approvals`, `audit-logs`)",
            detail:
              "Visit `/sandbox/mirror/merchants`, `/sandbox/mirror/wallets`, `/sandbox/mirror/transactions`, `/sandbox/mirror/operator-cases`, `/sandbox/mirror/approvals`, and `/sandbox/mirror/audit-logs`.",
            expectedOutcome:
              "All 6 screens load Sandbox data cleanly, keep links scoped inside `/sandbox/mirror/*`, and maintain the amber `SandboxBanner`.",
          },
          {
            id: "act04-s04-c4",
            kind: "ROUTE",
            label: "Finance, Catalog, Reports & System mirror routes (coverage across all 34 routes)",
            detail:
              "Spot-check Finance (`/sandbox/mirror/finance/invariant`, `/journal-entries`), Catalog (`/sandbox/mirror/gateways`, `/routes`), Reports (`/sandbox/mirror/reports/catalog`), and System (`/sandbox/mirror/settings/platform`, `/system/jobs-outbox`, `/system/object-storage`).",
            expectedOutcome:
              "All sampled route groups out of the 34 registered mirror routes render Sandbox-scoped state cleanly with zero 404s or Live plane leakage.",
          },
          {
            id: "act04-s04-c5",
            kind: "INVARIANT",
            label: "Cross-plane write isolation inside Mirror mode",
            detail:
              "Trigger a safe read/write action inside `/sandbox/mirror/settings/platform` or `/sandbox/mirror/merchants/:id`, then verify Live `/settings/platform` or `/merchants` is unaffected.",
            expectedOutcome:
              "Mutation commits strictly to the Sandbox database (`EXECUTION_PLANE=SANDBOX`) and never appears on Live.",
          },
          {
            id: "act04-s04-c6",
            kind: "UI_BUTTON",
            label: "`Exit sandbox` -> `/dashboard?live=1` plane switch verification",
            detail:
              "Click `Exit sandbox` on the amber `SandboxBanner` and inspect both the URL bar and DevTools Network tab.",
            expectedOutcome:
              "Router navigates to `/dashboard?live=1`, amber `SandboxBanner` disappears immediately, and subsequent API calls target Live `/v1/admin/*` endpoints with refreshed Live data.",
          },
          {
            id: "act04-s04-c7",
            kind: "PARITY",
            label: "TS vs Rust Sandbox Mirror proxy parity",
            detail:
              "Test `/sandbox/mirror/dashboard`, `/sandbox/mirror/merchants`, and `/sandbox/mirror/transactions` when `admin-back` targets Rust Sandbox core (`:4015`).",
            expectedOutcome:
              "Mirrored routes behave identically against TS (`:4005`) and Rust (`:4015`) Sandbox cores.",
          },
        ],
        apis: [
          "GET /v1/admin/sandbox/mirror/stats/overview",
          "GET /v1/admin/sandbox/mirror/merchants",
          "GET /v1/admin/sandbox/mirror/wallets",
          "GET /v1/admin/sandbox/mirror/transactions",
          "GET /v1/admin/sandbox/mirror/operator-cases",
          "GET /v1/admin/sandbox/mirror/finance/invariant/status",
          "GET /v1/admin/sandbox/mirror/gateways",
          "GET /v1/admin/sandbox/mirror/settings",
        ],
        workers: ["LedgerInvariantWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["sbx-seed-demo", "sbx-seed-history"],
        rustParity: {
          status: "EXACT",
          note: "All 34 mirrored routes proxy cleanly through `admin-back` to both TS (`:4005`) and Rust (`:4015`) Sandbox cores.",
        },
      },
    ],
  },
];
