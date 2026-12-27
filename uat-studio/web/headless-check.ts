#!/usr/bin/env bun
// WP-03 headless render gate: boots the built v3.2 SPA on a temporary UAT server and
// drives all 6 views + Arabic RTL in headless Chromium, failing on any console/page/API error.
import { createRequire } from "node:module";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { resolve } from "node:path";
import { arabicLessons } from "../catalog/content/ar/index.ts";
import { STEPS } from "../catalog/path.ts";
import { authoredStepIds, getStepContent } from "../catalog/content/index.ts";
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
  const authoredRoutes = STEPS.filter((step) => getStepContent(step.id)).map((step) => {
    const content = getStepContent(step.id)!;
    return {
      path: step.path,
      h1: step.title,
      stages: content.markdown!.match(/^### Stage /gm)?.length ?? 0,
      checks: content.checks.length,
      dataLab: content.optionalDataLab.length,
    };
  });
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
        statusControls: Array.from(document.querySelectorAll(".v3-status-controls button"), button => button.getAttribute("data-step-status")),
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
        placeholder: (document.body.textContent ?? "").includes("This walkthrough is still being written"),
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
      data.outlineChapters === 15 &&
      data.statusControls.join(",") === "pending,in_progress,passed,failed,blocked" &&
      data.keyTerms > 0 &&
      data.tables >= 1 &&
      data.tableWraps === data.tables &&
      data.tablesScrollable &&
      data.details >= 1 &&
      data.detailsClosed &&
      data.stages === spec.stages &&
      data.checks === spec.checks &&
      data.dataLabLinks === spec.dataLab &&
      !data.legacyWhatThisIs &&
      !data.placeholder &&
      data.copyButtons === data.codeBlocks &&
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

  await goto("/chapters/2/act03-s02", ".v3-walkthrough-view");
  const resetPanel = page.locator(".v3-md-datalab");
  const warning = await resetPanel.locator("p").first().innerText();
  const resetLink = await resetPanel.locator("a").getAttribute("href");
  check(
    "fake-rails-cleanup",
    warning.includes("Skip this reset") && warning.includes("every merchant") &&
      !warning.includes("Run action") && resetLink === "/data-lab?action=dl-fr-reset-accounts",
    "shared reset warning precedes the optional cleanup link",
  );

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

  const pending = STEPS.find((step) => !getStepContent(step.id));
  if (pending) {
    await goto(pending.path, ".v3-walkthrough-view");
    const notice = await page.getByText("This walkthrough is still being written").isVisible();
    const canPass = await page.locator(".v3-status-controls").getByRole("button", { name: "Passed", exact: true }).count();
    const evidence = await page.locator(".v3-check-card, .v3-md-prose").count();
    check("unauthored-notice", notice && !canPass && !evidence, pending.path);
  }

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
    homeGate.counts.includes(`Authored steps: ${authoredStepIds().length}/86`) &&
    signoffFacts["Authored steps"] === `${authoredStepIds().length}/86` &&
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
  check("arabic-rtl", arabic.lang === "ar" && arabic.dir === "rtl" && /[\u0600-\u06FF]/.test(arabic.navHome) && arabic.mainDir === "rtl", JSON.stringify(arabic));
  await goto("/chapters/1/act01-s01", ".v3-walkthrough-view");
  check("arabic-lesson", await page.locator('.v3-md-body[lang="ar"][dir="rtl"]').count() === 1 &&
    (await page.locator(".v3-article").innerText()).includes("البوابات الأربع تستجيب"), "Arabic prose and checks");
  await goto("/chapters/1/act01-s02", ".v3-walkthrough-view");
  check("arabic-login", await page.locator('.v3-md-body[lang="ar"][dir="rtl"]').innerText().then(body => body.includes("ثلاث بوابات")), "Arabic sign-in lesson");
  await goto("/chapters/1/act03-s01", ".v3-walkthrough-view");
  check("arabic-sandbox", (await page.locator('.v3-md-body[lang="ar"][dir="rtl"]').innerText()).includes("المرحلة التاسعة"), "Arabic Sandbox walkthrough");
  await goto("/chapters/1/act07-s02", ".v3-walkthrough-view");
  check("arabic-sale", (await page.locator('.v3-md-body[lang="ar"][dir="rtl"]').innerText()).includes("ادفعلي"), "Arabic Edfali checkout");
  const translated = STEPS;
  check("arabic-coverage", STEPS.every(step => arabicLessons[step.id]), "Every walkthrough has Arabic copy");
  const arabicFailures: string[] = [];
  for (const width of [1280, 390]) {
    await page.setViewportSize({ width, height: width === 390 ? 844 : 900 });
    for (const step of translated) {
      await page.goto(origin + step.path, { waitUntil: "domcontentloaded" });
      await page.waitForSelector(".v3-md-body", { timeout: 8000 });
      const valid = await page.evaluate(() => {
        const body = document.querySelector('.v3-md-body[lang="ar"][dir="rtl"]');
        return body && /[ء-ي]/.test(body.textContent ?? "") &&
          document.documentElement.scrollWidth <= window.innerWidth;
      });
      if (!valid) arabicFailures.push(step.id + " at " + width);
    }
  }
  check("arabic-pages", arabicFailures.length === 0,
    arabicFailures.join(", ") || translated.length + " Arabic lessons at desktop and mobile widths");
  await page.setViewportSize({ width: 1280, height: 900 });
  await page.click("[data-uat-v3-locale-toggle]");
  await page.waitForFunction(() => document.documentElement.lang === "en" && document.documentElement.dir === "ltr", { timeout: 5000 });

  // Exercise the real status controls against this server's temporary database.
  const chapterSteps = STEPS.filter(step => step.chapterNumber === 2);
  const current = '.v3-outline-link[aria-current="page"]';
  const chapterBadge = ".v3-outline-chapter[open] summary .v3-status-chip";
  const mark = async (status: string) => {
    await page.click(`[data-step-status="${status}"]`);
    await page.waitForSelector(`${current} .status-${status}`, { timeout: 5000 });
  };
  await goto(chapterSteps[0]!.path, current);
  check("default-pending", await page.locator(current + " .status-pending").count() === 1 &&
    await page.locator(chapterBadge).innerText() === "Pending", "Untouched step and chapter");
  for (const status of ["failed", "pending", "passed"]) {
    await mark(status);
    await page.reload();
    await page.waitForSelector(current);
    check("persist-" + status, await page.locator(current + " .status-" + status).count() === 1 &&
      await page.locator(chapterBadge).innerText() === (status === "failed" ? "Failed" : "Pending"),
      "Reloaded step and chapter verdicts");
  }
  for (const step of chapterSteps.slice(1)) {
    await goto(step.path, current);
    await mark("passed");
  }
  check("chapter-passed", await page.locator(chapterBadge).innerText() === "Passed", "All steps passed");
  await goto("/", ".v3-home");
  check("chapter-count", await page.locator("[data-chapters-passed]").innerText() === "Chapters passed 1/15", "One complete chapter");
  await goto(chapterSteps[0]!.path, current);
  await mark("pending");
  await goto("/", ".v3-home");
  check("chapter-reopened", await page.locator("[data-chapters-passed]").innerText() === "Chapters passed 0/15", "Reopened chapter");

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
