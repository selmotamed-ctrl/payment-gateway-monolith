import type { StepContent } from "../types.ts";
import { EMULATED_PROVIDERS } from "../providers.ts";

export const ACT03_S03_CONTENT: StepContent = {
  shape: "Investigation",
  estimatedMinutes: 35,
  termIds: ["cbl", "fake-rails-portal", "provider", "rail", "gateway", "statement"],
  dataLabGuidance: "Only the environment operator should repair missing Sandbox providers. Seeding cannot fix a browser routing failure.",
  optionalDataLab: [{
    actionId: "dl-cli-seed-sandbox-providers",
    label: "Seed Sandbox emulated providers (20 families)",
    note: "After Preflight · PASSED, review the affected provider settings before confirming. Repeat the manual checks after any repair.",
  }],
  behindTheScenes: [
    "The simulator exposes a manual for each gateway. The Admin control service reports the corresponding rail separately.",
    "The preset describes the starting account. Earlier test purchases may already have changed what the customer can spend.",
  ],
  checks: [{
    id: "area-a12-fake-rails", kind: "system", verifierId: "area-a12-fake-rails",
    label: "Compare all 20 gateway and rail pairs",
    description: "Read the Sandbox reference catalog and simulator settings.",
    expected: "Sandbox is ready and each expected pair appears exactly once.",
  }],
  confirmations: [
    ...Object.entries(EMULATED_PROVIDERS).map(([gateway, rail]) => ({
      id: `manual-${gateway}`, label: `I opened the ${gateway} manual and matched the rail / gateway pair ${rail} / ${gateway}.`,
    })),
    { id: "personas", label: "I compared all five preset customers and distinguished a low balance from a daily limit and a freeze." },
    { id: "trace", label: "I matched my payment, checked its delivery and statement evidence and left the scenario unchanged." },
    { id: "hosted", label: "I saw the redirect and the embedded bank window in their originating Sandbox checkouts." },
  ],
  failureHints: [
    { symptom: "A manual won't open.", fix: "Use Open docs from the dashboard menu. If the manual still fails, record the card and check Diagnostics & health." },
    { symptom: "The simulator reports 20 entries but a pair is missing.", fix: "Compare both codes with the manual. Look for a repeated gateway before requesting a repair." },
  ],
  engineeringReference: {
    title: "Where to investigate a discrepancy",
    lines: [
      "fake-rails-front /dashboard — Dashboard & readiness shows the service checks. Compare fake-rails-front /diagnostics — Diagnostics & health with fake-rails-front /help — Help & glossary for recovery.",
      "fake-rails-front /providers — Providers & docs opens the manual. The fallback fake-rails-front /providers/:code — Provider not found means the app could not resolve that code. A server 404 can occur before the app loads.",
      "Once loaded, fake-rails-front redirects / → /dashboard and /chaos-matrix → /scenarios and catch-all → /dashboard.",
      "On fake-rails-front /accounts — Accounts & clearing, compare the fake-rails-front inline overlay Account detail drawer with the fake-rails-front inline overlay Edit test account. The fake-rails-front inline overlay Create test account adds a payer. Avoid the shared fake-rails-front inline overlay Reset test accounts.",
      "On fake-rails-front /merchants — Merchants & credentials, the fake-rails-front inline overlay Issue provider credential can lead to the fake-rails-front inline overlay Credential secret issued. Never capture that screen. The separate dl-cli-seed-sandbox-providers action provisions Sandbox connections.",
      "On fake-rails-front /transactions — Transactions, the fake-rails-front inline overlay Transaction detail drawer identifies a payment. On fake-rails-front /webhooks — Webhooks, the fake-rails-front inline overlay Webhook delivery detail drawer identifies a message.",
      "On fake-rails-front /scenarios — Scenarios & chaos, the fake-rails-front inline overlay Scenario editor drawer affects future requests. Cancel unexpected prompts from the shared fake-rails-front inline overlay ConfirmHost.",
      "On fake-rails-front /statements — Statements, the fake-rails-front inline overlay Statement JSON preview shows generated lines. The fake-rails-front inline overlay Statement detail drawer identifies a stored result.",
      'The redirect title falls back to a generic name in fake-rails-front /hosted/redirect/:sessionId — rail.name ?? "Secure checkout". The embedded version uses fake-rails-front /hosted/widget-frame — MPGS 3-D Secure / Moamalat Lightbox.',
    ],
  },
};
