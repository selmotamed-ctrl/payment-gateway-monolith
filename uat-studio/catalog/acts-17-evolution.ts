import type { StoryAct, UatSubCheck } from "./types.ts";

/**
 * Act 17 — Evolution v2 (Track E). Every step targets the Rust/ntex stack:
 * admin-front / merchant-front → admin-edge / merchant-edge → core-rs
 * (`routes/admin_evolution.rs`, `routes/merchant_evolution.rs`), plus the
 * `pgctl sandbox sync` CLI and the DB-gated `core-rs` `evolution_e2e` suite.
 */

const check = (
  id: string,
  kind: UatSubCheck["kind"],
  label: string,
  detail: string,
  expectedOutcome: string,
): UatSubCheck => ({ id, kind, label, detail, expectedOutcome });

const EVOLUTION_DESIGN_REFS = [
  "project-design/parts/01-core-back/05-workers.md",
  "project-design/parts/03-admin-front/05-backups-settings-and-operations.md",
];

export const ACT_17_EVOLUTION: StoryAct[] = [
  {
    id: "act-17",
    number: 17,
    title: "Evolution v2: Runtime Governance, Developer Integrations & Statement Formats",
    subtitle:
      "Config Registry v1, Feature Flags, Policies & Regional Calendar, Workers Ops, Sandbox Reference Sync, v2 API tokens, Event Feed, MT940/camt.053 and Ed25519 JWKS",
    chapterTag: "Chapter XVII · Evolution",
    storyPrologue:
      "With the Rust stack live, Operations wants to tune the platform at runtime without redeploys, Gateway Engineering wants to pause a noisy worker for an hour, Al-Noor Tech's developers want scoped v2 tokens and a pull-based event feed, and Finance's banks only speak SWIFT MT940 and ISO 20022 camt.053. This act walks every Evolution v2 surface end-to-end, proving each change is versioned, audited, scoped and reversible.",
    storyEpilogue:
      "Every Evolution surface is now verified: configuration values resolve by scope with immutable history and rollback, flags and policies change behaviour without deploys, workers pause until a deadline and resume on their own, sandbox reference data mirrors LIVE without PII or ledger rows, merchants integrate with v2 tokens and the cursor-based event feed, bank statements ingest from MT940 and camt.053, and session signatures verify against the published Ed25519 JWKS.",
    personas: [
      "Tariq (GATEWAY_ADMIN)",
      "Salma (SECURITY_ADMIN, checker)",
      "Huda (FINANCE)",
      "Youssef (Al-Noor Tech developer)",
    ],
    estimatedMinutes: 140,
    steps: [
      {
        id: "act17-s01",
        actId: "act-17",
        sceneTitle: "Scene 1 · Config Registry v1",
        title: "Resolve, change and roll back a scoped configuration value",
        narrative:
          "Tariq opens Platform Settings → Dynamic Configuration, inspects the typed definitions, sets a merchant-scoped override, watches the effective value resolve, and then rolls it back from the immutable history.",
        portal: "admin-front",
        routePath: "/settings/platform",
        persona: "Tariq (GATEWAY_ADMIN)",
        requiredAuthorities: ["settings:read", "settings:write"],
        estimatedMinutes: 20,
        learning: {
          whyItExists:
            "Runtime tuning used to mean environment variables and a redeploy. Config Registry v1 gives every tunable a typed definition, a scope hierarchy and an append-only history so a change is reviewable and reversible.",
          underTheHood:
            "admin-edge relays /v1/admin/config/v1/{definitions,values,history,rollback} to core-rs admin_evolution routes. Values resolve most-specific-first (merchant → application → global); each write appends a history row with the previous version and actor, and rollback re-applies a historical version as a new version rather than deleting history.",
          keyInvariants: [
            "Values are validated against the definition's type and bounds server-side in core-rs.",
            "History is append-only; rollback creates a new version.",
            "Definitions flagged requires_approval cannot be changed by a single actor.",
          ],
          guideRefs: [...EVOLUTION_DESIGN_REFS, "/guide/book/evolution"],
          academyRefs: ["academy/evolution/config-registry"],
          watchOutFor: [
            "A stale baseVersion must be rejected with a conflict, not silently overwritten.",
          ],
        },
        checks: [
          check("c1", "ROUTE", "Open the Dynamic Configuration tab", "Navigate to /settings/platform and select the Dynamic Configuration tab.", "Definitions table loads with key, type, scope and current value columns."),
          check("c2", "API", "List definitions", "GET /v1/admin/config/v1/definitions through admin-edge.", "200 with typed definitions (type, default, bounds, scopes)."),
          check("c3", "UI_BUTTON", "Set a merchant-scoped override", "Choose a definition, scope it to a merchant and save a new value.", "Value saved; history shows a new version with actor and timestamp."),
          check("c4", "INVARIANT", "Type/bounds validation", "Try to save a value outside the declared bounds or of the wrong type.", "core-rs rejects the write with a validation error; no history row is added."),
          check("c5", "API", "Inspect history", "GET /v1/admin/config/v1/history for the key.", "Every version is listed in order with previous value and actor."),
          check("c6", "DIALOG", "Roll back to the previous version", "Use Rollback on the prior version and confirm.", "A new version equal to the old value is appended; nothing is deleted."),
          check("c7", "INVARIANT", "Stale baseVersion conflict", "Submit a change from a second tab holding an older version.", "Write is refused with a conflict; the newer value stays effective."),
        ],
        apis: [
          "GET /v1/admin/config/v1/definitions",
          "GET /v1/admin/config/v1/values",
          "PUT /v1/admin/config/v1/values",
          "GET /v1/admin/config/v1/history",
          "POST /v1/admin/config/v1/rollback",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-evolution-e2e"],
        rustParity: {
          status: "EXACT",
          note: "Served by core-rs routes/admin_evolution.rs; covered by the DB-gated evolution_e2e suite (jwks_and_config_v1_scope_resolution_and_rollback_work).",
        },
      },
      {
        id: "act17-s02",
        actId: "act-17",
        sceneTitle: "Scene 2 · Feature Flags, Policies & Regional Calendar",
        title: "Toggle a feature flag and maintain retry/SLA policies and the business calendar",
        narrative:
          "Tariq switches to the Flags & Policies tab, flips a feature flag for one merchant, reviews retry and SLA policies, and adds a Libyan public holiday to the regional business calendar used by SLA and settlement deadlines.",
        portal: "admin-front",
        routePath: "/settings/platform",
        persona: "Tariq (GATEWAY_ADMIN)",
        requiredAuthorities: ["settings:read", "settings:write"],
        estimatedMinutes: 20,
        learning: {
          whyItExists:
            "Feature flags let risky behaviour ship dark and roll out per merchant; retry/SLA policies and the regional calendar keep deadlines honest across Friday/Saturday weekends and public holidays.",
          underTheHood:
            "Flags live behind /v1/admin/feature-flags[/:key]; policies behind /v1/admin/policies/v1, /policies/v1/calendar and /policies/v1/retry/:name. core-rs stores each change with an audit row; production-sensitive flags are guarded server-side.",
          keyInvariants: [
            "Flag evaluation is server-side; the UI toggle is advisory only.",
            "Calendar dates are unique per region and drive SLA/deadline computation.",
            "Retry policies bound attempts and backoff; invalid policies are rejected.",
          ],
          guideRefs: [...EVOLUTION_DESIGN_REFS, "/guide/book/evolution"],
          academyRefs: ["academy/evolution/flags-and-policies"],
        },
        checks: [
          check("c1", "ROUTE", "Open Flags & Policies", "Navigate to /settings/platform and select the Flags & Policies tab.", "Feature flags, retry policies, SLA policies and calendar sections render."),
          check("c2", "UI_BUTTON", "Toggle a feature flag", "Enable a flag and save.", "PUT /v1/admin/feature-flags/:key returns 200; the list shows the new state."),
          check("c3", "API", "Read flags back", "GET /v1/admin/feature-flags after the toggle.", "The flag is returned with its new enabled state, rules and last change metadata."),
          check("c4", "UI_BUTTON", "Edit a retry policy", "Change max attempts/backoff for a named retry policy.", "PUT /v1/admin/policies/v1/retry/:name persists; invalid values are rejected."),
          check("c5", "UI_BUTTON", "Add a holiday to the regional calendar", "Add a dated holiday for the Libya region.", "POST /v1/admin/policies/v1/calendar persists it; GET /v1/admin/policies/v1 lists the date; a duplicate date is refused."),
          check("c6", "INVARIANT", "Audit trail", "Open the audit log for the flag and policy changes.", "Each change produced an audit entry with actor and before/after."),
        ],
        apis: [
          "GET /v1/admin/feature-flags",
          "PUT /v1/admin/feature-flags/:key",
          "GET /v1/admin/policies/v1",
          "POST /v1/admin/policies/v1/calendar",
          "PUT /v1/admin/policies/v1/retry/:name",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-evolution-e2e"],
        rustParity: {
          status: "EXACT",
          note: "Served by core-rs routes/admin_evolution.rs; covered by evolution_e2e (workers_money_critical_approval_flags_policies_and_sandbox_sync_work).",
        },
      },
      {
        id: "act17-s03",
        actId: "act-17",
        sceneTitle: "Scene 3 · Workers Ops & Metrics",
        title: "Pause a worker until a deadline and read operations metrics",
        narrative:
          "A misbehaving downstream bank makes the settlement fetcher noisy. Tariq opens System → Jobs & Outbox → Workers, pauses the worker until a set time, confirms it reports as paused with the deadline, and watches the operations metrics (replica lag, certificate expiry warnings) stay green.",
        portal: "admin-front",
        routePath: "/system/jobs-outbox?tab=workers",
        persona: "Tariq (GATEWAY_ADMIN)",
        requiredAuthorities: ["system:read", "system:write"],
        estimatedMinutes: 20,
        learning: {
          whyItExists:
            "Operators need to stop one loop without stopping the process, and to know it will come back on its own when the pause expires instead of relying on someone remembering.",
          underTheHood:
            "GET /v1/admin/workers/v1 merges live in-process worker views with worker_controls rows (enabled, paused_until, version). PUT /v1/admin/workers/v1/:name updates the control row with optimistic versioning; workers check the control before each tick. /v1/admin/operations/metrics summarises replica lag and certificate expiry.",
          keyInvariants: [
            "pausedUntil must be in the future; a past timestamp is rejected.",
            "A paused worker resumes automatically after pausedUntil.",
            "Money-critical workers cannot be disabled without the documented approval path.",
          ],
          guideRefs: [...EVOLUTION_DESIGN_REFS, "/guide/book/evolution"],
          academyRefs: ["academy/evolution/workers-ops"],
        },
        checks: [
          check("c1", "ROUTE", "Open the Workers tab", "Navigate to /system/jobs-outbox?tab=workers.", "Worker list shows name, state, enabled, paused-until and version."),
          check("c2", "API", "List workers", "GET /v1/admin/workers/v1.", "200 with every registered core-rs worker and its control state."),
          check("c3", "UI_BUTTON", "Pause until a deadline", "Pause a non-money-critical worker with pausedUntil one hour ahead.", "PUT /v1/admin/workers/v1/:name returns 200; row shows paused with the deadline."),
          check("c4", "INVARIANT", "Reject a past pausedUntil", "Submit a pausedUntil in the past.", "Request is rejected with a validation error; the control row is unchanged."),
          check("c5", "WORKER", "Automatic resume", "Wait for (or shorten) the pause deadline.", "Worker returns to running without operator action."),
          check("c6", "API", "Operations metrics", "GET /v1/admin/operations/metrics.", "Returns replica lag status and certificate expiry warnings."),
        ],
        apis: [
          "GET /v1/admin/workers/v1",
          "PUT /v1/admin/workers/v1/:name",
          "GET /v1/admin/operations/metrics",
        ],
        workers: ["OutboxRelayWorker"],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-evolution-e2e"],
        rustParity: {
          status: "EXACT",
          note: "Worker controls are read per tick by pg-workers; covered by evolution_e2e.",
        },
      },
      {
        id: "act17-s04",
        actId: "act-17",
        sceneTitle: "Scene 4 · Sandbox Reference Sync",
        title: "Plan and execute a LIVE → SANDBOX reference-data sync",
        narrative:
          "Developers complain that sandbox currencies and flags drift from LIVE. Tariq plans a sync with `pgctl sandbox sync`, reviews the table list (reference data only — never PII or ledger), executes it, and checks the sync history through the admin API.",
        portal: "cli-backend",
        routePath: "pgctl sandbox sync",
        persona: "Tariq (GATEWAY_ADMIN)",
        requiredAuthorities: ["sandbox:read", "sandbox:write"],
        estimatedMinutes: 20,
        learning: {
          whyItExists:
            "A sandbox is only useful if its reference data matches production; copying it by hand risks leaking personal or financial data into a lower-trust plane.",
          underTheHood:
            "`pgctl sandbox sync` defaults to a dry-run plan; `--execute` copies the safe reference-table catalogue (optionally narrowed with --tables) from --live-url/LIVE_DATABASE_URL to --sandbox-url/SANDBOX_DATABASE_URL. The admin surface /v1/admin/sandbox/sync lists runs with a keyset cursor.",
          keyInvariants: [
            "PII, ledger, journal and audit tables are never in the sync catalogue.",
            "Dry-run is the default; execution needs an explicit flag.",
            "Every executed sync is recorded and visible in the sync history.",
          ],
          guideRefs: [...EVOLUTION_DESIGN_REFS, "/guide/book/evolution"],
          academyRefs: ["academy/evolution/sandbox-sync"],
          watchOutFor: [
            "Never point --sandbox-url at a LIVE database; the plane marker triggers must refuse it.",
          ],
        },
        checks: [
          check("c1", "WORKER", "Dry-run plan", "Run `cargo run -p pgctl -- sandbox sync` (Data Lab: Plan Sandbox Reference Sync).", "Exits 0 and prints the planned tables without writing anything."),
          check("c2", "INVARIANT", "Catalogue excludes PII/ledger", "Inspect the planned table list.", "No users, merchants' personal data, journal_*, audit_* or ledger tables are listed."),
          check("c3", "WORKER", "Narrow with --tables", "Plan with `--tables currencies,feature_flags`.", "Only the requested tables appear in the plan."),
          check("c4", "WORKER", "Execute the sync", "Run with `--execute` against the sandbox URL.", "Rows copied into SANDBOX; LIVE untouched."),
          check("c5", "API", "Sync history", "GET /v1/admin/sandbox/sync.", "The executed run is listed with tables, counts and actor; nextCursor pages older runs."),
          check("c6", "INVARIANT", "LIVE target refused", "Point the sandbox URL at a LIVE database (test environment only).", "The sync refuses to write into a LIVE-plane database."),
        ],
        apis: ["GET /v1/admin/sandbox/sync", "POST /v1/admin/sandbox/sync"],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-pgctl-sandbox-sync", "cli-evolution-e2e"],
        rustParity: {
          status: "CLI_GATE",
          note: "pgctl SandboxCommand::Sync (bins/pgctl/src/cli.rs); admin history served by core-rs admin_evolution.rs.",
        },
      },
      {
        id: "act17-s05",
        actId: "act-17",
        sceneTitle: "Scene 5 · v2 API Tokens & Event Feed",
        title: "Mint a v2 token, then consume the merchant event feed",
        narrative:
          "Youssef creates a v2 API token bound to one application with an IP allowlist, then opens Developers → Events to page through payment events with a cursor, and finally pulls the same feed over /api/v1/external/events with the token.",
        portal: "merchant-front",
        routePath: "/portal/developers/events",
        persona: "Youssef (Al-Noor Tech developer)",
        requiredAuthorities: ["token:manage", "event:read"],
        estimatedMinutes: 25,
        learning: {
          whyItExists:
            "Webhooks can be missed; a pull-based, cursor-ordered event feed lets integrators reconcile at their own pace, and v2 tokens make the blast radius of a leaked key one application and a set of IPs.",
          underTheHood:
            "merchant-edge relays /api/v1/merchant/tokens and /api/v1/merchant/events (portal session) and /api/v1/external/events[/schema] (token auth) to core-rs merchant_evolution routes. Tokens are shown once; only a prefix is stored for display.",
          keyInvariants: [
            "The full token secret is returned exactly once at creation.",
            "The feed is ordered and resumable from the returned cursor.",
            "A token is limited to its application scope and IP allowlist.",
          ],
          guideRefs: ["project-design/parts/04-merchant-front/01-guide-and-developer-api.md", "/portal/guide/developers"],
          academyRefs: ["academy/evolution/v2-tokens-event-feed"],
        },
        checks: [
          check("c1", "ROUTE", "Open Developers → Events", "Navigate to /portal/developers/events.", "Event list renders with type, reference, created-at and a load-more control."),
          check("c2", "UI_BUTTON", "Create a v2 token", "On /portal/developers/tokens create a token scoped to one application with an IP allowlist.", "Secret displayed once; list shows only the token prefix afterwards."),
          check("c3", "API", "Portal feed with cursor", "GET /api/v1/merchant/events, then repeat with the returned cursor.", "Second page continues after the first without duplicates."),
          check("c4", "API", "External feed with token", "GET /api/v1/external/events with the v2 token.", "200 with the same events; another merchant's events are never returned."),
          check("c5", "API", "Event schema", "GET /api/v1/external/events/schema.", "Returns the published event type schema."),
          check("c6", "INVARIANT", "Allowlist enforcement", "Call the external feed from a non-allowlisted IP.", "Request is refused; no events are returned."),
        ],
        apis: [
          "POST /api/v1/merchant/tokens",
          "GET /api/v1/merchant/events",
          "GET /api/v1/external/events",
          "GET /api/v1/external/events/schema",
          "GET /api/v1/external/openapi.json",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-evolution-e2e"],
        rustParity: {
          status: "EXACT",
          note: "core-rs routes/merchant_evolution.rs; covered by evolution_e2e (merchant_api_token_v2_and_external_event_feed_work).",
        },
      },
      {
        id: "act17-s06",
        actId: "act-17",
        sceneTitle: "Scene 6 · MT940 & camt.053 Statements",
        title: "Create a statement source and ingest MT940 and camt.053 files",
        narrative:
          "Huda creates a reconciliation statement source for Jumhouria Bank, picks the MT940 format, uploads a statement, previews the :61: lines, runs it, then repeats with an ISO 20022 camt.053 XML file.",
        portal: "admin-front",
        routePath: "/reconciliation",
        persona: "Huda (FINANCE)",
        requiredAuthorities: ["reconciliation:read", "reconciliation:write"],
        estimatedMinutes: 25,
        learning: {
          whyItExists:
            "Banks deliver statements in SWIFT MT940 or ISO 20022 camt.053; forcing finance to convert them to CSV by hand introduces errors into the reconciliation that protects the ledger.",
          underTheHood:
            "Create Source posts /v1/admin/reconciliation/sources with name, type and format (CSV, JSON, MT940, CAMT053) and an optional checklist; the upload preview parses MT940 :61: lines and camt.053 <Ntry> entries client-side before the file is sent for a reconciliation run in core-rs.",
          keyInvariants: [
            "The same file (source, SHA-256) is never ingested twice.",
            "Amounts are parsed as decimals, never floats.",
            "Unmatched items open follow-up cases instead of being dropped.",
          ],
          guideRefs: ["project-design/parts/01-core-back/03-ledger.md", "/guide/book/reconciliation"],
          academyRefs: ["academy/evolution/statement-formats"],
        },
        checks: [
          check("c1", "DIALOG", "Create a statement source", "Open Create Source, enter a name, choose type and MT940 format, and save.", "Source is created (no strict-schema rejection) and appears in the list."),
          check("c2", "UI_BUTTON", "Preview an MT940 file", "Upload a .sta/.mt940 file.", "Preview shows one row per :61: line."),
          check("c3", "UI_BUTTON", "Preview a camt.053 file", "Upload a camt.053 XML file.", "Preview shows one row per <Ntry> entry."),
          check("c4", "API", "Run reconciliation", "Run the uploaded statement.", "A reconciliation run is created with matched/unmatched counts."),
          check("c5", "INVARIANT", "Duplicate upload refused", "Upload the identical file again for the same source.", "Rejected as duplicate; no second run is queued."),
          check("c6", "INVARIANT", "Decimal amounts", "Compare parsed amounts with the bank statement.", "Every amount matches to 4 decimal places."),
        ],
        apis: [
          "GET /v1/admin/reconciliation/sources",
          "POST /v1/admin/reconciliation/sources",
          "PATCH /v1/admin/reconciliation/sources/:id",
        ],
        workers: [],
        transcripts: [],
        safeguardCards: ["sg-run-reconciliation"],
        dataActionIds: ["cli-evolution-e2e"],
        rustParity: {
          status: "EXACT",
          note: "Reconciliation sources are relayed by admin-edge to core-rs; Create Source now sends `type` and an allowed `checklist`.",
        },
      },
      {
        id: "act17-s07",
        actId: "act-17",
        sceneTitle: "Scene 7 · Ed25519 JWKS",
        title: "Verify session signatures against the published Ed25519 JWKS",
        narrative:
          "Salma, as security checker, fetches the internal JWKS document from core-rs over mTLS, confirms it publishes Ed25519 (OKP) keys with stable key ids, and verifies a session token signature against it.",
        portal: "cli-backend",
        routePath: "GET /internal/auth/jwks.json",
        persona: "Salma (SECURITY_ADMIN, checker)",
        requiredAuthorities: [],
        estimatedMinutes: 10,
        learning: {
          whyItExists:
            "Publishing verification keys lets edges and future services verify sessions without sharing the signing secret, and makes key rotation observable.",
          underTheHood:
            "core-rs merchant_evolution.rs serves GET /internal/auth/jwks.json on the internal mTLS channel only. Keys are Ed25519 (kty OKP, crv Ed25519) identified by kid; the private key never leaves core-rs.",
          keyInvariants: [
            "Only public key material (x) is published; never d.",
            "The endpoint is internal (mTLS) and not exposed on public edges.",
            "Each key carries a kid matching the token header.",
          ],
          guideRefs: ["project-design/parts/01-core-back/00-foundations.md"],
          academyRefs: ["academy/evolution/jwks"],
        },
        checks: [
          check("c1", "API", "Fetch JWKS over mTLS", "curl --cert/--key the internal client certificate against core-rs /internal/auth/jwks.json.", "200 with a keys array."),
          check("c2", "INVARIANT", "Ed25519 OKP keys", "Inspect each key.", "kty=OKP, crv=Ed25519, kid and x present."),
          check("c3", "INVARIANT", "No private material", "Search the document for a d member.", "No private key component is published."),
          check("c4", "ROUTE", "Not exposed publicly", "Request /internal/auth/jwks.json through admin-edge/merchant-edge/checkout-edge.", "Edges do not route it (404)."),
          check("c5", "PARITY", "Signature verifies", "Verify a session token's signature with the key matching its kid.", "Signature verifies; a tampered payload fails."),
          check("c6", "API", "Without client certificate", "Call the core-rs internal listener without an mTLS client certificate.", "TLS handshake or request is refused."),
        ],
        apis: ["GET /internal/auth/jwks.json"],
        workers: [],
        transcripts: [],
        safeguardCards: [],
        dataActionIds: ["cli-evolution-e2e"],
        rustParity: {
          status: "EXACT",
          note: "Covered by evolution_e2e (jwks_and_config_v1_scope_resolution_and_rollback_work).",
        },
      },
    ],
  },
];
