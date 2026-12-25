import { describe, expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { CHAPTERS, STEP_BY_ID, STEPS } from "../catalog/path.ts";
import { coverageForStep } from "../catalog/coverage.ts";
import {
  authoredStepIds,
  getStepContent,
  getStepMarkdown,
  STEP_CONTENT,
  STEP_MARKDOWN,
} from "../catalog/content/index.ts";
import { computeGateSummary } from "../catalog/gate.ts";
import { findTermsInText, TERM_BY_ID, TERMS } from "../catalog/terms.ts";
import { ALL_VERIFIER_SPECS } from "../catalog/verifiers.ts";
import { DATA_LAB_ACTION_V3_BY_ID } from "../catalog/datalab.ts";
import type { StepBlock, StepContent } from "../catalog/types.ts";
import { RECIPES } from "../catalog/recipes.ts";
import { renderMarkdownToHtml } from "../web/src/v3/markdown.ts";

const REPO_ROOT = resolve(import.meta.dir, "..", "..");
const CONTENT_DIR = resolve(import.meta.dir, "..", "catalog", "content");

// Completed packages are pinned independently of the registry. Extend these lists when the
// next authorized package is authored; a missing file, unregistered page or stray draft fails.
const COMPLETED_PACKAGES: Record<string, string[]> = {
  "all-steps": [
    "act01-s01",
    "act01-s02",
    "act03-s01",
    "act07-s02",
    "act07-s08",
    "act01-s03",
    "act03-s02",
    "act03-s03",
    "act03-s04",
    "act16-s04",
    "act02-s02",
    "act01-s04",
    "act01-s05",
    "act12-s01",
    "act07-s01",
    "act04-s01",
    "act04-s02",
    "act04-s03",
    "act04-s04",
    "act07-s03",
    "act07-s04",
    "act07-s05",
    "act07-s06",
    "act07-s07",
    "act05-s01",
    "act05-s02",
    "act05-s03",
    "act05-s04",
    "act06-s01",
    "act06-s04",
    "act08-s01",
    "act08-s02",
    "act08-s03",
    "act08-s04",
    "act06-s03",
    "act06-s02",
    "act16-s05",
    "act09-s01",
    "act09-s02",
    "act09-s03",
    "act09-s04",
    "act07-s09",
    "act02-s04",
    "act16-s03",
    "act10-s01",
    "act10-s02",
    "act10-s03",
    "act10-s04",
    "act10-s05",
    "act16-s06",
    "act07-s10",
    "act16-s02",
    "act11-s01",
    "act11-s02",
    "act11-s03",
    "act11-s04",
    "act02-s01",
    "act02-s03",
    "act16-s01",
    "act12-s02",
    "act12-s03",
    "act12-s04",
    "act13-s01",
    "act13-s02",
    "act13-s03",
    "act13-s04",
    "act14-s01",
    "act14-s02",
    "act14-s03",
    "act14-s04",
    "act15-s01",
    "act15-s02",
    "act15-s03",
    "act15-s04",
    "act15-s05",
    "act16-s07",
    "act18-s04",
    "act17-s01",
    "act17-s02",
    "act17-s03",
    "act17-s04",
    "act17-s05",
    "act18-s01",
    "act18-s02",
    "act18-s03",
    "act18-s05",
  ],
};
const EXPECTED_AUTHORED_IDS = Object.values(COMPLETED_PACKAGES).flat();

function proseBlocks(content: StepContent): StepBlock[] {
  const blocks: StepBlock[] = [];
  for (const section of ["setupByHand", "walkthrough"] as const) {
    (content[section] ?? []).forEach((block) => {
      if (block.kind === "paragraph" || block.kind === "bullets" || block.kind === "numbered" || block.kind === "callout") {
        blocks.push(block);
      }
    });
  }
  return blocks;
}

function markdownWithoutFences(markdown: string): string {
  return markdown
    .replace(/^```[^\n]*\n[\s\S]*?^```\s*$/gm, "")
    .replace(/^~~~[^\n]*\n[\s\S]*?^~~~\s*$/gm, "");
}

function fencedBlocks(markdown: string): Array<{ info: string; content: string }> {
  const blocks: Array<{ info: string; content: string }> = [];
  for (const match of markdown.matchAll(/^```([^\n]*)\n([\s\S]*?)^```\s*$/gm)) {
    blocks.push({ info: match[1] ?? "", content: match[2] ?? "" });
  }
  return blocks;
}

function markdownH2(markdown: string): string[] {
  return [...markdown.matchAll(/^## (.+)$/gm)].map((match) => (match[1] ?? "").trim());
}

function routePatternsFromRouter(file: string, relativePrefix: string): string[] {
  const source = readFileSync(file, "utf8");
  const patterns: string[] = [];
  for (const match of source.matchAll(/path:\s*"([^"]+)"/g)) {
    const raw = match[1] ?? "";
    if (raw.includes("pathMatch") || raw === "") continue;
    const full = raw.startsWith("/") ? raw : `${relativePrefix}/${raw}`;
    patterns.push(full.replace(/\/+$/, "") || "/");
  }
  return patterns;
}

function routeMatches(patterns: string[], candidate: string): boolean {
  const candidateParts = candidate.replace(/\/+$/, "").split("/").filter(Boolean);
  for (const pattern of patterns) {
    const patternParts = pattern.split("/").filter(Boolean);
    if (patternParts.length !== candidateParts.length) continue;
    let ok = true;
    for (let i = 0; i < patternParts.length; i += 1) {
      const p = patternParts[i]!;
      if (p.startsWith(":")) continue;
      if (p !== candidateParts[i]) {
        ok = false;
        break;
      }
    }
    if (ok) return true;
  }
  return false;
}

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
  const lines: string[] = [];
  if (content.markdown) lines.push(content.markdown);
  if (includeTerms && content.termIds) {
    lines.push(content.termIds.map((id) => TERM_BY_ID.get(id)?.term ?? id).join("\n"));
  }
  if (content.whatThisIs) lines.push(content.whatThisIs);
  if (content.whyItMatters) lines.push(content.whyItMatters);
  for (const block of content.setupByHand ?? []) lines.push(blockText(block, includeTerms));
  if (content.dataLabGuidance) lines.push(content.dataLabGuidance);
  for (const ref of content.optionalDataLab) lines.push(`${ref.label}\n${ref.note ?? ""}`);
  for (const item of content.walkthrough ?? []) {
    if (item && typeof item === "object" && "kind" in item) {
      lines.push(blockText(item as StepBlock, includeTerms));
    } else {
      lines.push(blockItemText(item));
    }
  }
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
  for (const block of content.setupByHand ?? []) collect(block);
  for (const item of content.walkthrough ?? []) {
    if (item && typeof item === "object" && "kind" in item) collect(item as StepBlock);
  }
  return blocks;
}

function definedTermIds(content: StepContent): string[] {
  return [
    ...(content.termIds ?? []),
    ...termBlocks(content).flatMap((block) => (block.kind === "terms" ? block.termIds : [])),
  ];
}

function canonicalAuthoredOrder(): string[] {
  const expected = new Set(EXPECTED_AUTHORED_IDS);
  return STEPS.map((step) => step.id).filter((id) => expected.has(id));
}

describe("content gate — completed authored pages", () => {
  test("completed packages register exactly the expected step IDs and Markdown pages", () => {
    for (const [packageName, ids] of Object.entries(COMPLETED_PACKAGES)) {
      for (const id of ids) {
        expect(STEP_BY_ID.has(id), `${packageName} ${id} exists in the path`).toBe(true);
      }
    }
    expect([...authoredStepIds()].sort()).toEqual([...EXPECTED_AUTHORED_IDS].sort());
    expect(canonicalAuthoredOrder()).toEqual(EXPECTED_AUTHORED_IDS);
    expect(Object.keys(STEP_MARKDOWN).sort()).toEqual([...EXPECTED_AUTHORED_IDS].sort());
    const mdFiles = readdirSync(CONTENT_DIR)
      .filter((name) => name.endsWith(".md"))
      .map((name) => name.slice(0, -3))
      .sort();
    expect(mdFiles).toEqual([...EXPECTED_AUTHORED_IDS].sort());
    for (const stepId of EXPECTED_AUTHORED_IDS) {
      const source = readFileSync(resolve(CONTENT_DIR, `${stepId}.md`), "utf8");
      expect(getStepMarkdown(stepId), `${stepId} markdown registry`).toBe(source);
      expect(getStepContent(stepId)?.markdown, `${stepId} content markdown`).toBe(source);
    }
  });

  test("every completed Markdown page renders the approved page order and structure", () => {
    for (const stepId of EXPECTED_AUTHORED_IDS) {
      const source = readFileSync(resolve(CONTENT_DIR, `${stepId}.md`), "utf8");
      const headings = markdownH2(source);
      expect(headings[0], `${stepId} first heading`).toBe("What you'll do");
      expect(headings[1], `${stepId} second heading`).toBe("Before you start");
      expect(headings.at(-2), `${stepId} walkthrough heading`).toBe("Walkthrough");
      expect(headings.at(-1), `${stepId} more-detail heading`).toBe("More detail");
      expect(source, `${stepId} named stages`).toContain("### Stage ");
      expect(source, `${stepId} details fold`).toContain("::: details");
      expect(source, `${stepId} raw HTML not used`).not.toMatch(/<script\b|<details\b/i);
      const html = renderMarkdownToHtml(source);
      expect(html, `${stepId} rendered H2`).toContain("<h2>");
      expect(html, `${stepId} rendered stage H3`).toContain("<h3>");
      expect(html, `${stepId} rendered table wrapper`).toContain('class="v3-table-scroll"');
      expect(html, `${stepId} rendered details`).toContain('<details class="v3-md-details">');
      const fenceCount = fencedBlocks(source).length;
      const copyCount = (html.match(/data-copy-code="true"/g) ?? []).length;
      expect(copyCount, `${stepId} Copy button per fenced block`).toBe(fenceCount);
    }
  });

  test("all completed steps have typed checks, confirmations, failure hints and no placeholders", () => {
    for (const stepId of EXPECTED_AUTHORED_IDS) {
      const step = STEP_BY_ID.get(stepId);
      expect(step, stepId).toBeTruthy();
      const content = getStepContent(stepId);
      expect(content, stepId).not.toBeNull();
      if (!content) continue;
      expect(content.markdown?.trim().length ?? 0, `${stepId} markdown prose`).toBeGreaterThan(200);
      expect(content.whatThisIs, `${stepId} legacy whatThisIs removed`).toBeUndefined();
      expect(content.whyItMatters, `${stepId} legacy whyItMatters removed`).toBeUndefined();
      expect(content.setupByHand, `${stepId} legacy setupByHand removed`).toBeUndefined();
      expect(content.walkthrough, `${stepId} legacy walkthrough removed`).toBeUndefined();
      expect(content.termIds?.length ?? 0, `${stepId} typed termIds`).toBeGreaterThan(0);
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
    for (const stepId of EXPECTED_AUTHORED_IDS) {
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
      "act03-s02": [
        "Fake Rails Accounts & Clearing", "Fake Rails transactions", "Step events",
        "Merchant copies", "Shared presets", "Daily spent / limit", "Clearing pools",
        "Webhook deliveries", "Chaos scenarios", "Healthy preset", "Flaky preset", "Outage preset",
        "Reset checklist", "Scenario checklist", "Transaction checklist", "sandbox:global_reset",
      ],
      "act01-s01": [
        "core-rs",
        "admin-edge",
        "merchant-edge",
        "checkout-edge",
        "fake-rails-rs",
        "fake-rails-load",
        "core-rs serve (serve)",
        "core-rs config (validate)",
        "pg-edge",
        "pg-http",
        "Live service probes",
        "Glossary & Environment",
        "Live environment diagnostics",
        "Check Now",
      ],
      "act01-s02": [
        "Account-to-portal table",
        "Admin Back Office",
        "Merchant Portal",
        "Sign in to the tester portal",
        "Email or phone",
        "Password",
        "Username",
        "Login",
        "Create Account",
        "Forgot password?",
        "MFA code",
        "Verification Code",
        "Resend code",
        "Resend Code",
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
        "role badge",
        "mail sink",
        "Account",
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
        "Allow Fake Rails** is **No",
        "Live sync revision",
        "Last synced from Live",
        "reference-data sync counter",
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
        "Expires at",
        "Redirect URL (optional)",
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
        "Practice merchant Sandbox link preflight",
        "VITE_CHECKOUT_BASE_URL",
        "Test wrong OTP (000000)",
      ],
      "act07-s08": [
        "Four places for the same payment",
        "Sandbox Payments & Ledger",
        "Sandbox Payment",
        "Gateway fee",
        "Platform commission",
        "Net to merchant",
        "Available · LYD",
        "Payments",
        "Sandbox Overview",
        "Sandbox Overview & Seeder",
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
        "Operational",
        "Live platform health, volume, and operational queues.",
        "Needs review",
        "Clear",
        "30 seconds",
        "Activity export checklist",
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
        "Sandbox Overview & Seeder",
        "dl-prep-edfali-timeout",
        "dl-reset-edfali-timeout",
        "dl-fr-chaos-preset",
        "PollWorker",
        "pg-domain-flow",
        "pg-flow-engine",
        "Admin attempt inquiry 404 for Sandbox attempt",
        "Fake Rails approved transaction keeps Held amount populated",
        "Attempt is UNKNOWN with zero books",
        "No charge while bank holds funds",
        "Edfali scenario is healthy baseline",
        "Bank approved the held payment",
        "Attempt resolved with exactly one balanced entry",
        "Idempotent replay never double-charges",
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
    const allText = EXPECTED_AUTHORED_IDS.map((stepId) => {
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
    for (const stepId of EXPECTED_AUTHORED_IDS) {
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
    expect(order).toEqual(EXPECTED_AUTHORED_IDS);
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

  test("every system check target exists in the combined verifier registry and expected checks are present", () => {
    const problems: string[] = [];
    const systemVerifiersByStep: Record<string, string[]> = {};
    for (const stepId of EXPECTED_AUTHORED_IDS) {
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
    expect(systemVerifiersByStep["act03-s02"]).toEqual(["v3-four-way-match", "case-a-healthy-scenario"]);
    expect(systemVerifiersByStep["act07-s02"]).toEqual(["v3-dev-merchant-scope", "v3-payment-settled-balanced"]);
    expect(systemVerifiersByStep["act07-s08"]).toEqual(["v3-four-way-match"]);
    expect(systemVerifiersByStep["act01-s03"]).toEqual(["v3-admin-dashboard"]);
    expect(systemVerifiersByStep["act03-s03"]).toEqual(["area-a12-fake-rails"]);
    expect(systemVerifiersByStep["act03-s04"]).toEqual(["v3-payment-settled-balanced"]);
    expect(systemVerifiersByStep["act16-s04"]).toEqual(["v3-currency-sync"]);
    expect(systemVerifiersByStep["act02-s02"]).toEqual(["v3-communication"]);
    expect(systemVerifiersByStep["act01-s04"]).toEqual(["area-a15-users"]);
    expect(systemVerifiersByStep["act01-s05"]).toEqual(["v3-shop-reader"]);
    expect(systemVerifiersByStep["act12-s01"]).toEqual(["area-a08-approvals"]);
    expect(systemVerifiersByStep["act07-s01"]).toEqual(["v3-edfali-chain"]);
    expect(systemVerifiersByStep["act04-s01"]).toEqual(["v3-edfali-chain"]);
    expect(systemVerifiersByStep["act04-s02"]).toEqual(["v3-edfali-chain"]);
    expect(systemVerifiersByStep["act04-s03"]).toEqual(["v3-edfali-chain"]);
    expect(systemVerifiersByStep["act04-s04"]).toEqual(["v3-sandbox-routes"]);
    expect(systemVerifiersByStep["act07-s03"]).toEqual(["v3-connector-draft"]);
    expect(systemVerifiersByStep["act07-s04"]).toEqual(["v3-connector-import"]);
    expect(systemVerifiersByStep["act07-s05"]).toEqual(["v3-connector-credential"]);
    expect(systemVerifiersByStep["act07-s06"]).toEqual(["v3-connector-release"]);
    expect(systemVerifiersByStep["act07-s07"]).toEqual(["v3-connector-sale"]);
    expect(systemVerifiersByStep["act09-s02"]).toEqual([
      "case-a-timeout",
      "case-a-no-charge",
      "case-a-healthy-scenario",
      "case-a-bank-approve",
      "case-a-resolved",
      "case-a-replay",
    ]);
    const drillChecks = getStepContent("act09-s02")?.checks.map((check) => check.label) ?? [];
    expect(drillChecks).toEqual([
      "Attempt is UNKNOWN with zero books",
      "No charge while bank holds funds",
      "Edfali scenario is healthy baseline",
      "Bank approved the held payment",
      "Attempt resolved with exactly one balanced entry",
      "Idempotent replay never double-charges",
    ]);
    expect(systemVerifiersByStep["act05-s01"]).toEqual(["area-a03-merchants"]);
    expect(systemVerifiersByStep["act05-s02"]).toEqual(["area-a03-merchants"]);
    expect(systemVerifiersByStep["act05-s03"]).toEqual(["area-a03-merchants"]);
    expect(systemVerifiersByStep["act05-s04"]).toEqual(["area-a03-merchants"]);
    expect(systemVerifiersByStep["act06-s01"]).toEqual(["area-a03-merchants"]);
    expect(systemVerifiersByStep["act06-s04"]).toEqual(["area-a03-merchants"]);
    expect(systemVerifiersByStep["act08-s01"]).toEqual(["v3-edfali-chain"]);
    expect(systemVerifiersByStep["act08-s02"]).toEqual(["v3-edfali-chain"]);
    expect(systemVerifiersByStep["act08-s03"]).toEqual(["v3-edfali-chain"]);
    expect(systemVerifiersByStep["act08-s04"]).toEqual(["v3-edfali-chain"]);
    expect(systemVerifiersByStep["act06-s03"]).toEqual(["v3-edfali-chain"]);
    expect(systemVerifiersByStep["act06-s02"]).toEqual(["v3-edfali-chain"]);
    expect(systemVerifiersByStep["act16-s05"]).toEqual(["v3-edfali-chain"]);
    expect(systemVerifiersByStep["act09-s01"]).toEqual(["v3-four-way-match"]);
    expect(systemVerifiersByStep["act09-s03"]).toEqual(["v3-four-way-match"]);
    expect(systemVerifiersByStep["act09-s04"]).toEqual(["v3-four-way-match"]);
    expect(systemVerifiersByStep["act07-s09"]).toEqual(["v3-four-way-match"]);
    expect(systemVerifiersByStep["act02-s04"]).toEqual(["v3-four-way-match"]);
    expect(systemVerifiersByStep["act16-s03"]).toEqual(["v3-four-way-match"]);
    expect(systemVerifiersByStep["act10-s01"]).toEqual(["area-a06-journal-entry"]);
    expect(systemVerifiersByStep["act10-s02"]).toEqual(["area-a06-journal-entry"]);
    expect(systemVerifiersByStep["act10-s03"]).toEqual(["area-a06-journal-entry"]);
    expect(systemVerifiersByStep["act10-s04"]).toEqual(["area-a06-journal-entry"]);
    expect(systemVerifiersByStep["act10-s05"]).toEqual(["area-a06-journal-entry"]);
    expect(systemVerifiersByStep["act16-s06"]).toEqual(["area-a06-journal-entry"]);
    expect(systemVerifiersByStep["act07-s10"]).toEqual(["area-a07-cashouts"]);
    expect(systemVerifiersByStep["act16-s02"]).toEqual(["area-a07-cashouts"]);
    expect(systemVerifiersByStep["act11-s01"]).toEqual(["area-a07-cashouts"]);
    expect(systemVerifiersByStep["act11-s02"]).toEqual(["area-a07-cashouts"]);
    expect(systemVerifiersByStep["act11-s03"]).toEqual(["area-a07-cashouts"]);
    expect(systemVerifiersByStep["act11-s04"]).toEqual(["area-a07-cashouts"]);
    expect(systemVerifiersByStep["act02-s01"]).toEqual(["area-a08-approvals"]);
    expect(systemVerifiersByStep["act02-s03"]).toEqual(["area-a08-approvals"]);
    expect(systemVerifiersByStep["act16-s01"]).toEqual(["area-a08-approvals"]);
    expect(systemVerifiersByStep["act12-s02"]).toEqual(["area-a08-approvals"]);
    expect(systemVerifiersByStep["act12-s03"]).toEqual(["area-a08-approvals"]);
    expect(systemVerifiersByStep["act12-s04"]).toEqual(["area-a08-approvals"]);
    expect(systemVerifiersByStep["act13-s01"]).toEqual(["area-a11-operator-cases"]);
    expect(systemVerifiersByStep["act13-s02"]).toEqual(["area-a11-operator-cases"]);
    expect(systemVerifiersByStep["act13-s03"]).toEqual(["area-a11-operator-cases"]);
    expect(systemVerifiersByStep["act13-s04"]).toEqual(["area-a11-operator-cases"]);
    expect(systemVerifiersByStep["act14-s01"]).toEqual(["area-a04-pay-summary"]);
    expect(systemVerifiersByStep["act14-s02"]).toEqual(["area-a04-pay-summary"]);
    expect(systemVerifiersByStep["act14-s03"]).toEqual(["area-a04-pay-summary"]);
    expect(systemVerifiersByStep["act14-s04"]).toEqual(["area-a04-pay-summary"]);
    expect(systemVerifiersByStep["act15-s01"]).toEqual(["a13-backup-overview"]);
    expect(systemVerifiersByStep["act15-s02"]).toEqual(["a13-backup-overview"]);
    expect(systemVerifiersByStep["act15-s03"]).toEqual(["a13-backup-overview"]);
    expect(systemVerifiersByStep["act15-s04"]).toEqual(["a13-backup-overview"]);
    expect(systemVerifiersByStep["act15-s05"]).toEqual(["a13-backup-overview"]);
    expect(systemVerifiersByStep["act16-s07"]).toEqual(["a13-backup-overview"]);
    expect(systemVerifiersByStep["act18-s04"]).toEqual(["a13-backup-overview"]);
    expect(systemVerifiersByStep["act17-s01"]).toEqual(["area-a18-guide"]);
    expect(systemVerifiersByStep["act17-s02"]).toEqual(["area-a18-guide"]);
    expect(systemVerifiersByStep["act17-s03"]).toEqual(["area-a18-guide"]);
    expect(systemVerifiersByStep["act17-s04"]).toEqual(["area-a18-guide"]);
    expect(systemVerifiersByStep["act17-s05"]).toEqual(["area-a18-guide"]);
    expect(systemVerifiersByStep["act18-s01"]).toEqual(["v3-stack-health"]);
    expect(systemVerifiersByStep["act18-s02"]).toEqual(["v3-stack-health"]);
    expect(systemVerifiersByStep["act18-s03"]).toEqual(["v3-stack-health"]);
    expect(systemVerifiersByStep["act18-s05"]).toEqual(["v3-stack-health"]);
  });

  test("act09-s02 names all 14 AttemptStatus enums in its visible text", () => {
    const content = getStepContent("act09-s02");
    expect(content).not.toBeNull();
    const text = content ? visibleText(content, { includeTerms: true }) : "";
    const statusLabels = coverageForStep("act09-s02")
      .filter((item) => item.category === "transcripts-cbl")
      .map((item) => item.label);
    expect(statusLabels).toHaveLength(14);
    for (const status of statusLabels) {
      expect(text, status).toContain(status);
    }
  });

  test("no raw curl commands in prose; fenced bash commands carry Copy and the timeout drill's four calls", () => {
    const problems: string[] = [];
    for (const stepId of EXPECTED_AUTHORED_IDS) {
      const content = getStepContent(stepId);
      if (!content) continue;
      for (const block of proseBlocks(content)) {
        const texts =
          block.kind === "paragraph" || block.kind === "callout"
            ? [block.text]
            : block.kind === "bullets" || block.kind === "numbered"
              ? block.items
              : [];
        for (const text of texts) {
          if (/\bcurl\b/.test(text)) problems.push(`${stepId} prose contains curl: ${text.slice(0, 80)}`);
        }
        if (block.kind === "callout" && block.title && /\bcurl\b/i.test(block.title)) {
          problems.push(`${stepId} callout title mentions curl: ${block.title}`);
        }
      }
      const source = getStepMarkdown(stepId);
      if (!source) {
        problems.push(`${stepId} has no Markdown prose`);
        continue;
      }
      for (const line of markdownWithoutFences(source).split("\n")) {
        if (/\bcurl\b/.test(line)) {
          problems.push(`${stepId} markdown prose contains curl: ${line.slice(0, 80)}`);
        }
      }
      for (const block of fencedBlocks(source)) {
        if (!block.content.includes("curl")) continue;
        const info = block.info.trim();
        if (!/^bash\b/.test(info)) {
          problems.push(`${stepId} curl code block is not tagged bash: ${info}`);
        }
        if (info.split(/\s+/).length < 2) {
          problems.push(`${stepId} curl code block has no label: ${info}`);
        }
      }
    }
    expect(problems).toEqual([]);

    const drillMarkdown = getStepMarkdown("act09-s02") ?? "";
    const drillBlocks = fencedBlocks(drillMarkdown);
    const curlBlocks = drillBlocks.filter((block) => /\bcurl\s+-/.test(block.content));
    expect(curlBlocks.length).toBeGreaterThanOrEqual(4);
    expect(drillBlocks.length).toBeGreaterThanOrEqual(5);
    const commands = curlBlocks.map((block) => block.content).join("\n");
    expect(commands).toContain("/api/v1/pay/$LINK_KEY/initiate");
    expect(commands).toContain("/api/v1/pay/$LINK_KEY/logs/$ATTEMPT_ID/confirm");
    expect(commands).toContain("/api/v1/pay/$LINK_KEY/logs/$ATTEMPT_ID\"");
    expect(commands).toContain("/api/v1/return/$REFERENCE?format=json");
    expect(drillMarkdown).toContain("export CONFIRM_KEY=");
    expect(curlBlocks.filter((block) => block.content.includes("/confirm\""))).toHaveLength(2);
    expect(renderMarkdownToHtml(drillMarkdown)).toMatch(/data-copy-code="true"/);
    // Every legacy code block was migrated into the Markdown fences; no typed code blocks remain.
    const drillContent = getStepContent("act09-s02");
    const legacyCodeBlocks = [...(drillContent?.setupByHand ?? []), ...(drillContent?.walkthrough ?? [])].filter(
      (block) => block.kind === "code",
    );
    expect(legacyCodeBlocks).toHaveLength(0);
  });

  test("Markdown step links resolve to real step URLs", () => {
    const problems: string[] = [];
    for (const stepId of EXPECTED_AUTHORED_IDS) {
      const source = getStepMarkdown(stepId) ?? "";
      for (const match of source.matchAll(/\]\((\/[^)\s]+)\)/g)) {
        const href = match[1] ?? "";
        if (!href.startsWith("/chapters/")) continue;
        const id = href.split("/").filter(Boolean).at(-1) ?? "";
        const step = STEP_BY_ID.get(id);
        if (!step || step.path !== href) problems.push(`${stepId} link points to unknown step URL: ${href}`);
      }
    }
    expect(problems).toEqual([]);
  });

  test("every /sandbox/... and /portal/... route in recipes.ts and content exists in the portal routers", () => {
    const adminRoutes = routePatternsFromRouter(
      resolve(REPO_ROOT, "admin-front", "src", "router", "index.ts"),
      "",
    );
    const merchantRoutes = routePatternsFromRouter(
      resolve(REPO_ROOT, "merchant-front", "src", "router", "index.ts"),
      "/portal",
    );
    const checkoutRoutes = routePatternsFromRouter(
      resolve(REPO_ROOT, "checkout-front", "src", "router", "index.ts"),
      "",
    );
    const fakeRailsRoutes = routePatternsFromRouter(
      resolve(REPO_ROOT, "fake-rails-front", "src", "router", "index.ts"),
      "",
    );
    const routesByPrefix: Record<string, string[]> = {
      "/sandbox": adminRoutes,
      "/portal": merchantRoutes,
    };
    // Keep the parsed sets live against real files (checkout/fake-rails exist even though the gate
    // scope targets /sandbox and /portal mentions).
    expect(checkoutRoutes.some((p) => p === "/pay/:linkKey")).toBe(true);
    expect(fakeRailsRoutes.some((p) => p === "/transactions")).toBe(true);

    const sources: Array<{ label: string; text: string }> = [
      { label: "catalog/recipes.ts", text: RECIPES.map((recipe) => [recipe.purpose, ...recipe.steps, ...recipe.notes].join("\n")).join("\n") },
      ...readdirSync(CONTENT_DIR)
        .filter((name) => /\.(ts|md)$/.test(name) && name !== "index.ts")
        .sort()
        .map((name) => ({
          label: `catalog/content/${name}`,
          text: readFileSync(resolve(CONTENT_DIR, name), "utf8"),
        })),
    ];
    const problems: string[] = [];
    for (const source of sources) {
      for (const match of source.text.matchAll(/\/(?:sandbox|portal)\/[A-Za-z0-9_\-/:]+/g)) {
        const start = match.index ?? 0;
        const before = start > 0 ? source.text[start - 1]! : "";
        // Skip API paths like /api/v1/admin/sandbox/...; URLs after :port are allowed.
        if (/[A-Za-z]/.test(before)) continue;
        const candidate = match[0].replace(/\/+$/, "");
        const prefix = candidate.startsWith("/sandbox/") ? "/sandbox" : candidate.startsWith("/portal/") ? "/portal" : null;
        if (!prefix) {
          problems.push(`${source.label}: unrecognized portal route mention ${candidate}`);
          continue;
        }
        if (!routeMatches(routesByPrefix[prefix]!, candidate)) {
          problems.push(`${source.label}: route ${candidate} does not exist in ${prefix === "/sandbox" ? "admin-front" : "merchant-front"} router/page tree`);
        }
      }
    }
    expect(problems).toEqual([]);
  });

  test("By-Hand path verifiers never require Data Lab actions to have run first", () => {
    const problems: string[] = [];
    const userEnterableParams = new Set(["reference", "attemptId", "linkKey", "merchantId"]);
    for (const stepId of EXPECTED_AUTHORED_IDS) {
      const content = getStepContent(stepId);
      if (!content) continue;
      for (const check of content.checks) {
        if (check.kind !== "system" || !check.verifierId) continue;
        const spec = ALL_VERIFIER_SPECS[check.verifierId];
        if (!spec) {
          problems.push(`${stepId} ${check.verifierId} has no verifier spec`);
          continue;
        }
        for (const required of spec.requiredParams) {
          if (!userEnterableParams.has(required)) {
            problems.push(`${stepId} ${check.verifierId} requires ${required}, which the By-Hand tester cannot supply`);
          }
        }
        for (const param of spec.params) {
          if (!userEnterableParams.has(param)) {
            problems.push(`${stepId} ${check.verifierId} exposes param ${param}, which the By-Hand tester cannot supply`);
          }
        }
      }
    }
    const sandboxSpec = ALL_VERIFIER_SPECS["v3-sandbox-demo-workspace"];
    expect(sandboxSpec).toBeTruthy();
    expect(sandboxSpec?.params).toEqual(["merchantId"]);
    expect(sandboxSpec?.requiredParams).toEqual([]);
    const v3Source = readFileSync(resolve(REPO_ROOT, "uat-studio", "server", "verifiers", "v3.ts"), "utf8");
    if (v3Source.includes("const merchantId = labMerchantId();")) {
      problems.push("v3.ts still hardcodes labMerchantId() as the only accepted Sandbox merchant");
    }
    if (!v3Source.includes("devMerchantEmail") || !v3Source.includes("requested merchantId")) {
      problems.push("v3.ts is missing dev-merchant auto-resolution / optional merchantId support");
    }
    expect(problems).toEqual([]);
  });

  test("Go-Live gate requires authored content + manual pass + latest PASSED checks + confirmations", () => {
    const base = {
      stepStates: [] as Array<{ stepId: string; status: "passed" }>,
      checks: [] as Array<{ stepId: string; checkId: string; status: "PASSED" | "FAILED" | "BLOCKED" | "NOT_VERIFIED"; checkedAt?: string }>,
      confirmations: [] as Array<{ stepId: string; confirmationId: string; checked: boolean }>,
      defects: [] as Array<{ status: string }>,
    };
    const content = getStepContent("act01-s01");
    expect(content).not.toBeNull();
    if (!content) return;
    const requiredChecks = content.checks.filter((c) => c.kind === "system").map((c) => c.verifierId ?? c.id);

    // An unauthored step marked passed must never count as verified.
    const unauthored = computeGateSummary({
      ...base,
      stepStates: [{ stepId: "act99-s99", status: "passed" }],
    });
    expect(unauthored.authoredSteps).toBe(EXPECTED_AUTHORED_IDS.length);
    expect(unauthored.passedSteps).toBe(0);
    expect(unauthored.verifiedSteps).toBe(0);
    expect(unauthored.ready).toBe(false);

    const manualOnly = computeGateSummary({
      ...base,
      stepStates: [{ stepId: "act01-s01", status: "passed" }],
    });
    expect(manualOnly.passedSteps).toBe(1);
    expect(manualOnly.verifiedSteps).toBe(0);
    expect(manualOnly.ready).toBe(false);

    const checksPassed = computeGateSummary({
      ...base,
      stepStates: [{ stepId: "act01-s01", status: "passed" }],
      checks: requiredChecks.map((checkId) => ({
        stepId: "act01-s01",
        checkId,
        status: "PASSED" as const,
        checkedAt: "2026-12-24T00:00:00.000Z",
      })),
      confirmations: content.confirmations.map((confirmation) => ({
        stepId: "act01-s01",
        confirmationId: confirmation.id,
        checked: true,
      })),
    });
    expect(checksPassed.verifiedSteps).toBe(1);
    expect(checksPassed.passedSystemChecks).toBe(requiredChecks.length);
    expect(checksPassed.checkedConfirmations).toBe(content.confirmations.length);
    // 85 other steps are still unpassed/unauthored, so the overall gate remains blocked.
    expect(checksPassed.ready).toBe(false);

    const failedCheck = computeGateSummary({
      ...base,
      stepStates: [{ stepId: "act01-s01", status: "passed" }],
      checks: requiredChecks.map((checkId, index) => ({
        stepId: "act01-s01",
        checkId,
        status: index === 0 ? ("FAILED" as const) : ("PASSED" as const),
        checkedAt: "2026-12-24T00:00:00.000Z",
      })),
      confirmations: content.confirmations.map((confirmation) => ({
        stepId: "act01-s01",
        confirmationId: confirmation.id,
        checked: true,
      })),
    });
    expect(failedCheck.verifiedSteps).toBe(0);

    // A newer FAILED result overrides an older PASSED result (both caller orders).
    const passThenFail = computeGateSummary({
      ...base,
      stepStates: [{ stepId: "act01-s01", status: "passed" }],
      checks: [
        ...requiredChecks.map((checkId, index) => ({
          stepId: "act01-s01",
          checkId,
          status: index === 0 ? ("FAILED" as const) : ("PASSED" as const),
          checkedAt: index === 0 ? "2026-12-24T00:02:00.000Z" : "2026-12-24T00:02:00.000Z",
        })),
        ...requiredChecks.map((checkId) => ({
          stepId: "act01-s01",
          checkId,
          status: "PASSED" as const,
          checkedAt: "2026-12-24T00:01:00.000Z",
        })),
      ],
      confirmations: content.confirmations.map((confirmation) => ({
        stepId: "act01-s01",
        confirmationId: confirmation.id,
        checked: true,
      })),
    });
    expect(passThenFail.verifiedSteps).toBe(0);
    const failThenPass = computeGateSummary({
      ...base,
      stepStates: [{ stepId: "act01-s01", status: "passed" }],
      checks: [
        ...requiredChecks.map((checkId) => ({
          stepId: "act01-s01",
          checkId,
          status: "PASSED" as const,
          checkedAt: "2026-12-24T00:01:00.000Z",
        })),
        ...requiredChecks.map((checkId) => ({
          stepId: "act01-s01",
          checkId,
          status: "PASSED" as const,
          checkedAt: "2026-12-24T00:00:00.000Z",
        })),
      ],
      confirmations: content.confirmations.map((confirmation) => ({
        stepId: "act01-s01",
        confirmationId: confirmation.id,
        checked: true,
      })),
    });
    expect(failThenPass.verifiedSteps).toBe(1);

    // BLOCKED or NOT_VERIFIED results are never a pass.
    const blockedCheck = computeGateSummary({
      ...base,
      stepStates: [{ stepId: "act01-s01", status: "passed" }],
      checks: requiredChecks.map((checkId, index) => ({
        stepId: "act01-s01",
        checkId,
        status: index === 0 ? ("BLOCKED" as const) : ("PASSED" as const),
        checkedAt: "2026-12-24T00:00:00.000Z",
      })),
      confirmations: content.confirmations.map((confirmation) => ({
        stepId: "act01-s01",
        confirmationId: confirmation.id,
        checked: true,
      })),
    });
    expect(blockedCheck.verifiedSteps).toBe(0);

    const notVerifiedCheck = computeGateSummary({
      ...base,
      stepStates: [{ stepId: "act01-s01", status: "passed" }],
      checks: requiredChecks.map((checkId, index) => ({
        stepId: "act01-s01",
        checkId,
        status: index === 0 ? ("NOT_VERIFIED" as const) : ("PASSED" as const),
        checkedAt: "2026-12-24T00:00:00.000Z",
      })),
      confirmations: content.confirmations.map((confirmation) => ({
        stepId: "act01-s01",
        confirmationId: confirmation.id,
        checked: true,
      })),
    });
    expect(notVerifiedCheck.verifiedSteps).toBe(0);

    // Every required confirmation is required; an unchecked one blocks verification.
    const missingConfirmation = computeGateSummary({
      ...base,
      stepStates: [{ stepId: "act01-s01", status: "passed" }],
      checks: requiredChecks.map((checkId) => ({
        stepId: "act01-s01",
        checkId,
        status: "PASSED" as const,
        checkedAt: "2026-12-24T00:00:00.000Z",
      })),
      confirmations: content.confirmations.map((confirmation, index) => ({
        stepId: "act01-s01",
        confirmationId: confirmation.id,
        checked: index > 0,
      })),
    });
    expect(missingConfirmation.verifiedSteps).toBe(0);

    // An open defect is counted and blocks readiness.
    const openDefect = computeGateSummary({
      ...base,
      stepStates: [{ stepId: "act01-s01", status: "passed" }],
      checks: requiredChecks.map((checkId) => ({
        stepId: "act01-s01",
        checkId,
        status: "PASSED" as const,
        checkedAt: "2026-12-24T00:00:00.000Z",
      })),
      confirmations: content.confirmations.map((confirmation) => ({
        stepId: "act01-s01",
        confirmationId: confirmation.id,
        checked: true,
      })),
      defects: [{ status: "OPEN" }],
    });
    expect(openDefect.openDefects).toBe(1);
    expect(openDefect.ready).toBe(false);
  });
});
