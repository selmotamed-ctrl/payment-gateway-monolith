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
      "Checkout URLs always use the public link key (`key` / `linkKey`), never the internal UUID.",
      "Creating a POS screen returns a one-time pairing secret (`authToken`) that is never returned again by the list endpoint.",
    ],
    checks: [{
      id: "v3-edfali-chain", kind: "system", verifierId: "v3-edfali-chain",
      label: "Verify active Edfali Sandbox chain",
      description: "Confirms the Sandbox Edfali version, rail, route, and verified credentials are ready for payment links.",
      expected: "The active Edfali version links an enabled Sandbox environment, API key method, five flows, LYD OTP rail, active route and verified credentials.",
    }],
    confirmations: [
      { id: "link-created", label: "I created a Payment Link, opened its QR Code, and inspected the Attempts Inspector." },
      { id: "pos-screen", label: "I created a POS terminal, paired a screen, and opened /portal/pos/screen/:code." },
      { id: "cancelled", label: "I cancelled the test link and confirmed it can no longer be cancelled again." },
    ],
    failureHints: [
      { symptom: "Generate QR is disabled or Copy warns there is no public key.", fix: "Reload the page after creation; a link without a public key cannot build a checkout URL." },
      { symptom: "Create Terminal refuses to save.", fix: "Select an application and enter a terminal name of at least two characters." },
      { symptom: "Pairing token disappeared after closing the card.", fix: "It is shown once by design. Pair a new screen if you still need a pairing token." },
    ],
    engineeringReference: {
      title: "Merchant links & POS source",
      lines: [
        "merchant-front /portal/links — Payment Links",
        "merchant-front inline dialog Payment Link",
        "merchant-front inline dialog QR Code",
        "merchant-front inline dialog Attempts Inspector",
        "merchant-front /portal/pos — POS Terminals",
        "merchant-front inline dialog Create Terminal",
        "merchant-front /portal/pos/screen/:code — POS Screen",
        "Optional Data Lab helpers: dl-pg-reset-links-pos, dl-pg-backdate-expiry (Sandbox only)",
      ],
    },
  },
  "act08-s02": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["guard-pipeline", "velocity-rule", "idempotency-key", "aml-hold"],
    optionalDataLab: [],
    behindTheScenes: [
      "All 22 stages execute inside the caller's single PostgreSQL transaction.",
      "A BLOCK decision still persists a terminal BLOCKED attempt so the refusal stays auditable.",
      "An AML_HOLD reserves the link slot without escrowing money before gateway capture.",
    ],
    checks: [{
      id: "v3-edfali-chain", kind: "system", verifierId: "v3-edfali-chain",
      label: "Verify active Edfali Sandbox chain",
      description: "Confirms the Sandbox route resolved by the guard pipeline is active and verified.",
      expected: "The active Edfali version links an enabled Sandbox environment, API key method, five flows, LYD OTP rail, active route and verified credentials.",
    }],
    confirmations: [
      { id: "stages-traced", label: "I traced the 22 ordered stages across replay, link lock, routing, screening, risk, creation, and audit." },
      { id: "replay-safe", label: "I confirmed replaying the same idempotency key does not reserve a second link slot." },
      { id: "hold-understood", label: "I verified that AML_HOLD reserves the slot with no escrow before capture." },
    ],
    failureHints: [
      { symptom: "Initiate fails with VELOCITY_REJECT.", fix: "Check active velocity rules in Admin; the rule fired at stage 15 before slot reservation." },
      { symptom: "Self-payment is rejected unexpectedly.", fix: "SELF_PAYMENT_POLICY defaults to BLOCK at stage 11." },
    ],
    engineeringReference: {
      title: "pg-guard pipeline",
      lines: [
        "backend-rs/crates/pg-guard/src/pipeline.rs — 22-stage run_guard()",
        "Settings: screening.watchlist, screening.fail_closed (default true), SELF_PAYMENT_POLICY (default BLOCK)",
        "Covered surface: pg-guard",
      ],
    },
  },
  "act08-s03": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["collection-mode", "rail", "otp"],
    optionalDataLab: [],
    behindTheScenes: [
      "Checkout never hardcodes a bank page; it selects one of 5 renderers from the rail's declared collection mode.",
      "EmbeddedWidgetRenderer communicates via three callback event names: complete_callback, error_callback, and cancel_callback.",
    ],
    checks: [{
      id: "v3-sandbox-routes", kind: "system", verifierId: "v3-sandbox-routes",
      label: "Verify all 20 Sandbox checkout routes",
      description: "Confirms all twenty Sandbox checkout pairs have an active emulator route and verified credentials.",
      expected: "All twenty expected Sandbox checkout pairs have one active emulator route with verified credentials and a reported health state.",
    }],
    confirmations: [
      { id: "otp-checked", label: "I confirmed OtpFormRenderer handles OTP_PULL on a Sandbox rail such as Edfali." },
      { id: "matrix-matched", label: "I matched all 9 collection modes to the 5 checkout-front renderers." },
    ],
    failureHints: [
      { symptom: "A rail does not appear in Checkout.", fix: "Check the link's allowedRails filter and confirm the Sandbox route is active in Admin." },
    ],
    engineeringReference: {
      title: "Checkout renderers",
      lines: [
        "checkout-front/src/components/renderers/{OtpFormRenderer,RedirectRenderer,EmbeddedWidgetRenderer,QrOrCodeRenderer,PushOrTransferRenderer}.tsx",
        "Modes: OTP_PULL, REDIRECT, EMBEDDED, PUSH_APPROVAL, QR_DISPLAY, PAY_CODE, DEEP_LINK, MANUAL, HYBRID",
      ],
    },
  },
  "act08-s04": {
    shape: "Form Walkthrough",
    estimatedMinutes: 10,
    termIds: ["checkout", "sandbox-plane", "live-plane"],
    optionalDataLab: [],
    behindTheScenes: [
      "The /pay/status page polls v1/return/<token>?format=json every 6 seconds up to 15 times and stops immediately once a terminal status is reached.",
      "CheckoutHelpDrawer shows the test-mode banner only when resolveTestMode resolves true for the link/summary.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify all four portals respond HTTP 200",
      description: "Confirms Checkout, Merchant, Admin, and Fake Rails web portals serve cleanly.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "not-found", label: "Unknown Checkout URLs show the 404 NotFound card with Go Back." },
      { id: "status-page", label: "I tested /pay/status without a token, with a real reference, and with a bogus reference." },
      { id: "help-drawer", label: "The Sandbox link displays the test-mode banner inside CheckoutHelpDrawer." },
    ],
    failureHints: [
      { symptom: "/pay/status shows This Payment Link Is No Longer Available.", fix: "The backend returned HTTP 404 for the token/reference. Confirm you copied the exact PA- reference." },
      { symptom: "Test-mode notice is missing on a Sandbox link.", fix: "Verify the link key starts with sbx_ and the checkout API returned test-mode metadata." },
    ],
    engineeringReference: {
      title: "Checkout utility pages & help drawer",
      lines: [
        "checkout-front/src/pages/pay/status/index.tsx (/pay/status)",
        "checkout-front/src/pages/public/not-found/index.tsx (catch-all NotFound)",
        "checkout-front/src/components/help/CheckoutHelpDrawer.tsx",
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
      "All 11 native Sandbox Studio pages and all 15 Sandbox Mirror pages read and write strictly through the Sandbox execution plane.",
      "Live merchant records and balances are never visible inside Sandbox Studio.",
    ],
    checks: [{
      id: "v3-sandbox-demo-workspace", kind: "system", verifierId: "v3-sandbox-demo-workspace",
      label: "Verify Sandbox demo workspace",
      description: "Confirms the Sandbox merchant has at least 1 LYD wallet, 1 application, and 3 payment links.",
      expected: "Sandbox overview reports plane SANDBOX and the merchant workspace is seeded.",
    }],
    confirmations: [
      { id: "native-11", label: "I visited all 11 native Sandbox Studio pages and opened the 6 Sandbox dialogs." },
      { id: "mirror-15", label: "I checked the 15 Sandbox Mirror pages." },
      { id: "isolated", label: "Sandbox payment references do not appear in Live merchant views." },
    ],
    failureHints: [
      { symptom: "Sandbox Overview shows empty wallets or links.", fix: "Use Seed demo workspace on /portal/sandbox/overview (or optional Data Lab dl-sbx-seed-demo for the lab merchant)." },
    ],
    engineeringReference: {
      title: "Merchant Sandbox Studio routes",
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
      "Token write endpoints require the privileged token:manage authority (granted only to MERCHANT_ADMIN).",
      "API token secrets and webhook signing secrets are shown exactly once at creation/rotation.",
      "MerchantWebhookWorker retries PENDING deliveries with backoff before marking them PARKED.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Merchant portal is reachable",
      description: "Confirms all four portals answer HTTP 200 before testing developer credentials.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "token-tested", label: "I created a token, updated its IP allowlist, and revoked it after testing." },
      { id: "webhook-tested", label: "I added a webhook endpoint, sent a test event, and inspected delivery attempts." },
      { id: "cleanup-done", label: "I disabled the test webhook endpoint so it does not keep retrying." },
    ],
    failureHints: [
      { symptom: "Create Token button is hidden.", fix: "Sign in as a MERCHANT_ADMIN holding token:manage." },
      { symptom: "Delivery stays PENDING or becomes PARKED.", fix: "Open Attempts to read the HTTP status code or connection error class from the receiver." },
    ],
    engineeringReference: {
      title: "Developer tokens & webhooks",
      lines: [
        "merchant-front /portal/developers/tokens — Developer Tokens",
        "merchant-front inline dialog Create Token",
        "merchant-front inline dialog Edit IP allowlist",
        "merchant-front /portal/developers/webhooks — Webhooks",
        "Worker: MerchantWebhookWorker",
      ],
    },
  },
  "act16-s05": {
    shape: "Investigation",
    estimatedMinutes: 15,
    termIds: ["api-token", "event-feed", "webhook"],
    optionalDataLab: [],
    behindTheScenes: [
      "Events & OpenAPI uses Promise.allSettled so a schema/OpenAPI load failure never hides the event feed.",
      "Cursor pagination uses nextCursor and hasMore so new events arriving never shift pages.",
    ],
    checks: [{
      id: "area-a17-portals", kind: "system", verifierId: "area-a17-portals",
      label: "Verify Merchant portal is reachable",
      description: "Confirms the Merchant portal serves cleanly for the Events & OpenAPI walkthrough.",
      expected: "All four portals return HTTP 200.",
    }],
    confirmations: [
      { id: "tabs-checked", label: "I opened all three tabs (Events, Schemas, OpenAPI) on /portal/developers/events." },
      { id: "v2-pill", label: "I confirmed v2 API tokens display the v2 badge on /portal/developers/tokens." },
    ],
    failureHints: [
      { symptom: "External event feed returns 401/403.", fix: "Confirm you are using a v2 token that includes the event:read scope and is not revoked." },
      { symptom: "Load more button is not shown.", fix: "hasMore is false when fewer than 50 matching events exist." },
    ],
    engineeringReference: {
      title: "v2 tokens & event feed",
      lines: [
        "merchant-front/src/pages/developers/events/index.tsx (/portal/developers/events)",
        "Evolution tags: EVO-V2-TOKENS, EVO-EVENT-FEED",
      ],
    },
  },
};
