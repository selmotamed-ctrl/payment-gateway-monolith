import type { StepContent } from "../types.ts";

export const CHAPTER6_CONTENT: Record<string, StepContent> = {
  "act08-s01": {
    shape: "Form Walkthrough",
    estimatedMinutes: 20,
    termIds: ["payment-link", "payment-attempt", "rail", "expiry"],
    optionalDataLab: [
      { actionId: "dl-pg-reset-links-pos", label: "Scoped reset payment links & POS sessions" },
      { actionId: "dl-pg-backdate-expiry", label: "Backdate Sandbox record expiry/time field" },
    ],
    behindTheScenes: [
      "Checkout URLs always use the public link key (lk_ or sbx_), never the internal UUID.",
      "Pairing a POS screen displays a one-time pairing token (authToken) that is never returned again by list endpoints.",
      "The fullscreen POS Screen maintains an authenticated SSE stream with frame deduplication and exponential backoff reconnect up to 8 retries.",
    ],
    checks: [{
      id: "v3-edfali-chain", kind: "system", verifierId: "v3-edfali-chain",
      label: "Verify active Edfali Sandbox chain",
      description: "Confirms the Sandbox Edfali version, rail, route, and verified credentials are ready for payment links.",
      expected: "The active Edfali version links an enabled Sandbox environment, API key method, five flows, LYD OTP rail, active route and verified credentials.",
    }],
    confirmations: [
      { id: "link-created", label: "I created a Payment Link, copied its public checkout URL, opened QR Code, and inspected Attempts Inspector." },
      { id: "pos-screen", label: "I created a POS terminal, paired a screen, saw the one-time pairing token, and opened /portal/pos/screen/:code." },
      { id: "cancelled", label: "I cancelled the test link and confirmed Cancel is disabled once CANCELLED." },
    ],
    failureHints: [
      { symptom: "Generate QR is disabled or Copy warns there is no public key.", fix: "Reload the page after creation; a link without a public key cannot build a checkout URL." },
      { symptom: "Create Terminal refuses to save.", fix: "Select an active Application and enter a Terminal Name of at least 2 characters." },
      { symptom: "Pairing token disappeared after closing Screen created.", fix: "It is shown once by design. Pair a fresh screen if you need a new pairing token." },
    ],
    engineeringReference: {
      title: "Merchant links & POS source",
      lines: [
        "merchant-front /portal/links — Payment Links; merchant-front /portal/pos — POS Terminals; merchant-front /portal/pos/screen/:code — POS Screen.",
        "Dialogs: merchant-front inline dialog Payment Link, merchant-front inline dialog QR Code, merchant-front inline dialog Attempts Inspector, merchant-front inline dialog Create Terminal.",
        "Optional Sandbox Data Lab helpers: dl-pg-reset-links-pos, dl-pg-backdate-expiry.",
      ],
    },
  },
  "act08-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["guard-pipeline", "velocity-rule", "idempotency-key", "aml-hold"],
    optionalDataLab: [],
    behindTheScenes: [
      "All 22 guard stages execute inside a single PostgreSQL transaction, checking idempotent replay before locking the link row or reserving a slot.",
      "Stages 9–16 persist a terminal BLOCKED attempt on refusal while exposing only neutral customer message codes (PAYMENT_CANNOT_BE_PROCESSED, PAYMENT_IN_PROGRESS, PAYMENT_UNDER_REVIEW).",
      "Fee bearer calculations (MERCHANT_ABSORBS, PAYER_SURCHARGE, SPLIT) use exact Decimal scale-4 arithmetic with a single rounding step.",
    ],
    checks: [{
      id: "v3-edfali-chain", kind: "system", verifierId: "v3-edfali-chain",
      label: "Verify active Edfali Sandbox chain",
      description: "Confirms the Sandbox route resolved by the guard pipeline is active and verified.",
      expected: "The active Edfali version links an enabled Sandbox environment, API key method, five flows, LYD OTP rail, active route and verified credentials.",
    }],
    confirmations: [
      { id: "fee-bearers-compared", label: "I compared MERCHANT_ABSORBS vs PAYER_SURCHARGE Amount Charged on Sandbox checkout links." },
      { id: "visible-rails-filtered", label: "I verified Allowed rails and amount limits hide ineligible rails on checkout." },
      { id: "guard-invariants", label: "I traced all 22 guard stages, replay protection, blocked-attempt auditing, and AML_HOLD slot reservation." },
    ],
    failureHints: [
      { symptom: "Initiate fails with VELOCITY_REJECT.", fix: "An active velocity rule fired at Stage 15 before slot reservation; inspect rules in Admin Pricing & Limits." },
      { symptom: "Self-payment is rejected.", fix: "SELF_PAYMENT_POLICY defaults to BLOCK at Stage 11." },
      { symptom: "No rails appear at checkout.", fix: "Check Allowed rails on the link, amount min/max on the rail, and route health/credentials in Admin." },
    ],
    engineeringReference: {
      title: "22-stage Guard pipeline & Visible Rails",
      lines: [
        "Crate: pg-guard (backend-rs/crates/pg-guard/src/pipeline.rs — 22-stage run_guard).",
        "Core routes: checkout/visible_rails.rs (rail & route exclusion predicates) and checkout/pay.rs (build_breakdown fee bearers).",
      ],
    },
  },
  "act08-s03": {
    shape: "Investigation",
    estimatedMinutes: 20,
    termIds: ["collection-mode", "rail", "otp"],
    optionalDataLab: [],
    behindTheScenes: [
      "Checkout maps all 9 collection modes onto 5 reusable renderers (OTP form, redirect, embedded widget, QR/code, and push/transfer) based on clientAction.kind.",
      "RedirectRenderer enforces allowlisted return/redirect hosts, EmbeddedWidgetRenderer isolates third-party scripts/iframes with SRI and postMessage callbacks, and QrOrCodeRenderer allows only safe URI schemes.",
    ],
    checks: [{
      id: "v3-sandbox-routes", kind: "system", verifierId: "v3-sandbox-routes",
      label: "Verify all 20 Sandbox checkout routes",
      description: "Confirms all twenty Sandbox checkout pairs have an active emulator route and verified credentials.",
      expected: "All twenty expected Sandbox checkout pairs have one active emulator route with verified credentials and a reported health state.",
    }],
    confirmations: [
      { id: "otp-checked", label: "I saw the OTP form renderer (Enter Verification Code / Verify & Pay) on an OTP_PULL rail." },
      { id: "redirect-embedded-qr", label: "I tested Redirect, Embedded widget, and QR/Push rails against Fake Rails and matched all 9 collection modes to the 5 renderers." },
    ],
    failureHints: [
      { symptom: "A rail is missing on the Sandbox checkout page.", fix: "Confirm Allowed rails on the link is blank and re-run Check Now to confirm all 20 Sandbox routes are active." },
      { symptom: "Embedded widget shows a loading error.", fix: "Confirm Fake Rails (:8447) is reachable and its self-signed certificate is accepted in your browser." },
    ],
    engineeringReference: {
      title: "5 Checkout renderers & 9 collection modes",
      lines: [
        "Renderers: checkout-front OtpFormRenderer, checkout-front RedirectRenderer, checkout-front EmbeddedWidgetRenderer, checkout-front QrOrCodeRenderer, checkout-front PushOrTransferRenderer.",
        "Collection modes: OTP_PULL, REDIRECT, EMBEDDED, PUSH_APPROVAL, QR_DISPLAY, PAY_CODE, DEEP_LINK, MANUAL, HYBRID.",
      ],
    },
  },
  "act08-s04": {
    shape: "Form Walkthrough",
    estimatedMinutes: 15,
    termIds: ["checkout", "sandbox-plane", "live-plane"],
    optionalDataLab: [],
    behindTheScenes: [
      "/pay/status polls GET v1/return/:attempt_token?format=json every 6 seconds up to 15 times and stops immediately on terminal statuses.",
      "Sending a Sandbox link key to the Live core (or vice versa) fails closed with HTTP 409 ENVIRONMENT_PLANE_MISMATCH, and the Sandbox inspector refuses Live links with HTTP 403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK.",
    ],
    checks: [{
      id: "area-a04-pay-summary", kind: "system", verifierId: "area-a04-pay-summary",
      label: "Verify Checkout pay summary responds cleanly",
      description: "Confirms the public checkout endpoint serves summary metadata cleanly on the Sandbox plane.",
      expected: "Checkout pay summary responds cleanly with plane-consistent metadata.",
    }],
    confirmations: [
      { id: "not-found", label: "Opening / and an unknown Checkout path both displayed the 404 NotFound screen with Go Back." },
      { id: "status-page", label: "I tested /pay/status with no token, a bogus reference, and a real PA- reference." },
      { id: "help-and-fence", label: "I saw the Test mode banner and Help & Support drawer on a Sandbox link and verified the Live plane fence boundary." },
    ],
    failureHints: [
      { symptom: "/pay/status shows This Payment Link Is No Longer Available for a real reference.", fix: "Check you copied the exact PA- reference from a Sandbox payment on this server with no extra spaces." },
      { symptom: "Test-mode banner is missing on a checkout link.", fix: "Confirm the link key starts with sbx_ and came from Sandbox Checkout Links." },
    ],
    engineeringReference: {
      title: "Checkout utility pages, Help drawer & plane fence",
      lines: [
        "checkout-front / — Home; checkout-front /pay/status — Returning from the payment provider; checkout-front catch-all NotFound — The page you are looking for does not exist.",
        "Drawer: checkout-front CheckoutHelpDrawer (Help & Support). Plane fence: 409 ENVIRONMENT_PLANE_MISMATCH, 403 SANDBOX_INSPECTOR_FORBIDDEN_ON_LIVE_LINK.",
      ],
    },
  },
  "act06-s03": {
    shape: "Investigation",
    estimatedMinutes: 25,
    termIds: ["sandbox-studio", "live-mirror", "sandbox-plane", "live-plane", "event-feed"],
    optionalDataLab: [
      { actionId: "dl-sbx-seed-demo", label: "Seed Sandbox demo workspace (funded wallet, application, links, POS, token)" },
    ],
    behindTheScenes: [
      "All 11 native Sandbox Studio pages and all 15 Sandbox Live Mirror routes read and write strictly through payment_gateway_sandbox.",
      "The Merchant router guard keeps users inside Sandbox when clicking mirrored links and blocks unmirrored Live routes until you press Exit sandbox.",
    ],
    checks: [{
      id: "v3-sandbox-demo-workspace", kind: "system", verifierId: "v3-sandbox-demo-workspace",
      label: "Verify Sandbox demo workspace",
      description: "Confirms the Sandbox merchant has at least 1 LYD wallet, 1 application, and 3 payment links.",
      expected: "Sandbox overview reports plane SANDBOX and the merchant workspace is seeded.",
    }],
    confirmations: [
      { id: "native-11", label: "I visited all 11 native Sandbox Studio pages and inspected all 6 creation/refund dialogs." },
      { id: "mirror-15", label: "I checked the Sandbox Live Mirror routes and confirmed the router blocks unmirrored Live pages until Exit sandbox." },
      { id: "isolated", label: "I pressed Exit sandbox and confirmed my Sandbox PA- reference does not appear in Live Payments." },
    ],
    failureHints: [
      { symptom: "Sandbox Overview shows zero wallets or links.", fix: "Click Seed demo workspace on /portal/sandbox/overview (or use optional Data Lab dl-sbx-seed-demo for the lab merchant)." },
      { symptom: "Clicking a Live link stays inside Sandbox.", fix: "Expected router guard behavior; press Exit sandbox in the Sandbox banner to navigate to /portal/dashboard?live=1." },
    ],
    engineeringReference: {
      title: "Merchant Sandbox Studio (11 native + 15 mirror + 6 dialogs)",
      lines: [
        "merchant-front /portal/sandbox/overview — Sandbox Overview",
        "merchant-front /portal/sandbox/wallets — Sandbox Wallets",
        "merchant-front /portal/sandbox/wallets/:id — wallet name / \"Sandbox Wallet\"",
        "merchant-front /portal/sandbox/applications — Sandbox Applications",
        "merchant-front /portal/sandbox/applications/:id — application name / \"Sandbox Application\"",
        "merchant-front /portal/sandbox/links — Sandbox Checkout Links",
        "merchant-front /portal/sandbox/links/:id — link title / \"Sandbox Link\"",
        "merchant-front /portal/sandbox/payments — Sandbox Payments & Ledger",
        "merchant-front /portal/sandbox/payments/:id — Sandbox Payment",
        "merchant-front /portal/sandbox/accounts — Fake Rails Test Accounts",
        "merchant-front /portal/sandbox/tokens — Sandbox API Keys & Webhooks",
        "merchant-front /portal/sandbox/mirror/cashouts — Cash-Outs",
        "merchant-front /portal/sandbox/mirror/disputes — Disputes",
        "merchant-front /portal/sandbox/mirror/pos — POS Terminals",
        "merchant-front /portal/sandbox/mirror/pos/screen/:code — POS Screen",
        "merchant-front /portal/sandbox/mirror/credentials — Merchant Credentials",
        "merchant-front /portal/sandbox/mirror/team — Team & Roles",
        "merchant-front /portal/sandbox/mirror/webhooks — Webhooks",
        "merchant-front /portal/sandbox/mirror/tokens — Developer Tokens",
        "merchant-front /portal/sandbox/mirror/developers/events — Events & OpenAPI",
        "merchant-front /portal/sandbox/mirror/statements — Statements",
        "merchant-front /portal/sandbox/mirror/reports — Reports",
        "merchant-front /portal/sandbox/mirror/reports/studio — Report Studio",
        "merchant-front /portal/sandbox/mirror/reports/chrome — Report Branding",
        "merchant-front /portal/sandbox/mirror/reports/chrome/needs-migration — Needs Migration",
        "merchant-front /portal/sandbox/mirror/reports/needs-migration — Reports Needing Migration",
        "merchant-front inline dialog Create sandbox wallet",
        "merchant-front inline dialog Create sandbox application",
        "merchant-front inline dialog Create sandbox payment link",
        "merchant-front inline dialog Refund sandbox payment",
        "merchant-front inline dialog Create test account",
        "merchant-front inline dialog Create sandbox API token",
      ],
    },
  },
  "act06-s02": {
    shape: "Form Walkthrough",
    estimatedMinutes: 20,
    termIds: ["api-token", "webhook", "webhook-signature", "outbox", "event-feed"],
    optionalDataLab: [],
    behindTheScenes: [
      "Token mutations require token:manage (held by MERCHANT_ADMIN); token secrets and webhook signing secrets are shown once and never readable again.",
      "MerchantWebhookWorker signs deliveries with Standard Webhooks headers (webhook-id, webhook-timestamp, webhook-signature), pins public DNS via pg-egress without redirects, retries transient faults up to 8 times, and parks non-retryable 4xx/3xx/unsafe URLs immediately.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Merchant portal is reachable",
      description: "Confirms all four portals answer HTTP 200 before testing developer tokens and webhooks.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "token-tested", label: "I created a v2 token, verified the one-time Secret card disappeared after reload, edited IP Whitelist, and revoked it." },
      { id: "webhook-tested", label: "I added a webhook endpoint, queued Send Test Event, and inspected Delivery Attempts." },
      { id: "cleanup-done", label: "I disabled the temporary webhook endpoint so it does not keep retrying." },
    ],
    failureHints: [
      { symptom: "Create Token button is hidden.", fix: "Sign in as a MERCHANT_ADMIN holding token:manage." },
      { symptom: "Test delivery immediately becomes PARKED.", fix: "Expected for non-HTTPS, private/loopback, or non-retryable 4xx URLs; open Attempts to inspect the exact reason." },
    ],
    engineeringReference: {
      title: "Developer tokens, webhooks & MerchantWebhookWorker",
      lines: [
        "merchant-front /portal/developers/tokens — Developer Tokens; merchant-front /portal/developers/webhooks — Webhooks.",
        "Dialogs: merchant-front inline dialog Create Token, merchant-front inline dialog Edit IP allowlist.",
        "Worker: MerchantWebhookWorker (Standard Webhooks headers, 8 retries, 24h rotation overlap, 5-day auto-disable).",
      ],
    },
  },
  "act16-s05": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["api-token", "event-feed", "webhook"],
    optionalDataLab: [],
    behindTheScenes: [
      "External event feed reads (GET /internal/merchant/external/events) require event:read or payment:read on a v2 token; missing scope returns HTTP 403 INSUFFICIENT_SCOPE.",
      "Cursor pagination queries id < cursor ORDER BY id DESC with limit clamped 1..=200 so incoming events never shift pages.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Merchant portal is reachable",
      description: "Confirms the Merchant portal serves cleanly for Events & OpenAPI inspection.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "tabs-checked", label: "I inspected Event Replay, Event Schemas, and OpenAPI Contract on /portal/developers/events." },
      { id: "v2-and-scope", label: "I verified the v2 badge on Developer Tokens and confirmed missing event:read returns HTTP 403 INSUFFICIENT_SCOPE." },
    ],
    failureHints: [
      { symptom: "Load older events button is not displayed.", fix: "hasMore is false when 50 or fewer matching events exist." },
      { symptom: "External event feed returns HTTP 403 INSUFFICIENT_SCOPE.", fix: "Expected when the v2 token lacks event:read and payment:read; issue a token with event:read to verify HTTP 200." },
    ],
    engineeringReference: {
      title: "Scoped v2 API Tokens & Cursor Event Feed",
      lines: [
        "merchant-front /portal/developers/events — Events & OpenAPI (Event Replay, Event Schemas, OpenAPI Contract).",
        "Evolution tags: EVO-V2-TOKENS, EVO-EVENT-FEED (7 closed scopes, cursor pagination).",
      ],
    },
  },
};
