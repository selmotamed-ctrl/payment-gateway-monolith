import type { StoryAct } from "./types.ts";

// Act 16: Evolution v2 — Runtime Configuration, Feature Flags, Worker Controls, Sandbox Sync, v2 Tokens & Event Feed, MT940/camt.053, and Ed25519 JWKS.
export const ACT_16_EVOLUTION: StoryAct[] = [
  {
    "id": "act-16",
    "number": 16,
    "title": "Evolution v2: Operating at Scale — Scoped Config, Feature Flags, Worker Controls, Sandbox Sync, v2 Tokens, MT940/camt.053 & JWKS",
    "subtitle": "Dynamic configuration with scope resolution and rollback, feature flags and retry/calendar policies, live worker pause controls, safe LIVE-to-SANDBOX reference sync, scoped merchant v2 API tokens and event replay, SWIFT MT940/camt.053 bank statements, and Ed25519 JWKS over mTLS",
    "chapterTag": "Act 16 · Evolution v2 Agility",
    "storyPrologue": "The gateway is running in full institutional posture, and real day-two operational demands arrive immediately: Youssef El-Kikly needs to tune per-merchant settings and roll them back without restarting servers, pause a noisy background worker until a set UTC deadline, and safely sync new reference tables from LIVE to SANDBOX without touching PII or ledger rows; Al-Noor Tech's developer Rami Al-Mahdi needs application-scoped v2 API tokens and a resumable pull-based event feed; Finance Director Huda Al-Fitouri needs to import SWIFT MT940 and ISO 20022 camt.053 bank statements directly without manual spreadsheet conversion; and Security Admin Salma Ben-Ali needs to verify session signatures against published Ed25519 public keys over mutual TLS. Act 16 walks all seven Evolution v2 surfaces end to end.",
    "storyEpilogue": "Every Evolution v2 capability is verified end to end: runtime configuration resolves from most-specific scope down to platform defaults with append-only rollback history, feature flags and retry/holiday policies update behavior with a full audit trail, background workers pause cleanly and resume automatically on schedule, sandbox reference tables sync safely from LIVE without touching PII or ledger rows, Al-Noor authenticates with scoped v2 tokens and pages through events without duplicates, Finance ingests MT940 and camt.053 statements with exact 4-decimal math, and session tokens verify cleanly against the internal Ed25519 JWKS. Next, Act 17 validates the training, academy, and offline knowledge ecosystem that keeps staff and merchants certified.",
    "personas": [
      "Youssef El-Kikly (Gateway Admin — Runtime Config & Workers)",
      "Salma Ben-Ali (Security Admin — Checker & JWKS Auditor)",
      "Huda Al-Fitouri (Finance Director — MT940 & camt.053)",
      "Rami Al-Mahdi (Lead Developer — Al-Noor Tech LLC)"
    ],
    "estimatedMinutes": 140,
    "steps": [
      {
        "id": "act16-s01",
        "actId": "act-16",
        "sceneTitle": "Scene 16.1 · Dynamic Configuration (Config Registry v1)",
        "title": "Resolve, override, validate, and roll back a scoped setting at runtime",
        "narrative": "Youssef wants to customize customer support contact details for one specific merchant without redeploying the gateway or affecting other merchants. He opens Platform Settings -> Dynamic Configuration, inspects the typed configuration definitions, saves a merchant-scoped override, checks that invalid values and stale concurrent edits are rejected, and then rolls the setting back using the append-only version history.",
        "portal": "admin-front",
        "routePath": "/settings/platform",
        "persona": "Youssef El-Kikly (GATEWAY_ADMIN)",
        "requiredAuthorities": [
          "settings:read",
          "settings:write"
        ],
        "estimatedMinutes": 20,
        "beforeYouStart": [
          "Confirm your target deployment is running and its Admin Portal (`{{adminFront}}`) and Admin Edge API (`{{adminApi}}`) URLs are configured in UAT Studio Run Settings.",
          "Sign in to the Admin Portal at {{adminFront}} using the Admin (Maker) account provisioned for your target environment.",
          "Have a second browser tab (or DevTools Network tab) ready for the stale-version conflict test, and copy any existing merchant UUID from the Merchants page so you can scope an override to it."
        ],
        "glossary": [
          {
            "term": "Config Registry",
            "meaning": "A central catalog of typed runtime settings stored in PostgreSQL so operators can safely tune behavior without editing environment variables or redeploying services."
          },
          {
            "term": "Scope Hierarchy",
            "meaning": "The lookup order used to decide which setting value wins: APPLICATION -> MERCHANT -> RAIL -> GATEWAY -> JURISDICTION -> PLATFORM. The most specific scope overrides broader ones."
          },
          {
            "term": "Append-Only History & Rollback",
            "meaning": "Every save creates a new version number (v1, v2, v3...) instead of overwriting past rows. Rolling back copies an older value into a brand-new version so the audit trail stays intact."
          },
          {
            "term": "Optimistic Locking (baseVersion)",
            "meaning": "A concurrency safeguard where a save includes the version number the editor originally loaded. If another operator saved a newer version in the meantime, the server rejects the stale save with a conflict error instead of silently clobbering it."
          }
        ],
        "learning": {
          "whyItExists": "Changing runtime behavior via environment variables requires restarts, offers no per-merchant overrides, and leaves no rollback history. Config Registry v1 validates every change against a strict schema, applies overrides at the right scope, and records every version forever.",
          "underTheHood": "The Admin Portal sends requests to the Admin Edge BFF at {{adminApi}} (`/v1/admin/config/v1/*`), which relays them over internal mutual TLS to the core payment engine (`core-rs`). The core engine validates types, bounds, and scope rules, resolves effective values from most-specific to broadest scope, appends a new version row on every write, and enforces maker-checker approval on sensitive keys.",
          "keyInvariants": [
            "Every value is validated against its declared schema, type, and numeric/string bounds server-side before anything is saved.",
            "Version history is strictly append-only; rolling back creates a new version rather than deleting or mutating earlier versions.",
            "Configuration keys marked as requiring approval cannot be activated by a single person — a second staff member (checker) must approve them.",
            "Saving against an outdated `baseVersion` is rejected with a conflict so two admins never silently overwrite each other."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/05-workers.md",
            "project-design/parts/03-admin-front/05-backups-settings-and-operations.md",
            "/guide/book/evolution"
          ],
          "academyRefs": [
            "academy/evolution/config-registry"
          ],
          "watchOutFor": [
            "Do not test direct saves on a key that shows a maker-checker approval requirement unless you plan to switch to the Admin (Checker) account provisioned for your target environment to approve it — use a standard key like `checkout.support_config` for the immediate save-and-rollback checks.",
            "When previewing a merchant override in the Scope preview bar, make sure you select `MERCHANT` and paste the exact same merchant UUID you used when saving, then click Resolve."
          ]
        },
        "checks": [
          {
            "id": "act16-s01-c1",
            "kind": "ROUTE",
            "label": "Open the Dynamic Configuration tab",
            "detail": "Open Platform Settings in the Admin Portal and switch to the Dynamic Configuration tab.",
            "howTo": [
              "In the Admin Portal ({{adminFront}}), open Platform Settings from the left navigation sidebar or go directly to {{adminFront}}/settings/platform.",
              "Click the segmented tab labeled Dynamic Configuration at the top of the page.",
              "Confirm the info banner explaining the scope hierarchy (`APPLICATION -> MERCHANT -> RAIL -> GATEWAY -> JURISDICTION -> PLATFORM`), the Scope preview card, and the Configuration registry table all render cleanly."
            ],
            "expectedOutcome": "The Configuration registry table loads with columns for Key, Effective value (including scope badge and version like `v0` or `v1`), Allowed scopes, and Actions (History and Edit)."
          },
          {
            "id": "act16-s01-c2",
            "kind": "API",
            "label": "Confirm typed definitions load from the Admin API",
            "detail": "Verify that the configuration definitions endpoint returns the full typed catalog with defaults, schemas, and allowed scopes.",
            "howTo": [
              "Open your browser DevTools Network tab (F12 -> Network) and click Resolve in the Scope preview card (or refresh the page).",
              "Locate the `GET /v1/admin/config/v1/definitions` request sent to the Admin Edge BFF (`{{adminApi}}`).",
              "Inspect the JSON response body and confirm entries such as `checkout.support_config` include `schemaJson`, `defaultJson`, `scopes`, and `requiresApproval`."
            ],
            "expectedOutcome": "HTTP 200 response containing a `definitions` array where every setting declares its validation schema, default value, allowed scopes, and approval metadata."
          },
          {
            "id": "act16-s01-c3",
            "kind": "UI_BUTTON",
            "label": "Save a merchant-scoped configuration override",
            "detail": "Create an override scoped to a single merchant and verify the resolved effective value updates for that merchant without changing the platform default.",
            "howTo": [
              "Find a definition that allows the `MERCHANT` scope (for example, `checkout.support_config`) and click its Edit button.",
              "In the edit dialog, change Scope to `MERCHANT`, paste a valid merchant UUID into Scope ID, and enter a distinct value (for example, `support_email: \"merchant-uat@example.com\"`).",
              "Click Save and wait for the success toast (`Configuration updated`).",
              "In the Scope preview card at the top of the page, select Scope = `MERCHANT`, paste the same merchant UUID into Scope ID, and click Resolve."
            ],
            "expectedOutcome": "The Effective value column for that merchant displays your new value tagged with the `MERCHANT:<uuid>` scope badge and an incremented version number, while switching Scope preview back to `PLATFORM` still shows the untouched default."
          },
          {
            "id": "act16-s01-c4",
            "kind": "INVARIANT",
            "label": "Verify server-side type and bounds validation",
            "detail": "Attempt to save an out-of-range or wrongly typed value and confirm the core engine rejects it without creating a history row.",
            "howTo": [
              "Click Edit on the same configuration definition (or another definition with numeric/enum constraints).",
              "Switch the editor to raw JSON mode (or enter an invalid type/value such as a string where a number is required, or an empty/malformed value that violates the key's schema) and click Save.",
              "Observe the error alert inside the dialog and check the DevTools Network response for `PUT /v1/admin/config/v1/values`."
            ],
            "expectedOutcome": "The server rejects the request with a 4xx validation error message explaining what failed; the effective value does not change and no new version appears in History."
          },
          {
            "id": "act16-s01-c5",
            "kind": "API",
            "label": "Inspect the append-only version history",
            "detail": "Open the History view for the setting you changed and verify every version is recorded in order.",
            "howTo": [
              "Save one more valid change to your merchant-scoped setting so there are at least two versions (v1 and v2).",
              "Click the History button on that setting's row and watch the `GET /v1/admin/config/v1/history` request in DevTools Network.",
              "Review the rows returned in the history table."
            ],
            "expectedOutcome": "HTTP 200 from `GET /v1/admin/config/v1/history`; the modal lists every saved version in order (v1, v2, ...) with its scope, JSON value, effective timestamps, and a Rollback button."
          },
          {
            "id": "act16-s01-c6",
            "kind": "DIALOG",
            "label": "Roll back to an earlier configuration version",
            "detail": "Use the Rollback action on an older version and verify the setting reverts by appending a new version rather than erasing history.",
            "howTo": [
              "Inside the History dialog for your modified key, locate version `v1` (your first override value).",
              "Click the Rollback button on the `v1` row and confirm the action.",
              "Observe the `POST /v1/admin/config/v1/rollback` request and inspect the refreshed History table and Effective value."
            ],
            "expectedOutcome": "Rollback succeeds with a toast (`Rolled back configuration version`), the effective value matches `v1` again, and History now shows a brand-new version (for example `v3`) while `v1` and `v2` remain untouched."
          },
          {
            "id": "act16-s01-c7",
            "kind": "INVARIANT",
            "label": "Verify stale version conflict protection",
            "detail": "Confirm that submitting an update based on an outdated version number is rejected with a conflict rather than silently overwriting a newer edit.",
            "howTo": [
              "Replay a `PUT /v1/admin/config/v1/values` request (using DevTools Copy as cURL or a second browser tab) carrying an older `baseVersion` after saving a newer version in Tab 1.",
              "If testing with two browser tabs: load the same setting in Tab A and Tab B, save an edit in Tab A first, then submit a conflicting edit from Tab B (or pass the stale `baseVersion` field in a replayed `curl -k` request to `{{adminApi}}/api/v1/admin/config/v1/values`).",
              "Optionally run the automated `evolution_e2e` backend suite below from an operator/CI repository checkout against a test database (or via UAT Studio Data Lab) to verify the full Config Registry scope-resolution and rollback flow."
            ],
            "command": "cd backend-rs && cargo test -p core-rs --test evolution_e2e jwks_and_config_v1_scope_resolution_and_rollback_work",
            "expectedOutcome": "A write carrying a stale `baseVersion` is rejected with HTTP 409 Conflict, leaving the newer saved value intact; the automated test suite passes without errors."
          }
        ],
        "apis": [
          "GET /v1/admin/config/v1/definitions",
          "GET /v1/admin/config/v1/values",
          "PUT /v1/admin/config/v1/values",
          "GET /v1/admin/config/v1/history",
          "POST /v1/admin/config/v1/rollback"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-evolution-e2e"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Served by the core payment engine's Evolution admin endpoints and relayed through Admin Edge; covered end-to-end by the database-backed `evolution_e2e` test suite."
        }
      },
      {
        "id": "act16-s02",
        "actId": "act-16",
        "sceneTitle": "Scene 16.2 · Feature Flags, Retry Policies & Business Calendar",
        "title": "Toggle a feature flag, tune retry backoff, and register a Libyan holiday",
        "narrative": "Youssef wants to enable a new feature for a single pilot merchant, adjust webhook/job retry delays, and record an upcoming Libyan public holiday so SLA timers and settlement deadlines skip non-working days automatically. He uses Platform Settings -> Flags & Policies and then confirms every change left an immutable audit log entry.",
        "portal": "admin-front",
        "routePath": "/settings/platform",
        "persona": "Youssef El-Kikly (GATEWAY_ADMIN)",
        "requiredAuthorities": [
          "settings:read",
          "settings:write"
        ],
        "estimatedMinutes": 20,
        "beforeYouStart": [
          "Confirm your target deployment is configured in UAT Studio Run Settings and stay signed in to the Admin Portal at {{adminFront}} using the Admin (Maker) account provisioned for your target environment.",
          "Have a merchant UUID handy if you want to test per-merchant flag rollout preview in the Feature flag preview card.",
          "Keep DevTools Network open (F12 -> Network) to inspect API status codes and payloads cleanly."
        ],
        "glossary": [
          {
            "term": "Feature Flag",
            "meaning": "A server-evaluated switch that turns a capability on or off globally, by execution plane (LIVE vs SANDBOX), by rollout percentage, or for an explicit allow/deny list of merchant IDs."
          },
          {
            "term": "Retry Policy",
            "meaning": "A named backoff schedule (delays in milliseconds, jitter percentage, and maximum attempts) controlling how the gateway retries transient failures such as slow external rails or webhooks."
          },
          {
            "term": "Regional Business Calendar",
            "meaning": "A jurisdiction-specific calendar (for example `LY` for Libya, where weekends are Friday/Saturday) plus dated holiday overrides used to calculate accurate SLA and settlement deadlines."
          },
          {
            "term": "Jitter %",
            "meaning": "A small randomized spread (0-100%) added to retry wait times so thousands of failed requests do not all retry at the exact same millisecond."
          }
        ],
        "learning": {
          "whyItExists": "Hard-coding feature rollouts, retry timings, or public holidays forces emergency code releases whenever a bank goes slow or a holiday date is announced. Managing them live with server-side validation and auditing lets operations react in seconds.",
          "underTheHood": "The Flags & Policies tab talks to Admin Edge at `/v1/admin/feature-flags` and `/v1/admin/policies/v1` (plus `/policies/v1/retry/:name` and `/policies/v1/calendar`). The core payment engine evaluates flag rules deterministically on the server, validates retry bounds (positive delays, jitter 0-100%, max attempts 1-20), enforces unique dates per jurisdiction on the business calendar, and writes an audit record for every mutation.",
          "keyInvariants": [
            "Feature flag evaluation happens strictly on the server; client UI previews are read-only checks of the server's decision.",
            "Each business calendar entry is unique per `(jurisdiction, calendarDate)` so duplicate holiday overrides cannot corrupt SLA calculations.",
            "Retry policies enforce safe bounds on backoff delays, jitter percentage, and attempt counts; out-of-range values are rejected.",
            "Every flag, retry policy, and calendar modification creates a tamper-evident audit entry recording the actor and change details."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/05-workers.md",
            "project-design/parts/03-admin-front/05-backups-settings-and-operations.md",
            "/guide/book/evolution"
          ],
          "academyRefs": [
            "academy/evolution/flags-and-policies"
          ],
          "watchOutFor": [
            "Pick a future date (for example, `2027-02-17`) when adding a Libya (`LY`) holiday override so you do not collide with an already-seeded holiday on the first try — then try submitting the exact same date a second time to prove duplicate rejection.",
            "Leave `Allow merchants` / `Deny merchants` comma-separated with valid IDs, and ensure `Rollout %` is a whole number from 0 to 100."
          ]
        },
        "checks": [
          {
            "id": "act16-s02-c1",
            "kind": "ROUTE",
            "label": "Open the Flags & Policies tab",
            "detail": "Switch to the Flags & Policies section inside Platform Settings and confirm all governance tables load.",
            "howTo": [
              "Go to {{adminFront}}/settings/platform (or stay on Platform Settings from Scene 16.1).",
              "Click the segmented tab labeled Flags & Policies.",
              "Scroll through the page and confirm you see Feature flag preview, Feature flags, Retry policies, Regional calendar overrides, SLA policies, Jurisdictions, and Regulator profiles."
            ],
            "expectedOutcome": "All sections load cleanly with no error banners, displaying the seeded feature flags, retry schedules, SLA targets, and jurisdiction records."
          },
          {
            "id": "act16-s02-c2",
            "kind": "UI_BUTTON",
            "label": "Toggle and save a feature flag",
            "detail": "Edit an existing feature flag, enable it (or update its rollout rules), and save the change.",
            "howTo": [
              "In the Feature flags table, click Edit on a flag row (for example, `async_inbound_v2`).",
              "Flip the Enabled switch on, optionally set Rollout % to `100` or enter a merchant UUID in Allowed merchant IDs, and click Save.",
              "Watch the `PUT /v1/admin/feature-flags/:key` request in DevTools Network and wait for the confirmation toast (`Feature flag updated`)."
            ],
            "expectedOutcome": "`PUT /v1/admin/feature-flags/:key` returns HTTP 200 and the Feature flags table immediately updates to show the new enabled status and incremented version."
          },
          {
            "id": "act16-s02-c3",
            "kind": "API",
            "label": "Confirm the updated flag reads back with server evaluation",
            "detail": "Re-evaluate the flag via the preview bar and inspect the API payload returned by the server.",
            "howTo": [
              "In the Feature flag preview card at the top of the tab, optionally paste a merchant UUID into Merchant ID (optional rollout test) and click Evaluate.",
              "In DevTools Network, click the `GET /v1/admin/feature-flags` request and inspect the JSON response.",
              "Locate the flag you edited and verify its `enabled`, `rules`, `version`, and `evaluation` (`enabled` + `reason`) fields."
            ],
            "expectedOutcome": "HTTP 200 response returning the flag with your saved enabled state, rules, bumped version number, and deterministic server-side evaluation result."
          },
          {
            "id": "act16-s02-c4",
            "kind": "UI_BUTTON",
            "label": "Edit a retry policy and verify validation bounds",
            "detail": "Update an existing retry policy's backoff delays and max attempts, and confirm invalid values are rejected.",
            "howTo": [
              "In the Retry policies table, click Edit on any named retry policy.",
              "First test validation: enter `0` or `-500` in the delays field (or `99` in Max attempts, which exceeds the 1-20 bound) and click Save — verify the form blocks it with a clear validation message.",
              "Now enter valid values (for example, Delays: `1000, 5000, 15000`, Jitter %: `10`, Max attempts: `3`) and click Save.",
              "Check the `PUT /v1/admin/policies/v1/retry/:name` call in DevTools Network."
            ],
            "expectedOutcome": "Invalid values are refused cleanly without saving; valid values return HTTP 200 (`Retry policy updated`) and the Retry policies table displays the updated delays, jitter, and max attempts."
          },
          {
            "id": "act16-s02-c5",
            "kind": "UI_BUTTON",
            "label": "Add a Libyan public holiday to the regional business calendar",
            "detail": "Register a dated holiday for jurisdiction `LY` and confirm duplicate dates are refused.",
            "howTo": [
              "Scroll to the Regional calendar overrides card and click Add holiday / override.",
              "Set Jurisdiction to `LY`, pick a test date (for example, `2027-02-17`), keep Kind as `HOLIDAY`, enter a label such as `Libya UAT Public Holiday`, and click Save.",
              "Verify `POST /v1/admin/policies/v1/calendar` succeeds and the new date appears in the Regional calendar overrides table (backed by `GET /v1/admin/policies/v1`).",
              "Click Add holiday / override again and attempt to save the exact same Jurisdiction (`LY`) and date (`2027-02-17`)."
            ],
            "expectedOutcome": "The first save returns success and lists the new holiday in the calendar table; attempting to add the exact same `(LY, date)` a second time is rejected as a duplicate."
          },
          {
            "id": "act16-s02-c6",
            "kind": "INVARIANT",
            "label": "Verify every flag and policy change wrote an audit trail entry",
            "detail": "Confirm that the Audit Log recorded your feature flag, retry policy, and calendar updates with actor and change metadata.",
            "howTo": [
              "In the Admin Portal sidebar, open Audit Log (or navigate to {{adminFront}}/audit).",
              "Filter or sort by the most recent entries created by your Admin (Maker) account.",
              "Verify there are audit rows corresponding to your feature flag update, retry policy update, and calendar override, or run the automated `evolution_e2e` suite below from an operator/CI repository checkout against a test database (or via UAT Studio Data Lab)."
            ],
            "command": "cd backend-rs && cargo test -p core-rs --test evolution_e2e workers_money_critical_approval_flags_policies_and_sandbox_sync_work",
            "expectedOutcome": "Audit entries exist for each change showing the acting admin user, timestamp, target resource, and before/after or change payload details."
          }
        ],
        "apis": [
          "GET /v1/admin/feature-flags",
          "PUT /v1/admin/feature-flags/:key",
          "GET /v1/admin/policies/v1",
          "POST /v1/admin/policies/v1/calendar",
          "PUT /v1/admin/policies/v1/retry/:name"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-evolution-e2e"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Served by the core payment engine's Evolution admin APIs and covered end-to-end by `evolution_e2e` (`workers_money_critical_approval_flags_policies_and_sandbox_sync_work`)."
        }
      },
      {
        "id": "act16-s03",
        "actId": "act-16",
        "sceneTitle": "Scene 16.3 · Background Workers & Operations Health",
        "title": "Pause a background worker until a deadline and inspect operations health metrics",
        "narrative": "A downstream bank endpoint starts timing out, causing one background worker to log repeated errors. Instead of shutting down the whole gateway, Youssef opens System -> Jobs & Outbox -> Workers & Ops Health, pauses a non-money-critical worker until a specific UTC deadline, confirms past deadlines are rejected, watches it automatically resume when the deadline passes, and reviews live queue backlogs, replica lag, and certificate expiry metrics.",
        "portal": "admin-front",
        "routePath": "/system/jobs-outbox?tab=workers",
        "persona": "Youssef El-Kikly (GATEWAY_ADMIN)",
        "requiredAuthorities": [
          "system:read",
          "system:write"
        ],
        "estimatedMinutes": 20,
        "beforeYouStart": [
          "Confirm your target deployment is running and its Admin Portal URL (`{{adminFront}}`) is configured in UAT Studio Run Settings.",
          "Sign in to the Admin Portal at {{adminFront}} using the Admin (Maker) account provisioned for your target environment.",
          "Open System -> Jobs & Outbox from the left navigation sidebar, or navigate directly to {{adminFront}}/system/jobs-outbox?tab=workers."
        ],
        "glossary": [
          {
            "term": "Background Worker",
            "meaning": "An automated loop inside the core engine that processes queued work such as delivering outbox events, retrying webhooks, reconciling statements, or expiring checkout links."
          },
          {
            "term": "Paused Until (`pausedUntil`)",
            "meaning": "A future UTC timestamp telling a worker to skip ticks temporarily and then automatically start running again once the clock passes that deadline."
          },
          {
            "term": "Money-Critical Worker",
            "meaning": "A worker whose stoppage could delay ledger settlement or payment finality (badged 'Money critical' in the table). Disabling one requires a second staff member's maker-checker approval."
          },
          {
            "term": "Operations Metrics",
            "meaning": "A real-time health summary combining worker run/failure counts, outbox and job queue depths, database replica lag, and TLS certificate expiration warnings."
          }
        ],
        "learning": {
          "whyItExists": "Stopping an entire backend process just to quiet one noisy background loop causes avoidable payment downtime, and manually disabling a worker risks someone forgetting to turn it back on. Time-boxed pauses solve both problems safely.",
          "underTheHood": "Admin Edge relays `/v1/admin/workers/v1` and `/v1/admin/operations/metrics` to the core engine. Worker control rows (`enabled`, `interval_ms`, `batch_size`, `concurrency`, `dry_run`, `paused_until`, `version`) are stored in PostgreSQL and checked by each worker before every tick. Attempting to disable a money-critical worker directly returns HTTP 409 (`WORKER_APPROVAL_REQUIRED`) unless submitted via maker-checker approval.",
          "keyInvariants": [
            "`pausedUntil` must be a valid future timestamp; past timestamps are rejected so stale pauses cannot be saved.",
            "A paused worker automatically resumes processing on its own once `pausedUntil` is reached — no manual restart is needed.",
            "Money-critical workers cannot be disabled unilaterally by one admin; they require the maker-checker approval workflow."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/05-workers.md",
            "project-design/parts/03-admin-front/05-backups-settings-and-operations.md",
            "/guide/book/evolution"
          ],
          "academyRefs": [
            "academy/evolution/workers-ops"
          ],
          "watchOutFor": [
            "Pick a worker that does NOT display the yellow `Money critical` badge when testing an immediate pause-and-resume.",
            "All pause times in the UI picker are in UTC (marked with `Z`). If you want to watch automatic resume live during Check 5, set the deadline only 1-2 minutes ahead in UTC after verifying the 1-hour pause in Check 3."
          ]
        },
        "checks": [
          {
            "id": "act16-s03-c1",
            "kind": "ROUTE",
            "label": "Open the Workers & Ops Health tab",
            "detail": "Navigate to the Workers & Ops Health view under System -> Jobs & Outbox.",
            "howTo": [
              "In the Admin Portal ({{adminFront}}), open {{adminFront}}/system/jobs-outbox?tab=workers (or click System -> Jobs & Outbox and select the Workers & Ops Health tab).",
              "Confirm the top metric strip (Active workers, Outbox pending, Jobs queued, Jobs failed, Inbound pending) and the Runtime worker controls table render."
            ],
            "expectedOutcome": "The Runtime worker controls table displays every worker's name, optional `Money critical` badge, State (Enabled/Paused), Interval (ms), Batch size, Concurrency, Dry run, Paused until, and Configure button."
          },
          {
            "id": "act16-s03-c2",
            "kind": "API",
            "label": "Verify the worker inventory API response",
            "detail": "Inspect the API response listing all registered background workers and their current control state.",
            "howTo": [
              "Open DevTools Network (F12 -> Network) and refresh the Workers & Ops Health page.",
              "Click the `GET /v1/admin/workers/v1` request and inspect the JSON response body.",
              "Confirm the response includes both the `workers` array (with control fields and live runtime telemetry) and the `moneyCriticalWorkers` list."
            ],
            "expectedOutcome": "HTTP 200 with every registered background worker, its enabled/paused flags, tuning parameters, optimistic version, and runtime tick stats."
          },
          {
            "id": "act16-s03-c3",
            "kind": "UI_BUTTON",
            "label": "Pause a non-money-critical worker until a future deadline",
            "detail": "Set a future UTC pause deadline on a non-money-critical worker and confirm it switches to Paused.",
            "howTo": [
              "Choose a worker row that does NOT have the `Money critical` badge and click its Configure button.",
              "In the Configure dialog, set the Paused until date and UTC time to roughly 1 hour from now (remember UTC time may differ from your local clock).",
              "Click Save and observe `PUT /v1/admin/workers/v1/:name` in DevTools Network."
            ],
            "expectedOutcome": "`PUT /v1/admin/workers/v1/:name` returns HTTP 200 (`Worker control updated`), and the worker row displays a yellow Paused badge along with the formatted `YYYY-MM-DD HH:MMZ` deadline."
          },
          {
            "id": "act16-s03-c4",
            "kind": "INVARIANT",
            "label": "Confirm a past pause deadline is rejected",
            "detail": "Try saving a `pausedUntil` timestamp in the past and confirm the server rejects it without altering the worker control row.",
            "howTo": [
              "Click Configure on the same non-money-critical worker.",
              "Pick yesterday's date (or a UTC time earlier today) in the Paused until picker and click Save.",
              "Observe the error response in the dialog and in DevTools Network for `PUT /v1/admin/workers/v1/:name`."
            ],
            "expectedOutcome": "The server rejects the past timestamp with a 4xx validation error; the worker's existing pause deadline and version remain unchanged."
          },
          {
            "id": "act16-s03-c5",
            "kind": "WORKER",
            "label": "Confirm the worker resumes automatically when the deadline expires",
            "detail": "Shorten the pause deadline to 1-2 minutes ahead (or clear it to test expiry), wait for the clock to pass it, and confirm the worker returns to Enabled automatically.",
            "howTo": [
              "Click Configure on your paused worker and shorten Paused until to 1-2 minutes ahead of the current UTC time (run `date -u` in a terminal to see exact UTC time), then click Save.",
              "Wait until `date -u` passes your chosen deadline (about 1-2 minutes).",
              "Click Refresh at the top of the page (without manually unpausing the worker) and inspect the worker's State badge."
            ],
            "expectedOutcome": "Once the UTC clock passes the deadline, the worker automatically reports as Enabled / running again without any manual unpause action."
          },
          {
            "id": "act16-s03-c6",
            "kind": "API",
            "label": "Inspect live operations health metrics",
            "detail": "Verify the operations metrics endpoint returns worker counts, queue depths, replica lag status, and certificate expiry warnings.",
            "howTo": [
              "In DevTools Network on the Workers & Ops Health page, click the `GET /v1/admin/operations/metrics` request.",
              "Inspect the `summary` and `queues` objects in the JSON response (or run the automated `evolution_e2e` suite below from an operator/CI repository checkout against a test database, or via UAT Studio Data Lab, to verify metrics plus money-critical worker approval enforcement)."
            ],
            "command": "cd backend-rs && cargo test -p core-rs --test evolution_e2e workers_money_critical_approval_flags_policies_and_sandbox_sync_work",
            "expectedOutcome": "HTTP 200 containing `summary` (total/running/failing workers, degraded flag, replica lag status, and certificate expiry warnings) and `queues` (outboxPending, jobsQueued, jobsFailed, inboundPending, failedNotifications)."
          }
        ],
        "apis": [
          "GET /v1/admin/workers/v1",
          "PUT /v1/admin/workers/v1/:name",
          "GET /v1/admin/operations/metrics"
        ],
        "workers": [
          "OutboxRelayWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-evolution-e2e"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Worker control rows are evaluated before every worker tick in the core engine; money-critical approval gating and operations metrics are verified by `evolution_e2e`."
        }
      },
      {
        "id": "act16-s04",
        "actId": "act-16",
        "sceneTitle": "Scene 16.4 · Safe LIVE -> SANDBOX Reference Sync",
        "title": "Plan, filter, and execute a LIVE-to-SANDBOX reference-data sync with `pgctl`",
        "narrative": "Developers notice that new currencies and feature flags added in LIVE have drifted out of sync with SANDBOX. Instead of taking risky manual database dumps that might copy customer PII or financial ledger entries, Youssef uses the `pgctl sandbox sync` CLI to inspect a safe dry-run plan, narrow it to specific reference tables, execute a transactional upsert merge into SANDBOX (never a truncate), verify the audit trail in the Admin Portal, and confirm the plane and provider-policy fences refuse forbidden writes. Provider integrations are provisioned separately with `core-rs seed sandbox-providers` (Sandbox database only) or the normal admin provider flow.",
        "portal": "cli-backend",
        "routePath": "pgctl sandbox sync",
        "persona": "Youssef El-Kikly (GATEWAY_ADMIN)",
        "requiredAuthorities": [
          "sandbox:read",
          "sandbox:write"
        ],
        "estimatedMinutes": 20,
        "beforeYouStart": [
          "Confirm both the LIVE and SANDBOX PostgreSQL databases for your target environment (hosted at `{{postgresHost}}:{{postgresPort}}`) are reachable and configured in UAT Studio Run Settings.",
          "Open a terminal with the `pgctl` binary available — either on the deployed host (`ssh <user>@{{serverHost}}`) or on an operator workstation with `pgctl` installed — and export `LIVE_DATABASE_URL` and `SANDBOX_DATABASE_URL` for the target environment (or pass `--live-url` and `--sandbox-url` explicitly). You can also trigger the dry-run preview from UAT Studio's Data Lab (`Plan Sandbox Reference Sync`).",
          "Keep the Admin Portal open at {{adminFront}}/system/jobs-outbox?tab=workers so you can view the Sandbox sync history table."
        ],
        "glossary": [
          {
            "term": "`pgctl`",
            "meaning": "The gateway's operations command-line tool (compiled from the Rust workspace) used for controlled maintenance tasks such as syncing safe reference tables between execution planes."
          },
          {
            "term": "Execution Plane (`LIVE` vs `SANDBOX`)",
            "meaning": "A database-enforced environment boundary (`system_execution_plane.plane`) that separates real money traffic (LIVE) from test traffic (SANDBOX) so neither can accidentally write into the other."
          },
          {
            "term": "Reference-Table Allowlist",
            "meaning": "A compiled-in list of non-sensitive catalog tables (`currencies`, `config_definitions`, `worker_controls`, `feature_flags`, `retry_policies`, `sla_policies`, `case_types`, `aml_policies`, `jurisdictions`, `business_calendar`, `regulator_profiles`) permitted for sandbox sync, with `gateways` and provider configuration semantically excluded. Personal data (PII), credentials, tokens, audit logs, and ledger tables are permanently forbidden. Provider versions, environments, auth, routes and credentials are not copied by a database sync; provision Sandbox integrations through `core-rs seed sandbox-providers` or the normal admin provider flow."
          },
          {
            "term": "Dry-Run Plan",
            "meaning": "The default safe mode of `pgctl sandbox sync` that computes and prints which tables would be copied or rejected without modifying any database rows."
          }
        ],
        "learning": {
          "whyItExists": "A sandbox environment loses value when its currencies, rails, and policies drift behind production, yet copying production databases manually risks catastrophic privacy breaches or ledger corruption. An allowlisted, plane-fenced sync tool gives developers fresh reference data with zero PII exposure.",
          "underTheHood": "`pgctl sandbox sync` builds a sync plan against the compiled-in safe-table allowlist and defaults to dry-run mode. Passing `--execute` verifies that the source database is tagged `LIVE` and the target is tagged `SANDBOX` (and that they are distinct), introspects both schemas, copies allowlisted rows into a staging table and merges them via `INSERT ... ON CONFLICT (primary key) DO UPDATE` — never `TRUNCATE` — commits the merge with the `sandbox_sync_audits` row and `live_sync_revision` bump in one transaction, and skips tables that are missing, drift or lack a primary key. Trigger/audit history is readable via `GET /v1/admin/sandbox/sync`.",
          "keyInvariants": [
            "PII, user credentials, API tokens, payments, journal/ledger, and audit tables are never permitted in the sync allowlist and are refused before copying.",
            "Dry-run is always the default; database writes require the explicit `--execute` flag.",
            "Every executed sync commits its merged rows, the `sandbox_sync_audits` history record and the revision bump atomically; it never truncates a table.",
            "Provider versions, environments, auth, routes and credentials are never copied by the raw database sync (`gateways` is semantically excluded); use `core-rs seed sandbox-providers` for emulated Sandbox providers and the normal admin integration flow for official sandbox providers.",
            "The tool inspects `system_execution_plane` on both connections and refuses to sync into a `LIVE` database or sync a database onto itself.",
            "Gateway rows are excluded from semantic sync; the runtime provider-policy triggers remain active and reject any forbidden provider class with `PROVIDER_POLICY_VIOLATION`."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/05-workers.md",
            "project-design/parts/03-admin-front/05-backups-settings-and-operations.md",
            "/guide/book/evolution"
          ],
          "academyRefs": [
            "academy/evolution/sandbox-sync"
          ],
          "watchOutFor": [
            "Never point `--sandbox-url` at a production or LIVE database. Even though the plane-marker guard will abort the write, always double-check your connection URLs before passing `--execute`.",
            "Do not expect gateway versions, credentials or provider configuration to sync. `gateways` is excluded from semantic sync (and `POST /v1/admin/sandbox/sync` rejects `gateways` with `SANDBOX_SYNC_SEMANTIC_EXCLUDED`); provision Sandbox provider integrations separately.",
            "If you run the CLI without setting `LIVE_DATABASE_URL` and `SANDBOX_DATABASE_URL`, `--execute` will tell you which URL argument or environment variable is missing."
          ]
        },
        "checks": [
          {
            "id": "act16-s04-c1",
            "kind": "WORKER",
            "label": "Run the default dry-run sync plan",
            "detail": "Execute `pgctl sandbox sync` without `--execute` to preview the reference tables that will be synced.",
            "howTo": [
              "In a terminal with the `pgctl` binary available (on `ssh <user>@{{serverHost}}` or your operator workstation — or via 'Plan Sandbox Reference Sync' in UAT Studio Data Lab), run the copy-pasteable command below.",
              "Read the printed dry-run plan and confirm zero database writes occur."
            ],
            "command": "pgctl sandbox sync",
            "expectedOutcome": "Command exits with status 0 and prints the planned safe reference tables while clearly indicating dry-run mode (zero database writes)."
          },
          {
            "id": "act16-s04-c2",
            "kind": "INVARIANT",
            "label": "Verify the allowlist excludes PII, credentials, and ledger tables",
            "detail": "Confirm that no sensitive customer, auth, payment, journal, or audit tables appear in the allowed list — and that requesting one is rejected.",
            "howTo": [
              "Review every table name printed by Check 1 and verify none of `users`, `merchants`, `wallets`, `api_tokens`, `payment_attempts`, `payment_links`, `journal_entries`, `journal_lines`, `credential_sets`, or `audit_logs` appear.",
              "Run the command below explicitly asking to sync `users` (a forbidden PII table) and inspect the output."
            ],
            "command": "pgctl sandbox sync --tables users",
            "expectedOutcome": "None of the sensitive PII, token, payment, or ledger tables appear in the safe allowlist, and explicitly requesting `users` is rejected (`SANDBOX_SYNC_FORBIDDEN_TABLE`) rather than allowed."
          },
          {
            "id": "act16-s04-c3",
            "kind": "WORKER",
            "label": "Narrow the sync plan with `--tables`",
            "detail": "Restrict the sync plan to just two safe reference tables (`currencies` and `feature_flags`) and confirm only those are scheduled.",
            "howTo": [
              "Run the copy-pasteable command below to plan a narrowed sync for `currencies,feature_flags`.",
              "Inspect the printed `allowed_tables` list."
            ],
            "command": "pgctl sandbox sync --tables currencies,feature_flags",
            "expectedOutcome": "Command exits 0 and lists only `currencies` and `feature_flags` in the planned table set."
          },
          {
            "id": "act16-s04-c4",
            "kind": "WORKER",
            "label": "Execute the LIVE -> SANDBOX reference sync",
            "detail": "Run `pgctl sandbox sync --execute` against the target environment's LIVE and SANDBOX databases to merge reference rows into SANDBOX.",
            "howTo": [
              "Verify `LIVE_DATABASE_URL` points to the target environment's LIVE PostgreSQL database and `SANDBOX_DATABASE_URL` points to its SANDBOX PostgreSQL database on `{{postgresHost}}:{{postgresPort}}` (or append `--live-url <LIVE_URL> --sandbox-url <SANDBOX_URL>`).",
              "Run the copy-pasteable command below and wait for the merge summary.",
              "Review the per-table merged row counts and updated `blueprint_revision`."
            ],
            "command": "pgctl sandbox sync --execute",
            "expectedOutcome": "Command exits 0, merges non-gateway reference rows into SANDBOX using upsert (`ON CONFLICT DO UPDATE`, never truncating), excludes `gateways` semantically, commits the revision bump and audit, and leaves the LIVE database completely untouched. Use `core-rs seed sandbox-providers` for emulated provider integrations."
          },
          {
            "id": "act16-s04-c5",
            "kind": "API",
            "label": "Verify the sync run appears in Admin sync history",
            "detail": "Confirm that the Admin Portal and `GET /v1/admin/sandbox/sync` record the executed sync run with summary details and cursor pagination.",
            "howTo": [
              "Open {{adminFront}}/system/jobs-outbox?tab=workers in the Admin Portal and scroll down to the Sandbox sync history table.",
              "Open DevTools Network (F12 -> Network), refresh the page, and inspect the `GET /v1/admin/sandbox/sync` response.",
              "Confirm the response returns `safeTables`, `audits` (listing your recent run with type, actor/summary, and timestamp), and `nextCursor` when older pages exist."
            ],
            "expectedOutcome": "HTTP 200 from `GET /v1/admin/sandbox/sync`; your executed run appears at the top of the sync history with its table summary and timestamp."
          },
          {
            "id": "act16-s04-c6",
            "kind": "INVARIANT",
            "label": "Verify the plane fence refuses a LIVE database target",
            "detail": "Confirm that attempting to sync into a LIVE-plane database (or syncing LIVE onto itself) is blocked before any data is written.",
            "howTo": [
              "In a non-production/test environment ONLY, run `pgctl sandbox sync --execute` with both `--live-url` and `--sandbox-url` set to the same LIVE database URL (or swap the LIVE and SANDBOX URLs).",
              "Read the error output printed by `pgctl`.",
              "Optionally run the automated `evolution_e2e` suite below from an operator/CI repository checkout against a test database (or via UAT Studio Data Lab) to confirm the API-level sandbox sync guardrails pass."
            ],
            "command": "cd backend-rs && cargo test -p core-rs --test evolution_e2e workers_money_critical_approval_flags_policies_and_sandbox_sync_work",
            "expectedOutcome": "`pgctl` exits non-zero immediately with an explicit plane/same-database refusal error (for example, refusing to sync a database onto itself or refusing target plane `LIVE`), writing zero rows."
          }
        ],
        "apis": [
          "GET /v1/admin/sandbox/sync",
          "POST /v1/admin/sandbox/sync"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-pgctl-sandbox-sync",
          "cli-evolution-e2e"
        ],
        "rustParity": {
          "status": "CLI_GATE",
          "note": "Executed by the `pgctl` operations CLI (`sandbox sync` subcommand); sync audit history and dry-run previews are served by the core payment engine and verified by `evolution_e2e`."
        }
      },
      {
        "id": "act16-s05",
        "actId": "act-16",
        "sceneTitle": "Scene 16.5 · Merchant v2 API Tokens & Pull Event Feed",
        "title": "Create a scoped v2 API token and pull payment events with cursor pagination",
        "narrative": "Webhooks can be dropped during merchant server maintenance, so Rami Al-Mahdi (Al-Noor Tech's developer) wants a reliable pull-based event feed he can poll and resume from a cursor. He signs in to the Merchant Portal, mints a v2 API token scoped to one application with an IP allowlist, browses the Events & OpenAPI screen, pulls the same events programmatically over `/api/v1/external/events`, inspects the event schema catalog, and confirms requests from a non-allowlisted IP are refused.",
        "portal": "merchant-front",
        "routePath": "/portal/developers/events",
        "persona": "Rami Al-Mahdi (Al-Noor Tech developer)",
        "requiredAuthorities": [
          "token:manage",
          "event:read"
        ],
        "estimatedMinutes": 25,
        "beforeYouStart": [
          "Confirm your target deployment's Merchant Portal (`{{merchantFront}}`) and Merchant Edge API (`{{merchantApi}}`) are configured in UAT Studio Run Settings.",
          "Sign in to the Merchant Portal at {{merchantFront}} using the Merchant account provisioned for your target environment.",
          "Open a terminal so you can run `curl -k` against the Merchant Edge BFF (`{{merchantApi}}`) using the v2 token you create in Check 2, and note your workstation's outbound IP address for the IP allowlist check."
        ],
        "glossary": [
          {
            "term": "v2 API Token",
            "meaning": "A modern merchant credential (`pg_live_<publicId>_<secret>`) that combines a visible prefix/public ID with an HMAC-verified secret, bound to specific permission scopes, an optional single application, and an IP CIDR allowlist."
          },
          {
            "term": "Cursor Pagination",
            "meaning": "Keyset-based paging where each API response returns an opaque `nextCursor` pointer. Passing that cursor on the next request resumes strictly after the last item seen — preventing missed or duplicate events even while new payments arrive."
          },
          {
            "term": "IP Allowlist (CIDR)",
            "meaning": "A list of permitted client IP ranges (for example your workstation's outbound IP as `<your-ip>/32` or `203.0.113.0/24` for a merchant's server). Requests arriving from any IP outside those ranges are rejected even if the bearer token is valid."
          },
          {
            "term": "Event Schema Catalog",
            "meaning": "A machine-readable JSON catalog (`/api/v1/external/events/schema`) describing every published event type, schema version, and required payload fields so merchant integrations can validate payloads reliably."
          }
        ],
        "learning": {
          "whyItExists": "Push webhooks alone are fragile if a merchant's server goes offline. Offering a resumable, cursor-ordered event feed paired with tightly scoped v2 tokens (application-bound + IP-allowlisted) gives integrators rock-solid reconciliation while minimizing the blast radius of a leaked key.",
          "underTheHood": "Merchant Portal traffic hits Merchant Edge at {{merchantApi}}, which relays portal session calls (`/api/v1/merchant/tokens`, `/api/v1/merchant/events`) and external bearer-token calls (`/api/v1/external/events`, `/api/v1/external/events/schema`, `/api/v1/external/openapi.json`) over mTLS to the core engine. Token secrets are shown once at creation; only a hash and display prefix are stored.",
          "keyInvariants": [
            "The raw v2 token secret is returned exactly once on creation and can never be retrieved again from the list API.",
            "The event feed is deterministically ordered and resumable via `nextCursor` with zero duplicates across pages.",
            "External event queries are strictly tenant-isolated: a token can only see events belonging to its own merchant (and bound application).",
            "When an IP allowlist is enabled on a token, requests originating from any IP outside the configured CIDRs are denied."
          ],
          "guideRefs": [
            "project-design/parts/04-merchant-front/01-guide-and-developer-api.md",
            "/portal/guide/developers"
          ],
          "academyRefs": [
            "academy/evolution/v2-tokens-event-feed"
          ],
          "watchOutFor": [
            "When creating your v2 token in Check 2, make sure you include `event:read` in the Scopes field — otherwise calling `/api/v1/external/events` will fail with a missing-scope 403 error!",
            "Copy the one-time token secret immediately into a shell variable (`export PG_V2_TOKEN='pg_live_...'`) before navigating away from the Tokens page, because it will disappear on reload.",
            "For Check 4 (succeeding from your workstation), include your workstation's outbound IP CIDR (for example `<your-ip>/32`) in the IP allowlist first; then in Check 6, edit the token's IP allowlist to a non-matching CIDR like `203.0.113.1/32` to test rejection cleanly."
          ]
        },
        "checks": [
          {
            "id": "act16-s05-c1",
            "kind": "ROUTE",
            "label": "Open Developers -> Events & OpenAPI in the Merchant Portal",
            "detail": "Navigate to the Events & OpenAPI screen and confirm the event replay table and schema tabs render.",
            "howTo": [
              "In the Merchant Portal ({{merchantFront}}), open Developers -> Events from the sidebar or visit {{merchantFront}}/portal/developers/events.",
              "Verify the three tabs render: Event Replay, Event Schemas, and OpenAPI Contract.",
              "Inspect the Event Replay table columns (Event ID, Event Type, Version, Payload, Created) and confirm the Refresh / Load more controls are visible."
            ],
            "expectedOutcome": "The Events & OpenAPI page loads cleanly with the Event Replay table, event-type filter, and direct links to the published event schema and OpenAPI 3.1 contract."
          },
          {
            "id": "act16-s05-c2",
            "kind": "UI_BUTTON",
            "label": "Create a scoped v2 API token with an IP allowlist",
            "detail": "Mint a v2 token bound to an application with `event:read` scope and an IP allowlist, and verify the secret is shown only once.",
            "howTo": [
              "Navigate to {{merchantFront}}/portal/developers/tokens and click Create Token.",
              "Fill in Token Name (for example `uat-events-v2`), select an Application, keep Token Format set to `v2 — Scoped Public ID + HMAC (Recommended)`, and ensure `event:read` is selected in Scopes.",
              "Toggle Enable IP allowlist on, enter your workstation's outbound IP CIDR (for example `<your-ip>/32`) in IP Whitelist, and click Create Token.",
              "Copy the one-time secret shown in the banner (`This secret is shown once. Store it securely.`) into your terminal: `export PG_V2_TOKEN='<paste-token-here>'`.",
              "Refresh the browser page and check the Developer Tokens table."
            ],
            "expectedOutcome": "Token creation returns HTTP 201 and displays a `pg_live_...` secret once; after refreshing the page, the full secret is gone and only the token prefix, scopes, and IP allowlist badge remain visible."
          },
          {
            "id": "act16-s05-c3",
            "kind": "API",
            "label": "Page through the portal event feed using a cursor",
            "detail": "Verify that `GET /api/v1/merchant/events` supports cursor-based paging without returning duplicate events.",
            "howTo": [
              "Return to {{merchantFront}}/portal/developers/events and open DevTools Network (F12 -> Network).",
              "Refresh the page and inspect the `GET /api/v1/merchant/events?limit=50` response, noting `events`, `hasMore`, and `nextCursor`.",
              "If `hasMore` is true, click Load more (or replay the request with `limit=1` and then pass the returned `cursor=<nextCursor>` query parameter) to fetch the second page."
            ],
            "expectedOutcome": "Each page returns HTTP 200 with ordered events; passing `cursor=<nextCursor>` continues strictly after the previous page with zero duplicate Event IDs."
          },
          {
            "id": "act16-s05-c4",
            "kind": "API",
            "label": "Pull the external event feed using your v2 bearer token",
            "detail": "Call `/api/v1/external/events` on Merchant Edge (`{{merchantApi}}`) with your `PG_V2_TOKEN` and confirm tenant-scoped events return.",
            "howTo": [
              "In your terminal where `PG_V2_TOKEN` is exported, run the `curl -k` command below against Merchant Edge (`{{merchantApi}}`).",
              "Inspect the JSON response and compare the returned events with what you saw in the Merchant Portal."
            ],
            "command": "curl -ksf -H \"Authorization: Bearer $PG_V2_TOKEN\" \"{{merchantApi}}/api/v1/external/events?limit=10\"",
            "expectedOutcome": "HTTP 200 returning the `events` array belonging strictly to your merchant/application (never another merchant's events), along with `hasMore` and `nextCursor`."
          },
          {
            "id": "act16-s05-c5",
            "kind": "API",
            "label": "Fetch the published event schema catalog",
            "detail": "Request the machine-readable event schema catalog from Merchant Edge and confirm event types and field definitions are published.",
            "howTo": [
              "Run the `curl` command below (or switch to the Event Schemas tab / click Event schema reference in the Merchant Portal).",
              "Verify the returned JSON lists published event types, schema versions, required fields, and property definitions."
            ],
            "command": "curl -ksf \"{{merchantApi}}/api/v1/external/events/schema\"",
            "expectedOutcome": "HTTP 200 returning the published event schema catalog describing supported merchant event types and their schemas."
          },
          {
            "id": "act16-s05-c6",
            "kind": "INVARIANT",
            "label": "Verify IP allowlist enforcement blocks non-allowlisted callers",
            "detail": "Change your v2 token's IP allowlist so your workstation's IP is excluded, repeat the external feed call, and confirm it is denied.",
            "howTo": [
              "In the Merchant Portal at {{merchantFront}}/portal/developers/tokens, open the IP allowlist editor on your `uat-events-v2` token.",
              "Replace your workstation's CIDR with an unreachable documentation IP CIDR (`203.0.113.1/32`) and click Save.",
              "Re-run the `curl -k` command below against `{{merchantApi}}` and inspect the HTTP status code and error body.",
              "Optionally run the automated `evolution_e2e` backend suite from an operator/CI repository checkout against a test database (or via UAT Studio Data Lab) (`cd backend-rs && cargo test -p core-rs --test evolution_e2e merchant_api_token_v2_and_external_event_feed_work`) to verify full v2 token + OpenAPI 3.1 coverage."
            ],
            "command": "curl -ki -H \"Authorization: Bearer $PG_V2_TOKEN\" \"{{merchantApi}}/api/v1/external/events?limit=10\"",
            "expectedOutcome": "The server refuses the request with HTTP 403 (IP not allowlisted) and returns zero event data."
          }
        ],
        "apis": [
          "POST /api/v1/merchant/tokens",
          "GET /api/v1/merchant/events",
          "GET /api/v1/external/events",
          "GET /api/v1/external/events/schema",
          "GET /api/v1/external/openapi.json"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-evolution-e2e"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Served by the core payment engine's merchant Evolution endpoints via Merchant Edge; verified by `evolution_e2e` (`merchant_api_token_v2_and_external_event_feed_work`)."
        }
      },
      {
        "id": "act16-s06",
        "actId": "act-16",
        "sceneTitle": "Scene 16.6 · SWIFT MT940 & ISO 20022 camt.053 Bank Statements",
        "title": "Create a statement source, preview MT940 and camt.053 files, and run reconciliation",
        "narrative": "Libyan partner banks send end-of-day settlement statements in SWIFT MT940 (`.sta`/`.mt940`) or ISO 20022 `camt.053` XML instead of plain CSV. Huda opens Reconciliation, creates a statement source configured for MT940, uploads a sample MT940 file to inspect the parsed `:61:` transaction lines, previews a `camt.053` XML file's `<Ntry>` entries, triggers a reconciliation run, verifies duplicate uploads are safely rejected as idempotent, and checks that every amount matches to 4 decimal places.",
        "portal": "admin-front",
        "routePath": "/reconciliation",
        "persona": "Huda (FINANCE)",
        "requiredAuthorities": [
          "reconciliation:read",
          "reconciliation:write"
        ],
        "estimatedMinutes": 25,
        "beforeYouStart": [
          "Confirm your target deployment is running and its Admin Portal (`{{adminFront}}`) and Admin Edge API (`{{adminApi}}`) URLs are configured in UAT Studio Run Settings.",
          "Sign in to the Admin Portal at {{adminFront}} using an Admin or Finance account provisioned for your target environment with reconciliation read/write authority.",
          "Open Reconciliation from the left sidebar or navigate directly to {{adminFront}}/reconciliation.",
          "Create two tiny sample statement files in `/tmp` on your workstation using the copy-pasteable shell commands in Checks 2 and 3 so you can upload them directly from the file picker."
        ],
        "glossary": [
          {
            "term": "SWIFT MT940",
            "meaning": "A classic text-based bank statement format used by banks worldwide. Each movement appears on a tagged `:61:` (Statement Line) record, often paired with `:86:` narrative details."
          },
          {
            "term": "ISO 20022 camt.053",
            "meaning": "The modern XML bank-to-customer statement standard (`<BkToCstmrStmt>`). Each transaction entry sits inside an `<Ntry>` XML element with exact amount, currency, and reference tags."
          },
          {
            "term": "Idempotent Upload (SHA-256 Deduplication)",
            "meaning": "Every uploaded statement is hashed with SHA-256 per source. If someone accidentally uploads the exact same file twice, the gateway detects the duplicate hash and refuses to queue a second run."
          },
          {
            "term": "4-Decimal Fixed-Point Money (`NUMERIC(18,4)`)",
            "meaning": "All currency values (including Libyan Dinar, which uses 3 decimal places in daily life and 4 in ledger precision) are parsed and stored as exact decimal strings, never binary floating-point numbers."
          }
        ],
        "learning": {
          "whyItExists": "Forcing Finance staff to manually reformat SWIFT MT940 or ISO 20022 XML files into CSV before reconciliation wastes hours and risks rounding or transcription mistakes. Native parsing protects ledger accuracy end to end.",
          "underTheHood": "Creating a statement source sends `POST /v1/admin/reconciliation/sources` with `name`, `type`, `gatewayId`, parser format (`CSV`, `JSON`, `MT940`, or `CAMT053`), and checklist acknowledgments. On the Upload & Preview tab, the browser parses MT940 `:61:` lines and camt.053 `<Ntry>` blocks client-side for immediate visual verification before posting the multipart upload to Admin Edge -> core engine, where a background worker hashes, parses with exact decimal arithmetic, matches against gateway attempts, and opens operator cases for mismatches.",
          "keyInvariants": [
            "The exact same file (same source + SHA-256 file hash) is never ingested into a second reconciliation run.",
            "Every statement amount and fee is parsed as an exact decimal (never IEEE-754 floating point) and preserved to 4 decimal places.",
            "Unmatched or mismatched statement entries automatically link to follow-up operator cases rather than being silently dropped."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/03-ledger.md",
            "/guide/book/reconciliation"
          ],
          "academyRefs": [
            "academy/evolution/statement-formats"
          ],
          "watchOutFor": [
            "If the Upload button stays disabled, check that you selected a Statement source, chose a file, and ticked every box in the Upload checklist (when checklists are enabled in your environment).",
            "Clicking Upload opens the `sg-run-reconciliation` safeguard confirmation dialog — read and confirm it to submit the upload."
          ]
        },
        "checks": [
          {
            "id": "act16-s06-c1",
            "kind": "DIALOG",
            "label": "Create an MT940 statement source",
            "detail": "Open Statement Sources on the Reconciliation page and create a new source configured for MT940 uploads.",
            "howTo": [
              "On {{adminFront}}/reconciliation, click the segmented tab labeled Statement Sources.",
              "Click Create source (or New source), enter a Name such as `Jumhouria Bank MT940 UAT`, choose an available Gateway, keep Type as `UPLOAD`, select `MT940` as the statement format, and complete any required checklist boxes.",
              "Click Save, confirm the safeguard dialog if prompted, and inspect `POST /v1/admin/reconciliation/sources` in DevTools Network."
            ],
            "expectedOutcome": "`POST /v1/admin/reconciliation/sources` succeeds without schema rejection and `Jumhouria Bank MT940 UAT` appears in the Statement Sources table."
          },
          {
            "id": "act16-s06-c2",
            "kind": "UI_BUTTON",
            "label": "Preview a SWIFT MT940 statement file",
            "detail": "Generate a sample `.mt940` file with `:61:` lines, select it on the Upload & Preview tab, and verify each `:61:` line appears in the preview.",
            "howTo": [
              "Run the copy-pasteable command below in your terminal to create `/tmp/uat-sample.mt940` with two `:61:` transaction lines.",
              "In the Admin Portal Reconciliation page, switch to the Upload & Preview tab and choose `Jumhouria Bank MT940 UAT` in Statement source.",
              "Select `/tmp/uat-sample.mt940` in the Statement file picker and look at the preview card below the form."
            ],
            "command": "cat <<'EOF' > /tmp/uat-sample.mt940\n:20:STMT20261208\n:25:LY001234567890\n:28C:00001/001\n:60F:C261208LYD1000,0000\n:61:2612081208C125,5000NTRFUAT-REF-001//BANK001\n:86:Payment settlement UAT-REF-001\n:61:2612081208C49,2500NTRFUAT-REF-002//BANK002\n:86:Payment settlement UAT-REF-002\n:62F:C261208LYD1174,7500\nEOF\nls -lh /tmp/uat-sample.mt940",
            "expectedOutcome": "The preview table renders a column labeled `MT940 :61: Line` displaying one row for each `:61:` line in the file (two rows for the sample)."
          },
          {
            "id": "act16-s06-c3",
            "kind": "UI_BUTTON",
            "label": "Preview an ISO 20022 camt.053 XML file",
            "detail": "Generate a sample `camt.053` XML statement with `<Ntry>` entries, pick it in the Upload & Preview tab, and confirm each `<Ntry>` entry renders in the preview.",
            "howTo": [
              "Run the copy-pasteable command below in your terminal to create `/tmp/uat-sample-camt053.xml`.",
              "On the Upload & Preview tab, select `/tmp/uat-sample-camt053.xml` in the Statement file picker (you can also create a second source with format `CAMT053` if you want to run it end to end).",
              "Inspect the preview card rendered underneath the upload form."
            ],
            "command": "cat <<'EOF' > /tmp/uat-sample-camt053.xml\n<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:camt.053.001.02\">\n  <BkToCstmrStmt>\n    <Stmt>\n      <Id>CAMT-UAT-001</Id>\n      <Ntry><Amt Ccy=\"LYD\">125.5000</Amt><CdtDbtInd>CRDT</CdtDbtInd><AcctSvcrRef>BANK-CAMT-001</AcctSvcrRef></Ntry>\n      <Ntry><Amt Ccy=\"LYD\">49.2500</Amt><CdtDbtInd>CRDT</CdtDbtInd><AcctSvcrRef>BANK-CAMT-002</AcctSvcrRef></Ntry>\n    </Stmt>\n  </BkToCstmrStmt>\n</Document>\nEOF\nls -lh /tmp/uat-sample-camt053.xml",
            "expectedOutcome": "The preview table renders a column labeled `camt.053 <Ntry> Entry` showing one row per `<Ntry>` element in the XML file."
          },
          {
            "id": "act16-s06-c4",
            "kind": "API",
            "label": "Submit the statement and inspect the reconciliation run",
            "detail": "Upload `/tmp/uat-sample.mt940` against your MT940 source and verify a reconciliation run is created with match/mismatch counts.",
            "howTo": [
              "On the Upload & Preview tab, ensure `Jumhouria Bank MT940 UAT` and `/tmp/uat-sample.mt940` are selected, confirm Period start and Period end cover today, and tick all items in the Upload checklist.",
              "Click Upload and confirm the `sg-run-reconciliation` safeguard modal.",
              "Switch to the Reconciliation Runs tab, click Refresh, and open your new run to inspect its row totals and matched/unmatched breakdown."
            ],
            "expectedOutcome": "Upload succeeds with a `Statement queued` toast, and the Reconciliation Runs tab lists the new run with its total rows, matched/unmatched counts, and run state."
          },
          {
            "id": "act16-s06-c5",
            "kind": "INVARIANT",
            "label": "Confirm uploading the identical file twice is deduplicated",
            "detail": "Re-upload the exact same `/tmp/uat-sample.mt940` file to the same source and verify no duplicate run is created.",
            "howTo": [
              "Return to the Upload & Preview tab, pick the exact same Statement source (`Jumhouria Bank MT940 UAT`) and the unmodified `/tmp/uat-sample.mt940` file.",
              "Complete the Upload checklist, click Upload, and confirm the safeguard dialog.",
              "Watch the toast message and verify the Reconciliation Runs tab count did not increase."
            ],
            "expectedOutcome": "The backend recognizes the duplicate `(sourceId, SHA-256)` hash and rejects or short-circuits it as idempotent (`This statement was already uploaded`), creating zero duplicate runs."
          },
          {
            "id": "act16-s06-c6",
            "kind": "INVARIANT",
            "label": "Verify parsed statement amounts match to 4 decimal places",
            "detail": "Open the completed reconciliation run's item list and compare every parsed amount against the original bank statement.",
            "howTo": [
              "On the Reconciliation Runs tab, click the inspect action on your MT940 run to open its run detail drawer.",
              "Compare the Statement amount column for each item (`125.5000` and `49.2500` from the sample) against `/tmp/uat-sample.mt940`.",
              "Confirm there are zero floating-point rounding artifacts (such as `.4999999` or `.2500001`)."
            ],
            "expectedOutcome": "Every parsed line item matches the bank statement amount exactly to 4 decimal places (`125.5000`, `49.2500`)."
          }
        ],
        "apis": [
          "GET /v1/admin/reconciliation/sources",
          "POST /v1/admin/reconciliation/sources",
          "PATCH /v1/admin/reconciliation/sources/:id"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [
          "sg-run-reconciliation"
        ],
        "dataActionIds": [
          "cli-evolution-e2e"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Reconciliation statement sources and uploads are relayed by Admin Edge to the core payment engine, with client-side preview for MT940 `:61:` lines and camt.053 `<Ntry>` entries."
        }
      },
      {
        "id": "act16-s07",
        "actId": "act-16",
        "sceneTitle": "Scene 16.7 · Ed25519 JWKS & Internal mTLS Verification",
        "title": "Fetch the internal Ed25519 JWKS over mTLS and verify session signatures",
        "narrative": "Salma (Security Admin / Checker) audits how session tokens are signed and verified across the zero-trust boundary. She connects via SSH to the deployed host (`{{serverHost}}`), discovers the running edge service's internal mTLS credentials from `systemd`, fetches `/internal/auth/jwks.json` directly from Core Live (`{{coreLive}}`), confirms only Ed25519 public key material (`kty: OKP`, `crv: Ed25519`, `kid`, `x` — never private `d`) is published, verifies the endpoint is NOT exposed on any public edge BFF, proves callers without an mTLS client certificate are refused, and confirms session signatures verify cleanly against the matching `kid`.",
        "portal": "cli-backend",
        "routePath": "GET /internal/auth/jwks.json",
        "persona": "Salma (SECURITY_ADMIN, checker)",
        "requiredAuthorities": [],
        "estimatedMinutes": 10,
        "beforeYouStart": [
          "Confirm your target deployment's server host (`{{serverHost}}`), Core Live URL (`{{coreLive}}`), Admin Edge API (`{{adminApi}}`), and Merchant Edge API (`{{merchantApi}}`) are configured in UAT Studio Run Settings.",
          "Open an SSH session to the deployed host (`ssh <user>@{{serverHost}}`) using an account with `sudo` access to read `systemd` credentials and service environment configuration.",
          "Verify an Admin Edge `systemd` service unit is running on `{{serverHost}}` (`systemctl list-units --type=service --state=running 'pg-admin-back*' --no-legend`)."
        ],
        "glossary": [
          {
            "term": "JWKS (JSON Web Key Set)",
            "meaning": "A standard JSON document (`{ \"keys\": [...] }`) that publishes public cryptographic verification keys so other services can verify signed tokens without ever possessing the private signing key."
          },
          {
            "term": "Ed25519 (OKP Key)",
            "meaning": "A modern elliptic-curve digital signature algorithm represented in JWKS with key type `OKP` (Octet Key Pair), curve `Ed25519`, a key identifier (`kid`), and public key bytes (`x`). The private component (`d`) must never be published."
          },
          {
            "term": "mTLS (Mutual TLS)",
            "meaning": "Two-way TLS authentication where both the server (`core-rs` at `{{coreLive}}`) AND the caller present certificates signed by the internal CA provisioned via `systemd` credentials. Requests without a valid client certificate are rejected at the TLS layer."
          },
          {
            "term": "Key ID (`kid`)",
            "meaning": "A short identifier attached to both a signed token's header and its matching entry in the JWKS document so verifiers know which public key to use during key rotation."
          }
        ],
        "learning": {
          "whyItExists": "Sharing a symmetric signing secret across every service increases compromise risk and makes key rotation painful. Publishing Ed25519 public keys on an internal mTLS-only JWKS endpoint keeps the private signing key locked inside the core engine while letting trusted internal services verify tokens independently.",
          "underTheHood": "Core Live (`{{coreLive}}`) serves `GET /internal/auth/jwks.json` exclusively on its internal mutual-TLS listener. Every key in `keys` is an Ed25519 public key (`kty: \"OKP\"`, `crv: \"Ed25519\"`, `kid`, `x`). Public-facing edges (`{{adminApi}}`, `{{merchantApi}}`, `{{checkoutApi}}`) intentionally do not expose `/internal/auth/jwks.json`.",
          "keyInvariants": [
            "Only public key material (`x`) is published in the JWKS response; the private key parameter (`d`) is never exposed.",
            "Core Live (`{{coreLive}}`) requires a valid internal mTLS client certificate; unauthenticated callers without a client cert are refused.",
            "Public edge BFFs never route `/internal/auth/jwks.json` to external callers (HTTP 404).",
            "Every active session token carries a `kid` header that matches a published Ed25519 key in the JWKS, and tampering with any byte of the payload breaks verification."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/00-foundations.md"
          ],
          "academyRefs": [
            "academy/evolution/jwks"
          ],
          "watchOutFor": [
            "Core Live (`{{coreLive}}`) listens strictly on internal HTTPS with mutual TLS, NOT plain HTTP. Always run the internal mTLS checks on `{{serverHost}}` (`ssh <user>@{{serverHost}}`) using dynamic `systemd` credential discovery so you never hardcode certificate file paths.",
            "Ensure your SSH user on `{{serverHost}}` has `sudo` access to read the `LoadCredential` paths and `config.env` referenced by the running `pg-admin-back*` service unit."
          ]
        },
        "checks": [
          {
            "id": "act16-s07-c1",
            "kind": "API",
            "label": "Fetch the internal JWKS document over mTLS",
            "detail": "Call `GET /internal/auth/jwks.json` on Core Live (`{{coreLive}}`) from `{{serverHost}}` using the trusted Admin Edge mTLS client certificate discovered from `systemd`.",
            "howTo": [
              "SSH into the deployed host (`ssh <user>@{{serverHost}}`) and run the dynamic `systemd` discovery and mTLS `curl` command below.",
              "Verify the response succeeds with HTTP 200 and prints a JSON object containing a non-empty `keys` array."
            ],
            "command": "UNIT=$(systemctl list-units --type=service --state=running 'pg-admin-back*' --no-legend | awk '{print $1; exit}')\nCA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-ca://p' | tail -n1)\nCERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-client-cert://p' | tail -n1)\nKEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-client-key://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nLIVE_URL=$(sudo grep -h '^CORE_BACK_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nsudo curl -sf --cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\" \"${LIVE_URL:-{{coreLive}}}/internal/auth/jwks.json\"",
            "expectedOutcome": "HTTP 200 response returning valid JSON with a top-level `keys` array."
          },
          {
            "id": "act16-s07-c2",
            "kind": "INVARIANT",
            "label": "Verify every key is an Ed25519 OKP public key",
            "detail": "Inspect each entry in `keys` and confirm it declares `kty: \"OKP\"`, `crv: \"Ed25519\"`, a `kid`, and a base64url public key `x`.",
            "howTo": [
              "On `{{serverHost}}` (`ssh <user>@{{serverHost}}`), run the command below to pretty-print the JWKS payload returned over mTLS.",
              "Inspect every object inside `keys` and confirm `kty` is `OKP`, `crv` is `Ed25519`, `kid` is a non-empty string, and `x` is present."
            ],
            "command": "UNIT=$(systemctl list-units --type=service --state=running 'pg-admin-back*' --no-legend | awk '{print $1; exit}')\nCA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-ca://p' | tail -n1)\nCERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-client-cert://p' | tail -n1)\nKEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-client-key://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nLIVE_URL=$(sudo grep -h '^CORE_BACK_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nsudo curl -sf --cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\" \"${LIVE_URL:-{{coreLive}}}/internal/auth/jwks.json\" | python3 -m json.tool",
            "expectedOutcome": "Every key entry reports `\"kty\": \"OKP\"`, `\"crv\": \"Ed25519\"`, a stable `kid`, and the public key coordinate `x`."
          },
          {
            "id": "act16-s07-c3",
            "kind": "INVARIANT",
            "label": "Confirm zero private key material is published",
            "detail": "Check the JWKS JSON payload to ensure no private key field (`\"d\"`) appears anywhere in the document.",
            "howTo": [
              "On `{{serverHost}}` (`ssh <user>@{{serverHost}}`), run the command below to inspect the JWKS response for any `\"d\"` private-key property.",
              "Verify the command confirms `OK: no private key field d present`."
            ],
            "command": "UNIT=$(systemctl list-units --type=service --state=running 'pg-admin-back*' --no-legend | awk '{print $1; exit}')\nCA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-ca://p' | tail -n1)\nCERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-client-cert://p' | tail -n1)\nKEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-client-key://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nLIVE_URL=$(sudo grep -h '^CORE_BACK_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nsudo curl -sf --cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\" \"${LIVE_URL:-{{coreLive}}}/internal/auth/jwks.json\" | python3 -c \"import json,sys; keys=json.load(sys.stdin)['keys']; assert keys and all('d' not in k for k in keys); print('OK: no private key field d present')\"",
            "expectedOutcome": "Zero entries contain a `\"d\"` field; only public verification parameters are exposed."
          },
          {
            "id": "act16-s07-c4",
            "kind": "ROUTE",
            "label": "Confirm `/internal/auth/jwks.json` is not exposed on public edge BFFs",
            "detail": "Request `/internal/auth/jwks.json` against Admin Edge (`{{adminApi}}`) and Merchant Edge (`{{merchantApi}}`) and verify neither routes it.",
            "howTo": [
              "From your workstation terminal, run the copy-pasteable `curl -k` command below against both Admin Edge (`{{adminApi}}`) and Merchant Edge (`{{merchantApi}}`).",
              "Inspect the returned HTTP status codes."
            ],
            "command": "curl -sk -o /dev/null -w \"admin-edge=%{http_code}\\n\" \"{{adminApi}}/internal/auth/jwks.json\" && curl -sk -o /dev/null -w \"merchant-edge=%{http_code}\\n\" \"{{merchantApi}}/internal/auth/jwks.json\"",
            "expectedOutcome": "Both public edge BFFs return HTTP 404 Not Found — the internal JWKS endpoint is strictly isolated to the internal mTLS core network."
          },
          {
            "id": "act16-s07-c5",
            "kind": "PARITY",
            "label": "Verify session token signatures against the published JWKS",
            "detail": "Run the automated `evolution_e2e` verification suite confirming JWKS publication and Ed25519 signature verification (and rejection of tampered tokens).",
            "howTo": [
              "From an operator/CI repository checkout configured against a test database (or via UAT Studio Data Lab), run the automated `evolution_e2e` command below.",
              "Confirm the `jwks_and_config_v1_scope_resolution_and_rollback_work` test executes and passes."
            ],
            "command": "cd backend-rs && cargo test -p core-rs --test evolution_e2e jwks_and_config_v1_scope_resolution_and_rollback_work",
            "expectedOutcome": "The test suite exits 0 with `test jwks_and_config_v1_scope_resolution_and_rollback_work ... ok`, proving genuine session tokens verify against the matching `kid` while tampered payloads fail."
          },
          {
            "id": "act16-s07-c6",
            "kind": "API",
            "label": "Confirm calls without an mTLS client certificate are refused",
            "detail": "Attempt to call Core Live's `/internal/auth/jwks.json` over HTTPS from `{{serverHost}}` without presenting `--cert` and `--key`, and verify the connection is rejected.",
            "howTo": [
              "On the deployed host (`ssh <user>@{{serverHost}}`), run the command below, which discovers Core Live's URL from `systemd` and calls `/internal/auth/jwks.json` without a client certificate or private key.",
              "Observe the TLS handshake failure or HTTP rejection printed by `curl`."
            ],
            "command": "UNIT=$(systemctl list-units --type=service --state=running 'pg-admin-back*' --no-legend | awk '{print $1; exit}')\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nLIVE_URL=$(sudo grep -h '^CORE_BACK_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\ncurl -k --max-time 5 \"${LIVE_URL:-{{coreLive}}}/internal/auth/jwks.json\"",
            "expectedOutcome": "Core Live refuses the unauthenticated request during the TLS handshake (curl exits non-zero with a TLS alert/certificate-required error) and returns no JWKS data."
          }
        ],
        "apis": [
          "GET /internal/auth/jwks.json"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-evolution-e2e"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Served strictly on Core Live's internal mTLS channel and verified by `evolution_e2e` (`jwks_and_config_v1_scope_resolution_and_rollback_work`)."
        }
      }
    ]
  }
];
