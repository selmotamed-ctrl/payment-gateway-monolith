#!/usr/bin/env bun
// WP-03 headless render gate: boots the built v3.2 SPA on a temporary UAT server and
// drives all 6 views + Arabic RTL in headless Chromium, failing on any console/page/API error.
import { createRequire } from "node:module";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { resolve } from "node:path";
import { createUatServer } from "../server/index.ts";

const requireFromTests = createRequire(resolve(import.meta.dir, "../../tests/package.json"));
const { chromium } = requireFromTests("playwright") as {
  chromium: { launch(options: Record<string, unknown>): Promise<any> };
};

// Make the server-side environment probes fail fast and deterministically (no local services needed).
for (const key of [
  "UAT_ADMIN_API",
  "UAT_MERCHANT_API",
  "UAT_CHECKOUT_API",
  "UAT_ADMIN_PORTAL_URL",
  "UAT_MERCHANT_PORTAL_URL",
  "UAT_CHECKOUT_PORTAL_URL",
  "UAT_FAKE_RAILS_PORTAL_URL",
]) {
  process.env[key] = "http://127.0.0.1:1";
}
delete process.env.UAT_RUNNER_OBJECT_STORAGE_URL;

const tempRoot = mkdtempSync(resolve(tmpdir(), "uat-v3-headless-"));
const dbPath = resolve(tempRoot, "headless.sqlite");
const distDir = resolve(import.meta.dir, "../dist");
const instance = createUatServer({ port: 0, dbPath, distDir });

const consoleErrors: string[] = [];
const pageErrors: string[] = [];
const badResponses: string[] = [];
const failures: string[] = [];
const passed: string[] = [];

function check(name: string, condition: boolean, detail: string): void {
  if (condition) {
    passed.push(`${name} — ${detail}`);
    console.log(`[headless] PASS ${name}: ${detail}`);
  } else {
    failures.push(`${name} — ${detail}`);
    console.error(`[headless] FAIL ${name}: ${detail}`);
  }
}

async function main(): Promise<void> {
  const browser = await chromium.launch({ headless: true, args: ["--no-sandbox"] });
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  const page = await context.newPage();
  const origin = instance.url;

  page.on("console", (message: any) => {
    if (message.type() === "error") consoleErrors.push(message.text());
  });
  page.on("pageerror", (error: any) => {
    pageErrors.push(error instanceof Error ? error.message : String(error));
  });
  page.on("response", (response: any) => {
    const url = response.url();
    if (!url.startsWith(origin)) return;
    if (url.endsWith("/favicon.ico")) return;
    if (response.status() >= 400) badResponses.push(`${response.status()} ${url}`);
  });

  const goto = async (path: string, selector: string): Promise<void> => {
    await page.goto(`${origin}${path}`, { waitUntil: "networkidle" });
    await page.waitForSelector(selector, { timeout: 8000 });
  };

  // 1. Journey Home
  await goto("/", ".v3-home");
  const home = await page.evaluate(() => ({
    h1: document.querySelector(".v3-home h1")?.textContent ?? "",
    healthTiles: document.querySelectorAll(".v3-health-tile").length,
    chapters: document.querySelectorAll(".v3-chapter-card").length,
    navLinks: document.querySelectorAll(".v3-nav-link").length,
    runChip: Boolean(document.querySelector(".v3-run-chip")),
    gate: Boolean(document.querySelector("[data-uat-v3-golive]")),
  }));
  check("home", home.h1.includes("One real payment") && home.chapters === 15 && home.healthTiles >= 10 && home.navLinks === 5 && home.runChip && home.gate, JSON.stringify(home));
  const homeGate = await page.evaluate(() => ({
    state: document.querySelector("[data-uat-v3-gate-state]")?.getAttribute("data-uat-v3-gate-state") ?? "",
    counts: document.querySelector("[data-uat-v3-gate-counts]")?.textContent ?? "",
    text: document.querySelector("[data-uat-v3-golive]")?.textContent ?? "",
  }));
  check(
    "home-gate-honesty",
    homeGate.state === "blocked" && !homeGate.text.includes("Ready for sign-off") && /Steps verified: 0\/86/.test(homeGate.counts) && /System checks passed: 0\/\d+/.test(homeGate.counts),
    JSON.stringify(homeGate),
  );

  // Client-side navigation: Home -> Coverage
  await page.click(".v3-nav a[href='/coverage']");
  await page.waitForSelector(".v3-coverage", { timeout: 8000 });
  check("client-navigation", new URL(page.url()).pathname === "/coverage", page.url());

  // 2. Live Coverage Matrix
  const coverage = await page.evaluate(() => ({
    tabs: document.querySelectorAll(".v3-tab").length,
    items: document.querySelectorAll(".v3-coverage-item").length,
    summary: document.querySelector(".v3-page-head .v3-muted")?.textContent ?? "",
  }));
  check("coverage", coverage.tabs === 12 && coverage.items > 0 && /\d+ of \d+/.test(coverage.summary), JSON.stringify(coverage));
  await page.fill("[data-uat-v3-coverage-search]", "sandbox");
  const filtered = await page.evaluate(() => document.querySelectorAll(".v3-coverage-item").length);
  check("coverage-search", filtered > 0, `${filtered} items match "sandbox"`);

  // 3. Story Walkthrough — every authored step renders its per-step Markdown prose and typed UI.
  const authoredRoutes = [
    { path: "/chapters/1/act01-s01", h1: "Startup Safety Gates", stages: 3, checks: 2, codeBlocks: 0, statusRows: 0, dataLab: 0 },
    { path: "/chapters/1/act01-s02", h1: "Admin Sign-In", stages: 4, checks: 2, codeBlocks: 0, statusRows: 0, dataLab: 0 },
    { path: "/chapters/1/act03-s01", h1: "Admin Sandbox Control", stages: 9, checks: 2, codeBlocks: 0, statusRows: 0, dataLab: 4 },
    { path: "/chapters/1/act07-s02", h1: "Sell One Baseline", stages: 5, checks: 2, codeBlocks: 0, statusRows: 0, dataLab: 0 },
    { path: "/chapters/1/act07-s08", h1: "Four-Way Investigation", stages: 6, checks: 1, codeBlocks: 0, statusRows: 0, dataLab: 0 },
    { path: "/chapters/1/act01-s03", h1: "Admin Dashboard KPIs", stages: 6, checks: 1, codeBlocks: 0, statusRows: 0, dataLab: 0 },
    { path: "/chapters/7/act09-s02", h1: "Triggering UNKNOWN", stages: 9, checks: 6, codeBlocks: 5, statusRows: 14, dataLab: 3 },
  ];
  const markdownFailures: string[] = [];
  for (const spec of authoredRoutes) {
    await goto(spec.path, ".v3-walkthrough-view");
    const data = await page.evaluate(() => {
      const body = document.querySelector(".v3-md-prose .v3-md-body");
      const tableWraps = Array.from(document.querySelectorAll(".v3-md-prose .v3-table-scroll"));
      const details = Array.from(document.querySelectorAll(".v3-md-prose details.v3-md-details"));
      return {
        h1: document.querySelector(".v3-step-header h1")?.textContent ?? "",
        hasBody: Boolean(body),
        headings: Array.from(document.querySelectorAll(".v3-md-prose h2")).map((el) => el.textContent ?? ""),
        stages: Array.from(document.querySelectorAll(".v3-md-prose h3")).filter((el) =>
          (el.textContent ?? "").startsWith("Stage "),
        ).length,
        outlineChapters: document.querySelectorAll(".v3-outline-chapter").length,
        statusControls: document.querySelectorAll(".v3-status-controls button").length,
        keyTerms: document.querySelectorAll("[data-uat-v3-key-terms] .v3-term-chip").length,
        checks: document.querySelectorAll(".v3-check-card").length,
        tables: document.querySelectorAll(".v3-md-prose table.v3-md-table").length,
        tableWraps: tableWraps.length,
        tablesScrollable: tableWraps.length > 0 && tableWraps.every((el) => getComputedStyle(el).overflowX === "auto"),
        details: details.length,
        detailsClosed: details.every((el) => !(el as HTMLDetailsElement).open),
        callouts: document.querySelectorAll(".v3-md-prose .v3-callout").length,
        dataLabLinks: document.querySelectorAll(".v3-md-datalab .v3-quick-row a").length,
        dataLabUsage: (document.querySelector(".v3-md-datalab")?.textContent ?? "").includes("Preflight · PASSED"),
        singleLayout: Boolean(document.querySelector(".v3-md-layout.is-single")),
        legacyWhatThisIs: (document.body.textContent ?? "").includes("What this is"),
        placeholder: (document.body.textContent ?? "").includes("scheduled for a later writing work package"),
        codeBlocks: document.querySelectorAll(".v3-walkthrough-view .v3-code-block").length,
        copyButtons: document.querySelectorAll(".v3-walkthrough-view [data-copy-code]").length,
        statusRows: Array.from(document.querySelectorAll(".v3-md-prose table tbody tr")).filter((row) =>
          (row.textContent ?? "").includes("AttemptStatus "),
        ).length,
        overflow: document.documentElement.scrollWidth > window.innerWidth,
      };
    });
    const ok =
      data.h1.includes(spec.h1) &&
      data.hasBody &&
      ["What you'll do", "Before you start", "Walkthrough", "More detail"].every((heading) =>
        data.headings.includes(heading),
      ) &&
      data.stages === spec.stages &&
      data.outlineChapters === 15 &&
      data.statusControls === 4 &&
      data.keyTerms > 0 &&
      data.checks === spec.checks &&
      data.tables >= 1 &&
      data.tableWraps === data.tables &&
      data.tablesScrollable &&
      data.details >= 1 &&
      data.detailsClosed &&
      data.dataLabLinks === spec.dataLab &&
      (spec.dataLab === 0 ? data.singleLayout : data.dataLabUsage) &&
      !data.legacyWhatThisIs &&
      !data.placeholder &&
      data.codeBlocks === spec.codeBlocks &&
      data.copyButtons === data.codeBlocks &&
      data.statusRows === spec.statusRows &&
      !data.overflow;
    if (!ok) markdownFailures.push(`${spec.path}: ${JSON.stringify(data)}`);
    // Narrow mobile viewport: tables scroll sideways, the page itself never overflows.
    await page.setViewportSize({ width: 390, height: 844 });
    await page.reload({ waitUntil: "networkidle" });
    await page.waitForSelector(".v3-walkthrough-view", { timeout: 8000 });
    const mobileOverflow = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
    if (mobileOverflow) markdownFailures.push(`${spec.path}: 390px page overflow`);
    await page.setViewportSize({ width: 1280, height: 900 });
  }
  check("markdown-pages", markdownFailures.length === 0, markdownFailures.length === 0 ? `${authoredRoutes.length} authored Markdown pages render desktop + 390px` : markdownFailures.join(" | "));

  // Clickable URLs in Markdown prose (linkify) and typed fields.
  await goto("/chapters/1/act01-s02", ".v3-walkthrough-view");
  const links = await page.evaluate(() => {
    const anchors = Array.from(document.querySelectorAll(".v3-article a[href^='http']")) as HTMLAnchorElement[];
    return anchors.map((anchor) => ({
      href: anchor.getAttribute("href"),
      target: anchor.getAttribute("target"),
      rel: anchor.getAttribute("rel"),
    }));
  });
  check(
    "clickable-urls",
    links.length > 0 && links.every((link) => /^https?:\/\//.test(link.href ?? "") && link.target === "_blank" && (link.rel ?? "").includes("noopener") && (link.rel ?? "").includes("noreferrer")),
    `${links.length} external link(s)`,
  );

  // Persisted Check Now parameter across reload.
  await goto("/chapters/1/act07-s02", ".v3-walkthrough-view");
  const paramPersistence = await (async () => {
    const input = page.locator("[data-param='reference']");
    await input.fill("PA-PERSIST-TEST");
    await page.reload({ waitUntil: "networkidle" });
    await page.waitForSelector(".v3-walkthrough-view", { timeout: 8000 });
    return page.locator("[data-param='reference']").inputValue();
  })();
  check("step-param-persistence", paramPersistence === "PA-PERSIST-TEST", paramPersistence);

  // Collapsible More detail opens and closes cleanly on the reference page.
  await goto("/chapters/1/act03-s01", ".v3-walkthrough-view");
  const detailsToggle = await (async () => {
    const summary = page.locator(".v3-md-prose details.v3-md-details summary").first();
    const before = await page.locator(".v3-md-prose details.v3-md-details").first().evaluate((el) => (el as HTMLDetailsElement).open);
    await summary.click();
    const after = await page.locator(".v3-md-prose details.v3-md-details").first().evaluate((el) => (el as HTMLDetailsElement).open);
    await summary.click();
    const closed = await page.locator(".v3-md-prose details.v3-md-details").first().evaluate((el) => (el as HTMLDetailsElement).open);
    return { before, after, closed };
  })();
  check("details-toggle", !detailsToggle.before && detailsToggle.after && !detailsToggle.closed, JSON.stringify(detailsToggle));

  await goto("/chapters/3/act01-s04", ".v3-walkthrough-view");
  const unauthored = await page.evaluate(() => ({
    placeholder: document.body.textContent?.includes("scheduled for a later writing work package") ?? false,
  }));
  check("unauthored-notice", unauthored.placeholder, "later-step placeholder shown honestly");

  // 4. Data Lab
  await goto("/data-lab?action=dl-sbx-seed-demo", ".v3-datalab");
  const datalab = await page.evaluate(() => ({
    items: document.querySelectorAll(".v3-dl-item").length,
    title: document.querySelector(".v3-dl-detail h2")?.textContent ?? "",
    safety: Boolean(document.querySelector(".v3-safety-banner")),
    phraseInput: Boolean(document.querySelector("[data-uat-v3-confirm-phrase]")),
    logs: Boolean(document.querySelector("[data-uat-v3-dl-logs]")),
  }));
  check("datalab", datalab.items === 23 && datalab.title.includes("Seed Sandbox demo workspace") && datalab.safety && datalab.phraseInput && datalab.logs, JSON.stringify(datalab));
  const runDisabledBefore = await page.isDisabled("[data-uat-v3-dl-run]");
  await page.fill("[data-uat-v3-confirm-phrase]", "SEED SANDBOX DEMO");
  const runDisabledAfter = await page.isDisabled("[data-uat-v3-dl-run]");
  check("datalab-confirmation", runDisabledBefore && !runDisabledAfter, `disabled before=${runDisabledBefore} after=${runDisabledAfter}`);
  await page.reload({ waitUntil: "networkidle" });
  await page.waitForSelector(".v3-datalab", { timeout: 8000 });
  const persistedConfirm = await page.locator("[data-uat-v3-confirm-phrase]").inputValue();
  check("datalab-persistence", persistedConfirm === "SEED SANDBOX DEMO", persistedConfirm);

  // 5. Verification Runners & Go-Live Sign-Off
  await goto("/signoff", ".v3-signoff");
  const signoff = await page.evaluate(() => ({
    runners: document.querySelectorAll(".v3-runner-card").length,
    comparator: Boolean(document.querySelector("[data-uat-v3-comparator]")),
    defects: Boolean(document.querySelector("[data-uat-v3-defects]")),
    exports: document.querySelectorAll(".v3-export-card a").length,
    gate: document.querySelector("[data-uat-v3-signoff-gate-state]")?.getAttribute("data-uat-v3-signoff-gate-state") ?? "",
    gateCounts: document.querySelector("[data-uat-v3-signoff-gate-counts]")?.textContent ?? "",
  }));
  check(
    "signoff",
    signoff.runners === 9 &&
      signoff.comparator &&
      signoff.defects &&
      signoff.exports === 3 &&
      signoff.gate === "blocked" &&
      /Steps verified0\/86/.test(signoff.gateCounts) &&
      /System checks passed0\/\d+/.test(signoff.gateCounts),
    JSON.stringify(signoff),
  );
  const signoffFacts = await page.evaluate(() => {
    const root = document.querySelector("[data-uat-v3-signoff-gate-counts]");
    const facts: Record<string, string> = {};
    if (root) {
      for (const dt of root.querySelectorAll("dt")) {
        facts[dt.textContent ?? ""] = dt.nextElementSibling?.textContent ?? "";
      }
    }
    return facts;
  });
  const homeSteps = /Steps verified: ([^·]+)/.exec(homeGate.counts)?.[1]?.trim() ?? "";
  const homeChecks = /System checks passed: ([^·]+)/.exec(homeGate.counts)?.[1]?.trim() ?? "";
  const homeConfirmations = /Confirmations checked: ([^·]+)/.exec(homeGate.counts)?.[1]?.trim() ?? "";
  const homeDefects = /Open defects: (.+?)(?: \(manual passed|$)/.exec(homeGate.counts)?.[1]?.trim() ?? "";
  check(
    "home-signoff-agree",
    homeSteps === signoffFacts["Steps verified"] &&
      homeChecks === signoffFacts["System checks passed"] &&
      homeConfirmations === signoffFacts["Confirmations checked"] &&
      homeDefects === signoffFacts["Open defects"],
    JSON.stringify({ homeSteps, homeChecks, homeConfirmations, homeDefects, signoffFacts }),
  );

  // A blocked runner's preflight failure remains visible in the Sign-Off card.
  const blockedRunnerCard = page.locator('[data-runner-id="vr-evolution-e2e"]');
  await blockedRunnerCard.getByRole("button", { name: "Preflight", exact: true }).click();
  await page.waitForFunction(
    () => (document.querySelector('[data-runner-id="vr-evolution-e2e"]')?.textContent ?? "").includes("Preflight · FAILED"),
    { timeout: 8000 },
  );
  const blockedRunner = await blockedRunnerCard.evaluate((el) => ({
    text: el.textContent ?? "",
    hasResult: Boolean(el.querySelector(".v3-result-box")),
  }));
  check(
    "blocked-runner-visible",
    blockedRunner.hasResult &&
      blockedRunner.text.includes("Preflight · FAILED") &&
      blockedRunner.text.includes("EVOLUTION_RUNNER"),
    blockedRunner.text.slice(0, 220),
  );

  // 6. Glossary & Environment + Arabic RTL toggle
  await goto("/glossary", ".v3-glossary");
  const glossary = await page.evaluate(() => ({
    terms: document.querySelectorAll(".v3-term-card").length,
    recipes: document.querySelectorAll(".v3-recipe-card").length,
    reset: Boolean(document.querySelector("[data-uat-v3-reset]")),
    environment: Boolean(document.querySelector("[data-uat-v3-environment]")),
  }));
  check("glossary", glossary.terms > 90 && glossary.recipes === 12 && glossary.reset && glossary.environment, JSON.stringify(glossary));
  await page.fill("[data-uat-v3-term-search]", "idempotency");
  const filteredTerms = await page.evaluate(() => document.querySelectorAll(".v3-term-card").length);
  check("glossary-search", filteredTerms > 0, `${filteredTerms} terms match "idempotency"`);

  await page.click("[data-uat-v3-locale-toggle]");
  await page.waitForFunction(() => document.documentElement.lang === "ar" && document.documentElement.dir === "rtl", { timeout: 5000 });
  const arabic = await page.evaluate(() => ({
    lang: document.documentElement.lang,
    dir: document.documentElement.dir,
    navHome: document.querySelector(".v3-nav-link")?.textContent ?? "",
    mainDir: document.querySelector("main")?.getAttribute("dir") ?? "",
  }));
  check("arabic-rtl", arabic.lang === "ar" && arabic.dir === "rtl" && /[\u0600-\u06FF]/.test(arabic.navHome) && arabic.mainDir === "ltr", JSON.stringify(arabic));
  await page.click("[data-uat-v3-locale-toggle]");
  await page.waitForFunction(() => document.documentElement.lang === "en" && document.documentElement.dir === "ltr", { timeout: 5000 });

  // Final error gates
  check("console-errors", consoleErrors.length === 0, `${consoleErrors.length} console error(s)${consoleErrors.length ? `: ${consoleErrors.slice(0, 3).join(" | ")}` : ""}`);
  check("page-errors", pageErrors.length === 0, `${pageErrors.length} page error(s)${pageErrors.length ? `: ${pageErrors.slice(0, 3).join(" | ")}` : ""}`);
  check("http-errors", badResponses.length === 0, `${badResponses.length} HTTP error response(s)${badResponses.length ? `: ${badResponses.slice(0, 3).join(" | ")}` : ""}`);

  await context.close();
  await browser.close();
  console.log(`[headless] Summary: ${passed.length} checks passed, ${failures.length} failed`);
  if (consoleErrors.length > 0) console.log(`consoleErrors=${JSON.stringify(consoleErrors)}`);
  if (pageErrors.length > 0) console.log(`pageErrors=${JSON.stringify(pageErrors)}`);
  if (badResponses.length > 0) console.log(`badResponses=${JSON.stringify(badResponses)}`);
}

try {
  await main();
} catch (error) {
  console.error(`[headless] FATAL ${error instanceof Error ? error.stack ?? error.message : String(error)}`);
  failures.push("fatal");
} finally {
  instance.stop();
  rmSync(tempRoot, { recursive: true, force: true });
}
if (failures.length > 0) process.exit(1);
