import type { StoryAct } from "./types.ts";

// Act 7: Hands-On Provider Integration Lab — Al-Noor Connects a Payment Provider End-to-End Against Fake Rails.
export const ACT_07_INTEGRATION: StoryAct = {
  "id": "act-07",
  "number": 7,
  "title": "Connecting a Payment Provider End-to-End — Al-Noor's Hands-On Sandbox Lab Against Fake Rails",
  "subtitle": "From a blank gateway to a paid, inspected, fault-tested, refunded and reconciled Sandbox charger sale — with an honest map of where today's wizard UI still needs the Admin API",
  "chapterTag": "Act 7 · Provider Integration Lab",
  "storyPrologue": "Everything built in Acts 3–6 now comes together in one continuous, zero-prior-knowledge lab. Al-Noor Tech wants to sell a 25.0000 LYD USB-C charger in Sandbox — and instead of blindly trusting pre-seeded fixtures, the team proves every layer of connecting a payment provider from scratch against the Fake Rails Edfali emulator. Operations Lead Nadia Al-Werfalli opens the Fake Rails manual and picks a funded test payer; Tariq Al-Mansouri sells one baseline charger on the pre-seeded connector as a control order; Gateway Architect Youssef El-Kikly builds a brand-new custom connector (`noor_<suffix>`) by hand (recording the exact wizard UI gaps completed via Admin API) and compares it against an AI-drafted connector (`noor_ai_<suffix>`); Security Admin Salma Ben-Ali approves the cloned version after all 12 Go-Live Gates turn green; and together with Finance Director Huda Al-Fitouri they pay through the new connector, inspect Merchant, Admin, Fake Rails, and the double-entry ledger, break a fresh order with Fake Rails chaos and recover safely, and reconcile a partial 5 LYD refund. (Tip: you can also jump straight here from the Dashboard's **Start provider integration lab** button for a self-contained run.)",
  "storyEpilogue": "The entire provider-integration loop is proven end-to-end on Sandbox: Tariq and Youssef now have a side-by-side comparison of the pre-seeded Edfali baseline, the brand-new custom manual connector (`noor_<suffix>`), and the reviewed AI draft (`noor_ai_<suffix>`), verified write-only credentials, passing 12 Go-Live Gates under four-eyes approval, balanced Sandbox ledger postings, clean fault recovery, a reconciled partial refund, and an honest defect list of the wizard UI gaps. Having mastered one connector from scratch, Al-Noor Tech is ready for Opening Day at full Libyan scale in Act 8 — exercising all 9 collection modes, all 5 checkout renderers, and live showroom POS displays.",
  "personas": [
    "Nadia Al-Werfalli (Operations Lead — Fake Rails Operator)",
    "Youssef El-Kikly (Gateway Admin — Integration Maker)",
    "Salma Ben-Ali (Security Admin — Independent Checker)",
    "Tariq Al-Mansouri (Merchant Admin — Al-Noor Tech LLC)",
    "Retail Payer (Tripoli Test Customer)",
    "Huda Al-Fitouri (Finance Director — Reconciliation & Ledger Reader)"
  ],
  "estimatedMinutes": 228,
  "steps": [
    {
      "id": "act07-s01",
      "actId": "act-07",
      "sceneTitle": "Scene 7.1 · Opening Al-Noor's Practice Shop & Reading the Bank Manual",
      "title": "Open Al-Noor's Practice Shop, Inspect the Edfali Bank Manual & Trace the Seeded Chain",
      "portal": "fake-rails-front",
      "routePath": "/providers/edfali",
      "persona": "Nadia Al-Werfalli (Operations Lead — Fake Rails Operator)",
      "requiredAuthorities": [],
      "estimatedMinutes": 15,
      "narrative": "Tariq wants Al-Noor Tech to sell a 25.0000 LYD USB-C charger in Sandbox — and we want to understand every single moving part instead of treating payments like magic. Before building a brand-new payment connector, Operations Lead Nadia Al-Werfalli opens all four portals, reads the Fake Rails Edfali v1 API manual like a conversation, picks a funded test customer and a negative-control customer, and traces the pre-seeded Edfali chain inside the Admin Sandbox Mirror so the team has a clean reference point. (Tip: you can start here as a standalone lab without completing Acts 1–6 first.)",
      "beforeYouStart": [
        "Use Run Settings to select an isolated UAT deployment. Ask its owner for a test merchant, gateway maker, separate authorized checker (SECURITY_ADMIN), Fake Rails operator and finance/reconciliation readers.",
        "Use separate browser profiles for each role. Ask for a disposable merchant workspace and a reserved test window; scenario changes can affect other testers."
      ],
      "glossary": [
        {
          "term": "Fake Rails",
          "meaning": "A standalone pretend bank. Its records show what the provider did, independently of checkout."
        },
        {
          "term": "Sandbox",
          "meaning": "The gateway’s separate practice database and services. Live is a different execution plane, even on a test server."
        }
      ],
      "learning": {
        "whyItExists": "Sandbox provider seeding installs emulator integrations. Merchant demo seeding supplies shop data. Neither action proves a payment works.",
        "underTheHood": "The Sandbox provider seed installs 20 emulated provider families (gateways, rails, routes and control-plane-issued credentials) only in the SANDBOX database. It never writes the Live plane and never certifies a real bank integration.",
        "keyInvariants": [
          "Never switch to production, reset shared data or attach credentials, cookies, OTPs, full links or raw request bodies to UAT.",
          "A seeded Edfali payment only proves the seeded path, not a manually configured connector."
        ],
        "guideRefs": [
          "book-4-chapter-4.1",
          "book-5-chapter-5.1"
        ],
        "academyRefs": [
          "GATEWAY_ADMIN",
          "OPERATOR"
        ],
        "watchOutFor": [
          "Ask the owner to verify `seed sandbox-providers` ran in Sandbox if all providers are missing; never run a global reset."
        ]
      },
      "checks": [
        {
          "kind": "ROUTE",
          "label": "Check all four portals and confirm Sandbox is awake",
          "detail": "Confirm Admin, Merchant, Checkout, and Fake Rails all point at the same isolated UAT lab.",
          "howTo": [
            "Open {{adminFront}}, {{merchantFront}} and {{fakeRailsFront}} in their assigned profiles. Check the checkout address in Run Settings.",
            "In Admin open Sandbox overview and Sandbox Fake Rails. If unavailable, mark BLOCKED and ask the owner to restore the mandatory Sandbox and Fake Rails services."
          ],
          "expectedOutcome": "All four portals belong to the same lab and Sandbox is available.",
          "id": "act07-s01-c1"
        },
        {
          "kind": "INVARIANT",
          "label": "Start a run card with a unique order suffix",
          "detail": "Give every test order in this lab a clear suffix (such as n42) so baseline, custom manual, AI-draft, and fault orders never blur together.",
          "howTo": [
            "Pick an unused suffix such as n42. In step notes reserve B for baseline, M for manual, A for AI and N for negative orders.",
            "For each record time, plane, rail, gateway/version, amount, masked reference suffixes and outcome. Use BLOCKED for missing prerequisites, FAILED for observed mismatches."
          ],
          "expectedOutcome": "Notes identify the run and separate baseline, manual and AI results.",
          "id": "act07-s01-c2"
        },
        {
          "kind": "ROUTE",
          "label": "Read the Fake Rails Edfali v1 API manual",
          "detail": "Read the bank emulator's contract before opening Admin so you know every endpoint, header, and error code.",
          "howTo": [
            "Open {{fakeRailsFront}}/providers, find Edfali and open its documentation. Select Sandbox wherever a plane is offered.",
            "Locate authentication, endpoints, examples and errors. Compare the versioned base /providers/edfali/v1 with the legacy /rails/edfali path. Use one base, never both."
          ],
          "expectedOutcome": "Edfali v1 describes OTP_PULL, API key authentication and a confirmation step.",
          "id": "act07-s01-c3"
        },
        {
          "kind": "TRANSCRIPT",
          "label": "Read a payment like a two-step conversation",
          "detail": "Separate sending an OTP code (`POST /verify`) from actually debiting money (`POST /confirm`).",
          "howTo": [
            "Read POST /verify: find amount, currency, reference and mobile. Follow the returned process_id (an alias of provider_reference) into POST /confirm.",
            "Find OTP_SENT, INVALID_OTP and the paid result. Note why a successful HTTP response alone is insufficient: even a wrong code can return HTTP 200 with status AWAITING_CUSTOMER."
          ],
          "expectedOutcome": "The tester can distinguish sending a code from collecting money.",
          "id": "act07-s01-c4"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Pick one funded test customer and one negative-control customer",
          "detail": "Establish the bank-side starting balance and verify no leftover chaos faults are active.",
          "howTo": [
            "In Fake Rails open Accounts, find an active Sandbox Edfali fixture with enough balance and remaining daily allowance. Identify a frozen or low-balance fixture too.",
            "Note only aliases and starting amounts. In Scenarios inspect the current Edfali settings; ask the operator for a healthy window if faults are active."
          ],
          "expectedOutcome": "One usable test payer and one negative-control account are identified.",
          "id": "act07-s01-c5"
        },
        {
          "kind": "ROUTE",
          "label": "Trace the pre-seeded Edfali chain in Admin Sandbox Mirror",
          "detail": "Match the Fake Rails Edfali contract to its pre-seeded Gateway, Credential Set, Rail, and Route so we know our baseline exists independently.",
          "howTo": [
            "As maker open {{adminFront}}/sandbox/mirror/gateways. Confirm the Sandbox banner, find edfali and inspect its active version and Emulated · Fake Rails identity.",
            "Follow Credential Sets, Rails and Routes in the mirror. Match the verified set, edfali rail and enabled route. If missing, ask the owner to check Sandbox `seed sandbox-providers`, not Live `seed base`."
          ],
          "expectedOutcome": "The seeded chain exists independently of the proposed new integration.",
          "id": "act07-s01-c6"
        }
      ],
      "apis": [],
      "workers": [],
      "transcripts": [],
      "safeguardCards": [],
      "dataActionIds": [
        "cli-seed-sandbox-providers"
      ],
      "rustParity": {
        "status": "EXACT",
        "note": "Seeded provider bootstrap, provider policy and Fake Rails contract routes are ported to the Rust/ntex stack."
      }
    },
    {
      "id": "act07-s02",
      "actId": "act-07",
      "sceneTitle": "Scene 7.2 · Selling a Baseline 25 LYD Charger Before Changing Anything",
      "title": "Sell One Baseline 25 LYD Charger Through the Seeded Edfali Connector",
      "portal": "merchant-front",
      "routePath": "/portal/sandbox/links",
      "persona": "Tariq Al-Mansouri (Merchant Admin — Al-Noor Tech LLC)",
      "requiredAuthorities": [],
      "estimatedMinutes": 20,
      "narrative": "Before building anything custom, Al-Noor founder Tariq Al-Mansouri proves that his practice shop can take one clean 25.0000 LYD charger payment using the pre-seeded Edfali connector. This baseline control order (`Charger-B-<suffix>`) gives the team a rock-solid reference: later, if anything fails on our brand-new custom connector, we will know immediately whether the issue belongs to Al-Noor's shop setup or to our new integration.",
      "beforeYouStart": [
        "Sign in as the designated merchant at {{merchantFront}}. Open Sandbox Studio, not ordinary Payment Links.",
        "Keep Nadia's funded fixture available and use baseline order `Charger-B-<suffix>` (for example `Charger-B-n42`). For a coin-style fixture amount, enter 25.0000 LYD."
      ],
      "glossary": [
        {
          "term": "Wallet",
          "meaning": "The shop’s balance in one currency, not the payer’s bank account."
        },
        {
          "term": "Application",
          "meaning": "The shop channel that owns a link and points to a wallet."
        }
      ],
      "learning": {
        "whyItExists": "An application’s whitelist and the link’s allowed rails constrain the methods checkout can offer. A link is an invitation; an attempt is one try to pay it.",
        "underTheHood": "Saving a Sandbox link calls `POST /api/v1/merchant/sandbox/links`; listing reads `/api/v1/merchant/sandbox/studio/links` and its summary. Checkout creates an attempt through `/api/v1/pay/:linkKey/initiate` and confirms through `/api/v1/pay/:linkKey/logs/:attemptId/confirm`. The link pins its wallet, amount, currency and fee bearer at creation.",
        "keyInvariants": [
          "Only a Sandbox sbx_ checkout belongs in this exercise.",
          "A zero-fee profile changes the fee arithmetic; always explain the fee actually displayed."
        ],
        "guideRefs": [
          "book-3-chapter-3.1",
          "book-4-chapter-4.1"
        ],
        "academyRefs": [
          "GATEWAY_ADMIN",
          "OPERATOR"
        ],
        "watchOutFor": [
          "Never paste full checkout links, OTP codes or cookies into UAT notes.",
          "If Edfali does not appear, check the allowed rail code case, link expiry, application whitelist, route maintenance window and health before paying."
        ]
      },
      "checks": [
        {
          "kind": "UI_BUTTON",
          "label": "Prepare Al-Noor's Sandbox shop workspace",
          "detail": "Verify the assigned Sandbox merchant has demo workspace data without resetting any other tester.",
          "howTo": [
            "Open Sandbox Overview. Check the merchant and existing demo data. On an empty assigned workspace use Seed Demo once.",
            "Refresh Wallets and Applications. Skip Seed History: historical rows would make the new sale harder to identify."
          ],
          "expectedOutcome": "A Sandbox workspace exists without resetting anyone else.",
          "id": "act07-s02-c1"
        },
        {
          "kind": "ROUTE",
          "label": "Verify the LYD wallet and receiving application",
          "detail": "Confirm which active Sandbox LYD wallet and application will receive the charger funds.",
          "howTo": [
            "Open the LYD wallet and note its current balance and latest statement time. Confirm it is not frozen.",
            "Open Applications and match the wallet. If needed create a dedicated Sandbox application for that wallet; leave its rail whitelist blank (all rails) or include edfali."
          ],
          "expectedOutcome": "The active application belongs to Al-Noor and uses an active LYD wallet.",
          "id": "act07-s02-c2"
        },
        {
          "kind": "DIALOG",
          "label": "Create a single-use 25.0000 LYD baseline payment link",
          "detail": "Issue one fixed-price Sandbox checkout link (`Charger-B-n42`) restricted to the seeded `edfali` rail.",
          "howTo": [
            "In Sandbox Links open the creation form. Select the application, title Charger-B-n42 with your suffix, amount 25.0000, currency LYD and fee bearer MERCHANT_ABSORBS.",
            "Turn Infinite use off, set Max uses to 1, choose a future expiry, leave redirect blank and enter edfali in Allowed rails. Submit and reopen the row."
          ],
          "expectedOutcome": "The saved baseline order (`Charger-B-n42`) has the correct total, currency and application.",
          "id": "act07-s02-c3"
        },
        {
          "kind": "LINK",
          "label": "Hand the checkout URL to a clean payer browser",
          "detail": "Verify the `sbx_` Sandbox URL, shop name, 25.0000 LYD total, and allowed payment method outside the merchant session.",
          "howTo": [
            "Use Copy checkout URL. Verify the configured checkout host and sbx_ key, then open privately in a clean payer browser. Never paste it into notes.",
            "Compare title, amount and fee breakdown. If the method is missing, check expiry, allowed rail code, app whitelist, wallet, route limits and health before proceeding."
          ],
          "expectedOutcome": "Checkout shows the right shop, 25 LYD, test notice and only the permitted method.",
          "id": "act07-s02-c4"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Pay the baseline charger order with a one-time password (OTP)",
          "detail": "Start payment once, read the current 4-digit emulator code via the Sandbox Inspector, and confirm once.",
          "howTo": [
            "Select Edfali. Use the Sandbox inspector’s funded test account or enter its test mobile. Start payment once and wait for the four-digit challenge.",
            "Use the current emulator code via the inspector’s Live OTP tab, confirm once and wait for the receipt. On timeout inspect the pending attempt instead of paying again."
          ],
          "expectedOutcome": "The code challenge precedes a successful payment, not a second initiation.",
          "id": "act07-s02-c5"
        },
        {
          "kind": "INVARIANT",
          "label": "Verify the baseline sale across three independent screens",
          "detail": "Match the completed sale across Merchant Sandbox Payments, Fake Rails Transactions, and Al-Noor's LYD wallet balance.",
          "howTo": [
            "Open Merchant Sandbox Payments and the baseline order's link attempts. Match the new success by time and amount, then compare the provider reference with Fake Rails Transactions.",
            "Check wallet movement after fees. Record the baseline order (`Charger-B-n42`) separately. If it fails, investigate the seeded path; do not edit it to make the manual build pass."
          ],
          "expectedOutcome": "One successful attempt, one provider capture and one corresponding merchant credit are attributable to the baseline order (`Charger-B-n42`).",
          "id": "act07-s02-c6"
        }
      ],
      "apis": [
        "POST /v1/merchant/sandbox/links",
        "GET /v1/merchant/sandbox/studio/links",
        "GET /v1/merchant/sandbox/studio/links/summary",
        "POST /v1/pay/:linkKey/initiate",
        "POST /v1/pay/:linkKey/logs/:attemptId/confirm"
      ],
      "workers": [],
      "transcripts": [],
      "safeguardCards": [],
      "dataActionIds": [],
      "rustParity": {
        "status": "EXACT",
        "note": "Merchant Sandbox routes, link constraints, Sandbox inspector and checkout initiation are implemented in the Rust/ntex stack."
      }
    },
    {
      "id": "act07-s03",
      "actId": "act-07",
      "sceneTitle": "Scene 7.3 · Building a Brand-New Custom Connector by Hand (Wizard + Admin API)",
      "title": "Build a Custom Connector (`noor_<suffix>`) by Hand & Document Wizard UI Gaps",
      "portal": "admin-front",
      "routePath": "/sandbox/mirror/gateways",
      "persona": "Youssef El-Kikly (Gateway Admin — Integration Maker)",
      "requiredAuthorities": [
        "gateway:read",
        "gateway:write",
        "sandbox:read",
        "sandbox:write"
      ],
      "estimatedMinutes": 35,
      "narrative": "Now that the baseline control order works, Gateway Architect Youssef El-Kikly builds a brand-new second connector (`noor_<suffix>`) pointing at the same Fake Rails Edfali emulator. Walking through every layer by hand reveals how a Gateway, Environment, Auth Header, Customer Rail, HTTP Flow, Status Rules, Crypto Profile, and Inquiry Channel fit together — and honestly documents the exact places where this release's Wizard UI stops short and requires the Admin API (which you log as UI defects).",
      "beforeYouStart": [
        "Ask the owner for the seeded Edfali Sandbox base URL and an approved reachable emulator API base. Never extract the seeded secret.",
        "Have access to an Admin session token (or cookie/CSRF session) for the Admin API completion steps, plus the Edfali v1 manual from Fake Rails Providers."
      ],
      "glossary": [
        {
          "term": "Draft",
          "meaning": "An editable version that has not earned traffic."
        },
        {
          "term": "Selector",
          "meaning": "A field path telling the gateway where a particular input or response value lives."
        },
        {
          "term": "Offline simulator",
          "meaning": "A built-in mock gateway that checks the step shell without calling the provider or verifying a credential."
        }
      ],
      "learning": {
        "whyItExists": "The wizard stores a versioned flow with customer fields, private state and public actions. A saved draft is not evidence of network connectivity. In this release the wizard UI edits the step shell (method, URL, side effects, retries) and the rail/fields, but request body parameters, response outputs, full status-rule predicates, reference-format settings and channel polling policies are completed through the version JSON endpoints documented below.",
        "underTheHood": "The Admin API validates the flow, settings, crypto-profile, channel and status-rule payloads natively in `core-rs`. The API completion block is a lab fixture: it uses the contract-correct Edfali mappings (amount formatted to two decimals, customer_mobile, reference and OTP) and shows exactly which fields the UI does not expose. Record those UI gaps as defects; they are not a substitute for reading the contract.",
        "keyInvariants": [
          "Provider identity is immutable. A local gateway code is not a new provider endpoint. The draft cannot route money until a version is activated through gatekeeper approval.",
          "Never claim that a saved draft or an offline simulator run proves provider connectivity."
        ],
        "guideRefs": [
          "book-3-chapter-3.1",
          "book-6-chapter-6.2"
        ],
        "academyRefs": [
          "GATEWAY_ADMIN"
        ],
        "watchOutFor": [
          "Use the Sandbox mirror only; never configure the custom connector on Live or attach real credentials.",
          "If the wizard shows a network error after create, do not switch planes; reload Gateway details and check whether v1 already exists before creating again.",
          "If you cannot obtain an Admin API token, stop after the wizard UI steps, mark the API checks BLOCKED and report the UI mapping gap."
        ]
      },
      "checks": [
        {
          "kind": "DIALOG",
          "label": "Create the custom gateway shell (`noor_<suffix>`) in Sandbox Mirror",
          "detail": "Create a brand-new gateway with an unmistakable name and explicit Emulated · Fake Rails identity.",
          "howTo": [
            "Open {{adminFront}}/sandbox/mirror/gateways and click New Gateway. Use code noor_n42, name Noor practice bank, operator Al-Noor Lab, country LY, kind DIRECT, risk class NORMAL and provider class Emulated · Fake Rails. Replace n42 throughout the run.",
            "Submit; the wizard opens on Identity & Basics. Confirm a draft version v1 was auto-created. Select Verification State VERIFIED only for this controlled Sandbox lab, review the explicit provider identity, and click Save. Record the gateway ID and version UUID from the address/tools."
          ],
          "expectedOutcome": "A new gateway exists with a draft version and explicit emulator identity.",
          "id": "act07-s03-c1"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Configure environment URL, API-key header auth, and customer OTP rail",
          "detail": "Point Step 2 at the Fake Rails Edfali v1 base URL and define the custom `noor_otp_<suffix>` checkout rail in Step 3.",
          "howTo": [
            "Step 2 Environments & Auth: set Base URL to the seeded Edfali Sandbox base ({{fakeRailsApi}}/providers/edfali/v1, or the exact base shown on the seeded edfali gateway). Add its hostname to Allowed Hosts; set Auth Method API_KEY, Auth Apply HEADER, Header name X-API-KEY and key_ref api_key. Save.",
            "Step 3 Customer Catalog: click Add rail. Enter code noor_otp_n42, labels Noor practice OTP / نور للدفع التجريبي, type OTP_PULL, currency LYD, min_amount 1, max_amount 5000. Add fields customer_mobile (type phone, required, regex 09[0-9]{8}) and otp (type otp, required, min/max length 4). Save. This creates the rail and a route for the custom connector (`noor_n42`). Do not configure secret values in URLs."
          ],
          "expectedOutcome": "The draft stores the emulator base, API-key header and an OTP_PULL rail with validated fields.",
          "id": "act07-s03-c2"
        },
        {
          "kind": "API",
          "label": "Load the six HTTP flow phases via the Admin API (Wizard UI gap)",
          "detail": "Because the wizard Flow Builder edits only the step shell, load the reviewed request/response mappings through the version flows endpoint.",
          "howTo": [
            "Copy a fresh Admin session token from a browser request (`Authorization: Bearer …`). For cookie-mode sessions, keep the browser cookie and send the readable pg_csrf cookie value in the x-pg-csrf header instead of Authorization. Never save the token in UAT notes.",
            "Replace `TOKEN` and `VERSION_ID` (the draft v1 UUID from the wizard) in the command below and run it. Then reload the wizard Step 5 and confirm the six phases exist. Record that the UI cannot enter the parameter/output table itself."
          ],
          "expectedOutcome": "HTTP 200 is returned and the version stores CREDENTIAL_CHECK, INITIATE, SUBMIT, VERIFY, REFUND and VOID flows.",
          "command": "TOKEN='<ADMIN_TOKEN>'\nVERSION_ID='<V1_DRAFT_VERSION_UUID>'\ncurl -k -sS -X PUT \"{{adminApi}}/api/v1/admin/sandbox/mirror/gateway-versions/$VERSION_ID/flows\" \\\n  -H \"Authorization: Bearer $TOKEN\" -H 'Content-Type: application/json' --data-binary @- <<'JSON'\n{\n \"flows\": [\n  {\n   \"phase\": \"CREDENTIAL_CHECK\",\n   \"steps\": [\n    {\n     \"type\": \"HTTP\",\n     \"method\": \"GET\",\n     \"urlTemplate\": \"{api}/credential/check\",\n     \"contentType\": \"application/json\",\n     \"sideEffect\": \"READ_ONLY\",\n     \"retryPolicy\": \"SAFE\",\n     \"pointOfNoReturn\": false,\n     \"idempotencyConfig\": {\n      \"mode\": \"NONE\"\n     },\n     \"parameters\": [],\n     \"outputs\": [\n      {\n       \"name\": \"valid\",\n       \"selector\": \"valid\",\n       \"storeAs\": \"STATE\",\n       \"required\": true\n      }\n     ]\n    }\n   ]\n  },\n  {\n   \"phase\": \"INITIATE\",\n   \"steps\": [\n    {\n     \"type\": \"HTTP\",\n     \"method\": \"POST\",\n     \"urlTemplate\": \"{api}/verify\",\n     \"contentType\": \"application/json\",\n     \"sideEffect\": \"SENDS_NOTIFICATION\",\n     \"retryPolicy\": \"SAFE_WITH_COOLDOWN\",\n     \"pointOfNoReturn\": false,\n     \"idempotencyConfig\": {\n      \"mode\": \"NONE\",\n      \"key_name\": \"\",\n      \"source_template\": \"\"\n     },\n     \"parameters\": [\n      {\n       \"place\": \"BODY\",\n       \"key\": \"amount\",\n       \"source\": \"ATTEMPT\",\n       \"selector\": \"totalChargedAmount\",\n       \"transforms\": [\n        {\n         \"op\": \"format_decimal\",\n         \"args\": [\n          2\n         ]\n        }\n       ]\n      },\n      {\n       \"place\": \"BODY\",\n       \"key\": \"currency\",\n       \"source\": \"CONSTANT\",\n       \"constantValue\": \"LYD\"\n      },\n      {\n       \"place\": \"BODY\",\n       \"key\": \"reference\",\n       \"source\": \"ATTEMPT\",\n       \"selector\": \"reference\"\n      },\n      {\n       \"place\": \"BODY\",\n       \"key\": \"mobile_number\",\n       \"source\": \"CUSTOMER_FIELD\",\n       \"selector\": \"customer_mobile\"\n      }\n     ],\n     \"outputs\": [\n      {\n       \"name\": \"process_id\",\n       \"selector\": \"process_id\",\n       \"storeAs\": \"STATE\",\n       \"required\": true\n      },\n      {\n       \"name\": \"provider_reference\",\n       \"selector\": \"provider_reference\",\n       \"storeAs\": \"STATE\",\n       \"required\": false\n      }\n     ]\n    }\n   ]\n  },\n  {\n   \"phase\": \"SUBMIT\",\n   \"steps\": [\n    {\n     \"type\": \"HTTP\",\n     \"method\": \"POST\",\n     \"urlTemplate\": \"{api}/confirm\",\n     \"contentType\": \"application/json\",\n     \"sideEffect\": \"MOVES_MONEY\",\n     \"retryPolicy\": \"NEVER\",\n     \"pointOfNoReturn\": true,\n     \"idempotencyConfig\": {\n      \"mode\": \"NONE\",\n      \"key_name\": \"\",\n      \"source_template\": \"\"\n     },\n     \"parameters\": [\n      {\n       \"place\": \"BODY\",\n       \"key\": \"process_id\",\n       \"source\": \"STATE\",\n       \"selector\": \"process_id\"\n      },\n      {\n       \"place\": \"BODY\",\n       \"key\": \"otp\",\n       \"source\": \"CUSTOMER_FIELD\",\n       \"selector\": \"otp\"\n      },\n      {\n       \"place\": \"BODY\",\n       \"key\": \"reference\",\n       \"source\": \"ATTEMPT\",\n       \"selector\": \"reference\"\n      },\n      {\n       \"place\": \"BODY\",\n       \"key\": \"amount\",\n       \"source\": \"ATTEMPT\",\n       \"selector\": \"totalChargedAmount\",\n       \"transforms\": [\n        {\n         \"op\": \"format_decimal\",\n         \"args\": [\n          2\n         ]\n        }\n       ]\n      }\n     ],\n     \"outputs\": [\n      {\n       \"name\": \"status\",\n       \"selector\": \"status\",\n       \"storeAs\": \"STATE\",\n       \"required\": true\n      },\n      {\n       \"name\": \"provider_reference\",\n       \"selector\": \"provider_reference\",\n       \"storeAs\": \"PROVIDER_REF\",\n       \"required\": true\n      },\n      {\n       \"name\": \"settled_amount\",\n       \"selector\": \"amount\",\n       \"storeAs\": \"SETTLED_AMOUNT\",\n       \"required\": false\n      },\n      {\n       \"name\": \"network_ref\",\n       \"selector\": \"network_reference\",\n       \"storeAs\": \"NETWORK_REF\",\n       \"required\": false\n      }\n     ]\n    }\n   ]\n  },\n  {\n   \"phase\": \"VERIFY\",\n   \"steps\": [\n    {\n     \"type\": \"HTTP\",\n     \"method\": \"GET\",\n     \"urlTemplate\": \"{api}/status/{reference}\",\n     \"contentType\": \"application/json\",\n     \"sideEffect\": \"READ_ONLY\",\n     \"retryPolicy\": \"SAFE\",\n     \"pointOfNoReturn\": false,\n     \"idempotencyConfig\": {\n      \"mode\": \"NONE\",\n      \"key_name\": \"\",\n      \"source_template\": \"\"\n     },\n     \"parameters\": [\n      {\n       \"place\": \"PATH\",\n       \"key\": \"reference\",\n       \"source\": \"ATTEMPT\",\n       \"selector\": \"reference\"\n      }\n     ],\n     \"outputs\": [\n      {\n       \"name\": \"status\",\n       \"selector\": \"status\",\n       \"storeAs\": \"STATE\",\n       \"required\": true\n      },\n      {\n       \"name\": \"result\",\n       \"selector\": \"result\",\n       \"storeAs\": \"STATE\",\n       \"required\": false\n      },\n      {\n       \"name\": \"action_code\",\n       \"selector\": \"ActionCode\",\n       \"storeAs\": \"STATE\",\n       \"required\": false\n      },\n      {\n       \"name\": \"settled_amount\",\n       \"selector\": \"amount\",\n       \"storeAs\": \"SETTLED_AMOUNT\",\n       \"required\": false\n      },\n      {\n       \"name\": \"provider_reference\",\n       \"selector\": \"provider_reference\",\n       \"storeAs\": \"PROVIDER_REF\",\n       \"required\": false\n      },\n      {\n       \"name\": \"network_ref\",\n       \"selector\": \"network_reference\",\n       \"storeAs\": \"NETWORK_REF\",\n       \"required\": false\n      }\n     ]\n    }\n   ]\n  },\n  {\n   \"phase\": \"REFUND\",\n   \"steps\": [\n    {\n     \"type\": \"HTTP\",\n     \"method\": \"POST\",\n     \"urlTemplate\": \"{api}/refund\",\n     \"contentType\": \"application/json\",\n     \"sideEffect\": \"MOVES_MONEY\",\n     \"retryPolicy\": \"NEVER\",\n     \"pointOfNoReturn\": true,\n     \"idempotencyConfig\": {\n      \"mode\": \"HEADER\",\n      \"key_name\": \"Idempotency-Key\",\n      \"source_template\": \"{adjustmentId}\"\n     },\n     \"parameters\": [\n      {\n       \"place\": \"BODY\",\n       \"key\": \"reference\",\n       \"source\": \"ATTEMPT\",\n       \"selector\": \"reference\"\n      },\n      {\n       \"place\": \"BODY\",\n       \"key\": \"provider_reference\",\n       \"source\": \"ATTEMPT\",\n       \"selector\": \"providerReference\"\n      },\n      {\n       \"place\": \"BODY\",\n       \"key\": \"amount\",\n       \"source\": \"CUSTOMER_FIELD\",\n       \"selector\": \"amount\"\n      },\n      {\n       \"place\": \"BODY\",\n       \"key\": \"adjustment_id\",\n       \"source\": \"CUSTOMER_FIELD\",\n       \"selector\": \"adjustmentId\"\n      }\n     ],\n     \"outputs\": [\n      {\n       \"name\": \"status\",\n       \"selector\": \"status\",\n       \"storeAs\": \"STATE\",\n       \"required\": true\n      },\n      {\n       \"name\": \"refund_reference\",\n       \"selector\": \"provider_refund_ref\",\n       \"storeAs\": \"PROVIDER_REF\",\n       \"required\": false\n      }\n     ]\n    }\n   ]\n  },\n  {\n   \"phase\": \"VOID\",\n   \"steps\": [\n    {\n     \"type\": \"HTTP\",\n     \"method\": \"POST\",\n     \"urlTemplate\": \"{api}/void\",\n     \"contentType\": \"application/json\",\n     \"sideEffect\": \"MOVES_MONEY\",\n     \"retryPolicy\": \"NEVER\",\n     \"pointOfNoReturn\": true,\n     \"idempotencyConfig\": {\n      \"mode\": \"HEADER\",\n      \"key_name\": \"Idempotency-Key\",\n      \"source_template\": \"{adjustmentId}\"\n     },\n     \"parameters\": [\n      {\n       \"place\": \"BODY\",\n       \"key\": \"reference\",\n       \"source\": \"ATTEMPT\",\n       \"selector\": \"reference\"\n      },\n      {\n       \"place\": \"BODY\",\n       \"key\": \"provider_reference\",\n       \"source\": \"ATTEMPT\",\n       \"selector\": \"providerReference\"\n      },\n      {\n       \"place\": \"BODY\",\n       \"key\": \"amount\",\n       \"source\": \"CUSTOMER_FIELD\",\n       \"selector\": \"amount\"\n      },\n      {\n       \"place\": \"BODY\",\n       \"key\": \"adjustment_id\",\n       \"source\": \"CUSTOMER_FIELD\",\n       \"selector\": \"adjustmentId\"\n      }\n     ],\n     \"outputs\": [\n      {\n       \"name\": \"status\",\n       \"selector\": \"status\",\n       \"storeAs\": \"STATE\",\n       \"required\": true\n      },\n      {\n       \"name\": \"refund_reference\",\n       \"selector\": \"provider_refund_ref\",\n       \"storeAs\": \"PROVIDER_REF\",\n       \"required\": false\n      }\n     ]\n    }\n   ]\n  }\n ]\n}\nJSON",
          "id": "act07-s03-c3"
        },
        {
          "kind": "API",
          "label": "Load environment key `api`, status rules, settings, crypto & inquiry channel via Admin API",
          "detail": "Load the remaining contract fields the wizard UI does not expose as typed editors.",
          "howTo": [
            "Use the same Admin session token and V1 draft UUID in the command below. It rewrites the environment row under the base-URL key api (the wizard UI saves the key as SANDBOX, while flow templates read {api}), then calls status-rules, settings, crypto-profiles and channels on the Sandbox mirror. The settings request deliberately uses the API field names amountScale, amountPrecision and referenceFormat; the visible Step 7 Amount fields write different keys and do not save the reference format.",
            "Reload wizard Step 4 (crypto profile NOOR_CALLBACK_VERIFY), Step 6 (INQUIRY_POLL channel noor-poll with Must Inquire on) and Step 7 (status rules). Record the UI gaps: Step 7 cannot enter rule phase/selector/operator/value or reference format, and Step 6 does not persist route poll policies."
          ],
          "expectedOutcome": "Each PUT returns HTTP 200 and the draft has amount scale 100, precision 2, NEAREST, reference format, callback-verify profile, inquiry channel and status rules.",
          "command": "TOKEN='<ADMIN_TOKEN>'\nVERSION_ID='<V1_DRAFT_VERSION_UUID>'\nput() {\n  curl -k -sS -X PUT \"{{adminApi}}/api/v1/admin/sandbox/mirror/gateway-versions/$VERSION_ID/$1\" \\\n    -H \"Authorization: Bearer $TOKEN\" -H 'Content-Type: application/json' --data-binary @- -w \"\\n$1 -> HTTP %{http_code}\\n\"\n}\nput environments <<'JSON'\n{\n \"environments\": [\n  {\n   \"code\": \"api\",\n   \"env\": \"SANDBOX\",\n   \"baseUrl\": \"{{fakeRailsApi}}/providers/edfali/v1\",\n   \"enabled\": true\n  }\n ],\n \"env\": \"SANDBOX\"\n}\nJSON\nput status-rules <<'JSON'\n{\n \"statusRules\": [\n  {\n   \"phase\": \"INITIATE\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"AWAITING_CUSTOMER\",\n   \"canonicalStatus\": \"AWAITING_CUSTOMER\"\n  },\n  {\n   \"phase\": \"INITIATE\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"OTP_SENT\",\n   \"canonicalStatus\": \"AWAITING_CUSTOMER\"\n  },\n  {\n   \"phase\": \"INITIATE\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"FAILED\",\n   \"canonicalStatus\": \"FAILED\",\n   \"canonicalError\": \"TERMINAL_DECLINE\"\n  },\n  {\n   \"phase\": \"SUBMIT\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"PAID\",\n   \"canonicalStatus\": \"SUCCEEDED\"\n  },\n  {\n   \"phase\": \"SUBMIT\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"SUCCESS\",\n   \"canonicalStatus\": \"SUCCEEDED\"\n  },\n  {\n   \"phase\": \"SUBMIT\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"SUCCEEDED\",\n   \"canonicalStatus\": \"SUCCEEDED\"\n  },\n  {\n   \"phase\": \"SUBMIT\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"CAPTURED\",\n   \"canonicalStatus\": \"SUCCEEDED\"\n  },\n  {\n   \"phase\": \"SUBMIT\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"AWAITING_CUSTOMER\",\n   \"canonicalStatus\": \"AWAITING_CUSTOMER\"\n  },\n  {\n   \"phase\": \"SUBMIT\",\n   \"selector\": \"error\",\n   \"op\": \"equals\",\n   \"value\": \"INVALID_OTP\",\n   \"canonicalStatus\": \"AWAITING_CUSTOMER\",\n   \"canonicalSubstatus\": \"RETRYABLE_OTP\"\n  },\n  {\n   \"phase\": \"SUBMIT\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"INVALID_OTP\",\n   \"canonicalStatus\": \"AWAITING_CUSTOMER\",\n   \"canonicalSubstatus\": \"RETRYABLE_OTP\"\n  },\n  {\n   \"phase\": \"SUBMIT\",\n   \"selector\": \"error_code\",\n   \"op\": \"equals\",\n   \"value\": \"WRONG_OTP\",\n   \"canonicalStatus\": \"AWAITING_CUSTOMER\",\n   \"canonicalSubstatus\": \"RETRYABLE_OTP\"\n  },\n  {\n   \"phase\": \"SUBMIT\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"FAILED\",\n   \"canonicalStatus\": \"FAILED\",\n   \"canonicalError\": \"TERMINAL_DECLINE\"\n  },\n  {\n   \"phase\": \"SUBMIT\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"DECLINED\",\n   \"canonicalStatus\": \"FAILED\",\n   \"canonicalError\": \"TERMINAL_DECLINE\"\n  },\n  {\n   \"phase\": \"VERIFY\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"PAID\",\n   \"canonicalStatus\": \"SUCCEEDED\"\n  },\n  {\n   \"phase\": \"VERIFY\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"SUCCESS\",\n   \"canonicalStatus\": \"SUCCEEDED\"\n  },\n  {\n   \"phase\": \"VERIFY\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"AWAITING_CUSTOMER\",\n   \"canonicalStatus\": \"VERIFYING\"\n  },\n  {\n   \"phase\": \"VERIFY\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"PENDING\",\n   \"canonicalStatus\": \"VERIFYING\"\n  },\n  {\n   \"phase\": \"VERIFY\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"FAILED\",\n   \"canonicalStatus\": \"FAILED\",\n   \"canonicalError\": \"TERMINAL_DECLINE\"\n  },\n  {\n   \"phase\": \"REFUND\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"REFUNDED\",\n   \"canonicalStatus\": \"SUCCEEDED\"\n  },\n  {\n   \"phase\": \"REFUND\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"PARTIALLY_REFUNDED\",\n   \"canonicalStatus\": \"SUCCEEDED\"\n  },\n  {\n   \"phase\": \"REFUND\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"FAILED\",\n   \"canonicalStatus\": \"FAILED\",\n   \"canonicalError\": \"TERMINAL_DECLINE\"\n  },\n  {\n   \"phase\": \"VOID\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"VOIDED\",\n   \"canonicalStatus\": \"SUCCEEDED\"\n  },\n  {\n   \"phase\": \"VOID\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"CANCELLED\",\n   \"canonicalStatus\": \"SUCCEEDED\"\n  },\n  {\n   \"phase\": \"VOID\",\n   \"selector\": \"status\",\n   \"op\": \"equals\",\n   \"value\": \"FAILED\",\n   \"canonicalStatus\": \"FAILED\",\n   \"canonicalError\": \"TERMINAL_DECLINE\"\n  }\n ]\n}\nJSON\nput settings <<'JSON'\n{\n \"amountPipeline\": {\n  \"amountScale\": 100,\n  \"amountPrecision\": 2,\n  \"amountRounding\": \"NEAREST\",\n  \"amountFormat\": \"STRING_DECIMAL\",\n  \"referenceFormat\": {\n   \"prefix\": \"PG\",\n   \"template\": \"{attempt.reference}\",\n   \"pattern\": \"^[A-Z0-9-]{8,64}$\",\n   \"source\": \"attempt.reference\"\n  },\n  \"sessionTtlSeconds\": 600,\n  \"otpTtlSeconds\": 300,\n  \"otpResendCooldownSeconds\": 60,\n  \"maxOtpAttempts\": 3,\n  \"supportsStatusCheck\": false,\n  \"supportsIdempotencyKey\": false,\n  \"supportsCancel\": false,\n  \"timeoutMs\": 15000,\n  \"maxResponseBytes\": 2097152,\n  \"gatewayTimezone\": \"Africa/Tripoli\"\n }\n}\nJSON\nput crypto-profiles <<'JSON'\n{\n \"cryptoProfiles\": [\n  {\n   \"name\": \"NOOR_CALLBACK_VERIFY\",\n   \"direction\": \"INBOUND_VERIFY\",\n   \"algorithm\": \"HMAC_SHA256\",\n   \"keyEncoding\": \"UTF8\",\n   \"canonicalization\": \"SORTED_VALUES_HASH\",\n   \"secretRef\": \"CREDENTIAL.webhook_secret\",\n   \"toleranceSeconds\": 0,\n   \"outputEncoding\": \"HEX_UPPER\"\n  }\n ]\n}\nJSON\nput channels <<'JSON'\n{\n \"confirmationChannels\": [\n  {\n   \"kind\": \"INQUIRY_POLL\",\n   \"name\": \"noor-poll\",\n   \"mustInquire\": true\n  }\n ]\n}\nJSON",
          "id": "act07-s03-c4"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Review the saved custom connector against the Edfali bank manual",
          "detail": "Read back Steps 2, 3, 4, and 7 like a peer reviewer to confirm every mapping matches the bank contract and zero secrets appear.",
          "howTo": [
            "Open Step 2 (base URL and X-API-KEY), Step 3 (customer_mobile phone pattern and otp challenge), Step 4 (HMAC_SHA256, UTF8, SORTED_VALUES_HASH, CREDENTIAL.webhook_secret) and Step 7 (scale 100, precision 2, NEAREST).",
            "Compare amount formatting to the JSON: 25.0000 LYD becomes \"25.00\" (two decimals). Confirm the private process_id selector is stored in STATE and the provider_reference output is captured. Do not edit status rules through the incomplete UI controls after loading them."
          ],
          "expectedOutcome": "Every visible configuration matches the Edfali manual and no secret value appears in the UI.",
          "id": "act07-s03-c5"
        },
        {
          "kind": "INVARIANT",
          "label": "Log the wizard UI gaps and keep v1 as an inactive draft",
          "detail": "Separate a saved draft from a live payable route, and record the four specific wizard UI gaps before moving on.",
          "howTo": [
            "Reopen Gateway details for noor_n42 and confirm v1 is DRAFT, not LIVE. Do not submit the v1 draft for approval yet; v1 has no older same-gateway rollback version and the go-live gate 7 cannot pass until Scene 7.6 clones it.",
            "Write defects for: missing parameter/output editor in Flow Builder, environment base URL saved under key SANDBOX instead of api, missing reference-format/predicate editors in Status Rules & Settings, and channel poll-policy persistence. Keep the run suffix in notes. If your deployment lacks the API token, mark this step BLOCKED with the exact UI gap."
          ],
          "expectedOutcome": "The custom connector (`noor_n42`) remains an inactive draft; the tester has a clear defect list and no secret in notes.",
          "id": "act07-s03-c6"
        }
      ],
      "apis": [
        "POST /v1/admin/gateways",
        "PUT /v1/admin/sandbox/mirror/gateway-versions/:vid/flows",
        "PUT /v1/admin/sandbox/mirror/gateway-versions/:vid/status-rules",
        "PUT /v1/admin/sandbox/mirror/gateway-versions/:vid/settings",
        "PUT /v1/admin/sandbox/mirror/gateway-versions/:vid/crypto-profiles",
        "PUT /v1/admin/sandbox/mirror/gateway-versions/:vid/channels"
      ],
      "workers": [],
      "transcripts": [],
      "safeguardCards": [],
      "dataActionIds": [],
      "rustParity": {
        "status": "EXACT",
        "note": "Gateway create, wizard persistence, version flows/settings/crypto/status-rule/channel endpoints and the offline dry-run/suite are implemented in the Rust/ntex stack; the UI gaps above are interface gaps, not missing core endpoints."
      }
    },
    {
      "id": "act07-s04",
      "actId": "act-07",
      "sceneTitle": "Scene 7.4 · Teaching the AI Spec Importer the Same Contract & Comparing Drafts",
      "title": "Generate, Verify, Repair & Import an AI-Drafted Connector (`noor_ai_<suffix>`)",
      "portal": "admin-front",
      "routePath": "/gateways/ai-import",
      "persona": "Youssef El-Kikly (Gateway Admin — Integration Maker)",
      "requiredAuthorities": [
        "gateway:read",
        "gateway:write"
      ],
      "estimatedMinutes": 20,
      "narrative": "Can an AI assistant draft the same Edfali connector safely without inventing credentials or skipping critical bank rules? Youssef tests the Smart AI Spec Importer (`/gateways/ai-import`) on a separate draft (`noor_ai_<suffix>`), checking the plane boundary first, retrieving the official `OTP_PULL` prompt transcript, deliberately breaking a required field to prove the 4-layer verifier catches semantic bugs without creating a version, repairing and comparing the AI draft side by side against his manual connector, and importing it strictly as an unrouted `DRAFT`.",
      "beforeYouStart": [
        "Smart AI Integration has no dedicated Sandbox mirror page in the Admin UI. Use a separate session only on an authorized, attested testing server whose Live policy permits emulation. Otherwise do the offline review and mark server checks BLOCKED.",
        "Obtain the approved public Edfali manual and a sanitized sample spec or approved AI tool. Never export a real integration, internal URLs or customer records."
      ],
      "glossary": [
        {
          "term": "Transcript",
          "meaning": "The importer’s instructions for generating a spec, not a payment log."
        },
        {
          "term": "Spec",
          "meaning": "Structured JSON describing a connector, not executable application code."
        }
      ],
      "learning": {
        "whyItExists": "Verification checks the proposed structure and mappings. Import is a separate governed draft write to the selected plane, not a copy into Sandbox.",
        "underTheHood": "The importer exposes `/v1/admin/gateways/ai-transcript`, `/spec-verify` and `/spec-import`. The import endpoint re-verifies inside the transaction and creates one DRAFT version via the materializer; the provider class is validated by the deployment/plane policy and cannot be changed for an existing gateway. On ordinary Live, emulated providers are refused; an attested testing-server Live plane may allow them while production never can.",
        "keyInvariants": [
          "Ordinary Live cannot host emulators. Official sandbox on testing Live needs its own permission. Never change policy or relabel an emulator to proceed.",
          "Do not paste customer data, internal hostnames, real credentials or full imported specs into the UAT database.",
          "A valid JSON parse is not semantic verification; read every warning and required field."
        ],
        "guideRefs": [
          "book-3-chapter-3.1",
          "book-6-chapter-6.2"
        ],
        "academyRefs": [
          "GATEWAY_ADMIN"
        ],
        "watchOutFor": [
          "If the live plane is ordinary (not an attested testing server) or you are in the Sandbox mirror, do not attempt UI server actions; mark checks 4-6 BLOCKED and keep the offline review."
        ]
      },
      "checks": [
        {
          "kind": "INVARIANT",
          "label": "Confirm the execution-plane & testing-server policy boundary first",
          "detail": "Verify whether this environment allows Emulated · Fake Rails on the AI Importer plane before attempting any server write.",
          "howTo": [
            "Confirm with the operator which plane the importer targets. In the mirror do not force navigation past an unavailable-screen warning.",
            "Only in the authorized lab exit Sandbox or open the Live Admin portal and go to Gateways → Smart AI Integration. Confirm Emulated · Fake Rails is offered. If unavailable, stop server steps; continue the manual Sandbox story."
          ],
          "expectedOutcome": "The access decision is recorded before any server action.",
          "id": "act07-s04-c1"
        },
        {
          "kind": "TRANSCRIPT",
          "label": "Retrieve the official `OTP_PULL` AI transcript and compare with `REDIRECT`",
          "detail": "Confirm the AI prompt handbook matches an OTP-pull flow rather than a browser-redirect flow.",
          "howTo": [
            "Select OTP_PULL and retrieve its transcript. Read the required sections, example and supported transforms.",
            "Compare with the REDIRECT transcript: identify which customer action would replace the code form. Return to OTP_PULL."
          ],
          "expectedOutcome": "The prompt matches OTP_PULL rather than a redirect or embedded card flow.",
          "id": "act07-s04-c2"
        },
        {
          "kind": "TRANSCRIPT",
          "label": "Draft a sanitized `noor_ai_<suffix>` JSON spec without real secrets",
          "detail": "Feed the official transcript and public Edfali manual to the assistant using named secret references only.",
          "howTo": [
            "Supply the approved transcript and public emulator manual. Ask: map verify, confirm, inquiry, refund and errors. Use named secret references only. List missing facts separately; do not guess.",
            "Check the JSON against the manual field by field. Remove prose and code fences from the import input. Resolve unknowns with the owner, never with invented credentials."
          ],
          "expectedOutcome": "One reviewable JSON document describes a separate noor_ai_n42 gateway.",
          "id": "act07-s04-c3"
        },
        {
          "kind": "API",
          "label": "Prove semantic verification rejects a broken draft safely",
          "detail": "Remove a required field on a disposable copy and run Verify — confirming clear error locations and zero versions created.",
          "howTo": [
            "On a disposable copy remove a required field identified by the transcript. Run verification, not import.",
            "Read the reported location and repair guidance. Verify that no new gateway version was created. A parsing error alone does not demonstrate semantic validation."
          ],
          "expectedOutcome": "Verification identifies the invalid field and creates no gateway version.",
          "id": "act07-s04-c4"
        },
        {
          "kind": "API",
          "label": "Repair the draft and peer-review it against your manual connector",
          "detail": "Re-verify the repaired spec and compare amount scaling, mobile regex, `process_id`, retry policy, and status rules.",
          "howTo": [
            "Restore the field, apply the repair prompt to sanitized material if needed and verify again. Review all reported checks and warnings.",
            "Compare amount scale, mobile field, process_id, retry policy, statuses and required confirmation evidence with the custom manual connector. Resolve differences before accepting any import."
          ],
          "expectedOutcome": "The corrected version verifies and discrepancies with the manual build have explanations.",
          "id": "act07-s04-c5"
        },
        {
          "kind": "DIALOG",
          "label": "Import the AI draft (`noor_ai_<suffix>`) as an unrouted DRAFT only",
          "detail": "Complete the `sg-ai-import-draft` safeguard card and verify the imported draft stays unrouted and separate from both the baseline and manual connectors.",
          "howTo": [
            "Recheck the unique code noor_ai_n42, provider class and target. Review the safeguard card and import once. Open the resulting version in the wizard.",
            "Compare saved fields with the verified document. Record the AI draft (`noor_ai_n42`) separately, leave it unrouted and return to the Sandbox maker profile. Never count the custom connector's payment as proof of the AI draft (`noor_ai_n42`)."
          ],
          "expectedOutcome": "The AI draft (`noor_ai_n42`) is saved as `DRAFT` on the authorized test plane; the custom manual connector and seeded baseline are untouched.",
          "id": "act07-s04-c6"
        }
      ],
      "apis": [
        "GET /v1/admin/gateways/ai-transcript",
        "POST /v1/admin/gateways/spec-verify",
        "POST /v1/admin/gateways/spec-import"
      ],
      "workers": [],
      "transcripts": [
        "gateway-ai-otp_pull",
        "gateway-ai-redirect"
      ],
      "safeguardCards": [
        "sg-ai-import-draft"
      ],
      "dataActionIds": [],
      "rustParity": {
        "status": "EXACT",
        "note": "Transcript, offline verifier and transactional spec importer are implemented in `core-rs`/`pg-spec-importer`; Live emulator eligibility is enforced by `pg-provider-policy` and testing-server attestation."
      }
    },
    {
      "id": "act07-s05",
      "actId": "act-07",
      "sceneTitle": "Scene 7.5 · Issuing a Fake Rails Key, Locking Write-Only Credentials & Reviewing the Customer Rail",
      "title": "Issue a Fresh Fake Rails API Key, Bind Write-Only Vault Credentials & Polish the Customer Rail",
      "portal": "admin-front",
      "routePath": "/sandbox/mirror/credential-sets",
      "persona": "Youssef El-Kikly (Gateway Admin — Integration Maker)",
      "requiredAuthorities": [
        "gateway:read",
        "gateway:write",
        "sandbox:read",
        "sandbox:write"
      ],
      "estimatedMinutes": 22,
      "narrative": "A bank will not honor requests without a valid API key, and shoppers need clear bilingual checkout instructions. Nadia issues a fresh one-time Sandbox API key in Fake Rails for Youssef's custom connector (`noor_<suffix>`). Youssef locks it inside a write-only AES-256-GCM Credential Set, proves plaintext can never be read back over the network, practices secret rotation and revocation on a disposable spare set, polishes the customer-facing `noor_otp_<suffix>` rail instructions in English and Arabic, and confirms checkout still refuses to show the rail until a version is formally approved.",
      "beforeYouStart": [
        "Use the custom connector's gateway, not the AI draft (`noor_ai_n42`) or the seeded `edfali` gateway. Return to the Sandbox mirror.",
        "Have the Fake Rails operator issue fresh Sandbox credentials only; reserve a second disposable set for rotation practice."
      ],
      "glossary": [
        {
          "term": "Credential set",
          "meaning": "Named write-only secrets scoped to a gateway and environment."
        },
        {
          "term": "Rail",
          "meaning": "The payment option, fields and instructions shown to a payer."
        }
      ],
      "learning": {
        "whyItExists": "Credential verification exercises the configured check or probe. Only a successful payment proves the full connector. Changing a credential invalidates earlier verification evidence.",
        "underTheHood": "Credential sets are scoped to an environment (the current execution plane), gateway and owner. `POST /v1/admin/credential-sets/:id/verify` resolves the pinned version, else the gateway active version, else the newest LIVE version; until the custom connector (`noor_n42`) has an active version, UI verification fails with `CREDENTIAL_VERIFICATION_FAILED` because no configuration version exists to verify against. That is expected before activation.",
        "keyInvariants": [
          "Never rotate or revoke the shared seeded credentials. Secrets are shown once at issue/rotation and never returned by read APIs.",
          "Do not put the full secret into UAT notes; identify entries by key name only.",
          "If Fake Rails Issue credential is unavailable, ask the operator; never reuse the seeded edfali key."
        ],
        "guideRefs": [
          "book-3-chapter-3.1",
          "book-12-chapter-12.2"
        ],
        "academyRefs": [
          "GATEWAY_ADMIN",
          "SECURITY_ADMIN"
        ],
        "watchOutFor": [
          "If credential Verify fails before activation with \"no configuration version\", do not retry blindly; continue to Scene 7.6 activation first."
        ]
      },
      "checks": [
        {
          "kind": "UI_BUTTON",
          "label": "Issue a fresh one-time Sandbox API key in Fake Rails",
          "detail": "Mint a dedicated Edfali API key in Fake Rails (`Merchants & credentials`) instead of reusing the shared seeded key.",
          "howTo": [
            "In {{fakeRailsFront}} open Merchants & credentials and click Issue credential. Choose provider Edfali, optional label noor-n42-main, scheme API_KEY and a short expiry such as 86400 seconds if available.",
            "In the one-time issued dialog copy the **Bearer token** field (the `<keyId>.<secret>` value). You will store that value as the custom connector's `api_key` credential entry because the provider accepts it in X-API-KEY. Do not copy it into notes; close the dialog when done."
          ],
          "expectedOutcome": "A one-time API key pair exists for provider Edfali and is not the seeded credential.",
          "id": "act07-s05-c1"
        },
        {
          "kind": "DIALOG",
          "label": "Create the custom connector's Sandbox Credential Set",
          "detail": "Bind the fresh Fake Rails token to `noor_<suffix>` under key `api_key` in the Sandbox Mirror.",
          "howTo": [
            "Open {{adminFront}}/sandbox/mirror/credential-sets and click New credential set. Select noor_n42, confirm environment Sandbox, owner PLATFORM, settlement target PLATFORM_CLEARING and provider class Emulated · Fake Rails. Set label Noor M n42 and an expiry aligned with issuance.",
            "In Credential entries enter key api_key, type HEADER, secret value = the one-time Bearer token. Tick the checklist and click Create credential set. Refresh and record the set ID suffix."
          ],
          "expectedOutcome": "The new set belongs to `noor_n42` in Sandbox and is not yet verified.",
          "id": "act07-s05-c2"
        },
        {
          "kind": "INVARIANT",
          "label": "Prove write-only vault storage on the read API",
          "detail": "Inspect the detail screen and Network GET response to verify the stored secret is never returned in plaintext.",
          "howTo": [
            "Open the new credential set detail. Confirm the entry shows key api_key and secret/write-only status, with status not VERIFIED yet.",
            "In DevTools Network inspect only the detail GET response for a plaintext key. Never save a HAR or network archive. If the value is exposed, stop and notify the owner without copying the secret."
          ],
          "expectedOutcome": "Metadata is readable but no stored secret is recoverable from the detail response.",
          "id": "act07-s05-c3"
        },
        {
          "kind": "DIALOG",
          "label": "Practice secret rotation and revocation on a disposable spare set",
          "detail": "Create a second spare set, rotate its secret, then revoke it — leaving the main set and seeded Edfali set untouched.",
          "howTo": [
            "Issue a second credential in Fake Rails, create spare set Noor M n42 spare with key api_key = the second Bearer token. Use Rotate secrets on the spare, supply a third fresh entry issued by Fake Rails, save the checklist, then Revoke the spare with reason \"UAT rotation/revocation practice\".",
            "Refresh: the spare is REVOKED. Both entries stay UNVERIFIED because the custom connector (`noor_n42`) has no active version yet; record this as expected. Never revoke or rotate the main set or the seeded edfali set."
          ],
          "expectedOutcome": "The spare entry is replaced then revoked; the main custom connector credential set remains untouched.",
          "id": "act07-s05-c4"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Review and polish the customer-facing `noor_otp_<suffix>` rail",
          "detail": "Confirm rail type, LYD limits, payer fields, and add clear English and Arabic checkout instructions.",
          "howTo": [
            "Open {{adminFront}}/sandbox/mirror/rails and find noor_otp_n42. Open its detail and confirm OTP_PULL, LYD, active, min 1 and max 5000, and fields customer_mobile (phone) and otp (otp).",
            "Edit the rail to add short English and Arabic instructions (for example Enter the test mobile, then the current emulator code). Tick the rail checklist and save. Do not change the seeded edfali rail."
          ],
          "expectedOutcome": "noor_otp_n42 is distinct from the seeded edfali rail and carries the expected fields and instructions.",
          "id": "act07-s05-c5"
        },
        {
          "kind": "INVARIANT",
          "label": "Confirm checkout does NOT offer the custom rail before approval",
          "detail": "Verify that merely saving a draft gateway and credential set never leaks an unapproved payment method to shoppers.",
          "howTo": [
            "Open {{adminFront}}/sandbox/mirror/routes. Find the single route noor_otp_n42 → noor_n42 and note its priority/limits. Do not edit it yet; Scene 7.6 sets the 50 LYD cap.",
            "Open a fresh or existing Sandbox link for the shop: noor_otp_n42 must not be offered yet because the gateway has no LIVE version and the credential is UNVERIFIED. If it is offered, stop and record a defect without paying."
          ],
          "expectedOutcome": "the custom connector's route exists but checkout cannot select `noor_otp_n42` before activation and credential verification.",
          "id": "act07-s05-c6"
        }
      ],
      "apis": [
        "POST /v1/admin/credential-sets",
        "GET /v1/admin/credential-sets/:id",
        "PUT /v1/admin/credential-sets/:id",
        "POST /v1/admin/credential-sets/:id/verify",
        "POST /v1/admin/credential-sets/:id/revoke",
        "PUT /v1/admin/rails/:id",
        "GET /v1/admin/rails"
      ],
      "workers": [],
      "transcripts": [],
      "safeguardCards": [],
      "dataActionIds": [],
      "rustParity": {
        "status": "EXACT",
        "note": "Credential-set lifecycle, write-only responses, credential verification resolution and rail CRUD are implemented in the Rust/ntex stack."
      }
    },
    {
      "id": "act07-s06",
      "actId": "act-07",
      "sceneTitle": "Scene 7.6 · Cloning for Rollback, Passing All 12 Go-Live Gates, Four-Eyes Approval & Live Credential Verification",
      "title": "Clone v1 -> v2 for Rollback, Satisfy All 12 Go-Live Gates, Approve via Four-Eyes & Verify Live Credentials",
      "portal": "admin-front",
      "routePath": "/sandbox/mirror/approvals",
      "persona": "Youssef El-Kikly (Maker) & Salma Ben-Ali (Security Admin — Independent Checker)",
      "requiredAuthorities": [
        "gateway:read",
        "gateway:write",
        "sandbox:read",
        "sandbox:write"
      ],
      "estimatedMinutes": 32,
      "narrative": "Before Al-Noor Tech can send a single shopper through the brand-new custom connector, the platform demands mathematical readiness and a second pair of eyes. Youssef clones the configured v1 draft to v2 so a named rollback version exists, caps the custom route at 50.0000 LYD, adds a commission profile, CSV statement source, and go-live settings, rehearses the offline simulator and 15-scenario suite until all 12 Go-Live Gates turn green, and submits v2 for approval. Security Admin Salma Ben-Ali reviews and approves the ticket in her separate checker profile — and only once v2 is LIVE does Youssef click Verify on the credential set to prove real live authentication against Fake Rails.",
      "beforeYouStart": [
        "Have the custom connector's configured v1 draft, rail, auto-created route and UNVERIFIED credential set ready from Scenes 18.3–18.5.",
        "Arrange an independent SECURITY_ADMIN in a separate profile (approval checker and go-live platform settings), an authorized finance operator for the commission profile, and an authorized reconciliation writer for the statement source. If any role is unavailable, record the corresponding gate BLOCKED.",
        "Use one reserved testing window; the offline simulator never calls Fake Rails or verifies credentials."
      ],
      "glossary": [
        {
          "term": "Simulator",
          "meaning": "A rehearsal using a built-in mock gateway, not a bank capture."
        },
        {
          "term": "Route",
          "meaning": "The eligible path joining a rail to a gateway under limits, priority and health rules."
        },
        {
          "term": "Go-live gate",
          "meaning": "One of 12 server-enforced conditions checked when a version approval executes."
        }
      ],
      "learning": {
        "whyItExists": "A version approval and an enabled route solve different problems. Probes test reachability; an attempt identifies the actual selected route and version. Approval execution re-runs all 12 go-live gates from the stored evidence.",
        "underTheHood": "The go-live gates require: provider identity/verification state, green 15-scenario suite, amount and reference contracts, crypto profile validity, confirmation channel strength, a named rollback version, routes plus commission profile plus statement parser, evidence level, PCI scope for PAN fields, canary plan, and route alerts/runbooks. A first version v1 cannot name an older same-gateway rollback version, so cloning v1 creates v2 with rollback v1; v2 carries the copied flows, status rules, settings, crypto profiles and channels. The 15-scenario suite is an in-process deterministic mock (`run-suite`); all prerequisites must exist before `run-suite` computes the evidence. Submission itself does not validate gates; approval execution does.",
        "keyInvariants": [
          "The maker cannot check their own request. Never force Healthy or fabricate gate evidence. A failed gate returns HTTP 409 GO_LIVE_GATES_FAILED with failedGateIds.",
          "The wizard Submit button only checks its checklist; it does not block on red gates. Read the gate report and fix before submitting.",
          "Credential verification cannot succeed until v2 is LIVE (active version needed to resolve the gateway version)."
        ],
        "guideRefs": [
          "book-3-chapter-3.1",
          "book-3-chapter-3.2"
        ],
        "academyRefs": [
          "GATEWAY_ADMIN",
          "SECURITY_ADMIN"
        ],
        "watchOutFor": [
          "If any prerequisite role is unavailable, mark the specific gate/check BLOCKED rather than editing policy or forcing evidence.",
          "The dry-run and test suite are offline mock tests; they do not prove provider connectivity. Only the credential check and a real payment do."
        ]
      },
      "checks": [
        {
          "kind": "UI_BUTTON",
          "label": "Clone the configured v1 draft to v2 so a rollback version exists",
          "detail": "Clone v1 to v2 in Sandbox Mirror so Go-Live Gate 7 (`ROLLBACK_VERSION`) names v1 and inherits every v1 mapping.",
          "howTo": [
            "Open Gateway details for noor_n42. In Versions find v1 (DRAFT) and click Clone to draft; confirm. The wizard opens on v2 DRAFT.",
            "Confirm in Step 8 the rollback_version_id field shows v1’s UUID (or inspect version detail via API). Reload Steps 4–7: crypto profile, inquiry channel, rules and settings must be present in v2. Record the v2 UUID; record the first-version rollback friction as a finding."
          ],
          "expectedOutcome": "v2 is a DRAFT clone with rollback_version_id = v1 and all v1 configuration copied.",
          "id": "act07-s06-c1"
        },
        {
          "kind": "DIALOG",
          "label": "Set the 50.0000 LYD route ceiling and create a commission profile",
          "detail": "Cap `noor_otp_<suffix>` at 50.0000 LYD so we can prove limit enforcement, and add a 0-flat lab commission profile.",
          "howTo": [
            "Open Sandbox mirror Routes, edit the auto-created route noor_otp_n42 → noor_n42. Set priority 1, min 0 (or 1), Max amount 50.0000, leave status ACTIVE, complete the checklist and save. Do not change the baseline order's edfali route priority.",
            "Open Finance → Pricing Controls, create a commission profile: code noor-n42, name Noor n42 fee, rail code noor_otp_n42, model FLAT, flat amount 0.0000, fee bearer MERCHANT_ABSORBS, rounding HALF_UP, merchant/application blank. Save. If the finance authority is missing, record gate 8 BLOCKED."
          ],
          "expectedOutcome": "The route permits 25 and not 51 LYD, and a commission profile exists for rail noor_otp_n42.",
          "id": "act07-s06-c2"
        },
        {
          "kind": "DIALOG",
          "label": "Create a CSV statement source and the three `gateway.go_live.*` settings",
          "detail": "Satisfy the statement parser, canary traffic plan, route alert, and runbook go-live gates.",
          "howTo": [
            "As a reconciliation writer open Finance → Reconciliation → Statement Sources → Create statement source: code noor-n42-src, name Noor n42 statements, gateway noor_n42, source type UPLOAD, format CSV, currency LYD, settlement lag 0, then map reference, amount, fee, currency and settlement-date columns so the parser preview is valid. Save. See Scene 10.4 for parser details.",
            "As SECURITY_ADMIN open Platform Settings → New setting and create `gateway.go_live.noor_n42.canary_traffic_plan`, `gateway.go_live.noor_n42.route_alerts` and `gateway.go_live.noor_n42.runbooks` (search by key or use Advanced custom key). Fill their typed fields (for example approvedBy, percent 5, notes; channel ON_CALL, recipient ops@example.ly; runbook URL https://example.invalid/noor-runbook and notes), tick the checklist, enter a change note and Save each. Values must be non-empty JSON objects."
          ],
          "expectedOutcome": "A CSV statement source for noor_n42 and three non-empty gateway.go_live settings exist.",
          "id": "act07-s06-c3"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Run the offline Dry-Run simulator and 15-scenario suite (all 12 gates green)",
          "detail": "Verify the offline trace touches zero Fake Rails rows and confirm all 12 Go-Live Gates pass before submitting.",
          "howTo": [
            "As maker open the v2 wizard Step 8. Complete the dry-run checklist, keep phase INITIATE, amount 25 and phone 0910000001, and click Run offline simulator. Confirm the trace is offline and no new Fake Rails transaction appears.",
            "Complete the suite checklist and click Run. Review scenario results and all 12 Go-Live Gates. If any gate is red, read failedGateIds (for example ROLLBACK_VERSION, ROUTE_LIMITS_AND_PREVIEWS, EVIDENCE_LEVEL, CANARY_TRAFFIC_PLAN, ALERTS_AND_RUNBOOKS) and fix the dependency; rerun. Never force or waive a gate."
          ],
          "expectedOutcome": "The dry run shows a masked offline trace and the suite reports all 15 scenarios with all 12 gates passed.",
          "id": "act07-s06-c4"
        },
        {
          "kind": "DIALOG",
          "label": "Submit v2 for four-eyes approval (`sg-submit-gateway-version`)",
          "detail": "Create a `PENDING_APPROVAL` ticket in Sandbox Approvals and confirm submission alone does not activate v2.",
          "howTo": [
            "On v2 Step 8 select Submit for approval and complete the sg-submit-gateway-version safeguard. Include the run suffix and observed gate summary in the reason.",
            "Open Sandbox Approvals and match the ticket for noor_n42 v2. Record the approval request ID. Confirm submission alone has not activated v2; a second submission for the same version should be avoided."
          ],
          "expectedOutcome": "A pending GATEWAY_VERSION request identifies v2 and the status becomes PENDING_APPROVAL.",
          "id": "act07-s06-c5"
        },
        {
          "kind": "INVARIANT",
          "label": "Prove maker self-approval fails, then approve as independent Security Admin Salma",
          "detail": "Verify maker != checker enforcement and confirm Salma's approval activates v2 atomically.",
          "howTo": [
            "In the maker profile attempt to approve your own request: it must be unavailable or return 409. In the checker profile (SECURITY_ADMIN) open the same Sandbox Approvals ticket and inspect the subject, version, reason and gate evidence. Reject discrepancies for correction.",
            "Approve. If execution returns 409 GO_LIVE_GATES_FAILED, record failedGateIds and fix the prerequisite, then submit a new request. On success reload Gateway details: v2 is LIVE and active, v1 remains DRAFT, gateway status is LIVE, and an audit entry exists. A superseded open request is expired; the partial unique index prevents two open requests for one subject."
          ],
          "expectedOutcome": "The maker cannot approve; a distinct SECURITY_ADMIN approval succeeds only if all 12 gates pass.",
          "id": "act07-s06-c6"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Verify the real Fake Rails credential set and run an active route health probe",
          "detail": "Now that v2 is LIVE, run `CREDENTIAL_CHECK` against Fake Rails and prove unforced healthy route evidence.",
          "howTo": [
            "Open Sandbox mirror Credential Sets, open Noor M n42 and click Verify. With v2 now active, the gateway runs the custom connector's CREDENTIAL_CHECK flow (GET {api}/credential/check) with the stored key. Confirm status VERIFIED and last verified time updated. If 502 CREDENTIAL_VERIFICATION_FAILED, inspect base URL, allowed host, token/header, expiry and provider reachability; never claim verified.",
            "Open Sandbox mirror Routes, open health for noor_otp_n42 → noor_n42, inspect computed/effective state and the Evidence tab, and click Run probe now. Confirm an unforced healthy state or follow the probe failure; do not set a force-healthy override. Reopen the route detail to confirm max 50 and credential set eligibility."
          ],
          "expectedOutcome": "The main credential set becomes VERIFIED and the route shows healthy evidence without a forced override.",
          "id": "act07-s06-c7"
        }
      ],
      "apis": [
        "POST /v1/admin/gateway-versions/:vid/clone",
        "PATCH /v1/admin/routes/:id",
        "POST /v1/admin/commission-profiles",
        "POST /v1/admin/reconciliation/sources",
        "PUT /v1/admin/settings",
        "POST /v1/admin/gateway-versions/:vid/dry-run",
        "POST /v1/admin/gateway-versions/:vid/run-suite",
        "POST /v1/admin/gateway-versions/:vid/submit-approval",
        "POST /v1/admin/approvals/:id/approve",
        "POST /v1/admin/credential-sets/:id/verify",
        "POST /v1/admin/routes/:id/health/probe"
      ],
      "workers": [
        "GatewayHealthWorker"
      ],
      "transcripts": [],
      "safeguardCards": [
        "sg-submit-gateway-version",
        "sg-edit-route",
        "sg-create-statement-source",
        "sg-approve-request"
      ],
      "dataActionIds": [],
      "rustParity": {
        "status": "EXACT",
        "note": "Version cloning, gate evidence, approval execution, credential verification, route health probes and settings verification are implemented in the Rust/ntex stack."
      }
    },
    {
      "id": "act07-s07",
      "actId": "act-07",
      "sceneTitle": "Scene 7.7 · Paying Through the New Custom Connector (Route Cap, Wrong-OTP Retry & One-Use Lock)",
      "title": "Make a Real Sandbox Sale Through the New Custom Connector (`noor_otp_<suffix>`)",
      "portal": "checkout-front",
      "routePath": "/pay/:linkKey",
      "persona": "Tariq Al-Mansouri (Al-Noor Merchant Admin) & Retail Payer",
      "requiredAuthorities": [],
      "estimatedMinutes": 22,
      "narrative": "Moment of truth! Al-Noor founder Tariq Al-Mansouri creates two Sandbox links restricted exclusively to our brand-new `noor_otp_<suffix>` rail (blocking fallback to the pre-seeded Edfali route). First he tests a 51.0000 LYD link to prove the 50.0000 LYD route ceiling blocks over-limit orders; then he issues the real 25.0000 LYD charger link (`Charger-M-<suffix>`), watches the retail payer check English/Arabic guidance, intentionally mistypes one OTP digit to prove retryable error handling without creating a duplicate charge, completes payment with the right 4-digit code, and proves the one-use link cannot be paid twice.",
      "beforeYouStart": [
        "The custom connector (`noor_n42`) must be LIVE as v2, credential set VERIFIED and route health confirmed from Scene 7.6. If the custom connector is blocked, record this scene BLOCKED and use the seeded baseline only as a labelled baseline; do not present the seeded baseline as proof of the custom connector (`noor_n42`).",
        "Repeat Scene 7.2’s Sandbox link form with the same active application and wallet. Confirm noor_otp_n42 is in the link's Allowed rails. Use Copy checkout URL rather than typing a key."
      ],
      "glossary": [
        {
          "term": "Allowed rails",
          "meaning": "A link restriction, not permission to bypass routing."
        },
        {
          "term": "Attempt",
          "meaning": "One payment try with a reference and a pinned connector version."
        }
      ],
      "learning": {
        "whyItExists": "Allowing only the new rail removes fallback to the seeded `edfali` baseline. The attempt’s provider identity and route are stronger evidence than a matching display label.",
        "underTheHood": "The checkout offers routes whose rail is in the application whitelist and link allowedRails, whose gateway has a LIVE active version and a VERIFIED platform credential set, whose route status is ACTIVE and health eligible, and whose amount is within route limits. The attempt pins the gateway version and route selected at initiation.",
        "keyInvariants": [
          "A hidden method, missing credential support or provider rejection is not a successful integration.",
          "Never edit an existing attempt to bypass a limit; create a fresh test link for each negative case.",
          "The Sandbox inspector’s hardcoded wrong-OTP button sends six zeros for six-digit fixtures; for this four-digit OTP provider change one digit yourself."
        ],
        "guideRefs": [
          "book-4-chapter-4.1",
          "book-5-chapter-5.1"
        ],
        "academyRefs": [
          "OPERATOR",
          "GATEWAY_ADMIN"
        ],
        "watchOutFor": [
          "If `noor_otp_n42` is not offered at checkout, return to Scene 7.6 checks (version LIVE, credential VERIFIED, route max 50, provider identity matches, maintenance window)."
        ]
      },
      "checks": [
        {
          "kind": "INVARIANT",
          "label": "Test the 50.0000 LYD route cap with a 51.0000 LYD negative link",
          "detail": "Confirm an over-limit amount (`Charger-N-<suffix>`) cannot pay through the custom route and never falls back to another rail.",
          "howTo": [
            "Create Charger-N-n42 for 51.0000 LYD with only noor_otp_n42 in Allowed rails. Open it as payer if accepted.",
            "Check for rejection or no eligible method. Verify no charge, then cancel the unused link in Sandbox Links. If a different method appears, record the unexpected fallback."
          ],
          "expectedOutcome": "51 LYD cannot start payment through the custom connector (`noor_n42`) and produces no capture.",
          "id": "act07-s07-c1"
        },
        {
          "kind": "LINK",
          "label": "Issue the 25.0000 LYD charger link locked to `noor_otp_<suffix>`",
          "detail": "Create `Charger-M-<suffix>` matching the baseline order so results are directly comparable.",
          "howTo": [
            "Create Charger-M-n42 for 25.0000 LYD, merchant absorbs, one use, only noor_otp_n42. Reopen and check saved restrictions.",
            "Copy the checkout URL privately to the payer. Check the Sandbox notice, amount and Noor label. If absent inspect route health, credential set status, app whitelist and gateway active version, not the Live plane."
          ],
          "expectedOutcome": "The custom connector order (`Charger-M-n42`) has its own `sbx_` link and exactly one permitted rail.",
          "id": "act07-s07-c2"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Verify bilingual checkout guidance and phone-number validation",
          "detail": "Check English/Arabic copy, Sandbox notice, and confirm an incomplete mobile number is rejected before debiting.",
          "howTo": [
            "Open Help and compare English and Arabic guidance, test-mode notice and provider identity. Select Noor practice OTP.",
            "Try an incomplete test mobile (for example 0912), then correct it to the funded nine-digit test number (09 plus eight digits). Check that the invalid input created no paid transaction."
          ],
          "expectedOutcome": "Instructions and amount agree; invalid mobile input cannot initiate a valid debit.",
          "id": "act07-s07-c3"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Initiate payment once and match the pending OTP challenge",
          "detail": "Submit the funded test mobile once and verify the waiting attempt in Merchant Payments, Sandbox Inspector, and Fake Rails.",
          "howTo": [
            "Submit the funded test mobile once. Wait for the four-digit code challenge. In Merchant Sandbox Payments find `Charger-M-n42` by time and title or link.",
            "Open the Sandbox inspector Live OTP tab to match the challenge and the pending provider transaction in Fake Rails Transactions. If the attempt fails before confirmation, read the error and provider wire summary; do not click Pay again."
          ],
          "expectedOutcome": "A waiting attempt is distinguishable from a paid receipt.",
          "id": "act07-s07-c4"
        },
        {
          "kind": "INVARIANT",
          "label": "Mistype one OTP digit and prove retryable recovery",
          "detail": "Submit one wrong 4-digit code and verify the attempt stays `AWAITING_CUSTOMER` with remaining retries and zero capture.",
          "howTo": [
            "From the inspector read the current code. In the checkout OTP field enter the same four digits with exactly one digit changed and submit once.",
            "Read the error, remaining attempts and cooldown (the seeded contract allows 3 attempts). Confirm the same order is still AWAITING_CUSTOMER and no success credit exists. Do not exhaust the challenge."
          ],
          "expectedOutcome": "A wrong four-digit code is retryable while attempts remain; no capture is posted.",
          "id": "act07-s07-c5"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Complete payment with the valid OTP and prove one-use lock on reload",
          "detail": "Enter the real 4-digit code once, verify the receipt survives reload, and confirm revisiting the link cannot start a second charge.",
          "howTo": [
            "Enter the correct current code once, wait for the receipt and note masked reference suffixes. If expired use the supported resend after the 60-second cooldown.",
            "Reload, then reopen the same link in a clean tab. Check merchant attempts and provider captures for duplicates. Never repeat confirmation on an uncertain result."
          ],
          "expectedOutcome": "One success and one capture survive a reload; a second payment cannot start.",
          "id": "act07-s07-c6"
        }
      ],
      "apis": [
        "POST /v1/merchant/sandbox/links",
        "POST /v1/pay/:linkKey/initiate",
        "POST /v1/pay/:linkKey/logs/:attemptId/confirm",
        "GET /v1/pay/:linkKey/logs/:attemptId/sandbox-inspector"
      ],
      "workers": [],
      "transcripts": [],
      "safeguardCards": [],
      "dataActionIds": [],
      "rustParity": {
        "status": "EXACT",
        "note": "Checkout initiation/confirmation, Sandbox inspector, OTP retry state machine and link slot constraints are implemented in the Rust/ntex stack."
      }
    },
    {
      "id": "act07-s08",
      "actId": "act-07",
      "sceneTitle": "Scene 7.8 · Investigating the Sale Across Merchant, Admin, Fake Rails & the Double-Entry Ledger",
      "title": "Investigate the Custom-Connector Sale From Every Side — Merchant, Admin, Bank & Books",
      "portal": "admin-front",
      "routePath": "/sandbox/mirror/transactions",
      "persona": "Youssef El-Kikly (Gateway Admin) & Huda Al-Fitouri (Finance Director)",
      "requiredAuthorities": [
        "sandbox:read"
      ],
      "estimatedMinutes": 18,
      "narrative": "Tariq wants to be 100% certain that the 25.0000 LYD payment genuinely ran through Youssef's new custom connector — not the pre-seeded Edfali route — and wants every dirham of fees and balances explained. Together with Finance Director Huda Al-Fitouri, Youssef traces the exact same payment across four independent sources of truth: Merchant Sandbox Payments, Admin Sandbox Mirror Transactions & wire logs, Fake Rails Transactions, and the Sandbox Double-Entry Journal.",
      "beforeYouStart": [
        "Use the custom connector's receipt and time window. If the custom connector is blocked, label any baseline investigation as baseline only.",
        "Arrange an authorized finance reader for Sandbox journal and wallet details."
      ],
      "glossary": [
        {
          "term": "Gross",
          "meaning": "The amount before deductions."
        },
        {
          "term": "Net",
          "meaning": "The merchant’s share after the applicable fees, not necessarily the payer’s total."
        }
      ],
      "learning": {
        "whyItExists": "The provider and gateway may use different references and status words. Match them through the attempt and compare money in the same currency.",
        "underTheHood": "Transactions join store internal attempt fields, gateway provider identity, pinned version and route. Journal entries record double-entry postings; wallet statements show per-wallet lines. A receipt alone cannot prove settlement or the selected gateway.",
        "keyInvariants": [
          "A receipt alone cannot prove settlement or the selected gateway.",
          "Never copy raw provider responses or unmasked phone numbers into UAT notes.",
          "A zero-fee commission profile means the example 1 LYD deduction does not apply; use the displayed fee."
        ],
        "guideRefs": [
          "book-4-chapter-4.2",
          "book-7-chapter-7.1"
        ],
        "academyRefs": [
          "OPERATOR",
          "GATEWAY_ADMIN"
        ],
        "watchOutFor": [
          "If the custom connector lacks finance journal entries or provider identity fields, record what is missing rather than attributing the custom connector's sale to the seeded gateway."
        ]
      },
      "checks": [
        {
          "kind": "ROUTE",
          "label": "Inspect the payment record from Al-Noor's Merchant Portal",
          "detail": "Start with what merchant support sees: payment timeline, gross/fee/net amounts, and link attempt history.",
          "howTo": [
            "Open {{merchantFront}}/portal/sandbox/payments. Narrow by time, open `Charger-M-n42` and inspect its timeline, amount, fees and final status.",
            "Return to Links → `Charger-M-n42` → attempts. Match the payment reference. Keep only suffixes in the run card."
          ],
          "expectedOutcome": "The payment belongs to the expected link, application and merchant.",
          "id": "act07-s08-c1"
        },
        {
          "kind": "ROUTE",
          "label": "Prove routing in Admin Sandbox Mirror Transactions",
          "detail": "Confirm the attempt pinned our custom `noor_<suffix>` v2 gateway and `noor_otp_<suffix>` route — not the seeded baseline.",
          "howTo": [
            "In Admin Sandbox mirror Transactions locate the same reference and inspect the attempt detail and available diagnostics.",
            "Compare route, provider source/environment, gateway version and credential metadata with the handoff. Ask the owner for redacted evidence if fields are restricted."
          ],
          "expectedOutcome": "Admin evidence identifies the custom connector's rail, gateway and approved version, not the seeded baseline (`edfali`) or the AI draft (`noor_ai_n42`).",
          "id": "act07-s08-c2"
        },
        {
          "kind": "API",
          "label": "Audit the step-by-step HTTP exchange and secret masking",
          "detail": "Follow verify, OTP challenge, wrong-code retry, and confirm timestamps — verifying zero secrets leaked in wire logs.",
          "howTo": [
            "Review available step and wire summaries for verify, challenge, wrong code and confirmation. Compare times, response classification and reference continuity.",
            "Distinguish transport failure from provider decline and mapping error. Check masking; report any exposure by field name only."
          ],
          "expectedOutcome": "The order of requests and status translations matches the contract without secret exposure.",
          "id": "act07-s08-c3"
        },
        {
          "kind": "ROUTE",
          "label": "Match the independent bank capture in Fake Rails Transactions",
          "detail": "Verify one bank-side capture matches our attempt's provider reference, currency, and charged total.",
          "howTo": [
            "Open {{fakeRailsFront}}/transactions. Match the Sandbox provider reference and inspect state changes and payer movements.",
            "Compare the debit with the receipt. Separate temporary holds from captures and compare timestamps in the same time zone."
          ],
          "expectedOutcome": "One capture matches the attempt’s provider reference, currency and charged total.",
          "id": "act07-s08-c4"
        },
        {
          "kind": "INVARIANT",
          "label": "Verify fee arithmetic and Al-Noor's Sandbox wallet delta",
          "detail": "Calculate gross minus merchant-borne fee first, then prove the Sandbox wallet statement moved by that exact amount.",
          "howTo": [
            "Read actual fees and commission profile applied. For example, if a 1 LYD merchant fee were configured on 25, net would be 24; with the 0-flat lab profile, net should equal 25. Use the displayed fee, not the example.",
            "Check the Sandbox wallet statement for the matching movement. Exclude other orders and compare the before/after delta with all intervening rows."
          ],
          "expectedOutcome": "Merchant credit matches the gross amount less merchant-borne deductions.",
          "id": "act07-s08-c5"
        },
        {
          "kind": "INVARIANT",
          "label": "Balance the double-entry journal and confirm Live isolation",
          "detail": "As Finance reader, verify debits equal credits per currency in Sandbox Journal Entries and confirm the reference does not exist in Live.",
          "howTo": [
            "As finance reader open {{adminFront}}/sandbox/mirror/finance/journal-entries. Match the payment reference or related entry ID.",
            "Sum each side separately in LYD. For direct settlement inspect the applicable fee-only or no-wallet treatment instead if the attempt was settled directly. Ask the owner to confirm the test payment reference is absent from Live."
          ],
          "expectedOutcome": "Debits and credits balance per currency and the same sale is not posted twice.",
          "id": "act07-s08-c6"
        }
      ],
      "apis": [
        "GET /v1/merchant/sandbox/payments",
        "GET /v1/merchant/sandbox/studio/payments",
        "GET /v1/admin/sandbox/fake-rails/transactions",
        "GET /v1/admin/sandbox/mirror/finance/journal-entries"
      ],
      "workers": [
        "OutboxRelayWorker"
      ],
      "transcripts": [],
      "safeguardCards": [],
      "dataActionIds": [],
      "rustParity": {
        "status": "EXACT",
        "note": "Attempt details, wire logs, provider references, double-entry journal and Sandbox finance reads are implemented in the Rust/ntex stack."
      }
    },
    {
      "id": "act07-s09",
      "actId": "act-07",
      "sceneTitle": "Scene 7.9 · Breaking a Fresh Order with Fake Rails Chaos & Proving Safe Recovery",
      "title": "Inject Fake Rails Faults on Fresh Orders, Prove Recovery, Replay a Webhook & Test Async LYPay",
      "portal": "fake-rails-front",
      "routePath": "/scenarios",
      "persona": "Nadia Al-Werfalli (Operations Lead — Fake Rails Operator)",
      "requiredAuthorities": [],
      "estimatedMinutes": 22,
      "narrative": "A happy-path sale only proves half an integration. Now Operations Lead Nadia Al-Werfalli rehearses real-world failure modes on fresh single-use links while Tariq watches Al-Noor's shop: paying with an unfunded/frozen customer, injecting a 100% Fake Rails outage window (then restoring immediately), verifying uncertain attempts never double-debit, proving a healthy follow-up order recovers cleanly, replaying a signed webhook to confirm idempotent deduplication, and exercising an asynchronous push/QR family (`lypay`) so the tester experiences more than OTP-pull.",
      "beforeYouStart": [
        "Reserve exclusive use of the selected emulator scenario. Save its original non-secret settings and agree who will restore them even if a check fails.",
        "Use the custom connector (`noor_otp_n42`) if working; otherwise use the seeded baseline clearly marked as baseline. Prepare fresh 25.0000 LYD links N1–N4 with the tested rail and funded test customer."
      ],
      "glossary": [
        {
          "term": "Chaos",
          "meaning": "Controlled failures injected by the emulator."
        },
        {
          "term": "Webhook",
          "meaning": "A provider notification sent to a configured receiver, separate from the browser response."
        }
      ],
      "learning": {
        "whyItExists": "Timeouts can leave a provider decision unknown. Recovery depends on inquiry or verified notifications, not a second debit. Scenario weights apply to the emulated provider you call (Edfali for both seeded B and the manual M contract).",
        "underTheHood": "Scenarios store per-provider failure percentage (`overallFailureChancePercent`), phase/failure weights, latency and webhook behavior. The engine's VERIFY flow and PollWorker/ExpirySweeper recover pending/unknown attempts; duplicate provider callbacks are deduplicated by the inbox.",
        "keyInvariants": [
          "Never inject faults on a shared or Live target. Restore settings before leaving, including on failure.",
          "The scenario reset button resets every rail in the plane; do not use it on a shared test server without operator approval.",
          "Never force an attempt to SUCCEEDED in the database to \"make the demo work\"."
        ],
        "guideRefs": [
          "book-5-chapter-5.1",
          "book-7-chapter-7.2"
        ],
        "academyRefs": [
          "GATEWAY_ADMIN",
          "OPERATOR"
        ],
        "watchOutFor": [
          "If another tester is using the same provider, pause and schedule a window; scenario changes are visible across merchants."
        ]
      },
      "checks": [
        {
          "kind": "INVARIANT",
          "label": "Pay a fresh link with an unfunded or frozen customer (bank refusal)",
          "detail": "Separate a clean bank decline from a technical outage and confirm zero capture.",
          "howTo": [
            "Pay N1 with the designated low-balance or frozen fixture. Verify its available amount is below the charge or the account is frozen; the Sandbox inspector accounts tab can show and freeze fixtures for this attempt.",
            "Compare checkout guidance, merchant state and provider reason. Check there is no lasting debit."
          ],
          "expectedOutcome": "No success credit or captured payment for the refused order.",
          "id": "act07-s09-c1"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Inject a 100% Fake Rails failure window on a fresh order, then restore",
          "detail": "Trigger controlled provider failure on `N2`, immediately restore original scenario settings, and inspect diagnostics.",
          "howTo": [
            "In {{fakeRailsFront}}/scenarios select the emulated provider your order calls (Edfali), confirm its scope, set Overall failure chance to 100 for this window and Save. Do not alter other faults.",
            "Start N2 once. Immediately restore the original settings even if the browser errors. Compare provider diagnostics and Admin attempt evidence."
          ],
          "expectedOutcome": "N2 shows the configured failure rather than an unexplained success.",
          "id": "act07-s09-c2"
        },
        {
          "kind": "INVARIANT",
          "label": "Verify uncertain outcomes never silently double-debit",
          "detail": "Compare the failed/pending attempt against Fake Rails Transactions and confirm uncertainty is never fabricated into success.",
          "howTo": [
            "Compare N2’s reference with Fake Rails Transactions. If no request arrived, identify where it stopped. If pending, follow the configured inquiry or callback.",
            "Refresh the same attempt after the investigation interval. Escalate unresolved states with masked references and time. Never force a successful status."
          ],
          "expectedOutcome": "A known decline or a pending investigation is documented; uncertainty is never counted as success.",
          "id": "act07-s09-c3"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Prove full recovery on a fresh healthy order (`N3`)",
          "detail": "Confirm Fake Rails scenarios are restored, route health is normal, and a fresh healthy order completes once.",
          "howTo": [
            "Reload Scenarios, confirm original settings and check route health. Wait for normal recovery if the breaker opened.",
            "Use the healthy payer on N3. Match one new capture and verify N2 did not silently settle twice."
          ],
          "expectedOutcome": "N3 completes once under normal conditions.",
          "id": "act07-s09-c4"
        },
        {
          "kind": "INVARIANT",
          "label": "Replay a signed provider webhook and prove zero duplicate postings",
          "detail": "Replay a webhook delivery on a webhook-enabled seeded rail and confirm payment and ledger counts stay unchanged.",
          "howTo": [
            "Our custom connector (`noor_n42`) uses an INQUIRY_POLL channel, so a webhook replay needs a fresh payment on a seeded webhook-enabled provider rail (for example the baseline Edfali setup in Scene 3.3/Scene 8.3). Open Fake Rails Webhooks and find the delivery for your fresh payment.",
            "Use the authorized Replay action once. Compare delivery attempts and payment and journal counts before and after. Mark BLOCKED if no delivery is configured for your plan."
          ],
          "expectedOutcome": "Replaying the same provider event creates no extra capture or journal posting.",
          "id": "act07-s09-c5"
        },
        {
          "kind": "INVARIANT",
          "label": "Test an asynchronous push/QR payment family (`lypay`)",
          "detail": "Run a 25.0000 LYD Sandbox link on CBL LYPay and approve/reject asynchronously via the Sandbox Inspector Simulator.",
          "howTo": [
            "Create a fresh Sandbox link with Allowed rails set to lypay (CBL LYPay, QR_DISPLAY/PUSH_APPROVAL) for 25.0000 LYD. Start the payment and read the QR/approval prompt.",
            "In the Sandbox inspector Live OTP & Simulator tab click Approve push / scan QR (or for a second order Reject on customer phone), wait for the merchant result and match the Fake Rails transaction state. Record the provider family separately."
          ],
          "expectedOutcome": "The method follows its documented action and only verified evidence can finish it.",
          "id": "act07-s09-c6"
        }
      ],
      "apis": [
        "POST /v1/merchant/sandbox/links",
        "POST /v1/admin/sandbox/fake-rails/scenarios/:railCode",
        "POST /v1/pay/:linkKey/logs/:attemptId/sandbox-simulate",
        "POST /v1/portal-api/webhooks/:id/replay"
      ],
      "workers": [
        "ExpirySweeperWorker",
        "PollWorker",
        "InboundInboxWorker",
        "WebhookDispatcher"
      ],
      "transcripts": [],
      "safeguardCards": [],
      "dataActionIds": [],
      "rustParity": {
        "status": "EXACT",
        "note": "Chaos scenario storage, provider fault injection, inquiry recovery, webhook replay and Sandbox push/QR simulation are implemented in the Rust/ntex stack."
      }
    },
    {
      "id": "act07-s10",
      "actId": "act-07",
      "sceneTitle": "Scene 7.10 · Refunding the Charger, Reconciling Clearing Statements & Closing the Lab",
      "title": "Refund 5 LYD, Refuse an Over-Refund, Reconcile Fake Rails Statements & Close the Integration Lab",
      "portal": "merchant-front",
      "routePath": "/portal/sandbox/payments",
      "persona": "Tariq Al-Mansouri (Al-Noor Merchant Admin) & Huda Al-Fitouri (Finance Director)",
      "requiredAuthorities": [],
      "estimatedMinutes": 22,
      "narrative": "The customer brings the charger back for a partial refund. Before signing off the integration lab, Tariq issues a 5.0000 LYD partial refund on the 25.0000 LYD capture and proves the platform refuses a 21.0000 LYD over-refund; Nadia and Huda inspect the Fake Rails bank statement, generate clearing statements, and run reconciliation import; and the team tidies up disposable links, routes, and credentials while summarizing a clear release verdict for every tested path.",
      "beforeYouStart": [
        "Use a captured refundable Sandbox sale with no previous refund or dispute: the custom connector sale if it completed, otherwise a fresh baseline B payment clearly marked B. Record starting totals and check the provider’s refund capabilities.",
        "Arrange an authorized operator with sandbox:secrets for Fake Rails clearing/statements and a finance reader. Use an isolated statement period; never settle a shared pool without approval."
      ],
      "glossary": [
        {
          "term": "Refund",
          "meaning": "A return against an existing capture, not a new sale."
        },
        {
          "term": "Reconciliation",
          "meaning": "Matching the provider’s statement to internal payment and accounting records."
        }
      ],
      "learning": {
        "whyItExists": "A provider refund, its local adjustment and a statement match are separate observations. A generated statement alone does not establish settlement.",
        "underTheHood": "Merchant Sandbox refunds call `POST /api/v1/merchant/sandbox/payments/:id/refund` with `amountLyd` and a reason. The durable refund operation caps cumulative refunds at the captured amount, dispatches the pinned gateway version REFUND flow when present, and records an adjustment and ledger entry. Fake Rails clearing statements can be imported through the merchant Sandbox Accounts action; the Admin Fake Rails Clearing tab generates and settles pools with sandbox:secrets.",
        "keyInvariants": [
          "Cumulative refunds cannot exceed capture. Never edit history to make totals agree.",
          "If the refund stays pending, do not submit a second refund; inspect the durable operation and provider transaction first.",
          "If the custom connector uses a custom provider path, its clearing statement may not appear in a built-in provider pool; record BLOCKED and use a fresh baseline Edfali payment for the clearing exercise."
        ],
        "guideRefs": [
          "book-4-chapter-4.2",
          "book-7-chapter-7.1"
        ],
        "academyRefs": [
          "OPERATOR",
          "GATEWAY_ADMIN"
        ],
        "watchOutFor": [
          "For a partial refund the rail capability partial_refund must be present; the wizard-created rail defaults to refund and partial_refund, but verify the rail detail if the server refuses."
        ]
      },
      "checks": [
        {
          "kind": "DIALOG",
          "label": "Issue a 5.0000 LYD partial refund against the 25.0000 LYD capture",
          "detail": "Refund 5.0000 LYD from Merchant Sandbox Payments and verify 20.0000 LYD remains refundable across payment, provider, and wallet.",
          "howTo": [
            "Open the Sandbox payment detail in {{merchantFront}}/portal/sandbox/payments and choose Refund. Enter 5.0000 and the test reason Charger returned partial refund. Confirm once.",
            "Refresh the payment, provider refund record and wallet. Compare the actual fee reversal separately. If pending, investigate before another action."
          ],
          "expectedOutcome": "A 5.0000 LYD refund against an untouched 25.0000 LYD capture leaves 20.0000 LYD of principal.",
          "id": "act07-s10-c1"
        },
        {
          "kind": "INVARIANT",
          "label": "Prove the gateway refuses an over-refund (21.0000 > 20.0000 LYD)",
          "detail": "Attempt to refund more than the remaining balance and verify zero extra provider refund or ledger posting.",
          "howTo": [
            "With the refundable balance now 20.0000 LYD, try 21.0000 through the form. Note whether the UI blocks it or the server rejects it.",
            "Reopen the payment and compare cumulative refunds, provider events and wallet movements. Do not confuse a disabled button with server-side proof; try once via the API/curl only if the UI is disabled, using the same session."
          ],
          "expectedOutcome": "No extra provider refund or ledger movement occurs.",
          "id": "act07-s10-c2"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Inspect the Fake Rails provider settlement statement",
          "detail": "Open Fake Rails Statements for the period and match capture, fees, and refund rows against our payment references.",
          "howTo": [
            "In {{fakeRailsFront}}/statements select the Sandbox provider and time window for the provider account that handled the order. Inspect or generate the permitted statement for the isolated pool.",
            "Match provider references, gross, fees and refund rows or net adjustments according to the contract. Check cut-off and inclusion rules before reporting a missing row."
          ],
          "expectedOutcome": "The correct period and provider account for the capture and refund or identify a timing difference.",
          "id": "act07-s10-c3"
        },
        {
          "kind": "INVARIANT",
          "label": "Generate clearing statements and run Merchant Sandbox reconciliation import",
          "detail": "Run Fake Rails Clearing generation and Merchant `Import Fake Rails settlement`, then inspect Admin Reconciliation runs and exceptions.",
          "howTo": [
            "As the authorized operator open Admin Sandbox Fake Rails → Clearing (requires sandbox:secrets): select the gateway/provider, generate a settlement statement for the window and inspect the generated rows and clearing pools. Settle pools only in isolation with approval.",
            "Then in Merchant Sandbox Accounts click Import Fake Rails settlement (POST /api/v1/merchant/sandbox/reconciliation/import-fake-rails) and read the matched/mismatch result. Inspect Admin Reconciliation for the run and exceptions. If the custom connector has no clearing row/pool, record BLOCKED and repeat on a fresh baseline B payment; never mark the custom connector settled without evidence."
          ],
          "expectedOutcome": "The expected principal is explained and unmatched items have an owner.",
          "id": "act07-s10-c4"
        },
        {
          "kind": "UI_BUTTON",
          "label": "Tidy up disposable lab links, routes, and credentials cleanly",
          "detail": "Cancel unused links, pause/retire disposable custom routes/credentials, and confirm zero leftover chaos or global resets.",
          "howTo": [
            "Cancel unused test links. Ask the maker to pause or remove only the new route after all pending operations resolve, retire disposable credentials after pending operations complete and leave the AI draft (`noor_ai_n42`) unrouted. Restore the main and spare credential sets only as agreed (revoke disposable sets, never the seeded set).",
            "Confirm original scenarios are restored, seeded route health matches its baseline and the baseline order's history is unchanged. Sign out of each profile. Never run a global reset."
          ],
          "expectedOutcome": "No unused link, test route or injected fault remains active from this run.",
          "id": "act07-s10-c5"
        },
        {
          "kind": "INVARIANT",
          "label": "Write the integration lab verdict and UI-gap defect summary",
          "detail": "Summarize Baseline, Custom Manual, AI Draft, and Fault results — separating tested Sandbox behavior from commercial live certification.",
          "howTo": [
            "In UAT notes summarize B, M, A and each N case with plane, contract version, time, masked reference, expected versus observed totals and evidence source. List the UI gaps found (Flow Builder mapping, Status Rules predicate/reference format, poll policy, first-version rollback).",
            "File defects against the first divergent step. Report each untested provider separately; repeat this card per family with its own contract. A seeded pass cannot certify the custom manual connector, AI activation or any real bank; genuine commercial integration still needs official-provider sandbox/live credentials and certification."
          ],
          "expectedOutcome": "The report distinguishes tested behavior from rehearsal, missing access and commercial certification.",
          "id": "act07-s10-c6"
        }
      ],
      "apis": [
        "POST /v1/merchant/sandbox/payments/:id/refund",
        "POST /v1/merchant/sandbox/reconciliation/import-fake-rails",
        "GET /v1/admin/sandbox/fake-rails/clearing/pools",
        "POST /v1/admin/sandbox/fake-rails/clearing/generate-statement"
      ],
      "workers": [
        "BackgroundJobWorker",
        "StatementScheduleWorker"
      ],
      "transcripts": [],
      "safeguardCards": [],
      "dataActionIds": [],
      "rustParity": {
        "status": "EXACT",
        "note": "Sandbox refunds, durable refund operations, provider refund dispatch, clearing statement import and reconciliation follow-ups are implemented in the Rust/ntex stack."
      }
    }
  ]
};
