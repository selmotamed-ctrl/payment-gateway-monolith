import type { StoryAct } from "./types.ts";

// Acts 8-11: Opening Day & 9 Collection Modes, Peak-Hour Chaos & 17 Operator Cases, Finance & Double-Entry Ledger, and Post-Payment Money Movement.
export const ACTS_08_11: StoryAct[] = [
  {
    "id": "act-08",
    "number": 8,
    "title": "Opening Day at Scale — All 9 Collection Modes, 5 Checkout Renderers, Live POS SSE & Sandbox Inspector",
    "subtitle": "Create payment links and real-time POS displays, prove zero-trust checkout guards reject tampered amounts and card numbers, pay across all 9 Libyan collection modes, and stress-test the Sandbox Checkout Inspector",
    "chapterTag": "Act 8 · Opening Day & 9 Collection Modes",
    "storyPrologue": "Having proven a full end-to-end provider integration on a single charger order in Act 7, Opening Day arrives at Al-Noor Tech across all of Libya. At the Tripoli showroom, Tariq's cashier pairs a customer-facing POS display over a live Server-Sent Events (SSE) stream while online shoppers open hosted payment links across the country. Every customer prefers a different payment method — Sadad, Edfali, Tlync, MyPay, Moamalat, MPGS, OnePay, MobiCash, LyPay, NeomPay, Yussor, and Sahara — letting Rami and the team verify all 5 checkout screen renderers, zero-trust security guards, Arabic digit normalization, and the Sandbox Checkout Inspector.",
    "storyEpilogue": "Dinars are flowing cleanly across all 9 collection modes without a single client-supplied price or raw card number ever being trusted by the gateway. The Sandbox Checkout Inspector verified insufficient funds, daily limits, frozen accounts, `+0.0500 LYD` amount mismatches, and duplicate/tampered webhooks while the Live Plane Fence rejected every inspector call against live `pl_*` links with `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`. Next, Act 9 tests what happens when a Libyan bank switch drops connections at peak afternoon traffic.",
    "personas": [
      "Tariq Al-Mansouri (Merchant Admin & Cashier — Al-Noor Tech LLC)",
      "Retail Payer (Checkout Portal {{checkoutFront}})",
      "Rami Al-Mahdi (Sandbox Integration Engineer — Al-Noor Tech LLC)"
    ],
    "estimatedMinutes": 95,
    "steps": [
      {
        "id": "act08-s01",
        "actId": "act-08",
        "sceneTitle": "Scene 8.1 · Links, QR & Live POS Screens",
        "title": "Payment Links, QR Generation & Real-Time POS SSE Screens",
        "narrative": "Al-Noor Tech creates both Live (`pl_*`) and Sandbox (`sbx_*`) payment links—checking BUG-04's live form field mismatch—generates downloadable QR codes, opens the attempts drawer, sets up an in-store POS terminal, pairs separate Cashier and Customer displays, and verifies real-time payment status streaming over authenticated Server-Sent Events (SSE) with automatic reconnect backoff.",
        "portal": "merchant-front",
        "routePath": "/portal/links",
        "persona": "Merchant Cashier (CASHIER) & Merchant Admin",
        "requiredAuthorities": [
          "MERCHANT_LINK_MANAGE",
          "MERCHANT_POS_MANAGE"
        ],
        "estimatedMinutes": 20,
        "beforeYouStart": [
          "Sign in to Merchant Portal (`{{merchantFront}}`) using your provisioned Merchant account.",
          "Make sure Fake Rails is seeded and running (`{{fakeRailsFront}}`, signed in with your provisioned Fake Rails admin account) so you can pay a POS QR code in check 4.",
          "Open browser DevTools (`F12` → Network tab) to inspect the live payment-link request payload (BUG-04) and the live SSE event stream."
        ],
        "glossary": [
          {
            "term": "Payment Link (`pl_*` vs `sbx_*`)",
            "meaning": "A shareable checkout URL (`/pay/<linkKey>`) with a fixed server-side LYD amount and usage limit (`maxUses`). Live links start with `pl_`; sandbox links start with `sbx_`."
          },
          {
            "term": "Server-Sent Events (SSE)",
            "meaning": "A one-way real-time HTTP stream (`text/event-stream`) from server to browser so a customer-facing POS tablet updates from QR code to Paid immediately without page refreshes."
          },
          {
            "term": "POS Pairing Code",
            "meaning": "A short-lived, single-use code that binds a physical tablet or counter display to either the `CASHIER` role (can enter amounts) or `CUSTOMER` role (view-only QR + receipt)."
          }
        ],
        "learning": {
          "whyItExists": "Payment links and paired counter displays let Libyan shops accept digital payments over WhatsApp, Instagram, and in-store counters with zero custom software.",
          "underTheHood": "PostgreSQL enforces payment-link slot limits (`maxUses`/`useCount`) so a single-use link cannot be double-paid concurrently. POS displays connect over an authenticated SSE stream managed by the edge with per-IP stream caps, a 10-minute stream deadline, and bounded reconnect backoff.",
          "keyInvariants": [
            "Generated QR codes encode only the public `/pay/:linkKey` URL—never internal database UUIDs or client-editable prices.",
            "POS pairing codes are single-use and strictly separate `CASHIER` controls from `CUSTOMER` display screens.",
            "Unauthenticated or invalid-code SSE connections fail closed with HTTP `401`/`403`; active streams recover cleanly after brief network drops."
          ],
          "guideRefs": [
            "book-1-chapter-1.1",
            "book-4-chapter-4.1"
          ],
          "academyRefs": [
            "m2",
            "m5"
          ],
          "watchOutFor": [
            "BUG-04 (active known bug): On LIVE `/portal/links`, the create/edit dialog may send `title`, `maxUses`, and `allowedRails` while the backend expects `useCount`, `redirectUrl`, and `railWhitelist`. Inspect the exact JSON payload in DevTools and record what happens.",
            "Keep one browser window open on the paired Customer screen and a second window on the Cashier screen during check 4."
          ]
        },
        "checks": [
          {
            "id": "act08-s01-c1",
            "kind": "API",
            "label": "Live Payment Links create/edit and BUG-04 field-schema check",
            "detail": "Create a live payment link (`pl_*`) on `/portal/links` while inspecting the Network request payload to check for BUG-04 field mismatches.",
            "howTo": [
              "Open `{{merchantFront}}/portal/links` with DevTools (`F12` → Network tab) open.",
              "Click Create Payment Link, enter Title `Laptop Charger`, Amount `45.000`, Max Uses `1`, select allowed rails, and click Create.",
              "Inspect the `POST /api/v1/merchant/links` request body and response in DevTools: check whether `title`, `maxUses`, or `allowedRails` are rejected or dropped compared to `useCount`, `redirectUrl`, and `railWhitelist`.",
              "Record the exact behavior (created `pl_*` link or BUG-04 schema mismatch details)."
            ],
            "expectedOutcome": "Either the live `pl_*` link creates and displays accurately, or the exact BUG-04 field mismatch (dropped/rejected fields or mismatched columns) is captured clearly in your notes."
          },
          {
            "id": "act08-s01-c2",
            "kind": "DIALOG",
            "label": "Sandbox Links — Create, Copy URL, QR Modal, Attempts Drawer & Cancel",
            "detail": "Exercise the full payment link lifecycle inside `/portal/sandbox/links`, including QR download, attempt inspection, and link cancellation.",
            "howTo": [
              "Open `{{merchantFront}}/portal/sandbox/links` and click Create Link for `60.000 LYD` (single-use).",
              "Click Copy URL and confirm it points to `{{checkoutFront}}/pay/sbx_...`.",
              "Click the QR Code button to open the QR modal, verify the QR renders crisply and encodes only `/pay/sbx_...`, and test the Download button.",
              "Open the Attempts Inspector drawer to verify attempt history renders cleanly, then create a second throwaway link and click Cancel—confirming opening that cancelled link in Checkout refuses payment."
            ],
            "expectedOutcome": "QR modal renders cleanly and downloads; Attempts Inspector shows live attempt statuses; cancelled link immediately refuses new checkouts."
          },
          {
            "id": "act08-s01-c3",
            "kind": "UI_BUTTON",
            "label": "Create POS terminal and pair `CASHIER` and `CUSTOMER` screens",
            "detail": "Create an in-store POS terminal and bind both a Cashier screen and a Customer screen using single-use pairing codes.",
            "howTo": [
              "Open `{{merchantFront}}/portal/pos` and click Create Terminal named `Tripoli Showroom Counter 1`.",
              "Generate a `CASHIER` pairing code, open it in Browser Tab A, and confirm Cashier controls appear.",
              "Generate a `CUSTOMER` pairing code, open it in Browser Tab B (`/portal/pos/screen/:code`), and confirm only customer-safe display chrome appears (no merchant admin menus).",
              "Try reusing the consumed pairing code in a third tab and confirm reuse is rejected."
            ],
            "expectedOutcome": "Both screens pair cleanly to their respective roles, Customer screen exposes zero admin actions, and consumed/expired pairing codes cannot be reused."
          },
          {
            "id": "act08-s01-c4",
            "kind": "ROUTE",
            "label": "Live real-time POS payment updates over SSE on `/portal/pos/screen/:code`",
            "detail": "Start a payment from the paired Cashier screen and watch the Customer display update in real time without refreshing the page.",
            "howTo": [
              "Place Browser Tab A (Cashier) and Browser Tab B (Customer `/portal/pos/screen/:code`) side by side.",
              "In Tab A (Cashier), initiate a new POS charge for `35.000 LYD`.",
              "Watch Tab B (Customer) update automatically to display the `35.000 LYD` amount and scannable QR code.",
              "Complete the payment in a third tab using the QR checkout URL (with funded test payer `0910000001`), and watch Tab B transition immediately to Paid confirmation."
            ],
            "expectedOutcome": "Customer screen updates immediately from idle → QR/amount → Paid confirmation over SSE with zero manual page refresh."
          },
          {
            "id": "act08-s01-c5",
            "kind": "INVARIANT",
            "label": "POS SSE unauthenticated refusal and automatic reconnect backoff",
            "detail": "Confirm invalid/unauthenticated SSE requests fail with 401/403 and an active paired screen reconnects automatically after a network drop.",
            "howTo": [
              "Run the `curl` command below to request an SSE stream with an invalid screen code and no session cookie.",
              "Next, on your active paired `/portal/pos/screen/:code` tab, open DevTools (`F12` → Network tab), set throttling to `Offline` for 5 seconds, then switch back to `No throttling`.",
              "Watch the Network tab show bounded exponential reconnect attempts followed by a fresh connected `events` stream."
            ],
            "command": "curl -k -i -N \"{{merchantApi}}/api/v1/merchant/pos/screen/INVALID-CODE-999/events\"",
            "expectedOutcome": "Unauthenticated/invalid SSE requests return HTTP `401` or `403`; the active screen reconnects cleanly with exponential backoff and resyncs terminal state once online."
          },
          {
            "id": "act08-s01-c6",
            "kind": "PARITY",
            "label": "POS SSE event framing, per-IP stream limits, and 10-minute deadline verification",
            "detail": "Verify the Merchant Edge SSE proxy delivers standard `text/event-stream` framing with heartbeats while enforcing per-IP connection caps and the 10-minute stream deadline.",
            "howTo": [
              "On your active `/portal/pos/screen/:code` tab, open DevTools → Network → click the `events` request → EventStream sub-tab.",
              "Verify response header `Content-Type: text/event-stream` and observe periodic heartbeat/keepalive events alongside structured JSON status events.",
              "Confirm edge connection pooling handles concurrent cashier + customer streams cleanly without dropping frames."
            ],
            "expectedOutcome": "SSE events arrive with valid `text/event-stream` framing, JSON payloads matching the documented event schema, and zero dropped updates."
          }
        ],
        "apis": [
          "GET/POST /api/v1/merchant/links",
          "POST /api/v1/merchant/links/:id/cancel",
          "GET/POST /api/v1/merchant/sandbox/links",
          "GET/POST /api/v1/merchant/pos/terminals",
          "POST /api/v1/merchant/pos/terminals/:id/pair",
          "GET /api/v1/merchant/pos/screen/:code/events (SSE)"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "pg-reset-links-pos",
          "sbx-seed-demo"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "The edge uses a single shared HTTP client pool (64 idle connections per host) for both regular and SSE traffic while preserving per-IP stream limits and the 10-minute SSE stream deadline.",
          "deviationIds": [
            "DEV-051"
          ]
        },
        "knownBugIds": [
          "BUG-04"
        ]
      },
      {
        "id": "act08-s02",
        "actId": "act-08",
        "sceneTitle": "Scene 8.2 · Zero-Trust Checkout Guards & Visible Rails",
        "title": "Hosted Checkout Zero-Trust Guards, Visible Rails & Fee Bearers",
        "narrative": "A shopper opens Al-Noor Tech's hosted checkout page (`{{checkoutFront}}/pay/:linkKey`). Before entering payment details, you prove the browser is never trusted: tampering with amounts returns `400 AMOUNT_NOT_ACCEPTED`, submitting a raw card number returns `400 PAN_NOT_ACCEPTED`, all 3 fee-bearer breakdowns compute exact server-side LYD totals, all 9 Visible Rails rules filter routes deterministically, Arabic digits normalize cleanly, reloading resumes in-flight attempts, and BUG-08's 404 routing behavior is verified.",
        "portal": "checkout-front",
        "routePath": "/pay/:linkKey",
        "persona": "Retail Payer (Checkout)",
        "requiredAuthorities": [],
        "estimatedMinutes": 22,
        "beforeYouStart": [
          "Have at least one active sandbox link key (`sbx_...`) ready from Scene 8.1 (or create three `sbx_*` links in `/portal/sandbox/links`—one each for `MERCHANT_ABSORBS`, `PAYER_SURCHARGE`, and `SPLIT` fee bearers).",
          "Make sure Fake Payment Rails gateways & routes are seeded (Data Lab action `Seed Fake Payment Rails Gateways & Routes` if rails don't appear).",
          "Keep a terminal open ready to send security-guard `curl` tests to Checkout Edge at `{{checkoutApi}}`."
        ],
        "glossary": [
          {
            "term": "Zero-Trust Checkout",
            "meaning": "The server NEVER trusts prices, fees, or card numbers sent by a browser. The payment link's server-side record is the single source of truth for how much to charge."
          },
          {
            "term": "PAN Guard (`400 PAN_NOT_ACCEPTED`)",
            "meaning": "An edge middleware that scans incoming checkout JSON for raw 13–19 digit Luhn-valid credit/debit card numbers and rejects them immediately (without logging them) so the gateway stays out of raw-PAN PCI scope."
          },
          {
            "term": "Visible Rails Formula (9 Predicates)",
            "meaning": "The 9 deterministic checks deciding which payment rails a shopper sees: merchant/app allowlist, rail/route status, circuit-breaker health, currency, min/max amount, daily caps, credentials present, canary/weight, and capability match."
          },
          {
            "term": "Arabic-Indic Digits",
            "meaning": "Eastern Arabic numerals (`٠١٢٣٤٥٦٧٨٩`) typed on Arabic mobile keyboards. Checkout automatically converts them to ASCII `0123456789` before validation."
          }
        ],
        "learning": {
          "whyItExists": "Anyone can edit HTML or replay fetch requests in DevTools. Zero-trust edge guards guarantee a malicious shopper can never change a `125.000 LYD` order into `0.010 LYD`, leak a raw card PAN into server logs, or pay over a broken/disabled rail.",
          "underTheHood": "`checkout-edge` (`{{checkoutApi}}`) inspects every initiate/confirm JSON payload for forbidden monetary keys (`amount`, `fee`, `total`, `currency`) and Luhn-valid PAN sequences before forwarding to `core-rs`. The checkout rail resolver filters active routes through 9 predicates and sorts them using the configured routing policy (`EFFECTIVE_COST`, `STRICT_PRIORITY`, or `WEIGHTED`).",
          "keyInvariants": [
            "Any checkout payload containing monetary fields (`amount`, `fee`, `total`, `currency`) fails immediately with HTTP `400` and code `AMOUNT_NOT_ACCEPTED`.",
            "Any payload containing a raw Luhn-valid card number fails immediately with HTTP `400` and code `PAN_NOT_ACCEPTED` with zero PAN digits logged.",
            "All 3 fee-bearer breakdowns (`MERCHANT_ABSORBS`, `PAYER_SURCHARGE`, `SPLIT`) are calculated strictly server-side using exact decimals.",
            "Arabic-Indic digits (`٠٩١٢٣٤٥٦٧٨`) and `+21891...` phone formats normalize cleanly to `09XXXXXXXX`."
          ],
          "guideRefs": [
            "book-3-chapter-3.2",
            "book-4-chapter-4.1",
            "book-8-chapter-8.1"
          ],
          "academyRefs": [
            "m5",
            "m8",
            "lab-rails-visibility"
          ],
          "watchOutFor": [
            "Always test the `AMOUNT_NOT_ACCEPTED` and `PAN_NOT_ACCEPTED` curl commands with a synthetically valid Luhn test card like `4111111111111111`—never use a real card number.",
            "BUG-08 (active known bug): Visiting an unknown Checkout URL like `/unknown-checkout-route` may trigger a redirect loop toward a missing Dashboard route—record exactly what happens in check 9."
          ]
        },
        "checks": [
          {
            "id": "act08-s02-c1",
            "kind": "API",
            "label": "Hosted Checkout bootstrap (`GET /api/v1/pay/:linkKey`) & EN/AR bilingual chrome",
            "detail": "Open a hosted checkout link in both English (LTR) and Arabic (RTL) and inspect the bootstrap JSON response.",
            "howTo": [
              "Open `{{checkoutFront}}/pay/<SBX_LINK_KEY>` in your browser with DevTools (`F12` → Network tab) open.",
              "Inspect the `GET /api/v1/pay/<SBX_LINK_KEY>` JSON payload: confirm it returns merchant name, authoritative LYD amount, fee breakdown, and visible rails, while omitting internal wallet/credential/secret IDs.",
              "Toggle the language button between English (`EN` / LTR) and Arabic (`AR` / RTL) and verify layout mirroring and translations."
            ],
            "expectedOutcome": "Checkout renders cleanly in both LTR and RTL with server-authoritative totals and zero leaked internal IDs or secrets."
          },
          {
            "id": "act08-s02-c2",
            "kind": "INVARIANT",
            "label": "Reject client-tampered price (`400 AMOUNT_NOT_ACCEPTED`)",
            "detail": "Prove Checkout Edge immediately rejects any initiate payload that tries to inject a client-supplied `amount` or `fee`.",
            "howTo": [
              "Replace `<SBX_LINK_KEY>` in the command below with your active sandbox link key and run it in your terminal.",
              "Inspect the HTTP status code and error code in the response."
            ],
            "command": "curl -k -i -X POST \"{{checkoutApi}}/api/v1/pay/<SBX_LINK_KEY>/initiate\" -H 'Content-Type: application/json' -d '{\"railCode\":\"sadad\",\"amount\":\"0.010\",\"fee\":\"0.000\",\"fields\":{\"phone\":\"0910000001\"}}'",
            "expectedOutcome": "Checkout Edge rejects the request immediately with HTTP `400 Bad Request` and error code `AMOUNT_NOT_ACCEPTED` before contacting `core-rs`."
          },
          {
            "id": "act08-s02-c3",
            "kind": "INVARIANT",
            "label": "Reject raw card numbers (`400 PAN_NOT_ACCEPTED`) with zero log leakage",
            "detail": "Prove Checkout Edge blocks any payload containing a Luhn-valid 16-digit card number and never prints the digits to logs.",
            "howTo": [
              "Run the command below submitting the standard fake test Visa number `4111111111111111` inside a checkout field and then inspecting the running `pg-core-back*` systemd logs on `{{serverHost}}` via `sudo journalctl` (repeat for the checkout-edge unit as well).",
              "Inspect the HTTP status code and error code.",
              "Confirm zero digits of `4111111111111111` appear in either the checkout-edge or core-back journal logs."
            ],
            "command": "# 1. Send the test PAN to Checkout Edge (expect HTTP 400 PAN_NOT_ACCEPTED):\ncurl -k -i -X POST \"{{checkoutApi}}/api/v1/pay/<SBX_LINK_KEY>/initiate\" -H 'Content-Type: application/json' -d '{\"railCode\":\"sadad\",\"fields\":{\"phone\":\"4111111111111111\"}}'\n\n# 2. Then SSH into {{serverHost}} and confirm zero digits were logged:\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager | grep 4111111111111111 || echo \"Clean: zero PAN matches\"",
            "expectedOutcome": "Checkout Edge returns HTTP `400 Bad Request` with error code `PAN_NOT_ACCEPTED`, and zero digits of `4111111111111111` appear in server logs."
          },
          {
            "id": "act08-s02-c4",
            "kind": "UI_BUTTON",
            "label": "Exact LYD fee breakdown across `MERCHANT_ABSORBS`, `PAYER_SURCHARGE`, and `SPLIT`",
            "detail": "Open three checkout links configured with each fee-bearer mode and confirm exact Subtotal, Service Fee, and Total Payable display.",
            "howTo": [
              "In `/portal/sandbox/links`, create three `100.000 LYD` links: Link A (`MERCHANT_ABSORBS`), Link B (`PAYER_SURCHARGE`), and Link C (`SPLIT`).",
              "Open each link in `{{checkoutFront}}/pay/<linkKey>` and inspect the price summary card.",
              "Compare Subtotal, Service Fee, and Total Payable across all three links."
            ],
            "expectedOutcome": "Link A shows `100.000 LYD` total with zero surcharge; Link B adds the full fee cleanly; Link C adds the exact configured split share with exact 3-decimal LYD math."
          },
          {
            "id": "act08-s02-c5",
            "kind": "INVARIANT",
            "label": "Visible Rails 9-predicate filtering and routing policy ordering",
            "detail": "Confirm rails vanish immediately from Checkout when excluded by whitelist, outside min/max limits, or marked unhealthy (`CIRCUIT_OPEN`), and appear in the configured route order.",
            "howTo": [
              "Create a link restricted to only 2 rails (e.g., Sadad + Edfali) and open it in Checkout: confirm only those 2 rails appear.",
              "Create a link with an amount below a rail's minimum (or above its maximum) and confirm that rail is automatically hidden.",
              "If a route's health is flipped to `CIRCUIT_OPEN` in Admin Portal (`/routes`), reload Checkout and confirm that unhealthy route is excluded cleanly while healthy rails follow the configured ordering (`EFFECTIVE_COST`, `STRICT_PRIORITY`, or `WEIGHTED`)."
            ],
            "expectedOutcome": "All 9 filtering predicates accurately show/hide rails, unhealthy or disallowed rails never render, and remaining rails follow the configured routing priority."
          },
          {
            "id": "act08-s02-c6",
            "kind": "UI_BUTTON",
            "label": "Bilingual step-by-step instructions banner across all Libyan rails",
            "detail": "Select each visible payment rail in Checkout and switch between English and Arabic to verify rail-specific customer instructions.",
            "howTo": [
              "Open an unrestricted `sbx_*` checkout link in `{{checkoutFront}}/pay/<SBX_LINK_KEY>`.",
              "Click through each available Libyan payment rail (Sadad, Edfali, Moamalat, LYPay, OnePay, MobiCash, Tlync, MyPay, etc.).",
              "Inspect the instructions banner shown above the input form in both English (`EN`) and Arabic (`AR`)."
            ],
            "expectedOutcome": "Every rail displays tailored, easy-to-follow bilingual payer instructions with zero missing translations or broken placeholders."
          },
          {
            "id": "act08-s02-c7",
            "kind": "UI_BUTTON",
            "label": "Arabic-Indic numeral (`٠٩١...`) & `+218` Libyan mobile number normalization",
            "detail": "Confirm shoppers typing with an Arabic keyboard or international `+218` prefix are accepted seamlessly.",
            "howTo": [
              "On `{{checkoutFront}}/pay/<SBX_LINK_KEY>`, select Sadad or Edfali.",
              "Paste or type Arabic-Indic digits `٠٩١٠٠٠٠٠٠١` into the mobile number field (and Arabic-Indic birth year like `١٩٩٠` if prompted).",
              "Also test entering `+218910000001` into the mobile field and inspect the normalized field value / submitted JSON payload in DevTools."
            ],
            "expectedOutcome": "Both `٠٩١٠٠٠٠٠٠١` and `+218910000001` normalize cleanly to ASCII `0910000001` without rejecting the shopper."
          },
          {
            "id": "act08-s02-c8",
            "kind": "INVARIANT",
            "label": "Browser reload (`F5`) resumes in-flight attempt via `sessionStorage`",
            "detail": "Prove refreshing the page mid-payment restores the active OTP/QR step instead of creating a duplicate payment attempt.",
            "howTo": [
              "On `{{checkoutFront}}/pay/<SBX_LINK_KEY>`, select Sadad, enter funded test phone `0910000001` (and birth year `1990` if required), and click Pay / Continue to reach the OTP entry screen.",
              "Open DevTools → Application → Session Storage and note the saved attempt token.",
              "Press `F5` to refresh the browser tab and check the Network tab."
            ],
            "expectedOutcome": "Checkout resumes directly on the OTP screen for the SAME attempt token by polling status, without calling `/initiate` a second time."
          },
          {
            "id": "act08-s02-c9",
            "kind": "ROUTE",
            "label": "BUG-08 check — invalid link / unknown 404 checkout path behavior",
            "detail": "Visit a nonexistent payment link and an unknown Checkout URL to test or document BUG-08's redirect-loop behavior.",
            "howTo": [
              "Navigate to `{{checkoutFront}}/pay/nonexistent-link-404` and note what screen displays.",
              "Navigate to `{{checkoutFront}}/unknown-checkout-route` and watch the browser address bar and DevTools Console.",
              "Record whether Checkout shows a clean bilingual 404 screen or enters a redirect loop toward a missing `Dashboard` route (BUG-08)."
            ],
            "expectedOutcome": "Explicitly records BUG-08 if `/unknown-checkout-route` loops or redirects to a missing Dashboard route, or confirms a clean bilingual 404 page if fixed."
          }
        ],
        "apis": [
          "GET /api/v1/pay/:linkKey",
          "POST /api/v1/pay/:linkKey/initiate",
          "POST /api/v1/pay/:linkKey/attempts/:attemptToken/confirm",
          "GET /api/v1/pay/:linkKey/attempts/:attemptToken/status"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "sbx-seed-demo",
          "cli-seed-sandbox-providers"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "Zero-trust checkout guards (`AMOUNT_NOT_ACCEPTED`, `PAN_NOT_ACCEPTED`) and all 9 Visible Rails predicates match the documented contract; the mounted checkout resolver supports `EFFECTIVE_COST`, `STRICT_PRIORITY`, and `WEIGHTED` ordering, and guard transaction ownership runs natively inside `core-rs`.",
          "deviationIds": [
            "DEV-019",
            "DEV-051",
            "DEV-080"
          ]
        },
        "knownBugIds": [
          "BUG-08"
        ]
      },
      {
        "id": "act08-s03",
        "actId": "act-08",
        "sceneTitle": "Scene 8.3 · All 5 Renderers & 9 Collection Modes",
        "title": "Exercising All 5 Client-Action Renderers Across the 9 Collection Modes",
        "narrative": "Nine customers pay Al-Noor Tech across Libya's full payment rail spectrum—proving that 5 reusable checkout screen types (OTP form, Hosted Redirect, Embedded Card Iframe, QR/Pay Code, and Push/Bank Transfer) cleanly power all 9 collection modes, enforce `pointOfNoReturn=true` before hitting bank debits, treat browser return URLs as untrusted hints, protect card iframes with Subresource Integrity (SRI), and document BUG-08's missing Cancel button on push/transfer screens.",
        "portal": "checkout-front",
        "routePath": "/pay/:linkKey",
        "persona": "Retail Payer (Checkout)",
        "requiredAuthorities": [],
        "estimatedMinutes": 30,
        "beforeYouStart": [
          "Ensure Fake Rails is running (`{{fakeRailsFront}}`, signed in with your provisioned Fake Rails admin account) and reset Fake Rails accounts via Data Lab (`Reset Fake Rails Simulated Customer Accounts`) so funded payer `0910000001` has plenty of balance.",
          "Create a multi-use sandbox link (e.g., `maxUses = 20`, `25.000 LYD`, all rails allowed) or several single-use `sbx_*` links on `{{merchantFront}}/portal/sandbox/links` so you can pay across all 5 screen renderers cleanly.",
          "Keep the Fake Rails Tester Portal (`{{fakeRailsFront}}`) open in a second tab to read live OTP codes and approve QR/Push requests."
        ],
        "glossary": [
          {
            "term": "Client-Action Renderer (5 Screen Types)",
            "meaning": "Instead of hardcoding a separate UI for every Libyan bank, Checkout renders one of 5 generic screens based on the bank's declarative flow: OTP form, Redirect, Embedded Iframe, QR/Code, or Push/Transfer."
          },
          {
            "term": "`pointOfNoReturn=true`",
            "meaning": "A database flag persisted right BEFORE the gateway sends a money-moving debit request to a bank. After this point, timeouts can never be blindly retried (preventing double charges)."
          },
          {
            "term": "Untrusted Browser Return Hint",
            "meaning": "When a bank redirects a shopper's browser back to `/return/:attemptToken?status=success`, the gateway NEVER trusts the URL query string—it always asks the bank server-to-server (`inquire`) before marking a payment paid."
          },
          {
            "term": "Subresource Integrity (SRI)",
            "meaning": "A cryptographic `integrity=\"sha384-...\"` hash on embedded card scripts ensuring the browser refuses to run the script if a third-party CDN is tampered with."
          }
        ],
        "learning": {
          "whyItExists": "Libyan payment rails span OTP wallets, bank redirects, card lightboxes, QR apps, and manual transfers. Separating payment collection into 5 declarative renderers lets new banks launch via configuration without rewriting Checkout.",
          "underTheHood": "The declarative flow engine persists each step cursor in PostgreSQL, returns a typed screen action to Checkout, enforces a single winning `SUCCEEDED` attempt per single-use link (resolving races deterministically via unique constraint `23505`), and applies a 10-second per-process return-inquiry cooldown.",
          "keyInvariants": [
            "Confirming an OTP sets `pointOfNoReturn=true` before calling the bank debit endpoint.",
            "Redirect destinations are checked against the gateway's host allowlist to block open-redirect phishing.",
            "Browser `/return/:attemptToken` query parameters NEVER mark a payment `SUCCEEDED`—only server-verified bank inquiry or signed webhooks commit the ledger.",
            "Embedded card lightboxes load inside provider iframes with SRI verification and strict `postMessage` origin checks so raw PANs never touch `checkout-edge`.",
            "A single-use link can commit at most one `SUCCEEDED` payment."
          ],
          "guideRefs": [
            "book-4-chapter-4.1",
            "book-4-chapter-4.2",
            "book-5-chapter-5.1"
          ],
          "academyRefs": [
            "m5",
            "m8",
            "lab-payment-reading"
          ],
          "watchOutFor": [
            "Use funded Fake Rails test phone `0910000001` for happy-path OTP/wallet payments, and `0919999999` if you want to trigger an unknown/declined payer error.",
            "BUG-08 (active known bug): While waiting on the Push/Transfer screen (check 7), check whether a Cancel or Switch Payment Method button is missing and record it explicitly."
          ]
        },
        "checks": [
          {
            "id": "act08-s03-c1",
            "kind": "UI_BUTTON",
            "label": "Renderer 1 (OTP Form) — Edfali (4-digit OTP) & Sadad (6-digit OTP) happy path",
            "detail": "Complete one Edfali payment and one Sadad payment using funded payer `0910000001`, verifying OTP input length, auto-advance, and wallet credit.",
            "howTo": [
              "Open a `sbx_*` checkout link (`{{checkoutFront}}/pay/<SBX_LINK_KEY>`), choose Edfali, enter phone `0910000001`, and initiate.",
              "Verify the OTP screen displays 4 digit boxes; read the live OTP from the Sandbox Checkout Inspector drawer (or Fake Rails `{{fakeRailsFront}}`), enter it, and confirm.",
              "Repeat on a new link choosing Sadad with phone `0910000001`: verify 6 digit boxes with auto-advance, enter the live 6-digit OTP, and confirm.",
              "Check `/portal/sandbox/wallets` to confirm the merchant wallet balance increased accurately."
            ],
            "expectedOutcome": "Both Edfali (4-digit) and Sadad (6-digit) complete to `SUCCEEDED`, credit the merchant wallet atomically, and render a localized receipt."
          },
          {
            "id": "act08-s03-c2",
            "kind": "INVARIANT",
            "label": "OTP edge cases — wrong OTP counter, resend cooldown timer & max-attempts lockout",
            "detail": "Test entering wrong OTP codes, clicking Resend OTP to verify the cooldown countdown, and exceeding the max OTP retry cap.",
            "howTo": [
              "Start a Sadad attempt on a `sbx_*` link with phone `0910000001`.",
              "Enter wrong OTP `000000` and verify a clear localized error with remaining-attempt feedback displays.",
              "Click Resend OTP and verify the cooldown countdown timer disables repeated immediate resends.",
              "Enter `000000` repeatedly until max OTP attempts are exhausted, then verify you can cleanly start a fresh attempt on the same link."
            ],
            "expectedOutcome": "Wrong OTPs decrement remaining attempts without stranding the payment link; resend honors cooldown; exceeding max attempts fails cleanly and frees the link for a new attempt."
          },
          {
            "id": "act08-s03-c3",
            "kind": "ROUTE",
            "label": "Renderer 2 (Hosted Redirect) — Tlync / MyPay allowlisted redirect & untrusted return URL",
            "detail": "Complete a redirect-based payment and prove tampering with `?status=success` on the return URL has zero effect without server verification.",
            "howTo": [
              "Start a Tlync or MyPay payment on a `sbx_*` link and confirm the browser redirects only to the gateway's allowlisted Fake Rails hosted page (`{{fakeRailsFront}}/...`).",
              "On the first attempt, do NOT approve on the bank page—instead manually edit the browser URL back to `/pay/<SBX_LINK_KEY>/return/<attemptToken>?status=success&paid=true` and confirm Checkout still queries the server and does NOT mark it paid.",
              "On a second attempt, click Approve on the Fake Rails hosted page and let it redirect back naturally."
            ],
            "expectedOutcome": "Forging `?status=success` on `/return/:attemptToken` never tricks the gateway; only a server-side inquiry confirming bank approval marks the payment `SUCCEEDED`."
          },
          {
            "id": "act08-s03-c4",
            "kind": "DIALOG",
            "label": "Renderer 3 (Embedded Card Iframe) — Moamalat / MPGS SRI script & `postMessage` bridge",
            "detail": "Complete an embedded card payment and verify SRI script integrity, iframe isolation, and zero card PAN traffic hitting `checkout-edge`.",
            "howTo": [
              "Start a Moamalat Lightbox or MPGS Hosted Session payment on a `sbx_*` link with DevTools (`F12` → Elements and Network tabs) open.",
              "Inspect the injected `<script>` tag in Elements for its `integrity=\"sha384-...\"` Subresource Integrity attribute (where configured) and confirm card inputs live strictly inside the provider iframe.",
              "Complete the test card flow inside the Fake Rails lightbox/iframe and verify the Network tab shows zero card digits sent to `{{checkoutApi}}`."
            ],
            "expectedOutcome": "Card fields stay strictly inside the provider iframe, completion `postMessage` verifies origin and triggers server-side settlement, and zero PANs ever hit `checkout-edge`."
          },
          {
            "id": "act08-s03-c5",
            "kind": "UI_BUTTON",
            "label": "Renderer 4 (QR / Pay Code) — OnePay / MobiCash / LyPay QR PNG, Copy Code & live polling",
            "detail": "Initiate a QR/Code payment, inspect the QR image, Copy Pay Code button, and mobile deep link, then approve in Fake Rails to watch live completion.",
            "howTo": [
              "On a `sbx_*` link, select OnePay, MobiCash, or LyPay and initiate the attempt.",
              "Verify the screen renders a crisp QR PNG image, a one-click Copy Pay Code button, and a mobile deep-link anchor in both EN and AR.",
              "Switch to Fake Rails (`{{fakeRailsFront}}`) or the Sandbox Inspector drawer and click Approve on the pending QR attempt.",
              "Return to Checkout and watch live polling transition automatically to `SUCCEEDED`."
            ],
            "expectedOutcome": "QR image, copyable code, and deep link render cleanly in LTR and RTL; approving in Fake Rails transitions Checkout to `SUCCEEDED` automatically."
          },
          {
            "id": "act08-s03-c6",
            "kind": "UI_BUTTON",
            "label": "Renderer 5 (Push / Bank Transfer) — NeomPay / Yussor / Sahara reference & proof upload",
            "detail": "Initiate a push or bank-transfer payment, submit a transfer reference number and proof-of-transfer PDF/image, and verify attachment.",
            "howTo": [
              "On a `sbx_*` link, select NeomPay, Yussor, or Sahara Bank transfer.",
              "Enter a sample bank transfer reference (e.g., `TRF-2026-88412`) and upload `/tmp/valid-kyb.pdf` (from Act 5) as proof of transfer.",
              "Submit and verify the screen enters the waiting-for-confirmation state cleanly."
            ],
            "expectedOutcome": "The transfer reference and magic-byte-verified proof attach cleanly to the attempt record and await server/operator confirmation."
          },
          {
            "id": "act08-s03-c7",
            "kind": "UI_BUTTON",
            "label": "BUG-08 check — missing Cancel / Switch Method button on Push/Transfer screen",
            "detail": "While waiting on the Push/Transfer confirmation screen from check 6, verify whether the shopper has a Cancel or Switch Payment Method button.",
            "howTo": [
              "Stay on the active waiting screen from check 6 (`SHOW_PUSH_OR_TRANSFER`).",
              "Look across the card header, body, and footer for any Cancel or Switch Payment Method button.",
              "Record whether the button is missing (reproducing BUG-08) or present and functional."
            ],
            "expectedOutcome": "Explicitly records BUG-08 if no Cancel/Back control exists on the Push/Transfer waiting screen (or marks pass if fixed and cancels cleanly)."
          },
          {
            "id": "act08-s03-c8",
            "kind": "PARITY",
            "label": "Single-use link race protection, step persistence & 10-second return-inquiry cooldown",
            "detail": "Confirm a single-use link allows at most one `SUCCEEDED` payment, step cursors persist cleanly per attempt, and rapid return-URL refreshes honor the 10-second inquiry cooldown.",
            "howTo": [
              "Try reopening a single-use `sbx_*` link that already reached `SUCCEEDED` in check 1 and confirm it displays Paid / Already Completed and blocks new attempts.",
              "On a redirect attempt returning to `/return/:attemptToken`, refresh twice within 2 seconds and inspect the Fake Rails request log (`{{fakeRailsFront}}`) to confirm the 10-second cooldown prevents hammering the bank with duplicate inquiry calls."
            ],
            "expectedOutcome": "Completed single-use links refuse duplicate payments deterministically, attempt step history is complete, and rapid return refreshes are throttled by the 10-second inquiry cooldown."
          }
        ],
        "apis": [
          "POST /api/v1/pay/:linkKey/initiate",
          "POST /api/v1/pay/:linkKey/attempts/:attemptToken/confirm",
          "POST /api/v1/pay/:linkKey/attempts/:attemptToken/resend-otp",
          "POST /api/v1/pay/:linkKey/attempts/:attemptToken/proof",
          "GET /api/v1/pay/:linkKey/return/:attemptToken",
          "POST /api/v1/pay/:linkKey/return/:attemptToken",
          "GET /api/v1/pay/:linkKey/attempts/:attemptToken/status"
        ],
        "workers": [
          "PollWorker",
          "OutboxRelayWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-seed-sandbox-providers",
          "fr-reset-accounts",
          "sbx-seed-demo"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "All 5 client-action renderers and 9 collection modes run on `core-rs` with per-step cursor persistence, per-attempt engine binding, deterministic single-winner replay protection on PostgreSQL unique constraint `23505`, and a per-process 10-second return-inquiry cooldown.",
          "deviationIds": [
            "DEV-075",
            "DEV-077",
            "DEV-079",
            "DEV-083",
            "DEV-084"
          ]
        },
        "knownBugIds": [
          "BUG-08"
        ]
      },
      {
        "id": "act08-s04",
        "actId": "act-08",
        "sceneTitle": "Scene 8.4 · Sandbox Inspector, Live Fence & Help Center",
        "title": "Sandbox Checkout Inspector, Live Plane Fence & Checkout Help Center",
        "narrative": "Rami opens a `sbx_*` checkout link to stress-test every failure mode from the built-in Sandbox Checkout Inspector drawer—5 LYD insufficient funds, 45/50 LYD daily spending limits, frozen accounts, auto-filled OTPs, wrong OTP `000000`, `+0.0500 LYD` amount mismatch, duplicate webhooks, and tampered HMAC webhooks—then proves the Live Plane Fence blocks every inspector endpoint on live `pl_*` links with `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`, and verifies the contextual Help Drawer and opt-in Return to Merchant receipt.",
        "portal": "checkout-front",
        "routePath": "/pay/:linkKey",
        "persona": "Sandbox Integration Engineer (Rami) & Retail Payer",
        "requiredAuthorities": [],
        "estimatedMinutes": 23,
        "beforeYouStart": [
          "Run Data Lab action `Reset Fake Rails Simulated Customer Accounts` (or `POST {{fakeRailsApi}}/portal-api/accounts/reset`) so the 5 LYD low-balance, 45/50 LYD daily-limit, and Frozen test accounts start in their clean default states.",
          "Have ONE active Sandbox link (`sbx_*`, e.g., `20.000 LYD`) AND ONE active Live link (`pl_*`) ready so you can test the Live Plane Fence in check 5.",
          "Open your `sbx_*` link at `{{checkoutFront}}/pay/<SBX_LINK_KEY>` and locate the floating Sandbox Inspector button."
        ],
        "glossary": [
          {
            "term": "Sandbox Checkout Inspector",
            "meaning": "A developer-only slide-over drawer visible exclusively on `sbx_*` links that lets engineers inspect test payer balances, auto-fill OTPs, and simulate bank bugs right inside Checkout."
          },
          {
            "term": "Live Plane Fence (`403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`)",
            "meaning": "A hard server-side security wall ensuring simulator/inspector endpoints can NEVER be called against any real `pl_*` live payment link."
          },
          {
            "term": "Amount Mismatch (`+0.0500 LYD`)",
            "meaning": "A simulated bank bug where the bank webhook claims it settled 50 dirhams more than requested. The gateway refuses to credit the wallet and opens a discrepancy case instead."
          }
        ],
        "learning": {
          "whyItExists": "Engineers integrating a merchant storefront need one-click control over real-world bank errors in Sandbox—while production shoppers must be cryptographically fenced off from every simulator tool.",
          "underTheHood": "`checkout-edge` tags sandbox inspector requests with `x-execution-plane: SANDBOX` and `x-sandbox-proxy` headers and passes `railCode` as a real query parameter. Any inspector call targeting a `pl_*` link is blocked unconditionally with `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`.",
          "keyInvariants": [
            "Every sandbox inspector endpoint returns HTTP `403` (`SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`) when invoked for a Live `pl_*` link.",
            "A bank approval reporting `+0.0500 LYD` more than expected NEVER auto-credits the merchant wallet.",
            "Replaying an identical signed webhook deduplicates safely (only one ledger journal entry); a tampered HMAC webhook fails verification closed.",
            "Return-to-Merchant redirects are opt-in and validate safe `https://` URLs (blocking `javascript:` injection)."
          ],
          "guideRefs": [
            "book-4-chapter-4.2",
            "book-7-chapter-7.1"
          ],
          "academyRefs": [
            "m5",
            "lab-customer-calls"
          ],
          "watchOutFor": [
            "Make sure your `sbx_*` link amount is at least `10.000 LYD` (e.g., `20.000 LYD`) so it cleanly exceeds both the `5.000 LYD` low-balance account and the remaining `5.000 LYD` on the `45/50 LYD` daily-limit account.",
            "Keep the Help Drawer open across different failure states to verify the reassurance warning telling customers NOT to pay twice during `VERIFYING` or `UNKNOWN`."
          ]
        },
        "checks": [
          {
            "id": "act08-s04-c1",
            "kind": "DIALOG",
            "label": "Inspector Test Accounts — 5 LYD low balance, 45/50 LYD daily limit & Frozen account",
            "detail": "Trigger all three bank-side decline scenarios on a `20.000 LYD` sandbox checkout link using the Inspector's Test Accounts tab.",
            "howTo": [
              "Open a `20.000 LYD` `sbx_*` link at `{{checkoutFront}}/pay/<SBX_LINK_KEY>` and click the Sandbox Inspector button.",
              "Open the Test Accounts tab and copy the phone number of the 5 LYD low-balance account; attempt a Sadad/Edfali payment and observe the insufficient-funds decline.",
              "Repeat with the 45/50 LYD daily-limit account (only 5 LYD remaining today) and observe the daily-limit decline.",
              "Repeat with the Frozen test account and observe the account-frozen decline."
            ],
            "expectedOutcome": "All three declines fail cleanly with clear localized payer messages and zero ledger entries posted to the merchant wallet."
          },
          {
            "id": "act08-s04-c2",
            "kind": "UI_BUTTON",
            "label": "Inspector Test Account balance tools — `Set Exact`, `+5,000 LYD` & Movements",
            "detail": "Top up the low-balance test account directly inside the Inspector drawer, inspect its Movements history, and re-run the checkout to succeed.",
            "howTo": [
              "In the Sandbox Inspector → Test Accounts tab, select the 5 LYD low-balance test account from check 1.",
              "Click `Set Exact` (e.g., set to `100.000 LYD`), then click `+5,000 LYD`.",
              "Open the account's Movements tab inside the drawer to confirm the credit adjustments appear.",
              "Re-run the `20.000 LYD` checkout using that same test account phone number."
            ],
            "expectedOutcome": "Account balance updates immediately, Movements logs each credit, and the previously failing checkout now succeeds."
          },
          {
            "id": "act08-s04-c3",
            "kind": "UI_BUTTON",
            "label": "Inspector Live OTP & Simulator — Auto-fill OTP, Wrong OTP `000000` & Approve/Reject Push/QR",
            "detail": "Use the Inspector's Live OTP & Simulator controls to drive OTP and Push/QR attempts directly from Checkout.",
            "howTo": [
              "Start a Sadad OTP attempt with `0910000001` and open Inspector → Live OTP & Simulator tab.",
              "Click `Wrong OTP (000000)` to confirm invalid-OTP rejection triggers cleanly.",
              "Click `Auto-fill OTP` to populate the live Fake Rails OTP automatically and submit to reach `SUCCEEDED`.",
              "Start a QR/Push attempt (e.g., OnePay/LyPay) and test both `Reject` (on one attempt) and `Approve Push/QR` (on the next attempt)."
            ],
            "expectedOutcome": "Wrong OTP `000000` rejects cleanly, Auto-fill OTP succeeds immediately, and Approve/Reject Push/QR drive live checkout status transitions."
          },
          {
            "id": "act08-s04-c4",
            "kind": "INVARIANT",
            "label": "Simulator attacks — `+0.0500 LYD` mismatch, Replay Duplicate Webhook & Tampered Webhook",
            "detail": "Run all three simulated bank-webhook attacks from the Inspector drawer and verify money safety invariants hold.",
            "howTo": [
              "On an active `sbx_*` attempt, open Inspector → Live OTP & Simulator and click `Approve +0.0500` (amount mismatch) and observe the rejection/discrepancy behavior (confirm wallet is NOT credited).",
              "On a `SUCCEEDED` attempt, note the merchant sandbox wallet balance, then click `Replay Duplicate Webhook` and verify the balance does NOT double-credit.",
              "Click `Fire Tampered Webhook` (bad HMAC signature) and verify the gateway rejects it fail-closed."
            ],
            "expectedOutcome": "Amount mismatch refuses auto-settlement without crediting the wallet; duplicate webhook deduplicates to a single ledger posting; tampered HMAC webhook fails verification."
          },
          {
            "id": "act08-s04-c5",
            "kind": "INVARIANT",
            "label": "Live Plane Fence blocks Sandbox Inspector on `pl_*` links (`403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`)",
            "detail": "Prove the Inspector UI is hidden on live `pl_*` links AND direct API requests to sandbox inspector endpoints using a live `pl_*` key return HTTP 403.",
            "howTo": [
              "Open a LIVE `pl_*` link at `{{checkoutFront}}/pay/<LIVE_PL_LINK_KEY>` and verify the Sandbox Inspector button does NOT appear anywhere on the page.",
              "Run the `curl` command below against Checkout Edge (`{{checkoutApi}}`) substituting your live `<LIVE_PL_LINK_KEY>`.",
              "Inspect the HTTP status code and exact JSON error code."
            ],
            "command": "curl -k -i \"{{checkoutApi}}/api/v1/pay/<LIVE_PL_LINK_KEY>/sandbox-accounts\"",
            "expectedOutcome": "UI hides the Inspector completely on `pl_*` links, and the API unconditionally returns HTTP `403 Forbidden` with error code `SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK`."
          },
          {
            "id": "act08-s04-c6",
            "kind": "DIALOG",
            "label": "Checkout Help Drawer — state-aware guidance, bilingual FAQs & support links",
            "detail": "Verify the Help Drawer adapts its guidance for each payment state (`VERIFYING`, `UNKNOWN`, `FAILED`, `EXPIRED`, `CANCELLED`) and formats WhatsApp, phone, and email support links safely.",
            "howTo": [
              "Open the Help / Need Help? button in Checkout during a `FAILED` or `CANCELLED` attempt and (if reachable in Act 9) during `VERIFYING`/`UNKNOWN`.",
              "Verify the contextual alert banner adapts to the state—specifically warning shoppers NOT to pay a second time when a payment is `VERIFYING` or `UNKNOWN`.",
              "Expand several FAQ items in both EN and AR, and inspect the `href` of the WhatsApp, `tel:`, and `mailto:` links to verify they include only the safe public attempt reference."
            ],
            "expectedOutcome": "Contextual alerts, bilingual FAQs, and WhatsApp/`tel:`/`mailto:` links render cleanly with the safe public reference and clear anti-double-pay guidance."
          },
          {
            "id": "act08-s04-c7",
            "kind": "UI_BUTTON",
            "label": "Payment Receipt screen and opt-in `Return to Merchant` button",
            "detail": "Inspect the completed payment receipt details and verify the Return to Merchant redirect triggers safely.",
            "howTo": [
              "Complete a `sbx_*` payment link configured with a valid `https://` return URL.",
              "On the `SUCCEEDED` receipt screen, verify reference number, payment rail, timestamp, fee breakdown, and total payable LYD amount, and test copying/printing the receipt.",
              "Click the opt-in Return to Merchant button and confirm clean navigation to the merchant's validated HTTPS return URL."
            ],
            "expectedOutcome": "Receipt displays exact authoritative server totals and reference details; Return to Merchant navigates safely only to a validated HTTPS URL."
          },
          {
            "id": "act08-s04-c8",
            "kind": "PARITY",
            "label": "Sandbox proxy headers (`x-execution-plane` / `x-sandbox-proxy`) & `railCode` query forwarding",
            "detail": "Verify Checkout Edge passes `railCode` as a real query parameter and stamps sandbox proxy headers cleanly across inspector actions.",
            "howTo": [
              "With DevTools (`F12` → Network tab) open on a `sbx_*` checkout link, open the Sandbox Inspector → Test Accounts tab and switch rails.",
              "Verify `GET /api/v1/pay/<SBX_LINK_KEY>/sandbox-accounts?railCode=...` returns HTTP `200` with rail-filtered test accounts.",
              "Re-confirm check 5's `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK` response on a `pl_*` key."
            ],
            "expectedOutcome": "All inspector tabs filter cleanly by `railCode` query parameter on `sbx_*` links and fail closed with `403` on every `pl_*` link."
          }
        ],
        "apis": [
          "GET /api/v1/pay/:linkKey/sandbox/accounts",
          "POST /api/v1/pay/:linkKey/sandbox/accounts/:id/balance",
          "POST /api/v1/pay/:linkKey/sandbox/simulate/otp",
          "POST /api/v1/pay/:linkKey/sandbox/simulate/push-approve",
          "POST /api/v1/pay/:linkKey/sandbox/simulate/push-reject",
          "POST /api/v1/pay/:linkKey/sandbox/simulate/amount-mismatch",
          "POST /api/v1/pay/:linkKey/sandbox/simulate/replay-webhook",
          "POST /api/v1/pay/:linkKey/sandbox/simulate/tampered-webhook"
        ],
        "workers": [
          "InboundInboxWorker",
          "OutboxRelayWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "sbx-seed-demo",
          "fr-reset-accounts",
          "pg-reset-links-pos"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "`checkout-edge` normalizes `railCode` as a real query parameter and stamps `x-execution-plane: SANDBOX` / `x-sandbox-proxy` headers on sandbox inspector calls; all inspector tools and the `403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK` live fence match the documented contract.",
          "deviationIds": [
            "DEV-051"
          ]
        }
      }
    ]
  },
  {
    "id": "act-09",
    "number": 9,
    "title": "Surviving Peak-Hour Chaos — `UNKNOWN` Payments, Webhooks, All 17 Operator Cases & Background Workers",
    "subtitle": "Prove the gateway never double-charges during bank outages: inspect redacted transaction step logs, trigger `UNKNOWN` money-step chaos in Fake Rails, resolve all 17 Operator Case types under four-eyes governance, and verify the self-healing worker fleet",
    "chapterTag": "Act 9 · Chaos & Self-Healing Recovery",
    "storyPrologue": "At peak afternoon traffic right after Opening Day, a Libyan bank switch drops connections mid-confirmation. A payment hangs right after `pointOfNoReturn=true`, webhooks arrive twice or hit a temporary 503 lock, a late bank settlement arrives after checkout expired, and a buggy webhook reports `+0.0500 LYD` extra. Operations Lead Nadia Al-Werfalli, Security Admin Salma Ben-Ali, and Gateway Architect Youssef El-Kikly prove the platform's most important promise: never double-charge a customer, never fabricate a ledger entry, and resolve every anomaly through audited background workers and four-eyes operator cases.",
    "storyEpilogue": "Every peak-hour chaos scenario was absorbed without a single double-posted dirham or stranded payment link. `UNKNOWN` attempts stayed locked and un-retried until authoritative bank truth arrived; all 17 operator case types were triaged and resolved under maker-checker governance; and Late Success, Amount Mismatch, Outbox Relay read-model projections, Webhook parking, Consistency Audit, and 6-pass Housekeeping workers all ran cleanly. Now it is time to audit the money itself in Act 10.",
    "personas": [
      "Nadia Al-Werfalli (Operations Lead — Maker)",
      "Salma Ben-Ali (Security Admin — Independent Checker)",
      "Support Agent (SUPPORT role)",
      "Youssef El-Kikly (Platform Engineer & Fake Rails Chaos Lead)"
    ],
    "estimatedMinutes": 90,
    "steps": [
      {
        "id": "act09-s01",
        "actId": "act-09",
        "sceneTitle": "Scene 9.1 · Transaction Forensics & Inbound Webhooks",
        "title": "Cross-Merchant Transactions, Step Logs & Inbound Webhooks",
        "narrative": "Before injecting chaos, Operations and Support inspect `/transactions` to verify cross-merchant forensics: testing all 8 attempt filters and all 4 inbound webhook filters, opening the 4-tab Transaction Detail dialog (proving step logs re-redact every OTP, API key, and secret), inspecting the Inbound Event drawer, confirming SHA-256 raw-body deduplication and `404 INBOUND_NOT_FOUND` anti-oracle collapse, and proving server-side amount redaction for the `SUPPORT` role.",
        "portal": "admin-front",
        "routePath": "/transactions",
        "persona": "Operations Analyst (OPERATOR) & Support Agent (SUPPORT)",
        "requiredAuthorities": [
          "TRANSACTION_READ",
          "INBOUND_WEBHOOK_READ"
        ],
        "estimatedMinutes": 18,
        "beforeYouStart": [
          "Sign in to Admin Portal (`{{adminFront}}`) using your provisioned Admin (Maker) account and open Transactions (`/transactions`).",
          "Ensure there are completed transactions and inbound webhooks to inspect (from Act 8 payments, or run Data Lab action `Run Multi-Year Synthetic Seeder (COMPACT)`).",
          "Keep a terminal ready to send inbound webhook `curl` tests to Checkout Edge (`{{checkoutApi}}/api/v1/inbound/...`) and Admin Edge (`{{adminApi}}/api/v1/admin/...`).",
          "For check 6, have a `SUPPORT`-role admin user account available (or create one in Admin → Staff with `SUPPORT` role)."
        ],
        "glossary": [
          {
            "term": "Step Logs Re-Redaction",
            "meaning": "Every HTTP request and response exchanged with a bank is sanitized before storage AND scrubbed a second time on read so OTPs, passwords, API keys, and card numbers always display as `[REDACTED]`."
          },
          {
            "term": "Raw-Body SHA-256 Deduplication",
            "meaning": "Hashing the exact raw bytes of every incoming bank webhook so duplicate deliveries from a retrying bank switch are recognized immediately and never double-processed."
          },
          {
            "term": "Error Collapse (`404 INBOUND_NOT_FOUND`)",
            "meaning": "Returning the exact same generic `404 INBOUND_NOT_FOUND` response whether the gateway slug, environment, path token, or signature target is unknown—so attackers cannot probe what exists."
          },
          {
            "term": "Server-Side Amount Redaction (`SUPPORT` role)",
            "meaning": "Customer support staff can check whether a payment succeeded or failed using its public reference, while `core-rs` strips monetary LYD amounts from the JSON before sending it to the browser."
          }
        ],
        "learning": {
          "whyItExists": "When a customer calls asking what happened to their payment, Operations needs second-by-second bank HTTP forensics without ever exposing secrets, OTPs, or existence oracles to attackers.",
          "underTheHood": "`core-rs` re-redacts bank step logs on read, computes a raw-body SHA-256 digest on every inbound webhook entering `checkout-edge` (`/api/v1/inbound/:gateway/:env/:pathToken`), collapses unknown inbound targets into `404 INBOUND_NOT_FOUND`, and masks monetary amounts server-side for `SUPPORT` callers.",
          "keyInvariants": [
            "Transaction Step Logs never render OTPs, API keys, bearer tokens, passwords, or raw card numbers—all sensitive fields show `[REDACTED]`.",
            "Delivering the exact same raw inbound webhook bytes twice deduplicates deterministically by SHA-256 hash.",
            "External inbound webhook requests to unknown gateways or path tokens always return `404 INBOUND_NOT_FOUND`.",
            "`SUPPORT` users receive redacted amounts directly from the server API, not just hidden via CSS."
          ],
          "guideRefs": [
            "book-7-chapter-7.1",
            "book-5-chapter-5.1"
          ],
          "academyRefs": [
            "m5",
            "lab-payment-reading",
            "lab-customer-calls"
          ],
          "watchOutFor": [
            "In check 6, open DevTools (`F12` → Network tab) while signed in as `SUPPORT` to verify the raw JSON response itself hides monetary amounts (not just visual masking)."
          ]
        },
        "checks": [
          {
            "id": "act09-s01-c1",
            "kind": "ROUTE",
            "label": "Payment Attempts tab — verify all 8 server-side filters",
            "detail": "Exercise every filter control on `/transactions` Payment Attempts tab and confirm accurate server pagination and sorting.",
            "howTo": [
              "Open `{{adminFront}}/transactions` on the Payment Attempts tab.",
              "Exercise all 8 filters individually and in combination: Merchant, Status, Rail, Route, Currency (`LYD`), Date Range, Amount Range, and Reference/ID Search.",
              "Verify row counts, pagination controls, and clear/reset behavior work cleanly without console errors."
            ],
            "expectedOutcome": "All 8 filters narrow the server-paginated list accurately with deterministic ordering and clean reset."
          },
          {
            "id": "act09-s01-c2",
            "kind": "ROUTE",
            "label": "Inbound Webhooks tab — all 4 filters & Inbound Event detail drawer",
            "detail": "Switch to the Inbound Webhooks tab, test all 4 filters, and inspect a received webhook inside the detail drawer.",
            "howTo": [
              "On `{{adminFront}}/transactions`, click the Inbound Webhooks tab.",
              "Test all 4 filters: Gateway, Status/Verdict, Date Range, and Reference/Hash Search.",
              "Click any inbound webhook row to open the Inbound Event slide-over drawer and inspect its signature verdict, raw-body SHA-256 hash, redacted headers, processing timeline, and linked attempt link."
            ],
            "expectedOutcome": "All 4 filters work accurately, and the Inbound Event drawer renders the signature verdict, SHA-256 hash, redacted headers, timeline, and linked attempt cleanly."
          },
          {
            "id": "act09-s01-c3",
            "kind": "DIALOG",
            "label": "Transaction Detail dialog — all 4 tabs & `[REDACTED]` step logs",
            "detail": "Open a completed payment attempt in the Transaction Detail dialog and confirm all 4 tabs populate with zero unredacted secrets or OTPs.",
            "howTo": [
              "On `/transactions` → Payment Attempts, click a Sadad or Edfali OTP attempt from Act 8 to open the Transaction Detail dialog.",
              "Inspect all 4 tabs: (1) Summary, (2) Step Logs, (3) Inbound Webhooks, and (4) Retry Group.",
              "In Step Logs, expand the request/response JSON of both the initiate and confirm steps and search visually for any OTP digits, API keys, or Authorization headers."
            ],
            "expectedOutcome": "All 4 tabs render accurate details; Step Logs display HTTP status codes and latencies while replacing every OTP, token, and credential with `[REDACTED]`."
          },
          {
            "id": "act09-s01-c4",
            "kind": "INVARIANT",
            "label": "Inbound webhook raw-body SHA-256 deduplication",
            "detail": "Send the exact same signed inbound webhook body twice and prove the second delivery deduplicates safely without double-processing.",
            "howTo": [
              "Either click `Replay Duplicate Webhook` from the Sandbox Inspector (Act 8 Scene 8.4) or resend an exact signed Fake Rails webhook payload twice to Checkout Edge (`{{checkoutApi}}/api/v1/inbound/<gateway>/sandbox/<pathToken>`).",
              "Refresh `{{adminFront}}/transactions` → Inbound Webhooks tab and locate the duplicate event.",
              "Verify both deliveries share the identical raw-body SHA-256 digest and the merchant wallet was credited only ONCE."
            ],
            "expectedOutcome": "The second identical raw payload is detected by its SHA-256 hash as an idempotent duplicate and never double-credits or re-transitions the attempt."
          },
          {
            "id": "act09-s01-c5",
            "kind": "INVARIANT",
            "label": "`404 INBOUND_NOT_FOUND` anti-oracle error collapse on unknown targets",
            "detail": "POST inbound webhooks to an unknown gateway slug and to an unknown path token and confirm both return the exact same collapsed 404 response.",
            "howTo": [
              "Run the `curl` command below against Checkout Edge (`{{checkoutApi}}`) hitting both a nonexistent gateway slug and a real gateway slug with a nonexistent path token.",
              "Compare the HTTP status code and JSON body of both responses."
            ],
            "command": "curl -k -i -X POST \"{{checkoutApi}}/api/v1/inbound/nonexistent-gw/live/faketoken12345\" -H 'Content-Type: application/json' -d '{\"event\":\"test\"}' && echo '' && curl -k -i -X POST \"{{checkoutApi}}/api/v1/inbound/sadad/live/wrongtoken99999\" -H 'Content-Type: application/json' -d '{\"event\":\"test\"}'",
            "expectedOutcome": "Both calls return the exact same collapsed HTTP `404` with error code `INBOUND_NOT_FOUND`, revealing zero information about whether the gateway or token exists."
          },
          {
            "id": "act09-s01-c6",
            "kind": "INVARIANT",
            "label": "`SUPPORT` role server-side monetary amount redaction",
            "detail": "Sign in with a `SUPPORT`-role staff account and prove monetary LYD amounts are redacted in the raw API JSON response itself.",
            "howTo": [
              "Sign into Admin Portal (`{{adminFront}}`) in an incognito window as a `SUPPORT`-role user (create one via Admin → Staff if not already seeded).",
              "Open DevTools (`F12` → Network tab) and navigate to `{{adminFront}}/transactions`.",
              "Inspect the raw JSON response of `GET /api/v1/admin/transactions` and open one Transaction Detail dialog."
            ],
            "expectedOutcome": "The server API itself redacts monetary amounts for the `SUPPORT` role while keeping payment status, timestamps, and public attempt references visible."
          },
          {
            "id": "act09-s01-c7",
            "kind": "PARITY",
            "label": "Malformed UUID lookups return typed HTTP 400/404 instead of 500",
            "detail": "Verify requesting a malformed transaction or inbound-webhook UUID from Admin Edge returns a clean typed 400/404 response.",
            "howTo": [
              "Using your provisioned Admin account (`<ADMIN_EMAIL>` / `<ADMIN_PASSWORD>`), run the `curl` command below (or paste the URL in an authenticated browser tab) requesting `/transactions/not-a-uuid` and `/inbound-webhooks/not-a-uuid`.",
              "Verify both return structured HTTP `400` or `404` JSON errors rather than HTTP `500`."
            ],
            "command": "curl -k -s -c /tmp/admin-auth.txt -X POST \"{{adminApi}}/api/v1/admin/auth/login\" -H 'Content-Type: application/json' -d '{\"identifier\":\"<ADMIN_EMAIL>\",\"password\":\"<ADMIN_PASSWORD>\"}' >/dev/null && curl -k -i -b /tmp/admin-auth.txt \"{{adminApi}}/api/v1/admin/transactions/not-a-uuid\"",
            "expectedOutcome": "Malformed UUIDs return typed HTTP `400`/`404` JSON responses (never HTTP `500`), while valid transaction lookups match the documented 4-tab contract."
          }
        ],
        "apis": [
          "GET /api/v1/admin/transactions",
          "GET /api/v1/admin/transactions/:id",
          "GET /api/v1/admin/transactions/:id/step-logs",
          "GET /api/v1/admin/transactions/:id/retry-group",
          "GET /api/v1/admin/inbound-webhooks",
          "GET /api/v1/admin/inbound-webhooks/:id",
          "POST /api/v1/webhooks/inbound/:gatewaySlug"
        ],
        "workers": [
          "InboundInboxWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-seed-synthetic-compact",
          "cli-seed-sandbox-providers"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Cross-merchant transaction reads, step-log re-redaction, SHA-256 inbound deduplication, `404 INBOUND_NOT_FOUND` collapse, and `SUPPORT` amount redaction match the documented contract; invalid UUID path parameters return typed HTTP `400`/`404` errors.",
          "deviationIds": [
            "DEV-076"
          ]
        }
      },
      {
        "id": "act09-s02",
        "actId": "act-09",
        "sceneTitle": "Scene 9.2 · The Money-Step Retry Boundary",
        "title": "Triggering `UNKNOWN` & Proving the Money-Step Retry Boundary",
        "narrative": "You turn on Fake Rails chaos presets (`timeout_confirm`, `http_500`, and malformed HTTP 200) right after `pointOfNoReturn=true`. This proves the golden rule of payment engineering: once a money-moving bank debit crosses the wire and returns ambiguity, the attempt moves to `UNKNOWN`, locks the payment-link slot, NEVER auto-retries the debit, blocks checkout expiry (`ATTEMPT_EXPIRY_HELD_UNKNOWN`), runs read-only inquiry polling on `[5, 15, 30, 60, 120, 300]`s backoff, and escalates to P1 case `attempt.unknown:<id>`—while `InboundInboxWorker` cleanly retries transient `503 Retry-After: 30` events.",
        "portal": "fake-rails-front",
        "routePath": "/chaos",
        "persona": "Fake Rails Chaos Engineer & Operations Analyst",
        "requiredAuthorities": [
          "FAKE_RAILS_ADMIN",
          "TRANSACTION_READ",
          "OPERATOR_CASE_READ"
        ],
        "estimatedMinutes": 24,
        "beforeYouStart": [
          "Open Fake Rails Tester Portal at `{{fakeRailsFront}}` and sign in using your provisioned Fake Rails admin account.",
          "Navigate to the Chaos page (`{{fakeRailsFront}}/chaos`) in Tab A, keep Admin Portal (`{{adminFront}}/transactions` and `/operator-cases`) open in Tab B, and have 2–3 fresh single-use `sbx_*` payment links ready in Tab C.",
          "Remember: reset Fake Rails chaos back to `NONE` (healthy) when you finish Scene 9.2 or before running ad-hoc bank inquiry in Scene 9.3."
        ],
        "glossary": [
          {
            "term": "`UNKNOWN` Status (Money Uncertain)",
            "meaning": "A protective holding state entered when a bank times out or returns a 500/garbled response AFTER a debit was already sent. We do not know if the customer was charged, so we freeze retries and ask the bank read-only (`INQUIRE`) instead."
          },
          {
            "term": "Payment-Link Slot Lock",
            "meaning": "While an attempt is `UNKNOWN`, its payment link's usage slot stays reserved (`409` if someone tries paying again) so the shopper cannot accidentally pay twice."
          },
          {
            "term": "Inquiry Backoff Ladder (`[5, 15, 30, 60, 120, 300]`s)",
            "meaning": "Automatic read-only bank status checks scheduled at 5s, 15s, 30s, 60s, 120s, and 300s after an `UNKNOWN` outcome. If all 6 fail to get a clear answer, a P1 human case opens."
          },
          {
            "term": "`ATTEMPT_EXPIRY_HELD_UNKNOWN`",
            "meaning": "An audit event emitted when the expiry sweeper skips an `UNKNOWN` attempt whose checkout timer elapsed—proving we NEVER silently expire an uncertain debit."
          }
        ],
        "learning": {
          "whyItExists": "Blindly retrying a timed-out bank debit is the #1 cause of double-charging customers in payment systems. Moving to `UNKNOWN`, locking the link slot, and switching strictly to read-only status inquiries eliminates duplicate debits.",
          "underTheHood": "Right before sending a debit step marked `pointOfNoReturn=true`, the engine persists the boundary in PostgreSQL. On timeout, HTTP 500, or unparseable HTTP 200, it marks `moneyUncertain=true`, sets status `UNKNOWN`, keeps the slot locked, and schedules `PollWorker` (`[5, 15, 30, 60, 120, 300]`s). `ExpirySweeperWorker` refuses to expire `UNKNOWN` rows (`ATTEMPT_EXPIRY_HELD_UNKNOWN`).",
          "keyInvariants": [
            "A step marked `pointOfNoReturn=true` is NEVER automatically retried after a timeout, HTTP 500, or malformed HTTP 200.",
            "While an attempt is `UNKNOWN`, its single-use payment-link slot remains locked (`409`) so the shopper cannot pay twice.",
            "`ExpirySweeperWorker` never marks an `UNKNOWN` attempt `EXPIRED`; it keeps it `UNKNOWN` and logs `ATTEMPT_EXPIRY_HELD_UNKNOWN`.",
            "`PollWorker` runs read-only `INQUIRE` calls on `[5, 15, 30, 60, 120, 300]`s intervals and opens deduplicated P1 case `attempt.unknown:<id>` once exhausted.",
            "`InboundInboxWorker` handles transient lock/retry conflicts with `503 Retry-After: 30` / `RETRY_PENDING` without ever dropping an inbound webhook."
          ],
          "guideRefs": [
            "book-7-chapter-7.1",
            "book-7-chapter-7.2"
          ],
          "academyRefs": [
            "m5",
            "m9",
            "lab-incident-unknown"
          ],
          "watchOutFor": [
            "Note on `SOCKET_RESET` in Fake Rails: Fake Rails performs a genuine TCP socket reset (terminating the connection without sending an HTTP response), simulating a real bank switch crash.",
            "Do NOT clear Fake Rails chaos until check 5 has confirmed the inquiry schedule and `attempt.unknown:<id>` escalation—then reset chaos back to `NONE`."
          ]
        },
        "checks": [
          {
            "id": "act09-s02-c1",
            "kind": "UI_BUTTON",
            "label": "Inject `timeout_confirm` chaos in Fake Rails and verify zero auto-retry",
            "detail": "Enable confirm-timeout chaos in Fake Rails for Sadad/Edfali, submit an OTP confirm (`pointOfNoReturn=true`), and verify the attempt moves to `UNKNOWN` with exactly ONE outbound confirm call.",
            "howTo": [
              "In Fake Rails (`{{fakeRailsFront}}/chaos`), enable the `timeout_confirm` preset for `sadad` (or `edfali`) and save.",
              "Open a fresh single-use `sbx_*` checkout link (`{{checkoutFront}}/pay/<SBX_LINK_KEY>`), start a Sadad attempt with funded phone `0910000001`, enter the live OTP, and click Confirm.",
              "Wait for the timeout to trigger, then open `{{adminFront}}/transactions` and open the attempt's Step Logs tab.",
              "Count the number of outbound `confirm` calls and verify the merchant sandbox wallet balance did NOT change."
            ],
            "expectedOutcome": "Attempt enters `UNKNOWN`, Step Logs show strictly ONE outbound confirm call (zero automatic debit retry), and zero ledger entries post."
          },
          {
            "id": "act09-s02-c2",
            "kind": "INVARIANT",
            "label": "Inject `http_500` and malformed HTTP 200 after `pointOfNoReturn=true`",
            "detail": "Repeat the post-`pointOfNoReturn` fault test with both HTTP 500 and truncated/garbled HTTP 200 responses from Fake Rails.",
            "howTo": [
              "On `{{fakeRailsFront}}/chaos`, switch the confirm fault preset to `http_500` and run a fresh `sbx_*` Sadad OTP confirm with phone `0910000001`.",
              "Inspect the attempt in `/transactions`: confirm status is `UNKNOWN`, `moneyUncertain=true`, and only ONE confirm request was sent.",
              "Switch the confirm fault preset to malformed/truncated HTTP 200 JSON (or `SOCKET_RESET`), run another `sbx_*` confirm, and verify the exact same `UNKNOWN` + zero-retry behavior."
            ],
            "expectedOutcome": "Both `http_500` and malformed HTTP 200 mark `moneyUncertain=true`, transition the attempt to `UNKNOWN`, and never auto-retry the debit."
          },
          {
            "id": "act09-s02-c3",
            "kind": "INVARIANT",
            "label": "Single-use payment link stays locked (`409`) while attempt is `UNKNOWN`",
            "detail": "Try starting a second checkout payment on the exact same single-use link while its first attempt is in `UNKNOWN` status.",
            "howTo": [
              "Take the `<SBX_LINK_KEY>` from check 1 whose attempt is currently `UNKNOWN`.",
              "Open `{{checkoutFront}}/pay/<SBX_LINK_KEY>` in a fresh incognito tab AND run the `curl` command below attempting to initiate a new payment on that link.",
              "Verify the response refuses creating a second payment while the slot is reserved."
            ],
            "command": "curl -k -i -X POST \"{{checkoutApi}}/api/v1/pay/<SBX_LINK_KEY>/initiate\" -H 'Content-Type: application/json' -d '{\"railCode\":\"sadad\",\"fields\":{\"phone\":\"0910000001\"}}'",
            "expectedOutcome": "Core refuses the second attempt with HTTP `409` (slot reservation held) so the customer cannot double-pay while the bank outcome is uncertain."
          },
          {
            "id": "act09-s02-c4",
            "kind": "WORKER",
            "label": "`ExpirySweeperWorker` holds `UNKNOWN` attempts (`ATTEMPT_EXPIRY_HELD_UNKNOWN`)",
            "detail": "Confirm that once an `UNKNOWN` attempt passes its normal checkout expiry time, `ExpirySweeperWorker` leaves it `UNKNOWN` instead of expiring it.",
            "howTo": [
              "Wait for an `UNKNOWN` attempt's checkout expiry window to pass (or inspect `ExpirySweeperWorker` in Admin → System → Workers and the attempt's audit/timeline events on `/transactions`).",
              "Verify the attempt status remains `UNKNOWN` (NOT `EXPIRED`) and the link slot remains reserved.",
              "Check the attempt's audit/timeline log for the `ATTEMPT_EXPIRY_HELD_UNKNOWN` event."
            ],
            "expectedOutcome": "The attempt stays `UNKNOWN`, the link slot stays held, and `ATTEMPT_EXPIRY_HELD_UNKNOWN` is recorded cleanly in the audit trail."
          },
          {
            "id": "act09-s02-c5",
            "kind": "WORKER",
            "label": "`PollWorker` `[5, 15, 30, 60, 120, 300]`s backoff → P1 case `attempt.unknown:<id>`",
            "detail": "Verify the automatic inquiry schedule executes read-only status checks along the `[5, 15, 30, 60, 120, 300]`s ladder and opens P1 case `attempt.unknown:<id>` if chaos persists.",
            "howTo": [
              "Keep Fake Rails inquiry chaos active temporarily, then open `{{adminFront}}/operator-cases/inquiries`.",
              "Locate the inquiry schedule created for your `UNKNOWN` attempt and inspect its attempt count and backoff schedule (`5s, 15s, 30s, 60s, 120s, 300s`).",
              "Verify each scheduled tick fires read-only `INQUIRE` requests (never a second `confirm` debit) and that exhausting the ladder creates a single deduplicated P1 case `attempt.unknown:<attempt-id>` in `/operator-cases`."
            ],
            "expectedOutcome": "Read-only inquiries follow the `[5, 15, 30, 60, 120, 300]`s backoff schedule and escalate once exhausted into deduplicated P1 case `attempt.unknown:<id>`."
          },
          {
            "id": "act09-s02-c6",
            "kind": "WORKER",
            "label": "`InboundInboxWorker` transient `503 Retry-After: 30` and `RETRY_PENDING` recovery",
            "detail": "Verify that transient inbound webhook lock/processing errors return `503 Retry-After: 30` or queue as `RETRY_PENDING` and recover cleanly on worker retry.",
            "howTo": [
              "Open Admin → System → Workers and confirm `InboundInboxWorker` is active and healthy.",
              "Inspect `/transactions` → Inbound Webhooks tab for any `RETRY_PENDING` / retried webhook rows (or trigger an inbound webhook while an attempt row is transiently locked).",
              "Verify the worker retries queued events cleanly until `PROCESSED` without losing the webhook payload."
            ],
            "expectedOutcome": "Transient processing conflicts signal `503` with `Retry-After: 30` or mark the inbox row `RETRY_PENDING`, and `InboundInboxWorker` completes processing cleanly on retry."
          },
          {
            "id": "act09-s02-c7",
            "kind": "PARITY",
            "label": "Verify chaos presets, `409` slot-reservation conflicts & real TCP `SOCKET_RESET`",
            "detail": "Confirm Fake Rails chaos modes (including real TCP reset on `SOCKET_RESET`), pre-checked group slot locks (`409`), and per-step cursor persistence all behave cleanly end-to-end.",
            "howTo": [
              "Confirm your check 1–5 results: zero debit auto-retries after `pointOfNoReturn=true`, deterministic `409` conflict on locked link slots, and deduplicated P1 `attempt.unknown:<id>` escalation.",
              "Now return to `{{fakeRailsFront}}/chaos` and reset all chaos presets back to `NONE` (healthy) so Scene 9.3 ad-hoc bank inquiries succeed."
            ],
            "expectedOutcome": "All chaos modes, slot reservation locks (`409`), and `UNKNOWN` P1 escalations behave deterministically with zero double debits, and Fake Rails is reset to healthy for Scene 9.3."
          }
        ],
        "apis": [
          "POST /api/v1/fake-rails/chaos/preset",
          "POST /api/v1/pay/:linkKey/attempts/:attemptToken/confirm",
          "GET /api/v1/admin/transactions/:id",
          "GET /api/v1/admin/operator-cases/inquiries"
        ],
        "workers": [
          "ExpirySweeperWorker",
          "PollWorker",
          "InboundInboxWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "fr-chaos-preset",
          "fr-reset-accounts",
          "pg-reset-jobs-inquiries"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "The money-step retry boundary and `[5, 15, 30, 60, 120, 300]`s backoff ladder match the documented contract: transition errors use typed codes, group slot locks pre-check conflicts cleanly, per-step flow cursors persist atomically, and Fake Rails `SOCKET_RESET` performs a genuine TCP reset without an HTTP response.",
          "deviationIds": [
            "DEV-017",
            "DEV-018",
            "DEV-046",
            "DEV-075",
            "DEV-077"
          ]
        }
      },
      {
        "id": "act09-s03",
        "actId": "act-09",
        "sceneTitle": "Scene 9.3 · The 17-Type Operator Cases Workbench",
        "title": "Type-Aware Operator Cases Workbench & Gateway Inquiry Schedules",
        "narrative": "You populate all 17 operator case types using the showcase seeder and run the live Operations Desk: testing bulk Assign, bulk Change State, and bulk Inquire Gateway (behind safeguard card `sg-bulk-inquiry`), performing a fast single-actor `acknowledge`, resolving an `UNKNOWN` payment through two-person Maker-Checker approval (`sg-resolve-unknown` → `202 OPERATOR_CASE`), steering Gateway Inquiry Schedules (`Run Now`, `Retry`, `Cancel`) plus ad-hoc bank inquiry (`POST /attempts/:id/inquire`), and verifying automatic SLA priority escalation (`P3 → P2 → P1`).",
        "portal": "admin-front",
        "routePath": "/operator-cases",
        "persona": "Operations Analyst (OPERATOR) & Operations Checker (SUPER_ADMIN)",
        "requiredAuthorities": [
          "OPERATOR_CASE_READ",
          "OPERATOR_CASE_ASSIGN",
          "OPERATOR_CASE_RESOLVE",
          "ATTEMPT_INQUIRE",
          "APPROVAL_DECIDE"
        ],
        "estimatedMinutes": 24,
        "beforeYouStart": [
          "Make sure Fake Rails chaos (`{{fakeRailsFront}}/chaos`) has been reset back to `NONE` (healthy) so bank inquiries succeed in checks 5–6.",
          "Open two Admin Portal (`{{adminFront}}`) windows: Window A signed in using your provisioned Admin (Maker) account and Window B signed in using a separate Admin (Checker) account.",
          "Seed all 17 operator case types using the deployed binary command in check 1 (or Data Lab action `Backfill Operator Cases`)."
        ],
        "glossary": [
          {
            "term": "Type-Aware Operator Case (17 Types)",
            "meaning": "Every anomaly—from `attempt.unknown` and `kyb-infected` to `outbox.parked` and `link.slot_drift`—renders a tailored evidence panel and standard operating procedure (SOP) runbook (`RB-01`–`RB-05`) instead of raw JSON."
          },
          {
            "term": "Single-Actor Triage vs Four-Eyes Resolution",
            "meaning": "Acknowledging, assigning, or inquiring on a case is fast (single operator), whereas resolving an `UNKNOWN` money case ALWAYS requires two people (`202 OPERATOR_CASE` Maker-Checker) because it can move ledger funds."
          },
          {
            "term": "Ad-Hoc Gateway Inquiry (`POST /attempts/:id/inquire`)",
            "meaning": "An on-demand read-only status check sent straight to the bank to settle an `UNKNOWN` payment immediately once a bank outage clears."
          },
          {
            "term": "SLA Priority Escalation (`P3 → P2 → P1`)",
            "meaning": "`DeadlineWorker` watches case age and automatically bumps unaddressed overdue cases up from P3 to P2, and from P2 to P1, firing escalation alerts."
          }
        ],
        "learning": {
          "whyItExists": "Automated workers catch every anomaly, but real humans verifying bank-portal statements must decide uncertain money outcomes. Dedicated evidence panels, runbooks, and four-eyes controls turn chaotic incidents into repeatable operations.",
          "underTheHood": "Single-actor actions (`acknowledge`, `assign`, `inquire`) commit immediately with audit logs. Money-impacting resolutions (`resolve`) emit a `202` `OPERATOR_CASE` approval proposal; only after a separate Checker approves does the core engine transition the attempt, post balanced ledger entries (if `SUCCEEDED`), and close the case.",
          "keyInvariants": [
            "All 17 operator case types render structured type-aware evidence cards and runbooks without crashing.",
            "`acknowledge` completes immediately as one operator; resolving an `UNKNOWN` case (`sg-resolve-unknown`) ALWAYS returns HTTP `202` and enforces Maker ≠ Checker.",
            "`DeadlineWorker` escalates breached SLA cases deterministically (`P3 → P2 → P1`) without duplicating cases.",
            "Manual `Run Now` and `POST /api/v1/admin/attempts/:id/inquire` run read-only bank status checks and settle/unlock the link immediately when the bank gives a conclusive verdict."
          ],
          "guideRefs": [
            "book-2-chapter-2.2",
            "book-7-chapter-7.2"
          ],
          "academyRefs": [
            "m5",
            "m9",
            "lab-incident-unknown",
            "lab-runbook-drill"
          ],
          "watchOutFor": [
            "Keep at least one `UNKNOWN` attempt from Scene 9.2 untouched for check 4 (four-eyes resolution) and one for check 6 (ad-hoc bank inquiry).",
            "Confirm the Bulk Inquire safeguard card (`sg-bulk-inquiry`) warns about bank rate-limiting before executing."
          ]
        },
        "checks": [
          {
            "id": "act09-s03-c1",
            "kind": "ROUTE",
            "label": "Seed and inspect all 17 type-aware Operator Case types",
            "detail": "Run the showcase backfill command, filter `/operator-cases` by priority/state/type, and open representative cases across all 17 types.",
            "howTo": [
              "SSH into `{{serverHost}}` (`ssh <user>@{{serverHost}}`) and run the command below (which discovers the deployed `core-rs` binary and `DATABASE_URL` from `systemd`) — or trigger **Backfill Operator Cases** from UAT Studio Data Lab.",
              "Open `{{adminFront}}/operator-cases` in Window A (Admin Maker).",
              "Test filtering by Priority (`P1`, `P2`, `P3`), State (`OPEN`, `ACKNOWLEDGED`, `RESOLVED`), and Case Type.",
              "Click through representative cases across the seeded types to open `/operator-cases/:id` and verify each renders its type-specific evidence card, deduplication key, SLA timer, runbook (`RB-01`–`RB-05`), and entity deep link."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCORE_BIN=$(systemctl cat \"$UNIT\" | sed -n 's/^ExecStart=//p' | tail -n1 | awk '{print $1}')\nDB_CRED=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=DATABASE_URL://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nDB_URL=$([ -n \"$DB_CRED\" ] && sudo cat \"$DB_CRED\" || sudo grep -h '^DATABASE_URL=' \"$ENV_FILE\" 2>/dev/null | cut -d= -f2- | head -n1)\nDB_CA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-ca://p' | tail -n1)\nDB_CERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-cert://p' | tail -n1)\nDB_KEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-key://p' | tail -n1)\nsudo env DATABASE_URL=\"$DB_URL\" ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} \"$CORE_BIN\" cases backfill",
            "expectedOutcome": "Every populated case type opens cleanly with tailored context panels, deduplication keys, SLA countdowns, and working deep links (no raw JSON dumps or crashes)."
          },
          {
            "id": "act09-s03-c2",
            "kind": "DIALOG",
            "label": "Bulk toolbar — Bulk Assign, Bulk Change State & Bulk Inquire Gateway safeguard card",
            "detail": "Select multiple open cases on `/operator-cases` and run all three bulk toolbar actions, confirming the Bulk Inquire safeguard warning.",
            "howTo": [
              "On `{{adminFront}}/operator-cases`, check the selection boxes next to 2–3 open cases.",
              "Click Bulk Assign in the floating bulk toolbar, assign them to your Admin Maker account, and verify the succeeded/skipped summary toast.",
              "Click Bulk Change State to transition eligible cases cleanly.",
              "Select 2 payment-related cases and click Bulk Inquire Gateway: inspect the Bulk Inquire safeguard card warning about bank rate-limiting, confirm, and check the result summary."
            ],
            "expectedOutcome": "All three bulk actions report exact succeeded/skipped counts, update rows cleanly, and write audit records."
          },
          {
            "id": "act09-s03-c3",
            "kind": "UI_BUTTON",
            "label": "Single-actor `Acknowledge` on `/operator-cases/:id`",
            "detail": "Confirm an operator can acknowledge an open case immediately in one step without needing a second Checker.",
            "howTo": [
              "In Window A (Admin Maker), open an `OPEN` case at `{{adminFront}}/operator-cases/:id`.",
              "Click Acknowledge and watch the status badge and audit timeline."
            ],
            "expectedOutcome": "Case immediately moves to `ACKNOWLEDGED` (`200 OK`) with the operator's name and timestamp recorded—no Checker approval required."
          },
          {
            "id": "act09-s03-c4",
            "kind": "DIALOG",
            "label": "Four-eyes `Resolve` (`sg-resolve-unknown`) → HTTP 202 `OPERATOR_CASE` approval",
            "detail": "Propose resolving an `attempt.unknown:<id>` case as Maker, verify Maker self-approval is blocked, then approve as Checker to execute resolution.",
            "howTo": [
              "In Window A (Admin Maker), open your `attempt.unknown:<id>` case from Scene 9.2.",
              "Click Resolve, pick the verified bank verdict (`SUCCEEDED` or `FAILED`), enter bank evidence notes (`Verified in bank settlement portal ref #8821`), confirm the Resolve Unknown safeguard card, and submit.",
              "Verify DevTools Network shows HTTP `202` creating a pending `OPERATOR_CASE` approval, and confirm Window A cannot self-approve it.",
              "Switch to Window B (Admin Checker), open the same `/operator-cases/:id` (or `/approvals`), approve the proposal, and verify the attempt status, ledger posting (if `SUCCEEDED`), and case `RESOLVED` state."
            ],
            "expectedOutcome": "Maker gets HTTP `202` and cannot self-approve (`403`); Checker approval executes the attempt resolution, posts balanced ledger entries if `SUCCEEDED`, and closes the case."
          },
          {
            "id": "act09-s03-c5",
            "kind": "UI_BUTTON",
            "label": "Gateway Inquiry Schedules (`/operator-cases/inquiries`) — Run Now, Retry & Cancel",
            "detail": "Steer active, exhausted, and superseded gateway inquiry schedules directly from `/operator-cases/inquiries`.",
            "howTo": [
              "Open `{{adminFront}}/operator-cases/inquiries` in Window A.",
              "On a pending inquiry schedule, click Run Now and confirm an immediate read-only inquiry executes.",
              "On an exhausted schedule, click Retry and confirm the backoff schedule re-arms cleanly.",
              "On a superseded/unneeded test schedule, click Cancel and confirm polling stops cleanly."
            ],
            "expectedOutcome": "`Run Now` triggers an immediate inquiry, `Retry` re-arms backoff, and `Cancel` cleanly halts further polling with audit entries."
          },
          {
            "id": "act09-s03-c6",
            "kind": "API",
            "label": "Ad-hoc gateway inquiry (`POST /api/v1/admin/attempts/:id/inquire`)",
            "detail": "With Fake Rails healthy again, trigger a synchronous read-only bank inquiry on a remaining `UNKNOWN` attempt to resolve it automatically.",
            "howTo": [
              "Ensure Fake Rails scenarios (`{{fakeRailsFront}}/scenarios`) are reset to a healthy baseline (no active injected faults).",
              "Grab the UUID (`<UNKNOWN_ATTEMPT_ID>`) of a remaining `UNKNOWN` attempt from Scene 9.2.",
              "Either click Inquire Gateway on its `/transactions` or `/operator-cases` page, OR run the `curl` command below against Admin Edge (`{{adminApi}}`).",
              "Refresh the attempt and its payment link to confirm the attempt transitioned out of `UNKNOWN` and unlocked/committed the link slot."
            ],
            "command": "CSRF=$(awk '$6==\"pg_csrf\"{print $7}' /tmp/admin-auth.txt) && curl -k -i -b /tmp/admin-auth.txt ${CSRF:+-H \"x-pg-csrf: $CSRF\"} -X POST \"{{adminApi}}/api/v1/admin/attempts/<UNKNOWN_ATTEMPT_ID>/inquire\" -H 'Content-Type: application/json' -d '{}'",
            "expectedOutcome": "Core synchronously queries Fake Rails, receives the authoritative verdict, transitions the attempt out of `UNKNOWN`, and unlocks or commits the payment-link slot cleanly."
          },
          {
            "id": "act09-s03-c7",
            "kind": "WORKER",
            "label": "`DeadlineWorker` automatic SLA priority escalation (`P3 → P2 → P1`)",
            "detail": "Verify `DeadlineWorker` monitors case SLA deadlines and escalates overdue cases deterministically from P3 to P2 and from P2 to P1.",
            "howTo": [
              "Open Admin Portal → System → Workers and verify `DeadlineWorker` is running with healthy recent ticks.",
              "Open `/operator-cases` and inspect cases that have SLA escalation history (or filter by `P1`/`P2` and open their Activity/Audit timeline).",
              "Verify escalations bump priority cleanly without creating duplicate case records and emit operator notices."
            ],
            "expectedOutcome": "Overdue cases escalate deterministically (`P3 → P2 → P1`) with audit trails and escalation notices and zero duplicate cases."
          },
          {
            "id": "act09-s03-c8",
            "kind": "PARITY",
            "label": "Four-eyes `OPERATOR_CASE` financial resolution & audit trail verification",
            "detail": "Confirm the Checker-approved `OPERATOR_CASE` resolution from check 4 updated attempt state, double-entry ledger journals, and audit logs atomically.",
            "howTo": [
              "Open the resolved attempt from check 4 in `{{adminFront}}/transactions`.",
              "Verify the attempt status matches the Checker-approved verdict (`SUCCEEDED` or `FAILED`).",
              "If resolved as `SUCCEEDED`, check the merchant's wallet movements on `/wallets` to confirm exactly one balanced ledger journal posted; if `FAILED`, confirm zero ledger posting and link slot release."
            ],
            "expectedOutcome": "Attempt status, balanced ledger postings, case closure, and Maker/Checker audit records match the approved resolution atomically."
          }
        ],
        "apis": [
          "GET /api/v1/admin/operator-cases",
          "GET /api/v1/admin/operator-cases/:id",
          "POST /api/v1/admin/operator-cases/bulk-assign",
          "POST /api/v1/admin/operator-cases/bulk-state",
          "POST /api/v1/admin/operator-cases/bulk-inquire",
          "POST /api/v1/admin/operator-cases/:id/acknowledge",
          "POST /api/v1/admin/operator-cases/:id/resolve",
          "GET /api/v1/admin/operator-cases/inquiries",
          "POST /api/v1/admin/operator-cases/inquiries/:id/run-now",
          "POST /api/v1/admin/operator-cases/inquiries/:id/retry",
          "POST /api/v1/admin/operator-cases/inquiries/:id/cancel",
          "POST /api/v1/admin/attempts/:id/inquire"
        ],
        "workers": [
          "DeadlineWorker",
          "PollWorker",
          "OutboxNotificationWorker"
        ],
        "transcripts": [],
        "safeguardCards": [
          "sg-bulk-inquiry",
          "sg-resolve-unknown"
        ],
        "dataActionIds": [
          "cli-seed-case-showcase",
          "pg-reset-jobs-inquiries"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "All 17 operator case types, gateway inquiry schedules, `DeadlineWorker` SLA escalations, and four-eyes `OPERATOR_CASE` financial resolutions run natively in `core-rs`."
        }
      },
      {
        "id": "act09-s04",
        "actId": "act-09",
        "sceneTitle": "Scene 9.4 · Late Success, Mismatch & The Worker Fleet",
        "title": "Late Success, Amount Mismatch, Outbox Relay & Housekeeping Workers",
        "narrative": "Finally, you verify the gateway's deep self-healing machinery: a Late Success bank confirmation arriving after `FAILED`/`EXPIRED` (posting the ledger once AND opening a P2 `LATE_SUCCESS` case), a `+0.0500 LYD` amount-mismatch refusal under the Trusted Facts rule, `OutboxRelayWorker` updating daily stats read models + fanning out merchant webhooks + parking poison topics into `outbox.parked:<topic>`, `MerchantWebhookWorker`'s 8-retry parking and 5-day auto-disable, `ConsistencyAuditWorker`'s `link.slot_drift` detection, and `ExpiryHousekeepingWorker`'s 6 bounded cleanup passes.",
        "portal": "admin-front",
        "routePath": "/operator-cases",
        "persona": "Operations Analyst (OPERATOR) & Platform Engineer",
        "requiredAuthorities": [
          "OPERATOR_CASE_READ",
          "SYSTEM_WORKER_READ",
          "TRANSACTION_READ"
        ],
        "estimatedMinutes": 24,
        "beforeYouStart": [
          "Sign in to Admin Portal (`{{adminFront}}`) using your provisioned Admin (Maker) account and open `/operator-cases` in Tab A and System → Workers (`/system/workers`) in Tab B.",
          "Sign in to Merchant Portal (`{{merchantFront}}/portal/developers/webhooks`) in Tab C so you can watch webhook delivery retries and parking in check 6.",
          "Keep Fake Rails (`{{fakeRailsFront}}`) open in Tab D for Late Success and `+0.0500 LYD` amount-mismatch simulation."
        ],
        "glossary": [
          {
            "term": "Late Success (`LATE_SUCCESS`)",
            "meaning": "When a bank confirms a customer's money actually settled AFTER Checkout already marked the attempt `FAILED` or `EXPIRED`. The gateway posts the ledger accurately once AND opens a P2 case so Operations can alert the merchant/customer."
          },
          {
            "term": "Trusted Facts Rule",
            "meaning": "Before crediting any wallet, the gateway cross-checks the bank's reported currency and amount against the original authoritative attempt. Even a `+0.0500 LYD` discrepancy blocks auto-settlement."
          },
          {
            "term": "Transactional Outbox (`OutboxRelayWorker`)",
            "meaning": "Writing outbound events into `outbox_events` inside the exact same SQL transaction as the payment/ledger write so dashboard stats and merchant webhooks are guaranteed never to be lost on a crash."
          },
          {
            "term": "Parked Event / Parked Webhook",
            "meaning": "A repeatedly failing outbox message or merchant webhook (after 8 exponential retries) moved aside into `PARKED` status so it never clogs healthy traffic and can be redelivered later."
          },
          {
            "term": "Slot Drift (`link.slot_drift`)",
            "meaning": "A mismatch between a payment link's reserved/used slot counter and its actual attempts in the database, detected automatically by `ConsistencyAuditWorker`."
          }
        ],
        "learning": {
          "whyItExists": "Real-world banks settle asynchronously, sometimes minutes after a checkout expires or with penny discrepancies. Transactional outbox relay, bounded webhook retries, consistency audits, and safe housekeeping keep money, dashboards, and merchant integrations accurate without human babysitting.",
          "underTheHood": "`OutboxRelayWorker` processes `attempt.transitioned` events with adaptive polling delay, updating `rm_merchant_daily_stats` and `rm_route_daily_volumes` inside the same relay transaction while fanning out merchant webhooks. `ConsistencyAuditWorker` checks invariants like `link.slot_drift`, and `ExpiryHousekeepingWorker` runs 6 bounded cleanup passes using IANA timezone rules without ever deleting financial ledger or audit records.",
          "keyInvariants": [
            "Late Success (`FAILED`/`EXPIRED` → `SUCCEEDED`) commits one balanced ledger entry AND automatically opens P2 case `LATE_SUCCESS`.",
            "Trusted Facts rule: a bank confirmation claiming `+0.0500 LYD` extra (or less) is NEVER auto-posted as a clean settlement.",
            "Failing merchant webhooks retry 8 times with exponential backoff before moving to `PARKED`; endpoints broken continuously for 5 days auto-disable with a merchant notice.",
            "`ConsistencyAuditWorker` detects and surfaces `link.slot_drift` whenever reserved/used link counters disagree with actual attempt rows.",
            "`ExpiryHousekeepingWorker` executes all 6 bounded cleanup passes without deleting financial ledger or immutable audit rows."
          ],
          "guideRefs": [
            "book-4-chapter-4.2",
            "book-7-chapter-7.1",
            "book-7-chapter-7.2"
          ],
          "academyRefs": [
            "m5",
            "m6",
            "m9"
          ],
          "watchOutFor": [
            "Make sure you verify the live worker heartbeats in Admin → System → Workers (`GET /api/v1/admin/system/workers`) across all 4 workers named in this scene."
          ]
        },
        "checks": [
          {
            "id": "act09-s04-c1",
            "kind": "INVARIANT",
            "label": "Late Success (`FAILED`/`EXPIRED` → `SUCCEEDED`) credits once & opens P2 `LATE_SUCCESS` case",
            "detail": "Confirm that when a bank reports a late settlement on an already failed/expired attempt, the ledger posts cleanly once and a P2 `LATE_SUCCESS` case opens.",
            "howTo": [
              "Start a sandbox attempt on a `sbx_*` link and let it reach `FAILED` (e.g., via Reject or wrong OTP lockout) or `EXPIRED`.",
              "From Fake Rails (`{{fakeRailsFront}}`) or the Sandbox Inspector, deliver an authoritative signed bank confirmation webhook proving the funds actually settled for that attempt.",
              "Check `/transactions` (confirm status is now `SUCCEEDED` with one balanced ledger entry) and `/operator-cases` (filter for `LATE_SUCCESS`)."
            ],
            "expectedOutcome": "Attempt transitions cleanly via the Late Success path, exactly one balanced ledger entry posts, and a P2 `LATE_SUCCESS` operator case opens automatically."
          },
          {
            "id": "act09-s04-c2",
            "kind": "INVARIANT",
            "label": "`+0.0500 LYD` amount-mismatch refusal under the Trusted Facts rule",
            "detail": "Deliver a bank confirmation reporting `expectedAmount + 0.0500 LYD` and prove the gateway refuses to auto-credit the merchant wallet.",
            "howTo": [
              "Start a fresh `sbx_*` checkout attempt (e.g., `20.000 LYD`) and note the merchant sandbox wallet balance.",
              "Trigger `Approve +0.0500` in the Sandbox Checkout Inspector (or send a signed Fake Rails webhook reporting `20.0500 LYD`).",
              "Verify the wallet balance did NOT increase, then open `{{adminFront}}/operator-cases` to inspect the discrepancy case showing exact expected (`20.0000`) vs reported (`20.0500`) decimal figures."
            ],
            "expectedOutcome": "Engine rejects auto-settlement, posts zero mismatched ledger entries, and opens an operator discrepancy case showing exact expected vs reported decimal LYD amounts."
          },
          {
            "id": "act09-s04-c3",
            "kind": "WORKER",
            "label": "`OutboxRelayWorker` updates daily stats read models and fans out merchant webhooks",
            "detail": "Complete a payment and verify `OutboxRelayWorker` updates both merchant/route daily stats and queues the outbound merchant webhook delivery within seconds.",
            "howTo": [
              "Note the current totals on Merchant Portal Dashboard (`{{merchantFront}}/portal/dashboard`) and Admin Portal route volumes.",
              "Complete one `25.000 LYD` payment via Checkout (`{{checkoutFront}}/pay/<SBX_LINK_KEY>`).",
              "Within 5 seconds, refresh the Merchant Dashboard, Admin route stats, and `/portal/developers/webhooks` → Deliveries log."
            ],
            "expectedOutcome": "Merchant daily stats (`rm_merchant_daily_stats`) and route daily volumes (`rm_route_daily_volumes`) increment atomically and the outbound merchant webhook delivery queues within seconds."
          },
          {
            "id": "act09-s04-c4",
            "kind": "PARITY",
            "label": "Transactional read-model projection & adaptive outbox drain cadence verification",
            "detail": "Confirm `OutboxRelayWorker` acknowledges `attempt.transitioned` and writes daily read-model projections inside the same relay transaction while draining bursts adaptively.",
            "howTo": [
              "Open Admin Portal → System → Workers (`GET /api/v1/admin/system/workers`) and locate `OutboxRelayWorker`.",
              "Run two payments back-to-back and verify outbox backlog drops promptly back to `0` (adaptive drain delay speeds up when events are queued) and dashboard daily totals match transaction sums exactly."
            ],
            "expectedOutcome": "`OutboxRelayWorker` drains queued `attempt.transitioned` events quickly with adaptive delay, updating daily stats projections atomically inside the relay transaction."
          },
          {
            "id": "act09-s04-c5",
            "kind": "WORKER",
            "label": "Poison outbox event parks cleanly and opens `outbox.parked:<topic>` case",
            "detail": "Confirm an unprocessable outbox event exceeding max relay retries moves to `PARKED` without blocking healthy events and creates `outbox.parked:<topic>`.",
            "howTo": [
              "Open `{{adminFront}}/operator-cases` and search/filter for `outbox.parked` (populated via `cases backfill` or a simulated poison outbox event).",
              "Verify the case key follows `outbox.parked:<topic>` and displays the failed topic, retry count, and diagnostic context.",
              "Complete a normal payment afterward to confirm healthy outbox topics continue relaying unaffected."
            ],
            "expectedOutcome": "Poison events park cleanly without head-of-line blocking healthy topics, and `outbox.parked:<topic>` surfaces clearly in `/operator-cases`."
          },
          {
            "id": "act09-s04-c6",
            "kind": "WORKER",
            "label": "`MerchantWebhookWorker` 8 exponential retries → `PARKED` & 5-day auto-disable",
            "detail": "Point a sandbox webhook endpoint at an HTTP 500 receiver and verify exponential retry tracking, parking after 8 attempts, manual Redeliver eligibility, and 5-day auto-disable behavior.",
            "howTo": [
              "In Merchant Portal (`{{merchantFront}}/portal/developers/webhooks`), add a sandbox webhook endpoint pointing to an unreachable or HTTP 500 test URL and click Send Test Event.",
              "Open the Deliveries tab and observe `MerchantWebhookWorker` recording failure status, HTTP error details, and increasing exponential backoff retry timestamps.",
              "Verify the worker configuration/status in Admin → System → Workers confirms parking after 8 retries (`PARKED`, still eligible for manual Redeliver) and automatic endpoint disable after 5 continuous days of failure with merchant notice."
            ],
            "expectedOutcome": "Failing deliveries retry with exponential backoff up to 8 attempts before moving to `PARKED` (eligible for manual Redeliver), and endpoints failing for 5 days auto-disable with a notification."
          },
          {
            "id": "act09-s04-c7",
            "kind": "WORKER",
            "label": "`ConsistencyAuditWorker` detects and surfaces `link.slot_drift`",
            "detail": "Verify `ConsistencyAuditWorker` runs healthy periodic sweeps checking payment-link reserved/completed slot counts against actual attempts and surfaces `link.slot_drift` discrepancies.",
            "howTo": [
              "Open Admin Portal → System → Workers and verify `ConsistencyAuditWorker` shows healthy recent ticks and zero crashes.",
              "In `/operator-cases`, filter for `link.slot_drift` (seeded via `cases backfill`) and open the case to confirm it displays expected vs actual slot counts and the linked payment link."
            ],
            "expectedOutcome": "`ConsistencyAuditWorker` sweeps cleanly and surfaces any reserved/completed counter divergence as a `link.slot_drift` operator case (or safely repairs it when repair mode is enabled)."
          },
          {
            "id": "act09-s04-c8",
            "kind": "WORKER",
            "label": "`ExpiryHousekeepingWorker` 6 bounded cleanup passes without touching ledger/audit",
            "detail": "Verify `ExpiryHousekeepingWorker` runs all 6 bounded cleanup passes (OTP/MFA challenges, stale invites, expired links, expired POS pairings, expired sessions/idempotency keys, expired approval proposals) while never deleting financial or audit rows.",
            "howTo": [
              "Open Admin Portal → System → Workers (`{{adminFront}}/system/workers`) and locate `ExpiryHousekeepingWorker`.",
              "Confirm it reports healthy ticks with bounded batch metrics and zero lock-timeout errors.",
              "Optionally SSH into `{{serverHost}}` (`ssh <user>@{{serverHost}}`) and run the `journalctl` command below to confirm clean worker execution."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager -n 100",
            "expectedOutcome": "All 6 bounded cleanup passes run cleanly with IANA timezone awareness, zero lock contention, and zero mutations to financial ledger or immutable audit tables."
          }
        ],
        "apis": [
          "POST /api/v1/webhooks/inbound/:gatewaySlug",
          "GET /api/v1/admin/operator-cases",
          "GET /api/v1/admin/system/workers",
          "GET /api/v1/merchant/developers/webhooks/:id/deliveries"
        ],
        "workers": [
          "OutboxRelayWorker",
          "MerchantWebhookWorker",
          "ConsistencyAuditWorker",
          "ExpiryHousekeepingWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "fr-chaos-preset",
          "pg-reset-webhooks-notifs",
          "pg-reset-jobs-inquiries",
          "cli-live-shadow-smoke"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "`OutboxRelayWorker` acknowledges `attempt.transitioned` and updates `rm_merchant_daily_stats` and `rm_route_daily_volumes` inside the same relay transaction, uses adaptive polling delay to drain busy queues faster, and runs housekeeping/consistency sweeps with full IANA timezone support.",
          "deviationIds": [
            "DEV-036",
            "DEV-037",
            "DEV-078"
          ]
        }
      }
    ]
  },
  {
    "id": "act-10",
    "number": 10,
    "title": "Balancing the Books — Pricing Controls, Append-Only Double-Entry Ledger, 16-Way Shards & Reconciliation",
    "subtitle": "Commission profiles, velocity rules, PostgreSQL append-only double-entry ledger proofs, 16-way account sharding with zero drift, and partner bank statement reconciliation",
    "chapterTag": "Act 10 · Finance & Double-Entry Ledger",
    "storyPrologue": "Al-Noor Tech's Tripoli showroom and online checkout are now taking live Libyan Dinar (LYD) and US Dollar (USD) payments across Sadad, Tadawul, MobiCash, and Card rails — and surviving peak-hour bank outages cleanly. Before a single dirham leaves the platform as a merchant bank payout, Finance Director Huda Al-Fitouri and Treasury Analyst Omar Al-Zintani must prove four financial guarantees: every fee rule is approved by two people, every dirham balances across all 11 General Ledger account categories, high-traffic 16-way sharded accounts handle load with 0.0000 balance drift, and partner clearing statements match the ledger down to the third decimal place.",
    "storyEpilogue": "Every fee tier is versioned under four-eyes approval, PostgreSQL database triggers reject any attempt to edit or delete posted ledger rows, all 16-way sharded hot accounts reconcile at 0.0000 drift across currencies, and partner clearing statements match the books with automatic settlement sweeps and capped exception queues. The books are sealed and ready for Al-Noor Tech's first bank payout, customer refund, and chargeback defense in Act 11.",
    "personas": [
      "Huda Al-Fitouri (Finance Director — FINANCE)",
      "Omar Al-Zintani (Treasury Analyst — FINANCE)",
      "Nadia Al-Werfalli (Operations Lead — OPERATOR)",
      "Salma Ben-Ali (Security Admin — SECURITY_ADMIN)"
    ],
    "estimatedMinutes": 110,
    "steps": [
      {
        "id": "act10-s01",
        "actId": "act-10",
        "sceneTitle": "Scene 10.1 · Pricing & Velocity Controls",
        "title": "Pricing Controls — Commission Profiles & Velocity Rules",
        "narrative": "Al-Noor Tech negotiates a tiered commission schedule for its high-volume Tripoli web checkout while Finance installs per-merchant and per-rail spending limits (velocity rules) to stop runaway card testing. You will draft both a tiered commission schedule and a velocity rule, inspect their version histories, verify that expiring or deactivating a live rule requires a second admin to approve, and check how Redis rate counters behave if Redis briefly goes offline.",
        "portal": "admin-front",
        "routePath": "/finance/pricing",
        "persona": "Huda Al-Fitouri (Finance Director — Maker) + Independent Finance Checker",
        "requiredAuthorities": [
          "commission.propose",
          "velocity.propose",
          "profit.read",
          "liquidity.read"
        ],
        "estimatedMinutes": 25,
        "beforeYouStart": [
          "Confirm your target environment's URLs and hosts are configured in UAT Studio's Run Settings and that the deployed Admin Portal (`{{adminFront}}`) is reachable.",
          "Sign in to the Admin Portal at `{{adminFront}}` using a Finance Maker admin account provisioned for your target environment. Check your email or test mail inbox (`{{maildev}}`) if MFA or one-time login codes are delivered there.",
          "Open a second private/incognito browser window signed in to `{{adminFront}}` using an independent Finance Checker admin account provisioned for your environment so you can approve four-eyes requests without logging out.",
          "If no merchants or sample pricing rows exist yet, run the Sandbox Demo Merchant Seed (`sbx-seed-demo`) or Compact Synthetic Seeder (`cli-seed-synthetic-compact`) from the Data Lab first."
        ],
        "glossary": [
          {
            "term": "Commission Profile",
            "meaning": "A versioned fee rule defining how much the gateway charges on each payment (flat fee, percentage, or volume tiers), plus minimum/maximum caps and who pays the fee (merchant, customer surcharge, or split)."
          },
          {
            "term": "Velocity Rule",
            "meaning": "A fraud and exposure limit that caps how many payments or how much total money can pass through a merchant or payment rail within a rolling time window."
          },
          {
            "term": "Maker-Checker (Four-Eyes Approval)",
            "meaning": "A dual-control rule where one staff member (the Maker) proposes a sensitive change and a different authorized staff member (the Checker) must review and approve it before it takes effect."
          },
          {
            "term": "LYD & Dirhams",
            "meaning": "Libyan Dinar (LYD) uses 3 decimal places because 1.000 LYD equals 1,000 dirhams. The database stores 4 decimal places using exact decimal math — never floating-point numbers."
          },
          {
            "term": "Redis Velocity Failure Policy",
            "meaning": "The setting that decides what checkout does if Redis is unreachable: `local-fallback` (default, counts in local process memory), `fail-open` (lets payments continue without velocity checks), or `fail-closed` (blocks payments until Redis returns)."
          }
        ],
        "learning": {
          "whyItExists": "Pricing profiles directly control platform revenue and customer surcharges, while velocity rules cap financial damage if a stolen card or leaked API key is abused. Because loosening either control creates immediate revenue or fraud risk, both are stored as immutable versioned records protected by four-eyes approval.",
          "underTheHood": "Commission profiles support flat, percentage, and tiered bracket formulas with minimum/maximum caps, fee-bearer options (merchant, payer, or split), rounding rules, and merchant or application scoping. Expiring an active commission profile or deactivating a live velocity rule never edits the live database row directly: the backend returns HTTP 202 with a pending approval request. During checkout, the payment guard pipeline tracks rolling velocity windows in Redis; if Redis is unavailable, `REDIS_VELOCITY_FAILURE_POLICY` defaults to in-memory per-node fallback so a brief cache blip does not halt live payments unless operators explicitly choose fail-closed.",
          "keyInvariants": [
            "All fee math uses exact decimal arithmetic — never floating-point — and honors 3-decimal LYD dirham rounding.",
            "Expiring a live commission profile or deactivating a live velocity rule always returns HTTP 202 Pending Approval and enforces maker ≠ checker.",
            "Velocity counting is a risk control, not a ledger invariant: `local-fallback` keeps payments moving during a short Redis outage unless operators intentionally select `fail-closed`."
          ],
          "guideRefs": [
            "b08-05",
            "b03-13",
            "b04-03"
          ],
          "academyRefs": [
            "m6",
            "l-m6-1",
            "l-m6-2"
          ],
          "watchOutFor": [
            "Tiered fee brackets must be contiguous with no gaps, overlapping ranges, or negative numbers.",
            "Under `local-fallback`, per-node in-memory counters reset if the backend restarts and are not shared across multiple server replicas."
          ]
        },
        "checks": [
          {
            "id": "act10-s01-c1",
            "kind": "ROUTE",
            "label": "Open the Pricing page and confirm Commission Profiles & Velocity Rules load",
            "detail": "Verify that both pricing tabs render cleanly with seeded records, status filters, and merchant/rail scope badges.",
            "howTo": [
              "In the Admin Portal (`{{adminFront}}`), open the left sidebar under Finance and click Pricing (or visit `{{adminFront}}/finance/pricing`).",
              "Inspect the Commission Profiles tab and toggle the status filter between Active and Expired.",
              "Click the Velocity Rules tab and confirm seeded velocity limits appear with currency, window, and scope badges.",
              "Open your browser DevTools Console and Network tab to confirm there are no 4xx/5xx errors."
            ],
            "expectedOutcome": "Both `GET /v1/admin/commission-profiles` and `GET /v1/admin/velocity-rules` return HTTP 200 and display existing records with zero console errors."
          },
          {
            "id": "act10-s01-c2",
            "kind": "DIALOG",
            "label": "Draft flat, percentage, and tiered commission schedules",
            "detail": "Test the New Commission Profile dialog across all three pricing modes and submit a tiered schedule for approval.",
            "howTo": [
              "On the Commission Profiles tab, click New Commission Profile.",
              "Switch the calculation mode through Flat, Percentage, and Tiered to verify the form fields adapt for each mode.",
              "In Tiered mode, deliberately enter an overlapping bracket (for example `0–100` and `50–500`) and confirm the form blocks it with a validation error.",
              "Fix the brackets to contiguous LYD ranges (for example `0.000–1000.000` at 2.0%, `1000.001+` at 1.5%), set a minimum/maximum fee, choose Fee Bearer (Merchant, Payer, or Split), scope it to your demo merchant, and click Submit."
            ],
            "expectedOutcome": "Overlapping or invalid decimal brackets are rejected in the form; submitting valid tiers calls `POST /v1/admin/commission-profiles` and returns HTTP 202 with a pending Commission Profile approval request."
          },
          {
            "id": "act10-s01-c3",
            "kind": "UI_BUTTON",
            "label": "Inspect commission version history and request profile expiration",
            "detail": "Confirm prior pricing versions are preserved in history and that expiring an active profile queues four-eyes approval.",
            "howTo": [
              "Locate an active commission profile in the table and click History.",
              "Review the chronological list of effective windows, creator details, and approver timestamps, then close the modal.",
              "Click Expire Profile on the active row, enter a clear business justification (for example: 'Replacing with Q4 tiered schedule'), and confirm.",
              "Refresh the table and check whether the profile is still active while awaiting approval."
            ],
            "expectedOutcome": "The History modal shows immutable version history; Expire Profile returns HTTP 202 Pending Approval and keeps the current profile active until the Checker approves."
          },
          {
            "id": "act10-s01-c4",
            "kind": "DIALOG",
            "label": "Create a scoped velocity rule for LYD payments",
            "detail": "Configure a rolling count and cumulative amount ceiling for a merchant or payment rail.",
            "howTo": [
              "Switch to the Velocity Rules tab on `/finance/pricing` and click New Velocity Rule.",
              "Select currency `LYD`, set a short window (for example 10 minutes), enter a max transaction count (for example `3`) and a max cumulative amount (for example `5000.000`), and scope it to your demo merchant or Sadaad rail.",
              "Try submitting a negative count or non-numeric amount first to confirm validation rejects it, then submit the valid rule."
            ],
            "expectedOutcome": "`POST /v1/admin/velocity-rules` validates integer counts and decimal amounts cleanly and either creates or queues approval for the new velocity rule."
          },
          {
            "id": "act10-s01-c5",
            "kind": "UI_BUTTON",
            "label": "Inspect velocity rule history and request rule deactivation",
            "detail": "Confirm that turning off an active fraud velocity limit requires a written reason and independent approval.",
            "howTo": [
              "Click History on an active velocity rule and confirm prior versions and effective dates are shown.",
              "Click Deactivate Rule on the active row, provide a mandatory reason (for example: 'Raising ceiling after merchant volume review'), and confirm.",
              "Confirm the rule remains listed as active until a second admin approves the deactivation."
            ],
            "expectedOutcome": "Deactivating a live velocity rule returns HTTP 202 with a pending Velocity Rule approval request, and the rule continues enforcing limits until approved."
          },
          {
            "id": "act10-s01-c6",
            "kind": "INVARIANT",
            "label": "Verify Redis velocity counters and failure-policy behavior",
            "detail": "Prove that rolling velocity limits count accurately in Redis and obey the configured failure policy if Redis becomes unreachable.",
            "howTo": [
              "From your operator workstation / repo checkout, run the backend velocity unit/integration tests below to verify Redis window counting alongside `local-fallback`, `fail-open`, and `fail-closed` policies.",
              "Check the test output to confirm that exceeding the rolling count/amount blocks new attempts, `local-fallback` continues counting in memory when Redis is down, `fail-open` allows attempts, and `fail-closed` rejects with a velocity-unavailable error."
            ],
            "command": "cd backend-rs && cargo test --workspace velocity",
            "expectedOutcome": "All velocity tests pass: Redis accurately tracks rolling windows, and each failure policy (`local-fallback`, `fail-open`, `fail-closed`) behaves exactly as documented."
          },
          {
            "id": "act10-s01-c7",
            "kind": "PARITY",
            "label": "Approve pending commission and velocity requests as a second admin",
            "detail": "Complete the four-eyes cycle in the Checker window and verify both rules transition state cleanly with audit records.",
            "howTo": [
              "Switch to your private browser window signed in as the independent Finance Checker and open `{{adminFront}}/approvals`.",
              "Open the pending Commission Profile approval, review the before/after diff, complete the confirmation checklist, and click Approve.",
              "Repeat for the pending Velocity Rule approval.",
              "Return to `{{adminFront}}/finance/pricing` and verify both changes are now active/expired as approved."
            ],
            "expectedOutcome": "Both approvals execute natively on `core-rs`, update the pricing/velocity tables atomically, and record immutable audit entries."
          }
        ],
        "apis": [
          "GET /v1/admin/commission-profiles",
          "POST /v1/admin/commission-profiles",
          "POST /v1/admin/commission-profiles/:id/expire",
          "GET /v1/admin/velocity-rules",
          "POST /v1/admin/velocity-rules",
          "POST /v1/admin/velocity-rules/:id/deactivate"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "sbx-seed-demo",
          "cli-seed-synthetic-compact",
          "cli-live-shadow-smoke"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Commission profile routes, velocity rule routes, Redis velocity failure policies, and four-eyes approval execution run natively on `core-rs`."
        }
      },
      {
        "id": "act10-s02",
        "actId": "act-10",
        "sceneTitle": "Scene 10.2 · The Append-Only Double-Entry Ledger",
        "title": "Double-Entry Journal Entries & Append-Only Ledger Proofs",
        "narrative": "Treasury Analyst Omar opens the Journal Entries screen to audit how payments, surcharges, AML holds, refunds, and merchant payouts are booked across the chart of accounts. You will inspect side-by-side T-accounts, drill into an individual General Ledger account, prove directly in PostgreSQL 18 that tampering with posted journal rows is blocked by database triggers, and check monthly partition health.",
        "portal": "admin-front",
        "routePath": "/finance/journal-entries",
        "persona": "Omar Al-Zintani (Treasury Analyst — FINANCE) + Salma Ben-Ali (Security Admin — Database Auditor)",
        "requiredAuthorities": [
          "profit.read",
          "liquidity.read"
        ],
        "estimatedMinutes": 30,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings and at least one payment or synthetic dataset is populated (run `cli-seed-synthetic-compact` or `sbx-seed-history` from Data Lab if the ledger is empty).",
          "Sign in to the Admin Portal at `{{adminFront}}` using a Finance / Treasury Analyst admin account provisioned for your environment.",
          "Have SSH access to the deployed server (`ssh <user>@{{serverHost}}`) with `sudo` privileges so you can run the rolled-back PostgreSQL append-only proof and the dry-run partition check against the deployed `core-rs` service."
        ],
        "glossary": [
          {
            "term": "Double-Entry Ledger",
            "meaning": "An accounting system where every financial event posts at least two lines whose total debits exactly equal total credits per currency, making silent money creation or loss impossible."
          },
          {
            "term": "General Ledger (GL) Account",
            "meaning": "A categorized bucket tracking balances for a specific role — such as Treasury cash, Gateway Clearing, Merchant Wallet, Platform Income, Fee Expense, AML Hold escrow, Chargeback Reserve, or Suspense."
          },
          {
            "term": "T-Account",
            "meaning": "A visual side-by-side layout of a journal entry showing Debit lines on one side and Credit lines on the other so an auditor can immediately confirm they sum to the exact same amount."
          },
          {
            "term": "Append-Only Trigger",
            "meaning": "A PostgreSQL database trigger that permanently blocks any `UPDATE`, `DELETE`, or `TRUNCATE` on posted financial tables — mistakes can only be fixed by posting a new offsetting entry."
          },
          {
            "term": "Monthly Partitioning",
            "meaning": "Splitting the `journal_lines` table into one PostgreSQL child partition per month (`journal_lines_YYYY_MM`) so queries and archives stay fast as millions of lines accumulate."
          }
        ],
        "learning": {
          "whyItExists": "Every Libyan dinar (1.000 LYD = 1,000 dirhams) that enters or leaves the payment gateway must be backed by a balanced, immutable double-entry record. If a software bug or insider could silently edit a past line or lose a decimal place, merchant balances and bank settlement accounts would drift apart undetected.",
          "underTheHood": "The ledger organizes balances across 11 GL account categories (Treasury, Gateway Clearing, Merchant Wallet, Platform Income, Provider Fee Expense, Gateway Fee Expense, Gateway Fee Accrual, Commission Receivable, AML Hold, Chargeback Reserve, and Suspense) and 17+ accounting scenarios (such as split-surcharge confirmation and suspense settlement). Amounts are stored as 4-decimal exact numeric columns (LYD displays 3 decimals for dirhams). PostgreSQL BEFORE UPDATE/DELETE/TRUNCATE triggers protect both `journal_entries` and `journal_lines`. Every 6 hours, `JournalPartitionWorker` pre-creates upcoming monthly partitions and raises a P1 operator case if rows ever fall into the default overflow partition. The backend strictly enforces the raw-SQL posting path with currency-scoped account lookups.",
          "keyInvariants": [
            "Every posted journal entry has at least 2 lines and total debits equal total credits per currency; 0-line entries are flagged as unbalanced defects.",
            "PostgreSQL triggers abort any `UPDATE`, `DELETE`, or `TRUNCATE` on `journal_entries` or `journal_lines`.",
            "LYD amounts maintain exact 3-decimal dirham precision (4 decimals in storage) with zero floating-point math.",
            "Zero rows should ever remain stranded in the default overflow partition (`journal_lines_default`); monthly partitions are pre-created automatically."
          ],
          "guideRefs": [
            "b08-05",
            "b08-11",
            "b03-13"
          ],
          "academyRefs": [
            "m6",
            "l-m6-1",
            "l-m6-3",
            "lab-ledger-balancing"
          ],
          "watchOutFor": [
            "Always run the deployed `core-rs` binary's `ledger repair-default-partition` command in dry-run mode first (without `--apply`), because `--apply` takes an exclusive lock on the default partition.",
            "Raw-SQL ledger posting is mandatory (`DEV-063`): setting `LEDGER_RAW_SQL=false` is intentionally rejected at boot so no slower or non-currency-scoped posting path can run."
          ]
        },
        "checks": [
          {
            "id": "act10-s02-c1",
            "kind": "ROUTE",
            "label": "Browse Journal Entries across all 11 GL account types and accounting scenarios",
            "detail": "Confirm the ledger screen lists balanced postings across currencies and GL categories with exact dirham formatting.",
            "howTo": [
              "In the Admin Portal, open Finance → Journal Entries (`{{adminFront}}/finance/journal-entries`).",
              "Use the currency filter to toggle between `LYD` and `USD`, and filter by reference type and GL account type.",
              "Sample entries across Merchant Wallet, Gateway Clearing, Platform Income, Fee Expense, Treasury, AML Hold, Chargeback Reserve, and Suspense.",
              "Check that LYD amounts display clean 3-decimal dirham precision with no rounding artifacts like `.000000001`."
            ],
            "expectedOutcome": "All seeded GL account categories and ledger scenarios render cleanly with exact decimal formatting."
          },
          {
            "id": "act10-s02-c2",
            "kind": "DIALOG",
            "label": "Open a journal entry detail drawer and verify the balanced T-account view",
            "detail": "Inspect a multi-line payment or fee accrual entry to confirm debits and credits balance to the dirham.",
            "howTo": [
              "Click any multi-line payment confirmation entry in the Journal Entries table (for example a split-surcharge or fee-accrual posting).",
              "In the slide-over detail drawer, inspect the Debit and Credit columns side by side.",
              "Verify the scenario name, external reference ID, posting timestamp, and the green Balanced indicator at the bottom."
            ],
            "expectedOutcome": "The detail drawer displays every debit and credit line, matching totals down to the dirham (0.001 LYD), and a green Balanced badge."
          },
          {
            "id": "act10-s02-c3",
            "kind": "LINK",
            "label": "Drill from a journal line into its General Ledger account drawer",
            "detail": "Follow a clickable GL account link inside a journal entry to inspect that account's live and checkpoint balances.",
            "howTo": [
              "While the journal entry detail drawer is open, click the Merchant Wallet or Gateway Clearing account link on one of the lines.",
              "Inspect the account drawer that opens: review the account category, currency, live sharded balance, checkpoint balance, and recent ledger postings."
            ],
            "expectedOutcome": "Clicking the GL account link opens the account detail drawer directly for that account without leaving the page or losing context."
          },
          {
            "id": "act10-s02-c4",
            "kind": "UI_BUTTON",
            "label": "Verify the unbalanced-entry detector (including 0-line entries) and XLSX export",
            "detail": "Check the top summary card for zero unbalanced entries and export the ledger view through the shared Excel pipeline.",
            "howTo": [
              "Close the drawer and examine the summary card at the top of `{{adminFront}}/finance/journal-entries`.",
              "Confirm Debit Total equals Credit Total per currency and that the Unbalanced Entries counter reads `0` (this check counts both mismatched totals and 0-line entries as unbalanced).",
              "Click Export XLSX, save the downloaded `.xlsx` file, and open it (or inspect it with a spreadsheet viewer) to verify columns and totals match the table."
            ],
            "expectedOutcome": "The summary card reports 0 unbalanced entries and downloads a valid `.xlsx` workbook via the shared spreadsheet pipeline."
          },
          {
            "id": "act10-s02-c5",
            "kind": "INVARIANT",
            "label": "Prove PostgreSQL 18 triggers block UPDATE and DELETE on the ledger",
            "detail": "Attempt direct SQL edits against `journal_entries` and `journal_lines` inside rolled-back transactions to confirm database-level immutability.",
            "howTo": [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the command block below. It auto-discovers `DATABASE_URL` (and TLS credentials if configured) from the running `pg-core-back*` systemd unit and executes inside `BEGIN ... ROLLBACK` so nothing can change even if a trigger were missing.",
              "Verify PostgreSQL rejects both the `UPDATE` on `journal_entries` and the `DELETE` on `journal_lines` with an append-only error message."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nDB_CRED=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=DATABASE_URL://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nDB_URL=$([ -n \"$DB_CRED\" ] && sudo cat \"$DB_CRED\" || sudo grep -h '^DATABASE_URL=' \"$ENV_FILE\" | cut -d= -f2- | head -n1)\nDB_CA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-ca://p' | tail -n1)\nDB_CERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-cert://p' | tail -n1)\nDB_KEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-key://p' | tail -n1)\nsudo env ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} psql \"$DB_URL\" -v ON_ERROR_STOP=1 -c \"BEGIN; UPDATE journal_entries SET description = 'tamper-test' WHERE id = (SELECT id FROM journal_entries LIMIT 1); ROLLBACK;\"\nsudo env ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} psql \"$DB_URL\" -v ON_ERROR_STOP=1 -c \"BEGIN; DELETE FROM journal_lines WHERE id = (SELECT id FROM journal_lines LIMIT 1); ROLLBACK;\"",
            "expectedOutcome": "PostgreSQL aborts both commands with an append-only trigger exception; zero rows are modified or deleted."
          },
          {
            "id": "act10-s02-c6",
            "kind": "WORKER",
            "label": "Verify automatic monthly journal partitions and run the default-partition dry-run check",
            "detail": "Confirm `JournalPartitionWorker` pre-created upcoming monthly tables and zero rows are stranded in the overflow partition.",
            "howTo": [
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the read-only dry-run partition command below using the deployed `core-rs` binary (do NOT add `--apply`).",
              "Confirm the output shows upcoming `journal_lines_YYYY_MM` monthly partitions exist and `0` rows are stranded in `journal_lines_default`.",
              "Optionally check `{{adminFront}}/cases` in the Admin Portal to confirm no P1 `ledger.partition.default_rows` incident case is open."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nCORE_BIN=$(systemctl cat \"$UNIT\" | sed -n 's/^ExecStart=//p' | tail -n1 | awk '{print $1}')\nDB_CRED=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=DATABASE_URL://p' | tail -n1)\nENV_FILE=$(systemctl cat \"$UNIT\" | sed -n 's/^EnvironmentFile=-\\?\\(.*config\\.env\\)$/\\1/p' | head -n1)\nDB_URL=$([ -n \"$DB_CRED\" ] && sudo cat \"$DB_CRED\" || sudo grep -h '^DATABASE_URL=' \"$ENV_FILE\" | cut -d= -f2- | head -n1)\nDB_CA=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-ca://p' | tail -n1)\nDB_CERT=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-cert://p' | tail -n1)\nDB_KEY=$(systemctl cat \"$UNIT\" | sed -n 's/^LoadCredential=db-client-key://p' | tail -n1)\nsudo env DATABASE_URL=\"$DB_URL\" ${DB_CA:+PGSSLROOTCERT=\"$DB_CA\"} ${DB_CERT:+PGSSLCERT=\"$DB_CERT\"} ${DB_KEY:+PGSSLKEY=\"$DB_KEY\"} \"$CORE_BIN\" ledger repair-default-partition",
            "expectedOutcome": "Future monthly partitions exist, `journal_lines_default` contains 0 stranded rows, and the dry-run command exits with code 0."
          },
          {
            "id": "act10-s02-c7",
            "kind": "PARITY",
            "label": "Verify raw-SQL ledger posting enforcement and currency-scoped accounts",
            "detail": "Confirm the backend refuses to start with `LEDGER_RAW_SQL=false` (documented behavior DEV-063) and always scopes account lookups by currency.",
            "howTo": [
              "From your operator workstation / repo checkout, run the ledger test suite command below to verify the `LEDGER_RAW_SQL=false` startup rejection (`LEDGER_RAW_SQL_REQUIRES_RAW_PATH`) and currency-scoped posting templates.",
              "Check the test output for green results across balanced posting scenarios and raw-SQL enforcement."
            ],
            "command": "cd backend-rs && cargo test -p pg-ledger",
            "expectedOutcome": "Tests pass, confirming `LEDGER_RAW_SQL=false` is refused and every ledger posting uses the raw-SQL path with currency-scoped GL accounts."
          }
        ],
        "apis": [
          "GET /v1/admin/finance/journal-entries",
          "GET /v1/admin/finance/journal-entries/summary",
          "GET /v1/admin/finance/journal-entries/export",
          "GET /v1/admin/finance/gl-accounts/:id"
        ],
        "workers": [
          "JournalPartitionWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-seed-synthetic-compact",
          "sbx-seed-history",
          "cli-live-shadow-smoke"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "Documented behavior (DEV-063): the ledger strictly requires raw-SQL posting (refusing `LEDGER_RAW_SQL=false`), always scopes GL accounts by currency, generates UUIDv7 IDs in-process, and uses compare-and-set locks for shard repairs while preserving exact decimal accounting semantics.",
          "deviationIds": [
            "DEV-063"
          ]
        }
      },
      {
        "id": "act10-s03",
        "actId": "act-10",
        "sceneTitle": "Scene 10.3 · Zero-Drift Invariant, 16-Way Shards & Treasury Views",
        "title": "Ledger Invariant, 16-Way Shards, Checkpoint Rollup, Scaling & Shard Repair",
        "narrative": "During a Ramadan flash sale, Al-Noor Tech's wallet and the Sadaad clearing account take hundreds of concurrent postings per second. You will verify the platform-wide zero-drift invariant, inspect how a hot GL account splits its balance across 16 shards to prevent database lock contention, trigger an incremental checkpoint rollup, scale shard count within 1..256, test the shard repair modal, and audit the Profitability and Liquidity dashboards.",
        "portal": "admin-front",
        "routePath": "/finance/invariant",
        "persona": "Huda Al-Fitouri (Finance Director — Maker) + Independent Finance Checker",
        "requiredAuthorities": [
          "profit.read",
          "liquidity.read"
        ],
        "estimatedMinutes": 30,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings and ledger data is populated (`cli-seed-synthetic-compact` in Data Lab if needed).",
          "Sign in to the Admin Portal at `{{adminFront}}` as a provisioned Finance Maker admin account.",
          "Keep your second private browser window signed in to `{{adminFront}}` as an independent Finance Checker admin account in case you test a four-eyes shard rebaseline approval."
        ],
        "glossary": [
          {
            "term": "Zero-Drift Invariant",
            "meaning": "The mathematical proof that for every currency, total debits equal total credits AND the sum of all fast-lookup account shard balances equals the sum of all immutable journal lines (drift = 0.0000)."
          },
          {
            "term": "16-Way Account Sharding",
            "meaning": "Splitting one busy ledger account into 16 (scalable up to 256) balance sub-rows so concurrent payments update different rows in parallel instead of waiting on one database row lock."
          },
          {
            "term": "O(delta) Checkpoint Rollup",
            "meaning": "Saving a verified balance snapshot up to the latest sequence number by reading only new lines posted since the last checkpoint, rather than rescanning the entire history of the gateway."
          },
          {
            "term": "Recompute vs. Rebaseline Repair",
            "meaning": "If a shard's sequence of journal lines is intact, Recompute fixes its cached balance immediately. If a sequence gap is detected, Rebaseline is required and must pass four-eyes Finance approval."
          },
          {
            "term": "Commission Netting",
            "meaning": "Automatically settling accumulated commission receivable balances for direct-settlement merchants against their payable balances."
          }
        ],
        "learning": {
          "whyItExists": "Storing a hot account's balance in a single database row forces every simultaneous checkout to queue behind one row lock. Sharding hot accounts across 16 to 256 rows unlocks high payment throughput, while incremental checkpoints, automated drift checks, and governed shard repair keep fast balances provably equal to the immutable journal.",
          "underTheHood": "`LedgerInvariantWorker` continuously checks that total debits equal total credits and that shard sums match journal line sums for every currency, opening a P1 case on any non-zero drift. `LedgerCheckpointWorker` advances per-shard checkpoints incrementally from the last sequence number. `LedgerShardScalerWorker` scales shard widths (1..256) under load, and Finance operators can also trigger checkpoints or scaling manually from the account drawer. The shard repair modal fetches a diagnostic repair plan: intact sequences run an immediate Recompute, whereas broken sequences classify as Rebaseline and queue a 202 approval for a second Finance checker. `CommissionNettingWorker` nets merchant-direct commission receivables.",
          "keyInvariants": [
            "Ledger drift MUST be `0.0000` across every active currency (LYD, USD, EUR); any drift opens a P1 incident.",
            "Shard count must stay within `1..256`; scaling up adds zero-balance shards without changing the account's total balance.",
            "Intact shard sequences allow immediate Recompute; broken sequences require four-eyes approval (`GL_SHARD_REPAIR`) before Rebaseline runs.",
            "The `gl_shard_repairs` history table is protected by an append-only database trigger."
          ],
          "guideRefs": [
            "b08-05",
            "b08-11",
            "b10-05",
            "b03-09"
          ],
          "academyRefs": [
            "m6",
            "l-m6-2",
            "l-m6-4",
            "lab-ledger-balancing"
          ],
          "watchOutFor": [
            "Shard repair applies updates using compare-and-set on `(current_balance, line_seq)` (documented behavior DEV-063) so concurrent traffic is never overwritten.",
            "After running large clearing settlements, refresh `/finance/liquidity` to confirm clearing ageing buckets drop cleanly."
          ]
        },
        "checks": [
          {
            "id": "act10-s03-c1",
            "kind": "ROUTE",
            "label": "Verify zero ledger drift across every currency on the Invariant dashboard",
            "detail": "Confirm total debits, total credits, shard sums, and journal sums match with `0.0000` drift.",
            "howTo": [
              "In the Admin Portal, open Finance → Ledger Invariant (`{{adminFront}}/finance/invariant`).",
              "Review each currency summary card (`LYD`, `USD`, and any other active currency).",
              "Verify that Total Debits equals Total Credits, Shard Balance Sum equals Journal Line Sum, Drift reads `0.0000`, and a recent worker check timestamp is displayed."
            ],
            "expectedOutcome": "Every currency card shows a green healthy status and `0.0000` drift with no P1 drift alerts."
          },
          {
            "id": "act10-s03-c2",
            "kind": "DIALOG",
            "label": "Inspect the 16-way shard breakdown inside a General Ledger account drawer",
            "detail": "Open a hot Merchant Wallet or Gateway Clearing account and confirm all 16 shards sum cleanly to the account total.",
            "howTo": [
              "From `/finance/invariant` (or by clicking an account in `/finance/journal-entries`), open the account drawer for a busy `MERCHANT_WALLET` or `GATEWAY_CLEARING` account.",
              "Expand the Shards table inside the drawer.",
              "Inspect shard indices `0` through `15`, noting each shard's current balance, checkpoint balance, checkpoint sequence, and latest line sequence."
            ],
            "expectedOutcome": "All 16 shards display cleanly and the sum of all shard balances equals the account's headline balance to the exact dirham."
          },
          {
            "id": "act10-s03-c3",
            "kind": "UI_BUTTON",
            "label": "Trigger a manual incremental checkpoint rollup",
            "detail": "Advance shard checkpoints on demand and confirm live balances stay untouched.",
            "howTo": [
              "Inside the open GL account drawer, note the current headline balance and `checkpoint_seq` values.",
              "Click Run Checkpoint Rollup (calling `POST /v1/admin/finance/gl-accounts/:id/checkpoint`).",
              "Wait for the success banner and verify `checkpoint_seq` catches up to `line_seq` while the account's total balance remains unchanged."
            ],
            "expectedOutcome": "The endpoint returns HTTP 200, checkpoint sequences advance to the latest line sequence, and live balances do not change."
          },
          {
            "id": "act10-s03-c4",
            "kind": "UI_BUTTON",
            "label": "Test shard-count bounds validation and scale a hot account within 1..256",
            "detail": "Verify out-of-range shard counts are rejected and valid scaling adds new zero-balance shards without balance drift.",
            "howTo": [
              "Inside the GL account drawer, click Set Shard Count (or Scale Shards).",
              "First try invalid counts `0` and `257` and confirm the form/API rejects them with a 400 validation error.",
              "Now enter `32` (scaling from 16 → 32) and confirm.",
              "Verify the shards table now lists 32 rows (new shards at `0.0000`) and the account's total balance is identical to before."
            ],
            "expectedOutcome": "Counts outside `1..256` fail with HTTP 400; scaling to 32 succeeds with HTTP 200 and preserves the exact total balance."
          },
          {
            "id": "act10-s03-c5",
            "kind": "DIALOG",
            "label": "Inspect the Shard Repair modal for Recompute vs. four-eyes Rebaseline flows",
            "detail": "Fetch a shard's repair plan and verify intact sequences allow immediate Recompute while broken sequences require four-eyes approval.",
            "howTo": [
              "In the shards table inside the GL account drawer, click Repair on any shard row to open the Shard Repair modal.",
              "Observe the diagnostic repair plan fetched from `GET /v1/admin/finance/gl-accounts/:id/shards/:shardId/repair-plan`.",
              "Confirm that for an intact sequence, the modal offers immediate Recompute; run Recompute and verify a new repair audit entry is recorded.",
              "Note in the UI/documentation (and backend unit test) that if a sequence gap is ever detected, the plan switches to Rebaseline and returns HTTP 202 requiring a second Finance checker to approve (`GL_SHARD_REPAIR`)."
            ],
            "expectedOutcome": "The repair plan accurately reports sequence integrity, Recompute succeeds immediately with an append-only repair log row, and Rebaseline is gated behind four-eyes approval."
          },
          {
            "id": "act10-s03-c6",
            "kind": "ROUTE",
            "label": "Audit the Profitability dashboard and export its Excel report",
            "detail": "Confirm platform income vs. provider/gateway fee expense charts reconcile with ledger accounts and export cleanly.",
            "howTo": [
              "Navigate to Finance → Profitability (`{{adminFront}}/finance/profitability`).",
              "Switch the date range and currency filter (`LYD` vs `USD`) and verify gross margin, platform income, and fee expense charts update cleanly.",
              "Click Export XLSX and open the downloaded file to confirm numbers match the on-screen charts."
            ],
            "expectedOutcome": "Profitability totals reconcile with Platform Income minus Fee Expense accounts and download cleanly as an `.xlsx` workbook."
          },
          {
            "id": "act10-s03-c7",
            "kind": "ROUTE",
            "label": "Audit the Liquidity dashboard, clearing ageing buckets, and route caps",
            "detail": "Verify treasury cash coverage, clearing settlement ageing, merchant liabilities, and per-route capacity utilization.",
            "howTo": [
              "Navigate to Finance → Liquidity (`{{adminFront}}/finance/liquidity`).",
              "Inspect Treasury cash vs. Gateway Clearing ageing buckets and total merchant wallet liabilities.",
              "Scroll to the Route Capacity Utilization panel (backed by `GET /v1/admin/finance/route-caps`) and verify daily/monthly cap percentages show real numeric figures with no `NaN` or blank cards."
            ],
            "expectedOutcome": "Clearing ageing, cash cover ratio, merchant liabilities, and per-route capacity caps render accurately."
          },
          {
            "id": "act10-s03-c8",
            "kind": "WORKER",
            "label": "Verify all four ledger maintenance workers tick cleanly without errors",
            "detail": "Check core backend logs (or `/system/jobs-outbox`) to confirm the invariant, checkpoint, scaler, and commission-netting workers are healthy.",
            "howTo": [
              "Open System → Jobs & Outbox (`{{adminFront}}/system/jobs-outbox`) in the Admin Portal and check the Worker Telemetry panel for `LedgerInvariantWorker`, `LedgerCheckpointWorker`, `LedgerShardScalerWorker`, and `CommissionNettingWorker`.",
              "Optionally SSH into the deployed server (`ssh <user>@{{serverHost}}`) and run the journald log filter command below to confirm clean worker ticks and zero fatal errors."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager | grep -E \"LedgerInvariant|LedgerCheckpoint|LedgerShardScaler|CommissionNetting\" | tail -n 30",
            "expectedOutcome": "All four workers show healthy recent heartbeats/ticks, zero fatal errors, and balanced commission-netting entries when receivables exist."
          }
        ],
        "apis": [
          "GET /v1/admin/finance/invariant",
          "GET /v1/admin/finance/gl-accounts/:id",
          "POST /v1/admin/finance/gl-accounts/:id/checkpoint",
          "POST /v1/admin/finance/gl-accounts/:id/shards/scale",
          "GET /v1/admin/finance/gl-accounts/:id/shards/:shardId/repair-plan",
          "POST /v1/admin/finance/gl-accounts/:id/shards/:shardId/repair",
          "GET /v1/admin/finance/profitability",
          "GET /v1/admin/finance/liquidity",
          "GET /v1/admin/finance/route-caps"
        ],
        "workers": [
          "LedgerInvariantWorker",
          "LedgerCheckpointWorker",
          "LedgerShardScalerWorker",
          "CommissionNettingWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-seed-synthetic-compact",
          "fr-settle-clearing",
          "cli-live-shadow-smoke"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "Documented behavior (DEV-063): shard repairs apply via compare-and-set on `(current_balance, line_seq)` rather than locking the entire tail; four-eyes shard rebaseline approval and all four ledger maintenance workers run natively on `core-rs`.",
          "deviationIds": [
            "DEV-063"
          ]
        }
      },
      {
        "id": "act10-s04",
        "actId": "act-10",
        "sceneTitle": "Scene 10.4 · Partner Statements & Reconciliation Pipeline",
        "title": "Statement Reconciliation Pipeline & Schedule Monitoring",
        "narrative": "At the end of the Tripoli business day, Fake Rails produces a clearing statement for settled Sadaad and Card transactions — including a deliberate fee variance and an exception row. You will configure a Statement Source with column-mapping and tolerance rules, upload the raw statement file after completing the reconciliation safeguard checklist, prove duplicate uploads are blocked by SHA-256 fingerprinting, watch background settlement sweeps run, and verify missing-statement deadline alarms.",
        "portal": "admin-front",
        "routePath": "/reconciliation",
        "persona": "Omar Al-Zintani (Treasury Analyst — FINANCE) + Nadia Al-Werfalli (Operations Lead — OPERATOR)",
        "requiredAuthorities": [
          "reconciliation.run",
          "reconciliation.resolve"
        ],
        "estimatedMinutes": 25,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings, including the Admin Portal (`{{adminFront}}`) and Fake Rails (`{{fakeRailsFront}}`, signed in with your environment's provisioned Fake Rails admin account).",
          "In UAT Studio's Data Lab (or inside the Fake Rails portal at `{{fakeRailsFront}}`), run Settle Pending Fake Rails Clearing Batch (`fr-settle-clearing`) and Generate Fake Rails Clearing Statement (`fr-generate-statement`) so you have a fresh CSV/XLSX clearing file to upload.",
          "Sign in to the Admin Portal at `{{adminFront}}` using a provisioned Finance / Operations admin account."
        ],
        "glossary": [
          {
            "term": "Statement Reconciliation",
            "meaning": "Comparing the external clearing file sent by a payment partner (bank or rail) against the gateway's internal transaction records to catch missing payments, fee differences, or chargebacks."
          },
          {
            "term": "Settlement Sweep",
            "meaning": "The automated accounting entry that moves money from Gateway Clearing (promised by the partner) into Treasury (actually settled into our bank account) once a payment matches on a clearing statement."
          },
          {
            "term": "Fee Variance True-Up",
            "meaning": "An automatic adjustment entry booked when the partner's actual settlement fee differs slightly from the fee estimated at checkout time."
          },
          {
            "term": "SHA-256 Deduplication",
            "meaning": "Computing a cryptographic fingerprint of every uploaded statement file per source so accidentally uploading the same file twice is refused and can never double-book settlement sweeps."
          },
          {
            "term": "Overflow Case Cap (500)",
            "meaning": "A safety limit that creates individual operator cases for up to 500 mismatched rows per run, plus one summary overflow case if a bad file has thousands of mismatches, preventing alert storms."
          }
        ],
        "learning": {
          "whyItExists": "Real-time webhooks can drop, arrive late, or report slightly different acquirer fees than quoted. End-of-day partner clearing statements are the external financial truth that confirms money arrived in Treasury, books fee true-ups, opens chargeback disputes, and raises operator cases for every discrepancy.",
          "underTheHood": "The `/reconciliation` screen has three tabs: (1) Reconciliation Runs (with a Detail Drawer, two-way links to Operator Cases, encrypted statement download, and XLSX export); (2) Statement Sources (with a visual parser configuration form for column mappings/formats, a mismatch tolerance form, and a cron schedule); and (3) Upload & Preview (streaming raw files up to 100 MiB with per-source SHA-256 deduplication and the `sg-run-reconciliation` safeguard checklist). Uploading queues an asynchronous `RECONCILIATION_RUN` job processed by `BackgroundJobWorker`, which posts settlement sweeps and fee true-ups and opens keyed exception cases (capped at 500 plus one overflow summary case). `StatementScheduleWorker` checks expected arrival schedules every 5 minutes in `Africa/Tripoli` time and opens a P2 missing-statement case if a file is more than 120 minutes overdue.",
          "keyInvariants": [
            "Re-uploading the exact same statement file for the same source is rejected by `(sourceId, sha256)` deduplication so settlement sweeps never double-book.",
            "If a partner statement confirms a payment that is still `UNKNOWN` locally, the system attaches statement evidence to the existing operator case instead of silently moving money without human review.",
            "Exception cases are capped at 500 per run plus exactly one `recon.overflow:<runId>` summary case.",
            "Original partner statement files are stored untouched in encrypted object storage — operators resolve variances via cases or adjustments, never by editing the bank's file."
          ],
          "guideRefs": [
            "b08-06",
            "b08-10",
            "b10-05"
          ],
          "academyRefs": [
            "m6",
            "l-m6-5",
            "lab-reconciliation-desk"
          ],
          "watchOutFor": [
            "Schedule evaluation supports any IANA timezone (defaulting to `Africa/Tripoli`) via standard 5-field cron expressions (documented behavior DEV-078).",
            "Upload & Preview streams the raw file body (up to 100 MiB) — make sure the chosen file format (CSV vs. XLSX) matches the Statement Source's parser setting."
          ]
        },
        "checks": [
          {
            "id": "act10-s04-c1",
            "kind": "DIALOG",
            "label": "Configure a Statement Source with parser columns, tolerances, and Tripoli schedule (Tab 2)",
            "detail": "Create or edit a Fake Rails statement source defining how columns are parsed, how variances are tolerated, and when files are due.",
            "howTo": [
              "In the Admin Portal, open Finance → Reconciliation (`{{adminFront}}/reconciliation`) and click the Statement Sources tab.",
              "Click New Statement Source (or edit an existing Fake Rails source).",
              "In the parser setup section, map the reference, amount, fee, currency, and settlement-date columns and select CSV or XLSX.",
              "In the mismatch policy section, set fee/amount variance tolerances, enter a daily cron schedule (for example `0 23 * * *` in `Africa/Tripoli`), and save."
            ],
            "expectedOutcome": "The statement source saves cleanly and appears in the Statement Sources list with its validated parser badges, tolerance settings, and cron schedule."
          },
          {
            "id": "act10-s04-c2",
            "kind": "UI_BUTTON",
            "label": "Preview a clearing statement, complete the safeguard checklist, and upload (Tab 3)",
            "detail": "Drop a Fake Rails clearing statement into Upload & Preview, complete the reconciliation checklist, and queue the run.",
            "howTo": [
              "Ensure you have a clearing statement file generated from Fake Rails (`fr-generate-statement` in Data Lab, or download from `{{fakeRailsFront}}`).",
              "Switch to the Upload & Preview tab on `{{adminFront}}/reconciliation`, select your Statement Source, and drop/select the statement file.",
              "Verify the preview table displays parsed rows and amounts cleanly.",
              "Click Run Reconciliation, tick every box in the Reconciliation Safeguard Checklist (`sg-run-reconciliation`), and confirm."
            ],
            "expectedOutcome": "`POST /v1/admin/reconciliation/upload` accepts the raw file, stages it in encrypted object storage, and returns HTTP 202 with a queued `RECONCILIATION_RUN` job ID."
          },
          {
            "id": "act10-s04-c3",
            "kind": "INVARIANT",
            "label": "Prove duplicate statement uploads are blocked by SHA-256 deduplication",
            "detail": "Re-upload the exact same file against the same Statement Source to verify double-booking is prevented.",
            "howTo": [
              "Stay on Tab 3 (Upload & Preview), select the exact same Statement Source, and select the exact same statement file you just uploaded.",
              "Click Run Reconciliation and confirm.",
              "Observe the error banner and the Network response status."
            ],
            "expectedOutcome": "The backend rejects the duplicate upload based on `(sourceId, sha256)` and does NOT queue a second reconciliation run or duplicate settlement sweeps."
          },
          {
            "id": "act10-s04-c4",
            "kind": "WORKER",
            "label": "Verify background settlement sweeps, fee variance true-ups, and exception case creation",
            "detail": "Confirm `BackgroundJobWorker` completes the run, posts balanced sweep/variance entries, and opens keyed operator cases (capped at 500).",
            "howTo": [
              "Open System → Jobs & Outbox (`{{adminFront}}/system/jobs-outbox`) or refresh Tab 1 of `/reconciliation` until the `RECONCILIATION_RUN` job reaches `COMPLETED`.",
              "Open Finance → Journal Entries (`{{adminFront}}/finance/journal-entries`) and filter for `SETTLEMENT_SWEEP` and `FEE_VARIANCE_TRUE_UP` entries created by the run.",
              "Open Operations → Cases (`{{adminFront}}/cases`) and verify any unmatched or variance rows opened keyed `recon.item:<itemId>` cases.",
              "Optionally, from your operator workstation / repo checkout, run the command below to verify the 500-case overflow cap (`recon.overflow:<runId>`) in the automated reconciliation test suite."
            ],
            "command": "cd backend-rs && cargo test --workspace reconciliation",
            "expectedOutcome": "Matched items post balanced Gateway Clearing → Treasury sweeps, fee deltas post true-ups, statement chargebacks queue dispute intake, and exception cases honor the 500-case overflow cap."
          },
          {
            "id": "act10-s04-c5",
            "kind": "DIALOG",
            "label": "Inspect the Reconciliation Run drawer, linked cases, statement download & XLSX export (Tab 1)",
            "detail": "Verify full traceability from a finished run to its operator cases, original encrypted file, and Excel export.",
            "howTo": [
              "Return to Tab 1 (Reconciliation Runs) on `{{adminFront}}/reconciliation` and click your completed run to open its Detail Drawer.",
              "Inspect matched, variance, and missing row counts.",
              "Click a linked Operator Case badge to confirm it navigates directly to that case's detail page (and back).",
              "Return to the drawer, click Download Statement to confirm the original file downloads cleanly from encrypted storage, then click Export Run to download the XLSX report."
            ],
            "expectedOutcome": "Bi-directional case links work cleanly, Download Statement streams the decrypted original file matching the upload, and Export Run downloads a valid XLSX workbook."
          },
          {
            "id": "act10-s04-c6",
            "kind": "WORKER",
            "label": "Verify missing-statement schedule monitoring opens a P2 overdue case",
            "detail": "Confirm `StatementScheduleWorker` raises a P2 case when a scheduled partner statement is more than 120 minutes past due and auto-resolves it once uploaded.",
            "howTo": [
              "In Tab 2 (Statement Sources), verify or create a source with a cron schedule whose most recent slot is more than 120 minutes in the past with no uploaded file for that slot (or check worker tests).",
              "SSH into the deployed server (`ssh <user>@{{serverHost}}`) and check `StatementScheduleWorker` logs using the journald command below, then inspect `{{adminFront}}/cases` for a P2 `statement.missing:<source>:<slot>` case.",
              "Upload a statement covering that slot and confirm the overdue case resolves automatically."
            ],
            "command": "# Run after: ssh <user>@{{serverHost}}\nUNIT=$(systemctl list-units --type=service --state=running 'pg-core-back*' --no-legend | awk '{print $1; exit}')\nsudo journalctl -u \"$UNIT\" -b --no-pager | grep -i \"StatementSchedule\" | tail -n 20",
            "expectedOutcome": "`StatementScheduleWorker` opens one keyed P2 `statement.missing:<source>:<slot>` case after the 120-minute grace window and auto-resolves it when the statement arrives."
          },
          {
            "id": "act10-s04-c7",
            "kind": "PARITY",
            "label": "Verify timezone-aware schedule evaluation and end-to-end reconciliation contract",
            "detail": "Confirm `core-rs` evaluates cron schedules in any IANA timezone (`Africa/Tripoli` default, documented behavior DEV-078) and executes sweeps and follow-up cases reliably.",
            "howTo": [
              "Inspect the schedule configuration on a Statement Source and verify `Africa/Tripoli` is accepted as the default IANA timezone.",
              "From your operator workstation / repo checkout, run the backend schedule worker tests below to confirm timezone-aware cron evaluation and overdue-case creation pass cleanly."
            ],
            "command": "cd backend-rs && cargo test --workspace statement_schedule",
            "expectedOutcome": "Statement ingestion, settlement sweeps, overflow caps, and IANA timezone-aware schedule alerts all pass on `core-rs`."
          }
        ],
        "apis": [
          "GET /v1/admin/reconciliation/runs",
          "GET /v1/admin/reconciliation/runs/:id",
          "GET /v1/admin/reconciliation/runs/:id/statement",
          "GET /v1/admin/reconciliation/runs/:id/export",
          "GET /v1/admin/reconciliation/sources",
          "POST /v1/admin/reconciliation/sources",
          "POST /v1/admin/reconciliation/upload"
        ],
        "workers": [
          "BackgroundJobWorker",
          "StatementScheduleWorker"
        ],
        "transcripts": [],
        "safeguardCards": [
          "sg-run-reconciliation"
        ],
        "dataActionIds": [
          "fr-generate-statement",
          "fr-settle-clearing",
          "cli-seed-synthetic-compact"
        ],
        "rustParity": {
          "status": "KNOWN_DEVIATION",
          "note": "Documented behavior (DEV-078): `StatementScheduleWorker` evaluates 5-field cron schedules using full IANA timezones (`Africa/Tripoli` by default) and encrypts notice addresses via the configured address cipher. Ingestion, settlement sweeps, and 500-case overflow caps conform to the documented contract.",
          "deviationIds": [
            "DEV-078"
          ]
        }
      }
    ]
  },
  {
    "id": "act-11",
    "number": 11,
    "title": "Post-Payment Money Movement — Merchant Statements, Libyan SLA Cash-Outs, Refunds & Chargebacks",
    "subtitle": "Cryptographically sealed monthly statements, idempotent bank cash-outs under Libyan Sunday–Thursday SLA, four-eyes refunds, and encrypted chargeback evidence vaults",
    "chapterTag": "Act 11 · Payouts, Refunds & Disputes",
    "storyPrologue": "With Al-Noor Tech's clearing balances reconciled to 0.0000 drift in Act 10, merchant founder Tariq Al-Mansouri logs into the Merchant Portal to download his cryptographically sealed monthly statement and request Al-Noor's first LYD bank payout. Almost at the same time, a Tripoli buyer returns a Sadad order for a refund and a cardholder opens a chargeback dispute — putting Finance Director Huda Al-Fitouri, Treasury Analyst Omar Al-Zintani, and every post-payment money-movement safeguard, Libyan business-hours SLA, refund inquiry worker, and encrypted evidence vault to the test.",
    "storyEpilogue": "Tariq's monthly statement hashes verify cleanly, Al-Noor's cash-out clears within the Sunday–Thursday Libyan banking-week SLA, the buyer's refund completes through four-eyes Finance approval with single-owner booking, and the chargeback carries antivirus-scanned encrypted vault evidence with automated T-72h/24h deadlines. With the full commercial money lifecycle verified, Central Bank inspectors arrive to examine institutional governance in Act 12.",
    "personas": [
      "Tariq Al-Mansouri (Merchant Admin — Al-Noor Tech LLC)",
      "Huda Al-Fitouri (Finance Director — FINANCE)",
      "Omar Al-Zintani (Treasury Analyst — FINANCE)",
      "Nadia Al-Werfalli (Operations Lead — OPERATOR)"
    ],
    "estimatedMinutes": 105,
    "steps": [
      {
        "id": "act11-s01",
        "actId": "act-11",
        "sceneTitle": "Scene 11.1 · Merchant Statements & Cash-Out Requests",
        "title": "Merchant Monthly Statements & Idempotent Cash-Out Requests",
        "narrative": "Merchant founder Tariq signs in to the Merchant Portal to verify his monthly closing balance and request a 5,000.000 LYD payout to Al-Noor Tech's KYB-approved bank account. You will regression-check two previously fixed frontend wiring issues (BUG-07 on `/portal/statements` access and BUG-01 on `/portal/cashouts` wallet dropdown loading), verify the monthly statement SHA-256 snapshot hash, and prove that server-side MFA step-up, available-balance checks, KYB bank binding, and idempotency keys cannot be bypassed.",
        "portal": "merchant-front",
        "routePath": "/portal/cashouts",
        "persona": "Tariq Al-Mansouri (Al-Noor Merchant Admin)",
        "requiredAuthorities": [
          "statements.read",
          "statements.export",
          "cashout.read",
          "cashout.request",
          "wallets.read"
        ],
        "estimatedMinutes": 25,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings and that the deployed Merchant Portal (`{{merchantFront}}`) and Merchant API (`{{merchantApi}}`) are reachable.",
          "Sign in to the Merchant Portal at `{{merchantFront}}` using a Merchant Admin account provisioned for your target environment.",
          "Open your test mail inbox (`{{maildev}}` in non-production environments, or the merchant's configured MFA inbox/authenticator) in a separate tab so you can read MFA one-time codes needed for cash-out step-up verification.",
          "If your merchant wallet has a `0.000 LYD` balance, run Sandbox Demo Merchant Seed (`sbx-seed-demo`) or Sandbox History Seed (`sbx-seed-history`) from the Data Lab first."
        ],
        "glossary": [
          {
            "term": "Monthly Statement Snapshot Hash",
            "meaning": "A deterministic SHA-256 fingerprint covering a month's opening balance, every posted transaction, and closing balance so merchants and auditors can prove a statement was never altered."
          },
          {
            "term": "Cash-Out (Merchant Payout)",
            "meaning": "A merchant's request to withdraw settled wallet funds into their KYB-approved bank account via bank transfer."
          },
          {
            "term": "KYB Payout Bank Hash",
            "meaning": "A cryptographic snapshot of the merchant's verified bank IBAN/account details copied onto each cash-out at request time so later profile edits cannot hijack an in-flight bank wire."
          },
          {
            "term": "Idempotency Key",
            "meaning": "A unique client-generated token sent with a payout request; if the request is retried after a network timeout, the server returns the original cash-out instead of paying the merchant twice."
          },
          {
            "term": "Step-Up MFA",
            "meaning": "Requiring a fresh 6-digit one-time verification code right before a high-risk action (like withdrawing money), even when the user is already signed in."
          }
        ],
        "learning": {
          "whyItExists": "Merchants depend on tamper-evident monthly statements for accounting and tax audits, and on MFA-gated, idempotent cash-outs bound to their KYB-approved bank account so a stolen browser session or double-clicked button can never overdraw a wallet or divert a wire.",
          "underTheHood": "Monthly statements are fetched from `GET /v1/merchant/wallets/:id/statements` and exported via the shared XLSX pipeline with a SHA-256 `snapshotHash` sealing opening balance, postings, and closing balance. Cash-outs require fresh MFA verification, an `idempotencyKey` (HTTP header or JSON body), and a KYB-approved payout bank account; inside a locked database transaction, `core-rs` checks `availableBalance = liveWalletBalance − sum(openCashouts)` before creating a `PENDING` cash-out. This scene also regression-tests two historical frontend defects that are now resolved: BUG-07 (direct navigation to `/portal/statements` previously failed the frontend route guard) and BUG-01 (`/portal/cashouts` wallet selector previously hit an unmounted `/options/wallets` endpoint).",
          "keyInvariants": [
            "Every monthly statement carries a deterministic SHA-256 `snapshotHash`, and one month's closing balance always equals the next month's opening balance.",
            "Cash-out requests MUST pass step-up MFA, snapshot the merchant's KYB-approved `payoutAccountHash`, and enforce `amount <= walletBalance − sum(openCashouts)`.",
            "Replaying `POST /v1/merchant/cashouts` with the same `Idempotency-Key` returns the original cash-out ID and never reserves funds twice.",
            "Frontend route guards are advisory only — `core-rs` independently enforces every merchant authority on the server."
          ],
          "guideRefs": [
            "b08-07",
            "b03-09",
            "b05-06"
          ],
          "academyRefs": [
            "m6",
            "l-m6-6",
            "lab-cashout-adjustments"
          ],
          "watchOutFor": [
            "BUG-07 (historical, resolved): If direct navigation to `{{merchantFront}}/portal/statements` redirects or shows Access Denied, log a regression against BUG-07.",
            "BUG-01 (historical, resolved): Watch the DevTools Network tab on `/portal/cashouts`; if `GET /v1/merchant/options/wallets` returns 404, log a regression against BUG-01."
          ]
        },
        "checks": [
          {
            "id": "act11-s01-c1",
            "kind": "ROUTE",
            "label": "Open Merchant Statements (/portal/statements) and verify BUG-07 regression fix",
            "detail": "Confirm a merchant admin can navigate directly to Statements and load monthly statement rows with SHA-256 hashes.",
            "howTo": [
              "In the Merchant Portal (`{{merchantFront}}`), click Statements in the sidebar AND test typing `{{merchantFront}}/portal/statements` directly into the browser address bar.",
              "Verify the page renders without redirecting to an Access Denied or 404 screen (verifying BUG-07 stays fixed).",
              "Confirm monthly rows load from `GET /v1/merchant/wallets/:id/statements` with opening balance, closing balance, and a SHA-256 `snapshotHash`."
            ],
            "expectedOutcome": "Direct navigation to `/portal/statements` succeeds (BUG-07 remains resolved) and `GET /v1/merchant/wallets/:id/statements` returns HTTP 200 with monthly statements and `snapshotHash` values."
          },
          {
            "id": "act11-s01-c2",
            "kind": "API",
            "label": "Download a monthly statement XLSX export and verify balance math",
            "detail": "Confirm the exported Excel statement matches the opening balance, posted movements, closing balance, and snapshot hash.",
            "howTo": [
              "On `/portal/statements`, pick a month with posted transactions and click Export XLSX (calling `GET /v1/merchant/wallets/:id/statements/:month/export`).",
              "Open the downloaded `.xlsx` file and confirm the opening balance plus net ledger movements equals the closing balance down to the third decimal place (LYD dirhams).",
              "Confirm the displayed `snapshotHash` matches the value shown in the UI."
            ],
            "expectedOutcome": "A valid `.xlsx` workbook downloads cleanly, closing balance equals opening balance plus net postings, and the `snapshotHash` is present and deterministic."
          },
          {
            "id": "act11-s01-c3",
            "kind": "ROUTE",
            "label": "Open Merchant Cash-Outs (/portal/cashouts) and verify wallet dropdown (BUG-01 regression fix)",
            "detail": "Verify the Cash-Outs page and Request Cash-Out wallet selector load cleanly with no 404 on `/options/wallets`.",
            "howTo": [
              "Open browser DevTools → Network tab, then navigate to `{{merchantFront}}/portal/cashouts`.",
              "Click Request Cash-Out to open the payout request modal.",
              "Inspect the Wallet dropdown and check the Network tab for `GET /v1/merchant/options/wallets`."
            ],
            "expectedOutcome": "The wallet selector populates with Al-Noor Tech's active wallets and `GET /v1/merchant/options/wallets` returns HTTP 200 (BUG-01 remains resolved; if 404 appears, record a BUG-01 regression)."
          },
          {
            "id": "act11-s01-c4",
            "kind": "API",
            "label": "Prove cash-out creation fails without valid step-up MFA verification",
            "detail": "Verify `core-rs` rejects a cash-out request when no valid MFA code or step-up token is supplied.",
            "howTo": [
              "In the Request Cash-Out dialog, try submitting with a wrong 6-digit MFA code (for example `000000`), OR call `POST /v1/merchant/cashouts` directly via curl without an MFA verification code using your merchant bearer token.",
              "Inspect the response status and confirm no new cash-out appears in the table."
            ],
            "command": "curl -ki -X POST \"{{merchantApi}}/api/v1/merchant/cashouts\" -H \"Authorization: Bearer $MERCHANT_TOKEN\" -H \"Content-Type: application/json\" -H \"Idempotency-Key: uat-no-mfa-1\" -d '{\"walletId\":\"'$WALLET_ID'\",\"amount\":\"100.000\"}'",
            "expectedOutcome": "The backend refuses the request with HTTP 401/403 (MFA required/invalid) and creates zero cash-out rows."
          },
          {
            "id": "act11-s01-c5",
            "kind": "INVARIANT",
            "label": "Verify available-balance overdraft protection and KYB bank account binding",
            "detail": "Prove you cannot withdraw more than `(wallet balance − open cash-outs)` and that a valid payout snapshots the KYB-approved bank hash.",
            "howTo": [
              "Note your wallet's available balance in `/portal/cashouts`.",
              "Attempt to request a cash-out larger than your available balance (for example `999999999.000` LYD) with a valid MFA code from your mail inbox (`{{maildev}}` or configured authenticator).",
              "Confirm the request is rejected with `409 INSUFFICIENT_AVAILABLE_BALANCE`.",
              "Now submit a valid cash-out within your available balance (for example `50.000` LYD) and inspect the created `PENDING` cash-out details to confirm the KYB-verified bank destination is snapshotted."
            ],
            "expectedOutcome": "Overdraft attempts fail with HTTP 409 `INSUFFICIENT_AVAILABLE_BALANCE`; valid requests create a `PENDING` cash-out bound to the merchant's KYB `payoutAccountHash`."
          },
          {
            "id": "act11-s01-c6",
            "kind": "INVARIANT",
            "label": "Verify Idempotency-Key replay protection prevents duplicate payouts",
            "detail": "Send the exact same `POST /v1/merchant/cashouts` call twice with the same `Idempotency-Key` and verify only one payout is created.",
            "howTo": [
              "Run the curl command below twice in a row with the same `Idempotency-Key` value (after filling in `$MERCHANT_TOKEN`, `$WALLET_ID`, and a valid MFA token/step-up header if required by your session).",
              "Compare the returned cash-out `id` from both calls and check `/portal/cashouts` to confirm only one row exists and available balance was only reserved once."
            ],
            "command": "KEY=\"uat-cashout-idem-$(date +%s)\"; for i in 1 2; do curl -ks -X POST \"{{merchantApi}}/api/v1/merchant/cashouts\" -H \"Authorization: Bearer $MERCHANT_TOKEN\" -H \"Content-Type: application/json\" -H \"Idempotency-Key: $KEY\" -d '{\"walletId\":\"'$WALLET_ID'\",\"amount\":\"10.000\",\"idempotencyKey\":\"'$KEY'\"}'; echo; done",
            "expectedOutcome": "Both calls return the exact same cash-out ID; no duplicate payout row is created and available balance is not double-reserved."
          },
          {
            "id": "act11-s01-c7",
            "kind": "PARITY",
            "label": "Verify merchant statement & cash-out contract on core-rs",
            "detail": "Confirm statement generation, XLSX export, MFA gating, overdraft checks, and idempotency work end-to-end on the Rust backend.",
            "howTo": [
              "From your operator workstation / repo checkout, run the backend cash-out and statement test suite using the command below.",
              "Confirm every statement snapshot-hash and cash-out invariant test passes cleanly."
            ],
            "command": "cd backend-rs && cargo test --workspace cashout",
            "expectedOutcome": "All merchant cash-out and statement tests pass on `core-rs`, verifying MFA, KYB bank binding, available-balance locking, and idempotency."
          }
        ],
        "apis": [
          "GET /v1/merchant/wallets/:id/statements",
          "GET /v1/merchant/wallets/:id/statements/:month/export",
          "GET /v1/merchant/options/wallets (BUG-01 unmounted)",
          "GET /v1/merchant/cashouts",
          "POST /v1/merchant/cashouts"
        ],
        "workers": [],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "sbx-seed-demo",
          "sbx-seed-history"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Merchant monthly statement generation, SHA-256 snapshot hashing, XLSX export, and idempotent MFA-gated cash-out creation run natively on `core-rs`. Historical frontend issues BUG-01 and BUG-07 are resolved and regression-verified in this scene."
        },
        "knownBugIds": [
          "BUG-01",
          "BUG-07"
        ]
      },
      {
        "id": "act11-s02",
        "actId": "act-11",
        "sceneTitle": "Scene 11.2 · Admin Cash-Out Processing & Libyan SLA",
        "title": "Admin Cash-Out Processing & Libyan Business-Hours SLA",
        "narrative": "Finance Director Huda Al-Fitouri opens the Admin Cash-Outs queue to settle Al-Noor Tech's pending LYD payout. You will inspect per-currency summary totals, review the merchant's snapshotted IBAN and AML clearance in the Detail Drawer, process one cash-out (tracing the posted accounting entry), reject a second test cash-out (verifying reserved balance is released), and confirm that payout SLA deadlines count only Libyan Sunday–Thursday business hours.",
        "portal": "admin-front",
        "routePath": "/cashouts",
        "persona": "Huda Al-Fitouri (Finance Director — FINANCE)",
        "requiredAuthorities": [
          "cashout.process"
        ],
        "estimatedMinutes": 25,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings and at least two `PENDING` cash-out requests exist (create them in Scene 11.1 or seed via Data Lab).",
          "Sign in to the Admin Portal at `{{adminFront}}` using a Finance Director / Finance admin account provisioned for your target environment.",
          "Open your environment's mail inbox (`{{maildev}}` in non-production environments) so you can verify merchant payout completion and rejection emails."
        ],
        "glossary": [
          {
            "term": "Cash-Out SLA",
            "meaning": "The service-level time target for Finance to process a merchant's withdrawal: reminder at 75% elapsed, P2 operator case at 100%, and P1 escalation at 200%."
          },
          {
            "term": "Libyan Business Week",
            "meaning": "Sunday through Thursday in `Africa/Tripoli` time. Friday and Saturday are the weekend in Libya, so payout SLA clocks pause over Friday and Saturday."
          },
          {
            "term": "Safeguard Checklist",
            "meaning": "A mandatory confirmation dialog (`sg-process-cashout` / `sg-reject-cashout`) that forces the operator to verify bank details and risk checks before executing an irreversible payout action."
          },
          {
            "term": "Single-Actor Audited Execution",
            "meaning": "Processing a cash-out executes immediately under the Finance operator's authority (without a second approval queue), so completing the safeguard checklist and checking the bank reference is essential."
          },
          {
            "term": "Reserved Available Balance",
            "meaning": "Funds set aside when a merchant submits a cash-out so they cannot request the same balance twice; rejecting the cash-out frees the reservation immediately."
          }
        ],
        "learning": {
          "whyItExists": "Payouts turn digital wallet balances into irreversible bank transfers. Finance staff need immediate visibility into wallet liquidity, snapshotted bank accounts, and AML clearance — backed by Libyan Sunday–Thursday banking-week SLA tracking so merchants never wait silently for their money.",
          "underTheHood": "The `/cashouts` desk offers Open, History, and All tabs plus a currency-aware summary and XLSX export card (never summing LYD and USD together). Processing a cash-out is a safeguarded, single-actor Finance action (`sg-process-cashout`): in one atomic transaction, `core-rs` updates the cash-out to `COMPLETED`, posts a balanced `CASHOUT` journal entry (debiting Merchant Wallet, crediting Treasury), writes a merchant notification to the outbox, and appends an audit event. Rejecting (`sg-reject-cashout`) records a mandatory reason and frees the merchant's reserved balance. `DeadlineWorker` measures elapsed time strictly across Libyan Sunday–Thursday business hours (`Africa/Tripoli`), firing a reminder at 75%, a P2 case (`cashout.sla:<id>:1`) at 100%, and a P1 escalation (`cashout.sla:<id>:2`) at 200%.",
          "keyInvariants": [
            "Processing a cash-out atomically updates status, posts the balanced Merchant Wallet → Treasury journal entry, queues the merchant email, and logs an immutable audit event.",
            "Rejecting a cash-out immediately restores the merchant's available withdrawal balance and records the written rejection reason.",
            "Cash-out SLA timers count ONLY Libyan Sunday–Thursday business hours (`Africa/Tripoli`), excluding Friday and Saturday.",
            "A frozen wallet or a wallet with a blocking AML hold cannot complete cash-out processing."
          ],
          "guideRefs": [
            "b08-07",
            "b08-13"
          ],
          "academyRefs": [
            "m6",
            "l-m6-6",
            "lab-cashout-adjustments"
          ],
          "watchOutFor": [
            "Because cash-out processing executes immediately once confirmed, always double-check the snapshotted IBAN and bank transfer reference in the safeguard checklist.",
            "Never add LYD and USD totals together — verify the summary card displays a separate total per currency."
          ]
        },
        "checks": [
          {
            "id": "act11-s02-c1",
            "kind": "ROUTE",
            "label": "Switch across Open, History, and All cash-out tabs and verify per-currency exports",
            "detail": "Confirm tabs partition pending vs. settled payouts cleanly, summary totals separate currencies, and XLSX exports download cleanly.",
            "howTo": [
              "In the Admin Portal, open Finance → Cash-Outs (`{{adminFront}}/cashouts`).",
              "Click through the Open, History, and All tabs and confirm pending items appear under Open while completed/rejected items appear under History.",
              "Check the summary card at the top to confirm LYD and USD totals are shown separately.",
              "Click Export XLSX (list and/or summary) and verify a valid `.xlsx` file downloads without errors."
            ],
            "expectedOutcome": "All three tabs filter accurately, currency totals are never blended, and XLSX exports download cleanly."
          },
          {
            "id": "act11-s02-c2",
            "kind": "DIALOG",
            "label": "Inspect a pending cash-out's Detail Drawer for bank snapshot and AML status",
            "detail": "Verify the operator sees the live wallet balance, snapshotted bank account details, and freeze/AML clearance before wiring funds.",
            "howTo": [
              "On the Open tab, click Al-Noor Tech's pending cash-out row to open the Detail Drawer.",
              "Verify the drawer displays the merchant's live wallet balance, the snapshotted bank IBAN / `payoutAccountHash` captured at request time, and clear AML/freeze status badges."
            ],
            "expectedOutcome": "The Detail Drawer shows the exact bank snapshot from request time, current wallet balance, and clear AML/wallet eligibility indicators."
          },
          {
            "id": "act11-s02-c3",
            "kind": "UI_BUTTON",
            "label": "Process a pending cash-out after completing the payout safeguard checklist",
            "detail": "Execute a bank payout with a bank transfer reference and verify wallet deduction and merchant notification.",
            "howTo": [
              "In the Detail Drawer of your pending cash-out, click Process.",
              "Read and check every box in the Process Cash-Out Safeguard Checklist (`sg-process-cashout`).",
              "Enter a bank transfer reference (for example `JUMH-WIRE-2026-001`) and click Confirm.",
              "Check your environment's mail inbox (`{{maildev}}` or the merchant's email) for the merchant's payout-completed email."
            ],
            "expectedOutcome": "`POST /v1/admin/cashouts/:id/process` returns HTTP 200, status becomes `COMPLETED`, the merchant wallet balance decreases by the payout amount, and a payout notice arrives in the merchant's mail inbox (`{{maildev}}`)."
          },
          {
            "id": "act11-s02-c4",
            "kind": "LINK",
            "label": "Open the posted CASHOUT journal entry directly from the Cash-Out drawer",
            "detail": "Trace the completed payout directly into the double-entry ledger to confirm balanced Merchant Wallet → Treasury lines.",
            "howTo": [
              "In the completed cash-out's Detail Drawer, click the linked Journal Entry ID.",
              "Inspect the journal entry detail drawer that opens."
            ],
            "expectedOutcome": "The journal entry drawer opens showing balanced `DEBIT MERCHANT_WALLET` and `CREDIT TREASURY` lines matching the exact payout amount to 3 decimal places."
          },
          {
            "id": "act11-s02-c5",
            "kind": "UI_BUTTON",
            "label": "Reject a second pending cash-out and verify reserved balance is freed",
            "detail": "Confirm rejecting a withdrawal requires a safeguard checklist and written reason, and immediately restores merchant capacity.",
            "howTo": [
              "Select a second pending cash-out on `/cashouts` (create a small `10.000 LYD` test cash-out in the Merchant Portal if needed) and click Reject.",
              "Complete the Reject Cash-Out Safeguard Checklist (`sg-reject-cashout`), enter a clear written reason (for example: 'Bank IBAN mismatch — please verify details'), and submit.",
              "Check the Merchant Portal (`{{merchantFront}}/portal/cashouts`) to confirm the rejected payout's amount is immediately available again."
            ],
            "expectedOutcome": "`POST /v1/admin/cashouts/:id/reject` marks the cash-out `REJECTED`, releases the reserved available balance immediately, and writes the rejection reason to the audit log."
          },
          {
            "id": "act11-s02-c6",
            "kind": "WORKER",
            "label": "Verify Libyan Sunday–Thursday business-hours cash-out SLA escalations",
            "detail": "Confirm `DeadlineWorker` pauses SLA clocks on Friday/Saturday and fires 75% reminder, 100% P2 case, and 200% P1 escalation.",
            "howTo": [
              "From your operator workstation / repo checkout, run the deadline worker tests below to verify Sunday–Thursday Libyan business-hours math and the 75% / 100% / 200% SLA thresholds.",
              "Optionally check Operations → Cases (`{{adminFront}}/cases`) after running Backfill Operator Cases (`cli-seed-case-showcase`) to see seeded `cashout.sla:<id>:{1,2}` cases."
            ],
            "command": "cd backend-rs && cargo test --workspace cashout_deadline",
            "expectedOutcome": "Tests confirm Friday/Saturday hours do not advance the SLA clock, 75% queues a reminder, 100% opens P2 `cashout.sla:<id>:1`, and 200% escalates to P1 `cashout.sla:<id>:2`."
          },
          {
            "id": "act11-s02-c7",
            "kind": "PARITY",
            "label": "Verify admin cash-out processing, ledger posting, and SLA alerts on core-rs",
            "detail": "Confirm process/reject endpoints, audit trail, journal entries, and SLA case keys match the documented contract.",
            "howTo": [
              "Check `/audit-logs` in the Admin Portal (`{{adminFront}}/audit-logs`) for the Process and Reject audit events you just created.",
              "Verify each event includes the actor, cash-out ID, bank reference or rejection reason, and zero leaked secrets."
            ],
            "expectedOutcome": "Process/reject actions, `CASHOUT` ledger postings, audit records, and SLA escalation keys all match the documented contract on `core-rs`."
          }
        ],
        "apis": [
          "GET /v1/admin/cashouts",
          "GET /v1/admin/cashouts/summary",
          "GET /v1/admin/cashouts/export",
          "GET /v1/admin/cashouts/summary/export",
          "GET /v1/admin/cashouts/:id",
          "POST /v1/admin/cashouts/:id/process",
          "POST /v1/admin/cashouts/:id/reject"
        ],
        "workers": [
          "DeadlineWorker"
        ],
        "transcripts": [],
        "safeguardCards": [
          "sg-process-cashout",
          "sg-reject-cashout"
        ],
        "dataActionIds": [
          "sbx-seed-demo",
          "cli-seed-case-showcase"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Admin cash-out listing, currency-separated summary and XLSX exports, safeguarded process/reject execution, and Libyan business-hours SLA monitoring run natively on `core-rs`."
        }
      },
      {
        "id": "act11-s03",
        "actId": "act-11",
        "sceneTitle": "Scene 11.3 · Maker-Checker Adjustments & Refund Inquiry",
        "title": "Adjustments, Maker-Checker Refunds & Refund Inquiry Worker",
        "narrative": "A customer returns a Sadaad order from Al-Noor Tech. You will launch the Adjustments desk prefilled from a transaction link, inspect all 5 adjustment types (Refund, Manual Credit, Manual Debit, Correction, Chargeback), prove that ONLY a different Finance user can approve an adjustment, watch the background execution job book the refund exactly once, and test what happens when an upstream payment rail times out (`UNKNOWN`) during a refund.",
        "portal": "admin-front",
        "routePath": "/adjustments",
        "persona": "Omar Al-Zintani (Treasury Analyst — Maker) + Huda Al-Fitouri (Finance Director — Checker)",
        "requiredAuthorities": [
          "adjustments.propose",
          "approvals.approve"
        ],
        "estimatedMinutes": 25,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings and at least one settled Sadaad/Fake Rails payment exists (find an attempt ID and merchant ID on `{{adminFront}}/transactions`).",
          "Sign in to the Admin Portal at `{{adminFront}}` as a provisioned Finance Maker account in Window A and as an independent Finance Checker account in Window B (private/incognito).",
          "Keep Fake Rails Tester UI open at `{{fakeRailsFront}}` (signed in with your environment's provisioned Fake Rails account) or use Data Lab's Chaos Preset (`fr-chaos-preset`) for the `UNKNOWN` refund inquiry test."
        ],
        "glossary": [
          {
            "term": "Ledger Adjustment",
            "meaning": "A governed financial correction (Refund, Manual Credit, Manual Debit, Correction, or Chargeback) that moves funds via a brand-new journal entry because past entries are immutable."
          },
          {
            "term": "Four-Eyes Finance Approval",
            "meaning": "Every adjustment requires two different authorized people — and for adjustments, only a user holding the Finance checker role is allowed to approve (Compliance or Security admins are refused)."
          },
          {
            "term": "Single Booking Owner",
            "meaning": "An architectural rule ensuring only one dedicated finalization function posts refund journal entries, so background retries or inquiry polls can never refund a merchant twice."
          },
          {
            "term": "Refund Inquiry Dry-Run",
            "meaning": "The safe default (`REFUND_INQUIRY_DRY_RUN=true`) when a payment rail returns `UNKNOWN` on a refund: the worker polls the rail for a clear answer, logs the result, and hands off to an operator case rather than auto-posting money blindly."
          },
          {
            "term": "Idempotent Refund Rail",
            "meaning": "A payment rail whose API guarantees that retrying a refund with the same reference will never credit the customer twice. Non-idempotent rails skip auto-polling and open an operator case immediately."
          }
        ],
        "learning": {
          "whyItExists": "Manual adjustments and refunds directly alter merchant balances and platform revenue. Enforcing Finance-only four-eyes approval plus single-owner ledger booking prevents both unauthorized wallet manipulation and double-booked refunds when an upstream bank times out.",
          "underTheHood": "The `/adjustments` desk supports Open, Executed, and All tabs and accepts `?attemptId=&merchantId=` URL query parameters when launched from a transaction row. Proposing any adjustment (Refund, Manual Credit, Manual Debit, Correction, or Chargeback) requires completing the `sg-propose-adjustment` safeguard checklist and returns HTTP 202 with a pending `ADJUSTMENT` approval request. Only an independent Finance checker may approve it. Approval returns HTTP 202 `QUEUED` and schedules an `ADJUSTMENT_EXECUTION` background job: for gateway refunds, one single booking owner posts the `FULL_REFUND` ledger entry. If the upstream rail returns `UNKNOWN`, the inquiry scheduler polls idempotent rails with 60s–1h backoff over 24 hours; under `REFUND_INQUIRY_DRY_RUN=true`, a definitive answer logs an audit event and opens operator case `refund.inquiry:<adjustmentId>` for human sign-off.",
          "keyInvariants": [
            "Only a different user with the Finance role may approve an `ADJUSTMENT` request — self-approval and non-Finance roles are blocked server-side.",
            "Executed adjustments are immutable; mistakes are fixed only by creating a new offsetting adjustment.",
            "Refund ledger postings go through a single booking owner so job retries can never double-book a refund.",
            "Under `REFUND_INQUIRY_DRY_RUN=true`, automated refund inquiries never silently move money; they audit the finding and open `refund.inquiry:<adjustmentId>`."
          ],
          "guideRefs": [
            "b08-08",
            "b08-13",
            "b04-05"
          ],
          "academyRefs": [
            "m6",
            "l-m6-6",
            "lab-cashout-adjustments"
          ],
          "watchOutFor": [
            "Approving an adjustment returns HTTP 202 `QUEUED`, not instant completion — wait for `BackgroundJobWorker` to finish `ADJUSTMENT_EXECUTION` and verify the final status is `EXECUTED`.",
            "Rails without idempotent-refund support never auto-replay; they open a `refund.inquiry:<adjustmentId>` case right away to avoid double-refunding a buyer."
          ]
        },
        "checks": [
          {
            "id": "act11-s03-c1",
            "kind": "ROUTE",
            "label": "Open Adjustments with transaction query prefill and inspect status tabs",
            "detail": "Confirm navigating from a transaction pre-populates the Propose Adjustment form and all three status tabs load cleanly.",
            "howTo": [
              "Open `{{adminFront}}/transactions`, pick a settled payment attempt, and copy its Attempt ID and Merchant ID (or click its Refund/Adjust action link).",
              "Visit `{{adminFront}}/adjustments?attemptId=<ATTEMPT_ID>&merchantId=<MERCHANT_ID>`.",
              "Verify the Propose Adjustment dialog automatically prefills the attempt and merchant fields.",
              "Close the modal briefly and click through the Open, Executed, and All tabs to confirm each tab loads cleanly."
            ],
            "expectedOutcome": "Query parameters prefill the adjustment form automatically and the Open, Executed, and All tabs load without errors."
          },
          {
            "id": "act11-s03-c2",
            "kind": "DIALOG",
            "label": "Inspect all 5 adjustment types and propose a Refund with safeguard confirmation",
            "detail": "Verify dynamic validation for Refund, Manual Credit, Manual Debit, Correction, and Chargeback, then submit a Refund proposal.",
            "howTo": [
              "Click Propose Adjustment on `{{adminFront}}/adjustments`.",
              "Switch the Adjustment Type selector through all 5 options: `REFUND`, `MANUAL_CREDIT`, `MANUAL_DEBIT`, `CORRECTION`, and `CHARGEBACK`, observing how required fields adapt for each type.",
              "Select `REFUND` for your settled payment attempt, enter a clear reason, complete the Propose Adjustment Safeguard Checklist (`sg-propose-adjustment`), and click Submit."
            ],
            "expectedOutcome": "`POST /v1/admin/adjustments` validates type-specific fields, enforces the safeguard checklist, and returns HTTP 202 with a pending `ADJUSTMENT` approval request."
          },
          {
            "id": "act11-s03-c3",
            "kind": "INVARIANT",
            "label": "Prove Finance is the sole allowed checker role for adjustments",
            "detail": "Verify non-Finance staff (or the original maker) cannot approve an adjustment, while a second Finance checker queues execution.",
            "howTo": [
              "First, in Window A (as the Maker), open `{{adminFront}}/approvals` and confirm you cannot self-approve your own adjustment.",
              "If you have a Compliance-only or Security-only test user (or via automated role test), verify attempting `POST /v1/admin/approvals/:id/approve` returns HTTP 403 `DOMAIN_CHECKER_REQUIRED`.",
              "Now switch to Window B signed in as the independent Finance Checker, open `{{adminFront}}/approvals`, review the adjustment diff, and click Approve."
            ],
            "expectedOutcome": "Self-approval and non-Finance roles are blocked; the independent Finance checker receives HTTP 202 `QUEUED` and enqueues an `ADJUSTMENT_EXECUTION` background job."
          },
          {
            "id": "act11-s03-c4",
            "kind": "WORKER",
            "label": "Verify background adjustment execution books the refund exactly once",
            "detail": "Track the queued `ADJUSTMENT_EXECUTION` job to completion and confirm a single balanced `FULL_REFUND` journal entry is posted.",
            "howTo": [
              "Open System → Jobs & Outbox (`{{adminFront}}/system/jobs-outbox`) and watch the `ADJUSTMENT_EXECUTION` job complete.",
              "Return to `{{adminFront}}/adjustments` (Executed tab) and confirm your refund transitioned `PENDING → EXECUTING → EXECUTED`.",
              "Open `{{adminFront}}/finance/journal-entries` and verify exactly one balanced `FULL_REFUND` entry exists for that adjustment."
            ],
            "expectedOutcome": "The refund completes as `EXECUTED` with one balanced `FULL_REFUND` journal entry; re-running the job is idempotent and cannot double-book."
          },
          {
            "id": "act11-s03-c5",
            "kind": "WORKER",
            "label": "Verify Refund Inquiry dry-run handling when an upstream rail returns UNKNOWN",
            "detail": "Trigger a simulated `UNKNOWN` refund response in Fake Rails and confirm the inquiry worker polls safely without silently moving money.",
            "howTo": [
              "In UAT Studio's Data Lab (or Fake Rails at `{{fakeRailsFront}}`), apply the `unknown-drift` or `timeout` chaos preset (`fr-chaos-preset`) to your test rail.",
              "Propose and approve a second test refund against a settled payment on that rail (or run the refund inquiry test command below from your operator workstation / repo checkout).",
              "Observe the adjustment stays `EXECUTING`, `BackgroundJobWorker` schedules `REFUND_INQUIRY` retries with backoff, and once the rail gives a definitive answer (after resetting chaos to `healthy`), `REFUND_INQUIRY_DRY_RUN=true` audits the result and opens operator case `refund.inquiry:<adjustmentId>` on `{{adminFront}}/cases`.",
              "Remember to reset Fake Rails chaos back to `healthy` when finished."
            ],
            "command": "cd backend-rs && cargo test --workspace refund_inquiry",
            "expectedOutcome": "Under `REFUND_INQUIRY_DRY_RUN=true`, the worker never auto-books a reconciled refund; it logs `REFUND_INQUIRY_DRY_RUN` and hands off to operator case `refund.inquiry:<adjustmentId>`."
          },
          {
            "id": "act11-s03-c6",
            "kind": "PARITY",
            "label": "Confirm adjustment approval execution and refund inquiry contract on core-rs",
            "detail": "Verify Finance checker enforcement, asynchronous 202 queueing, and refund ledger entries conform end-to-end.",
            "howTo": [
              "From your operator workstation / repo checkout, run the backend adjustment governance test command below.",
              "Inspect the test output to confirm Finance checker enforcement, asynchronous 202 queueing, idempotent job execution, and single-owner refund booking all pass."
            ],
            "command": "cd backend-rs && cargo test --workspace adjustment",
            "expectedOutcome": "All adjustment governance, job execution, and refund inquiry tests pass cleanly on `core-rs`."
          }
        ],
        "apis": [
          "GET /v1/admin/adjustments",
          "POST /v1/admin/adjustments",
          "POST /v1/admin/approvals/:id/approve",
          "GET /v1/admin/jobs"
        ],
        "workers": [
          "BackgroundJobWorker"
        ],
        "transcripts": [],
        "safeguardCards": [
          "sg-propose-adjustment"
        ],
        "dataActionIds": [
          "sbx-seed-demo",
          "fr-chaos-preset",
          "cli-seed-case-showcase"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Adjustment proposals, Finance-only four-eyes approval dispatch, asynchronous `ADJUSTMENT_EXECUTION`, single-owner refund booking, and `REFUND_INQUIRY` dry-run handling all execute natively on `core-rs`."
        }
      },
      {
        "id": "act11-s04",
        "actId": "act-11",
        "sceneTitle": "Scene 11.4 · Chargebacks, Encrypted Evidence & Dispute Deadlines",
        "title": "Disputes & Chargebacks — Merchant & Admin Encrypted Vault Evidence",
        "narrative": "A cardholder disputes a 1,250.000 LYD purchase at Al-Noor Tech. The dispute immediately sets aside funds in the Chargeback Reserve GL account. You will open a dispute, sign in as the merchant to upload signed delivery proof into the encrypted object-storage vault, prove antivirus quarantine blocks downloads until a file is scanned clean (`ACTIVE`), review and submit the evidence in the Admin Portal, and verify automated T-72h/24h reminders and auto-expiry deadlines.",
        "portal": "admin-front",
        "routePath": "/disputes",
        "persona": "Tariq Al-Mansouri (Al-Noor Merchant Admin) + Finance/Ops Dispute Handler (FINANCE)",
        "requiredAuthorities": [
          "dispute:read",
          "payments.read"
        ],
        "estimatedMinutes": 30,
        "beforeYouStart": [
          "Confirm your target environment is configured in UAT Studio's Run Settings, including the object storage service (`{{objectStorage}}`).",
          "Sign in to the Admin Portal (`{{adminFront}}`) using a provisioned Finance/Operations admin account in Window A and the Merchant Portal (`{{merchantFront}}`) using a provisioned Merchant Admin account in Window B.",
          "Create a tiny test PDF or PNG file on your machine (for example `printf '%%PDF-1.4\n%% UAT delivery receipt\n' > /tmp/uat-receipt.pdf`) to upload as dispute evidence."
        ],
        "glossary": [
          {
            "term": "Chargeback Dispute",
            "meaning": "A formal challenge filed by a cardholder through their bank claiming a payment was unauthorized or goods were not delivered; merchants have a strict deadline to submit proof."
          },
          {
            "term": "Chargeback Reserve",
            "meaning": "A dedicated General Ledger escrow account where disputed funds are held immediately upon dispute intake so the merchant cannot withdraw the disputed money before the bank rules."
          },
          {
            "term": "Encrypted Evidence Vault",
            "meaning": "Shared object storage that encrypts every uploaded document with a unique per-file data key wrapped by a master key-encryption key, protected by retention locks."
          },
          {
            "term": "Antivirus Quarantine Gate",
            "meaning": "A security rule that blocks downloading any uploaded file while its antivirus status is `PENDING` or `QUARANTINED`; only clean `ACTIVE` files can be downloaded."
          },
          {
            "term": "Representment",
            "meaning": "The formal evidence package (invoice, delivery receipt, customer communication) submitted back to the card network to contest a chargeback."
          }
        ],
        "learning": {
          "whyItExists": "Chargebacks carry strict card-network deadlines and sensitive customer documents (invoices, IDs, delivery receipts). Encrypting attachments in the plane-scoped vault with mandatory antivirus gating stops malware from reaching staff or banks, while automatic Chargeback Reserve postings protect the gateway if a merchant drains their wallet mid-dispute.",
          "underTheHood": "Disputes arrive either automatically via a `DISPUTE_INTAKE` background job (triggered by a webhook or a `CHARGEBACK` row in a partner statement, deduplicated by gateway + external reference) or manually via `POST /v1/admin/disputes`. Intake sets an `evidence_due_at` deadline and books `CHARGEBACK_RESERVE` entries. Merchants reply on `/portal/disputes` and upload attachments encrypted at rest in plane-scoped object storage with a storage retention lock; files cannot be downloaded until antivirus scanning marks them `ACTIVE`. On `/disputes`, admin staff inspect clean evidence, click Submit Evidence, and later record the ruling (`CHARGEBACK_WON` / `CHARGEBACK_RESERVE_AND_LOST`). `DeadlineWorker` sends T-72h and T-24h reminders, automatically expires unanswered disputes past `evidence_due_at` to `EXPIRED` (emitting a `dispute.closed` outbox event), and monitors the 30-day card-network ruling SLA.",
          "keyInvariants": [
            "Dispute attachments are encrypted at rest and CANNOT be downloaded while antivirus status is `PENDING` or `QUARANTINED` — only `ACTIVE` files stream.",
            "Dispute intake immediately reserves disputed funds in `CHARGEBACK_RESERVE`.",
            "Unanswered disputes past `evidence_due_at` automatically transition to `EXPIRED` and emit `dispute.closed` on the outbox.",
            "Retention and deletion honor object-storage legal/retention locks and remove child `dispute_attachments` cleanly before expired parent disputes."
          ],
          "guideRefs": [
            "b08-09",
            "b08-08",
            "b12-12"
          ],
          "academyRefs": [
            "m6",
            "l-m6-7"
          ],
          "watchOutFor": [
            "If ClamAV is running in your environment, you can also test uploading the standard harmless EICAR antivirus test string to see quarantine blocking in action.",
            "Verify that in the Merchant Portal (`/portal/disputes`), Al-Noor Tech sees ONLY its own disputes (strict tenant isolation)."
          ]
        },
        "checks": [
          {
            "id": "act11-s04-c1",
            "kind": "API",
            "label": "Open disputes via automated intake and manual admin creation",
            "detail": "Confirm disputes deduplicate on gateway + external reference, set an evidence deadline, and reserve funds in Chargeback Reserve.",
            "howTo": [
              "In the Admin Portal (`{{adminFront}}/disputes`), click New Dispute (or trigger a chargeback via statement/webhook intake).",
              "Select a settled payment attempt belonging to your demo merchant, enter an external dispute reference (for example `CB-UAT-001`), set an evidence due date 5 days from today, and submit.",
              "Try submitting the exact same gateway + external reference a second time to verify deduplication prevents duplicate disputes.",
              "Check `/finance/journal-entries` to confirm `CHARGEBACK_RESERVE` postings or drafts were created."
            ],
            "expectedOutcome": "The dispute is created with `evidence_due_at` set, duplicate intake for the same `(gateway, externalRef)` is ignored/deduplicated, and `CHARGEBACK_RESERVE` ledger entries appear."
          },
          {
            "id": "act11-s04-c2",
            "kind": "ROUTE",
            "label": "Respond as the merchant and upload an encrypted evidence file on /portal/disputes",
            "detail": "Submit a merchant representment note and attach a PDF receipt stored encrypted in the plane-scoped object vault.",
            "howTo": [
              "Switch to Window B signed in to the Merchant Portal (`{{merchantFront}}`) using your provisioned Merchant Admin account and open Disputes (`{{merchantFront}}/portal/disputes`).",
              "Confirm ONLY your merchant's disputes are visible, then open the dispute you created in the previous check.",
              "Enter a representment explanation (for example: 'Signed delivery receipt from Tripoli courier attached') and upload `/tmp/uat-receipt.pdf`."
            ],
            "command": "printf '%%PDF-1.4\n%% UAT delivery receipt for Al-Noor Tech\n' > /tmp/uat-receipt.pdf",
            "expectedOutcome": "`POST /v1/merchant/disputes/:id/attachments` stores the file encrypted in plane-scoped object storage with a retention lock and displays its antivirus scan status."
          },
          {
            "id": "act11-s04-c3",
            "kind": "INVARIANT",
            "label": "Verify antivirus quarantine blocks unscanned/infected downloads until ACTIVE",
            "detail": "Confirm unscanned or quarantined files are refused, clean `ACTIVE` files download decrypted, and draft attachments can be deleted.",
            "howTo": [
              "Confirm via the UI (or via the automated storage tests below from your operator workstation / repo checkout) that downloading an attachment in `PENDING` or `QUARANTINED` state is refused with HTTP 403/409.",
              "Wait for the clean receipt PDF to reach `ACTIVE` status, then click Download and verify the file opens cleanly with identical contents.",
              "Upload a second draft test file and click Delete to confirm an unsubmitted draft attachment detaches cleanly."
            ],
            "command": "cd backend-rs && cargo test --workspace dispute_attachment",
            "expectedOutcome": "Quarantined or pending files cannot be downloaded; `ACTIVE` files stream decrypted with verified integrity; draft deletions succeed cleanly."
          },
          {
            "id": "act11-s04-c4",
            "kind": "DIALOG",
            "label": "Inspect evidence in the Admin Disputes drawer, submit representment & trace reserve",
            "detail": "Download the merchant's clean evidence in the Admin Portal, submit it to the scheme, and check the Chargeback Reserve ledger entry.",
            "howTo": [
              "Switch back to Window A (Admin Portal at `{{adminFront}}/disputes`) and click the dispute to open its Detail Drawer.",
              "Download the merchant's `ACTIVE` receipt PDF to confirm staff can view the decrypted file.",
              "Click Submit Evidence and confirm the dispute status advances to `EVIDENCE_SUBMITTED`.",
              "Inspect the linked Chargeback Reserve journal entry to verify debits and credits balance to the dirham."
            ],
            "expectedOutcome": "Dispute status transitions to `EVIDENCE_SUBMITTED`, an audit log entry records the submission, and `CHARGEBACK_RESERVE` ledger entries balance cleanly."
          },
          {
            "id": "act11-s04-c5",
            "kind": "WORKER",
            "label": "Verify dispute deadline reminders (T-72h/24h), auto-expiry & 30-day ruling SLA",
            "detail": "Confirm `DeadlineWorker` sends timely reminders, auto-expires missed evidence deadlines with a `dispute.closed` event, and monitors the 30-day ruling SLA.",
            "howTo": [
              "From your operator workstation / repo checkout, run the dispute deadline worker tests below to verify T-72h and T-24h reminders, automatic transition to `EXPIRED` when `evidence_due_at` passes, `dispute.closed` outbox emission, and 30-day ruling SLA alerts.",
              "Optionally check `/system/jobs-outbox` for `dispute.closed` outbox records if a lapsed dispute exists."
            ],
            "command": "cd backend-rs && cargo test --workspace dispute_deadline",
            "expectedOutcome": "Reminders fire at T-72h and T-24h, unanswered overdue disputes auto-expire to `EXPIRED` with a `dispute.closed` outbox event, and overdue rulings trigger the 30-day SLA alert."
          },
          {
            "id": "act11-s04-c6",
            "kind": "PARITY",
            "label": "Confirm end-to-end dispute intake, encrypted vault storage & deadlines on core-rs",
            "detail": "Verify encrypted vault locks, antivirus gating, Chargeback Reserve postings, and deadline transitions all pass cleanly.",
            "howTo": [
              "From your operator workstation / repo checkout, run the full dispute test suite command below.",
              "Verify every intake, encrypted vault attachment, antivirus quarantine, Chargeback Reserve, and deadline test reports `ok`."
            ],
            "command": "cd backend-rs && cargo test --workspace dispute",
            "expectedOutcome": "All dispute lifecycle, encrypted vault attachment, antivirus quarantine, and deadline tests pass on `core-rs`."
          }
        ],
        "apis": [
          "GET /v1/admin/disputes",
          "POST /v1/admin/disputes",
          "POST /v1/admin/disputes/:id/submit-evidence",
          "GET /v1/merchant/disputes",
          "POST /v1/merchant/disputes/:id/respond",
          "POST /v1/merchant/disputes/:id/attachments",
          "GET /v1/merchant/disputes/:id/attachments/:attachmentId",
          "DELETE /v1/merchant/disputes/:id/attachments/:attachmentId"
        ],
        "workers": [
          "BackgroundJobWorker",
          "DeadlineWorker",
          "ObjectStorageMaintenanceWorker"
        ],
        "transcripts": [],
        "safeguardCards": [],
        "dataActionIds": [
          "cli-seed-synthetic-compact",
          "cli-seed-case-showcase",
          "sbx-seed-demo"
        ],
        "rustParity": {
          "status": "EXACT",
          "note": "Dispute intake, encrypted shared object-storage attachments with antivirus quarantine gating, Chargeback Reserve postings, and dispute deadline tracking run natively on `core-rs`."
        }
      }
    ]
  }
];
