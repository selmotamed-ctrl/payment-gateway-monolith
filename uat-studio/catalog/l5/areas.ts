import type { AreaPage } from "./types.ts";

// Transcribed verbatim from design/16-uat-redesign/build/data/areas.md.
export const AREAS: AreaPage[] = [
  {
    "id": "A01",
    "path": "/areas/A01",
    "wallName": "Engine block & status board",
    "title": "A01 — Engine block & status board",
    "wallCaption": "A01 — Engine block & status board",
    "redTag": "It starts on the wrong ground, or nobody knows what is actually running.",
    "missingPart": "one engine per plane with a keyed ignition and a status board, plus the tool that builds and checks the host.",
    "wallPicture": "Under the floor sits a riveted engine block with an ignition key (schema + plane check), a small status board above it (release, leader, workers) and a tool chest beside it labelled pgctl with pg-bench on the lid.",
    "surface": "Ten binaries run the machine: core-rs (one for the Live plane, one for the Sandbox plane), admin-edge, merchant-edge, checkout-edge, fake-rails-rs, backup-daemon-rs, object-storage-daemon-rs, wal-fetch, pgctl and pg-bench. The core starts in a fixed order: read the command → load configuration, provider policy, attestation and plane fence → refuse a database with the wrong schema version or wrong execution plane → open database pools → bind its mTLS listener → only then start the background workers. A refused boot is explicit. The deploy engine pgctl builds, provisions and verifies the host: .env-first deploy/deploy.sh → pgctl up (preflight, PKI, upload, firewall, storage, migrations/seeds, Nginx/TLS, verification, watch); --fast is the development path and refuses production. Everything else on the wall stands on this block.",
    "firstAction": {
      "id": "area-a01-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal http://127.0.0.1:8080/, signed in as dev-admin@payment-gateway.local (COMPLIANCE, wildcard authority). Menu Operations → Jobs & Outbox; direct link http://127.0.0.1:8080/system/jobs-outbox.",
        "do": "open Jobs & Outbox and read the summary block (outbox, jobs, ledger shards, notifications).",
        "enter": "nothing.",
        "see": "the page title is Jobs & Outbox; the summary loads with live counts from GET /api/v1/admin/system/jobs-outbox/summary. In the seed snapshot: unpublished outbox 0, jobs in 24 h 0, failed notifications 28, ledger shards 2,847, shards behind 0. Numbers move as workers run.",
        "meaning": "the engine is listening and its helpers are ticking; a refused boot would produce no summary at all.",
        "ifNot": "page blank or error → the admin edge or core is down or the core refused to boot. Read the core readiness http://127.0.0.1:24000/health (Live) or http://127.0.0.1:24005/health (Sandbox); expect {\"status\":\"ok\",...}. A refusal names the reason (schema mismatch, plane mismatch, attestation). Do not retry blindly."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "one core process per execution plane; the schema gate compares schema_versions with the compiled required version (currently 54, 83 migrations); the plane fence reads system_execution_plane in the database and matches EXECUTION_PLANE. Workers are registered after the HTTP listener binds, so a health page that lists them proves startup completed. pgctl stages are idempotent and checkpointed; pgctl verify probes every service on the host."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "GET http://127.0.0.1:24000/health → 200 {\"status\":\"ok\",\"release\":\"v0.1.0-…\"}; GET /api/v1/admin/system/jobs-outbox/summary → JSON with top-level unpublishedOutbox, auditOutboxQueued, jobs24h ({queued,running,succeeded,failed}), failedNotifications and ledger ({shards,shardsBehind,maxPendingLines,…}). Sources: backend-rs/bins/core-rs/src/main.rs:183-251,500-624; crates/pg-db/src/schema_gate.rs; core-rs/src/security/plane_fence.rs; pgctl/src/orchestrate.rs. - Where the wall strains: the pain is invisible while the engine works; the red tag is hypothetical until a wrong boot or an outage. - Related parts: A11 alarm board, A13 time machine, A18 tool shelf."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a01-jobs-outbox"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "one core process per execution plane; the schema gate compares schema_versions with the compiled required version (currently 54, 83 migrations); the plane fence reads system_execution_plane in the database and matches EXECUTION_PLANE. Workers are registered after the HTTP listener binds, so a health page that lists them proves startup completed. pgctl stages are idempotent and checkpointed; pgctl verify probes every service on the host."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET http://127.0.0.1:24000/health → 200 {\"status\":\"ok\",\"release\":\"v0.1.0-…\"}; GET /api/v1/admin/system/jobs-outbox/summary → JSON with top-level unpublishedOutbox, auditOutboxQueued, jobs24h ({queued,running,succeeded,failed}), failedNotifications and ledger ({shards,shardsBehind,maxPendingLines,…}). Sources: backend-rs/bins/core-rs/src/main.rs:183-251,500-624; crates/pg-db/src/schema_gate.rs; core-rs/src/security/plane_fence.rs; pgctl/src/orchestrate.rs. - Where the wall strains: the pain is invisible while the engine works; the red tag is hypothetical until a wrong boot or an outage. - Related parts: A11 alarm board, A13 time machine, A18 tool shelf."
      }
    ],
    "strain": "the pain is invisible while the engine works; the red tag is hypothetical until a wrong boot or an outage.",
    "related": [
      {
        "label": "A11 alarm board",
        "href": "/areas/A11"
      },
      {
        "label": "A13 time machine",
        "href": "/areas/A13"
      },
      {
        "label": "A18 tool shelf.",
        "href": "/areas/A18"
      }
    ],
    "verifierIds": [
      "area-a01-jobs-outbox"
    ]
  },
  {
    "id": "A02",
    "path": "/areas/A02",
    "wallName": "Switchboard & recipe cards",
    "title": "A02 — Switchboard & recipe cards",
    "wallCaption": "A02 — Switchboard & recipe cards",
    "redTag": "A buyer sees no way to pay — or the gateway talks to a bank in the wrong language.",
    "missingPart": "a plug board (gateways, rails, routes) and one written recipe per bank (flows) with a policy guard.",
    "wallPicture": "Above the rail hangs a switchboard with plugs for 20 provider families and recipe cards on hooks; a small box on the switch reads Provider policy.",
    "surface": "The catalog records the gateway, its versions, environments, authentication, credential sets, rails, rail fields, routes, flows and flow steps (HTTP, compute, render, wait, assert, branch), status rules, error maps, confirmation channels, poll policies, commission profiles and velocity rules. A gateway record moves DRAFT → SANDBOX_VERIFIED → PENDING_APPROVAL → LIVE → SUSPENDED/RETIRED. Twenty provider families are seeded on this test server and played by Fake Rails: cbl_lypay, dpay, edfali, evo_pay, gpay_libya, hawelli, libyana, masrefy, moamalat, mobicash, mpgs, mypay, neompay, numo_pay, onepay, plutu, sadad, sahara, tlync, yussor. Provider policy checks four axes — deployment environment, execution plane, provider source, provider environment: on this non-production testing server emulated providers are allowed with a valid attestation; official sandbox on Live is off by default; production allows only official production. The visible-rails resolver decides which rails appear at checkout by whitelists, commission hierarchy, credential policy, health/canary, limits and daily caps, maintenance windows, scope, ranking and exclusion reasons. Every outbound call is logged in gateway_wire_logs.",
    "firstAction": {
      "id": "area-a02-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Gateways → Routes; direct link http://127.0.0.1:8080/routes.",
        "do": "open Routes and read the summary and the list.",
        "enter": "nothing.",
        "see": "20 routes load, each ACTIVE and HEALTHY, with 20 rail–gateway pairs (one rail wired to one gateway record, for example Edfali). The matching API summary returns 20 healthy routes.",
        "meaning": "a rail appears at the checkout counter only because an active, healthy route plugs it into a gateway recipe; no route means no way to pay.",
        "ifNot": "zero routes or an error page → the provider seed did not run on this database (operator restore/seed step missing), not a UI filter. Fewer than 20 but more than 0 → a route is paused or the provider seed is partial; inspect one route's health before blaming checkout."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "a rail is offered only when a route row matches the link scope/amount and the resolver accepts it. Flows are written conversations: INITIATE asks the bank to send an OTP (or redirect), SUBMIT moves money (never retried), VERIFY asks for the result, REFUND/VOID reverse, CAPTURE/SETTLEMENT_FETCH settle. Provider policy prevents an emulated or official-sandbox provider from running in the wrong place even if someone edits a gateway."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "GET /api/v1/admin/routes/summary (20 healthy), GET /api/v1/admin/gateways (20 with providerSource: EMULATED_FAKE_RAILS, providerEnvironment: EMULATOR). Sources: core-rs/src/routes/checkout/visible_rails.rs:1-45,809-1104; crates/pg-provider-policy/src/lib.rs:228-268,377-427; crates/pg-flow-engine/src/selector.rs; routes-policy.json admin gateways/routes. - Where the wall strains: versions, environments, flows, steps, transforms and policies hide under one switchboard; the plaque needs sub-plugs. - Related parts: A04 pay counter, A05 signal lamps, A12 rehearsal stage."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a02-routes"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "a rail is offered only when a route row matches the link scope/amount and the resolver accepts it. Flows are written conversations: INITIATE asks the bank to send an OTP (or redirect), SUBMIT moves money (never retried), VERIFY asks for the result, REFUND/VOID reverse, CAPTURE/SETTLEMENT_FETCH settle. Provider policy prevents an emulated or official-sandbox provider from running in the wrong place even if someone edits a gateway."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/admin/routes/summary (20 healthy), GET /api/v1/admin/gateways (20 with providerSource: EMULATED_FAKE_RAILS, providerEnvironment: EMULATOR). Sources: core-rs/src/routes/checkout/visible_rails.rs:1-45,809-1104; crates/pg-provider-policy/src/lib.rs:228-268,377-427; crates/pg-flow-engine/src/selector.rs; routes-policy.json admin gateways/routes. - Where the wall strains: versions, environments, flows, steps, transforms and policies hide under one switchboard; the plaque needs sub-plugs. - Related parts: A04 pay counter, A05 signal lamps, A12 rehearsal stage."
      }
    ],
    "strain": "versions, environments, flows, steps, transforms and policies hide under one switchboard; the plaque needs sub-plugs.",
    "related": [
      {
        "label": "A04 pay counter",
        "href": "/areas/A04"
      },
      {
        "label": "A05 signal lamps",
        "href": "/areas/A05"
      },
      {
        "label": "A12 rehearsal stage.",
        "href": "/areas/A12"
      }
    ],
    "verifierIds": [
      "area-a02-routes"
    ]
  },
  {
    "id": "A03",
    "path": "/areas/A03",
    "wallName": "Front desk & ID check",
    "title": "A03 — Front desk & ID check",
    "wallCaption": "A03 — Front desk & ID check",
    "redTag": "A stranger starts collecting money before proving who they are — or an infected document gets through.",
    "missingPart": "a front desk that registers the shop, collects its papers, scans them and asks two people to approve.",
    "wallPicture": "Just before the pay counter stands a front desk with a stamp, a document tray, a virus scanner and a two-person sign-off slip.",
    "surface": "A shop signs up by email (verify the email; Google sign-in exists in code but is off locally), or staff open an admin-assisted join request. A join request moves through DRAFT, SUBMITTED, IN_REVIEW, INFO_REQUESTED, PENDING_CHECKER, APPROVED, REJECTED, WITHDRAWN, EXPIRED. KYB collects nine document types (COMMERCIAL_REGISTRY, TAX_CERTIFICATE, ARTICLES_OF_ASSOCIATION, OWNER_ID, SIGNATORY_ID, PROOF_OF_ADDRESS, BANK_LETTER, SECTOR_LICENCE, OTHER) stored in the object vault namespace KYB_DOCUMENTS; documents have states UPLOADED/ACCEPTED/REJECTED/EXPIRED and an antivirus state PENDING/CLEAN/INFECTED. KybScanWorker scans them (local mode: the EICAR test pattern); an infected file is quarantined, rejected and opens a P1 operator case. Beneficial owners (OWNER, DIRECTOR, SIGNATORY, CONTROLLER) are recorded and screened too. Merchant status is PENDING/ACTIVE/SUSPENDED/REJECTED/CLOSED; KYB status UNVERIFIED/PENDING/VERIFIED/REJECTED. Join approve/reject, KYB review and merchant edits go through approvals (one open request per record; maker ≠ checker).",
    "firstAction": {
      "id": "area-a03-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Onboarding → Merchants; direct link http://127.0.0.1:8080/merchants.",
        "do": "open Merchants, read the summary counts, and open the row for Development Test Merchant.",
        "enter": "nothing (find the row by name; no filter needed).",
        "see": "the list loads (66 merchants in the seeded snapshot: 43 ACTIVE, 5 PENDING, 6 SUSPENDED, 5 REJECTED, 7 CLOSED). Development Test Merchant is ACTIVE, KYB VERIFIED, with application Development Store and a LYD wallet; the detail page carries tabs for transactions, applications, wallets, cash-outs, disputes, adjustments, notifications, audit events and stats.",
        "meaning": "the desk has already checked this shop's identity and papers, so its application and wallet may take money.",
        "ifNot": "list fails with 500/403 → admin edge/core problem or missing merchant:read (sign in as dev-admin, which carries *). Empty list → database not seeded; look in Join Requests and KYB Review for pending onboarding instead of assuming there are no merchants."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "nothing takes money until the merchant is ACTIVE, the application is ACTIVE and the wallet is ACTIVE; the guard pipeline checks all three before creating an attempt. KybScanWorker runs every 60 seconds; an INFECTED verdict moves the object to QUARANTINE_REJECTED, rejects the document and raises a KYB_DOCUMENT_QUARANTINED P1 case. Expiry workers close stale join requests (5 s) and KYB items (6 h)."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "GET /api/v1/admin/merchants/summary → counts above; GET /api/v1/admin/merchants?search=Development → the dev merchant. Sources: core-rs/src/routes/admin_writes/{join_requests,kyb,merchants}.rs; pg-workers/src/compliance_workers/kyb_scan.rs:1-8; enums.rs:3457-3801; live 448 KYB documents. - Where the wall strains: the desk hides a queue of states, document scanning, ownership screening and timers. - Related parts: A09 red room, A13 vault, A08 two-key lock."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a03-merchants"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "nothing takes money until the merchant is ACTIVE, the application is ACTIVE and the wallet is ACTIVE; the guard pipeline checks all three before creating an attempt. KybScanWorker runs every 60 seconds; an INFECTED verdict moves the object to QUARANTINE_REJECTED, rejects the document and raises a KYB_DOCUMENT_QUARANTINED P1 case. Expiry workers close stale join requests (5 s) and KYB items (6 h)."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/admin/merchants/summary → counts above; GET /api/v1/admin/merchants?search=Development → the dev merchant. Sources: core-rs/src/routes/admin_writes/{join_requests,kyb,merchants}.rs; pg-workers/src/compliance_workers/kyb_scan.rs:1-8; enums.rs:3457-3801; live 448 KYB documents. - Where the wall strains: the desk hides a queue of states, document scanning, ownership screening and timers. - Related parts: A09 red room, A13 vault, A08 two-key lock."
      }
    ],
    "strain": "the desk hides a queue of states, document scanning, ownership screening and timers.",
    "related": [
      {
        "label": "A09 red room",
        "href": "/areas/A09"
      },
      {
        "label": "A13 vault",
        "href": "/areas/A13"
      },
      {
        "label": "A08 two-key lock.",
        "href": "/areas/A08"
      }
    ],
    "verifierIds": [
      "area-a03-merchants"
    ]
  },
  {
    "id": "A04",
    "path": "/areas/A04",
    "wallName": "Pay counter",
    "title": "A04 — Pay counter",
    "wallCaption": "A04 — Pay counter",
    "redTag": "The buyer has no counter to pay at.",
    "missingPart": "a public pay counter that shows what the shop asks and takes the buyer's attempt safely.",
    "wallPicture": "On the rail just right of the shop sits a counter with a link stand, a small card-machine shelf (POS) and a sign listing the rails.",
    "surface": "The shop creates a payment link (amount, currency, wallet/application, states PENDING/COMPLETED/EXPIRED/CANCELLED, optional whitelist, fee bearer, expiry, title) with a public link key. GET /api/v1/pay/:linkKey returns the pay summary with visible rails, fields, fee breakdown and test-mode flags. The public Checkout portal has /pay/:linkKey, /pay/status, /verify/certificate/:publicId and fallbacks. The buyer's actions are initiate, confirm, resend, cancel, capture, settlement-fetch, client event, return and the Sandbox inspector; an SSE status stream keeps the page current. Before any attempt exists, the guard pipeline runs 22 ordered stages inside one transaction: idempotent replay → link lock/state → application/wallet status → merchant resolution → pinned route → amounts → settlement target → merchant posture/ceiling → link slot → self-payment check → watch list → screening fail-closed → confirmed match → velocity → AML rules → slot reserve → attempt group → attempt create + outbox → AML case → hold substatus → audit. POS terminals (ACTIVE/INACTIVE/BLOCKED) and POS screens use the same payment engine for face-to-face payments. Nine collection modes cover the rails: OTP_PULL, REDIRECT, EMBEDDED, PUSH_APPROVAL, QR_DISPLAY, PAY_CODE, DEEP_LINK, MANUAL, HYBRID.",
    "firstAction": {
      "id": "area-a04-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Checkout portal, public, no sign-in: http://127.0.0.1:8083/pay/sbx_a9aQKqXJQnu3AS4O (example Sandbox link from the seed walk; if it is no longer payable, use the fresh sbx_ link from Case A preparation). Live PENDING example: http://127.0.0.1:8083/pay/PLSYNTHV0000519.",
        "do": "open the link and read the page as a buyer would.",
        "enter": "nothing.",
        "see": "the payer page shows the shop's trade name, the amount (for example 125.000 LYD or 26.00 LYD), the provider badge and plane, and the rail choices the shop offers; it shows no staff data and no internal secrets. Sandbox links show the test-mode notice and the Sandbox inspector.",
        "meaning": "the buyer's whole view of the payment gateway is this one pay counter; a link only works while it is PENDING.",
        "ifNot": "an error or PAYMENT_LINK_NOT_AVAILABLE → that link is paid, expired, cancelled or wrong-plane; ask the Merchant portal's Links page (/portal/links) for another PENDING link or use Case A preparation. A blank page at 5103 or any 5101–5104 address → wrong address; use 8083 or 8086. A 404 at the Checkout portal root is expected: there is no home page, only /pay/<key> and /pay/status."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "the guard pipeline is the gate before money can move; every refusal happens before an attempt is created (or marks it BLOCKED), so a refused buyer leaves no money event. The visible-rails resolver returns only routes that pass health, limits, caps and maintenance rules and records why hidden rails were excluded. On an OTP_PULL rail the buyer enters a mobile number, receives an OTP step (Enter Verification Code, Verify & Pay), and the confirm call carries the OTP to the bank."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "GET /api/v1/pay/PLSYNTHV0000519 → 200 payer summary (merchant trade name عمر الورفي للإلكترونيات - بنغازي, amount 26.0000, currency LYD, visible rails). POST /api/v1/pay/<key>/initiate → 201 with attemptId, reference, clientAction.kind: SHOW_OTP_FORM; the attempt row and GET /api/v1/pay/<key>/logs/<attemptId> read AWAITING_CUSTOMER. Sources: core-rs/src/routes/checkout/{pay,service,initiate_writes,confirm_writes}.rs; crates/pg-guard/src/pipeline.rs:1-45; seed snapshot about 8,500 links / 14,915 attempts (point-in-time; live counts drift). - Where the wall strains: one counter has to hold links, guard checks, OTP steps, return pages, POS screens and the status stream. - Related parts: A02 switchboard, A05 signal lamps, A12 rehearsal stage, A16 post office."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a04-pay-summary"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "the guard pipeline is the gate before money can move; every refusal happens before an attempt is created (or marks it BLOCKED), so a refused buyer leaves no money event. The visible-rails resolver returns only routes that pass health, limits, caps and maintenance rules and records why hidden rails were excluded. On an OTP_PULL rail the buyer enters a mobile number, receives an OTP step (Enter Verification Code, Verify & Pay), and the confirm call carries the OTP to the bank."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/pay/PLSYNTHV0000519 → 200 payer summary (merchant trade name عمر الورفي للإلكترونيات - بنغازي, amount 26.0000, currency LYD, visible rails). POST /api/v1/pay/<key>/initiate → 201 with attemptId, reference, clientAction.kind: SHOW_OTP_FORM; the attempt row and GET /api/v1/pay/<key>/logs/<attemptId> read AWAITING_CUSTOMER. Sources: core-rs/src/routes/checkout/{pay,service,initiate_writes,confirm_writes}.rs; crates/pg-guard/src/pipeline.rs:1-45; seed snapshot about 8,500 links / 14,915 attempts (point-in-time; live counts drift). - Where the wall strains: one counter has to hold links, guard checks, OTP steps, return pages, POS screens and the status stream. - Related parts: A02 switchboard, A05 signal lamps, A12 rehearsal stage, A16 post office."
      }
    ],
    "strain": "one counter has to hold links, guard checks, OTP steps, return pages, POS screens and the status stream.",
    "related": [
      {
        "label": "A02 switchboard",
        "href": "/areas/A02"
      },
      {
        "label": "A05 signal lamps",
        "href": "/areas/A05"
      },
      {
        "label": "A12 rehearsal stage",
        "href": "/areas/A12"
      },
      {
        "label": "A16 post office.",
        "href": "/areas/A16"
      }
    ],
    "verifierIds": [
      "area-a04-pay-summary"
    ]
  },
  {
    "id": "A05",
    "path": "/areas/A05",
    "wallName": "Signal lamps & turnstile",
    "title": "A05 — Signal lamps & turnstile",
    "wallCaption": "A05 — Signal lamps & turnstile",
    "redTag": "The bank goes quiet. Did the buyer pay? And a blind retry could charge twice.",
    "missingPart": "a row of lamps showing the one true state of an attempt, a turnstile that lets only legal moves through, and an honest recovery route.",
    "wallPicture": "Between gateway and bank hang fourteen glass lamps in a row over one turnstile; an amber lamp labelled UNKNOWN sits in the middle, with a small “ask again” window beside it.",
    "surface": "Fourteen attempt states — CREATED, INITIATING, AWAITING_CUSTOMER, AUTHORIZING, VERIFYING, UNKNOWN, SUCCEEDED, FAILED, EXPIRED, CANCELLED, BLOCKED, PARTIALLY_REFUNDED, REFUNDED, DISPUTED — with an explicit allowed-transition table (eight terminal statuses: SUCCEEDED, FAILED, EXPIRED, CANCELLED, BLOCKED, PARTIALLY_REFUNDED, REFUNDED, DISPUTED; self-moves are idempotent; illegal moves answer INVALID_ATTEMPT_TRANSITION or ATTEMPT_TERMINAL). Substatuses: AML_HOLD, AML_VOID, SUSPENSE_SETTLEMENT, FINALIZING, OPERATOR_RESOLVED_SUCCEEDED, OPERATOR_RESOLVED_FAILED. A timeout, 5xx or missing required output on a money step becomes UNKNOWN and is never retried by the machine; the PollWorker asks the bank again and after the window escalates a stale UNKNOWN to a P1 operator case instead of guessing. The ExpirySweeper expires attempts but refuses AML-held/terminal attempts and turns past-point-of-no-return cases into UNKNOWN. Duplicate protection: confirm/initiate idempotency replay, unique (link_id, idempotency_key), attempt_groups_single_success, single-writer finalize, inbound dedupe. A late success on a FAILED/EXPIRED attempt still books; if the link slot is already used it becomes SUSPENSE_SETTLEMENT plus a refund draft and a P1 case. The circuit breaker computes route/gateway health (HEALTHY, DEGRADED, OPEN_BREAKER) from passive samples every 60 s, excludes OPEN_BREAKER from visible rails, canary-samples DEGRADED routes and allows maker-checked overrides.",
    "firstAction": {
      "id": "area-a05-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Operations → Transactions & Webhooks; direct link http://127.0.0.1:8080/transactions.",
        "do": "open Transactions & Webhooks and open one attempt row (any row; the seeded history holds thousands of attempts, and the page's live count is authoritative).",
        "enter": "nothing.",
        "see": "the summary loads the live attempt history (a point-in-time seed snapshot showed about 14,915 attempts, mostly SUCCEEDED/FAILED/EXPIRED with smaller groups for the other states; read the live totals because they drift as sessions run). Each row carries one status label; opening it shows its steps and any substatus.",
        "meaning": "every attempt has exactly one current lamp, so “did the buyer pay?” always has a named answer — including UNKNOWN when the truth is not yet known.",
        "ifNot": "empty list → the database has no seeded history or a filter hides rows; clear filters or check the seed. A Sandbox attempt is never in this Live list — open Admin → Sandbox Live Mirror → Sandbox Transactions (/sandbox/mirror/transactions). A row that jumps between states without a legal move, or an UNKNOWN silently turning FAILED, is a P0/P1 defect: record both states and stop."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "on a MOVES_MONEY step the executor classifies timeout, 5xx or missing required outputs as ambiguous → UNKNOWN; it never retries. VERIFY is the only door out: a provider answer that passes trusted-success facts (status, amount, reference) is finalised once in one transaction that commits the slot, posts the balanced entry and writes SUCCEEDED. If the answer says pending, the attempt stays VERIFYING/UNKNOWN; if a late success finds the slot already used, SUSPENSE_SETTLEMENT keeps the money safe rather than silently crediting it."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "GET /api/v1/admin/transactions summary counts; attempt row fields status and substatus; POST /api/v1/admin/attempts/:id/inquire sees Live attempts only. Sources: pg-domain-flow/src/{status,transition}.rs:20-181; pg-flow-engine/src/step.rs:9-12; pg-flow-engine/src/finalize.rs:1-25,169-175; pg-workers/src/poll.rs:8-10,46-47,667; checkout/visible_rails.rs:1092-1104. - Where the wall strains: fourteen lamps plus transition rules, substatuses, idempotency and breaker policy need a small state diagram inside the plaque. - Related parts: Case A walks the UNKNOWN path; Case B uses AML_HOLD; A02 switchboard, A11 alarm board."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a05-transactions"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "on a MOVES_MONEY step the executor classifies timeout, 5xx or missing required outputs as ambiguous → UNKNOWN; it never retries. VERIFY is the only door out: a provider answer that passes trusted-success facts (status, amount, reference) is finalised once in one transaction that commits the slot, posts the balanced entry and writes SUCCEEDED. If the answer says pending, the attempt stays VERIFYING/UNKNOWN; if a late success finds the slot already used, SUSPENSE_SETTLEMENT keeps the money safe rather than silently crediting it."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/admin/transactions summary counts; attempt row fields status and substatus; POST /api/v1/admin/attempts/:id/inquire sees Live attempts only. Sources: pg-domain-flow/src/{status,transition}.rs:20-181; pg-flow-engine/src/step.rs:9-12; pg-flow-engine/src/finalize.rs:1-25,169-175; pg-workers/src/poll.rs:8-10,46-47,667; checkout/visible_rails.rs:1092-1104. - Where the wall strains: fourteen lamps plus transition rules, substatuses, idempotency and breaker policy need a small state diagram inside the plaque. - Related parts: Case A walks the UNKNOWN path; Case B uses AML_HOLD; A02 switchboard, A11 alarm board."
      }
    ],
    "strain": "fourteen lamps plus transition rules, substatuses, idempotency and breaker policy need a small state diagram inside the plaque.",
    "related": [
      {
        "label": "Case A walks the UNKNOWN path",
        "href": "/case-a"
      },
      {
        "label": "Case B uses AML_HOLD",
        "href": "/case-b"
      },
      {
        "label": "A02 switchboard",
        "href": "/areas/A02"
      },
      {
        "label": "A11 alarm board.",
        "href": "/areas/A11"
      }
    ],
    "verifierIds": [
      "area-a05-transactions"
    ]
  },
  {
    "id": "A06",
    "path": "/areas/A06",
    "wallName": "Twin books & balance beam",
    "title": "A06 — Twin books & balance beam",
    "wallCaption": "A06 — Twin books & balance beam",
    "redTag": "Money moved, but the books do not add up or someone rounded a number.",
    "missingPart": "two identical books (debit and credit) on a balance beam that must stay level, split into many pages for speed.",
    "wallPicture": "Under the rail sits a big open ledger with a balance beam above it, many narrow pages (shards) and a wax seal (append-only).",
    "surface": "The double-entry ledger stores journal entries and journal lines (monthly partitions plus v2 partitions) using NUMERIC(18,4) only, never floating point. Eleven GL account types: TREASURY, GATEWAY_CLEARING, MERCHANT_WALLET, PLATFORM_INCOME, PROVIDER_FEE_EXPENSE, GATEWAY_FEE_EXPENSE, GATEWAY_FEE_ACCRUAL, COMMISSION_RECEIVABLE, AML_HOLD, CHARGEBACK_RESERVE, SUSPENSE; eight journal reference types. Posting goes entry → resolve accounts → route each line to a shard (fnv1a(refId) % width; wallet debits always shard 0) → lock shards, reserve sequence numbers → insert lines with shard_seq in one batched statement → write outbox, all inside the caller's transaction. Each shard holds line_seq and balance; the checkpoint worker writes per-shard checkpoints proving gapless sequence and balance parity; the invariant worker checks the system equation and shard sums; the shard scaler widens hot accounts automatically; a repair logs to append-only gl_shard_repairs and reconciles from the journal. Append-only triggers block UPDATE/DELETE/TRUNCATE on journal entries, lines and audit log. Daily read-model projections (rm_ledger_daily_balances, rm_merchant_daily_stats, rm_route_daily_volumes) are built by the ledger trigger.",
    "firstAction": {
      "id": "area-a06-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Finance → Journal Entries; direct link http://127.0.0.1:8080/finance/journal-entries.",
        "do": "open Journal Entries and open the newest entry.",
        "enter": "nothing.",
        "see": "the list loads (13,546 entries in the seeded snapshot). The opened entry shows its lines: a GL account name, a direction (debit or credit) and a four-decimal amount; the two sides sum to the same number. The 125.0000 LYD Case A payment shows 1 entry with 5 lines and 126.5000 on each side.",
        "meaning": "the books can never hold half a movement; every dinar has an equal opposite line and an untouched history.",
        "ifNot": "403/page error → sign in as dev-admin (wildcard *) or check the admin edge/core. If an entry's debits and credits differ, or lines are missing, that is a P0 ledger defect: copy the entry id and stop; Finance → Ledger Audit & Invariant reports the same system equation."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "when a payment succeeds, the platform-held confirmation posts five lines for a 125.0000 payment with a 1.5000 gateway fee: debit GATEWAY_CLEARING 125.000 and GATEWAY_FEE_EXPENSE 1.500; credit MERCHANT_WALLET 121.250, PLATFORM_INCOME 3.750, GATEWAY_FEE_ACCRUAL 1.500. Debits equal credits at 126.500. The merchant receives 121.250 after the 3.750 commission; 1.500 is the gateway fee expense/accrual, not platform income. Appendix-only triggers make history immutable; checkpoints and the invariant prove shard projections match the journal."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "Case A journal entry (reference type PAYMENT_ATTEMPT, memo Platform-held confirmation with gateway fee accrual): 5 lines, total debit 126.500, total credit 126.500, Balanced. API/DB values carry 4 decimals (126.5000); the Admin UI shows 3 (126.500 LYD). Sources: pg-ledger/src/poster.rs:1-18,107-128; pg-ledger/src/lib.rs:1-40; migration 20261105090000_append_only_ledger_guards; pg-workers/src/platform_workers/{ledger,checkpoint}.rs; live 13,546 entries / 57,796 lines / 0 unbalanced. - Where the wall strains: shards, sequence numbers, monthly partitions, checkpoints and projections are the most machine-heavy area; sub-pegs are unavoidable. - Related parts: Case A Action 6/7; A07 payout hatch; A13 restore drill."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a06-journal-entry"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "when a payment succeeds, the platform-held confirmation posts five lines for a 125.0000 payment with a 1.5000 gateway fee: debit GATEWAY_CLEARING 125.000 and GATEWAY_FEE_EXPENSE 1.500; credit MERCHANT_WALLET 121.250, PLATFORM_INCOME 3.750, GATEWAY_FEE_ACCRUAL 1.500. Debits equal credits at 126.500. The merchant receives 121.250 after the 3.750 commission; 1.500 is the gateway fee expense/accrual, not platform income. Appendix-only triggers make history immutable; checkpoints and the invariant prove shard projections match the journal."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "Case A journal entry (reference type PAYMENT_ATTEMPT, memo Platform-held confirmation with gateway fee accrual): 5 lines, total debit 126.500, total credit 126.500, Balanced. API/DB values carry 4 decimals (126.5000); the Admin UI shows 3 (126.500 LYD). Sources: pg-ledger/src/poster.rs:1-18,107-128; pg-ledger/src/lib.rs:1-40; migration 20261105090000_append_only_ledger_guards; pg-workers/src/platform_workers/{ledger,checkpoint}.rs; live 13,546 entries / 57,796 lines / 0 unbalanced. - Where the wall strains: shards, sequence numbers, monthly partitions, checkpoints and projections are the most machine-heavy area; sub-pegs are unavoidable. - Related parts: Case A Action 6/7; A07 payout hatch; A13 restore drill."
      }
    ],
    "strain": "shards, sequence numbers, monthly partitions, checkpoints and projections are the most machine-heavy area; sub-pegs are unavoidable.",
    "related": [
      {
        "label": "Case A Action 6/7",
        "href": "/case-a"
      },
      {
        "label": "A07 payout hatch",
        "href": "/areas/A07"
      },
      {
        "label": "A13 restore drill.",
        "href": "/areas/A13"
      }
    ],
    "verifierIds": [
      "area-a06-journal-entry"
    ]
  },
  {
    "id": "A07",
    "path": "/areas/A07",
    "wallName": "Payout hatch, return chute & matching desk",
    "title": "A07 — Payout hatch, return chute & matching desk",
    "wallCaption": "A07 — Payout hatch, return chute & matching desk",
    "redTag": "The shop cannot get its money out, the buyer cannot get a refund, and the bank's statement disagrees with our records.",
    "missingPart": "three exits from the books (payout hatch, return chute) and a desk that matches our list against the bank's list.",
    "wallPicture": "Below the books sit a payout hatch with a review stamp, a return chute for refunds, a chargeback bench with an evidence tray, and a wide matching desk with two lists side by side.",
    "surface": "Cash-outs (cashout_requests: PENDING/REJECTED/PROCESSING/COMPLETE/SUBTRACTED) are merchant requests to withdraw wallet money; admin processing runs through approval and posts treasury legs in the wallet's currency. Refunds are full or partial reversals with proportional commission split, currency-correct legs, admin adjustments or the merchant external refund endpoint. Adjustments carry types CHARGEBACK/REFUND/MANUAL_CREDIT/MANUAL_DEBIT/CORRECTION/CASHOUT_SUBTRACTION and states DRAFT/PENDING_REVIEW/APPROVED/EXECUTING/EXECUTED/REJECTED, with reverse. Disputes/chargebacks come from WEBHOOK/STATEMENT/MANUAL; states OPENED/EVIDENCE_REQUESTED/EVIDENCE_SUBMITTED/WON/LOST/EXPIRED/WITHDRAWN; evidence is JSON plus attachments in dispute_attachments; a LOST dispute posts a chargeback adjustment backed by CHARGEBACK_RESERVE. The Sandbox simulator resolves WON/LOST with notes only and no evidence upload; LOST is capped at the unrefunded principal and reverses commission. Reconciliation has statement sources (API, SFTP, UPLOAD; optional cron), runs and items; upload parses CSV, MT940 and CAMT.053 in a background job (XLSX is rejected with XLSX_PARSER_UNAVAILABLE); each line is MATCHED, AMOUNT_MISMATCH, MISSING_AT_GATEWAY, MISSING_LOCALLY or DUPLICATE.",
    "firstAction": {
      "id": "area-a07-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Operations → Cash-Outs; direct link http://127.0.0.1:8080/cashouts.",
        "do": "open Cash-Outs, read the summary, and open one request.",
        "enter": "nothing.",
        "see": "the list loads with the seeded 160 requests (120 COMPLETE, 9 PROCESSING, 19 REJECTED, 12 PENDING). An opened request shows the merchant, wallet, amount and current state; PENDING requests await review.",
        "meaning": "a shop cannot pull money out of its wallet without a reviewed request and matching books; the refund chute, dispute bench and matching desk hang beside it.",
        "ifNot": "empty list → seeded history missing or a filter applied; check the merchant's own view in the Merchant portal → Cash-Outs. A cash-out moved with no matching ledger lines, or a LOST dispute exceeding the remaining unrefunded amount, is a P0 defect: record ids and stop. Trying to upload an XLSX statement is expected to fail with XLSX_PARSER_UNAVAILABLE; use CSV, MT940 or CAMT.053."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "payouts move wallet money to treasury in the wallet's currency and require maker-checker; refunds reverse the payment entry proportionally (a 1.5000 gateway fee and 3.750 platform commission split by ratio); disputes reserve the disputed amount in CHARGEBACK_RESERVE until the outcome. Reconciliation never changes money by itself unless auto_post is on; it flags mismatches for a person."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "GET /api/v1/admin/cashouts summary; GET /api/v1/admin/reconciliation/summary; live 160 cash-outs, 657 adjustments, 203 disputes, 160 reconciliation runs (3,677 matched / 100 other items). Sources: pg-gov-exec/src/finance.rs; core-rs/src/routes/admin_reconciliation.rs; pg-domain-recon/src/lib.rs; sandbox/writes.rs:5449-5615,5938-5970; pg-workers/src/background_jobs.rs:66,712,1127. - Where the wall strains: four sub-worlds share one plaque; dispute deadlines and reserve accounting are hard to draw as a chute. - Related parts: A06 books, A09 red room, A12 Sandbox, A13 backup."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a07-cashouts"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "payouts move wallet money to treasury in the wallet's currency and require maker-checker; refunds reverse the payment entry proportionally (a 1.5000 gateway fee and 3.750 platform commission split by ratio); disputes reserve the disputed amount in CHARGEBACK_RESERVE until the outcome. Reconciliation never changes money by itself unless auto_post is on; it flags mismatches for a person."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/admin/cashouts summary; GET /api/v1/admin/reconciliation/summary; live 160 cash-outs, 657 adjustments, 203 disputes, 160 reconciliation runs (3,677 matched / 100 other items). Sources: pg-gov-exec/src/finance.rs; core-rs/src/routes/admin_reconciliation.rs; pg-domain-recon/src/lib.rs; sandbox/writes.rs:5449-5615,5938-5970; pg-workers/src/background_jobs.rs:66,712,1127. - Where the wall strains: four sub-worlds share one plaque; dispute deadlines and reserve accounting are hard to draw as a chute. - Related parts: A06 books, A09 red room, A12 Sandbox, A13 backup."
      }
    ],
    "strain": "four sub-worlds share one plaque; dispute deadlines and reserve accounting are hard to draw as a chute.",
    "related": [
      {
        "label": "A06 books",
        "href": "/areas/A06"
      },
      {
        "label": "A09 red room",
        "href": "/areas/A09"
      },
      {
        "label": "A12 Sandbox",
        "href": "/areas/A12"
      },
      {
        "label": "A13 backup.",
        "href": "/areas/A13"
      }
    ],
    "verifierIds": [
      "area-a07-cashouts"
    ]
  },
  {
    "id": "A08",
    "path": "/areas/A08",
    "wallName": "Two-key lock & ink strip",
    "title": "A08 — Two-key lock & ink strip",
    "wallCaption": "A08 — Two-key lock & ink strip",
    "redTag": "One person alone can drain the till or change a rule — and later nobody can prove who did it.",
    "missingPart": "a lock that needs two different keys on every dangerous handle, and an ink strip that records every act permanently.",
    "wallPicture": "Over every handle hangs a two-key padlock; from the ceiling drops a long paper ink strip printing each action as it happens.",
    "surface": "Approval requests cover 33 subject types — JoinRequest, KybDocument, Merchant, Application, Wallet, PosTerminal, Adjustment, CashoutRequest, CommissionProfile, VelocityRule, GlShardRepair, AmlCase, AmlRule, ReportingRule, ReportingRuleSchemaBinding, RegulatoryReport, RegulatoryReportSchema, FilingAdapter, OperatorCase, WorkerControl, GatewayVersion, Gateway, CredentialSet, RouteHealthOverride, User, AccessRole, BackupPolicy, StorageLegalHold, PlatformSetting, FeatureFlag, ConfigDefinitionOverride, ReportAmlBypass, BeneficialOwner. States are DRAFT, PENDING_REVIEW, APPROVED, EXECUTED, REJECTED, EXPIRED; modes STANDARD and EMERGENCY_RATIFICATION. The maker and checker must be different people (enforced server-side); the checker must hold the domain's allowed role; only one open request per subject exists; an expiry worker retires stale requests; emergency approvals can be extended or lapse. Approval execution is dispatched in pg-gov-exec inside one transaction with its ledger lines, outbox event and audit row. The audit log is append-only, shipped every 500 ms by AuditShipperWorker to the audit database in a hash chain, and anchored daily by AuditChainAnchorWorker into append-only signed audit_chain_anchors. Sensitive actions and exports carry checklists; exports are audited.",
    "firstAction": {
      "id": "area-a08-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Governance → Approvals; direct link http://127.0.0.1:8080/approvals.",
        "do": "open Approvals, read the summary and table, and open one pending request. Do not approve it.",
        "enter": "nothing.",
        "see": "about 171 pending approvals load (out of 999 seeded) with the request, a plain “what changes” summary, the requester, state and expiry; opening one shows the before → after decision view and the approve/reject controls. The Audit Log (/audit-logs) shows who did what.",
        "meaning": "a dangerous change or payout waits here until a second, different person with the right role checks it, and the act is written to the ink strip.",
        "ifNot": "list empty → filters hide it or the database was reset; empty after clearing filters means the seed is missing. If approval buttons are disabled for the maker of the request, that is the rule working (maker ≠ checker), not a bug. A second open request on the same record answers 409 APPROVAL_ALREADY_PENDING."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "one transaction performs the approved action, writes its journal/ledger lines, emits its outbox event and appends the audit row; if any part fails, none commits. Audit rows form a hash chain: each row includes the previous hash; the daily anchor signs the chain head, so editing or deleting history breaks verification. Checklists force the operator to acknowledge scope; the server stores the checked items with the audit row."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "GET /api/v1/admin/approvals/summary → totalPending: 171 with byState/byDomain; GET /api/v1/admin/approvals?page=1&pageSize=1 → total: 999; GET /api/v1/admin/audit-logs → rows with seq_no, action, actor; audit_chain_anchors 4 rows; audit_outbox 33 rows in the snapshot. Sources: pg-domain-gov/src/{approval,subject}.rs; pg-gov-exec/src/*; pg-workers/src/lifecycle_workers/audit_shipper.rs; pg-workers/src/compliance_workers/audit_chain_anchor.rs; migrations 20261105090000_append_only_ledger_guards, 20261109180000_audit_chain_anchors. - Where the wall strains: 33 subjects, emergency ratification and domain checker roles are governance plumbing a padlock can only tag. - Related parts: A15 badge rack, A09 red room, A13 legal holds."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a08-approvals"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "one transaction performs the approved action, writes its journal/ledger lines, emits its outbox event and appends the audit row; if any part fails, none commits. Audit rows form a hash chain: each row includes the previous hash; the daily anchor signs the chain head, so editing or deleting history breaks verification. Checklists force the operator to acknowledge scope; the server stores the checked items with the audit row."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/admin/approvals/summary → totalPending: 171 with byState/byDomain; GET /api/v1/admin/approvals?page=1&pageSize=1 → total: 999; GET /api/v1/admin/audit-logs → rows with seq_no, action, actor; audit_chain_anchors 4 rows; audit_outbox 33 rows in the snapshot. Sources: pg-domain-gov/src/{approval,subject}.rs; pg-gov-exec/src/*; pg-workers/src/lifecycle_workers/audit_shipper.rs; pg-workers/src/compliance_workers/audit_chain_anchor.rs; migrations 20261105090000_append_only_ledger_guards, 20261109180000_audit_chain_anchors. - Where the wall strains: 33 subjects, emergency ratification and domain checker roles are governance plumbing a padlock can only tag. - Related parts: A15 badge rack, A09 red room, A13 legal holds."
      }
    ],
    "strain": "33 subjects, emergency ratification and domain checker roles are governance plumbing a padlock can only tag.",
    "related": [
      {
        "label": "A15 badge rack",
        "href": "/areas/A15"
      },
      {
        "label": "A09 red room",
        "href": "/areas/A09"
      },
      {
        "label": "A13 legal holds.",
        "href": "/areas/A13"
      }
    ],
    "verifierIds": [
      "area-a08-approvals"
    ]
  },
  {
    "id": "A09",
    "path": "/areas/A09",
    "wallName": "Red confidential room & one-way mirror",
    "title": "A09 — Red confidential room & one-way mirror",
    "wallCaption": "A09 — Red confidential room & one-way mirror",
    "redTag": "Dirty money slips through — or we tell the suspect they are watched — or the confidential file leaks to the wrong colleague or the shop.",
    "missingPart": "a confidential red room whose door recognises compliance badges, with a one-way mirror facing the rail.",
    "wallPicture": "A small brick-red room is bolted to the back office with one door labelled AML-CONFIDENTIAL, a grey curtain behind the mirror and a small evidence cabinet.",
    "surface": "Screening compares subjects (MERCHANT, BENEFICIAL_OWNER, END_CLIENT, PAYMENT_ATTEMPT) against lists (SANCTIONS, PEP, ADVERSE_MEDIA, INTERNAL_WATCHLIST) on triggers ONBOARDING, PERIODIC, LIST_UPDATE, OWNER_CHANGE, TRANSACTION, MANUAL; results are NOT_SCREENED, CLEAR, POTENTIAL_MATCH, CONFIRMED_MATCH or ERROR with dispositions UNREVIEWED, FALSE_POSITIVE, TRUE_MATCH, ESCALATED. AML rules have seven types — SINGLE_AMOUNT, CUMULATIVE_WINDOW, STRUCTURING, RISK_TIER, COUNTERPARTY_COUNTRY, RAIL, MERCHANT_DIRECT_AMOUNT — with actions HOLD, FLAG, BLOCK, CASE_ONLY and severities LOW–CRITICAL; the guard evaluates them in order and takes the first hit. A hit can set substatus AML_HOLD on the attempt (keeping the link slot; no escrow before capture) and open an AML case (OPEN, IN_REVIEW, PENDING_CHECKER, RELEASED, REJECTED_VOID, FROZEN, ESCALATED_STR) with evidence rows and attachments in vault namespace AML_CASE_ATTACHMENTS. Release/void goes through governance; reject gives FAILED with AML_VOID. Confidential AML data is gated at the admin edge (requires COMPLIANCE, MLRO, aml:read, aml:write or *) and again in core (has_confidential_aml_access); OPERATOR and SUPPORT lack it; operator cases hide AML-confidential cases; the tipping-off guard blocks AML variables, case names and confidentiality markers from notifications to merchants and buyers. Incidents (SEV1–SEV4, DETECTED → TRIAGED → DECLARED → CONTAINED → MONITORING → RESOLVED → POSTMORTEM → CLOSED) are tracked here too.",
    "firstAction": {
      "id": "area-a09-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Governance → AML Cases; direct link http://127.0.0.1:8080/aml/cases.",
        "do": "open AML Cases and read the header, badge, warning and queue. Do not click Review yet (Case B does that).",
        "enter": "nothing.",
        "see": "page header AML Cases, badge AML-CONFIDENTIAL, warning AML-CONFIDENTIAL · This queue is restricted to Compliance, MLRO and authorised AML reviewers. Never disclose case details to the merchant or payer. The queue AML case queue shows columns Case, Subject, Severity, Status, Rule, Amount, SLA due, Reviewer, Review; the default filter shows 5 open records (High tile 133). A row such as AML-00021565 shows *, severity High, status In Review, rule AML-SINGLE-LARGE-SYNTHV1, 19,530.000 LYD, SLA Overdue.",
        "meaning": "the room is visible only through a badge-checked door; the one-way mirror lets compliance look at the rail while the rail cannot look back.",
        "ifNot": "redirected to Dashboard with toast you are not allowed to access this resource → your account lacks AML confidential authority (for example the uat.operator@pg.dev account); sign in as dev-admin. Page loads but no rows → clear filters (a fresh empty database has none). If a user without the authority sees a row or gets a 200 from an AML API → P1 confidentiality bug, record and stop."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "two independent locks guard the room: the admin edge rejects the route without one of COMPLIANCE, MLRO, aml:read, aml:write; core repeats the check on every AML read (has_confidential_aml_access). The ordinary staff ticket API returns 404 OPERATOR_CASE_NOT_FOUND for confidential cases and refuses confidential case types with 403 CASE_CONFIDENTIAL. The one-way mirror is the tipping-off guard plus query scoping: the merchant payments read selects only merchant fields, no AML join; merchant report templates flagged requires_confidential_aml are filtered out."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "authorised list GET /api/v1/admin/aml/cases?page=1&pageSize=3 includes {\"id\":\"10be6c18-d37b-747e-8889-000000021565\",\"caseRef\":\"AML-00021565\",\"confidential\":true,…}; detail GET /api/v1/admin/aml/cases/<id> (after the Phase 4 fix) returns confidential, trigger_reason, reviewer_notes and the hold journal entry refType. Operator API returns 403 EDGE_AUTHORITY_DENIED with required [\"COMPLIANCE\",\"MLRO\",\"aml:read\",\"aml:write\"]; operator-cases returns 404 OPERATOR_CASE_NOT_FOUND. Sources: core-rs/src/routes/admin_aml.rs:1-15,334-363; admin-edge/src/routes.rs:933-943; pg-guard/src/aml.rs:1-10,83-111; pg-domain-comms/src/tipping_off.rs:66-84,146-205; core-rs/src/routes/admin_aml.rs:1204 (detail fix). - Where the wall strains: rules, screening lists, hold-and-release accounting and incident lifecycle are broad machinery; the room hosts them as a cabinet. - Related parts: Case B; A03 front desk; A10 printing press; A11 alarm board; A13 vault."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a09-aml-queue"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "two independent locks guard the room: the admin edge rejects the route without one of COMPLIANCE, MLRO, aml:read, aml:write; core repeats the check on every AML read (has_confidential_aml_access). The ordinary staff ticket API returns 404 OPERATOR_CASE_NOT_FOUND for confidential cases and refuses confidential case types with 403 CASE_CONFIDENTIAL. The one-way mirror is the tipping-off guard plus query scoping: the merchant payments read selects only merchant fields, no AML join; merchant report templates flagged requires_confidential_aml are filtered out."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "authorised list GET /api/v1/admin/aml/cases?page=1&pageSize=3 includes {\"id\":\"10be6c18-d37b-747e-8889-000000021565\",\"caseRef\":\"AML-00021565\",\"confidential\":true,…}; detail GET /api/v1/admin/aml/cases/<id> (after the Phase 4 fix) returns confidential, trigger_reason, reviewer_notes and the hold journal entry refType. Operator API returns 403 EDGE_AUTHORITY_DENIED with required [\"COMPLIANCE\",\"MLRO\",\"aml:read\",\"aml:write\"]; operator-cases returns 404 OPERATOR_CASE_NOT_FOUND. Sources: core-rs/src/routes/admin_aml.rs:1-15,334-363; admin-edge/src/routes.rs:933-943; pg-guard/src/aml.rs:1-10,83-111; pg-domain-comms/src/tipping_off.rs:66-84,146-205; core-rs/src/routes/admin_aml.rs:1204 (detail fix). - Where the wall strains: rules, screening lists, hold-and-release accounting and incident lifecycle are broad machinery; the room hosts them as a cabinet. - Related parts: Case B; A03 front desk; A10 printing press; A11 alarm board; A13 vault."
      }
    ],
    "strain": "rules, screening lists, hold-and-release accounting and incident lifecycle are broad machinery; the room hosts them as a cabinet.",
    "related": [
      {
        "label": "Case B",
        "href": "/case-b"
      },
      {
        "label": "A03 front desk",
        "href": "/areas/A03"
      },
      {
        "label": "A10 printing press",
        "href": "/areas/A10"
      },
      {
        "label": "A11 alarm board",
        "href": "/areas/A11"
      },
      {
        "label": "A13 vault.",
        "href": "/areas/A13"
      }
    ],
    "verifierIds": [
      "area-a09-aml-queue"
    ]
  },
  {
    "id": "A10",
    "path": "/areas/A10",
    "wallName": "Printing press with a read-only guard",
    "title": "A10 — Printing press with a read-only guard",
    "wallCaption": "A10 — Printing press with a read-only guard",
    "redTag": "The regulator asks for numbers — and a report queries too far or files a provisional return as final.",
    "missingPart": "a press that prints from a locked, read-only view of the books, plus a seal that says what may be filed.",
    "wallPicture": "In the back office stands a heavy printing press with a window showing a single read-only page streaming through, a set of sealed forms and a stamp “CONFIRMED ONLY”.",
    "surface": "The report engine SDK (pg-report-engine) compiles a validated report spec into read-only SQL, runs verification layers (reference/type/authority checks, query safety, read-only execution in REPEATABLE READ READ ONLY), applies decimal transforms, supports mock preview and live execution, and prints with chrome through a sandboxed browser Paged.js preview. The report transcript is the deterministic DSL/catalog/examples/limits text used for AI-assisted authoring. Admin report routes number 31; merchant report routes number 23 (merchant Studio, catalog, execute, signed assets, gated by the merchant_reports.policy setting, with per-merchant rate/suspension/audit tables). Regulatory reports are drafted by RegulatoryReportWorker (never filed by the worker) from rules; seven provisional baseline schemas exist (STR and LTR XML, PSP-M, AML-Q and AML-A XLSX, INC DOCX) with schema states DRAFT/PROVISIONAL/PENDING_APPROVAL/CONFIRMED/SUPERSEDED/ARCHIVED. Output validation status is NOT_GENERATED/PROVISIONAL_SCHEMA/VALIDATED/INVALID. Filing gate: only a CONFIRMED schema can be filed — provisional schemas answer 409 REPORT_SCHEMA_NOT_CONFIRMED / REPORTING_RULE_PROVISIONAL; approved output bytes must match the hash or OUTPUT_STALE; filing adapters are MANUAL or HTTP (sealed secrets, maker-checker) with submissions PENDING/SUBMITTED/FAILED/ACKNOWLEDGED/REJECTED. Product limit: SERVER_PDF asks for render mode SERVER_PDF and answers 501 SERVER_PDF_NOT_CONFIGURED; the working mode prints in the browser.",
    "firstAction": {
      "id": "area-a10-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Governance → AML Reports; direct link http://127.0.0.1:8080/aml/reports. (Report Studio lives under Reporting → Report Catalog / Report Studio / Report Headers & Footers.)",
        "do": "open AML Reports and read the summary and rows.",
        "enter": "nothing.",
        "see": "page header AML Reports (badge AML-CONFIDENTIAL) loads six regulatory reports: four DRAFT and two SUBMITTED; types PERIODIC_RETURN (4) and SUSPICIOUS_ACTIVITY (2); the reporting rules and schema state are visible on the report. A draft based on a provisional schema cannot be filed — the filing request refuses with REPORT_SCHEMA_NOT_CONFIRMED.",
        "meaning": "the press drafts and formats official returns from read-only queries, but a person must confirm the schema before anything can actually be filed.",
        "ifNot": "list/page error → admin edge/core or sign in as dev-admin. If filing a provisional report succeeds, that is a P1 compliance bug; record and stop. Expect 501 SERVER_PDF_NOT_CONFIGURED if anything asks the server for a PDF; use browser print."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "every dataset compiles to one parameterised SELECT; the executor runs it in a read-only transaction and never sees a write path. Verification layer 1 rejects unknown fields, layer 2 checks types and authorities, layer 3 rejects unsafe SQL (seq scans on large tables, missing mandatory filters). The regulatory worker drafts reports only; humans confirm schemas and approve filings; the filing adapter receives the exact approved bytes."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "live GET /api/v1/admin/aml/reports → 6 reports (4 DRAFT, 2 SUBMITTED); POST /api/v1/admin/report-engine/catalog/<code>/execute with renderMode: \"SERVER_PDF\" → 501 SERVER_PDF_NOT_CONFIGURED. Sources: pg-report-engine/src/; pg-compliance/src/{baseline_schemas,gate,generator,xml}.rs; pg-office/src/lib.rs; core-rs/src/routes/admin_report_engine/writes.rs:30-33,2724-2729; core-rs/src/routes/merchant/report_writes.rs:4917-4922; pg-workers/src/compliance_workers/regulatory_report.rs. - Where the wall strains: the press fits reports and chrome; the DSL, verification layers, Paged.js sandbox, merchant scoping and approval gates are a software inside a software. - Related parts: A09 red room; A08 two-key lock; A13 vault (report assets)."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a10-aml-reports"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "every dataset compiles to one parameterised SELECT; the executor runs it in a read-only transaction and never sees a write path. Verification layer 1 rejects unknown fields, layer 2 checks types and authorities, layer 3 rejects unsafe SQL (seq scans on large tables, missing mandatory filters). The regulatory worker drafts reports only; humans confirm schemas and approve filings; the filing adapter receives the exact approved bytes."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "live GET /api/v1/admin/aml/reports → 6 reports (4 DRAFT, 2 SUBMITTED); POST /api/v1/admin/report-engine/catalog/<code>/execute with renderMode: \"SERVER_PDF\" → 501 SERVER_PDF_NOT_CONFIGURED. Sources: pg-report-engine/src/; pg-compliance/src/{baseline_schemas,gate,generator,xml}.rs; pg-office/src/lib.rs; core-rs/src/routes/admin_report_engine/writes.rs:30-33,2724-2729; core-rs/src/routes/merchant/report_writes.rs:4917-4922; pg-workers/src/compliance_workers/regulatory_report.rs. - Where the wall strains: the press fits reports and chrome; the DSL, verification layers, Paged.js sandbox, merchant scoping and approval gates are a software inside a software. - Related parts: A09 red room; A08 two-key lock; A13 vault (report assets)."
      }
    ],
    "strain": "the press fits reports and chrome; the DSL, verification layers, Paged.js sandbox, merchant scoping and approval gates are a software inside a software.",
    "related": [
      {
        "label": "A09 red room",
        "href": "/areas/A09"
      },
      {
        "label": "A08 two-key lock",
        "href": "/areas/A08"
      },
      {
        "label": "A13 vault (report assets).",
        "href": "/areas/A13"
      }
    ],
    "verifierIds": [
      "area-a10-aml-reports"
    ]
  },
  {
    "id": "A11",
    "path": "/areas/A11",
    "wallName": "Night watchman's alarm board",
    "title": "A11 — Night watchman's alarm board",
    "wallCaption": "A11 — Night watchman's alarm board",
    "redTag": "At 3 a.m. a helper stops, a backup fails, a payment hangs — and nobody notices until the morning.",
    "missingPart": "a wall-mounted alarm board with one labelled light per condition and a night watchman who writes timed tickets.",
    "wallPicture": "High above the whole wall is a wide board with coloured lights, a clock with SLA dials and a rack of numbered tickets (CASE-YYYY-#####).",
    "surface": "Operator cases have seven kinds (UNKNOWN, HELD, CONFLICT, MISMATCH, LATE_SUCCESS, MANUAL_REVIEW, UNMATCHED_STATEMENT), states OPEN/IN_PROGRESS/PENDING_CHECKER/RESOLVED, priorities P1/P2/P3 (SLA defaults 4/24/72 hours), eight resolution codes and code-owned case types (ATTEMPT_UNKNOWN, BACKUP_FAILED, ROUTE_HEALTH, …). The case sink inserts with a keyed dedupe, appends events and links (append-only), assigns, bulk-inquires/assigns/states, exports CSV, and auto-resolves when the source clears. The platform monitor runs checks every 60 seconds (backups, workers, checkpoint age, outbox age, KYB backlog, journal default rows, certificates, Redis, stale UNKNOWN, refund unscheduled, object storage, communication unconfigured) — one keyed case per condition, resolved when the condition clears. The deadline worker runs every 5 minutes over seven SLA/deadline rules and unratified emergency actions, measured in Libya business time, with deadline_stages for exactly-once reminders.",
    "firstAction": {
      "id": "area-a11-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Operations → Operator Cases; direct link http://127.0.0.1:8080/operator-cases.",
        "do": "open Operator Cases, read the summary strip and open one case (for example a case whose type is ATTEMPT_UNKNOWN or BACKUP_FAILED).",
        "enter": "nothing.",
        "see": "the summary loads the live operator-case history (a point-in-time seed snapshot showed about 1,176 cases with hundreds open and a mix of P1/P2/P3 priorities; read the live totals because they drift as workers and sessions run); the row shows a CASE-YYYY-##### reference, a case type, priority and SLA; the opened case shows its timeline of events, links to the subject record and allowed resolution actions.",
        "meaning": "the night watch turns a silent failure into an owned, timed ticket; no alarm light is left without a paper.",
        "ifNot": "empty list → filter or missing seed; a confidential AML case is hidden from ordinary staff (the operator walk in Case B got 404 OPERATOR_CASE_NOT_FOUND; confidential case types are refused with 403 CASE_CONFIDENTIAL), which is correct. A P1 case with no owner and past SLA with no escalation is worth reporting as a process defect."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "every worker and monitor reports through the same keyed case sink, so a repeated condition never opens a second ticket. Source-clear conditions close the case automatically with a timeline event; human-resolved cases need a resolution code. The deadline worker records each reminder stage once so a restart cannot spam or skip SLAs."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "GET /api/v1/admin/operator-cases/summary → live summary.total and state/priority counts (seed snapshot about 1,176 cases; counts drift as workers and sessions run); GET /api/v1/admin/system/jobs-outbox/summary → workers/outbox health; operator_cases / operator_case_events / operator_case_links tables. Sources: core-rs/src/routes/admin_operations/operator_cases.rs; pg-workers/src/cases.rs; pg-workers/src/monitor.rs; pg-workers/src/lifecycle_workers/deadline.rs:1-12; migration 20261116130000_case_management_taxonomy. - Where the wall strains: the alarm board is a strong picture for monitoring but a weak one for the ticket lifecycle; 64 case types are a workflow engine. - Related parts: A01 engine block; A13 failed delta; A05 stale UNKNOWN."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a11-operator-cases"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "every worker and monitor reports through the same keyed case sink, so a repeated condition never opens a second ticket. Source-clear conditions close the case automatically with a timeline event; human-resolved cases need a resolution code. The deadline worker records each reminder stage once so a restart cannot spam or skip SLAs."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/admin/operator-cases/summary → live summary.total and state/priority counts (seed snapshot about 1,176 cases; counts drift as workers and sessions run); GET /api/v1/admin/system/jobs-outbox/summary → workers/outbox health; operator_cases / operator_case_events / operator_case_links tables. Sources: core-rs/src/routes/admin_operations/operator_cases.rs; pg-workers/src/cases.rs; pg-workers/src/monitor.rs; pg-workers/src/lifecycle_workers/deadline.rs:1-12; migration 20261116130000_case_management_taxonomy. - Where the wall strains: the alarm board is a strong picture for monitoring but a weak one for the ticket lifecycle; 64 case types are a workflow engine. - Related parts: A01 engine block; A13 failed delta; A05 stale UNKNOWN."
      }
    ],
    "strain": "the alarm board is a strong picture for monitoring but a weak one for the ticket lifecycle; 64 case types are a workflow engine.",
    "related": [
      {
        "label": "A01 engine block",
        "href": "/areas/A01"
      },
      {
        "label": "A13 failed delta",
        "href": "/areas/A13"
      },
      {
        "label": "A05 stale UNKNOWN.",
        "href": "/areas/A05"
      }
    ],
    "verifierIds": [
      "area-a11-operator-cases"
    ]
  },
  {
    "id": "A12",
    "path": "/areas/A12",
    "wallName": "Rehearsal stage & fault levers",
    "title": "A12 — Rehearsal stage & fault levers",
    "wallCaption": "A12 — Rehearsal stage & fault levers",
    "redTag": "Testing against real banks costs real money, and real banks never fail on command.",
    "missingPart": "a rehearsal stage beside the bank with 20 pretend banks, fault levers, and a separate practice copy of the gateway.",
    "wallPicture": "Bolted to the right of the bank is a small theatre stage with 20 name plates, five levers (healthy, clean, flaky, timeout_on_confirm, outage) and a row of ten fault chips; next to the rail is a glass-walled twin room marked SANDBOX.",
    "surface": "The Sandbox plane is a second core service on its own port, own database (payment_gateway_sandbox), own vault plane paths/keys and own sbx_ link keys; a database fence row (system_execution_plane) and boot checks stop Live and Sandbox mixing rows. It serves 30 merchant routes, 24 admin routes and 14 Fake Rails proxy routes, with 26 merchant Studio pages and 39 admin Sandbox pages (including the Sandbox Live Mirror aliases). seed sandbox-providers provisions 20 emulated provider families with independent credentials sealed in the Vault (idempotent, plane-guarded); seed testing-live-providers does the same on the Live plane only for a testing server with a valid signed attestation. Fake Rails (fake-rails-rs, PostgreSQL store schema v5, 20 tables) implements 20 provider families, five chaos presets, ten failure modes (insufficient funds, limit exceeded, wrong OTP, HTTP 500, timeout hang, socket reset, malformed 200, HTTP 429, amount rounding mismatch, conflicting webhook), magic test inputs for deterministic faults, plus accounts, holds, movements, clearing pools, statements, webhooks and refunds. Product limits kept honest: the Sandbox dispute simulator resolves WON/LOST with notes only (no evidence upload); some partial-refund paths answer PARTIAL_REFUND_NOT_SUPPORTED; official-provider sandbox on Live is off; external official-provider certification is not verified.",
    "firstAction": {
      "id": "area-a12-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Fake Rails portal https://127.0.0.1:8447/, signed in as tester_admin (password handed privately); menu Emulator → Providers & docs (do not type /providers directly in the address bar; the menu route is the working one); direct menu route https://127.0.0.1:8447/scenarios.",
        "do": "accept the internal test certificate, sign in, open Providers & docs, then open Scenarios & chaos (/scenarios) to see the five preset names for a rail.",
        "enter": "nothing.",
        "see": "the 20 provider families are listed, each openable to its contract docs (for example Edfali, Sadad, Mobicash, Moamalat, MPGS, OnePay); Scenarios & chaos shows Global presets and the Rail scenarios table with 20 rows, each with an Edit scenario button. The daemon health via https://127.0.0.1:8447/health reports storeMode: \"postgres\", schemaVersion: 5, executionPlane: \"SANDBOX\", ready: true; after the Phase 4 fix /ready also returns JSON.",
        "meaning": "one local pretend bank can be any of 20 banks and fail on a chosen step; the Sandbox plane is the separate practice copy where those sbx_ links live, so experiments never touch real rows.",
        "ifNot": "the browser warns about the certificate → expected internal test certificate; accept it and keep https (do not switch to plain http). Login fails → use the handed-over tester_admin account. https://127.0.0.1:8447/ready returns the web page instead of JSON → the Nginx /ready fix is not deployed; use /health for now and report it. A missing timeout_on_confirm on the Admin Chaos tab is expected (only Healthy/Flaky/Outage there); use the Fake Rails portal Edit scenario drawer or the control API."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "a scenario per rail controls failure chance, per-phase failure weight (INITIATE, SUBMIT, VERIFY, WEBHOOK, REFUND), failure-mode weights, latency and webhook behaviour. timeout_on_confirm sets 100% failure in SUBMIT with the timeout-hang mode at weight 100, so the bank accepts the request and never answers within the step timeout. The Sandbox plane has its own database; every sandbox write is fenced to plane = SANDBOX; the vault stores sandbox blobs under separate per-plane keys and paths."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "Fake Rails GET https://127.0.0.1:8447/health → {\"status\":\"ok\",\"storeMode\":\"postgres\",\"schemaVersion\":5,\"executionPlane\":\"SANDBOX\",\"ready\":true}; admin sandbox overview GET /api/v1/admin/sandbox/overview → plane: \"SANDBOX\", reference.ready: true, fakeRails.ok: true; scenario after preset: overallFailureChancePercent: 100, phaseBreakdown.submitFailWeight: 100, failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL: 100. Sources: fake-rails-rs/src/chaos.rs:361-402,1232-1297; fake-rails-rs/src/portal.rs:1930-2010; core-rs/src/seed/sandbox_providers.rs:1-66; core-rs/src/security/plane_fence.rs; live 20 gateways/routes/credentials both planes. - Where the wall strains: the stage is too small for two execution planes, per-plane vault keys, provider policy/attestation and proxy routes. - Related parts: Case A preparation; A04 pay counter; A02 switchboard; A13 vault."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a12-fake-rails"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "a scenario per rail controls failure chance, per-phase failure weight (INITIATE, SUBMIT, VERIFY, WEBHOOK, REFUND), failure-mode weights, latency and webhook behaviour. timeout_on_confirm sets 100% failure in SUBMIT with the timeout-hang mode at weight 100, so the bank accepts the request and never answers within the step timeout. The Sandbox plane has its own database; every sandbox write is fenced to plane = SANDBOX; the vault stores sandbox blobs under separate per-plane keys and paths."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "Fake Rails GET https://127.0.0.1:8447/health → {\"status\":\"ok\",\"storeMode\":\"postgres\",\"schemaVersion\":5,\"executionPlane\":\"SANDBOX\",\"ready\":true}; admin sandbox overview GET /api/v1/admin/sandbox/overview → plane: \"SANDBOX\", reference.ready: true, fakeRails.ok: true; scenario after preset: overallFailureChancePercent: 100, phaseBreakdown.submitFailWeight: 100, failureModeWeights.TIMEOUT_HANG_ABOVE_STEP_TTL: 100. Sources: fake-rails-rs/src/chaos.rs:361-402,1232-1297; fake-rails-rs/src/portal.rs:1930-2010; core-rs/src/seed/sandbox_providers.rs:1-66; core-rs/src/security/plane_fence.rs; live 20 gateways/routes/credentials both planes. - Where the wall strains: the stage is too small for two execution planes, per-plane vault keys, provider policy/attestation and proxy routes. - Related parts: Case A preparation; A04 pay counter; A02 switchboard; A13 vault."
      }
    ],
    "strain": "the stage is too small for two execution planes, per-plane vault keys, provider policy/attestation and proxy routes.",
    "related": [
      {
        "label": "Case A preparation",
        "href": "/case-a#prep"
      },
      {
        "label": "A04 pay counter",
        "href": "/areas/A04"
      },
      {
        "label": "A02 switchboard",
        "href": "/areas/A02"
      },
      {
        "label": "A13 vault.",
        "href": "/areas/A13"
      }
    ],
    "verifierIds": [
      "area-a12-fake-rails"
    ]
  },
  {
    "id": "A13",
    "path": "/areas/A13",
    "wallName": "Fireproof vault & time machine",
    "title": "A13 — Fireproof vault & time machine",
    "wallCaption": "under the floor — Fireproof vault & time machine",
    "redTag": "Evidence files are lost or leak — or the database dies with no way back.",
    "missingPart": "a sealed vault for files and a time machine that makes proven restorable copies of everything.",
    "wallPicture": "Beneath the floor: a round vault door with two lock plates (LIVE and SANDBOX), nine labelled drawers and a wax-sealed ledger cabinet; beside it a clock-backed machine labelled pg-native with a WAL crate, a PASSED backup card, a PASSED restore-drill card and a pink FAILED delta slip reading delta backup needs summarize_wal = on ... (it is \"off\").",
    "surface": "Object storage (vault) is an mTLS daemon on https://127.0.0.1:4095: nine namespaces, pgos1/pgos2 sealed blobs, a KEK per execution plane, plane ACLs, legal holds, retention, quarantine and an add-only access log. A maintenance worker runs every 60 seconds over garbage collection, quarantine, scrub, trash and orphan checks. Backup is an mTLS daemon on https://127.0.0.1:4090 running the pg-native engine: full, delta and WAL copies in the PGBKv3 container, catalog, policy, targets, object-storage manifest/escrow (restore-objects) and restore drills that restore into a scratch PostgreSQL and check ledger parity, audit continuity and the vault's ACTIVE object set with decrypted samples. wal-fetch replays encrypted WAL for point-in-time restore. summarize_wal must be on for scheduled delta backups.",
    "firstAction": {
      "id": "area-a13-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Operations → Object & Asset Storage; direct link http://127.0.0.1:8080/system/object-storage (the page header is Object & Asset Storage). Second page: Operations → Backups (/system/backups, page header Backup management).",
        "do": "open Object & Asset Storage and read the summary strip and object totals; then open Backups and read the overview and the latest runs/drills. Do not press any lock, maintenance, backup, drill or restore control.",
        "enter": "nothing.",
        "see": "Object & Asset Storage shows about 608 ACTIVE objects, 608 active locks, 0 legal holds, 0 quarantine, 0 scrub errors and KEK version 1; all 608 are Live-plane (448 KYB_DOCUMENTS + 160 RECON_STATEMENTS). Backups shows engine pg-native, healthy true, daemon reachable true, WAL archive lag 0, healthy targets (local-repo, postgres-primary), a newest full backup PASSED and a newest restore drill PASSED; a scheduled delta may read FAILED with the exact summarize_wal message (read your live rows).",
        "meaning": "evidence is sealed and tracked by a control record, and a backup only earns trust after a practice restore proves the books, audit chain and files come back together; a failed delta is shown plainly instead of hidden.",
        "ifNot": "page blank/error → call GET /api/v1/admin/object-storage/summary or GET /api/v1/admin/system/backups/overview with your admin session; if those fail too, the daemon or admin edge is down — report blocked, not “no files”. No backup runs at all → an empty history is not a pass; report “no backup runs recorded”. Newest drill FAILED → P1 finding: record its id and stop; do not trigger anything."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "each plane has its own KEK and paths; a blob is encrypted before it leaves the core and the vault daemon stores ciphertext. Statuses STAGING → QUARANTINE_PENDING_AV → ACTIVE and terminal QUARANTINE_REJECTED/PURGED; AV states PENDING/CLEAN/INFECTED. A legal hold or active retention blocks GC. Backup copies are chunked, encrypted and signed; a restore drill starts a scratch PostgreSQL, restores the newest backup, verifies journal balance, audit chain continuity and the vault manifest."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "live GET /api/v1/admin/object-storage/summary → 200 with health.mode:\"REMOTE_MTLS\", health.ok:true, activeKekVersion:1, totalObjects/countsByStatus.ACTIVE 608, activeLocksCount:608, legalHoldCount:0, quarantinePendingCount:0, scrubErrorsCount:0; GET /api/v1/admin/system/backups/overview → engineMode:\"pg-native\", healthy:true, daemonReachable:true, configured:true, wal.archiveLagSeconds:0, wal.lagBytes:0, walArchiveHealthy:true, newest backups[] full and latestDrill PASSED, newest delta message as above; targets dynamic (snapshot local-repo, postgres-primary, wal-stream-postgres_core). Sources: object-storage-daemon-rs/src/main.rs:719-936; pg-objstore/src/{lib,plane,pgos1}.rs; backup-daemon-rs/src/{drill,crypto,object_storage,wal_archive}.rs; wal-fetch/src/*. NOT VERIFIED on this single host: direct mTLS health from an unprivileged seat; the deploy control-host state backup receipt through any product API (deploy env has DEPLOY_STATE_BACKUP_ENABLED and Google Drive mirror keys); two-host restore drill; cross-host disaster recovery; a separate Sandbox-plane backup/restore drill. - Where the wall strains: the vault and time machine are vivid, but the drill's three independent checks and nine namespaces are hard to draw. - Related parts: Full walked area screens/06-a13.md; A03 quarantine path; A08 legal hold; A11 failed-delta case; A15 key cabinet."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "a13-vault-summary",
        "a13-vault-controls",
        "a13-backup-overview",
        "a13-delta-status",
        "a13-restore-drill",
        "a13-limits"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "each plane has its own KEK and paths; a blob is encrypted before it leaves the core and the vault daemon stores ciphertext. Statuses STAGING → QUARANTINE_PENDING_AV → ACTIVE and terminal QUARANTINE_REJECTED/PURGED; AV states PENDING/CLEAN/INFECTED. A legal hold or active retention blocks GC. Backup copies are chunked, encrypted and signed; a restore drill starts a scratch PostgreSQL, restores the newest backup, verifies journal balance, audit chain continuity and the vault manifest."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "live GET /api/v1/admin/object-storage/summary → 200 with health.mode:\"REMOTE_MTLS\", health.ok:true, activeKekVersion:1, totalObjects/countsByStatus.ACTIVE 608, activeLocksCount:608, legalHoldCount:0, quarantinePendingCount:0, scrubErrorsCount:0; GET /api/v1/admin/system/backups/overview → engineMode:\"pg-native\", healthy:true, daemonReachable:true, configured:true, wal.archiveLagSeconds:0, wal.lagBytes:0, walArchiveHealthy:true, newest backups[] full and latestDrill PASSED, newest delta message as above; targets dynamic (snapshot local-repo, postgres-primary, wal-stream-postgres_core). Sources: object-storage-daemon-rs/src/main.rs:719-936; pg-objstore/src/{lib,plane,pgos1}.rs; backup-daemon-rs/src/{drill,crypto,object_storage,wal_archive}.rs; wal-fetch/src/*. NOT VERIFIED on this single host: direct mTLS health from an unprivileged seat; the deploy control-host state backup receipt through any product API (deploy env has DEPLOY_STATE_BACKUP_ENABLED and Google Drive mirror keys); two-host restore drill; cross-host disaster recovery; a separate Sandbox-plane backup/restore drill. - Where the wall strains: the vault and time machine are vivid, but the drill's three independent checks and nine namespaces are hard to draw. - Related parts: Full walked area screens/06-a13.md; A03 quarantine path; A08 legal hold; A11 failed-delta case; A15 key cabinet."
      }
    ],
    "strain": "the vault and time machine are vivid, but the drill's three independent checks and nine namespaces are hard to draw.",
    "related": [
      {
        "label": "Full walked area screens/06-a13.md",
        "href": "/areas/A13"
      },
      {
        "label": "A03 quarantine path",
        "href": "/areas/A03"
      },
      {
        "label": "A08 legal hold",
        "href": "/areas/A08"
      },
      {
        "label": "A11 failed-delta case",
        "href": "/areas/A11"
      },
      {
        "label": "A15 key cabinet.",
        "href": "/areas/A15"
      }
    ],
    "verifierIds": [
      "a13-vault-summary",
      "a13-vault-controls",
      "a13-backup-overview",
      "a13-delta-status",
      "a13-restore-drill",
      "a13-limits"
    ]
  },
  {
    "id": "A14",
    "path": "/areas/A14",
    "wallName": "Dials, switches & sync rail",
    "title": "A14 — Dials, switches & sync rail",
    "wallCaption": "A14 — Dials, switches & sync rail",
    "redTag": "Changing one switch needs a midnight redeploy, and the practice copy drifts away from Live.",
    "missingPart": "a dial panel on the wall, a guarded lever for workers and flags, and a one-way reference rail from Live to Sandbox.",
    "wallPicture": "Beside the wall (not on the rail) sits a workbench panel of dials and labelled switches, a small guarded lever box, and a narrow one-way rail carrying only reference cards from the Live side to the Sandbox side.",
    "surface": "Evolution (v2) adds runtime control without redeploying. config_definitions describe keys with types/defaults/scopes; config/v1/definitions|values|history expose values and history, PUT /values changes them and POST /rollback reverts; governed keys require a CONFIG_DEFINITION_OVERRIDE approval. feature_flags carry optional targeting rules (rules_json, evaluated by role/merchant/percentage) and changes can require FEATURE_FLAG approval. worker_controls tune each background worker (enabled, interval, batch, concurrency, dry run, paused until, version) and can require WORKER_CONTROL approval. Policies cover the business calendar and retry (policies/v1, calendar, retry/:name). Built-in definitions, worker controls, flags and policies seed lazily on first Evolution read. Sandbox sync copies allowlisted reference/catalog tables from Live to Sandbox: validates Live source vs Sandbox target, refuses PII/ledger tables, streams COPY into a staging schema, upserts and writes a sandbox_sync_audits row while bumping live_sync_revision. Events ride a checkout SSE ring buffer with Last-Event-ID replay; the merchant external API publishes /events, /events/schema and /openapi.json.",
    "firstAction": {
      "id": "area-a14-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Operations → Platform Settings; direct link http://127.0.0.1:8080/settings/platform. Second surface: Operations → Jobs & Outbox (/system/jobs-outbox).",
        "do": "open Platform Settings and its runtime configuration, flags and worker sections. If a list is empty, reload once (built-ins seed on first read).",
        "enter": "nothing.",
        "see": "the Platform Settings workspace lists platform settings and carries the Communication tab; the runtime sections show config definitions, feature flags and worker controls once seeded (before the first read the underlying tables hold 0 rows). Jobs & Outbox carries the runtime-worker and Sandbox Sync area.",
        "meaning": "runtime dials and switches let the system change without a rebuild, governed changes still wait for approval, and Sandbox reference sync is a one-way guarded rail.",
        "ifNot": "page blank/500 → admin edge/core down. Empty until reload is expected lazy seeding. Trying to override a governed key without approval should be refused or queued as an approval request; that is the guard working. The seed snapshot did not exercise the live UI edit journey; use the API path for verification and record what the screen does."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "values are versioned; an override writes a new version with history and can roll back. Feature flag evaluation checks targeting rules before default; worker controls are read by the worker each tick. Sandbox sync uses an explicit allowlist; it copies reference/catalog rows only and never money, users or personal data; an audit row records tables and counts."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "GET /api/v1/admin/config/v1/definitions, GET /api/v1/admin/feature-flags, GET /api/v1/admin/workers/v1, GET /api/v1/admin/policies/v1, POST /api/v1/admin/sandbox/sync (plan by default) and pgctl sandbox sync --execute. Sources: core-rs/src/routes/admin_evolution.rs:1-15,210-245,402-439; pg-gov-exec/src/evolution.rs; pg-config/src/sandbox_sync.rs:13,55-58; pgctl/src/sandbox_sync.rs:17,250,418; migration 20261113120000_v38_sandbox_execution_plane:26; checkout/sse.rs. - Where the wall strains: config definitions with rollback plus approval routing plus SSE replay plus OpenAPI is four features in one plaque. - Related parts: A01 engine block, A08 two-key lock, A16 post office, A17 four windows."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a14-platform-settings"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "values are versioned; an override writes a new version with history and can roll back. Feature flag evaluation checks targeting rules before default; worker controls are read by the worker each tick. Sandbox sync uses an explicit allowlist; it copies reference/catalog rows only and never money, users or personal data; an audit row records tables and counts."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "GET /api/v1/admin/config/v1/definitions, GET /api/v1/admin/feature-flags, GET /api/v1/admin/workers/v1, GET /api/v1/admin/policies/v1, POST /api/v1/admin/sandbox/sync (plan by default) and pgctl sandbox sync --execute. Sources: core-rs/src/routes/admin_evolution.rs:1-15,210-245,402-439; pg-gov-exec/src/evolution.rs; pg-config/src/sandbox_sync.rs:13,55-58; pgctl/src/sandbox_sync.rs:17,250,418; migration 20261113120000_v38_sandbox_execution_plane:26; checkout/sse.rs. - Where the wall strains: config definitions with rollback plus approval routing plus SSE replay plus OpenAPI is four features in one plaque. - Related parts: A01 engine block, A08 two-key lock, A16 post office, A17 four windows."
      }
    ],
    "strain": "config definitions with rollback plus approval routing plus SSE replay plus OpenAPI is four features in one plaque.",
    "related": [
      {
        "label": "A01 engine block",
        "href": "/areas/A01"
      },
      {
        "label": "A08 two-key lock",
        "href": "/areas/A08"
      },
      {
        "label": "A16 post office",
        "href": "/areas/A16"
      },
      {
        "label": "A17 four windows.",
        "href": "/areas/A17"
      }
    ],
    "verifierIds": [
      "area-a14-platform-settings"
    ]
  },
  {
    "id": "A15",
    "path": "/areas/A15",
    "wallName": "Badge rack, locks & sealed envelopes",
    "title": "A15 — Badge rack, locks & sealed envelopes",
    "wallCaption": "A15 — Badge rack, locks & sealed envelopes",
    "redTag": "The wrong person gets in — or a stolen password or token opens the door.",
    "missingPart": "a badge rack naming what each role may touch, strong locks on every door, and sealed envelopes for secrets.",
    "wallPicture": "Beside every door is a small badge reader; behind the wall sits a rack of badges and a locked envelope drawer.",
    "surface": "Seven staff roles — GATEWAY_ADMIN, SECURITY_ADMIN, FINANCE, COMPLIANCE, MLRO, OPERATOR, SUPPORT — with a closed catalogue of 58 authority keys plus the wildcard *, authority groups, custom access_roles and per-user role assignments; three merchant roles (MERCHANT_ADMIN, MERCHANT_STAFF, MERCHANT_CASHIER) with 17 merchant authorities. Maker/checker flags per role; role/authority assignment is guarded by role:assign; admin user changes use approvals with one open request per user. The core enforces authorities; edge checks are advisory except coarse guards. Identity: sessions are signed with Ed25519 (EdDSA v2) with HS256 dual-accept during cutover, JWKS and introspection endpoints, rotating refresh-token families with reuse detection and revocation, session revocation table/Redis; MFA guard returns 403 MFA_REQUIRED on sensitive routes; cookie sessions require a per-session CSRF token x-pg-csrf on unsafe requests. API tokens v1 (pg_live_…/pg_test_…) and v2 (pg_<plane>_<publicId>_<secret>, HMAC lookup, scopes, IP allowlist) open only /internal/merchant/external/*. Transport and secrets: internal mTLS with internal CA, ECDSA leaves and CRL reload; KMS master key; Vault v2 with bound associated data; sealed credentials; log redaction; PAN/CVV rejection; Redis sliding/fixed rate limits and login/MFA throttles; RLS tenant roles exist in the database while the core runtime uses a cross-tenant login with explicit merchant filters.",
    "firstAction": {
      "id": "area-a15-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Governance → Admin Users; direct link http://127.0.0.1:8080/users.",
        "do": "open Admin Users and open uat.operator@pg.dev.",
        "enter": "nothing.",
        "see": "the Users list loads (about 172 users in the seeded snapshot); the detail for uat.operator@pg.dev shows role OPERATOR and its 8 authorities — attempt:inquire, attempt:read, case:read, case:write, kyb:read, kyb:write, merchant:read, report_engine:run — with no aml:* key and no wildcard *. dev-admin@payment-gateway.local, in contrast, carries 54 entries including * and aml.read_confidential.",
        "meaning": "permission is a named list on each badge, not a vague role title; that difference is what stopped the operator in Case B.",
        "ifNot": "cannot open Users → your session lacks user:read; use dev-admin. uat.operator@pg.dev missing after a reset → the Phase 4 deploy fixture (core-rs admin seed-uat) must recreate it; do not substitute a wildcard admin. Repeated failed sign-in returning 429 RATE_LIMITED is the throttle working; wait for the cooldown."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "a session token carries subject, role, authorities and audience; the edge rejects a token from another portal audience, and core re-checks authorities on every write and on sensitive reads. MFA-required users must pass a challenge before a full session is issued. Refresh tokens rotate; a reused old refresh token revokes the family. Secrets are delivered to services as LoadCredential files, never in config.env. Card numbers and CVVs are rejected and redacted in logs."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "live GET /api/v1/admin/users/uat.operator@pg.dev / user list → role and 8 authorities; GET /api/v1/admin/users/dev-admin@payment-gateway.local → 54 authorities incl. * and aml.read_confidential; operator AML API 403 (Case B). Sources: core-rs/src/cli/admin.rs:65-188; pg-domain-auth/src/{admin_authorities,session_v2,cookie,api_token,throttle}.rs; core-rs/src/security/mfa.rs:61-193; pg-mtls/src/*; live 7 access roles / 82 role-authority rows / 172 users. NOT VERIFIED: full role matrix live sweep; CRL reload; external official-provider mTLS. - Where the wall strains: locks and badges explain access control, but session cryptography, refresh families, CSRF, token formats, mTLS, KMS/Vault, PAN redaction and rate limits are many unseen guards on one plaque. - Related parts: Case B; A08 two-key lock; A13 key cabinet; A16 post office."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a15-users"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "a session token carries subject, role, authorities and audience; the edge rejects a token from another portal audience, and core re-checks authorities on every write and on sensitive reads. MFA-required users must pass a challenge before a full session is issued. Refresh tokens rotate; a reused old refresh token revokes the family. Secrets are delivered to services as LoadCredential files, never in config.env. Card numbers and CVVs are rejected and redacted in logs."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "live GET /api/v1/admin/users/uat.operator@pg.dev / user list → role and 8 authorities; GET /api/v1/admin/users/dev-admin@payment-gateway.local → 54 authorities incl. * and aml.read_confidential; operator AML API 403 (Case B). Sources: core-rs/src/cli/admin.rs:65-188; pg-domain-auth/src/{admin_authorities,session_v2,cookie,api_token,throttle}.rs; core-rs/src/security/mfa.rs:61-193; pg-mtls/src/*; live 7 access roles / 82 role-authority rows / 172 users. NOT VERIFIED: full role matrix live sweep; CRL reload; external official-provider mTLS. - Where the wall strains: locks and badges explain access control, but session cryptography, refresh families, CSRF, token formats, mTLS, KMS/Vault, PAN redaction and rate limits are many unseen guards on one plaque. - Related parts: Case B; A08 two-key lock; A13 key cabinet; A16 post office."
      }
    ],
    "strain": "locks and badges explain access control, but session cryptography, refresh families, CSRF, token formats, mTLS, KMS/Vault, PAN redaction and rate limits are many unseen guards on one plaque.",
    "related": [
      {
        "label": "Case B",
        "href": "/case-b"
      },
      {
        "label": "A08 two-key lock",
        "href": "/areas/A08"
      },
      {
        "label": "A13 key cabinet",
        "href": "/areas/A13"
      },
      {
        "label": "A16 post office.",
        "href": "/areas/A16"
      }
    ],
    "verifierIds": [
      "area-a15-users"
    ]
  },
  {
    "id": "A16",
    "path": "/areas/A16",
    "wallName": "Post office",
    "title": "A16 — Post office",
    "wallCaption": "A16 — Post office",
    "redTag": "Sign-in codes and payment notices never arrive — or outbound webhooks knock on the wrong door.",
    "missingPart": "a post office with letter templates, an outbox tray, a local mail sack, and a guarded delivery slot for callbacks.",
    "wallPicture": "On the left wall sits a post office window with pigeon-holes full of bilingual letter templates, an outbox tray, a mail sack marked Maildev, and a narrow delivery slot with a signature rule.",
    "surface": "Email goes through the configured SMTP transport (live: 127.0.0.1:1025 security NONE, caught by the local Maildev inbox at http://127.0.0.1:1080/), rendered from seeded notification templates (EN/AR, channels, confidentiality classes), queued as notifications and delivered by OutboxNotificationWorker every 5 s with retry/suppress; a test-email admin route exists. SMS is a signed-webhook transport with modes OFF/AUTH_ONLY/CRITICAL_ONLY/ALL (default CRITICAL_ONLY) and six code templates; locally it is disabled (enabled false, missing webhookUrl/webhookSecret). In-app notices and the communication policy setting exist; the tipping-off guard keeps AML variables out of merchant/customer messages; communication.policy controls channels. Merchant outbound webhooks have endpoints, deliveries and attempts, use Standard Webhooks signatures (current + previous secret during rotation), retry with backoff, pin public egress DNS (no redirects), disable after persistent failures, and run on MerchantWebhookWorker every 2 s; the seeded database has 0 endpoints. Google OAuth is in code but disabled locally. Gateway egress to providers covers mTLS client certs, ten auth methods, token caching, a 2 MiB response cap, pinned DNS/allowlists and Fake-Rails-scoped headers.",
    "firstAction": {
      "id": "area-a16-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Operations → Platform Settings and its Communication tab; direct link http://127.0.0.1:8080/settings/platform. Second tab: Maildev http://127.0.0.1:1080/.",
        "do": "open the Communication tab and read the channel status; then open Maildev and read the caught messages list.",
        "enter": "nothing.",
        "see": "communication status shows email enabled and configured (SMTP host 127.0.0.1, port 1025, security NONE) with a recent delivery in state SENT; SMS shows enabled false, configured false, missing webhookUrl and webhookSecret. Maildev lists the caught test emails (18 in the seed snapshot, including the invitation to uat.operator@pg.dev; counts change as emails are sent).",
        "meaning": "email codes and notices really travel end to end into the local inbox; SMS and Google sign-in are wired but switched off here; outbound merchant webhooks are available but no endpoint is registered yet.",
        "ifNot": "Maildev empty → no email has been sent since the mail sink started (it is in-memory) or the sink is down; refresh and trigger a real code request. Communication tab shows email not configured → check Platform Settings → Communication. SMS/Google off are expected locally."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "a business transaction writes an outbox event/notification row; the worker renders the template, checks the tipping-off guard and channel policy, then sends by SMTP. Failures retry with backoff; the store records status and attempts. Outbound merchant webhooks sign the exact body with timestamp and id; the receiver verifies signature; egress resolves DNS once, pins the address and refuses redirects."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "live GET /api/v1/admin/settings/communication status object (email enabled/configured, last delivery SENT; SMS disabled); Maildev GET http://127.0.0.1:1080/ message list; notifications 4,470 rows (2,663 delivered, 1,760 suppressed, 28 failed, 19 sent); merchant_webhook_endpoints 0 rows. Sources: pg-workers/src/lifecycle_workers/notification.rs:18-20,820-884; pg-domain-comms/src/{lib,template,tipping_off}.rs; pg-workers/src/webhook_fanout.rs; pg-flow-engine/src/adapters/egress.rs; scripts/local-mail-sink.py. - Where the wall strains: one plaque hides email/SMS templates and notifications plus two different delivery systems (merchant webhooks and gateway egress). - Related parts: Case B B0 sign-in codes; A15 security; A12 Fake Rails webhooks; A17 four windows."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a16-communication"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "a business transaction writes an outbox event/notification row; the worker renders the template, checks the tipping-off guard and channel policy, then sends by SMTP. Failures retry with backoff; the store records status and attempts. Outbound merchant webhooks sign the exact body with timestamp and id; the receiver verifies signature; egress resolves DNS once, pins the address and refuses redirects."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "live GET /api/v1/admin/settings/communication status object (email enabled/configured, last delivery SENT; SMS disabled); Maildev GET http://127.0.0.1:1080/ message list; notifications 4,470 rows (2,663 delivered, 1,760 suppressed, 28 failed, 19 sent); merchant_webhook_endpoints 0 rows. Sources: pg-workers/src/lifecycle_workers/notification.rs:18-20,820-884; pg-domain-comms/src/{lib,template,tipping_off}.rs; pg-workers/src/webhook_fanout.rs; pg-flow-engine/src/adapters/egress.rs; scripts/local-mail-sink.py. - Where the wall strains: one plaque hides email/SMS templates and notifications plus two different delivery systems (merchant webhooks and gateway egress). - Related parts: Case B B0 sign-in codes; A15 security; A12 Fake Rails webhooks; A17 four windows."
      }
    ],
    "strain": "one plaque hides email/SMS templates and notifications plus two different delivery systems (merchant webhooks and gateway egress).",
    "related": [
      {
        "label": "Case B B0 sign-in codes",
        "href": "/case-b"
      },
      {
        "label": "A15 security",
        "href": "/areas/A15"
      },
      {
        "label": "A12 Fake Rails webhooks",
        "href": "/areas/A12"
      },
      {
        "label": "A17 four windows.",
        "href": "/areas/A17"
      }
    ],
    "verifierIds": [
      "area-a16-communication"
    ]
  },
  {
    "id": "A17",
    "path": "/areas/A17",
    "wallName": "Four windows",
    "title": "A17 — Four windows",
    "wallCaption": "A17 — Four windows",
    "redTag": "Four different audiences on one machine — and no window for each, or four windows that disagree.",
    "missingPart": "four shop windows onto the same wall, cut to the same frame (one shared design system).",
    "wallPicture": "Four framed windows around the rail: a big staff window with many panes (Admin), a merchant shop window, a small payer window, and a tester's window looking at the stage.",
    "surface": "All four portals are Vue 3 Vapor apps built from one shared component and token package (packages/ui, @pg/ui) consumed through a Vite/TypeScript alias; the shared UI is governed by ui:audit, ui:icons:check, ui:typecheck and ui:test. Admin portal has 119 route entries in 36 groups — dashboard, merchants and merchant 360, join requests, KYB, wallets, applications, transactions, approvals, users/roles, audit logs, AML (cases, screenings, rules, reports, reporting studio), incidents, filing adapters, operator cases, disputes, adjustments, cash-outs, reconciliation, finance (pricing, profitability, liquidity, journal entries, invariant), credential sets, gateways/wizard/AI import, rails, routes, reports catalog/studio/chrome/migrations/merchant reports, settings (platform, checkout help), system (backups, jobs & outbox, object storage), guide (8 pages), academy (10 pages), and 39 sandbox routes. Merchant portal has 58 routes — public landing, login, register, verify email, forgot/reset password, Google finish; protected /portal pages: dashboard, onboarding, guide/developers, wallets, statements, applications, links, POS and POS screen, payments, disputes, cash-outs, developer tokens/webhooks/events, reports, credentials, team; 26 sandbox routes. Checkout portal has 5 routes — /, /pay/status, /pay/:linkKey, /verify/certificate/:publicId, fallback. Fake Rails portal has 18 routes — login, dashboard, providers list/detail, merchants, transactions, accounts, scenarios, chaos matrix, webhooks, statements, diagnostics, help, hosted redirect and widget frames. All four were live HTTP 200 with their expected titles; exhaustive browser clicking of every route was not done. Global admin search exists (source routes/search/*, including Arabic search).",
    "firstAction": {
      "id": "area-a17-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Merchant portal public landing http://127.0.0.1:8085/ (public alias http://127.0.0.1:8082/), no sign-in; then compare with the Checkout portal link from A04 (http://127.0.0.1:8083/pay/PLSYNTHV0000519).",
        "do": "open both pages in two tabs and compare what each one shows.",
        "enter": "nothing.",
        "see": "the Merchant portal landing shows its own public page titled Payment Gateway · Collect on any rail. Reconcile every dinar. with sign-in; signing in leads to its /portal/... pages. The Checkout page shows only the payer's link, amount, rails and pay controls. The Admin portal is the staff back office; the Fake Rails portal (https://127.0.0.1:8447/) is the tester's bank window. All four share the same components and tokens.",
        "meaning": "each audience gets exactly one window with its own view of the same machine; the buyer never sees a staff screen.",
        "ifNot": "the Checkout portal root / returns 404 by design — open a /pay/<linkKey> link. Wrong title on a portal → wrong address/port or a stale release; use the addresses in the Home “Who stands where” section. If two portals disagree on a label for the same thing, report it as a UI wording defect."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "each portal talks only to its own edge door (/api/v1/admin/*, /api/v1/merchant/*, /api/v1/pay/*), which checks audience and schema before forwarding to core. The shared @pg/ui package supplies tokens and primitives so spacing, focus, dark/light themes and RTL stay consistent; the UI audit forbids duplicated raw controls and local token files."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "live HTTP 200 and titles for :8080, :8085/:8082, :8083/:8086, :8447; packages/ui tests + bun run ui:audit 0 violations; route tables in admin-front/src/router/index.ts (119), merchant-front/src/router/index.ts (58), checkout-front/src/router/index.ts (5), fake-rails-front/src/router/index.ts (18). Sources: packages/ui/; */src/router/index.ts; */src/layouts/. - Where the wall strains: “Four windows” is a navigation aid more than a pain-driven part; it carries 210 portal routes, the design system and admin search. - Related parts: A04 pay counter; A12 Fake Rails portal; A18 tool shelf."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a17-portals"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "each portal talks only to its own edge door (/api/v1/admin/*, /api/v1/merchant/*, /api/v1/pay/*), which checks audience and schema before forwarding to core. The shared @pg/ui package supplies tokens and primitives so spacing, focus, dark/light themes and RTL stay consistent; the UI audit forbids duplicated raw controls and local token files."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "live HTTP 200 and titles for :8080, :8085/:8082, :8083/:8086, :8447; packages/ui tests + bun run ui:audit 0 violations; route tables in admin-front/src/router/index.ts (119), merchant-front/src/router/index.ts (58), checkout-front/src/router/index.ts (5), fake-rails-front/src/router/index.ts (18). Sources: packages/ui/; */src/router/index.ts; */src/layouts/. - Where the wall strains: “Four windows” is a navigation aid more than a pain-driven part; it carries 210 portal routes, the design system and admin search. - Related parts: A04 pay counter; A12 Fake Rails portal; A18 tool shelf."
      }
    ],
    "strain": "“Four windows” is a navigation aid more than a pain-driven part; it carries 210 portal routes, the design system and admin search.",
    "related": [
      {
        "label": "A04 pay counter",
        "href": "/areas/A04"
      },
      {
        "label": "A12 Fake Rails portal",
        "href": "/areas/A12"
      },
      {
        "label": "A18 tool shelf.",
        "href": "/areas/A18"
      }
    ],
    "verifierIds": [
      "area-a17-portals"
    ]
  },
  {
    "id": "A18",
    "path": "/areas/A18",
    "wallName": "Tool shelf: manual shelf & training room",
    "title": "A18 — Tool shelf: manual shelf & training room",
    "wallCaption": "A18 — Tool shelf: manual shelf & training room",
    "redTag": "Knowledge lives in one person's head — new staff do not know how the machine works or how to test it.",
    "missingPart": "a shelf of manuals, a training room with exams, and a test bench with instruments.",
    "wallPicture": "At floor level on the far right stands a low bookshelf (Guide and provider docs), a small training desk with a certificate on the wall (Academy/Companion), and a workbench holding this walkthrough and its measuring tools (pgctl, pg-bench).",
    "surface": "The Guide is generated deterministic content inside the Admin portal: 15 books, 148 articles in English and Arabic, 173 glossary terms, 27 safeguard cards with 123 checklist items, 36 situations, 8 reading paths, 75 quick answers, 3 data blocks, 33 context-map screens, 19 error codes, 140 edge cases, with search palettes, context help and reference popovers. Academy: 8 tracks, 12 modules, 58 lessons, 116 lesson checks, 242 exam-pool questions (49 critical), 18 labs with 104 tasks, 8 exams, 13 drills, 6 pages (pages.en.json has six entries: how it works, scoring, integrity, learner FAQ, certificate, trainer); server-graded exams with cooldowns and eligibility, merged progress, opaque public certificates verifiable at the Checkout portal's /verify/certificate/:publicId route, team view/export. The Companion app is an offline Android bundle of the same Guide + Academy content with self-contained markdown, search, labs, simulators and practice exam. UAT Studio (port 5299; nginx 8448 basic auth) is this Part Wall walkthrough and its Data Lab. Provider contracts: 20 manifests and 321 documentation files under docs/providers; generator/check under scripts/provider-contracts. Engineering instruments: pgctl (deploy/verify/state/sandbox sync/backup ops/PKI), pg-bench (checkout and ledger capacity harness), the Rust workspace tests and gates (route catalog/policy check, schema snapshot/codegen/SQL-only checks, migration lint, golden-vector manifest, design build/check). The TypeScript-to-Rust migration-parity UI, scripts, docs and tests were removed; real money, backup and storage parity checks and the frozen golden fixtures remain.",
    "firstAction": {
      "id": "area-a18-first",
      "title": "Your first action in the running machine",
      "plate": null,
      "facts": {
        "where": "Admin portal, signed in as dev-admin@payment-gateway.local; menu Learning → Interactive Guide; direct link http://127.0.0.1:8080/guide.",
        "do": "open the Interactive Guide and read its front page; optionally type AML into the Guide search.",
        "enter": "nothing (or a search word).",
        "see": "the Guide home loads with its books/search and the generated totals (15 books, 148 articles in English and Arabic, 173 glossary terms, 27 safeguard cards with 123 checklist items). Academy (in the Admin portal) shows 8 tracks, 6 pages, 58 lessons, 18 labs and certificate pages; the Companion carries the same counts offline; UAT Studio is this wall walkthrough with Data Lab.",
        "meaning": "the shelf keeps the knowledge and the instruments outside one person's head; this walkthrough itself is one item on that shelf.",
        "ifNot": "Guide/Academy page missing → the Admin portal release is stale; use the Admin portal menu rather than a guessed URL. A Guide statement that contradicts a live screen is a content bug: record the article id and the screen. https://127.0.0.1:8447/ready returning HTML is not a Guide issue (use /health)."
      },
      "folds": [
        {
          "key": "howItWorks",
          "title": "How it works",
          "body": "the Guide and Academy generators read the design sources at build time and write deterministic JSON snapshots; the Admin reader and the Companion bundle both consume the same snapshot. Academy exams are graded on the server; certificates are durable rows with opaque public ids so the holder page never contains a user id. UAT Studio is a separate Bun server with its own SQLite progress store; it reads product state only to verify steps and never acts for the tester."
        },
        {
          "key": "proof",
          "title": "Proof",
          "body": "live Admin Guide page 200; admin-front/src/content/guide/generated/meta.json counts; backend-rs/bins/core-rs/src/routes/admin_academy/*; companion-app/public/content/manifest.json; UAT health GET /api/health after the Phase 4 rebuild. Sources: admin-front/src/{content,components,pages}/guide/ and academy/; core-rs/src/engine/academy/*; companion-app/; docs/providers/; scripts/provider-contracts/. - Where the wall strains: the tool shelf is support tooling outside the money machine, so its pain is softer; it belongs on a shelf beside the wall. - Related parts: This UAT Studio; A01 engine block; A10 report documents; A14 Evolution guide."
        }
      ],
      "obstacles": [],
      "verifierIds": [
        "area-a18-guide"
      ]
    },
    "folds": [
      {
        "key": "howItWorks",
        "title": "How it works",
        "body": "the Guide and Academy generators read the design sources at build time and write deterministic JSON snapshots; the Admin reader and the Companion bundle both consume the same snapshot. Academy exams are graded on the server; certificates are durable rows with opaque public ids so the holder page never contains a user id. UAT Studio is a separate Bun server with its own SQLite progress store; it reads product state only to verify steps and never acts for the tester."
      },
      {
        "key": "proof",
        "title": "Proof",
        "body": "live Admin Guide page 200; admin-front/src/content/guide/generated/meta.json counts; backend-rs/bins/core-rs/src/routes/admin_academy/*; companion-app/public/content/manifest.json; UAT health GET /api/health after the Phase 4 rebuild. Sources: admin-front/src/{content,components,pages}/guide/ and academy/; core-rs/src/engine/academy/*; companion-app/; docs/providers/; scripts/provider-contracts/. - Where the wall strains: the tool shelf is support tooling outside the money machine, so its pain is softer; it belongs on a shelf beside the wall. - Related parts: This UAT Studio; A01 engine block; A10 report documents; A14 Evolution guide."
      }
    ],
    "strain": "the tool shelf is support tooling outside the money machine, so its pain is softer; it belongs on a shelf beside the wall.",
    "related": [
      {
        "label": "This UAT Studio",
        "href": "/help"
      },
      {
        "label": "A01 engine block",
        "href": "/areas/A01"
      },
      {
        "label": "A10 report documents",
        "href": "/areas/A10"
      },
      {
        "label": "A14 Evolution guide.",
        "href": "/areas/A14"
      }
    ],
    "verifierIds": [
      "area-a18-guide"
    ]
  }
];
