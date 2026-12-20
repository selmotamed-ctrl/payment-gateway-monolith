import type { StoryAct } from "./types.ts";

// Acts 12-15: Four-Eyes Governance & Audit, Confidential AML & CBL Filings, Dynamic Report Engine SDK, and Infrastructure & SRE.
export const ACTS_12_15: StoryAct[] = [
  {
    "id": "act-12",
    "number": 12,
    "title": "Four-Eyes Governance & Immutable Audit — Approvals Matrix, +48h Emergency Auto-Lift & Hash-Chained Audit",
    "subtitle": "Three-layer maker != checker proof, native execution across every approval subject, emergency suspension asymmetry with automatic +48h lift, and the SHA-256 hash-chained audit database",
    "chapterTag": "Act 12 · Four-Eyes Governance & Audit",
    "storyPrologue": "Inspectors from the Central Bank of Libya arrive to audit the payment gateway's internal controls. Security Admin Salma Ben-Ali, Compliance Analyst Noura Al-Ghariani, MLRO Dr. Fathi Al-Sharif, and Finance Director Huda Al-Fitouri must deliver hard proof of four security promises: no single employee (not even a super-admin or system automation account) can approve their own sensitive change, every approval subject executes natively rather than silently stubbing success, emergency brakes automatically lift if nobody ratifies them within 48 hours, and the dedicated hash-chained audit database catches even a single tampered byte.",
    "storyEpilogue": "All three independent maker != checker defenses (UI, API, and PostgreSQL constraint) hold firm, every approval subject executes cleanly on `core-rs`, an emergency suspension demonstrates both extension and automatic +48h lift, and the dedicated SHA-256 hash-chained audit log with daily Vault-signed anchors passes forensic verification without ever purging financial, AML, or KYB history. Next, Act 13 crosses into the gateway's highest-security perimeter: the Confidential AML Zone and CBL Regulatory Filings.",
    "personas": [
      "Salma Ben-Ali (Security Admin — SECURITY_ADMIN)",
      "Noura Al-Ghariani (Compliance Analyst — COMPLIANCE)",
      "Dr. Fathi Al-Sharif (MLRO — MLRO)",
      "Huda Al-Fitouri (Finance Director — FINANCE)"
    ],
    "estimatedMinutes": 115,
    "steps": [
      {
        "id": "act12-s01",
        "actId": "act-12",
        "sceneTitle": "Scene 12.1 · Approvals Queue & Three-Layer Maker ≠ Checker",
        "title": "Approvals Queue, Diff Review & Three-Layer Maker ≠ Checker Proof",
        "narrative": "With Central Bank auditors watching over your shoulder, you will explore the Approvals queue across its 9 filters and 27 subject types, inspect a human-readable before/after diff, and prove that self-approval is blocked at three separate layers — the browser UI, the backend API, and PostgreSQL itself — before completing an independent approval, a rejection, and a Bulk Reject.",
        "portal": "admin-front",
        "routePath": "/approvals",
        "persona": "Salma Ben-Ali (Security Admin — Maker) + Noura Al-Ghariani (Compliance Analyst — Checker)",
        "requiredAuthorities": [
          "approvals.approve",
          "approvals.reject"
        ],
        "estimatedMinutes": 25,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings and that the deployed Admin Portal (`{{adminFront}}`) and Admin API (`{{adminApi}}`) are reachable.",
          "Open two separate browser windows (normal + private/incognito) to `{{adminFront}}`: sign in as a provisioned Maker admin account in Window A and as an independent Checker admin account in Window B.",
          "Have at least 3–4 pending approval requests in the queue (create them via pricing/velocity edits in Act 10 or seed synthetic/showcase data from Data Lab).",
          "Have SSH access to the deployed server (`ssh <user>@{{serverHost}}`) with `sudo` privileges for the Layer-3 PostgreSQL database constraint proof."
        ],
        "glossary": [
          {
            "term": "Maker-Checker (Four-Eyes Governance)",
            "meaning": "Requiring two distinct staff members for sensitive changes: the Maker proposes the edit and a different Checker approves or rejects it."
          },
          {
            "term": "RFC-6902 JSON Patch Diff",
            "meaning": "A standardized list of exact field additions, replacements, and removals rendered as a clear side-by-side before/after comparison so reviewers see exactly what will change."
          },
          {
            "term": "Domain Checker Role",
            "meaning": "A server-side rule limiting who may approve each kind of request — for example, only Finance checkers can approve ledger adjustments, and only MLRO/Compliance can approve AML changes."
          },
          {
            "term": "System Automation Account",
            "meaning": "The internal system actor (`system-drafter@payment-gateway.internal`) allowed to draft automated proposals (such as chargeback drafts) but strictly forbidden from ever approving anything."
          },
          {
            "term": "Optimistic Concurrency (base_version)",
            "meaning": "A version check on the target record so if someone else modified the record while an approval was waiting, execution refuses cleanly instead of overwriting newer data."
          }
        ],
        "learning": {
          "whyItExists": "Hiding an Approve button in the browser is never real security — anyone can replay an HTTP request with curl. True institutional governance enforces maker ≠ checker simultaneously in the UI, the API handler, and PostgreSQL itself, while verifying that the reviewer holds the right domain role.",
          "underTheHood": "The `/approvals` screen offers Pending, History, and All tabs, summary counters (total pending, expiring soon, emergency due, oldest age), 9 filter controls across 27 subject types, and Bulk Reject (`POST /v1/admin/approvals/bulk-reject`). Clicking a row opens the Review Drawer showing a humanized before/after JSON Patch diff, maker rationale, and eligibility flags (`canCheck`, `canApprove`, `checkBlockedReason`). Approve and Reject require safeguard checklists (`sg-approve-request`, `sg-reject-request`). Server-side, self-approval returns `409 APPROVAL_MAKER_EQUALS_CHECKER`, the system automation actor receives `403 AUTOMATION_CANNOT_ACT_AS_CHECKER`, wrong roles receive `403 DOMAIN_CHECKER_REQUIRED`, and PostgreSQL CHECK/trigger guards reject `checker_user_id = maker_user_id` even on raw SQL.",
          "keyInvariants": [
            "Maker ≠ Checker is enforced at 3 independent layers: UI (disabled button + reason), API (`409 APPROVAL_MAKER_EQUALS_CHECKER`), and PostgreSQL constraint/trigger.",
            "System automation can draft proposals but can NEVER approve them (`403 AUTOMATION_CANNOT_ACT_AS_CHECKER`).",
            "Domain-restricted subjects reject unauthorized checker roles with `403 DOMAIN_CHECKER_REQUIRED`.",
            "Stale `base_version` conflicts abort cleanly rather than silently clobbering concurrent edits."
          ],
          "guideRefs": [
            "b04-01",
            "b04-03",
            "b04-05",
            "b04-06"
          ],
          "academyRefs": [
            "m3",
            "l-m3-1",
            "l-m3-2",
            "l-m3-3",
            "lab-approval-desk"
          ],
          "watchOutFor": [
            "Bulk Reject requires a written justification and confirmation — never bulk-reject an Emergency Ratification request without reviewing the underlying suspension.",
            "Standard pending requests expire after 7 days (3 days for join requests, AML, operator cases, adjustments, and regulatory subjects) and become final `EXPIRED`."
          ]
        },
        "checks": [
          {
            "id": "act12-s01-c1",
            "kind": "ROUTE",
            "label": "Navigate the Approvals tabs, summary badges, and all 9 filters across 27 subject types",
            "detail": "Confirm the queue summary counters and every filter (domain, subject type, state, maker, checker, search, date range, emergency/expiring) work cleanly.",
            "howTo": [
              "In Window A (`{{adminFront}}/approvals`), inspect the top summary counters (Total Pending, Expiring Soon, Emergency Due, Oldest Age).",
              "Switch across the Pending, History, and All tabs.",
              "Open the Subject Type dropdown and confirm all 27 governance subject types are selectable, then test combining domain, state, search, and date filters."
            ],
            "expectedOutcome": "`GET /v1/admin/approvals` and `/summary` return HTTP 200 with accurate counts and filter cleanly across all 27 subject types."
          },
          {
            "id": "act12-s01-c2",
            "kind": "DIALOG",
            "label": "Review a humanized before/after diff inside the Approval Review Drawer",
            "detail": "Inspect a pending proposal's RFC-6902 diff, maker rationale, and target context without exposing secret fields.",
            "howTo": [
              "Click any pending merchant, wallet, or pricing approval row to open the Review Drawer.",
              "Inspect the human-readable before/after diff viewer showing changed fields, the maker's written rationale, `base_version` metadata, and target context.",
              "Confirm that no raw passwords, API secrets, or encryption keys appear anywhere in the diff."
            ],
            "expectedOutcome": "The diff viewer renders clear before/after field changes and context with zero leaked secrets."
          },
          {
            "id": "act12-s01-c3",
            "kind": "INVARIANT",
            "label": "Prove Layer 1 (UI) and Layer 2 (API) both block self-approval",
            "detail": "Verify the Maker's Approve button is disabled in the UI AND bypassing the UI with a direct API call fails with HTTP 409.",
            "howTo": [
              "In Window A (signed in as the Maker admin account), open an approval request that YOU created and confirm the Approve button is disabled with a clear explanation.",
              "Copy that approval's ID and run the curl command below using the Maker's session cookie/bearer token to bypass the UI completely."
            ],
            "command": "curl -ki -X POST \"{{adminApi}}/api/v1/admin/approvals/$APPROVAL_ID/approve\" -H \"Authorization: Bearer $MAKER_TOKEN\" -H \"Content-Type: application/json\" -d '{\"note\":\"self-approve-test\"}'",
            "expectedOutcome": "Layer 1 disables the Approve button in the UI; Layer 2 rejects the direct API call with HTTP 409 `APPROVAL_MAKER_EQUALS_CHECKER`."
          },
          {
            "id": "act12-s01-c4",
            "kind": "INVARIANT",
            "label": "Prove Layer 3 (PostgreSQL constraint) blocks self-approval directly in the database",
            "detail": "Attempt a rolled-back SQL UPDATE setting `checker_user_id = maker_user_id` to prove even direct database access cannot self-approve.",
            "howTo": [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the safe rolled-back `psql` block below. It auto-discovers `DATABASE_URL` (and TLS credentials if configured) from the running `pg-core-back*` systemd unit.",
              "Verify PostgreSQL rejects the `UPDATE` with a CHECK constraint or trigger error."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nDB_CRED=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=DATABASE_URL://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nDB_URL=$([ -n \"$DB_CRED\" ] && sudo cat \"$DB_CRED\" || sudo grep -h '^DATABASE_URL=' \"$ENV_FILE\" | cut -d= -f2- | head -n1)\nDB_CA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-ca://p' | tail -n1)\nDB_CERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-cert://p' | tail -n1)\nDB_KEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-key://p' | tail -n1)\nsudo env ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} psql \"$DB_URL\" -v ON_ERROR_STOP=1 -c \"BEGIN; UPDATE approval_requests SET checker_user_id = maker_user_id, state = 'APPROVED' WHERE id = (SELECT id FROM approval_requests WHERE maker_user_id IS NOT NULL LIMIT 1); ROLLBACK;\"",
            "expectedOutcome": "PostgreSQL aborts the `UPDATE` via its constraint/trigger; self-approval is impossible even outside the application layer."
          },
          {
            "id": "act12-s01-c5",
            "kind": "INVARIANT",
            "label": "Verify Domain Checker Roles and the System Automation checker ban",
            "detail": "Confirm unauthorized roles get `403 DOMAIN_CHECKER_REQUIRED` and the system automation actor can never approve requests.",
            "howTo": [
              "From your operator workstation / repo checkout, run the governance authorization test suite command below to verify both `DOMAIN_CHECKER_REQUIRED` (ineligible role rejected) and `AUTOMATION_CANNOT_ACT_AS_CHECKER` (system drafter blocked from approving).",
              "Check the output to confirm both negative assertions pass."
            ],
            "command": "cd backend-rs && cargo test --workspace maker_checker",
            "expectedOutcome": "Wrong-domain roles receive HTTP 403 `DOMAIN_CHECKER_REQUIRED` listing allowed roles, and the system automation actor receives HTTP 403 `AUTOMATION_CANNOT_ACT_AS_CHECKER`."
          },
          {
            "id": "act12-s01-c6",
            "kind": "UI_BUTTON",
            "label": "Approve, Reject, and Bulk Reject pending requests as an independent Checker",
            "detail": "Complete the safeguard checklists to approve one item, reject another, and bulk-reject multiple stale test requests.",
            "howTo": [
              "Switch to Window B signed in as the independent Checker admin account and open `{{adminFront}}/approvals`.",
              "Open one eligible pending request, click Approve, complete the Approve Safeguard Checklist (`sg-approve-request`), and confirm.",
              "Open a second pending request, click Reject, complete the Reject Safeguard Checklist (`sg-reject-request`), type a written reason, and confirm.",
              "Select two or more remaining test pending requests using row checkboxes, click Bulk Reject, enter a shared reason, and confirm."
            ],
            "expectedOutcome": "The approved request transitions to `EXECUTED` (or `202 QUEUED` for adjustments), the rejected item saves its reason, and Bulk Reject cleanly rejects every selected eligible row."
          }
        ],
        "apis": [
          "GET /v1/admin/approvals",
          "GET /v1/admin/approvals/summary",
          "GET /v1/admin/approvals/:id",
          "POST /v1/admin/approvals/:id/approve",
          "POST /v1/admin/approvals/:id/reject",
          "POST /v1/admin/approvals/bulk-reject"
        ],
        "workers": [
          "ExpiryHousekeepingWorker"
        ],
        "transcripts": [],
        "safeguardCards": [
          "sg-approve-request",
          "sg-reject-request"
        ],
        "dataActionIds": [
          "cli-seed-synthetic-compact",
          "cli-seed-case-showcase"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Queue listing, summary counters, bulk reject, three-layer maker ≠ checker enforcement, system-automation ban, and domain checker roles run natively on `core-rs`."
        }
      },
      {
        "id": "act12-s02",
        "actId": "act-12",
        "sceneTitle": "Scene 12.2 · Complete Governance Execution Matrix",
        "title": "Governance Execution Verification Across All Approval Subjects",
        "narrative": "Before signing off for production, Security Admin Karim verifies every single approval subject family in the governance engine — commerce, finance, compliance, storage, gateway, and platform evolution. You will run the automated governance verification suites and CLI gates to prove every subject executes real atomic database changes and that unknown subjects fail closed with HTTP 409 instead of pretending they succeeded.",
        "portal": "cli-backend",
        "routePath": "/approvals",
        "persona": "Salma Ben-Ali (Security Admin) + Release Verification Engineer",
        "requiredAuthorities": [
          "approvals.approve",
          "security:read"
        ],
        "estimatedMinutes": 30,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings and have SSH access to the deployed server (`ssh <user>@{{serverHost}}`) to run deployed `core-rs` CLI verification gates.",
          "Have an operator workstation / repo checkout with PostgreSQL 18 (`{{postgresHost}}:{{postgresPort}}` or local test DB) and Redis (`{{redisHost}}:{{redisPort}}` or local test Redis) available to run the Rust governance executor test suites.",
          "Have provisioned Maker and Checker Admin credentials ready if running optional manual HTTP approval checks against `{{adminApi}}`."
        ],
        "glossary": [
          {
            "term": "Approval Subject Type",
            "meaning": "The exact kind of platform entity being governed by an approval request — such as Merchant, Wallet, Adjustment, AML Rule, Legal Hold, Gateway Version, or Feature Flag."
          },
          {
            "term": "Fail-Closed Dispatcher",
            "meaning": "A safety rule where any unrecognized or unsupported approval subject type returns HTTP 409 (`NO_EXECUTABLE_SUBJECT`) and leaves the approval untouched instead of marking it done."
          },
          {
            "term": "Native Governance Executor",
            "meaning": "The backend execution module that validates maker ≠ checker, checks role eligibility, applies the real entity change inside a transaction, and writes an immutable audit row."
          },
          {
            "term": "Route Inventory Gate",
            "meaning": "A CLI check (`core-rs routes check`) that verifies every mounted HTTP endpoint is listed in the route-policy manifest with explicit auth and authority rules."
          },
          {
            "term": "Golden Vector Check",
            "meaning": "A SHA-256 verification across frozen cryptographic, decimal-money, and framing test fixtures to confirm zero unintended changes to security-critical math."
          }
        ],
        "learning": {
          "whyItExists": "The worst possible governance bug is a stubbed handler that marks an approval `EXECUTED` without actually applying the underlying database change. Testing every subject family and proving unknown subjects fail closed guarantees that every approved decision truly takes effect.",
          "underTheHood": "When `POST /v1/admin/approvals/:id/approve` runs, the governance dispatcher routes each subject to its dedicated transactional handler across six modules: commerce (Merchant, Wallet, Application, POS Terminal, User, Join Request, Beneficial Owner, Commission Profile, Velocity Rule), finance/ops (Adjustment, AML Case, Operator Case, GL Shard Repair, Route Health Override), compliance (AML Rule, Reporting Rule, Schema Binding, Regulatory Report, Regulatory Schema, Filing Adapter), storage (Storage Legal Hold), gateway (Gateway Version), and platform evolution (Worker Control, Feature Flag, Config Override, Platform Setting, Cash-Out Request). Any unknown subject returns HTTP 409 `NO_EXECUTABLE_SUBJECT`.",
          "keyInvariants": [
            "Every supported approval subject executes atomically with matching entity mutations, audit rows, and HTTP responses.",
            "Maker ≠ checker, the system-automation ban, and domain checker roles run BEFORE any subject handler executes.",
            "Unknown non-executable subjects fail closed with HTTP 409 `NO_EXECUTABLE_SUBJECT` and never mutate state."
          ],
          "guideRefs": [
            "b04-03",
            "b04-05"
          ],
          "academyRefs": [
            "m3",
            "l-m3-4"
          ],
          "watchOutFor": [
            "Every approval subject executes natively in `core-rs`; there are no deferred 501 approval handlers left.",
            "If PostgreSQL is unreachable, DB-backed tests may report skipped — verify PostgreSQL 18 is running so the tests actually execute."
          ]
        },
        "checks": [
          {
            "id": "act12-s02-c1",
            "kind": "PARITY",
            "label": "Verify all 9 commerce approval subjects execute cleanly",
            "detail": "Confirm Merchant, Wallet, Application, POS Terminal, User, Join Request, Beneficial Owner, Commission Profile, and Velocity Rule approvals apply real changes.",
            "howTo": [
              "From your operator workstation / repo checkout, run the commerce governance test suite command below.",
              "Verify all 9 commerce subject handlers pass with entity updates and audit entries recorded."
            ],
            "command": "cd backend-rs && cargo test -p pg-gov-exec commerce",
            "expectedOutcome": "All 9 commerce approval subjects execute cleanly with matching state changes and audit events."
          },
          {
            "id": "act12-s02-c2",
            "kind": "PARITY",
            "label": "Verify all 5 finance & operations approval subjects execute cleanly",
            "detail": "Confirm Adjustment, AML Case, Operator Case, GL Shard Repair, and Route Health Override handlers execute atomically.",
            "howTo": [
              "From your operator workstation / repo checkout, run the finance governance test suite command below.",
              "Confirm ledger postings, background job queueing, and idempotent re-execution checks all pass."
            ],
            "command": "cd backend-rs && cargo test -p pg-gov-exec finance",
            "expectedOutcome": "All 5 finance and operations subjects execute as documented with balanced ledger postings and clean job enqueueing."
          },
          {
            "id": "act12-s02-c3",
            "kind": "PARITY",
            "label": "Verify all 6 compliance & regulatory approval subjects execute cleanly",
            "detail": "Confirm Regulatory Report, Filing Adapter, Rule-Schema Binding, Reporting Rule, Regulatory Schema, and AML Rule approvals run natively.",
            "howTo": [
              "From your operator workstation / repo checkout, run the compliance governance test suite command below.",
              "Verify every compliance subject transitions status cleanly and writes its audit trail."
            ],
            "command": "cd backend-rs && cargo test -p pg-gov-exec compliance",
            "expectedOutcome": "All 6 compliance subjects execute natively with the documented state transitions and audit entries."
          },
          {
            "id": "act12-s02-c4",
            "kind": "PARITY",
            "label": "Verify storage, gateway, and platform evolution approval subjects",
            "detail": "Confirm Storage Legal Hold, Gateway Version, Worker Control, Feature Flag, Config Override, Platform Setting, and Cash-Out Request execute atomically.",
            "howTo": [
              "From your operator workstation / repo checkout, run the full governance executor test suite command below to cover storage, gateway, and evolution subjects.",
              "Confirm zero test failures and zero partial state mutations."
            ],
            "command": "cd backend-rs && cargo test -p pg-gov-exec",
            "expectedOutcome": "Storage, gateway, and platform evolution approval handlers execute atomically with full test pass."
          },
          {
            "id": "act12-s02-c5",
            "kind": "INVARIANT",
            "label": "Prove unknown approval subjects fail closed with HTTP 409",
            "detail": "Confirm an unrecognized subject type returns `409 NO_EXECUTABLE_SUBJECT` and leaves the approval untouched.",
            "howTo": [
              "From your operator workstation / repo checkout, run the unknown-subject fail-closed test command below.",
              "Verify the dispatcher returns `409 NO_EXECUTABLE_SUBJECT`, leaves the approval in `PENDING_REVIEW`, and modifies zero target tables."
            ],
            "command": "cd backend-rs && cargo test -p pg-gov-exec no_executable_subject",
            "expectedOutcome": "`core-rs` returns HTTP 409 `NO_EXECUTABLE_SUBJECT`, preserves `PENDING_REVIEW`, and applies zero partial mutations."
          },
          {
            "id": "act12-s02-c6",
            "kind": "API",
            "label": "Run CLI route-policy, golden-vector, and live-shadow smoke gates",
            "detail": "Execute the three release verification commands to confirm routes, cryptographic golden fixtures, and live edge-to-core mTLS paths all pass.",
            "howTo": [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the deployed `core-rs` binary's `routes check` command below to verify zero undocumented route drift.",
              "From your operator workstation / repo checkout (or using Data Lab's `cli-verify-golden` and `cli-live-shadow-smoke` actions), verify `MANIFEST.sha256` golden checksums and run the live smoke checks against your deployed endpoints."
            ],
            "command": "# 1. On the deployed server (ssh <user>@{{serverHost}}):\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCORE_BIN=$(systemctl cat \"$UNIT\" | sed -n 's/^ExecStart=//p' | tail -n1 | awk '{print $1}')\nsudo \"$CORE_BIN\" routes check\n\n# 2. From your operator workstation / repo checkout:\ncd backend-rs && sha256sum -c tests/golden-vectors/MANIFEST.sha256",
            "expectedOutcome": "All three verification gates exit 0 with zero undocumented route drift, 100% matching golden checksums, and green live smoke checks."
          }
        ],
        "apis": [
          "POST /v1/admin/approvals/:id/approve"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [
          "sg-approve-request"
        ],
        "dataActionIds": [
          "cli-live-shadow-smoke",
          "cli-verify-route-inventory",
          "cli-verify-golden",
          "cli-seed-synthetic-compact"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Every approval subject family (commerce, finance, compliance, storage, gateway, and evolution) dispatches to a native governance handler on `core-rs`; unknown subjects fail closed with `409 NO_EXECUTABLE_SUBJECT`."
        }
      },
      {
        "id": "act12-s03",
        "actId": "act-12",
        "sceneTitle": "Scene 12.3 · Emergency Asymmetry & +48h Auto-Lift",
        "title": "Emergency Asymmetry, Ratification Extension & Auto-Lift Safeguard",
        "narrative": "Fraud monitoring spots suspicious burst traffic against a sandbox merchant at 2:00 AM. Operations pulls the emergency brake: suspending the merchant immediately while automatically opening a mandatory 48-hour Emergency Ratification approval. You will trigger an emergency suspension, verify that only an independent Compliance/MLRO user can extend the deadline by 1–7 days, and verify the automated +48h auto-lift safeguard that restores the merchant if nobody ratifies the emergency action.",
        "portal": "admin-front",
        "routePath": "/approvals",
        "persona": "Nadia Al-Werfalli (Operations Lead — OPERATOR) + Dr. Fathi Al-Sharif (MLRO)",
        "requiredAuthorities": [
          "merchants.read",
          "approvals.approve",
          "approvals.reject"
        ],
        "estimatedMinutes": 30,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings and seed a disposable sandbox merchant (`sbx-seed-demo` in Data Lab) so you can safely suspend and restore it.",
          "Open Window A to `{{adminFront}}` signed in as a provisioned Operations/Maker admin account and Window B (private/incognito) signed in as an independent Compliance/MLRO Checker account.",
          "Open your environment's mail inbox (`{{maildev}}` in non-production environments) so you can verify merchant suspension and auto-lift emails."
        ],
        "glossary": [
          {
            "term": "Emergency Asymmetry",
            "meaning": "A design rule where defensive tightening (like suspending a compromised merchant at 2:00 AM) takes effect immediately, while loosening or ratifying it permanently always requires a second independent reviewer."
          },
          {
            "term": "Emergency Ratification Window",
            "meaning": "The mandatory 48-hour deadline created alongside every emergency suspension during which a second admin must either ratify or lift the action."
          },
          {
            "term": "Ratification Extension",
            "meaning": "A 1-to-7-day deadline extension that ONLY an independent Compliance or MLRO user (never the original emergency actor) can grant when an investigation needs more time."
          },
          {
            "term": "+48h Auto-Lift Safeguard",
            "meaning": "An automatic safety net: if an emergency suspension goes unratified for 48 hours past its breach deadline, `DeadlineWorker` lifts the suspension automatically so a merchant is never trapped indefinitely."
          },
          {
            "term": "Escalation Case",
            "meaning": "A P1 operator case (`emergency.unratified:<id>`) opened when a ratification deadline is missed, escalating again 4 hours later if still unhandled."
          }
        ],
        "learning": {
          "whyItExists": "Stopping a live fraud attack at 2:00 AM cannot wait hours for a second person to wake up, so emergency tightening is instant. Conversely, to prevent unilateral abuse or forgotten freezes, every emergency action automatically carries a countdown that alerts leadership and reverses itself if left unratified.",
          "underTheHood": "Calling `POST /v1/admin/merchants/:id/suspend` with `mode: 'EMERGENCY'` suspends the merchant immediately inside the same transaction and creates an `EMERGENCY_RATIFICATION` approval with a 48-hour deadline. Standard expiry housekeeping (`ExpiryHousekeepingWorker`) deliberately skips emergency ratifications so `DeadlineWorker` owns their entire timeline: reminders at T-4h and T-1h, a P1 case (`emergency.unratified:<id>`) at breach, escalation 4 hours after breach, and automatic suspension reversal at +48h past breach (logging `EMERGENCY_ACTION_LIFTED` and emailing `MERCHANT_SUSPENSION_ENDED`). An independent Compliance or MLRO user may extend the window by 1–7 days via `POST /v1/admin/approvals/:id/extend-emergency`.",
          "keyInvariants": [
            "Emergency tightening takes effect immediately, but ratifying or loosening ALWAYS requires a second independent reviewer.",
            "Only an independent Compliance or MLRO user (never the original emergency actor) may call `extend-emergency`, strictly bounded to 1–7 days.",
            "`ExpiryHousekeepingWorker` never expires emergency ratifications — `DeadlineWorker` owns their full lifecycle including +48h auto-lift.",
            "Auto-lift restores the merchant to `ACTIVE`, writes `EMERGENCY_ACTION_LIFTED` to the audit log, and queues `MERCHANT_SUSPENSION_ENDED` to the merchant."
          ],
          "guideRefs": [
            "b04-04",
            "b05-08",
            "b04-03"
          ],
          "academyRefs": [
            "m3",
            "l-m3-3",
            "l-m3-4"
          ],
          "watchOutFor": [
            "Emergency ratifications increment the highlighted `Emergency Due` badge on `/approvals` — always inspect that badge first during shift handover.",
            "Do not confuse standard 7-day approval expiration with emergency ratification deadlines."
          ]
        },
        "checks": [
          {
            "id": "act12-s03-c1",
            "kind": "UI_BUTTON",
            "label": "Trigger an Emergency Merchant Suspension and verify instant freeze + 48h ratification",
            "detail": "Suspend a test merchant in `EMERGENCY` mode and verify checkout blocks immediately while a 48-hour ratification approval appears.",
            "howTo": [
              "In Window A (`{{adminFront}}/merchants`), open your sandbox test merchant's detail page.",
              "Click Suspend, complete the Suspend Merchant Safeguard Checklist (`sg-suspend-merchant`), choose Emergency Mode (`mode=EMERGENCY`), enter an incident reason (for example: 'Suspicious 2 AM card-testing burst'), and confirm.",
              "Verify the merchant status immediately switches to `SUSPENDED`.",
              "Open `{{adminFront}}/approvals` and confirm a new `EMERGENCY_RATIFICATION` approval with a 48-hour deadline appears and increments the `Emergency Due` badge."
            ],
            "expectedOutcome": "The merchant becomes `SUSPENDED` immediately and a 48-hour `EMERGENCY_RATIFICATION` approval appears in `/approvals`."
          },
          {
            "id": "act12-s03-c2",
            "kind": "INVARIANT",
            "label": "Prove extend-emergency rejects self-extension, wrong roles, and out-of-range days",
            "detail": "Verify the maker cannot extend their own emergency freeze and that `days=0` or `days=8` are rejected.",
            "howTo": [
              "Copy the `EMERGENCY_RATIFICATION` approval ID from `/approvals`.",
              "Run the command below using the Maker's token (`$MAKER_TOKEN`) to prove self-extension is blocked, and using the Checker's token (`$CHECKER_TOKEN`) with `days: 0` and `days: 8` to prove range validation.",
              "Verify all three invalid requests fail and the deadline remains unchanged."
            ],
            "command": "curl -ki -X POST \"{{adminApi}}/api/v1/admin/approvals/$APPROVAL_ID/extend-emergency\" -H \"Authorization: Bearer $MAKER_TOKEN\" -H \"Content-Type: application/json\" -d '{\"days\":3,\"reason\":\"self-extend-test\"}' && curl -ki -X POST \"{{adminApi}}/api/v1/admin/approvals/$APPROVAL_ID/extend-emergency\" -H \"Authorization: Bearer $CHECKER_TOKEN\" -H \"Content-Type: application/json\" -d '{\"days\":8,\"reason\":\"over-limit-test\"}'",
            "expectedOutcome": "Self-extension, non-Compliance/MLRO roles, and day counts outside `1..7` all fail with HTTP 400/403/409 without modifying the deadline."
          },
          {
            "id": "act12-s03-c3",
            "kind": "API",
            "label": "Extend the emergency ratification window by 3 days as an independent Compliance/MLRO user",
            "detail": "Confirm a valid 1–7 day extension updates the deadline and writes an audit record.",
            "howTo": [
              "Using Window B (independent Checker with Compliance/MLRO authority) or the curl command below with `$CHECKER_TOKEN`, extend the ratification window by `3` days with a documented reason.",
              "Refresh `/approvals` and verify the deadline moved forward by 3 days, then check `/audit-logs` for the extension audit record."
            ],
            "command": "curl -ki -X POST \"{{adminApi}}/api/v1/admin/approvals/$APPROVAL_ID/extend-emergency\" -H \"Authorization: Bearer $CHECKER_TOKEN\" -H \"Content-Type: application/json\" -d '{\"days\":3,\"reason\":\"Awaiting acquirer fraud confirmation\"}'",
            "expectedOutcome": "The endpoint returns HTTP 200, extends the deadline by 3 days, and records the extension in the audit log."
          },
          {
            "id": "act12-s03-c4",
            "kind": "WORKER",
            "label": "Verify emergency deadline reminders (T-4h/T-1h), P1 breach case & 4h escalation",
            "detail": "Confirm `DeadlineWorker` alerts staff before breach, opens P1 `emergency.unratified:<id>` at breach, and escalates 4 hours later.",
            "howTo": [
              "From your operator workstation / repo checkout, run the emergency-deadline worker tests below to verify the full T-4h reminder, T-1h reminder, breach P1 case, and +4h escalation sequence.",
              "Optionally inspect `{{adminFront}}/cases` if showcase cases (`cli-seed-case-showcase`) are seeded."
            ],
            "command": "cd backend-rs && cargo test --workspace emergency_deadline",
            "expectedOutcome": "T-4h and T-1h queue reminders, deadline breach opens keyed P1 case `emergency.unratified:<id>`, and +4h past breach triggers escalation."
          },
          {
            "id": "act12-s03-c5",
            "kind": "WORKER",
            "label": "Verify the +48h auto-lift safeguard restores an unratified merchant automatically",
            "detail": "Confirm that 48 hours past breach, `DeadlineWorker` lifts the suspension, audits `EMERGENCY_ACTION_LIFTED`, and notifies the merchant.",
            "howTo": [
              "From your operator workstation / repo checkout, run the auto-lift test command below to verify an unratified emergency suspension past +48h automatically restores the merchant to `ACTIVE`.",
              "Check the test assertions confirming `EMERGENCY_ACTION_LIFTED` is written to the audit log and `MERCHANT_SUSPENSION_ENDED` is queued to the merchant outbox."
            ],
            "command": "cd backend-rs && cargo test --workspace auto_lift",
            "expectedOutcome": "The merchant returns to `ACTIVE`, `EMERGENCY_ACTION_LIFTED` is recorded in the audit log, and `MERCHANT_SUSPENSION_ENDED` is queued for merchant delivery."
          },
          {
            "id": "act12-s03-c6",
            "kind": "PARITY",
            "label": "Confirm emergency suspension, extension guards, and auto-lift contract on core-rs",
            "detail": "Ratify or clean up your test emergency suspension in Window B and confirm all audit and notification records match the contract.",
            "howTo": [
              "In Window B (`{{adminFront}}/approvals`), ratify (Approve) or reject your test emergency suspension so the sandbox merchant is left in a clean state.",
              "Check `/audit-logs` and your environment's mail inbox (`{{maildev}}`) to confirm every step of the emergency lifecycle was recorded cleanly."
            ],
            "expectedOutcome": "Emergency asymmetry, 1–7 day extension bounds, audit events, and merchant notifications all work cleanly end-to-end on `core-rs`."
          }
        ],
        "apis": [
          "POST /v1/admin/merchants/:id/suspend",
          "POST /v1/admin/approvals/:id/extend-emergency",
          "POST /v1/admin/approvals/:id/approve",
          "GET /v1/admin/approvals/summary"
        ],
        "workers": [
          "DeadlineWorker",
          "ExpiryHousekeepingWorker"
        ],
        "transcripts": [],
        "safeguardCards": [
          "sg-suspend-merchant",
          "sg-approve-request"
        ],
        "dataActionIds": [
          "sbx-seed-demo",
          "cli-seed-case-showcase"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Emergency suspension, 1–7 day extension guards, and `DeadlineWorker` emergency reminders, P1 breach cases, escalation, and +48h auto-lift run natively on `core-rs`."
        }
      },
      {
        "id": "act12-s04",
        "actId": "act-12",
        "sceneTitle": "Scene 12.4 · Hash-Chained Audit DB, Vault Anchors & Retention",
        "title": "Immutable Audit Log, Hash-Chained Audit DB, Anchors & Retention",
        "narrative": "To complete the governance inspection, the Central Bank auditor examines the tamper-evident Audit Log. You will test all 4 Audit Log filters, inspect inline field-change chips and the before/after diff modal, export events to Excel, prove PostgreSQL blocks tampering with `audit_log`, verify 500ms shipping into the hash-chained audit database and daily Vault-signed chain anchors, and confirm automated retention purges only transient operational rows while never touching ledger, AML, or KYB records.",
        "portal": "admin-front",
        "routePath": "/audit-logs",
        "persona": "Salma Ben-Ali (Security Admin)",
        "requiredAuthorities": [
          "security:read"
        ],
        "estimatedMinutes": 30,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings and sign in to the Admin Portal at `{{adminFront}}` using a provisioned Security Admin account.",
          "Have SSH access to the deployed server (`ssh <user>@{{serverHost}}`) with `sudo` privileges so you can verify the audit hash chain, append-only PostgreSQL triggers, and worker journald logs."
        ],
        "glossary": [
          {
            "term": "Hash-Chained Audit Log",
            "meaning": "An append-only audit table where every new row's SHA-256 `row_hash` is computed from its own contents plus the previous row's `prev_hash`, so editing or deleting any past row breaks every hash after it."
          },
          {
            "term": "Audit Outbox Shipper",
            "meaning": "A background worker (`AuditShipperWorker`) running every 500ms that copies committed audit events from the primary database into the dedicated audit database."
          },
          {
            "term": "Daily Cryptographic Anchor",
            "meaning": "A signed daily checkpoint written by `AuditChainAnchorWorker` every 24 hours using a Vault HMAC signing key; if anyone rewrites history, the stored signature fails verification and triggers a P1 alert."
          },
          {
            "term": "Selective Data Retention (OD-4)",
            "meaning": "An automated cleanup policy (`RetentionWorker`) that prunes old transient operational noise (expired sessions, old webhook logs) while strictly preserving financial ledger, AML, and KYB records forever."
          },
          {
            "term": "Secret Redaction",
            "meaning": "The invariant that passwords, API tokens, ciphertext, AML-confidential narratives, and master keys must NEVER appear in audit logs or application logs."
          }
        ],
        "learning": {
          "whyItExists": "If an attacker or rogue administrator alters audit history inside the primary database, forensic investigation breaks down. Shipping audit rows to a dedicated hash-chained database and signing daily chain heads with a Vault key makes historical tampering mathematically detectable — while selective retention keeps database size healthy without erasing regulated records.",
          "underTheHood": "The `/audit-logs` screen offers 4 filters (action, entity type, actor, and date range), compact inline change chips summarizing modified fields, a Detail modal with before/after diff + Copy Event JSON, and XLSX export. Under the hood, critical mutations write to `audit_outbox` inside the same database transaction; `AuditShipperWorker` ships rows every 500ms (running as an advisory-locked cluster singleton, documented behavior DEV-092) into `AUDIT_DATABASE_URL`, where a PostgreSQL BEFORE INSERT trigger calculates `prev_hash` and `row_hash` sequentially under an advisory transaction lock (`994001`). Every 24 hours, `AuditChainAnchorWorker` verifies new segments, signs the chain tip with Vault, and appends to the append-only `audit_chain_anchors` table — raising a non-auto-closing P1 case (`audit.chain_broken`, `audit.chain_rewritten`, or `audit.anchor_invalid`) if any tamper is detected. `RetentionWorker` purges transient operational rows in bounded batches (removing child dispute attachments before expired parent disputes, documented behavior DEV-078) while never touching ledger, AML, or KYB tables.",
          "keyInvariants": [
            "`prev_hash` and `row_hash` are computed strictly by the audit database's BEFORE INSERT trigger under an advisory lock — never trusted from application memory.",
            "`audit_log` and `audit_chain_anchors` are append-only: PostgreSQL triggers reject `UPDATE`, `DELETE`, and `TRUNCATE`.",
            "Any broken link, rewritten row, or invalid anchor signature immediately raises a P1 case (`audit.chain_broken` / `audit.chain_rewritten` / `audit.anchor_invalid`).",
            "`RetentionWorker` NEVER deletes `journal_entries`, `journal_lines`, AML tables, or KYB records — and secrets or master keys never appear in logs."
          ],
          "guideRefs": [
            "b03-07",
            "b12-10",
            "b12-11"
          ],
          "academyRefs": [
            "m10",
            "l-m10-2",
            "l-m10-4",
            "lab-security-desk"
          ],
          "watchOutFor": [
            "Cluster-singleton audit shipping (DEV-092): `AuditShipperWorker` holds one PostgreSQL advisory lock across the cluster rather than per-node lease competition; the resulting hash chain is identical.",
            "Foreign-key safe retention (DEV-078): `RetentionWorker` explicitly deletes `dispute_attachments` before expired `disputes` and takes explicit config rather than reading env vars implicitly."
          ]
        },
        "checks": [
          {
            "id": "act12-s04-c1",
            "kind": "ROUTE",
            "label": "Exercise all 4 Audit Log filters and verify inline change chips & secret redaction",
            "detail": "Filter audit events by action, entity type, actor, and date range and confirm no secrets or raw keys appear.",
            "howTo": [
              "In the Admin Portal, open Security → Audit Logs (`{{adminFront}}/audit-logs`).",
              "Test all 4 filters individually and together: Action, Entity Type, Actor (email/user), and Date Range.",
              "Inspect the inline change chips on updated rows and verify they summarize modified fields cleanly without displaying passwords, tokens, ciphertext, or master keys."
            ],
            "expectedOutcome": "`GET /v1/admin/audit-logs` returns matching paginated events with concise change chips and zero leaked secrets."
          },
          {
            "id": "act12-s04-c2",
            "kind": "DIALOG",
            "label": "Inspect the Audit Detail diff modal, Copy Event JSON, and export XLSX",
            "detail": "Open an event's full before/after diff, copy its structured JSON payload, and download the Audit Log Excel workbook.",
            "howTo": [
              "Click any update event row on `{{adminFront}}/audit-logs` to open the Detail modal.",
              "Inspect the before/after diff viewer, then click Copy Event JSON and paste it into a scratch editor to confirm it is valid JSON.",
              "Close the modal, click Export XLSX, and verify a valid `.xlsx` workbook downloads cleanly."
            ],
            "expectedOutcome": "The diff modal shows exact field changes, Copy Event JSON puts valid JSON on the clipboard, and Export XLSX produces a complete workbook."
          },
          {
            "id": "act12-s04-c3",
            "kind": "WORKER",
            "label": "Verify 500ms audit shipping, SHA-256 hash chain, and append-only DB protection",
            "detail": "Confirm new events ship quickly with unbroken `prev_hash`/`row_hash` links and that PostgreSQL rejects `UPDATE`/`DELETE` on `audit_log`.",
            "howTo": [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the safe rolled-back `psql` block below. It auto-discovers `DATABASE_URL` and `AUDIT_DATABASE_URL` (plus TLS credentials if configured) from the running `pg-core-back*` systemd unit to prove PostgreSQL blocks direct `UPDATE` on `audit_log` AND to inspect the latest hash-chained rows.",
              "Confirm `audit_log` rejects tampering via its append-only trigger and that shipped rows have sequential sequence numbers with non-null SHA-256 hashes."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nDB_CRED=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=DATABASE_URL://p' | tail -n1)\nAUDIT_CRED=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=AUDIT_DATABASE_URL://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nDB_URL=$([ -n \"$DB_CRED\" ] && sudo cat \"$DB_CRED\" || sudo grep -h '^DATABASE_URL=' \"$ENV_FILE\" | cut -d= -f2- | head -n1)\nAUDIT_URL=$([ -n \"$AUDIT_CRED\" ] && sudo cat \"$AUDIT_CRED\" || sudo grep -h '^AUDIT_DATABASE_URL=' \"$ENV_FILE\" | cut -d= -f2- | head -n1)\nAUDIT_URL=\"${AUDIT_URL:-$DB_URL}\"\nDB_CA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-ca://p' | tail -n1)\nDB_CERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-cert://p' | tail -n1)\nDB_KEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-key://p' | tail -n1)\nsudo env ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} psql \"$DB_URL\" -v ON_ERROR_STOP=1 -c \"BEGIN; UPDATE audit_log SET action = 'TAMPERED' WHERE id = (SELECT id FROM audit_log LIMIT 1); ROLLBACK;\"\nsudo env ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} psql \"$AUDIT_URL\" -v ON_ERROR_STOP=1 -c \"SELECT id, action, created_at FROM audit_log ORDER BY created_at DESC LIMIT 5;\"",
            "expectedOutcome": "PostgreSQL aborts the `UPDATE` via its append-only trigger; `AuditShipperWorker` ships new events within ~500ms into the unbroken SHA-256 hash chain."
          },
          {
            "id": "act12-s04-c4",
            "kind": "WORKER",
            "label": "Verify daily Vault-signed chain anchors and tamper detection (P1 audit.chain_broken)",
            "detail": "Confirm `AuditChainAnchorWorker` verifies chain segments, writes signed anchors, and raises P1 `audit.chain_broken` on any tampered row.",
            "howTo": [
              "From your operator workstation / repo checkout, run the audit chain anchor test suite command below.",
              "Verify the output confirms incremental chain verification, Vault HMAC anchor signing, append-only protection on `audit_chain_anchors`, and P1 `audit.chain_broken` detection on simulated tamper."
            ],
            "command": "cd backend-rs && cargo test --workspace audit_chain",
            "expectedOutcome": "Healthy chains persist signed anchor rows (`AUDIT_CHAIN_ANCHORED`); simulated tampering immediately opens P1 `audit.chain_broken` and halts anchor advancement."
          },
          {
            "id": "act12-s04-c5",
            "kind": "WORKER",
            "label": "Verify RetentionWorker dry-run policy never touches ledger, AML, or KYB tables",
            "detail": "Confirm selective OD-4 retention purges only transient operational tables and strictly protects regulated financial and compliance records.",
            "howTo": [
              "From your operator workstation / repo checkout, run the retention worker test suite below (which exercises `RETENTION_DRY_RUN=true` and bounded batch purges).",
              "Verify the protected-table assertions confirm `journal_entries`, `journal_lines`, AML tables, and KYB records are never purged."
            ],
            "command": "cd backend-rs && cargo test --workspace retention",
            "expectedOutcome": "Only transient operational records are eligible for cleanup; ledger, AML, and KYB tables remain 100% untouched."
          },
          {
            "id": "act12-s04-c6",
            "kind": "PARITY",
            "label": "Verify cluster-singleton audit shipping (DEV-092) and FK-safe retention (DEV-078)",
            "detail": "Confirm the audit shipper singleton lock and dispute-attachment retention order pass cleanly on `core-rs`.",
            "howTo": [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the journald log filter command below to inspect `AuditShipperWorker`, `AuditChainAnchorWorker`, and `RetentionWorker` activity in `core-rs`.",
              "Confirm all three workers are running cleanly with zero lock or foreign-key errors, and open `{{adminFront}}/system/jobs-outbox` to verify their healthy telemetry badges."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager | grep -E \"AuditShipper|AuditChainAnchor|Retention\" | tail -n 25",
            "expectedOutcome": "All three audit/retention workers operate cleanly on `core-rs` with advisory-locked singleton shipping (DEV-092) and foreign-key-safe attachment pruning (DEV-078)."
          }
        ],
        "apis": [
          "GET /v1/admin/audit-logs",
          "GET /v1/admin/audit-logs/export",
          "GET /v1/admin/jobs"
        ],
        "workers": [
          "AuditShipperWorker",
          "AuditChainAnchorWorker",
          "RetentionWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-seed-synthetic-compact",
          "cli-verify-golden"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "Documented behaviors: `AuditShipperWorker` runs as a cluster singleton using a PostgreSQL advisory lock (DEV-092), and `RetentionWorker` explicitly deletes `dispute_attachments` before expired `disputes` to satisfy foreign-key constraints (DEV-078).",
          "deviationIds": [
            "DEV-078",
            "DEV-092"
          ]
        }
      }
    ]
  },
  {
    "id": "act-13",
    "number": 13,
    "title": "The Confidential AML Zone, Security Incidents & All 7 CBL Regulatory Filings",
    "subtitle": "Anti-tipping-off HTTP 403 isolation, AML Hold escrow, all 7 Central Bank of Libya baseline schemas (XML/XLSX/DOCX), SSRF-pinned filing adapters, and incident command postmortems",
    "chapterTag": "Act 13 · Confidential AML & CBL Filings",
    "storyPrologue": "With four-eyes governance and the hash-chained audit database proven to Central Bank inspectors, Act 13 enters the highest-security perimeter of Libya's National Payment Gateway: the Confidential Anti-Money Laundering (AML) Zone. Overnight watchlist screening flags a beneficial owner of a partner sub-merchant, while a 65,000.000 LYD single transfer triggers an AML Hold escrow and drafts a Large Transaction Report (LTR). Compliance Analyst Noura Al-Ghariani and MLRO Dr. Fathi Al-Sharif prove that Operations and Support are locked out with hard HTTP 403s (zero tipping-off), manage encrypted investigation dossiers, inspect all 7 Central Bank of Libya (CBL) baseline schemas, configure SSRF-pinned Filing Adapters, and run a security incident through mandatory postmortem.",
    "storyEpilogue": "Every confidential boundary holds with zero leakage to non-AML staff, AML Hold escrows stay segregated from merchant wallets until MLRO four-eyes release, all 7 CBL baseline schemas (goAML XML, CBL XLSX, Incident DOCX) compile and simulate natively, and automated regulatory reporting enforces Central Bank filing deadlines down to the Libyan business day. Beyond statutory filings, Finance, Risk, and Al-Noor Tech also need flexible custom reports without touching raw SQL — Act 14 puts the Dynamic Report Engine SDK to work.",
    "personas": [
      "Noura Al-Ghariani (Compliance Analyst — COMPLIANCE)",
      "Dr. Fathi Al-Sharif (MLRO — MLRO)",
      "Nadia Al-Werfalli (Operations Lead — negative HTTP 403 check)",
      "Support Agent (SUPPORT — negative HTTP 403 check)"
    ],
    "estimatedMinutes": 120,
    "steps": [
      {
        "id": "act13-s01",
        "actId": "act-13",
        "sceneTitle": "Scene 13.1 · Anti-Tipping-Off Boundary & AML Screenings",
        "title": "Confidentiality Boundary, Anti-Tipping-Off & AML Screenings",
        "narrative": "Before touching a single sanctions hit, you must prove the confidentiality wall works: Operations and Support staff must receive hard HTTP 403 Forbidden errors on every `/aml/*` and `/incidents` endpoint so they never learn an investigation exists (Libyan anti-tipping-off law). Then, signed in with Compliance authority, you will clear a false-positive hit, confirm a true sanctions match (watching it automatically suspend the merchant and open a confidential AML case without tipping off the merchant), and verify all 3 re-screening triggers.",
        "portal": "admin-front",
        "routePath": "/aml/screenings",
        "persona": "Noura Al-Ghariani (Compliance Analyst) + Operator/Support (403 Negative Check)",
        "requiredAuthorities": [
          "aml.read_confidential",
          "aml:read",
          "aml:write"
        ],
        "estimatedMinutes": 25,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings and that the deployed Admin Portal (`{{adminFront}}`) and Admin API (`{{adminApi}}`) are reachable.",
          "Sign in to the Admin Portal (`{{adminFront}}`) using a provisioned Compliance/AML account, and have a second non-AML staff account (Operator or Support role, created in `/users` if needed) to verify HTTP 403 blocking.",
          "Open your environment's mail inbox (`{{maildev}}` in non-production environments) so you can verify that a merchant suspension notice uses neutral wording and never mentions AML or sanctions.",
          "If `/aml/screenings` is empty, run Compact Synthetic Seeder (`cli-seed-synthetic-compact`) or Backfill Operator Cases (`cli-seed-case-showcase`) from Data Lab."
        ],
        "glossary": [
          {
            "term": "Anti-Tipping-Off Law",
            "meaning": "A strict AML/CFT legal rule making it a criminal offense to reveal to a customer, merchant, or unauthorized staff member that an AML investigation or Suspicious Transaction Report (STR) exists."
          },
          {
            "term": "AML Screening",
            "meaning": "Automated name and identity matching of merchants and their beneficial owners against international and local sanctions and PEP (Politically Exposed Person) watchlists."
          },
          {
            "term": "False Positive vs. True Match",
            "meaning": "A False Positive is an innocent name similarity cleared with a written reason; a True Match confirms a real sanctions hit, immediately suspending the merchant and opening a confidential AML case."
          },
          {
            "term": "Watchlist Fingerprint",
            "meaning": "A hash of the active sanctions dataset; whenever the list updates and the fingerprint changes, `PeriodicScreeningWorker` automatically sweeps all active merchants."
          },
          {
            "term": "Beneficial Owner (UBO)",
            "meaning": "Any real human individual who ultimately owns or controls a merchant company; editing a UBO immediately triggers a fresh `OWNER_CHANGE` screening."
          }
        ],
        "learning": {
          "whyItExists": "Tipping off a subject about a sanctions hit or FIU filing is a serious criminal offense. The backend therefore enforces a hard server-side confidentiality wall sealing `/aml/*` and `/incidents/*` away from Operations and Support staff, while automating scheduled, list-update, and ownership-change re-screening.",
          "underTheHood": "Every `/v1/admin/aml/*` and `/v1/admin/incidents/*` endpoint checks confidential AML/Compliance authorities in `core-rs` (never relying merely on hiding sidebar items). On `/aml/screenings`, disposing of any hit requires completing the AML Disposition Safeguard Checklist (`sg-aml-disposition`) and entering a written rationale: `FALSE_POSITIVE` closes the hit and leaves the merchant active, while `TRUE_MATCH` atomically suspends the merchant (`AML_CONFIRMED_MATCH`), opens a confidential AML case, and sends only generic compliance-review wording to the merchant. `PeriodicScreeningWorker` runs on 3 triggers: 24-hour `PERIODIC` sweeps, `LIST_UPDATE` sweeps when the watchlist fingerprint changes, and immediate `OWNER_CHANGE` screening when beneficial ownership is edited.",
          "keyInvariants": [
            "Operations (`OPERATOR`) and Support (`SUPPORT`) staff MUST receive HTTP 403 Forbidden on every `/v1/admin/aml/*` and `/v1/admin/incidents/*` endpoint — in both the UI and direct API calls.",
            "AML-confidential narratives, screening rationales, and STR existence MUST NEVER leak into merchant emails, Support screens, or general application logs.",
            "Marking a hit `TRUE_MATCH` atomically suspends the merchant (`AML_CONFIRMED_MATCH`) and creates a confidential AML case.",
            "`PeriodicScreeningWorker` handles all 3 triggers (`PERIODIC`, `LIST_UPDATE`, `OWNER_CHANGE`) without duplicate screenings on unchanged fingerprints."
          ],
          "guideRefs": [
            "b09-03",
            "b05-05",
            "b09-08"
          ],
          "academyRefs": [
            "m7",
            "l-m7-1",
            "l-m7-2",
            "l-m7-5",
            "lab-compliance-desk"
          ],
          "watchOutFor": [
            "Always check the merchant email (in `{{maildev}}` or the merchant's inbox) after a `TRUE_MATCH` suspension to confirm the wording says 'compliance review' and NEVER mentions AML, sanctions, or FIU."
          ]
        },
        "checks": [
          {
            "id": "act13-s01-c1",
            "kind": "INVARIANT",
            "label": "Prove Operations and Support roles get HTTP 403 on all AML & Incident endpoints",
            "detail": "Verify non-AML staff cannot view AML/Incident menus in the UI AND receive hard HTTP 403 responses on direct API requests.",
            "howTo": [
              "Sign in as an `OPERATOR` or `SUPPORT` staff user in a private window and verify AML and Incidents entries are hidden from the sidebar, and typing `{{adminFront}}/aml/screenings` is refused.",
              "Run the curl loop below using that Operator/Support user's bearer token (`$NON_AML_TOKEN`) to prove `core-rs` returns HTTP 403 on every confidential endpoint."
            ],
            "command": "for p in aml/screenings aml/cases aml/rules aml/reports aml/reporting-schemas incidents; do printf '%s -> ' \"$p\"; curl -ks -o /dev/null -w '%{http_code}\\n' \"{{adminApi}}/api/v1/admin/$p\" -H \"Authorization: Bearer $NON_AML_TOKEN\"; done",
            "expectedOutcome": "Every single endpoint prints `403` from `core-rs`, and the Admin Portal hides and blocks all AML/Incidents routes for Operator and Support users."
          },
          {
            "id": "act13-s01-c2",
            "kind": "ROUTE",
            "label": "Open AML Screenings as Compliance and inspect match scores & trigger types",
            "detail": "Confirm screening hits load with candidate details, watchlist names, match scores, and trigger badges.",
            "howTo": [
              "Signed in with your provisioned Compliance account, open Compliance → AML Screenings (`{{adminFront}}/aml/screenings`).",
              "Filter by Status and Match Score and open a hit to compare the merchant/owner details against the matched watchlist entry.",
              "Check the Trigger badge (`PERIODIC`, `LIST_UPDATE`, or `OWNER_CHANGE`)."
            ],
            "expectedOutcome": "`GET /v1/admin/aml/screenings` returns HTTP 200 and renders screening hits with watchlist names, similarity scores, and trigger types."
          },
          {
            "id": "act13-s01-c3",
            "kind": "UI_BUTTON",
            "label": "Clear a false-positive hit using the AML Disposition safeguard checklist",
            "detail": "Mark a benign name-similarity hit as `FALSE_POSITIVE` with a written rationale and verify the merchant stays active.",
            "howTo": [
              "Select a pending low-confidence screening hit on `{{adminFront}}/aml/screenings`.",
              "Click Dispose, select `FALSE_POSITIVE`, enter a specific distinguishing rationale (for example: 'Different date of birth and national ID number'), complete the AML Disposition Safeguard Checklist (`sg-aml-disposition`), and submit.",
              "Verify the hit moves to `FALSE_POSITIVE` and the merchant remains `ACTIVE`."
            ],
            "expectedOutcome": "`POST /v1/admin/aml/screenings/:id/disposition` updates the hit to `FALSE_POSITIVE`, keeps the merchant `ACTIVE`, and logs an immutable audit entry."
          },
          {
            "id": "act13-s01-c4",
            "kind": "UI_BUTTON",
            "label": "Confirm a TRUE_MATCH and verify atomic suspension, AML case & zero tipping-off",
            "detail": "Confirm a sanctions match on a test merchant and verify instant suspension, confidential case creation, and neutral merchant notice wording.",
            "howTo": [
              "Select a pending screening hit on a disposable test merchant, click Dispose, choose `TRUE_MATCH`, write the verification rationale, complete `sg-aml-disposition`, and confirm.",
              "Verify the merchant is immediately `SUSPENDED` with internal reason `AML_CONFIRMED_MATCH`.",
              "Open `{{adminFront}}/aml/cases` and confirm a confidential AML case was opened automatically.",
              "Check your environment's mail inbox (`{{maildev}}`) and confirm the email sent to the merchant uses generic account-review wording with zero mention of AML, sanctions, or screening."
            ],
            "expectedOutcome": "The merchant suspends atomically, a confidential AML case opens immediately, and zero tipping-off text appears in merchant communications."
          },
          {
            "id": "act13-s01-c5",
            "kind": "WORKER",
            "label": "Verify PeriodicScreeningWorker covers 24h PERIODIC, LIST_UPDATE & OWNER_CHANGE triggers",
            "detail": "Confirm automated re-screening fires for scheduled cadence, watchlist updates, and beneficial-owner edits without redundant runs.",
            "howTo": [
              "From your operator workstation / repo checkout, run the periodic screening worker test command below.",
              "Verify the test output confirms all 3 triggers (`PERIODIC`, `LIST_UPDATE`, and `OWNER_CHANGE`) create screening records with the exact trigger enum and skip redundant sweeps when the watchlist fingerprint has not changed."
            ],
            "command": "cd backend-rs && cargo test --workspace periodic_screening",
            "expectedOutcome": "All three trigger paths create screening rows with the exact trigger type and skip redundant runs when the watchlist fingerprint has not changed."
          },
          {
            "id": "act13-s01-c6",
            "kind": "PARITY",
            "label": "Verify AML 403 confidentiality boundary & screening contract on core-rs",
            "detail": "Confirm the complete AML screening test suite passes end-to-end on the Rust backend.",
            "howTo": [
              "From your operator workstation / repo checkout, run the AML screening test suite command below.",
              "Confirm every HTTP 403 confidentiality check, `AML_CONFIRMED_MATCH` auto-suspension assertion, and re-screening test passes cleanly."
            ],
            "command": "cd backend-rs && cargo test --workspace aml_screening",
            "expectedOutcome": "All 403 confidentiality checks, `AML_CONFIRMED_MATCH` auto-suspension flows, and re-screening triggers pass cleanly on `core-rs`."
          }
        ],
        "apis": [
          "GET /v1/admin/aml/screenings",
          "POST /v1/admin/aml/screenings/:id/disposition",
          "GET /v1/admin/aml/cases",
          "GET /v1/admin/incidents"
        ],
        "workers": [
          "PeriodicScreeningWorker"
        ],
        "transcripts": [],
        "safeguardCards": [
          "sg-aml-disposition"
        ],
        "dataActionIds": [
          "cli-seed-synthetic-compact",
          "cli-seed-case-showcase"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "AML confidentiality 403 enforcement, screening dispositions, automatic `AML_CONFIRMED_MATCH` suspension, and three-trigger periodic re-screening run natively on `core-rs`."
        }
      },
      {
        "id": "act13-s02",
        "actId": "act-13",
        "sceneTitle": "Scene 13.2 · AML Cases, AML_HOLD Escrow & AML Rules",
        "title": "AML Cases, AML_HOLD Escrow, Encrypted Evidence & AML Rules",
        "narrative": "A 65,000.000 LYD payment triggers a high-value AML rule and routes its funds into the segregated `AML_HOLD` escrow GL account instead of the merchant's spendable wallet. You will open the confidential case (proving even viewing a case writes an `AML_CASE_VIEWED` audit event), attach encrypted investigation evidence, propose a release resolution for the MLRO to approve under four-eyes governance, and configure AML monitoring rules and provisional reporting rules on `/aml/rules`.",
        "portal": "admin-front",
        "routePath": "/aml/cases",
        "persona": "Noura Al-Ghariani (Compliance Analyst — Maker) + Dr. Fathi Al-Sharif (MLRO — Checker)",
        "requiredAuthorities": [
          "aml.read_confidential",
          "aml:read",
          "aml:write"
        ],
        "estimatedMinutes": 30,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings and synthetic/showcase AML cases exist (`cli-seed-synthetic-compact` or `cli-seed-case-showcase` in Data Lab).",
          "Open Window A to `{{adminFront}}` signed in as a provisioned Compliance Maker account and Window B (private/incognito) signed in as an independent MLRO Checker account.",
          "Have a small test PDF ready on disk (for example `printf '%%PDF-1.4\n%% Confidential AML dossier\n' > /tmp/uat-aml-dossier.pdf`) to upload as encrypted case evidence."
        ],
        "glossary": [
          {
            "term": "AML Hold Escrow",
            "meaning": "A segregated General Ledger account (`AML_HOLD`) that holds funds from a flagged payment so the merchant cannot spend or withdraw them until the MLRO explicitly approves a Release."
          },
          {
            "term": "MLRO (Money Laundering Reporting Officer)",
            "meaning": "The senior compliance executive legally responsible for approving AML case resolutions, AML rule changes, and regulatory filings to the Financial Intelligence Unit."
          },
          {
            "term": "Confidential Read Audit (AML_CASE_VIEWED)",
            "meaning": "An automatic audit event recorded every single time any staff member opens an AML case, proving who viewed confidential investigation records and when."
          },
          {
            "term": "AML Monitoring Rule",
            "meaning": "An automated rule (covering single amount, cumulative window, structuring, risk tier, country, rail, or direct-settlement amount) that flags or holds suspicious payments."
          },
          {
            "term": "Provisional vs. Confirmed Reporting Rule",
            "meaning": "A provisional reporting rule can generate internal draft reports for review, but cannot submit live regulatory filings until promoted to Confirmed under four-eyes MLRO approval."
          }
        ],
        "learning": {
          "whyItExists": "When a captured payment triggers an AML hold, the money must stay quarantined away from the merchant wallet and never be released by one analyst acting alone. Even opening a confidential case must leave an immutable read-audit trail, and any change to AML detection thresholds requires four-eyes MLRO approval.",
          "underTheHood": "Opening `GET /v1/admin/aml/cases/:id` writes an `AML_CASE_VIEWED` audit row without leaking case text into general logs. Evidence uploaded via `POST /v1/admin/aml/cases/:id/evidence` is encrypted in plane-scoped object storage with an AML retention lock. Held captures credit `AML_HOLD` instead of `MERCHANT_WALLET`; an analyst proposes a resolution (`HOLD`, `RELEASE`, `REJECT`, or `ESCALATE`) with `sg-aml-propose-resolution` (returning HTTP 202 `AML_CASE`), and only after an independent MLRO approves does the ledger move funds (`AML_HOLD → MERCHANT_WALLET` on Release, or void on Reject). On `/aml/rules`, the parameter editor supports all 7 rule types (`SINGLE_AMOUNT`, `CUMULATIVE_WINDOW`, `STRUCTURING`, `RISK_TIER`, `COUNTERPARTY_COUNTRY`, `RAIL`, `MERCHANT_DIRECT_AMOUNT`) gated by `sg-aml-rule-change` (202 `AML_RULE`), and the Reporting Rules tab lets Compliance propose promoting provisional rules via 202 `REPORTING_RULE`.",
          "keyInvariants": [
            "Every read of `GET /v1/admin/aml/cases/:id` MUST record an `AML_CASE_VIEWED` audit event.",
            "AML-held funds remain strictly in `AML_HOLD` escrow and NEVER credit `MERCHANT_WALLET` until an independent MLRO approves `RELEASE`.",
            "`AML_CASE`, `AML_RULE`, and `REPORTING_RULE` approvals all execute natively with maker ≠ checker and MLRO role enforcement.",
            "A `PROVISIONAL` reporting rule can draft reports for review but CANNOT file live regulatory submissions until promoted to `CONFIRMED`."
          ],
          "guideRefs": [
            "b09-05",
            "b09-06",
            "b09-04",
            "b09-08"
          ],
          "academyRefs": [
            "m7",
            "l-m7-3",
            "l-m7-4",
            "lab-compliance-desk"
          ],
          "watchOutFor": [
            "AML rule parameter inputs enforce exact 4-decimal money strings, integer counts, and uppercase ISO country/rail codes.",
            "Remember that an analyst cannot approve their own AML case resolution or rule change — switch to your independent Checker/MLRO window to approve."
          ]
        },
        "checks": [
          {
            "id": "act13-s02-c1",
            "kind": "API",
            "label": "Open an AML case and prove an AML_CASE_VIEWED audit event is recorded",
            "detail": "Confirm every confidential case read leaves an immutable audit trail without leaking case narrative into plain logs.",
            "howTo": [
              "In Window A (`{{adminFront}}/aml/cases`), click any open AML case to view its details (triggering `GET /v1/admin/aml/cases/:id`).",
              "Note the case ID, then open `{{adminFront}}/audit-logs` and filter by Action = `AML_CASE_VIEWED`.",
              "Verify a fresh `AML_CASE_VIEWED` row appears with your actor email and the exact case ID, and zero confidential investigation text is dumped into plain application logs."
            ],
            "expectedOutcome": "Opening the case succeeds for Compliance/MLRO and immediately records an `AML_CASE_VIEWED` audit event."
          },
          {
            "id": "act13-s02-c2",
            "kind": "UI_BUTTON",
            "label": "Upload and download encrypted AML case evidence from the plane-scoped vault",
            "detail": "Attach a PDF dossier to the AML case, wait for antivirus `ACTIVE` status, and confirm authorized AML roles can download it decrypted.",
            "howTo": [
              "Create a small test dossier PDF using the command below if you do not have one yet.",
              "Inside the AML case detail view on `{{adminFront}}/aml/cases`, upload `/tmp/uat-aml-dossier.pdf` in the Evidence section.",
              "Wait for antivirus status to reach `ACTIVE`, then click Download and verify the downloaded PDF matches your uploaded file."
            ],
            "command": "printf '%%PDF-1.4\n%% Confidential AML investigation dossier\n' > /tmp/uat-aml-dossier.pdf",
            "expectedOutcome": "The dossier is encrypted at rest with an AML retention lock and downloads decrypted cleanly for authorized AML staff."
          },
          {
            "id": "act13-s02-c3",
            "kind": "INVARIANT",
            "label": "Verify AML_HOLD escrow keeps funds out of Merchant Wallet until MLRO approves RELEASE",
            "detail": "Confirm held payment funds sit strictly in `AML_HOLD`, propose a resolution, and verify `MERCHANT_WALLET` is credited only after MLRO approval.",
            "howTo": [
              "Open an AML case tied to a held payment and inspect its linked journal entry in `/finance/journal-entries` to confirm funds credited `AML_HOLD` (0.000 LYD credited to `MERCHANT_WALLET`).",
              "In Window A (Maker), click Propose Resolution, verify all four options (`HOLD`, `RELEASE`, `REJECT`, `ESCALATE`) are present, select `RELEASE` with a written rationale, complete `sg-aml-propose-resolution`, and submit (HTTP 202 `AML_CASE`).",
              "Confirm `MERCHANT_WALLET` STILL has not received the funds yet.",
              "Switch to Window B (independent Checker/MLRO), open `{{adminFront}}/approvals`, approve the `AML_CASE` request, and then confirm a balanced release entry moves the funds from `AML_HOLD` to `MERCHANT_WALLET`."
            ],
            "expectedOutcome": "Merchant Wallet receives 0.000 LYD while the hold is open; after MLRO four-eyes approval of `RELEASE`, balanced ledger lines move the exact amount from `AML_HOLD` into `MERCHANT_WALLET`."
          },
          {
            "id": "act13-s02-c4",
            "kind": "DIALOG",
            "label": "Exercise all 7 AML rule types on /aml/rules and propose a rule change",
            "detail": "Verify parameter validation across all 7 AML monitoring rule types and submit a governed rule proposal.",
            "howTo": [
              "Navigate to Compliance → AML Rules (`{{adminFront}}/aml/rules`) and click New Rule (or Edit Rule).",
              "Cycle the Rule Type selector through all 7 types: `SINGLE_AMOUNT`, `CUMULATIVE_WINDOW`, `STRUCTURING`, `RISK_TIER`, `COUNTERPARTY_COUNTRY`, `RAIL`, and `MERCHANT_DIRECT_AMOUNT`, confirming tailored validated inputs appear for each.",
              "Configure a valid `SINGLE_AMOUNT` rule (for example threshold `50000.000 LYD`), complete the AML Rule Change Safeguard Checklist (`sg-aml-rule-change`), and submit."
            ],
            "expectedOutcome": "All 7 rule types validate decimal/integer/code inputs cleanly, and submitting returns HTTP 202 with a pending `AML_RULE` approval request."
          },
          {
            "id": "act13-s02-c5",
            "kind": "UI_BUTTON",
            "label": "Propose promoting a provisional reporting rule to Confirmed",
            "detail": "Switch to the Reporting Rules tab and confirm promoting a provisional rule queues four-eyes MLRO approval.",
            "howTo": [
              "On `{{adminFront}}/aml/rules`, click the Reporting Rules tab.",
              "Find a reporting rule marked `PROVISIONAL` and click Promote to Confirmed.",
              "Confirm the action creates a pending `REPORTING_RULE` approval rather than immediately activating live filing."
            ],
            "expectedOutcome": "`POST /v1/admin/aml/reporting-rules/:id/promote` returns HTTP 202 with a pending `REPORTING_RULE` approval for the MLRO."
          },
          {
            "id": "act13-s02-c6",
            "kind": "PARITY",
            "label": "Approve AML_CASE, AML_RULE, and REPORTING_RULE natively on core-rs",
            "detail": "Approve your pending AML rule and reporting-rule proposals as the independent Checker/MLRO and verify atomic activation.",
            "howTo": [
              "Switch to Window B (independent Checker/MLRO) and open `{{adminFront}}/approvals`.",
              "Approve the pending `AML_RULE` and `REPORTING_RULE` requests you just created.",
              "Return to `{{adminFront}}/aml/rules` and confirm both rules are now active/confirmed with audit entries in `/audit-logs`."
            ],
            "expectedOutcome": "`AML_CASE`, `AML_RULE`, and `REPORTING_RULE` all execute atomically on `core-rs` with full audit records and zero partial state."
          }
        ],
        "apis": [
          "GET /v1/admin/aml/cases",
          "GET /v1/admin/aml/cases/:id",
          "POST /v1/admin/aml/cases/:id/evidence",
          "POST /v1/admin/aml/cases/:id/propose-resolution",
          "GET /v1/admin/aml/rules",
          "POST /v1/admin/aml/rules",
          "POST /v1/admin/aml/reporting-rules/:id/promote"
        ],
        "workers": [
          "DeadlineWorker"
        ],
        "transcripts": [],
        "safeguardCards": [
          "sg-aml-propose-resolution",
          "sg-aml-rule-change"
        ],
        "dataActionIds": [
          "cli-seed-synthetic-compact",
          "cli-seed-case-showcase"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "AML cases, `AML_CASE_VIEWED` read auditing, encrypted evidence storage, `AML_HOLD` escrow accounting, and native `AML_CASE`, `AML_RULE`, and `REPORTING_RULE` approvals all run on `core-rs`."
        }
      },
      {
        "id": "act13-s03",
        "actId": "act-13",
        "sceneTitle": "Scene 13.3 · CBL Regulatory Reporting Studio (All 7 Baselines)",
        "title": "CBL Regulatory Reporting Studio — All 7 Baseline Schemas (XML/XLSX/DOCX)",
        "narrative": "MLRO Dr. Fathi opens the Regulatory Reporting Studio to inspect all 7 provisional Central Bank of Libya (CBL) and Libyan Financial Intelligence Unit (goAML) baseline schemas: STR XML, LTR XML, LTR XLSX, Monthly PSP XLSX, Quarterly AML XLSX, Annual AML XLSX, and Incident Narrative DOCX. You will walk through all 5 Studio Drawer tabs, compile and validate an XSD schema, analyze an XLSX template workbook, simulate a DOCX incident report, and test four-eyes schema promotion and rule bindings.",
        "portal": "admin-front",
        "routePath": "/aml/reporting-studio",
        "persona": "Dr. Fathi Al-Sharif (MLRO) + Noura Al-Ghariani (Compliance Analyst)",
        "requiredAuthorities": [
          "aml.read_confidential",
          "aml:read",
          "aml:write"
        ],
        "estimatedMinutes": 30,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings and that baseline regulatory schemas were installed during deployment (if the 7 baseline schemas are missing, an operator can run the deployed `core-rs` binary's `seed base` subcommand on `{{serverHost}}`).",
          "Sign in to the Admin Portal (`{{adminFront}}`) as a provisioned Compliance/MLRO Maker account in Window A and an independent MLRO Checker account in Window B."
        ],
        "glossary": [
          {
            "term": "Central Bank of Libya (CBL)",
            "meaning": "Libya's national banking regulator overseeing payment service providers (PSPs), periodic operational returns (PSP-M, AML-Q, AML-A), and major incident notifications."
          },
          {
            "term": "goAML (Libyan FIU)",
            "meaning": "The UNODC-standard XML/XLSX reporting platform used by Financial Intelligence Units to receive Suspicious Transaction Reports (STR) and Large Transaction Reports (LTR)."
          },
          {
            "term": "Provisional Schema",
            "meaning": "A seeded starter regulatory contract marked `PROVISIONAL`; it can be edited, cloned, and simulated safely, but live filing is blocked until the organization verifies it against official regulator specs and promotes it to `CONFIRMED`."
          },
          {
            "term": "XSD Compilation",
            "meaning": "Parsing an XML Schema Definition (`.xsd`) into a structured tree so the studio can map gateway fields to exact regulator XML tags and reject invalid XML before submission."
          },
          {
            "term": "Code-List Translation",
            "meaning": "Mapping internal gateway values (such as rail codes or merchant categories) into the exact regulator-mandated codes required inside XML or Excel columns."
          }
        ],
        "learning": {
          "whyItExists": "Regulators periodically update their goAML XSD definitions and Excel return templates. Managing versioned XML, XLSX, and DOCX schemas inside Reporting Studio — with simulation, code-list mapping, and four-eyes promotion — lets Compliance adapt to regulator changes without waiting for a code deploy while making accidental filing of draft templates impossible.",
          "underTheHood": "Base seeding installs 7 `PROVISIONAL` baseline schemas: `cbl-goaml-str-v1` (XML), `cbl-goaml-ltr-v1` (XML), `cbl-goaml-ltr-xlsx-v1` (XLSX), `cbl-psp-m-v1` (XLSX), `cbl-aml-q-v1` (XLSX), `cbl-aml-a-v1` (XLSX), and `cbl-incident-docx-v1` (DOCX). Each schema's Studio Drawer exposes 5 tabs: Overview (status, clone-as-new-version, promote via 202 `REGULATORY_REPORT_SCHEMA`), Definition (XSD/XLSX/DOCX editor and upload/download), Structure (compiled AST, XML element mapper, code-list translator, XLSX column mapper), Simulate (sample context and dry-run output preview), and Bindings (default and per-rule schema bindings via 202 `REPORTING_RULE_SCHEMA_BINDING`). All schema compilation, template analysis, simulation, and DOCX authoring run natively in `core-rs`.",
          "keyInvariants": [
            "All 7 seeded baseline schemas start as `PROVISIONAL` and CANNOT be used for live filing (`REPORT_SCHEMA_NOT_CONFIRMED`) until promoted under four-eyes approval.",
            "Draft edits enforce optimistic revision locking (HTTP 409 on stale revision); promoted versions are immutable and must be cloned to create a new version.",
            "Malformed XSD or template definitions fail cleanly with a typed 4xx validation error without corrupting saved schema state."
          ],
          "guideRefs": [
            "b09-07",
            "b09-08"
          ],
          "academyRefs": [
            "m7",
            "l-m7-4"
          ],
          "watchOutFor": [
            "Because no official external FIU XSD or CBL Excel template is committed in this repository, the 7 baselines intentionally start as `PROVISIONAL`.",
            "Promoted schemas cannot be edited in place — always click Clone as New Version to make changes."
          ]
        },
        "checks": [
          {
            "id": "act13-s03-c1",
            "kind": "ROUTE",
            "label": "Confirm all 7 CBL & goAML baseline schemas load in Reporting Studio",
            "detail": "Verify every seeded XML, XLSX, and DOCX baseline contract appears with its format badge and `PROVISIONAL` status.",
            "howTo": [
              "In the Admin Portal, open Compliance → Reporting Studio (`{{adminFront}}/aml/reporting-studio`).",
              "Verify all 7 baseline schemas are listed: `cbl-goaml-str-v1` (XML), `cbl-goaml-ltr-v1` (XML), `cbl-goaml-ltr-xlsx-v1` (XLSX), `cbl-psp-m-v1` (XLSX), `cbl-aml-q-v1` (XLSX), `cbl-aml-a-v1` (XLSX), and `cbl-incident-docx-v1` (DOCX).",
              "Confirm each displays a format badge (`XML`, `XLSX`, or `DOCX`), version number, and `PROVISIONAL` badge."
            ],
            "expectedOutcome": "All 7 CBL/goAML baseline schemas render cleanly with accurate format, version, and `PROVISIONAL` status badges."
          },
          {
            "id": "act13-s03-c2",
            "kind": "DIALOG",
            "label": "Walk through all 5 Studio Drawer tabs on cbl-goaml-str-v1",
            "detail": "Inspect Overview, Definition, Structure, Simulate, and Bindings to verify the full schema authoring workspace loads without errors.",
            "howTo": [
              "Click `cbl-goaml-str-v1` to open the Studio Drawer.",
              "Click through each of the 5 tabs in order: Overview (lifecycle metadata), Definition (XSD source), Structure (XML element mapper and code-list translator), Simulate (sample context & preview), and Bindings (default & per-rule bindings).",
              "Verify browser DevTools shows zero console errors across all 5 tabs."
            ],
            "expectedOutcome": "All 5 tabs render cleanly, showing the compiled XML structure, code lists, sample simulation context, and active bindings."
          },
          {
            "id": "act13-s03-c3",
            "kind": "API",
            "label": "Clone an XML schema draft and run native XSD compile & validation",
            "detail": "Test compiling a valid XSD draft into a structured tree and verify malformed XML/XSD fails cleanly with a typed 4xx error.",
            "howTo": [
              "In the Overview tab of `cbl-goaml-str-v1`, click Clone as New Version to create an editable draft.",
              "Switch to the Definition tab and click Compile / Validate to verify the valid XSD compiles into a clean element tree.",
              "Temporarily introduce a syntax typo (for example an unclosed XML tag), click Validate, and confirm `core-rs` returns a clear 4xx validation error without corrupting the saved schema; revert the typo afterward."
            ],
            "expectedOutcome": "Valid XSD compiles cleanly into the element AST; malformed definitions fail with a descriptive 4xx error and leave stored data intact."
          },
          {
            "id": "act13-s03-c4",
            "kind": "DIALOG",
            "label": "Analyze an XLSX workbook template and verify column mappings",
            "detail": "Inspect an Excel baseline schema (`cbl-psp-m-v1` or `cbl-goaml-ltr-xlsx-v1`), analyze a template workbook, and preview mapped columns.",
            "howTo": [
              "Open `cbl-psp-m-v1` (or `cbl-goaml-ltr-xlsx-v1`) in the Studio Drawer.",
              "Clone it as a draft if needed, then on the Definition/Structure tabs upload or re-analyze the XLSX template workbook.",
              "Inspect the Structure tab to verify sheet names and column mappings, then run Simulate to preview the generated workbook summary."
            ],
            "expectedOutcome": "`core-rs` analyzes the XLSX template natively, displays detected sheets and column mappings, and previews output cleanly."
          },
          {
            "id": "act13-s03-c5",
            "kind": "TRANSCRIPT",
            "label": "Verify the cbl-incident-docx-v1 Word narrative schema structure & simulation",
            "detail": "Inspect the CBL Incident DOCX baseline's required narrative sections and run a sample simulation preview.",
            "howTo": [
              "Open `cbl-incident-docx-v1` on `{{adminFront}}/aml/reporting-studio`.",
              "In the Structure tab, inspect the required incident narrative sections and tables.",
              "Switch to the Simulate tab, load the derived sample context, and run Simulate to verify the preview renders cleanly."
            ],
            "expectedOutcome": "The native DOCX authoring and sample-context simulation endpoints return the expected narrative sections and preview without errors."
          },
          {
            "id": "act13-s03-c6",
            "kind": "UI_BUTTON",
            "label": "Verify four-eyes governance on rule-to-schema bindings and schema promotion",
            "detail": "Propose a rule binding and a schema promotion with safeguard confirmation, then approve them as an independent Checker.",
            "howTo": [
              "In Window A (Maker), open the Bindings tab on a schema and propose a rule-to-schema binding (returns HTTP 202 `REPORTING_RULE_SCHEMA_BINDING`).",
              "On the Overview tab of a draft/provisional schema, click Promote to Confirmed, complete the Regulatory Report Safeguard Checklist (`sg-aml-report`), and submit (returns HTTP 202 `REGULATORY_REPORT_SCHEMA`).",
              "Switch to Window B (independent Checker) at `{{adminFront}}/approvals` and approve both requests to confirm they execute cleanly."
            ],
            "expectedOutcome": "Both binding updates and schema promotions queue HTTP 202 approvals instead of mutating live schemas directly, and execute cleanly when approved by a second admin."
          }
        ],
        "apis": [
          "GET /v1/admin/aml/reporting-schemas",
          "GET /v1/admin/aml/reporting-schemas/:id",
          "POST /v1/admin/aml/reporting-schemas/:id/clone",
          "POST /v1/admin/aml/reporting-schemas/:id/compile",
          "POST /v1/admin/aml/reporting-schemas/:id/validate",
          "POST /v1/admin/aml/reporting-schemas/:id/simulate",
          "POST /v1/admin/aml/reporting-schemas/:id/template",
          "GET /v1/admin/aml/reporting-schemas/context-catalog",
          "POST /v1/admin/aml/reporting-schemas/:id/promote"
        ],
        "workers": [],
        "transcripts": [
          "cbl-goaml-str-v1",
          "cbl-goaml-ltr-v1",
          "cbl-goaml-ltr-xlsx-v1",
          "cbl-psp-m-v1",
          "cbl-aml-q-v1",
          "cbl-aml-a-v1",
          "cbl-incident-docx-v1"
        ],
        "safeguardCards": [
          "sg-aml-report"
        ],
        "dataActionIds": [
          "cli-seed-synthetic-compact",
          "cli-verify-route-inventory"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Baseline schema registry, XSD compile/validate/simulate, XLSX template analysis, sample-context derivation, DOCX authoring, and schema/binding approvals all run natively on `core-rs`."
        }
      },
      {
        "id": "act13-s04",
        "actId": "act-13",
        "sceneTitle": "Scene 13.4 · Regulatory Filing, Adapters & Incident Command",
        "title": "Regulatory Reports Filing, External Adapters & Incident Command",
        "narrative": "To close out the entire UAT story, you will take a regulatory report from narrative editing through on-demand encrypted XML/XLSX/DOCX generation, prove stale-output and provisional-schema safety blocks, configure an SSRF-pinned HTTPS Filing Adapter with a write-only encrypted secret, submit and acknowledge an approved filing, run a High-severity security incident through all 6 Incident Command tabs (including mandatory Postmortem before close), and verify automated LTR (>= 50,000.000 LYD) and periodic CBL report drafting.",
        "portal": "admin-front",
        "routePath": "/aml/reports",
        "persona": "Noura Al-Ghariani (Compliance Analyst) + Dr. Fathi Al-Sharif (MLRO)",
        "requiredAuthorities": [
          "aml.read_confidential",
          "aml:read",
          "aml:write"
        ],
        "estimatedMinutes": 35,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings and synthetic/showcase data is seeded (`cli-seed-synthetic-compact` / `cli-seed-case-showcase`) so draft reports and incidents exist.",
          "Open Window A to `{{adminFront}}` signed in as a provisioned Compliance Maker account and Window B (private/incognito) signed in as an independent MLRO Checker account.",
          "If you promoted a schema to `CONFIRMED` in Scene 13.3, keep its name handy so you can verify both provisional-schema refusal and confirmed-schema filing."
        ],
        "glossary": [
          {
            "term": "STR & LTR",
            "meaning": "Suspicious Transaction Report (filed when activity looks suspicious) and Large Transaction Report (automatically drafted when a single payment reaches or exceeds 50,000.000 LYD)."
          },
          {
            "term": "Stale Output Invalidation",
            "meaning": "A safeguard that automatically marks a previously generated XML/XLSX/DOCX file as `STALE` whenever someone edits the report narrative, forcing fresh regeneration before filing."
          },
          {
            "term": "SSRF IP Pinning",
            "meaning": "Server-Side Request Forgery protection that resolves an external Filing Adapter's URL and blocks loopback (`127.0.0.1`), private network (`10.x`, `192.168.x`), and cloud metadata (`169.254.169.254`) addresses."
          },
          {
            "term": "Write-Only Encrypted Secret",
            "meaning": "An adapter API key or auth token that is encrypted immediately upon save and NEVER returned in any subsequent `GET` API response or screen."
          },
          {
            "term": "Mandatory Incident Postmortem",
            "meaning": "A rule enforced by the backend preventing any HIGH, CRITICAL, or security-flagged incident from being closed until its Postmortem tab is completed."
          }
        ],
        "learning": {
          "whyItExists": "Catching suspicious activity or a major payment outage is legally unfinished until a hash-verified report is approved by the MLRO, delivered over a safe authenticated channel (or recorded manual portal submission), logged with a regulator receipt, and — for severe security incidents — closed with a full root-cause postmortem.",
          "underTheHood": "On `/aml/reports`, editing a draft's narrative recomputes its payload SHA-256 and marks any prior generated file `STALE`. Calling `POST /v1/admin/aml/reports/:id/generate-output` renders XML, XLSX, or DOCX encrypted at rest on `core-rs`, and downloads verify the SHA-256 integrity hash. Filing refuses missing, stale, invalid, or `PROVISIONAL`-schema outputs. `/filing-adapters` manages `MANUAL` (default) and SSRF-pinned `HTTPS` adapters whose auth secrets are write-only encrypted and whose changes require 202 `FILING_ADAPTER` approval. `/incidents` provides 6 drawer tabs (Overview, Timeline, Responders, Actions, Communications, and mandatory Postmortem for High/Critical/security incidents) plus `POST /v1/admin/incidents/:id/report` to draft a CBL incident report. `RegulatoryReportWorker` automatically drafts monthly PSP-M, quarterly AML-Q, annual AML-A, and `>= 50,000.000 LYD` LTR reports, while `DeadlineWorker` enforces AML case SLAs and the 3-business-day regulatory filing SLA.",
          "keyInvariants": [
            "Editing a report narrative after generating output marks the output `STALE`; filing refuses stale, missing, invalid, or `PROVISIONAL`-schema outputs.",
            "HTTPS Filing Adapters enforce SSRF IP pinning (blocking loopback/private/metadata IPs) and store auth secrets write-only encrypted (never echoed back).",
            "High-severity, Critical, and security incidents CANNOT close without a completed Postmortem.",
            "`RegulatoryReportWorker` auto-drafts LTRs at `>= 50,000.000 LYD` plus scheduled PSP-M, AML-Q, and AML-A reports without duplicating periods."
          ],
          "guideRefs": [
            "b09-07",
            "b09-08"
          ],
          "academyRefs": [
            "m7",
            "l-m7-4",
            "l-m7-5",
            "m9",
            "l-m9-1",
            "lab-runbook-drill"
          ],
          "watchOutFor": [
            "Always test SSRF rejection against both `http://127.0.0.1` and `http://169.254.169.254` on `/filing-adapters`.",
            "Even though schema and report approvals execute natively, a `PROVISIONAL` schema will still be blocked from live filing until promoted to `CONFIRMED`."
          ]
        },
        "checks": [
          {
            "id": "act13-s04-c1",
            "kind": "DIALOG",
            "label": "Edit a draft regulatory report narrative and generate encrypted output on demand",
            "detail": "Confirm editing narrative text marks prior outputs `STALE` and clicking Generate Output produces a fresh SHA-256-sealed XML/XLSX/DOCX file.",
            "howTo": [
              "In Window A (`{{adminFront}}/aml/reports`), open a draft STR, LTR, or PSP-M report.",
              "Edit the narrative summary and save — if an older generated output existed, verify its status flips to `STALE`.",
              "Click Generate Output (calling `POST /v1/admin/aml/reports/:id/generate-output`) and wait for the fresh encrypted output with its new SHA-256 fingerprint to appear."
            ],
            "expectedOutcome": "`core-rs` invalidates stale outputs on narrative edits and generates a fresh encrypted XML/XLSX/DOCX output with a new SHA-256 checksum."
          },
          {
            "id": "act13-s04-c2",
            "kind": "UI_BUTTON",
            "label": "Download hash-verified output, verify PROVISIONAL refusal & request MLRO approval",
            "detail": "Download the generated file, prove a `PROVISIONAL`-schema report cannot be filed, and queue approval for a `CONFIRMED`-schema report.",
            "howTo": [
              "Click Download on the newly generated output and confirm the XML, XLSX, or DOCX file opens cleanly.",
              "On a report linked to a `PROVISIONAL` schema, attempt to request filing/submit and verify the backend refuses with `REPORT_SCHEMA_NOT_CONFIRMED`.",
              "On a report linked to a `CONFIRMED` schema (promoted in Scene 13.3), click Request Approval, complete the Regulatory Report Safeguard Checklist (`sg-aml-report`), and submit (HTTP 202 `REGULATORY_REPORT`).",
              "Switch to Window B (independent Checker/MLRO) at `{{adminFront}}/approvals` and approve the `REGULATORY_REPORT` request."
            ],
            "expectedOutcome": "Download streams decrypted output verified against its SHA-256; provisional schemas fail with `REPORT_SCHEMA_NOT_CONFIRMED`; confirmed reports queue 202 approval and transition to `APPROVED` once checked."
          },
          {
            "id": "act13-s04-c3",
            "kind": "ROUTE",
            "label": "Configure Filing Adapters and prove SSRF blocking & write-only secret storage",
            "detail": "Inspect the default Manual adapter, prove private/metadata URLs are blocked by SSRF pinning, and verify auth secrets are never echoed on GET.",
            "howTo": [
              "Navigate to Compliance → Filing Adapters (`{{adminFront}}/filing-adapters`) and confirm the default `MANUAL` adapter is present.",
              "Click New Adapter, choose HTTPS, and first try saving `https://127.0.0.1:8443/submit` and `http://169.254.169.254/latest/meta-data/` — confirm both are blocked by SSRF validation.",
              "Now enter a valid public HTTPS endpoint (for example `https://fiu-sandbox.example.ly/api/v1/filings`) and an auth secret (for example `uat-secret-token-999`), and submit (queues 202 `FILING_ADAPTER` approval).",
              "Inspect the `GET /v1/admin/filing-adapters` response in DevTools Network tab to confirm `uat-secret-token-999` is NEVER returned."
            ],
            "expectedOutcome": "Loopback/private/link-local URLs are rejected by SSRF pinning, secrets are stored write-only encrypted (masked/omitted on read), and adapter activation queues HTTP 202 `FILING_ADAPTER` approval."
          },
          {
            "id": "act13-s04-c4",
            "kind": "UI_BUTTON",
            "label": "Submit an approved report and record regulator acknowledgement",
            "detail": "Take an `APPROVED` report through Submit and Acknowledge with safeguard confirmation and receipt reference tracking.",
            "howTo": [
              "Return to `{{adminFront}}/aml/reports` and open your `APPROVED` report.",
              "Complete `sg-aml-report`, select the `MANUAL` adapter (or an approved adapter), and click Submit.",
              "Confirm status transitions to `SUBMITTED`, then click Record Acknowledgement and enter a regulator receipt reference (for example `CBL-FIU-ACK-2026-0042`).",
              "Verify status advances to `ACKNOWLEDGED` and check `/audit-logs` for the immutable filing trail."
            ],
            "expectedOutcome": "The report transitions cleanly `APPROVED → SUBMITTED → ACKNOWLEDGED` with receipt metadata and full audit history."
          },
          {
            "id": "act13-s04-c5",
            "kind": "DIALOG",
            "label": "Run a High/Security Incident through all 6 tabs, mandatory Postmortem & CBL report draft",
            "detail": "Verify Incident Command blocks closing a High/Security incident without a Postmortem and drafts a CBL Incident report linked to `cbl-incident-docx-v1`.",
            "howTo": [
              "Navigate to Compliance/Security → Incidents (`{{adminFront}}/incidents`) and open (or create) a `HIGH` severity security incident.",
              "Try closing the incident BEFORE filling out the Postmortem tab and confirm the backend blocks closure.",
              "Fill in all 6 drawer tabs: Overview, Timeline, Responders, Actions, Communications, and Postmortem (root cause, impact, remediation).",
              "Click Generate Regulatory Report (calling `POST /v1/admin/incidents/:id/report`), then confirm a new CBL `INC` draft linked to `cbl-incident-docx-v1` appears on `/aml/reports`, and verify closing the incident now succeeds."
            ],
            "expectedOutcome": "All 6 tabs persist cleanly, High/Security incidents require a completed Postmortem before closing, and Generate Regulatory Report creates a CBL `INC` draft linked to `cbl-incident-docx-v1`."
          },
          {
            "id": "act13-s04-c6",
            "kind": "WORKER",
            "label": "Verify automated PSP-M/AML-Q/AML-A/LTR (>= 50k LYD) drafting & 3-day filing SLAs",
            "detail": "Confirm `RegulatoryReportWorker` drafts periodic and high-value LTR reports without duplicates and `DeadlineWorker` enforces 3-business-day filing deadlines.",
            "howTo": [
              "From your operator workstation / repo checkout, run the regulatory worker test suite command below to verify automatic drafting of PSP-M, AML-Q, AML-A, and `>= 50,000.000 LYD` LTR reports plus `DeadlineWorker` AML case and 3-business-day filing SLAs.",
              "Optionally check `/aml/reports` for auto-drafted periodic or LTR rows from seeded synthetic data."
            ],
            "command": "cd backend-rs && cargo test --workspace regulatory_report",
            "expectedOutcome": "`RegulatoryReportWorker` auto-drafts all four report types without duplicates, and `DeadlineWorker` enforces AML case SLAs and 3-business-day filing reminders/escalations across Libyan business days."
          },
          {
            "id": "act13-s04-c7",
            "kind": "PARITY",
            "label": "Verify complete native regulatory filing, incident & adapter contract on core-rs",
            "detail": "Confirm on-demand output generation, worker baseline rendering, Incident Command, and filing approvals all pass end-to-end.",
            "howTo": [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the deployed `core-rs` binary's `routes check` command below to verify route-policy compliance.",
              "From your operator workstation / repo checkout, run `cd backend-rs && cargo test -p pg-compliance` and verify all tests pass for on-demand output generation, worker baseline rendering, Incident Command, Filing Adapters, and approvals."
            ],
            "command": "# 1. On the deployed server (ssh <user>@{{serverHost}}):\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCORE_BIN=$(systemctl cat \"$UNIT\" | sed -n 's/^ExecStart=//p' | tail -n1 | awk '{print $1}')\nsudo \"$CORE_BIN\" routes check\n\n# 2. From your operator workstation / repo checkout:\ncd backend-rs && cargo test -p pg-compliance",
            "expectedOutcome": "Route policy checks and all `pg-compliance` tests pass on `core-rs` with hash-verified outputs, native approvals, and zero corrupt state."
          }
        ],
        "apis": [
          "GET /v1/admin/aml/reports",
          "PATCH /v1/admin/aml/reports/:id",
          "POST /v1/admin/aml/reports/:id/generate-output",
          "GET /v1/admin/aml/reports/:id/outputs/:outputId/download",
          "POST /v1/admin/aml/reports/:id/request-approval",
          "POST /v1/admin/aml/reports/:id/submit",
          "POST /v1/admin/aml/reports/:id/acknowledge",
          "GET /v1/admin/filing-adapters",
          "POST /v1/admin/filing-adapters",
          "GET /v1/admin/incidents",
          "POST /v1/admin/incidents/:id/report"
        ],
        "workers": [
          "RegulatoryReportWorker",
          "DeadlineWorker"
        ],
        "transcripts": [
          "cbl-goaml-str-v1",
          "cbl-goaml-ltr-v1",
          "cbl-goaml-ltr-xlsx-v1",
          "cbl-psp-m-v1",
          "cbl-aml-q-v1",
          "cbl-aml-a-v1",
          "cbl-incident-docx-v1"
        ],
        "safeguardCards": [
          "sg-aml-report"
        ],
        "dataActionIds": [
          "cli-seed-synthetic-compact",
          "cli-seed-case-showcase",
          "cli-verify-route-inventory"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Incident Command, Filing Adapter SSRF IP pinning and write-only secret storage, AML/regulatory deadlines, on-demand encrypted output generation, scheduled baseline rendering, and `REGULATORY_REPORT` / `FILING_ADAPTER` approvals all run natively on `core-rs`."
        }
      }
    ]
  },
  {
    "id": "act-14",
    "number": 14,
    "title": "Dynamic Report Engine SDK — Admin Catalog, AI Report Studio, Institutional Chrome & Merchant Reports",
    "subtitle": "Declarative bilingual reporting with zero raw SQL, 5-layer offline verification, A4 Paged.js vector output, CBL institutional headers/footers, and tenant-isolated merchant self-service reporting",
    "chapterTag": "Act 14 · Dynamic Reporting SDK",
    "storyPrologue": "Finance Director Huda Al-Fitouri, Security Admin Salma Ben-Ali, Compliance Analyst Noura Al-Ghariani, and Al-Noor founder Tariq Al-Mansouri all need custom institutional reports without ever handing raw database SQL to humans or external AI assistants. In Act 14 you run published reports from the Admin Catalog through the read-only PostgreSQL executor, author and 5-layer-verify AI-generated report specifications in Admin Report Studio, manage Central Bank of Libya (CBL) institutional headers/footers and migration queues, and verify tenant-isolated Merchant Studio output plus all frozen report-transcript artifacts.",
    "storyEpilogue": "You have verified the entire declarative reporting lifecycle across the Admin and Merchant portals: zero raw SQL, strict read-only database transactions, 5-layer safety checks with deterministic AI repair prompts, A4 vector pagination, multi-worksheet Excel exports, strict 6-model merchant isolation, and byte-exact frozen transcript snapshots. With commerce, finance, compliance, and reporting all proven, Act 15 inspects the infrastructure bedrock underneath: backups, PITR drills, the `pgos2` object vault, and autonomous self-monitoring.",
    "personas": [
      "Huda Al-Fitouri (Finance Director — Admin Catalog Runner)",
      "Salma Ben-Ali (Security Admin — Report Studio & Chrome)",
      "Noura Al-Ghariani (Compliance Analyst — AML Bypass Checker)",
      "Tariq Al-Mansouri (Merchant Admin — Merchant Report Studio)"
    ],
    "estimatedMinutes": 55,
    "steps": [
      {
        "id": "act14-s01",
        "actId": "act-14",
        "sceneTitle": "Scene 14.1 · Running Institutional Reports from the Catalog",
        "title": "Admin Report Catalog, A4 Vector Preview, Multi-Worksheet Excel & Print",
        "narrative": "Open the Admin Report Catalog, filter reports by audience, choose English or Arabic presentation, fill in live autocomplete parameters and institutional header/footer selections inside the Run Drawer, inspect the paginated A4 vector preview and SHA-256 verification stamp, export a multi-worksheet Excel workbook, print to vector PDF, and confirm that server-side PDF rendering intentionally fails closed with HTTP 501.",
        "portal": "admin-front",
        "routePath": "/reports/catalog",
        "persona": "FINANCE_ANALYST (report_engine:run + finance:read)",
        "requiredAuthorities": [
          "report_engine:run",
          "finance:read"
        ],
        "estimatedMinutes": 14,
        "beforeYouStart": [
          "Confirm your target environment URLs are configured in UAT Studio's **Run Settings** and that the deployed Admin Portal (`{{adminFront}}`) is reachable.",
          "Sign in to the Admin Portal at `{{adminFront}}` using an Admin account provisioned for your target environment with `report_engine:run` and `finance:read` authorities.",
          "Optional (non-production / staging environments only) for richer report rows: run the Data Lab action **Run Multi-Year Synthetic Seeder (COMPACT)** so financial charts and tables show realistic multi-year volume.",
          "In the left sidebar, expand **Reporting** and click **Report Catalog** (`/reports/catalog`)."
        ],
        "glossary": [
          {
            "term": "Report Spec (ReportDescriptorSpec v1.0)",
            "meaning": "A declarative JSON document describing a report's inputs, safe read-only queries, bilingual English/Arabic labels, and visual sections (KPI cards, tables, charts, vector graphics) with zero raw SQL."
          },
          {
            "term": "Paged.js Vector PDF",
            "meaning": "Browser-side A4 pagination that lays out report sections into crisp portrait or landscape pages with running headers/footers and page numbers, printed directly via the browser's Print to PDF flow."
          },
          {
            "term": "Institutional Chrome",
            "meaning": "Reusable letterhead headers (22mm) and footers (16mm) attached to reports at run time, carrying Central Bank / gateway branding, run timestamp, page numbers, and verification hash."
          },
          {
            "term": "Verification SHA-256 Hash",
            "meaning": "A tamper-evident cryptographic fingerprint stamped on every rendered report, computed deterministically from the report specification, filter inputs, and returned dataset rows."
          },
          {
            "term": "Read-Only Snapshot Transaction",
            "meaning": "A PostgreSQL `REPEATABLE READ READ ONLY` transaction that guarantees a report sees one consistent point-in-time snapshot across multiple queries and can never modify data."
          }
        ],
        "learning": {
          "whyItExists": "Gives finance, operations, and compliance staff instant, reproducible, bilingual institutional reports backed by a read-only database pool without engineering deployments or raw SQL injection risk.",
          "underTheHood": "The backend query compiler translates each declarative dataset definition into parameterized SELECT statements, validates that no write/DDL/sleep statements exist, and runs them inside a read-only PostgreSQL snapshot transaction with strict statement and lock timeouts. The Admin Portal then paginates the output into A4 vector sheets in the browser and exports all datasets through the shared Excel workbook pipeline.",
          "keyInvariants": [
            "The SQL safety guard rejects any INSERT, UPDATE, DELETE, DDL, COPY, DO block, or pg_sleep call before touching PostgreSQL.",
            "Every report executes inside `REPEATABLE READ READ ONLY` and rolls back cleanly when finished.",
            "Every rendered report displays a deterministic SHA-256 verification hash covering the spec, inputs, and result rows.",
            "Server-side PDF generation is intentionally unconfigured and fails closed with HTTP 501 `SERVER_PDF_NOT_CONFIGURED` so clients use the Paged.js vector print path."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/12-report-engine-sdk.md",
            "/guide/book/reporting"
          ],
          "academyRefs": [
            "track-finance-ops",
            "track-platform-ops"
          ],
          "watchOutFor": [
            "High-volume datasets such as ledger journal lines and payment attempts enforce bounded date ranges so nobody can trigger an unbounded multi-year scan.",
            "Mixed portrait and landscape sections rely on sanitized `@page` CSS rules; avoid disabling background graphics in the browser print dialog when inspecting print output."
          ]
        },
        "checks": [
          {
            "id": "act14-s01-c1",
            "kind": "UI_BUTTON",
            "label": "Filter published reports across all three Audience tabs",
            "detail": "Verify that the catalog audience tabs cleanly separate internal back-office reports from merchant-facing reports.",
            "howTo": [
              "Open `{{adminFront}}/reports/catalog` (left sidebar: **Reporting → Report Catalog**).",
              "Locate the Audience filter tabs at the top of the catalog (**All**, **Back-Office Internal**, and **Merchant-Facing**).",
              "Click **All** and note the total count of published reports.",
              "Click **Back-Office Internal** and confirm merchant-only templates disappear, then click **Merchant-Facing** and confirm only merchant-eligible templates remain."
            ],
            "expectedOutcome": "All shows both audiences; Back-Office Internal hides merchant-facing templates; Merchant-Facing lists only templates eligible for the Merchant Portal."
          },
          {
            "id": "act14-s01-c2",
            "kind": "DIALOG",
            "label": "Choose English or Arabic in the report language picker",
            "detail": "Verify that starting a bilingual report prompts for output language and renders the 720px Run Drawer in the chosen locale.",
            "howTo": [
              "On `{{adminFront}}/reports/catalog`, pick any published bilingual report card and click **Run**.",
              "When the language prompt dialog appears, first select **English (EN)** and inspect the 720px Run Drawer that slides open on the right.",
              "Close the drawer, click **Run** on the same report again, and this time choose **Arabic (AR)**."
            ],
            "expectedOutcome": "All form labels, input helper descriptions, and section headings switch cleanly to the selected language, with right-to-left (RTL) layout active when Arabic is chosen."
          },
          {
            "id": "act14-s01-c3",
            "kind": "API",
            "label": "Verify live search across all 8 report parameter autocomplete sources",
            "detail": "Verify that the Run Drawer's entity pickers query the read-only autocomplete endpoint cleanly across all 8 supported entity types.",
            "howTo": [
              "Inside the open Run Drawer (or in your browser's DevTools Network tab while typing into entity filters), search for a merchant, application, or currency.",
              "To verify all 8 supported autocomplete sources (`merchants`, `applications`, `payment_links`, `pos_terminals`, `gateways`, `payment_rails`, `gl_accounts`, `currencies`), copy your Admin Portal session cookie from DevTools (or log in via the Admin Edge BFF) and run the command below.",
              "Confirm each source returns HTTP 200 with a JSON array of `{ value, label }` items and zero 500 errors."
            ],
            "command": "for src in merchants applications payment_links pos_terminals gateways payment_rails gl_accounts currencies; do echo \"=== $src ===\"; curl -k -sS -b cookies.txt \"{{adminApi}}/api/v1/admin/report-engine/autocomplete/$src?q=a\" | head -c 200; echo; done",
            "expectedOutcome": "Every one of the 8 autocomplete sources returns HTTP 200 with scoped `{ value, label }` candidates using parameterized search and zero server errors."
          },
          {
            "id": "act14-s01-c4",
            "kind": "UI_BUTTON",
            "label": "Select runtime institutional header and footer chrome before running",
            "detail": "Verify that the Run Drawer lets you choose explicit institutional header and footer templates (or keep the default CBL letterhead) and sends those IDs on execution.",
            "howTo": [
              "In the 720px Run Drawer, fill in any required date range or filter inputs.",
              "Open the **Header Chrome** and **Footer Chrome** dropdowns and select explicit templates (such as the seeded CBL institutional header and footer, or leave default selected).",
              "Open DevTools → **Network**, click **Run Report**, and inspect the `POST /api/v1/report-engine/execute` request payload and response."
            ],
            "expectedOutcome": "The execute request includes your chosen header/footer IDs (when explicitly picked) and returns HTTP 200 with compiled header/footer slots ready for the preview surface."
          },
          {
            "id": "act14-s01-c5",
            "kind": "INVARIANT",
            "label": "Inspect the A4 paginated vector preview and SHA-256 verification stamp",
            "detail": "Verify that Paged.js renders crisp A4 pages—including portrait-to-landscape transitions where configured—and displays the deterministic verification hash.",
            "howTo": [
              "After clicking **Run Report**, wait for the A4 paginated preview surface to finish rendering.",
              "Scroll through every generated page and inspect KPI cards, data tables, charts, vector drawings, and page numbers (`Page X of Y`).",
              "Locate the `verificationSha256` stamp in the report header/footer or metadata bar and confirm a 64-character hex SHA-256 hash is shown.",
              "Re-run the exact same report with the same inputs (assuming no new transactions landed) and verify the hash remains stable."
            ],
            "expectedOutcome": "All report sections render cleanly at crisp vector quality on A4 pages (respecting mixed portrait/landscape rules where defined) with accurate page numbering and a deterministic 64-char SHA-256 stamp."
          },
          {
            "id": "act14-s01-c6",
            "kind": "UI_BUTTON",
            "label": "Export a multi-worksheet Excel workbook (.xlsx)",
            "detail": "Verify that clicking Export Excel downloads a formatted workbook containing one sheet per dataset plus report metadata.",
            "howTo": [
              "In the rendered report preview toolbar, click **Export Excel**.",
              "Wait for the browser download of the `.xlsx` file to finish.",
              "Open the downloaded `.xlsx` file in LibreOffice Calc, Excel, or inspect its sheet names via a quick unzip/Python check."
            ],
            "expectedOutcome": "A valid `.xlsx` workbook downloads cleanly, with one properly formatted worksheet per dataset plus a metadata tab and exact 4-decimal monetary figures (no floating-point artifacts)."
          },
          {
            "id": "act14-s01-c7",
            "kind": "UI_BUTTON",
            "label": "Open the browser Print flow to produce a vector PDF",
            "detail": "Verify that the Print toolbar button triggers the browser's A4 print layout with app navigation hidden and institutional margins intact.",
            "howTo": [
              "In the report preview toolbar, click **Print**.",
              "Inspect the browser's Print Preview modal (set Destination to **Save as PDF** and make sure **Background graphics** is enabled).",
              "Verify that the sidebar, top bar, and toolbar buttons are hidden while the A4 pages, institutional header/footer, and page breaks match the on-screen preview."
            ],
            "expectedOutcome": "Print Preview matches the paginated A4 vector surface cleanly with institutional header/footer boxes preserved and portal navigation chrome completely hidden."
          },
          {
            "id": "act14-s01-c8",
            "kind": "API",
            "label": "Confirm server-side PDF mode intentionally returns HTTP 501",
            "detail": "Verify the fail-closed contract when a caller requests `renderMode: 'SERVER_PDF'` instead of client-side Paged.js printing.",
            "howTo": [
              "With an authenticated Admin session cookie saved to `cookies.txt` (or using `fetch` inside the browser DevTools Console on `{{adminFront}}`), send a `POST /api/v1/report-engine/execute` request with `renderMode` set to `SERVER_PDF`.",
              "Use any published template code from the catalog (replace `<TEMPLATE_CODE>` below).",
              "Inspect the HTTP status code and JSON error body."
            ],
            "command": "curl -k -i -sS -b cookies.txt -X POST \"{{adminApi}}/api/v1/admin/report-engine/execute\" -H 'Content-Type: application/json' -d '{\"templateCode\":\"<TEMPLATE_CODE>\",\"locale\":\"en\",\"inputs\":{},\"renderMode\":\"SERVER_PDF\"}'",
            "expectedOutcome": "The server responds with HTTP 501 and error code `SERVER_PDF_NOT_CONFIGURED`, confirming server-side PDF rendering fails closed by design in favor of browser Paged.js vector PDF."
          }
        ],
        "apis": [
          "GET /api/v1/report-engine/catalog",
          "GET /api/v1/report-engine/catalog/:code",
          "GET /api/v1/report-engine/autocomplete/:sourceKey",
          "POST /api/v1/report-engine/execute",
          "POST /api/v1/report-engine/export-xlsx"
        ],
        "workers": [],
        "transcripts": [
          "transcript-admin-report"
        ],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-seed-synthetic-compact"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "The Rust report engine supports full declarative query compilation, all 39 transforms, read-only snapshot execution, SHA-256 verification hashes, host chrome resolution, and .zip asset bundles. Only server-side PDF rendering (`SERVER_PDF`) intentionally returns HTTP 501 (`SERVER_PDF_NOT_CONFIGURED`) because browser Paged.js vector PDF is the supported output path.",
          "deviationIds": [
            "RUST-501-SERVER-PDF"
          ]
        }
      },
      {
        "id": "act14-s02",
        "actId": "act-14",
        "sceneTitle": "Scene 14.2 · Authoring, 5-Layer Verification & AML Bypass Governance",
        "title": "Admin Report Studio — AI Transcripts, 5-Layer Checks, Authority Overrides & AML Bypass",
        "narrative": "Open Admin Report Studio to download the v1.1 AI authoring transcripts, upload a report specification JSON plus an optional partnered `.zip` asset bundle, run all 5 verification layers (including copying the deterministic AI Repair Prompt on deliberate errors), compare Mock vs Live previews, record a Security Admin authority override, enforce two-person maker-checker on confidential AML bypass requests, and publish/archive versions with full execution history.",
        "portal": "admin-front",
        "routePath": "/reports/studio",
        "persona": "SECURITY_ADMIN (Maker) + COMPLIANCE_CHECKER (AML Bypass Checker)",
        "requiredAuthorities": [
          "report_engine:author",
          "report_engine:publish",
          "security:write",
          "compliance:approve"
        ],
        "estimatedMinutes": 16,
        "beforeYouStart": [
          "Confirm your target environment URLs are configured in UAT Studio's **Run Settings** and have credentials ready for two distinct admin users provisioned in your target environment: an Admin (Maker) with Security Admin / Report Author authorities and an Admin (Checker) with `compliance:approve`.",
          "Sign in to the Admin Portal (`{{adminFront}}`) as your Admin (Maker) account.",
          "Open a second browser window (Incognito/Private) and sign in to `{{adminFront}}` as your Admin (Checker) account so you can test two-person AML bypass approval.",
          "In the Maker window, navigate to **Reporting → Report Studio** (`/reports/studio`)."
        ],
        "glossary": [
          {
            "term": "AI Authoring Transcript (v1.1)",
            "meaning": "A deterministic Markdown briefing you download from Report Studio and paste into an external LLM so it knows the exact allowed tables, columns, forbidden fields, and JSON schema rules to author a valid report offline."
          },
          {
            "term": "5-Layer Verification Pipeline",
            "meaning": "Five sequential backend checks every uploaded report must pass: (1) JSON schema & EN/AR translations, (2) read-only SQL & query-plan safety, (3) automatic permission inference & cross-domain conflict detection, (4) HTML/CSS/SVG & `.zip` asset sanitization, and (5) read-only dry-run execution."
          },
          {
            "term": "AI Repair Prompt",
            "meaning": "A copy-pasteable Markdown diagnostic report generated when verification fails, listing exact JSON paths, error codes, and fix hints so an external LLM can repair the spec in one shot."
          },
          {
            "term": "Authority Override",
            "meaning": "A Security Admin-only control that adjusts the permissions automatically inferred by Layer 3 for a report template, requiring a mandatory written justification stored in the audit log."
          },
          {
            "term": "AML Bypass Maker-Checker",
            "meaning": "A mandatory two-person compliance sign-off triggered whenever a report combines confidential Anti-Money-Laundering (AML) tables with non-AML domains; the author (Maker) can never approve their own bypass."
          }
        ],
        "learning": {
          "whyItExists": "Lets teams use external AI tools to draft rich financial and compliance reports offline while the gateway enforces every schema, SQL-safety, permission, XSS/ZIP-bomb, and dry-run invariant deterministically on upload.",
          "underTheHood": "Uploading a spec triggers five sequential server-side validators before a draft can be saved or published: Layer 1 validates JSON structure and complete English/Arabic strings; Layer 2 compiles read-only queries, enforces date bounds on large tables, and runs PostgreSQL EXPLAIN checks; Layer 3 infers required staff authorities and flags confidential AML cross-domain joins; Layer 4 sanitizes HTML/CSS/SVG and verifies `.zip` magic bytes, paths, and compression ratios; Layer 5 executes a read-only dry run with synthesized inputs.",
          "keyInvariants": [
            "Downloading transcripts via `GET /api/v1/report-engine/transcript` emits deterministic v1.1 Markdown across all 12 staff filter combinations (full, brief-only, combined, domain/model subsets, and chrome).",
            "Any report touching confidential AML tables alongside non-AML models triggers a cross-domain conflict requiring a Pending AML Bypass approved by a distinct checker (maker ≠ checker).",
            "Manual permission overrides are restricted exclusively to Security Admins and write an immutable before/after audit log record.",
            "Failed verifications produce a deterministic Markdown AI Repair Prompt containing exact JSON paths and structured fix hints."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/12-report-engine-sdk.md",
            "/guide/book/reporting"
          ],
          "academyRefs": [
            "track-security-admin",
            "track-aml-compliance"
          ],
          "watchOutFor": [
            "Partnered `.zip` asset bundles have a hard raw upload cap of 24 MiB (25,165,824 bytes) and reject path traversal (`../`) or zip-bomb expansion ratios.",
            "Do not use the same admin account to both request and approve an AML bypass—the backend enforces maker ≠ checker and returns HTTP 409."
          ]
        },
        "checks": [
          {
            "id": "act14-s02-c1",
            "kind": "TRANSCRIPT",
            "label": "Download v1.1 Report and Chrome AI transcripts with domain/model filters",
            "detail": "Verify that Admin Report Studio downloads deterministic v1.1 Markdown transcripts for both full schemas and filtered domain/model subsets.",
            "howTo": [
              "Open `{{adminFront}}/reports/studio` and locate the **AI Transcript / Download Transcript** controls.",
              "Download the full staff Report transcript (Markdown) and confirm the header specifies transcript version `1.1`.",
              "Select a subset of domains or specific models (and toggle brief-only or Chrome transcript mode) and download again.",
              "Open the downloaded `.md` files and confirm they list allowed models in deterministic order, query optimization rules, and forbidden columns."
            ],
            "expectedOutcome": "Each transcript downloads cleanly as Markdown with `transcriptVersion: 1.1`, exact filtered model coverage, optimization guidance, and forbidden-column annotations."
          },
          {
            "id": "act14-s02-c2",
            "kind": "UI_BUTTON",
            "label": "Upload a report JSON spec and partnered .zip asset bundle, then run 5-layer Verify",
            "detail": "Verify that uploading a valid spec JSON alongside a `.zip` bundle of static assets (PNG/JSON/CSV) passes all five verification layers.",
            "howTo": [
              "In **Reporting → Report Studio**, start a new draft (or clone an existing catalog template's JSON).",
              "Upload or paste a valid `ReportDescriptorSpec` JSON file, and attach a small `.zip` file containing a clean PNG logo or CSV/JSON asset.",
              "Click **Verify** and wait for all 5 verification cards/steps to complete."
            ],
            "expectedOutcome": "All 5 layers (1: Structural & i18n, 2: Query Safety & EXPLAIN, 3: Authority Inference, 4: Sanitizer & ZIP Safety, 5: Dry Run) display PASS along with inferred staff permissions and estimated query cost."
          },
          {
            "id": "act14-s02-c3",
            "kind": "UI_BUTTON",
            "label": "Trigger a deliberate verification failure and copy the AI Repair Prompt",
            "detail": "Verify that introducing a schema or query-safety defect produces exact diagnostic paths and a copy-pasteable AI Repair Prompt.",
            "howTo": [
              "In your draft JSON inside Report Studio, introduce a deliberate defect—for example, remove an Arabic (`ar`) translation key or remove the date-range filter on a `journal_lines` dataset.",
              "Click **Verify** and observe Layer 1 or Layer 2 fail with structured error codes and JSON paths.",
              "Click **Copy AI Repair Prompt**, then paste your clipboard into a scratch text editor to inspect its contents."
            ],
            "expectedOutcome": "The failing layer highlights the exact diagnostic code and JSON path, and the clipboard contains a structured Markdown repair prompt with the original spec, failing diagnostics, and fix hints."
          },
          {
            "id": "act14-s02-c4",
            "kind": "UI_BUTTON",
            "label": "Toggle between Mock and Live read-only preview inside Report Studio",
            "detail": "Verify that Studio can render both synthetic Mock rows (no database query) and Live read-only PostgreSQL rows before publishing.",
            "howTo": [
              "Restore your draft to a valid state so all 5 verification layers pass, then open the **Preview** tab/pane inside Report Studio.",
              "Select **MOCK** preview mode and inspect the rendered A4 layout populated with deterministic synthetic rows.",
              "Switch the preview toggle to **LIVE** mode and confirm it renders actual database rows safely inside a read-only transaction."
            ],
            "expectedOutcome": "MOCK preview renders instant synthetic data without querying live tables; LIVE preview returns real read-only rows subject to row caps with zero database mutations."
          },
          {
            "id": "act14-s02-c5",
            "kind": "DIALOG",
            "label": "Apply a Security Admin permission override with mandatory justification",
            "detail": "Verify that a Security Admin can adjust the inferred permissions on a verified draft and that the change is recorded in the immutable audit log.",
            "howTo": [
              "While signed in as your Admin (Maker) account (Security Admin), open a verified draft in Report Studio.",
              "Click **Override Authorities** to open the authority override dialog.",
              "Modify the required authority list, enter a clear audit justification note (try submitting blank first to verify justification is required), and click **Save Override**.",
              "Navigate to **Governance → Audit Log** (`/audit-logs`) and verify the override entry shows both the before and after authority lists."
            ],
            "expectedOutcome": "The override succeeds only for Security Admin users with a non-empty justification and writes an immutable audit log record showing previous and updated authorities."
          },
          {
            "id": "act14-s02-c6",
            "kind": "DIALOG",
            "label": "Test two-person Maker-Checker for a Pending AML Bypass (Approve and Reject)",
            "detail": "Verify that a report mixing confidential AML tables with non-AML tables cannot be self-approved by its author and requires a second compliance checker.",
            "howTo": [
              "As your Admin (Maker) account, verify/save a draft that queries both a confidential AML model (e.g., `aml_cases`) and a non-AML model (e.g., `merchants`) so Layer 3 creates a **Pending AML Bypass** request.",
              "Attempt to approve your own bypass request as the same Admin (Maker) account and confirm the backend rejects it with HTTP 409 (maker cannot equal checker).",
              "Switch to your second browser window signed in as your Admin (Checker) account, open Report Studio's Pending AML Bypass queue, and test **Reject** (draft stays blocked) and/or **Approve** (draft becomes publishable)."
            ],
            "expectedOutcome": "Self-approval fails closed with HTTP 409; a distinct compliance checker rejecting keeps publishing blocked, while approving unblocks publishing cleanly."
          },
          {
            "id": "act14-s02-c7",
            "kind": "UI_BUTTON",
            "label": "Publish a report version, archive it, and inspect the Executions audit tab",
            "detail": "Verify version lifecycle transitions (`DRAFT → PUBLISHED → ARCHIVED`) and confirm every report execution is logged with actor, timing, row counts, and verification hash.",
            "howTo": [
              "On your verified draft in Report Studio, open **Version History** and click **Publish**.",
              "Confirm the version status changes from `DRAFT` to `PUBLISHED` (and supersedes any prior published version of the same template code).",
              "Run the newly published report once from `/reports/catalog`, then return to Report Studio and test **Archive** on a non-active or published version.",
              "Click the **Executions** tab in Report Studio and inspect the recorded execution entry."
            ],
            "expectedOutcome": "Version status transitions cleanly (`DRAFT → PUBLISHED → ARCHIVED`), and the Executions tab displays actor identity, scope, execution duration, row counts, and matching `verificationSha256`."
          }
        ],
        "apis": [
          "GET /api/v1/report-engine/transcript",
          "POST /api/v1/report-engine/studio/verify",
          "POST /api/v1/report-engine/studio/drafts",
          "POST /api/v1/report-engine/studio/templates/:id/preview",
          "POST /api/v1/report-engine/studio/templates/:id/authority-override",
          "POST /api/v1/report-engine/studio/templates/:id/aml-bypass/approve",
          "POST /api/v1/report-engine/studio/templates/:id/aml-bypass/reject",
          "POST /api/v1/report-engine/studio/templates/:id/publish",
          "POST /api/v1/report-engine/studio/templates/:id/archive",
          "GET /api/v1/report-engine/studio/executions"
        ],
        "workers": [],
        "transcripts": [
          "transcript-admin-report",
          "transcript-admin-chrome"
        ],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-verify-transcripts"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Admin report and chrome AI transcripts are byte-exact, and 5-layer verification, draft persistence, `.zip` asset bundles, authority overrides, AML bypass approvals, and publish/archive flows are natively implemented."
        }
      },
      {
        "id": "act14-s03",
        "actId": "act-14",
        "sceneTitle": "Scene 14.3 · Institutional Chrome, Migration Queues & Merchant Oversight",
        "title": "Institutional Headers/Footers, Needs-Migration Queues & Merchant Report Oversight",
        "narrative": "Inspect the seeded Central Bank of Libya (CBL) institutional header (22mm) and footer (16mm) templates, preview them on realistic A4 margins, manage defaults and archiving, review the Report and Chrome Needs-Migration queues with copyable migration prompts, run Reconcile Defaults, and supervise merchant-authored reports with suspend/resume kill switches and Excel execution exports.",
        "portal": "admin-front",
        "routePath": "/reports/chrome",
        "persona": "REPORT_AUTHOR / OPERATIONS_ADMIN",
        "requiredAuthorities": [
          "report_engine:author",
          "report_engine:publish",
          "merchant:write"
        ],
        "estimatedMinutes": 13,
        "beforeYouStart": [
          "Confirm the deployed Admin Portal (`{{adminFront}}`) is configured in UAT Studio's **Run Settings** and sign in as your Admin (Maker) account with `report_engine:author`, `report_engine:publish`, and `merchant:write` authorities.",
          "In the left sidebar under **Reporting**, note the three pages you will visit: **Report Headers & Footers** (`/reports/chrome`), **Needs Migration** (`/reports/needs-migration`), and **Merchant Reports** (`/reports/merchant-reports`).",
          "Start by opening **Reporting → Report Headers & Footers** (`{{adminFront}}/reports/chrome`)."
        ],
        "glossary": [
          {
            "term": "Institutional Chrome (Header & Footer)",
            "meaning": "Sanitized HTML/CSS/SVG page-margin templates (22mm top header and 16mm bottom footer) that wrap every A4 report with dynamic placeholders like report title, timestamp, page numbers, and SHA-256 stamp."
          },
          {
            "term": "Needs-Migration Queue",
            "meaning": "An automatic admin queue listing any published report or chrome template whose spec version lags behind the current SDK version (v1.1) or triggers compatibility warnings."
          },
          {
            "term": "Migration Prompt",
            "meaning": "A deterministic Markdown prompt you can copy or download for an outdated template, giving an external AI tool the exact breaking changes needed to upgrade it cleanly."
          },
          {
            "term": "Reconcile Defaults",
            "meaning": "A self-healing admin action guaranteeing that exactly one active default header and one active default footer exist for the platform (restoring baseline CBL defaults if none are active)."
          },
          {
            "term": "Merchant Studio Kill Switch",
            "meaning": "An operations toggle on `/reports/merchant-reports` that immediately suspends a specific merchant's self-service report studio (blocking verify, publish, and execute) without deleting their audit trail."
          }
        ],
        "learning": {
          "whyItExists": "Separates official institutional branding from report data logic, provides a safe upgrade path whenever the reporting schema evolves, and gives operations staff an immediate kill switch over merchant-authored reports.",
          "underTheHood": "Seeded templates `cbl-institutional-header-v1` (22mm) and `cbl-institutional-footer-v1` (16mm) inject into Paged.js `@page` margin boxes. Compatibility inspectors scan stored specs against SDK v1.1 rules, routing outdated templates into `/reports/needs-migration` and `/reports/chrome/needs-migration` with deterministic migration prompt builders verified against 6 frozen golden fixtures.",
          "keyInvariants": [
            "At most one active default header and one active default footer exist per slot at any time.",
            "All 6 migration prompt variants match the frozen golden prompt fixtures byte-for-byte.",
            "Suspending a merchant's Report Studio immediately blocks merchant verify, publish, and execute calls while preserving historical execution audit records."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/12-report-engine-sdk.md"
          ],
          "academyRefs": [
            "track-platform-ops"
          ]
        },
        "checks": [
          {
            "id": "act14-s03-c1",
            "kind": "ROUTE",
            "label": "Verify seeded CBL institutional header (22mm) and footer (16mm) templates",
            "detail": "Verify that both baseline CBL letterhead templates are present, published, and configured with exact A4 margin heights.",
            "howTo": [
              "Open `{{adminFront}}/reports/chrome` (sidebar: **Reporting → Report Headers & Footers**).",
              "Locate `cbl-institutional-header-v1` and `cbl-institutional-footer-v1` in the template list.",
              "Check their status badges, slot types (Header vs Footer), and declared heights (`22mm` for header, `16mm` for footer)."
            ],
            "expectedOutcome": "Both seeded CBL templates appear as `PUBLISHED` with exact heights (22mm header, 16mm footer) and sanitized HTML/CSS/SVG markup."
          },
          {
            "id": "act14-s03-c2",
            "kind": "DIALOG",
            "label": "Preview header and footer templates in the A4 Chrome Preview Drawer",
            "detail": "Verify that the preview drawer renders realistic A4 top/bottom margin boxes with dynamic variables in both English and Arabic.",
            "howTo": [
              "On `{{adminFront}}/reports/chrome`, click **Preview** on `cbl-institutional-header-v1`.",
              "Inspect the A4 Preview Drawer that slides open, checking placeholder rendering (report title, generation timestamp, page/total pages, verification hash) and switching between English and Arabic.",
              "Close the drawer and repeat for `cbl-institutional-footer-v1`."
            ],
            "expectedOutcome": "The A4 Chrome Preview Drawer renders crisp top and bottom margin boxes with live placeholder substitution in both LTR (English) and RTL (Arabic) layouts."
          },
          {
            "id": "act14-s03-c3",
            "kind": "UI_BUTTON",
            "label": "Test Set Default, Archive, and Reconcile Defaults on chrome variants",
            "detail": "Verify that moving the platform default is atomic (never creating duplicate defaults) and that Reconcile Defaults restores baseline defaults cleanly.",
            "howTo": [
              "On `{{adminFront}}/reports/chrome`, clone or create a secondary header chrome variant and publish it.",
              "Click **Set Default** on the new variant and confirm the Default badge moves off the previous default atomically.",
              "Restore the baseline CBL header as default, then click **Archive** on your test variant.",
              "Click **Reconcile Defaults** and inspect the confirmation toast/summary."
            ],
            "expectedOutcome": "Default assignment transfers atomically with at most one default header and one default footer active; archiving hides the test variant cleanly; Reconcile Defaults succeeds without error."
          },
          {
            "id": "act14-s03-c4",
            "kind": "ROUTE",
            "label": "Inspect the Report and Chrome Needs-Migration queues",
            "detail": "Verify that both migration queue routes load cleanly and display compatibility diagnostics for any template lagging behind SDK v1.1.",
            "howTo": [
              "Click **Reporting → Needs Migration** in the sidebar (`{{adminFront}}/reports/needs-migration`).",
              "Inspect the compatibility table (or empty healthy state if all templates are already on SDK v1.1) and any listed issue breakdowns.",
              "Navigate directly to `{{adminFront}}/reports/chrome/needs-migration` to inspect the companion Chrome migration queue."
            ],
            "expectedOutcome": "Both migration routes load with zero errors and display per-template schema version and compatibility diagnostics for any legacy specs."
          },
          {
            "id": "act14-s03-c5",
            "kind": "TRANSCRIPT",
            "label": "Verify Copy and Download migration prompts match the 6 frozen golden fixtures",
            "detail": "Verify that migration prompt generation works from the UI (when a legacy spec is queued) and matches all 6 committed golden prompt files byte-for-byte.",
            "howTo": [
              "If a template is listed in `/reports/needs-migration` or `/reports/chrome/needs-migration`, click **Copy Migration Prompt** and **Download Migration Prompt** to verify the Markdown output.",
              "From your operator workstation / repo checkout, run the automated transcript and migration prompt verification suite below to validate all 6 golden prompt scenarios (report, merchant-report, chrome, no-issues, empty-target-version, and full-transcript)."
            ],
            "command": "cd backend-rs && cargo test -p core-rs --test report_transcripts",
            "expectedOutcome": "Every generated migration prompt matches its committed golden fixture under `backend-rs/tests/golden-vectors/report-transcripts/prompts/*.md` byte-for-byte."
          },
          {
            "id": "act14-s03-c6",
            "kind": "ROUTE",
            "label": "Supervise Merchant Reports — test Suspend/Resume and export Executions XLSX",
            "detail": "Verify that operations staff can inspect merchant-authored templates, temporarily suspend and resume a merchant's Report Studio, and export the merchant execution audit log.",
            "howTo": [
              "In the left sidebar, click **Reporting → Merchant Reports** (`{{adminFront}}/reports/merchant-reports`).",
              "Inspect the list of merchants, their authored templates, and hourly quota usage.",
              "Pick a test merchant and click **Suspend** (confirming the merchant's Studio status flips to Suspended, which blocks merchant verify/publish/execute with HTTP 403/409).",
              "Click **Resume** to restore the merchant's access so Scene 14.4 is unblocked, then click **Export Executions** to download the `.xlsx` audit workbook."
            ],
            "expectedOutcome": "Suspend immediately disables the merchant's Studio capability until Resume is clicked, and the Executions export downloads a valid `.xlsx` audit workbook."
          }
        ],
        "apis": [
          "GET /api/v1/report-engine/chrome",
          "POST /api/v1/report-engine/chrome/:id/set-default",
          "POST /api/v1/report-engine/chrome/:id/archive",
          "POST /api/v1/report-engine/chrome/reconcile-defaults",
          "GET /api/v1/report-engine/needs-migration",
          "GET /api/v1/report-engine/chrome/needs-migration",
          "GET /api/v1/report-engine/templates/:id/migration-prompt",
          "GET /api/v1/report-engine/merchant-reports",
          "POST /api/v1/report-engine/merchant-reports/:merchantId/suspend",
          "POST /api/v1/report-engine/merchant-reports/:merchantId/resume"
        ],
        "workers": [],
        "transcripts": [
          "transcript-admin-chrome",
          "mig-report",
          "mig-report-merchant",
          "mig-chrome",
          "mig-report-empty-version",
          "mig-chrome-no-issues",
          "mig-report-full-transcript"
        ],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-verify-transcripts"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "All institutional chrome management endpoints, Reconcile Defaults, Merchant Reports oversight controls, and all 6 migration prompt builders are natively implemented and verified byte-for-byte against golden fixtures."
        }
      },
      {
        "id": "act14-s04",
        "actId": "act-14",
        "sceneTitle": "Scene 14.4 · Merchant Self-Service Reporting & Byte-Exact Transcript Snapshots",
        "title": "Merchant Report Runner, Merchant Studio Isolation & 31 Frozen Transcript Checks",
        "narrative": "Switch to the Merchant Portal to run published merchant-facing reports, clone a template into Merchant Report Studio, prove that the backend strictly enforces the 6-model tenant allow-list and hourly quotas (30 verifications/hour and 60 executions/hour), check Merchant Report Branding with automatic fallback to platform CBL headers/footers, download the 3 merchant AI transcripts, and execute the automated 24-artefact frozen transcript gate.",
        "portal": "merchant-front",
        "routePath": "/portal/reports",
        "persona": "MERCHANT_ADMIN (report_engine:run + report_engine:author)",
        "requiredAuthorities": [
          "report_engine:run",
          "report_engine:author"
        ],
        "estimatedMinutes": 12,
        "beforeYouStart": [
          "Confirm your target environment's Merchant Portal (`{{merchantFront}}`) is configured in UAT Studio's **Run Settings** and have credentials ready for a Merchant account provisioned in your target environment.",
          "Sign in to the Merchant Portal at `{{merchantFront}}` using your target environment's Merchant account.",
          "Make sure the merchant's Report Studio was resumed at the end of Scene 14.3 (not left suspended).",
          "In the Merchant Portal sidebar under **Developer**, open **Reports** (`/portal/reports`)."
        ],
        "glossary": [
          {
            "term": "6-Model Merchant Allow-List",
            "meaning": "The strict set of 6 database models merchants are allowed to query in custom reports: `merchants`, `applications`, `wallets`, `payment_attempts`, `cashout_requests`, and `rm_merchant_daily_stats`. Every internal table (like `audit_log`, `aml_cases`, or `gl_accounts`) is forbidden."
          },
          {
            "term": "Tenant Row Isolation",
            "meaning": "Automatic server-side filter injection that forces `merchant_id = <authenticated merchant>` into every compiled query so a merchant can never see another merchant's records."
          },
          {
            "term": "Hourly Studio Quota",
            "meaning": "Per-merchant rate limits capping custom reporting load at 30 verifications per hour and 60 report executions per hour (returning HTTP 429 when exceeded)."
          },
          {
            "term": "Platform Chrome Fallback",
            "meaning": "When a merchant has not configured their own custom Report Branding header or footer, their reports automatically inherit the platform's default CBL institutional chrome."
          },
          {
            "term": "Frozen Transcript Snapshot",
            "meaning": "committed golden Markdown and JSON files under `backend-rs/tests/golden-vectors/report-transcripts/` that lock down exact transcript formatting and must never be overwritten once released."
          }
        ],
        "learning": {
          "whyItExists": "Gives merchants self-service financial and payment analytics inside a hardened tenant sandbox that can never leak cross-merchant data or internal platform tables.",
          "underTheHood": "The merchant host configuration narrows the report schema catalog to exactly 6 allow-listed models, unconditionally binds the authenticated `merchant_id` filter into every compiled SQL AST, tracks per-merchant hourly verification and execution counters, and falls back to platform institutional chrome whenever the merchant has no default branding.",
          "keyInvariants": [
            "Only 6 models exist in the merchant catalog; referencing `gl_accounts`, `users`, `aml_cases`, or `audit_log` fails Layer 2 immediately without running SQL.",
            "Every merchant report query is unconditionally scoped to the signed-in merchant's ID.",
            "Per-merchant quotas enforce at most 30 verifications/hour and 60 executions/hour (returning HTTP 429 on breach).",
            "`cargo test -p core-rs --test report_transcripts` verifies all frozen transcript, catalog, and migration-prompt artefacts are byte-identical."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/12-report-engine-sdk.md",
            "/portal/guide"
          ],
          "academyRefs": [
            "track-merchant-ops"
          ]
        },
        "checks": [
          {
            "id": "act14-s04-c1",
            "kind": "ROUTE",
            "label": "Run a published merchant-facing report on /portal/reports",
            "detail": "Verify that a merchant can run platform-published merchant-facing reports and sees only their own tenant's data.",
            "howTo": [
              "Open `{{merchantFront}}/portal/reports` (sidebar: **Developer → Reports**).",
              "Select any published merchant-facing report template and click **Run**.",
              "Pick a date range, click **Run Report**, and inspect the returned rows and totals."
            ],
            "expectedOutcome": "The report executes cleanly in read-only mode and displays only rows belonging to the signed-in merchant account."
          },
          {
            "id": "act14-s04-c2",
            "kind": "UI_BUTTON",
            "label": "Clone a published template into Merchant Report Studio and run 5-layer Verify",
            "detail": "Verify that a merchant can clone a platform template into their own private Studio, edit it, and pass all 5 verification layers.",
            "howTo": [
              "On `{{merchantFront}}/portal/reports`, click **Clone Template** on a published merchant-facing report.",
              "Open **Developer → Report Studio** (`{{merchantFront}}/portal/reports/studio`) and open your cloned draft.",
              "Edit a display title or KPI label in the spec JSON and click **Verify**."
            ],
            "expectedOutcome": "The cloned draft appears in Merchant Report Studio and passes all 5 verification layers cleanly."
          },
          {
            "id": "act14-s04-c3",
            "kind": "INVARIANT",
            "label": "Prove strict 6-model allow-list enforcement blocks internal tables",
            "detail": "Verify that attempting to query a forbidden platform table from Merchant Studio is rejected deterministically at Layer 2 with zero SQL executed.",
            "howTo": [
              "In Merchant Report Studio (`{{merchantFront}}/portal/reports/studio`), edit a dataset's `model` field in your draft JSON to a forbidden internal table such as `audit_log`, `aml_cases`, or `gl_accounts`.",
              "Click **Verify**.",
              "Inspect the Layer 2 failure diagnostics, then revert the model back to one of the 6 allowed models (`merchants`, `applications`, `wallets`, `payment_attempts`, `cashout_requests`, `rm_merchant_daily_stats`)."
            ],
            "expectedOutcome": "Layer 2 immediately rejects the spec with `MODEL_NOT_ALLOWED` or `UNKNOWN_MODEL` and executes zero SQL against PostgreSQL."
          },
          {
            "id": "act14-s04-c4",
            "kind": "INVARIANT",
            "label": "Verify hourly quota tracking (30 verifications/hour and 60 executions/hour)",
            "detail": "Verify that Merchant Studio displays and increments the per-merchant hourly quota counters and rejects excess calls with HTTP 429.",
            "howTo": [
              "In Merchant Report Studio (`{{merchantFront}}/portal/reports/studio`), inspect the quota indicator (or the response payload from `POST /api/v1/merchant/report-engine/studio/verify` in DevTools → Network).",
              "Run **Verify** once and observe the verification quota usage increment against the `30 / hour` limit.",
              "Run a report once on `/portal/reports` and confirm the execution quota increments against the `60 / hour` limit."
            ],
            "expectedOutcome": "Quota counters accurately track usage per merchant against the 30 verify/h and 60 execute/h ceilings, failing closed with HTTP 429 if breached."
          },
          {
            "id": "act14-s04-c5",
            "kind": "ROUTE",
            "label": "Check Merchant Report Branding, Needs-Migration routes, and platform chrome fallback",
            "detail": "Verify that all three merchant chrome/migration pages load cleanly and that reports fall back to platform CBL branding when no custom merchant default is set.",
            "howTo": [
              "Click **Developer → Report Branding** (`{{merchantFront}}/portal/reports/chrome`) and confirm the page loads cleanly.",
              "Click **Developer → Needs Migration** (`{{merchantFront}}/portal/reports/needs-migration`) and also visit `{{merchantFront}}/portal/reports/chrome/needs-migration`.",
              "With no custom merchant default header/footer set, run a report on `/portal/reports` and inspect its A4 header and footer."
            ],
            "expectedOutcome": "All three merchant routes render with zero errors, and rendered merchant reports automatically inherit the platform's default CBL institutional header and footer."
          },
          {
            "id": "act14-s04-c6",
            "kind": "TRANSCRIPT",
            "label": "Download the 3 merchant AI transcripts (with assets, without assets, and chrome)",
            "detail": "Verify that the merchant transcript downloads list only the 6 allowed models, preserve exact section ordering, and toggle asset bundle instructions accurately.",
            "howTo": [
              "In Merchant Report Studio (`{{merchantFront}}/portal/reports/studio`), click **Download Transcript** for the standard merchant report transcript.",
              "Download the merchant chrome transcript from **Report Branding** (`/portal/reports/chrome`).",
              "Open the downloaded Markdown files and confirm only the 6 merchant models appear (never `gl_accounts`, `users`, `aml_cases`, or `audit_log`)."
            ],
            "expectedOutcome": "Merchant transcripts match `report-merchant-assets.md`, `report-merchant-no-assets.md`, and `chrome-merchant.md`, exposing only the 6 allow-listed models."
          },
          {
            "id": "act14-s04-c7",
            "kind": "PARITY",
            "label": "Run the automated 24-artefact frozen transcript verification test",
            "detail": "Run the Rust integration test (or Data Lab action **Verify 31 Report & Chrome Transcript Artefacts**) to prove every released transcript and migration prompt is reproduced byte-for-byte.",
            "howTo": [
              "From your operator workstation / repo checkout, open a terminal at the repository root (or trigger **Verify 31 Report & Chrome Transcript Artefacts** in UAT Studio's Data Lab).",
              "Run the command below.",
              "Confirm every test case passes with zero diff and zero modified snapshot files."
            ],
            "command": "cd backend-rs && cargo test -p core-rs --test report_transcripts",
            "expectedOutcome": "The `report_transcripts` test suite exits 0, proving all frozen transcript, schema catalog, and migration-prompt artefacts match byte-for-byte."
          }
        ],
        "apis": [
          "GET /api/v1/merchant/report-engine/catalog",
          "POST /api/v1/merchant/report-engine/execute",
          "GET /api/v1/merchant/report-engine/transcript",
          "POST /api/v1/merchant/report-engine/studio/clone",
          "POST /api/v1/merchant/report-engine/studio/verify",
          "GET /api/v1/merchant/report-engine/chrome",
          "GET /api/v1/merchant/report-engine/needs-migration"
        ],
        "workers": [],
        "transcripts": [
          "transcript-merchant-assets",
          "transcript-merchant-no-assets",
          "transcript-merchant-chrome"
        ],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-verify-transcripts"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "All 3 merchant AI transcripts (`report-merchant-assets`, `report-merchant-no-assets`, `chrome-merchant`), strict 6-model allow-listing, tenant isolation, and hourly quotas are verified byte-for-byte by `report_transcripts`."
        }
      }
    ]
  },
  {
    "id": "act-15",
    "number": 15,
    "title": "Infrastructure Operations — Backups, 4-Invariant PITR Drills, Object Storage Vault & Platform Monitor",
    "subtitle": "mTLS backup orchestration, 4-invariant scratch PITR restore drills, plane-scoped encrypted pgos2 object vault maintenance, all 14 autonomous platform checks, and the 5-layer synthetic seeder safety gate",
    "chapterTag": "Act 15 · Infrastructure & SRE",
    "storyPrologue": "A national payment gateway is only as trustworthy as its disaster recovery, encrypted evidence vault, and autonomous self-monitoring. In Act 15, Security Admin Salma Ben-Ali and Platform Engineer Youssef El-Kikly operate the mTLS backup daemon (`{{backupDaemon}}`) through full/delta backups, 4-invariant scratch PITR restore drills, and maker-checker backup policy updates; manage the plane-scoped encrypted `pgos2` object storage vault (`{{objectStorage}}`) across all 6 maintenance jobs and legal holds; validate all 14 autonomous Platform Monitor health checks auto-opening and auto-clearing operator cases; and prove the 5-layer production safety gate protecting the multi-year synthetic seeder.",
    "storyEpilogue": "End-to-end operational resilience is verified: automated PITR restore drills pass with 0.0000 ledger drift, immutable plane-scoped encrypted `pgos2` object custody holds under database triggers, autonomous 14-check incident detection self-heals cleanly, and the synthetic seeder fails closed in production. Now that the gateway is operating in full institutional posture, live day-two demands arrive in Act 16 — exercising every Evolution v2 runtime agility surface without downtime.",
    "personas": [
      "Salma Ben-Ali (Security Admin — Backup & Storage Maker)",
      "Independent Approval Checker (Backup Policy & Legal Hold Lift)",
      "Youssef El-Kikly (Platform SRE — Platform Monitor & Seeder Gate)"
    ],
    "estimatedMinutes": 55,
    "steps": [
      {
        "id": "act15-s01",
        "actId": "act-15",
        "sceneTitle": "Scene 15.1 · Backup Daemon, WAL Archive Health & 4-Invariant PITR Drills",
        "title": "Backups, WAL Lag & 4-Invariant Scratch PITR Restore Drills",
        "narrative": "Inspect the mTLS backup daemon (`{{backupDaemon}}`) health and PostgreSQL Write-Ahead Log (WAL) archive lag on `/system/backups`, trigger an idempotent Full or Delta backup, execute a 4-invariant Scratch Restore Drill proving recoverability with zero ledger drift, submit a Backup Policy schedule change through two-person maker-checker approval, and confirm remote destination and continuous WAL streaming capabilities.",
        "portal": "admin-front",
        "routePath": "/system/backups",
        "persona": "SECURITY_ADMIN (Maker) + SECURITY_ADMIN_CHECKER (approval:check)",
        "requiredAuthorities": [
          "security:read",
          "gateway:read",
          "security:write",
          "approval:check"
        ],
        "estimatedMinutes": 15,
        "beforeYouStart": [
          "Confirm your deployed Admin Portal (`{{adminFront}}`) and Backup Daemon (`{{backupDaemon}}`) endpoints are configured in UAT Studio's **Run Settings**.",
          "Have credentials ready for two distinct admin users provisioned in your target environment: an Admin (Maker) with `security:write` and an Admin (Checker) with `approval:check`.",
          "Sign in to the Admin Portal (`{{adminFront}}`) as Maker in one browser window and Checker in an Incognito/Private window.",
          "In the Maker window, click **Operations → Backups** (`/system/backups`)."
        ],
        "glossary": [
          {
            "term": "mTLS (Mutual TLS)",
            "meaning": "Two-way TLS 1.3 authentication where both client (`core-rs`) and server (`backup-daemon-rs` at `{{backupDaemon}}`) present cryptographic certificates issued by the internal CA; plain HTTP or missing client certs are rejected."
          },
          {
            "term": "WAL (Write-Ahead Log) & LSN",
            "meaning": "PostgreSQL's sequential transaction log (`WAL`) and Log Sequence Number (`LSN`) position. Archiving WAL continuously lets the gateway recover to any exact second between base backups."
          },
          {
            "term": "PITR (Point-in-Time Recovery)",
            "meaning": "Restoring a base backup plus replaying archived WAL segments up to a target timestamp or transaction."
          },
          {
            "term": "4-Invariant Scratch Restore Drill",
            "meaning": "An automated recovery test that restores the latest backup + WAL into isolated scratch databases and mathematically proves 4 checks: double-entry zero drift, shard balance parity, unbroken audit hash chain, and object storage parity."
          },
          {
            "term": "Idempotency-Key",
            "meaning": "A unique client-supplied HTTP header ensuring that retrying a backup trigger request returns the existing queued run instead of launching duplicate backups."
          }
        ],
        "learning": {
          "whyItExists": "Automates point-in-time recovery for PostgreSQL 18 core, the dedicated audit database, Redis, and object storage—and proves recoverability with automated scratch restore drills instead of trusting untested backups.",
          "underTheHood": "`core-rs` communicates with `backup-daemon-rs` at `{{backupDaemon}}` over TLS 1.3 mTLS and syncs run and drill catalog history into PostgreSQL. A Scratch Restore Drill restores the latest base backup and archived WAL into temporary scratch instances and checks double-entry balance (0.0000 drift), ledger shard parity, audit hash-chain continuity, and object storage parity. Backup policy edits return HTTP 202 and require a distinct checker to approve before the daemon reloads its schedule.",
          "keyInvariants": [
            "`walArchiveHealthy` is true only when the backup daemon is reachable AND WAL archive lag is within the configured alert threshold.",
            "Backup trigger requests honor `Idempotency-Key` and run asynchronously for `all`, `postgres_core`, `audit_db`, or `redis` without blocking API threads.",
            "Every Scratch Restore Drill verifies all 4 invariants (`doubleEntry`, `balanceParity`, `auditChain`, `objectStorage`) and signs the drill report.",
            "Updating the backup policy returns HTTP 202 (`BACKUP_POLICY` approval) and enforces maker ≠ checker server-side.",
            "Configured S3 (SigV4) and SSH/rclone remote storage tiers, continuous `pg_receivewal` streaming, and object-storage blob copy/KEK escrow are implemented natively, while unconfigured tiers fail closed with typed errors."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/09-backup-control.md",
            "/guide/cards/sg-trigger-backup",
            "/guide/cards/sg-run-restore-drill",
            "/guide/cards/sg-update-backup-policy"
          ],
          "academyRefs": [
            "track-platform-ops",
            "track-security-admin"
          ],
          "watchOutFor": [
            "All three backup scheduler cron expressions are evaluated in UTC, not Africa/Tripoli local time.",
            "Triggering a backup, starting a restore drill, and editing the backup policy each display an inline Safeguard Checklist modal before proceeding."
          ]
        },
        "checks": [
          {
            "id": "act15-s01-c1",
            "kind": "ROUTE",
            "label": "Inspect mTLS backup daemon health, WAL archive lag, and target status cards",
            "detail": "Verify that the Backups dashboard connects to the mTLS backup daemon (`{{backupDaemon}}`) and reports live WAL archive lag and storage targets.",
            "howTo": [
              "Open `{{adminFront}}/system/backups` (sidebar: **Operations → Backups**).",
              "Inspect the top health summary cards: daemon reachability, active backup engine mode, WAL archive health badge, current WAL lag (seconds and LSN), and configured backup targets.",
              "Open DevTools → **Network** and inspect `GET /api/v1/system/backups/overview` to confirm no storage credentials or secret keys appear in the JSON payload.",
              "Optional deployed-daemon check: SSH into `{{serverHost}}` (`ssh <user>@{{serverHost}}`) and run the command below to verify the Backup Daemon `/health` endpoint directly over mTLS using credentials and URL discovered dynamically from the running `pg-core-back*` `systemd` unit."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-ca://p' | tail -n1)\nCERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=backup-client-cert://p' | tail -n1)\nKEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=backup-client-key://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nBACKUP_URL=$(sudo grep -h '^BACKUP_DAEMON_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nsudo curl -sf --cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\" \"${BACKUP_URL:-{{backupDaemon}}}/health\" && echo \"\"",
            "expectedOutcome": "The page loads cleanly showing reachable mTLS daemon health, WAL archive status, merged run/drill history, and zero leaked credentials."
          },
          {
            "id": "act15-s01-c2",
            "kind": "UI_BUTTON",
            "label": "Trigger an idempotent Full or Delta backup and verify Safeguard Card",
            "detail": "Verify that triggering a backup shows the `sg-trigger-backup` safeguard checklist, queues the run with HTTP 202, and honors `Idempotency-Key` on replay.",
            "howTo": [
              "On `{{adminFront}}/system/backups`, click **Trigger Backup**.",
              "Review and acknowledge the inline Safeguard Checklist (`sg-trigger-backup`), choose **Delta** (or **Full**) and target `postgres_core` (or `all`), and submit.",
              "In DevTools → **Network**, verify `POST /api/v1/system/backups/trigger` returned HTTP 202 with a `QUEUED` run ID and an `Idempotency-Key` request header.",
              "Optional API check: replay the exact same request with the same `Idempotency-Key` and confirm it returns the existing run rather than spawning a second backup."
            ],
            "expectedOutcome": "Backup request returns HTTP 202 with a queued run ID, appears in the Backup Runs table, and replaying the same `Idempotency-Key` never spawns a duplicate run."
          },
          {
            "id": "act15-s01-c3",
            "kind": "UI_BUTTON",
            "label": "Run a 4-Invariant Scratch PITR Restore Drill",
            "detail": "Verify that launching a scratch restore drill displays the `sg-run-restore-drill` checklist and proves all four data-integrity invariants.",
            "howTo": [
              "On `{{adminFront}}/system/backups`, click **Run Restore Drill**.",
              "Review and acknowledge the inline Safeguard Checklist (`sg-run-restore-drill`) and confirm to start the drill.",
              "Watch the **Restore Drills** table refresh until the drill completes (typically 15–60 seconds depending on database size).",
              "Click the completed drill row to inspect the signed drill verification summary."
            ],
            "expectedOutcome": "The scratch restore drill completes and reports PASS across all 4 invariants: `doubleEntry` (0.0000 drift), `balanceParity`, `auditChain`, and `objectStorage`."
          },
          {
            "id": "act15-s01-c4",
            "kind": "DIALOG",
            "label": "Submit a Backup Policy edit and confirm HTTP 202 Maker-Checker queuing",
            "detail": "Verify that changing backup schedules or retention rules does not apply immediately, instead creating a pending `BACKUP_POLICY` approval request.",
            "howTo": [
              "On `{{adminFront}}/system/backups`, click **Edit Backup Policy**.",
              "Review the Safeguard Checklist (`sg-update-backup-policy`), make a minor safe change (for example, adjust `alertLagSeconds` or one of the 3 UTC cron schedules), and click **Submit Change**.",
              "Verify in DevTools → **Network** that `PUT /api/v1/system/backups/policy` returns HTTP 202 with `checkerRequired: true`."
            ],
            "expectedOutcome": "The policy change is NOT applied immediately; HTTP 202 creates a `PENDING_REVIEW` approval request (`subjectType: BACKUP_POLICY`) visible in **Governance → Approvals**."
          },
          {
            "id": "act15-s01-c5",
            "kind": "INVARIANT",
            "label": "Enforce Maker ≠ Checker on BACKUP_POLICY approval and verify audit trail",
            "detail": "Verify that the Maker cannot self-approve the backup policy change, while a distinct Checker approving updates the daemon live and writes an audit entry.",
            "howTo": [
              "As your Admin (Maker) account, open **Governance → Approvals** (`{{adminFront}}/approvals`), open the pending `BACKUP_POLICY` request, and confirm self-approval is blocked (or returns HTTP 409 `APPROVAL_MAKER_EQUALS_CHECKER` via API).",
              "Switch to your Checker browser window (signed in as your Admin Checker account), open **Governance → Approvals**, select the `BACKUP_POLICY` request, and click **Approve**.",
              "Open **Governance → Audit Log** (`/audit-logs`) and verify a `BACKUP_POLICY_UPDATED` entry was written."
            ],
            "expectedOutcome": "Self-approval is rejected (409); Checker approval transitions the request to `EXECUTED`, reloads the backup daemon policy without restarting it, and appends a `BACKUP_POLICY_UPDATED` audit row."
          },
          {
            "id": "act15-s01-c6",
            "kind": "PARITY",
            "label": "Verify remote S3/SSH tier fail-closed behavior and continuous WAL streaming status",
            "detail": "Verify that `backup-daemon-rs` exposes continuous `pg_receivewal` status, supports configured S3/SSH tiers, and fails closed cleanly for unconfigured remote destinations.",
            "howTo": [
              "On `{{adminFront}}/system/backups`, inspect the **Storage Destinations** / **WAL Streaming** panel.",
              "Confirm that local storage is active, continuous WAL streaming (`pg_receivewal`) status and object-storage blob copy / KEK escrow indicators are reported accurately.",
              "Check that any unconfigured `s3://` or `ssh://` remote tier is clearly marked unconfigured and fails closed with a typed error rather than silently succeeding."
            ],
            "expectedOutcome": "Configured S3 (SigV4) and SSH/rclone tiers work when credentials are present; unconfigured tiers fail closed with a typed error; continuous WAL streaming and object-storage copy/KEK escrow status are visible."
          }
        ],
        "apis": [
          "GET /api/v1/system/backups/overview",
          "POST /api/v1/system/backups/trigger",
          "POST /api/v1/system/backups/drill",
          "PUT /api/v1/system/backups/policy",
          "POST /api/v1/approvals/:id/approve"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [
          "sg-trigger-backup",
          "sg-run-restore-drill",
          "sg-update-backup-policy"
        ],
        "dataActionIds": [],
        "rustParity": {
          "status": "EXACT",
          "note": "The Rust backup daemon (`backup-daemon-rs`) implements mTLS control and WAL planes, idempotent job queuing, encrypted archive framing, PostgreSQL native full/delta/WAL backups, 4-invariant PITR restore drills, S3/SigV4 and SSH/rclone tiers, continuous `pg_receivewal`, and object-storage blob copy/KEK escrow."
        }
      },
      {
        "id": "act15-s02",
        "actId": "act-15",
        "sceneTitle": "Scene 15.2 · pgos2 Plane-Scoped Vault, 6 Maintenance Jobs & Legal Holds",
        "title": "Object & Asset Storage Vault — pgos2 Plane Isolation & Framing, 6 Maintenance Jobs & Legal Holds",
        "narrative": "Operate the shared encrypted object storage vault (`{{objectStorage}}`) across all four tabs on `/system/object-storage`: verify mTLS cluster health and manually run all 6 maintenance jobs (`gc`, `sweep`, `scrub`, `reconcile-locks`, `rewrap`, `av-scan`), browse plane-scoped encrypted `pgos2` objects and their append-only lock ledgers, inspect the Quarantine & AV Queue, confirm the append-only Access Audit Trail, and test immediate Place Legal Hold versus two-person maker-checker Lift Legal Hold.",
        "portal": "admin-front",
        "routePath": "/system/object-storage",
        "persona": "SECURITY_ADMIN (Maker) + APPROVAL_CHECKER (Legal Hold Lift Checker)",
        "requiredAuthorities": [
          "security:read",
          "security:write",
          "approval:check"
        ],
        "estimatedMinutes": 15,
        "beforeYouStart": [
          "Confirm your deployed Admin Portal (`{{adminFront}}`) and Object Storage Daemon (`{{objectStorage}}`) endpoints are configured in UAT Studio's **Run Settings**.",
          "Have your Admin (Maker) account signed in on one browser window and a distinct Admin (Checker) account signed in on an Incognito window.",
          "In the Maker window, click **Operations → Object & Asset Storage** (`{{adminFront}}/system/object-storage`)."
        ],
        "glossary": [
          {
            "term": "Object Storage Vault (`pgos2`)",
            "meaning": "A dedicated mTLS-only file vault (`{{objectStorage}}`) that stores KYB documents, bank statements, and report assets in encrypted 64 KiB AES-256-GCM chunks using the plane-bound `pgos2` wire format (legacy `pgos1` blobs are readable only on LIVE)."
          },
          {
            "term": "DEK / KEK Envelope Encryption",
            "meaning": "Each stored file gets its own random 32-byte Data Encryption Key (`DEK`), which is encrypted ('wrapped') by a versioned Key Encryption Key (`KEK`). Rotating a KEK only re-wraps small DEKs via the `rewrap` job."
          },
          {
            "term": "Database Guard Triggers",
            "meaning": "PostgreSQL triggers (`storage_objects_guard_trg` and `storage_object_locks_guard_trg`) that unconditionally block deleting metadata rows, shortening retention dates, or tampering with hashes—with zero override backdoors."
          },
          {
            "term": "Legal Hold",
            "meaning": "A compliance freeze placed immediately on an object so garbage collection can never purge it. Lifting a legal hold is high-risk and requires two-person maker-checker approval."
          },
          {
            "term": "Quarantine & AV Queue",
            "meaning": "The holding state for newly uploaded files awaiting antivirus scanning (`QUARANTINE_PENDING_AV`) or flagged as malicious (`INFECTED`), blocking normal downloads until cleared."
          }
        ],
        "learning": {
          "whyItExists": "Replaces risky database blobs and unencrypted local files with a single mTLS-protected, chunk-encrypted vault enforced by immutable PostgreSQL triggers so regulated evidence can never be silently deleted.",
          "underTheHood": "Every new object is written in `pgos2` plane-bound wire framing (`pgos2` magic + plane tag + 4-byte plaintext length + AES-256-GCM 64 KiB chunks + 16-byte authentication tags) with a per-object random DEK wrapped by a plane-derived active KEK; legacy `pgos1` blobs are readable only on LIVE. PostgreSQL triggers prevent deleting rows, mutating cryptographic fields, shortening `retain_until`, or purging locked/held objects. The background maintenance worker automates all 6 housekeeping passes on schedule.",
          "keyInvariants": [
            "`pgos2` plane-bound wire framing encodes `plaintextLength` in the 4-byte prefix and binds the execution plane in the envelope tag and chunk AAD; Rust `pg-objstore` tests cover cross-plane rejection while the frozen golden vectors retain the legacy `pgos1` format.",
            "PostgreSQL guard triggers forbid DELETE and retention shortening with zero bypass flags.",
            "Every authorized or denied object read attempt appends an immutable row to the Access Audit Trail (`storage_object_access_logs`).",
            "Placing a Legal Hold takes effect immediately; lifting a Legal Hold returns HTTP 202 (`STORAGE_LEGAL_HOLD`) and executes natively only after a second checker approves."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/13-object-storage.md",
            "/guide/cards/sg-place-legal-hold"
          ],
          "academyRefs": [
            "track-security-admin",
            "track-platform-ops"
          ],
          "watchOutFor": [
            "Placing a legal hold opens the inline `sg-place-legal-hold` safeguard checklist dialog; lifting a legal hold always requires signing in as a second Checker on `/approvals`."
          ]
        },
        "checks": [
          {
            "id": "act15-s02-c1",
            "kind": "ROUTE",
            "label": "Inspect Cluster Health tab and mTLS vault connectivity",
            "detail": "Verify that Tab 1 reports healthy mTLS connectivity to `object-storage-daemon-rs` at `{{objectStorage}}`, active KEK version, and per-namespace storage counts.",
            "howTo": [
              "Open `{{adminFront}}/system/object-storage` (sidebar: **Operations → Object & Asset Storage**).",
              "Stay on **Tab 1: Cluster Health**.",
              "Verify the mTLS vault status shows healthy/reachable, inspect the active KEK version badge, per-namespace object and lock counts, and maintenance worker heartbeat.",
              "Optional deployed-daemon check: SSH into `{{serverHost}}` (`ssh <user>@{{serverHost}}`) and run the command below to verify the Object Storage Daemon `/v1/health` endpoint directly over mTLS using credentials and URL discovered dynamically from the running `pg-core-back*` `systemd` unit."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=tls-ca://p' | tail -n1)\nCERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=obj-client-cert://p' | tail -n1)\nKEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=obj-client-key://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nOBJ_URL=$(sudo grep -h '^OBJECT_STORAGE_DAEMON_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nsudo curl -sf --cacert \"$CA\" --cert \"$CERT\" --key \"$KEY\" \"${OBJ_URL:-{{objectStorage}}}/v1/health\" && echo \"\"",
            "expectedOutcome": "Cluster Health displays a reachable mTLS vault at `{{objectStorage}}`, active KEK version, namespace usage metrics, and healthy maintenance worker status."
          },
          {
            "id": "act15-s02-c2",
            "kind": "UI_BUTTON",
            "label": "Manually trigger all 6 vault maintenance jobs",
            "detail": "Verify that all 6 bounded housekeeping jobs (`gc`, `sweep`, `scrub`, `reconcile-locks`, `rewrap`, and `av-scan`) execute cleanly and return structured counters.",
            "howTo": [
              "On **Tab 1: Cluster Health** of `/system/object-storage`, locate the **Maintenance Jobs** panel.",
              "Trigger each of the 6 jobs one by one: **GC (Garbage Collect)**, **Sweep**, **Scrub (Checksum Verify)**, **Reconcile Locks**, **Rewrap (KEK Rotation)**, and **AV Scan**.",
              "Inspect the returned result banner/counters for each job (scanned, purged, rewrapped, verified, discrepancies)."
            ],
            "expectedOutcome": "All 6 maintenance jobs complete with HTTP 200, report structured batch counters with zero unexpected errors, and append audit log entries."
          },
          {
            "id": "act15-s02-c3",
            "kind": "ROUTE",
            "label": "Browse encrypted objects, lock ledgers, and retention floors in Object Explorer",
            "detail": "Verify that Tab 2 displays encrypted `pgos2` metadata including SHA-256 checksum, chunk count, KEK version, active locks, and immutable retention floor.",
            "howTo": [
              "Switch to **Tab 2: Object Explorer** on `/system/object-storage`.",
              "Filter by a namespace that has stored objects (for example `KYB_DOCUMENTS`, `RECONCILIATION_STATEMENTS`, or `REPORT_STUDIO`).",
              "Click any object row to open its detail panel and inspect its SHA-256 checksum, chunk count, KEK version, active holder locks, and `retain_until` timestamp."
            ],
            "expectedOutcome": "Object Explorer lists filtered objects cleanly and displays complete cryptographic, lock-ledger, and immutable `retain_until` retention metadata."
          },
          {
            "id": "act15-s02-c4",
            "kind": "ROUTE",
            "label": "Inspect the Quarantine & AV Queue tab",
            "detail": "Verify that Tab 3 surfaces objects pending antivirus scanning or flagged as infected and prevents normal downloads of quarantined files.",
            "howTo": [
              "Switch to **Tab 3: Quarantine & AV Queue** on `/system/object-storage`.",
              "Inspect any objects in `QUARANTINE_PENDING_AV` or `INFECTED` state (or confirm the empty clean-queue state if all seeded documents already passed AV scan).",
              "If a quarantined item is present, confirm normal download actions are blocked while forensic metadata remains visible."
            ],
            "expectedOutcome": "Quarantine & AV Queue renders cleanly, displays scan status and forensic metadata, and blocks ordinary download access for quarantined or infected blobs."
          },
          {
            "id": "act15-s02-c5",
            "kind": "ROUTE",
            "label": "Verify the append-only Access Audit Trail tab",
            "detail": "Verify that every read attempt (both allowed downloads and denied attempts) is permanently recorded in `storage_object_access_logs`.",
            "howTo": [
              "Download or preview an authorized object (for example a KYB document or statement) so a fresh read event is generated.",
              "Switch to **Tab 4: Access Audit Trail** on `/system/object-storage`.",
              "Inspect the newest rows and confirm actor identity, decision (`ALLOWED` or `DENIED`), authority used, object ID, and timestamp appear."
            ],
            "expectedOutcome": "The Access Audit Trail displays append-only `ALLOWED` and `DENIED` access rows with accurate actor, authority, object ID, and timestamp fields."
          },
          {
            "id": "act15-s02-c6",
            "kind": "UI_BUTTON",
            "label": "Place a Legal Hold immediately, then Lift it via two-person Maker-Checker",
            "detail": "Verify that placing a legal hold takes immediate effect (blocking GC) while lifting a legal hold requires HTTP 202 `STORAGE_LEGAL_HOLD` approval by a second checker.",
            "howTo": [
              "On **Tab 2: Object Explorer**, open an active object and click **Place Legal Hold**.",
              "Review and confirm the Safeguard Checklist (`sg-place-legal-hold`), enter a reason, and submit—confirming the Legal Hold badge activates immediately.",
              "Now click **Lift Legal Hold** on the same object and verify the API returns HTTP 202 (`STORAGE_LEGAL_HOLD` approval pending) while the hold remains active.",
              "Switch to your Checker browser window (signed in as your Admin Checker account), open **Governance → Approvals** (`/approvals`), approve the `STORAGE_LEGAL_HOLD` request, and confirm the legal hold clears on `/system/object-storage`."
            ],
            "expectedOutcome": "Place Legal Hold activates immediately and protects the object from GC; Lift Legal Hold queues a 202 maker-checker request and clears the hold natively once approved by a distinct checker."
          },
          {
            "id": "act15-s02-c7",
            "kind": "WORKER",
            "label": "Confirm the Object Storage maintenance worker is active as a cluster singleton",
            "detail": "Verify that `ObjectStorageMaintenanceWorker` holds its leader lease and ticks cleanly on **Operations → Jobs & Outbox**.",
            "howTo": [
              "Navigate to **Operations → Jobs & Outbox** (`{{adminFront}}/system/jobs-outbox`) and open the **Runtime Workers** tab.",
              "Locate `ObjectStorageMaintenanceWorker` (and `KybScanWorker`) in the worker list.",
              "Check the active leader status, last tick timestamp, and error count."
            ],
            "expectedOutcome": "`ObjectStorageMaintenanceWorker` appears active under cluster leader election with recent healthy ticks and zero fatal errors."
          }
        ],
        "apis": [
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
          "DELETE /api/v1/system/object-storage/objects/:id/legal-hold"
        ],
        "workers": [
          "ObjectStorageMaintenanceWorker",
          "KybScanWorker"
        ],
        "transcripts": [],
        "safeguardCards": [
          "sg-place-legal-hold"
        ],
        "dataActionIds": [],
        "rustParity": {
          "status": "EXACT",
          "note": "The Rust object storage daemon (`object-storage-daemon-rs` at `{{objectStorage}}`), `pgos2` plane-bound encryption framing, all 6 maintenance jobs, immediate Place Legal Hold, and maker-checker `STORAGE_LEGAL_HOLD` lift execution are all natively implemented."
        }
      },
      {
        "id": "act15-s03",
        "actId": "act-15",
        "sceneTitle": "Scene 15.3 · Autonomous 14-Check Platform Monitor & Core Storage Timers",
        "title": "Platform Monitor Worker — All 14 Autonomous Checks & Self-Healing Operator Cases",
        "narrative": "Inspect the 60-second leader-elected Platform Monitor worker as it runs all 14 autonomous infrastructure and money-path health checks (plus its meta self-failure check), observe how tripped conditions open exactly one deduplicated case on `/operator-cases` and automatically resolve once healthy again, and inspect the two in-process storage timers handling async request logging and replica read-lag routing.",
        "portal": "admin-front",
        "routePath": "/operator-cases",
        "persona": "PLATFORM_SRE / OPERATIONS_ADMIN",
        "requiredAuthorities": [
          "operator_case:read",
          "operator_case:write",
          "security:read"
        ],
        "estimatedMinutes": 13,
        "beforeYouStart": [
          "Confirm your deployed Admin Portal (`{{adminFront}}`) is configured in UAT Studio's **Run Settings** and sign in using an Admin account provisioned for your target environment with `operator_case:read`, `operator_case:write`, and `security:read` authorities.",
          "Optional (non-production / staging environments only): run the Data Lab action **Backfill Operator Cases** (or run `cases backfill` via the deployed `core-rs` binary on `{{serverHost}}`) if you want curated showcase cases visible alongside live monitor cases.",
          "Keep two Admin Portal tabs open: **Operations → Operator Cases** (`{{adminFront}}/operator-cases`) and **Operations → Jobs & Outbox** (`{{adminFront}}/system/jobs-outbox`)."
        ],
        "glossary": [
          {
            "term": "Leader-Elected Singleton Worker",
            "meaning": "A background worker guarded by a PostgreSQL advisory lock so that even when multiple `core-rs` replicas run in production, only one node executes the 60-second monitor tick at a time."
          },
          {
            "term": "Keyed Deduplicated Operator Case",
            "meaning": "An incident ticket tagged with a deterministic key (like `platform.redis_unreachable` or `platform.outbox_age`) so repeated 60-second failures update the same ticket instead of flooding operators with duplicates."
          },
          {
            "term": "Meta Self-Failure Check",
            "meaning": "A safety net (`platform.monitor_check_failed:<check_id>`) that opens an operator case if a health check itself throws exceptions 3 ticks in a row, while keeping the other 13 checks running."
          },
          {
            "term": "Dedicated Log Sink",
            "meaning": "An in-process background timer (`DedicatedPostgresLogSink`) that flushes HTTP request/access logs in batches to the dedicated log database so logging never slows down payment requests."
          },
          {
            "term": "Replica Read-After-Write LSN Routing",
            "meaning": "A read-pool timer (`PostgresReplicaReadStore`) that monitors read-replica replication lag and routes safe read queries to a replica only when its LSN is caught up with the caller's recent write."
          }
        ],
        "learning": {
          "whyItExists": "Turns silent operational failures—stalled workers, lagging ledger checkpoints, clogged outboxes, expiring mTLS certificates, unreachable Redis, stuck UNKNOWN payment attempts, unscheduled refunds, or unhealthy daemons—into exactly one actionable, self-healing operator case.",
          "underTheHood": "Every 60 seconds, the leader-elected `PlatformMonitorWorker` evaluates all 14 checks. Tripped checks open a single deduplicated case keyed by `platform.<check>[:<key>]`. As soon as the underlying condition clears on a later tick, the worker automatically resolves that case with a system event. If a check throws 3 consecutive errors, the worker isolates the failure and opens `platform.monitor_check_failed:<id>`. In parallel, the dedicated log sink batches access logs asynchronously and the replica read store tracks replica lag.",
          "keyInvariants": [
            "All 14 check IDs are active: `worker_stale`, `checkpoint_stale`, `outbox_age`, `audit_outbox_age`, `background_job_age`, `kyb_scan_backlog`, `journal_default_rows`, `cert_expiry`, `redis_unreachable`, `stale_unknown`, `refund_unscheduled`, `communication`, `object_storage`, and `backup`.",
            "Repeated failing ticks never create duplicate operator cases for the same incident key.",
            "Restoring health automatically resolves the open keyed case; a future recurrence opens a fresh case.",
            "Three consecutive exceptions inside any single check raise `platform.monitor_check_failed:<id>` without halting the remaining 13 checks."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/05-workers.md",
            "project-design/parts/01-core-back/06-storage-engine.md"
          ],
          "academyRefs": [
            "track-platform-ops"
          ],
          "watchOutFor": [
            "Infrastructure probes (certificate expiry, Redis, backup daemon, communication transport, and object storage) are injected at boot, and communication readiness alerts also fan out `COMMUNICATION_ALERT` notices.",
            "Only replica-routed read endpoints emit `x-pg-served-by` response headers; read routes also validate UUID path parameters up front and return clean HTTP 400/404 errors instead of generic 500s."
          ]
        },
        "checks": [
          {
            "id": "act15-s03-c1",
            "kind": "WORKER",
            "label": "Confirm Platform Monitor is running every 60s under leader election",
            "detail": "Verify that `PlatformMonitorWorker` is registered, holds the cluster advisory lease, and completes 60-second ticks without errors.",
            "howTo": [
              "Open **Operations → Jobs & Outbox** (`{{adminFront}}/system/jobs-outbox`) and click the **Runtime Workers** tab.",
              "Find `PlatformMonitorWorker` in the table and note its cadence (60s), leader status, and last tick timestamp.",
              "Wait 60 seconds and refresh to confirm the last tick timestamp advances cleanly."
            ],
            "expectedOutcome": "`PlatformMonitorWorker` shows active leader ownership, healthy 60-second tick progression, and normal tick latency."
          },
          {
            "id": "act15-s03-c2",
            "kind": "INVARIANT",
            "label": "Audit the 6 worker, checkpoint, and queue backlog checks",
            "detail": "Verify that the 6 throughput and queue health checks (`worker_stale`, `checkpoint_stale`, `outbox_age`, `audit_outbox_age`, `background_job_age`, `kyb_scan_backlog`) evaluate cleanly.",
            "howTo": [
              "Open **Operations → Operator Cases** (`{{adminFront}}/operator-cases`) and filter by source or key prefix `platform.`.",
              "Confirm none of `worker_stale`, `checkpoint_stale`, `outbox_age`, `audit_outbox_age`, `background_job_age`, or `kyb_scan_backlog` are spuriously firing on a healthy deployed environment.",
              "From your operator workstation / repo checkout, run the worker crate unit tests below to confirm the threshold-tripping logic for these 6 checks is verified automatically."
            ],
            "command": "cd backend-rs && cargo test -p pg-workers platform_monitor",
            "expectedOutcome": "All 6 queue/worker checks remain green on a healthy stack and pass their automated threshold-tripping tests."
          },
          {
            "id": "act15-s03-c3",
            "kind": "INVARIANT",
            "label": "Audit the 5 storage, certificate, Redis, vault, and backup health checks",
            "detail": "Verify that `journal_default_rows`, `cert_expiry`, `redis_unreachable`, `object_storage`, and `backup` evaluate accurately.",
            "howTo": [
              "On `{{adminFront}}/operator-cases`, confirm none of those 5 infrastructure checks have open false-positive cases while the deployed environment is healthy.",
              "Cross-check `/system/backups` and `/system/object-storage` to confirm both mTLS daemons report healthy.",
              "Inspect the `pg-workers` monitor test output from Check 2 to verify failure detection for partition spillover, expiring certificates, unreachable Redis, and unhealthy daemons."
            ],
            "expectedOutcome": "All 5 infrastructure checks report healthy when services are up and produce actionable diagnostic findings when faulted."
          },
          {
            "id": "act15-s03-c4",
            "kind": "INVARIANT",
            "label": "Audit the 3 money-path and notification checks (stale UNKNOWN, unscheduled refunds, comms)",
            "detail": "Verify that `stale_unknown`, `refund_unscheduled`, and `communication` catch stuck payment attempts, unscheduled approved refunds, and broken notification transports.",
            "howTo": [
              "On `{{adminFront}}/operator-cases`, inspect any seeded or live cases tied to aged `UNKNOWN` payment attempts, unscheduled refunds, or notification transport health.",
              "If you ran Data Lab's **Backfill Operator Cases**, verify the showcased `UNKNOWN` / reconciliation cases appear with structured context and action buttons.",
              "Verify that the `pg-workers` platform monitor test suite covers `stale_unknown`, `refund_unscheduled`, and `communication` alerts."
            ],
            "expectedOutcome": "Stuck money-path states and misconfigured notification transports automatically surface as keyed operator cases."
          },
          {
            "id": "act15-s03-c5",
            "kind": "ROUTE",
            "label": "Verify deduplicated auto-open and automatic self-resolution on /operator-cases",
            "detail": "Verify that a fault opens exactly one case per key (never duplicating on subsequent ticks) and auto-resolves as soon as health is restored.",
            "howTo": [
              "On a non-production staging target, trigger a safe, reversible condition—for example, temporarily stop a secondary backup or object-storage `systemd` service on `{{serverHost}}` (or inspect an injected fault in the automated `platform_monitor` test from your operator workstation / repo checkout).",
              "Wait one 60-second monitor tick and refresh `{{adminFront}}/operator-cases` to confirm exactly ONE open case appears for that `platform.<check>` key.",
              "Wait a second 60-second tick to prove no duplicate case is created, then restart the `systemd` service on `{{serverHost}}` and wait one more tick.",
              "Refresh `/operator-cases` (including Resolved cases) and inspect the case timeline."
            ],
            "expectedOutcome": "Exactly one operator case opens for the fault key (zero duplicates across ticks), and once the service recovers the case automatically flips to `RESOLVED` with a system resolution event."
          },
          {
            "id": "act15-s03-c6",
            "kind": "INVARIANT",
            "label": "Verify meta self-failure isolation (platform.monitor_check_failed:<id>)",
            "detail": "Verify that 3 consecutive exceptions inside one check open a meta operator case without crashing the monitor worker or starving the other 13 checks.",
            "howTo": [
              "From your operator workstation / repo checkout, run the targeted Platform Monitor failure-isolation unit tests in `pg-workers`.",
              "Confirm the test exercises 3 consecutive probe errors and asserts that `platform.monitor_check_failed:<id>` is raised while other checks continue ticking."
            ],
            "command": "cd backend-rs && cargo test -p pg-workers monitor_check_failed",
            "expectedOutcome": "After 3 consecutive exceptions, the broken check raises `platform.monitor_check_failed:<id>` while the remaining 13 checks keep executing on schedule."
          },
          {
            "id": "act15-s03-c7",
            "kind": "WORKER",
            "label": "Verify async request log batching and replica read-routing headers",
            "detail": "Verify that the in-process log sink flushes logs asynchronously without blocking HTTP traffic and that replica-safe read routes use the replica-aware read pool.",
            "howTo": [
              "Open `{{adminFront}}/merchants` (sidebar: **Onboarding → Merchants**) with DevTools → **Network** open.",
              "Inspect the response headers on `GET /api/v1/merchants` for replica-routing metadata (`x-pg-served-by` when a read replica is configured, or primary fallback when running single-node).",
              "Test sending a malformed UUID to a read endpoint (e.g., `/api/v1/merchants/not-a-uuid`) to confirm it returns a clean typed 400/404 rather than a generic 500."
            ],
            "expectedOutcome": "Read requests complete briskly without waiting on log flushes, respect replica lag / primary fallback cleanly, and return typed 400/404 responses on malformed UUIDs."
          }
        ],
        "apis": [
          "GET /api/v1/operator-cases",
          "GET /api/v1/system/jobs-outbox",
          "GET /api/v1/merchants"
        ],
        "workers": [
          "PlatformMonitorWorker",
          "DedicatedPostgresLogSink",
          "PostgresReplicaReadStore"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-seed-case-showcase"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "All 14 Platform Monitor checks and the meta self-failure guard run natively in `pg-workers` with injected infrastructure probes. Accepted note DEV-076: read endpoints validate malformed UUID path parameters up front (returning typed 400/404 instead of an untyped 500) and route replica-safe reads through the replica-aware read pool.",
          "deviationIds": [
            "DEV-076"
          ]
        }
      },
      {
        "id": "act15-s04",
        "actId": "act-15",
        "sceneTitle": "Scene 15.4 · Multi-Year Synthetic History & Production Kill-Switch Gate",
        "title": "Multi-Year Synthetic Seeder & 5-Layer Production Safety Gate",
        "narrative": "Audit the 5-layer production safety gate protecting the synthetic data seeder, run the deterministic `COMPACT` multi-year profile (65 merchants, 15,000 payment attempts across 3.5 years of Libyan market seasonality), verify all 50 writable database tables load cleanly across 78 foreign-key edges, read the post-seed audit proving 0 violations and exact `0.0000` ledger drift, and confirm re-running with the same seed key skips cleanly via the completion marker.",
        "portal": "cli-backend",
        "routePath": "backend-rs/bins/core-rs/src/synthetic_seed",
        "persona": "PLATFORM_SRE / QA_LEAD (Staging Operator CLI)",
        "requiredAuthorities": [
          "CLI_LOCAL_OPERATOR"
        ],
        "estimatedMinutes": 12,
        "beforeYouStart": [
          "Confirm your non-production staging target is configured in UAT Studio's **Run Settings** and that PostgreSQL 18 (`{{postgresHost}}:{{postgresPort}}`), Fake Rails (`{{fakeRailsApi}}`), and the Object Storage Vault (`{{objectStorage}}`) are reachable.",
          "Open a terminal on your operator workstation / repo checkout (or SSH into `{{serverHost}}` to invoke the deployed `core-rs` binary discovered via `systemd`).",
          "Double-check your `DATABASE_URL` points strictly to your non-production / staging PostgreSQL database at `{{postgresHost}}:{{postgresPort}}` (NEVER a production database)."
        ],
        "glossary": [
          {
            "term": "5-Layer Production Safety Gate",
            "meaning": "Five mandatory environment and live-handshake checks that abort the synthetic seeder before writing a single row if any production-safety flag is missing or any configured gateway URL points outside the allowed test hosts."
          },
          {
            "term": "Seeder Profiles (COMPACT / STANDARD / STRESS)",
            "meaning": "Deterministic dataset sizes: COMPACT (65 merchants / 15k attempts / 3.5y), STANDARD (250 / 120k / 3.5y), and STRESS (1,200 / 500k / 4.0y)."
          },
          {
            "term": "Topological FK Ordering",
            "meaning": "Writing 50 database tables in strict parent-before-child dependency order across 78 foreign-key relationships (including monthly ledger partitions and circular dispute/adjustment links) with zero constraint errors."
          },
          {
            "term": "Post-Seed Audit (0.0000 Drift)",
            "meaning": "An automatic SQL audit executed immediately after seeding that verifies 0 invariant violations, maker ≠ checker on every approval, and exact `0.0000` double-entry ledger balance across 19 audited tables."
          },
          {
            "term": "Idempotent Completion Marker",
            "meaning": "A stamp saved in `platform_settings` keyed by `SYNTHETIC_SEED_KEY` so accidentally re-running the same seed key exits cleanly instead of duplicating years of data."
          }
        ],
        "learning": {
          "whyItExists": "Produces 3.5–4 years of realistic Libyan payment-gateway history (Ramadan peaks, Eid troughs, Friday prayer windows, salary-day surges, disputes, AML holds, reconciliation sweeps, and encrypted Vault files) for realistic testing and benchmarking while guaranteeing the seeder can never run against production.",
          "underTheHood": "Before generating any data, the 5-layer safety gate validates test-server flags, allowed Fake Rails hosts, and a live 10-second handshake with Fake Rails. Nine chronological generators then build 56 in-memory collections (50 persisted in topological FK order across 78 edges), sync synthetic transactions to Fake Rails, upload encrypted KYB/statement blobs to the plane-scoped `pgos2` Vault, run a real-SQL post-seed audit checking 0.0000 drift, and record the completion marker in `platform_settings`.",
          "keyInvariants": [
            "All 5 safety gate checks must pass on a non-production testing server: `TESTING_SERVER=true` (`deployment.testing_server`, carrying a valid signed deploy attestation), `FAKE_RAILS_ENABLED=true`, `FAKE_RAILS_ALLOWED_HOSTS` covering every gateway base URL, a `DATABASE_URL` whose `system_execution_plane` row allows emulated providers (`allow_fake_rails=true`), and a live seeder handshake. Production refuses the testing-server designation; `IS_TEST_SERVER` and `FAKE_RAILS_ALLOW_IN_PRODUCTION` are deprecated/ignored.",
            "Dataset volumes scale deterministically by profile: COMPACT (65 merchants / 15k attempts), STANDARD (250 / 120k), and STRESS (1,200 / 500k).",
            "Post-seed audit proves 0 database or invariant violations and exact `0.0000` ledger drift across all 19 audited tables.",
            "Re-running with the same `SYNTHETIC_SEED_KEY` detects the `platform_settings` completion marker and skips cleanly without duplicating rows."
          ],
          "guideRefs": [
            "project-design/parts/01-core-back/10-synthetic-seeder.md"
          ],
          "academyRefs": [
            "track-platform-ops"
          ],
          "watchOutFor": [
            "The 5-layer safety gate inspects test flags and gateway host allow-lists rather than the PostgreSQL hostname itself—always verify your `DATABASE_URL` before running.",
            "Bulk inserts span 50 tables outside a single giant transaction; always use a clean test database or a fresh `SYNTHETIC_SEED_KEY`."
          ]
        },
        "checks": [
          {
            "id": "act15-s04-c1",
            "kind": "INVARIANT",
            "label": "Prove all 5 layers of the Production Safety Gate fail closed",
            "detail": "Verify that missing or misconfigured safety flags abort the seeder immediately with a typed error before writing a single database row.",
            "howTo": [
              "From your operator workstation / repo checkout (with `DATABASE_URL` pointed at `{{postgresHost}}:{{postgresPort}}`), run the synthetic seeder with `TESTING_SERVER=false` using the command below.",
              "Observe the immediate typed rejection (`SEEDER_BLOCKED_NOT_TEST_SERVER`) before any database writes occur.",
              "Optionally repeat with `FAKE_RAILS_ENABLED=false` (expect `SEEDER_BLOCKED_FAKE_RAILS_DISABLED`) or run the safety-gate unit tests via `cargo test -p core-rs synthetic_seed`; `IS_TEST_SERVER` and `FAKE_RAILS_ALLOW_IN_PRODUCTION` are deprecated/ignored (use `deployment.testing_server`/`TESTING_SERVER`)."
            ],
            "command": "cd backend-rs && TESTING_SERVER=false SYNTHETIC_SEED_PROFILE=COMPACT cargo run -p core-rs -- seed synthetic",
            "expectedOutcome": "Each violated safety layer aborts immediately with its typed `SEEDER_BLOCKED_*` error code and writes zero rows to PostgreSQL."
          },
          {
            "id": "act15-s04-c2",
            "kind": "API",
            "label": "Run the COMPACT multi-year synthetic seeder profile",
            "detail": "Execute the COMPACT profile (65 merchants, 8,500 payment links, 15,000 payment attempts over 3.5 years) via CLI or Data Lab.",
            "howTo": [
              "From your operator workstation / repo checkout (with `DATABASE_URL` targeting your staging PostgreSQL at `{{postgresHost}}:{{postgresPort}}`, or by triggering **Run Multi-Year Synthetic Seeder (COMPACT)** in UAT Studio's Data Lab), run the COMPACT synthetic seeder command below.",
              "Ensure Sandbox emulated providers are provisioned first if starting from a brand-new database (`core-rs seed sandbox-providers`, Sandbox database only) and run the seeder against an attested non-production testing server.",
              "Watch the progress log step through all 9 chronological generators (`01_adminAndStaff` through `09_operatorCases`), Fake Rails sync, and encrypted Vault uploads."
            ],
            "command": "cd backend-rs && SYNTHETIC_SEED_PROFILE=COMPACT SYNTHETIC_SEED_KEY=uat-studio-compact-v1 cargo run -p core-rs -- seed synthetic",
            "expectedOutcome": "All 9 chronological generators complete cleanly, syncing synthetic payment attempts to Fake Rails and uploading encrypted KYB and bank statement files to the Vault."
          },
          {
            "id": "act15-s04-c3",
            "kind": "INVARIANT",
            "label": "Verify topological FK write order across all 50 tables and 78 edges",
            "detail": "Confirm the bulk writer commits all 50 writable collections—including monthly `journal_lines` partitions and dispute/adjustment links—with zero constraint errors.",
            "howTo": [
              "Review the bulk-write summary lines printed at the end of the COMPACT seeder run from Check 2.",
              "Confirm every one of the 50 writable tables reports inserted row counts with zero PostgreSQL foreign-key (`23503`) or check-constraint (`23514`) errors."
            ],
            "expectedOutcome": "All 50 collections across 78 foreign-key edges commit cleanly with zero constraint violations."
          },
          {
            "id": "act15-s04-c4",
            "kind": "INVARIANT",
            "label": "Inspect the Post-Seed Audit output (0 violations and exact 0.0000 drift)",
            "detail": "Verify that the automatic real-SQL post-seed audit confirms zero invariant violations and exact 4-decimal ledger balance.",
            "howTo": [
              "Read the final **Post-Seed Audit** section printed by the seeder run from Check 2.",
              "Confirm it reports `0` invariant violations, `0` database violations, maker ≠ checker on all seeded approvals, and exact `0.0000` double-entry ledger drift.",
              "Optionally open **Finance → Ledger Audit & Invariant** (`{{adminFront}}/invariant`) in the Admin Portal to confirm the UI also shows `0.0000` drift."
            ],
            "expectedOutcome": "Post-seed audit reports 0 invariant violations, 0 DB violations, 100% maker ≠ checker compliance, and exact `0.0000` ledger drift across all 19 audited tables."
          },
          {
            "id": "act15-s04-c5",
            "kind": "INVARIANT",
            "label": "Verify COMPACT/STANDARD/STRESS profiles and Africa/Tripoli market seasonality",
            "detail": "Verify that generated transaction timestamps accurately reflect Libyan seasonality (Ramadan peaks, Eid troughs, Friday prayer dip, and salary-day spikes).",
            "howTo": [
              "Open the Admin Portal at `{{adminFront}}/reports/catalog` or **Finance → Profitability** and inspect the multi-year transaction volume trend.",
              "Or, from your operator workstation / repo checkout, run the seeder unit tests below covering profile definitions (`COMPACT`, `STANDARD`, `STRESS`) and Tripoli seasonality curves (Ramadan 1.8x, Eid 0.55x, Friday 11:30–14:30 Tripoli window, salary spikes 1.35x)."
            ],
            "command": "cd backend-rs && cargo test -p core-rs synthetic_seed",
            "expectedOutcome": "Profile volume targets and Africa/Tripoli business-hour/seasonal curves pass verification and appear realistically across multi-year charts."
          },
          {
            "id": "act15-s04-c6",
            "kind": "INVARIANT",
            "label": "Confirm idempotent skip via the platform_settings completion marker",
            "detail": "Verify that running the seeder a second time with the exact same `SYNTHETIC_SEED_KEY` skips cleanly without duplicating any rows.",
            "howTo": [
              "From your operator workstation / repo checkout, re-run the exact same COMPACT seeder command with the same `SYNTHETIC_SEED_KEY=uat-studio-compact-v1`.",
              "Observe the startup output detecting the completion marker in `platform_settings`."
            ],
            "command": "cd backend-rs && SYNTHETIC_SEED_PROFILE=COMPACT SYNTHETIC_SEED_KEY=uat-studio-compact-v1 cargo run -p core-rs -- seed synthetic",
            "expectedOutcome": "The second invocation detects the completion marker in `platform_settings` and exits 0 immediately without inserting duplicate records."
          }
        ],
        "apis": [
          "POST /portal-api/internal/seeder-handshake",
          "POST /portal-api/internal/seeder-sync"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-seed-synthetic-compact",
          "cli-seed-sandbox-providers"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "`core-rs seed synthetic` natively runs all 5 safety-gate checks, all 9 chronological generators across 56 collections, Vault/Fake Rails/KYB/statement enrichment, and the real-SQL post-seed audit with 0.0000 drift."
        }
      }
    ]
  }
];
