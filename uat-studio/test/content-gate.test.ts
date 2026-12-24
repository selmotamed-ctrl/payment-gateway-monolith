import { describe, expect, test } from "bun:test";
import { CHAPTERS, STEP_BY_ID } from "../catalog/path.ts";
import { coverageForStep } from "../catalog/coverage.ts";
import { getStepContent } from "../catalog/content/index.ts";
import { findTermsInText, TERM_BY_ID, TERMS } from "../catalog/terms.ts";
import { ALL_VERIFIER_SPECS } from "../catalog/verifiers.ts";
import { DATA_LAB_ACTION_V3_BY_ID } from "../catalog/datalab.ts";
import type { StepBlock, StepContent } from "../catalog/types.ts";

const WP04_STEPS = [
  "act01-s01",
  "act01-s02",
  "act03-s01",
  "act07-s02",
  "act07-s08",
  "act01-s03",
  "act09-s02",
];

function blockText(block: StepBlock, includeTerms: boolean): string {
  switch (block.kind) {
    case "paragraph":
      return block.text;
    case "bullets":
    case "numbered":
      return block.items.map((item) => (typeof item === "string" ? item : "")).join("\n");
    case "callout":
      return `${block.title ?? ""}\n${block.text}`;
    case "facts":
      return block.items.map((item) => `${item.label}\n${item.value}`).join("\n");
    case "code":
      return `${block.label ?? ""}\n${block.text}`;
    case "table":
      return `${block.caption ?? ""}\n${block.headers.join("\n")}\n${block.rows.map((row) => row.join("\n")).join("\n")}`;
    case "terms":
      return includeTerms ? block.termIds.map((id) => TERM_BY_ID.get(id)?.term ?? id).join("\n") : "";
    default:
      return "";
  }
}

function blockItemText(item: unknown): string {
  if (typeof item === "string") return item;
  if (item && typeof item === "object" && "kind" in item) {
    return blockText(item as StepBlock, false);
  }
  return String(item ?? "");
}

function visibleText(content: StepContent, options: { includeTerms?: boolean } = {}): string {
  const includeTerms = options.includeTerms === true;
  const lines: string[] = [content.whatThisIs, content.whyItMatters];
  for (const block of content.setupByHand) lines.push(blockText(block, includeTerms));
  for (const ref of content.optionalDataLab) lines.push(`${ref.label}\n${ref.note ?? ""}`);
  for (const item of content.walkthrough) lines.push(blockItemText(item));
  // The walkthrough includes a terms block; add its definitions when requested.
  const walkText = content.walkthrough
    .map((item) =>
      item && typeof item === "object" && "kind" in item
        ? blockText(item as StepBlock, includeTerms)
        : blockItemText(item),
    )
    .join("\n");
  lines.push(walkText);
  for (const line of content.behindTheScenes) lines.push(line);
  for (const check of content.checks) {
    lines.push(`${check.label}\n${check.description ?? ""}\n${check.expected ?? ""}\n${check.command ?? ""}`);
  }
  for (const confirmation of content.confirmations) lines.push(confirmation.label);
  for (const hint of content.failureHints) lines.push(`${hint.symptom}\n${hint.fix}`);
  lines.push(content.engineeringReference.title, ...content.engineeringReference.lines);
  return lines.filter(Boolean).join("\n");
}

function termBlocks(content: StepContent): StepBlock[] {
  const blocks: StepBlock[] = [];
  const collect = (block: StepBlock) => {
    if (block.kind === "terms") blocks.push(block);
  };
  for (const block of content.setupByHand) collect(block);
  for (const item of content.walkthrough) {
    if (item && typeof item === "object" && "kind" in item) collect(item as StepBlock);
  }
  return blocks;
}

function definedTermIds(content: StepContent): string[] {
  return termBlocks(content).flatMap((block) => (block.kind === "terms" ? block.termIds : []));
}

function canonicalAuthoredOrder(): string[] {
  const chapter1 = CHAPTERS[0]!.stepIds;
  return [...chapter1, "act09-s02"];
}

describe("WP-04 content gate — Chapter 1 and act09-s02", () => {
  test("all WP-04 steps have authored content with required sections and no placeholders", () => {
    for (const stepId of WP04_STEPS) {
      const step = STEP_BY_ID.get(stepId);
      expect(step, stepId).toBeTruthy();
      const content = getStepContent(stepId);
      expect(content, stepId).not.toBeNull();
      if (!content) continue;
      expect(content.whatThisIs.trim().length, `${stepId} whatThisIs`).toBeGreaterThan(60);
      expect(content.whyItMatters.trim().length, `${stepId} whyItMatters`).toBeGreaterThan(40);
      expect(content.setupByHand.length, `${stepId} setupByHand`).toBeGreaterThan(0);
      expect(content.walkthrough.length, `${stepId} walkthrough`).toBeGreaterThan(1);
      expect(content.behindTheScenes.length, `${stepId} behindTheScenes`).toBeGreaterThan(0);
      expect(content.checks.length, `${stepId} checks`).toBeGreaterThan(0);
      expect(content.confirmations.length, `${stepId} confirmations`).toBeGreaterThan(0);
      expect(content.failureHints.length, `${stepId} failureHints`).toBeGreaterThan(0);
      expect(content.engineeringReference.lines.length, `${stepId} engRef`).toBeGreaterThan(1);
      const text = visibleText(content, { includeTerms: true });
      expect(text, `${stepId} no TBD`).not.toMatch(/\bTBD\b/);
      expect(text, `${stepId} no plan note`).not.toContain(step!.coverageNote);
      expect(text, `${stepId} no weighted-note leak`).not.toContain("**Split:**");
    }
  });

  test("every covered surface item is named in the step's visible text", () => {
    const missing: string[] = [];
    for (const stepId of WP04_STEPS) {
      const content = getStepContent(stepId);
      if (!content) continue;
      const text = visibleText(content, { includeTerms: true });
      for (const item of coverageForStep(stepId)) {
        if (!text.includes(item.label)) missing.push(`${stepId} missing coverage label: ${item.label}`);
      }
    }
    expect(missing).toEqual([]);
  });

  test("visible labels match the verified manifest/product labels and avoid stale plan copy", () => {
    const required: Record<string, string[]> = {
      "act01-s01": [
        "core-rs",
        "admin-edge",
        "merchant-edge",
        "checkout-edge",
        "fake-rails-rs",
        "core-rs serve (serve)",
        "core-rs config (validate)",
        "pg-edge",
        "pg-http",
        "Live service probes",
        "Glossary & Environment",
        "Check Now",
      ],
      "act01-s02": [
        "Admin Back Office",
        "Merchant Portal",
        "Sign in to the tester portal",
        "Email or phone",
        "Password",
        "Username",
        "Login",
        "MFA code",
        "Verification Code",
        "Resend code",
        "dev-admin@payment-gateway.local",
        "dev-checker@payment-gateway.local",
        "dev-merchant@payment-gateway.local",
        "tester_admin",
        "DEV_PASSWORD",
        "FAKE_RAILS_ADMIN_PASSWORD",
        "uat.datalab@pg.dev",
        "uat.operator@pg.dev",
        "uat.verifier@pg.dev",
        "uat.caseb.owner@uat.local",
        "MFA is a six-digit email/SMS code, not TOTP",
      ],
      "act03-s01": [
        "Sandbox & Fake Rails Health",
        "Sandbox Merchants",
        "Sandbox Merchant 0192f6a0",
        "Seed sandbox demo workspace",
        "Seed sandbox payment history",
        "Reset merchant sandbox",
        "Reset all sandbox data",
        "RESET SANDBOX",
        "Sandbox Primary LYD Wallet",
        "Live sync revision",
        "Seed demo workspace",
        "Seed 20 payments",
        "Reset sandbox",
        "dl-sbx-seed-demo",
        "dl-sbx-seed-history",
        "dl-sbx-reset-merchant",
        "dl-sbx-reset-global",
      ],
      "act07-s02": [
        "Sandbox Studio (Testing & Training)",
        "Sandbox Checkout Links",
        "Create link",
        "Create sandbox payment link",
        "Link details",
        "Title",
        "Description",
        "Amount",
        "Currency",
        "Fee bearer",
        "MERCHANT ABSORBS",
        "Payment link created",
        "Copy checkout URL",
        "Copied",
        "Choose Payment Method",
        "Edfali",
        "One-time code",
        "Mobile number",
        "Amount Charged",
        "25.000 LYD",
        "Pay Now",
        "Enter Verification Code",
        "One Time Password",
        "Verify & Pay",
        "Sandbox Test Assistant",
        "Live OTP & Simulator",
        "Auto-fill & confirm OTP",
        "Payment Receipt",
        "Payment Complete",
        "Payment Reference",
        "Return To Merchant",
        "APP_SCOPE_VIOLATION",
        "AWAITING_CUSTOMER",
        "SUCCEEDED",
      ],
      "act07-s08": [
        "Sandbox Payments & Ledger",
        "Sandbox Payment",
        "Gateway fee",
        "Platform commission",
        "Net to merchant",
        "Available · LYD",
        "Payments",
        "Sandbox Overview",
        "Sandbox Live Mirror",
        "Sandbox Transactions",
        "Transactions",
        "Sandbox execution plane",
        "You are editing Sandbox data only. Live pages, money and reports are untouched.",
        "Exit sandbox",
        "Inspect",
        "Transaction detail",
        "Ledger entry",
        "Journal entry",
        "Balanced",
        "Σ Debits = Σ Credits",
        "Double-entry lines",
        "GL account",
        "Paid",
        "Settled amount",
        "Held amount",
        "Live ledger invariant drift",
        "Platform-held confirmation with gateway fee accrual",
      ],
      "act01-s03": [
        "Dashboard",
        "Gross Volume",
        "Success Rate",
        "Open Action Queues",
        "Unknown Backlog",
        "Webhook Inbox Lag",
        "Attempts By State",
        "Volume",
        "Recent attempts",
        "Route health",
        "Approval queue by domain",
        "Recent privileged activity",
        "Queues needing attention",
        "Approvals",
        "Operator cases",
        "Join requests",
        "AML cases",
        "Reconciliation",
        "Merchants",
        "Live ledger invariant drift",
        "Drift",
        "Search everything…",
        "Help & SOP (?)",
        "GlobalSearchPalette",
        "ContextHelpDrawer",
        "ContextualHelpDrawer",
        "pg-search",
        "Admin header has no Ledger Solvency pill",
        "How this page works",
        "العربية",
      ],
      "act09-s02": [
        "Scenarios & chaos",
        "Rail scenarios",
        "Edit scenario",
        "Timeout on confirm",
        "Timeout hang above step TTL",
        "Overall failure chance",
        "Submission phase · SUBMIT",
        "Failure mode weights",
        "Save scenario",
        "Healthy baseline",
        "Behaviour",
        "Transactions",
        "Inspect",
        "Manual FSM-safe actions",
        "Approve",
        "Transaction action applied",
        "Awaiting action",
        "Paid",
        "Settled amount",
        "Held amount",
        "Assigned fail phase",
        "Assigned failure mode",
        "TIMEOUT_HANG_ABOVE_STEP_TTL",
        "Returning from the payment provider",
        "Check status now",
        "Succeeded",
        "Payment Complete",
        "UNKNOWN",
        "VERIFYING",
        "SUCCEEDED",
        "Ledger entry",
        "MISSING_REQUIRED_OUTPUT",
        "ATTEMPT_NOT_CONFIRMABLE",
        "Prepare Edfali timeout link",
        "Reset Edfali timeout preparation",
        "Apply Fake Rails scenarios & chaos preset",
        "dl-prep-edfali-timeout",
        "dl-reset-edfali-timeout",
        "dl-fr-chaos-preset",
        "PollWorker",
        "pg-domain-flow",
        "pg-flow-engine",
        "Admin attempt inquiry 404 for Sandbox attempt",
        "Fake Rails approved transaction keeps Held amount populated",
      ],
    };
    const problems: string[] = [];
    for (const [stepId, labels] of Object.entries(required)) {
      const content = getStepContent(stepId);
      if (!content) {
        problems.push(`${stepId} has no content`);
        continue;
      }
      const text = visibleText(content, { includeTerms: true });
      for (const label of labels) {
        if (!text.includes(label)) problems.push(`${stepId} missing label: ${label}`);
      }
    }
    const allText = WP04_STEPS.map((stepId) => {
      const content = getStepContent(stepId);
      return content ? visibleText(content, { includeTerms: true }) : "";
    }).join("\n");
    for (const stale of [
      "New Payment Link",
      "Sandbox → Payment Links",
      "Sandbox → Wallets",
      "Ledger Solvency Pill",
      "truncated L5",
      "TBD",
    ]) {
      if (allText.includes(stale)) problems.push(`stale plan copy present: ${stale}`);
    }
    expect(problems).toEqual([]);
  });

  test("Data Lab shortcut labels match catalog titles and every ID exists", () => {
    for (const stepId of WP04_STEPS) {
      const content = getStepContent(stepId);
      if (!content) continue;
      for (const ref of content.optionalDataLab) {
        const action = DATA_LAB_ACTION_V3_BY_ID.get(ref.actionId);
        expect(action, `${stepId} ${ref.actionId}`).toBeTruthy();
        expect(ref.label, `${stepId} ${ref.actionId}`).toBe(action!.title);
      }
    }
  });

  test("no glossary term appears before it is explained in path order", () => {
    const order = canonicalAuthoredOrder();
    expect(order).toEqual(["act01-s01", "act01-s02", "act03-s01", "act07-s02", "act07-s08", "act01-s03", "act09-s02"]);
    const explained = new Set<string>();
    const firstDefinedAt = new Map<string, string>();
    const violations: string[] = [];
    for (const stepId of order) {
      const content = getStepContent(stepId);
      if (!content) continue;
      const definedHere = new Set(definedTermIds(content));
      for (const termId of definedHere) {
        const term = TERM_BY_ID.get(termId);
        if (!term) violations.push(`${stepId} defines unknown term id ${termId}`);
        if (!firstDefinedAt.has(termId)) firstDefinedAt.set(termId, stepId);
        explained.add(termId);
      }
      // Scan only authored usage text (the terms block is the explanation itself).
      const usage = visibleText(content, { includeTerms: false });
      for (const term of findTermsInText(usage)) {
        if (!explained.has(term.id) && !definedHere.has(term.id)) {
          violations.push(`${stepId}: term "${term.term}" (${term.id}) used before explained`);
        }
      }
    }
    // Check metadata: terms first defined in these steps should declare that step.
    const metadataMismatch: string[] = [];
    for (const [termId, stepId] of firstDefinedAt) {
      const term = TERM_BY_ID.get(termId);
      if (!term) continue;
      if (term.introducedIn !== stepId) {
        metadataMismatch.push(`${termId} introducedIn=${term.introducedIn ?? "none"} but first defined in ${stepId}`);
      }
    }
    expect(violations).toEqual([]);
    expect(metadataMismatch).toEqual([]);
    // Terms declared as introduced in these steps must actually be defined there.
    for (const term of TERMS) {
      if (term.introducedIn && order.includes(term.introducedIn) && !firstDefinedAt.has(term.id)) {
        violations.push(`term ${term.id} declared introducedIn ${term.introducedIn} but not defined in its terms block`);
      }
    }
    expect(violations).toEqual([]);
  });

  test("every system check target exists in the combined verifier registry and the expected WP-04 checks are present", () => {
    const problems: string[] = [];
    const systemVerifiersByStep: Record<string, string[]> = {};
    for (const stepId of WP04_STEPS) {
      const content = getStepContent(stepId);
      if (!content) continue;
      systemVerifiersByStep[stepId] = [];
      for (const check of content.checks) {
        if (check.kind !== "system") continue;
        if (!check.verifierId) {
          problems.push(`${stepId} check ${check.id} has no verifierId`);
          continue;
        }
        if (!ALL_VERIFIER_SPECS[check.verifierId]) {
          problems.push(`${stepId} check ${check.verifierId} is not a registered verifier`);
        }
        systemVerifiersByStep[stepId]!.push(check.verifierId);
      }
      if (systemVerifiersByStep[stepId]!.length === 0) problems.push(`${stepId} has no system Check Now verifier`);
    }
    expect(problems).toEqual([]);
    expect(systemVerifiersByStep["act01-s01"]).toEqual(["v3-stack-health", "area-a17-portals"]);
    expect(systemVerifiersByStep["act01-s02"]).toEqual(["v3-admin-session", "area-a15-users"]);
    expect(systemVerifiersByStep["act03-s01"]).toEqual(["v3-sandbox-demo-workspace", "area-a12-fake-rails"]);
    expect(systemVerifiersByStep["act07-s02"]).toEqual(["v3-payment-settled-balanced"]);
    expect(systemVerifiersByStep["act07-s08"]).toEqual(["v3-four-way-match"]);
    expect(systemVerifiersByStep["act01-s03"]).toEqual(["v3-admin-dashboard"]);
    expect(systemVerifiersByStep["act09-s02"]).toEqual([
      "case-a-timeout",
      "case-a-no-charge",
      "case-a-healthy-scenario",
      "case-a-bank-approve",
      "case-a-resolved",
      "case-a-replay",
    ]);
  });

  test("act09-s02 names all 14 AttemptStatus enums in its visible text", () => {
    const content = getStepContent("act09-s02");
    expect(content).not.toBeNull();
    const text = content ? visibleText(content, { includeTerms: true }) : "";
    for (const status of coverageForStep("act09-s02")
      .filter((item) => item.category === "transcripts-cbl")
      .map((item) => item.label)) {
      expect(text, status).toContain(status);
    }
  });
});
