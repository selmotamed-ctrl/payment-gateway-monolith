import { join } from "node:path";
import { pathToFileURL } from "node:url";

const testsDir = process.argv[2];
const base = process.env.UAT_BASE ?? "http://127.0.0.1:5299";
const checkoutBase = process.env.CHECKOUT_PORTAL_BASE ?? process.env.UAT_CHECKOUT_PORTAL_URL ?? "http://127.0.0.1:8083";
const chrome = process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE ?? "/home/salem/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome";

if (!testsDir) {
  console.error("FAIL: usage gate-09-browser-check.ts <tests-dir>");
  process.exit(2);
}

const pw: any = await import(pathToFileURL(join(testsDir, "node_modules/playwright/index.mjs")).href);
const browser = await pw.chromium.launch({ headless: true, executablePath: chrome, args: ["--no-sandbox"] });

let failures = 0;
function report(name: string, ok: boolean, detail = "") {
  if (ok) console.log(`PASS: ${name}`);
  else {
    failures += 1;
    console.log(`FAIL: ${name}${detail ? ` — ${detail.slice(0, 280)}` : ""}`);
  }
}
async function test(name: string, fn: () => Promise<void>) {
  try {
    await fn();
    report(name, true);
  } catch (error: any) {
    report(name, false, String(error?.message ?? error));
  }
}
function assert(cond: unknown, msg: string): asserts cond {
  if (!cond) throw new Error(msg);
}
const norm = (s: string) => s.replace(/\s+/g, " ").trim();

const ROUTES: Array<[string, string]> = [
  ["/", "Grow the Machine — The Part Wall"],
  ["/case-a", "Case A — The bank goes quiet"],
  ["/case-a/1", "Action 1 · Start the payment at the checkout counter"],
  ["/case-a/2", "Action 2 · Send the code while the bank is quiet"],
  ["/case-a/3", "Action 3 · Prove nobody has been charged yet"],
  ["/case-a/4", "Action 4 · Make the bank answer normally again"],
  ["/case-a/5", "Action 5 · Make the bank approve the held payment"],
  ["/case-a/6", "Action 6 · Ask the bank for the real answer"],
  ["/case-a/7", "Action 7 · Repeat the exact same confirm request"],
  ["/case-b", "Case B — The confidential file"],
  ["/case-b/0", "Step B0 · Make the owning merchant's sign-in usable (only if its password is unknown)"],
  ["/case-b/1", "Step B1 · See the confidential file as the authorised reviewer"],
  ["/case-b/2", "Step B2 · Try to see it as the wrong-role staff member"],
  ["/case-b/3", "Step B3 · Look as the merchant it concerns"],
  ["/case-b/4", "Step B4 · Confirm the same record behind two different views"],
  ["/areas", "All areas — the wall index"],
  ["/areas/A01", "A01 — Engine block & status board"],
  ["/areas/A02", "A02 — Switchboard & recipe cards"],
  ["/areas/A03", "A03 — Front desk & ID check"],
  ["/areas/A04", "A04 — Pay counter"],
  ["/areas/A05", "A05 — Signal lamps & turnstile"],
  ["/areas/A06", "A06 — Twin books & balance beam"],
  ["/areas/A07", "A07 — Payout hatch, return chute & matching desk"],
  ["/areas/A08", "A08 — Two-key lock & ink strip"],
  ["/areas/A09", "A09 — Red confidential room & one-way mirror"],
  ["/areas/A10", "A10 — Printing press with a read-only guard"],
  ["/areas/A11", "A11 — Night watchman's alarm board"],
  ["/areas/A12", "A12 — Rehearsal stage & fault levers"],
  ["/areas/A13", "A13 — Fireproof vault & time machine"],
  ["/areas/A14", "A14 — Dials, switches & sync rail"],
  ["/areas/A15", "A15 — Badge rack, locks & sealed envelopes"],
  ["/areas/A16", "A16 — Post office"],
  ["/areas/A17", "A17 — Four windows"],
  ["/areas/A18", "A18 — Tool shelf: manual shelf & training room"],
  ["/data-lab", "Data Lab — preparation only"],
  ["/data-lab/actions/prepare-case-a", "Prepare timeout-on-confirm Sandbox payment"],
  ["/data-lab/actions/reset-case-a", "Reset Case A preparation"],
  ["/data-lab/actions/find-case-b", "Find one confidential AML case"],
  ["/states", "If something goes wrong"],
  ["/help", "How to read this wall"],
  ["/reset", "Reset progress"],
  ["/notes", "Notes and limits"],
];

const errors: string[] = [];
async function makePage(context: any, label: string) {
  const page = await context.newPage();
  page.on("pageerror", (err: any) => errors.push(`${label}: pageerror: ${String(err?.message ?? err).slice(0, 140)}`));
  page.on("console", (msg: any) => {
    if (msg.type() === "error") {
      const text = String(msg.text());
      if (/favicon\.ico/i.test(text)) return;
      errors.push(`${label}: console.error: ${text.slice(0, 140)}`);
    }
  });
  page.setDefaultTimeout(6000);
  return page;
}
async function goto(page: any, path: string) {
  const resp = await page.goto(base + path, { waitUntil: "domcontentloaded", timeout: 10000 });
  await page.waitForTimeout(250);
  return resp;
}
async function bodyText(page: any) {
  return norm(await page.evaluate(() => document.body.innerText || ""));
}
async function heading(page: any) {
  return norm(await page.locator("h1").first().innerText().catch(() => ""));
}
async function assertNoHorizontalOverflow(page: any, label: string) {
  const dims = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, iw: window.innerWidth }));
  assert(dims.sw <= dims.iw + 1, `${label} horizontal overflow scrollWidth=${dims.sw} innerWidth=${dims.iw}`);
}
const ALLOWED_BUTTONS = new Set([
  "Skip to content", "Back to top", "Home", "Case A", "Case B", "All areas", "Data Lab",
  "If something goes wrong", "Help", "Notes and limits", "Reset progress", "Reset my progress",
  "إعادة ضبط تقدمي", "إعادة ضبط", "Jump to a screen", "Next", "Back", "Copy", "Copied", "Close",
  "إغلاق", "Show answer", "Check now", "Checking…", "العربية", "English", "Open", "Copy link",
  "Close panel", "By hand", "Data Lab (quick)", "Use last lookup",
  "A01", "A02", "A03", "A04", "A05", "A06", "A07", "A08", "A09", "A10", "A11",
  "A12", "A13", "A14", "A15", "A16", "A17", "A18",
]);
const BANNED_BUTTON_RE = /^(pay now|pay|confirm|approve|reject|replay|submit|sign in|login|log in|seed|seed demo workspace|run|run preflight|preflight|delete|remove|freeze|unfreeze|cancel|create|save|retry|resend|resend code|verify & pay|proceed|reset|reset sandbox|reset my sandbox data|reject payment)$/i;
const MUTATION_WORD_RE = /\b(pay|confirm|approve|reject|replay|submit|seed|delete|freeze|unfreeze|cancel|create|save|reset)\b/i;
const SAFE_RESET_LABEL_RE = /^(reset progress|reset my progress|reset case a preparation|back to home|open reset|إعادة ضبط تقدمي|إعادة ضبط)$/i;

// Best-effort UI hygiene scan: this is a DOM smoke guard against accidental mutation controls
// on tutorial screens, NOT a security boundary (there are no product mutation endpoints in the
// UAT server outside Data Lab; server-side authorities/auth are the real boundary).
async function assertNoMutationControls(page: any, label: string) {
  const items: Array<{
    tag: string; role: string; type: string; text: string; aria: string; title: string; href: string;
    inTerm: boolean; inTermPanel: boolean; inPrediction: boolean; inJump: boolean; inDetails: boolean;
    inVerifyCard: boolean; onclick: boolean; hasName: boolean;
  }> = await page.evaluate(() => {
    const selector = 'a[href], button, input, select, textarea, form, summary, [role="button"], [role="link"], [role="tab"], [role="radio"], [role="checkbox"], [onclick]';
    const out: any[] = [];
    for (const el of Array.from(document.querySelectorAll(selector))) {
      const html = el as HTMLElement;
      if (html.hasAttribute("hidden") || html.getAttribute("aria-hidden") === "true") continue;
      const tag = html.tagName.toLowerCase();
      const type = ((html as HTMLInputElement).type || "").toLowerCase();
      if (tag === "input" && type === "hidden") continue;
      const aria = (html.getAttribute("aria-label") || "").trim();
      const title = (html.getAttribute("title") || "").trim();
      let labelText = aria || title;
      if (!labelText) {
        if (tag === "input" && ["submit", "button", "reset"].includes(type)) labelText = ((html as HTMLInputElement).value || "").trim();
        else if (tag === "input" && (html as HTMLInputElement).labels?.length) labelText = Array.from((html as HTMLInputElement).labels!).map((l) => l.textContent || "").join(" ").trim();
        else labelText = (html.innerText || html.textContent || "").trim();
      }
      out.push({
        tag, role: (html.getAttribute("role") || "").trim(), type,
        text: labelText.replace(/\s+/g, " ").trim(),
        aria, title,
        href: tag === "a" ? (html.getAttribute("href") || "") : "",
        inTerm: Boolean(html.closest("[data-term]")),
        inTermPanel: Boolean(html.closest("[data-term-panel]")),
        inPrediction: Boolean(html.closest("[data-prediction]")),
        inJump: Boolean(html.closest("[data-jump-menu]")),
        inDetails: Boolean(html.closest("details")),
        inVerifyCard: Boolean(html.closest("[data-verify-card]")),
        onclick: html.hasAttribute("onclick"),
        hasName: labelText.length > 0,
      });
    }
    return out;
  });
  for (const item of items) {
    const labelText = norm(item.text);
    const where = `${label} <${item.tag}${item.role ? ` role=${item.role}` : ""}${item.type ? ` type=${item.type}` : ""}> '${labelText.slice(0, 80)}'`;
    const exemptTerm = item.inTerm || item.inTermPanel;
    if (item.tag === "form") throw new Error(`${label} has a <form> element outside Data Lab`);
    if (item.tag === "select" || item.tag === "textarea") throw new Error(`${label} has a raw ${item.tag} control outside Data Lab`);
    if (item.tag === "input") {
      if (item.type === "radio" || item.type === "checkbox") {
        if (!item.inPrediction) throw new Error(`${label} has an input[type=${item.type}] outside [data-prediction]`);
        if (!item.hasName) throw new Error(`${label} has an unlabeled prediction ${item.type}`);
        continue;
      }
      // Only the authored read-only verification card may contain a labelled text input.
      if (item.type === "text" && item.inVerifyCard && item.hasName) continue;
      throw new Error(`${label} has a non-verification/non-prediction <input type=${item.type || "text"}> control outside Data Lab`);
    }
    if (item.onclick && !exemptTerm) throw new Error(`${label} has an inline onclick handler outside Data Lab`);
    if (item.tag === "a") {
      if (!item.hasName) throw new Error(`${label} has an unlabeled link`);
      if (!/^(?:\/(?!\/)|#)/.test(item.href)) throw new Error(`${label} has a non-internal link href='${item.href}'`);
      if (BANNED_BUTTON_RE.test(labelText)) throw new Error(`${label} has forbidden mutation link '${labelText}'`);
      continue;
    }
    if (item.tag === "summary") {
      if (!item.hasName) throw new Error(`${label} has an unlabeled summary`);
      if (BANNED_BUTTON_RE.test(labelText)) throw new Error(`${label} has forbidden mutation summary '${labelText}'`);
      continue;
    }
    const interactive = item.tag === "button" || ["button", "link", "tab", "radio", "checkbox"].includes(item.role);
    if (!interactive) continue;
    if (!item.hasName) throw new Error(`${label} has an unlabeled interactive control ${where}`);
    if (exemptTerm) continue;
    if (BANNED_BUTTON_RE.test(labelText)) throw new Error(`${label} has forbidden mutation control '${labelText}'`);
    if (labelText === "Use last lookup" && !item.inVerifyCard) throw new Error(`${label} has Use last lookup outside [data-verify-card]`);
    if (labelText === "By hand" || labelText === "Data Lab (quick)") {
      if (!(label === "/case-a" || label === "/case-b") || !(item.tag === "button" || item.role === "tab")) {
        throw new Error(`${label} has preparation switch control '${labelText}' outside the two prep screens (button/tab only)`);
      }
    }
    if (ALLOWED_BUTTONS.has(labelText)) continue;
    if (item.inPrediction && labelText === "Show answer") continue;
    if (SAFE_RESET_LABEL_RE.test(labelText)) continue;
    if (MUTATION_WORD_RE.test(labelText)) throw new Error(`${label} has mutation-like control '${labelText}'`);
    throw new Error(`${label} has an interactive control not in the authored safe set ${where}`);
  }
}

const desktop = await browser.newContext({ viewport: { width: 1440, height: 900 } });
const page = await makePage(desktop, "desktop");

await test("Home exact title, H1, lead and first-screen CTA/legend", async () => {
  await goto(page, "/");
  const title = await page.title();
  assert(title === "The Part Wall — UAT for the payment gateway", `title='${title}'`);
  assert((await heading(page)) === "Grow the Machine — The Part Wall", `h1='${await heading(page)}'`);
  const text = await bodyText(page);
  assert(text.includes("Start with three things: a shop, a payment gateway and a bank."), "lead sentence missing");
  const cta = page.locator('a[href="/case-a"]').filter({ hasText: "Start here: Case A — the bank goes quiet" });
  assert((await cta.count()) >= 1, "CTA link missing");
  const box = await cta.first().boundingBox();
  assert(box && box.y + box.height <= 900, `CTA below fold box=${JSON.stringify(box)}`);
  const hbox = await page.locator("h1").first().boundingBox();
  assert(hbox && hbox.y + hbox.height <= 900, "H1 below fold");
  for (const label of ["Solid plaque: a part that exists and does its job.", "Dashed outline with a red tag", "Brass pin: you are here.", "Nothing is locked. The order is reading order only."]) {
    assert(text.includes(label), `legend missing '${label}'`);
  }
  const bar = page.locator("[data-uat-topbar]").first();
  assert((await bar.count()) === 1, "missing [data-uat-topbar]");
  const bbox = await bar.boundingBox();
  const pos = await bar.evaluate((el: HTMLElement) => getComputedStyle(el).position);
  assert(bbox && bbox.height <= 96, `topbar height=${bbox?.height}`);
  assert(pos === "sticky" || pos === "fixed", `topbar position=${pos}`);
});

await test("Home shows all nav/footer chrome labels, 6 promises, 18 area links and wall visuals", async () => {
  await goto(page, "/");
  const allText = norm(await page.evaluate(() => document.body.textContent || ""));
  for (const label of ["THE PART WALL", "Skip to content", "Home", "Case A", "Case B", "All areas", "Data Lab", "If something goes wrong", "Help", "Reset progress", "Notes and limits", "Jump to a screen"]) {
    assert(allText.includes(label), `missing chrome label '${label}'`);
  }
  const text = await bodyText(page);
  for (const phrase of [
    "Never charge a buyer twice for the same request.",
    "Never say",
    "when we do not know.",
    "Every dinar in the books equals every dinar out.",
    "A secret stays with the people allowed to see it.",
    "A dangerous change needs two different people, and leaves a mark forever.",
    "Nothing important is lost, forgotten or left lying at 3 a.m.",
  ]) assert(text.includes(phrase), `missing promise text '${phrase}'`);
  const hrefs: string[] = await page.evaluate(() => Array.from(document.querySelectorAll("a[href]")).map((a) => a.getAttribute("href") || ""));
  for (let i = 1; i <= 18; i++) {
    const path = `/areas/A${String(i).padStart(2, "0")}`;
    const count = hrefs.filter((h) => h === path).length;
    assert(count >= 2, `expected wall outline + strip link for ${path}, found ${count}`);
  }
  const cards = await page.locator("[data-wall-area]").count();
  assert(cards === 18, `expected 18 [data-wall-area] cards, got ${cards}`);
  assert((await page.locator("[data-wall-band]").count()) === 1, "missing [data-wall-band]");
  assert((await page.locator("[data-brass-pin]").count()) >= 1, "missing [data-brass-pin]");
});

await test("Home terms render outside links and open a panel, Escape closes and restores focus", async () => {
  await goto(page, "/");
  const termCount = await page.locator("[data-term]").count();
  assert(termCount > 0, "no [data-term] chips rendered");
  const insideLinks = await page.evaluate(() => document.querySelectorAll("a [data-term], a[data-term]").length);
  assert(insideLinks === 0, `${insideLinks} term chips are inside links`);
  const chip = page.locator("[data-term]").first();
  await chip.click();
  await page.waitForTimeout(150);
  const panel = page.locator("[data-term-panel]").first();
  assert((await panel.count()) === 1 && (await panel.isVisible()), "term panel did not open");
  assert(new URL(page.url()).pathname === "/", `term click navigated to ${page.url()}`);
  await page.keyboard.press("Escape");
  await page.waitForTimeout(150);
  assert(!(await panel.isVisible().catch(() => false)), "Escape did not close term panel");
  const focusTerm = await page.evaluate(() => (document.activeElement as HTMLElement | null)?.hasAttribute("data-term") ?? false);
  assert(focusTerm, "focus did not return to the term chip after Escape");
});

await test("Jump to a screen menu opens and navigates", async () => {
  await goto(page, "/");
  const menu = page.locator("[data-jump-menu]").first();
  assert((await menu.count()) === 1, "missing [data-jump-menu]");
  const summary = menu.locator("summary").first();
  assert((await norm(await summary.innerText())) === "Jump to a screen", "jump menu summary text wrong");
  await summary.click();
  await page.waitForTimeout(150);
  const link = menu.locator('a[href="/help"]').first();
  assert((await link.count()) === 1, "jump menu missing /help link");
  await link.click();
  await page.waitForTimeout(300);
  assert(new URL(page.url()).pathname === "/help", `jump menu navigation went to ${page.url()}`);
  assert((await heading(page)) === "How to read this wall", "jump navigation did not render /help");
});

await test("Every route renders exact H1, no overflow, no mutation controls outside Data Lab", async () => {
  const bad: string[] = [];
  for (const [path, expectedH1] of ROUTES) {
    await goto(page, path);
    const title = await page.title().catch(() => "");
    if (title !== "The Part Wall — UAT for the payment gateway") { bad.push(`${path} title=${title}`); continue; }
    const h1 = await heading(page);
    if (h1 !== expectedH1) { bad.push(`${path} h1='${h1}' expected='${expectedH1}'`); continue; }
    const text = await bodyText(page);
    if (/This address does not match a screen/i.test(text)) { bad.push(`${path} rendered Not found`); continue; }
    const dims = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, iw: window.innerWidth }));
    if (dims.sw > dims.iw + 1) { bad.push(`${path} overflow ${dims.sw}>${dims.iw}`); continue; }
    if (!path.startsWith("/data-lab")) {
      try { await assertNoMutationControls(page, path); } catch (e: any) { bad.push(String(e.message)); continue; }
    }
  }
  assert(bad.length === 0, bad.slice(0, 5).join(" | "));
});

await test("Case A prediction Show answer reveals exact answer; switch shows Data Lab action", async () => {
  await goto(page, "/case-a");
  const textBefore = await bodyText(page);
  assert(!textBefore.includes("B. A timeout is not a refusal"), "prediction answer visible before Show answer");
  assert((await page.locator("[data-prediction]").count()) >= 1, "missing prediction block");
  assert((await page.locator("[data-verify-card]").count()) >= 1, "missing [data-verify-card] on /case-a");
  assert((await page.locator("[data-verify-card] input[type=text]").count()) >= 1, "missing labelled verification text input on /case-a");
  const verifyInputsLabelled = await page.evaluate(() => Array.from(document.querySelectorAll("[data-verify-card] input[type=text]")).every((el) => {
    const input = el as HTMLInputElement;
    return Boolean((input.getAttribute("aria-label") || "").trim() || (input.labels && input.labels.length > 0));
  }));
  assert(verifyInputsLabelled, "verification input lacks a label/aria-label");
  assert((await page.getByRole("button", { name: /^By hand$/ }).count()) >= 1, "By hand switch button missing");
  const show = page.getByRole("button", { name: /^Show answer$/ }).first();
  assert((await show.count()) === 1, "Show answer button missing");
  await show.click();
  await page.waitForTimeout(150);
  const textAfter = await bodyText(page);
  assert(textAfter.includes("B. A timeout is not a refusal"), "prediction answer not revealed");
  assert(textAfter.includes("Prediction only; nothing is recorded as a product result."), "prediction note missing");
  const quick = page.getByRole("button", { name: /Data Lab \(quick\)/ }).first()
    .or(page.getByRole("tab", { name: /Data Lab \(quick\)/ }).first())
    .or(page.getByRole("radio", { name: /Data Lab \(quick\)/ }).first());
  assert((await quick.count()) >= 1, "Data Lab (quick) switch missing");
  await quick.click();
  await page.waitForTimeout(200);
  const textQuick = await bodyText(page);
  assert(textQuick.includes("/data-lab/actions/prepare-case-a") || (await page.locator('a[href="/data-lab/actions/prepare-case-a"]').count()) > 0, "Data Lab quick tab does not reference prepare-case-a");
});

await test("Case B prediction and B1 Governance → AML Cases and reviewer_notes", async () => {
  await goto(page, "/case-b");
  assert((await page.locator("[data-prediction]").count()) >= 1, "missing Case B prediction block");
  const show = page.getByRole("button", { name: /^Show answer$/ }).first();
  assert((await show.count()) === 1, "Case B Show answer missing");
  await show.click();
  await page.waitForTimeout(150);
  assert((await bodyText(page)).includes("B. The lock is enforced twice"), "Case B prediction answer missing");
  await goto(page, "/case-b/1");
  const text = await bodyText(page);
  assert(text.includes("Governance → AML Cases"), "menu path wording missing");
  assert(text.includes("reviewer_notes"), "reviewer_notes wording missing");
  assert(text.includes("AML-00021565"), "case reference missing");
  assert((await page.locator("[data-verify-card]").count()) >= 2, "Case B B1 verify cards missing");
  assert((await page.locator("[data-verify-card] input[type=text]").count()) >= 2, "Case B B1 labelled caseId inputs missing");
  const useLookup = page.getByRole("button", { name: /^Use last lookup$/ }).first();
  assert((await useLookup.count()) >= 1, "Use last lookup safe control missing");
  assert(await useLookup.isDisabled(), "Use last lookup should be disabled before a lookup exists in memory");
});

await test("Case A Action 3 Check now calls the server and renders a real result status", async () => {
  await goto(page, "/case-a/3");
  const text = await bodyText(page);
  assert(text.includes("You are here:"), "wall caption missing");
  assert(text.includes("Prove nobody has been charged yet"), "Action 3 heading missing");
  for (const k of ["Where", "Do", "Enter", "See", "Meaning", "If not"]) assert(text.includes(k), `fact label ${k} missing`);
  const check = page.getByRole("button", { name: /^Check now$/ }).first();
  assert((await check.count()) === 1, "Check now button missing");
  await check.click();
  await page.waitForTimeout(5000);
  const after = await bodyText(page);
  assert(/Passed\.|Failed\.|Blocked\.|NOT VERIFIED\./.test(after), "verifier result status block not rendered after Check now");
  assert(after.includes("Checked at"), "Checked at line missing after Check now");
  assert(!after.includes("Checking the real server state…"), "verifier remained stuck in loading");
});

await test("/areas/A13 shows six actions, corrected labels, prediction and no orphan-sweep claim", async () => {
  await goto(page, "/areas/A13");
  const text = await bodyText(page);
  assert(text.includes("A13 — Fireproof vault & time machine"), "A13 H1 missing");
  assert(text.includes("Operations → Backups"), "Operations → Backups missing");
  assert(text.includes("Operations → Object & Asset Storage"), "Operations → Object & Asset Storage missing");
  assert(text.includes("NOT VERIFIED"), "NOT VERIFIED wording missing");
  for (let i = 1; i <= 6; i++) assert(new RegExp(`Action\\s+${i}\\b`).test(text), `Action ${i} heading missing`);
  assert(!/orphan[- ]sweep/i.test(text), "orphan-sweep claim present");
  const show = page.getByRole("button", { name: /^Show answer$/ }).first();
  assert((await show.count()) === 1, "A13 Show answer missing");
  await show.click();
  await page.waitForTimeout(150);
  assert((await bodyText(page)).includes("B. Each execution plane gets its own key"), "A13 prediction answer missing");
});

await test("/states, /notes and /help render authored content", async () => {
  await goto(page, "/states");
  let text = await bodyText(page);
  for (const phrase of ["Passed. The server read the real state and every expected fact matched.", "NOT VERIFIED. This cannot be checked from this seat on this test server. It is not a pass.", "Money-defect stop rule"]) {
    assert(text.includes(phrase), `missing states text '${phrase.slice(0, 40)}'`);
  }
  await goto(page, "/notes");
  text = await bodyText(page);
  for (const phrase of ["XLSX_PARSER_UNAVAILABLE", "SERVER_PDF_NOT_CONFIGURED", "REPORT_SCHEMA_NOT_CONFIRMED", "NOT VERIFIED"]) {
    assert(text.includes(phrase), `missing limit ${phrase}`);
  }
  await goto(page, "/help");
  assert((await heading(page)) === "How to read this wall", `h1='${await heading(page)}'`);
  text = await bodyText(page);
  for (const phrase of ["The wall", "Terms", "Action blocks", "Folds", "By hand and Data Lab", "Read-only verification", "Secrets"]) {
    assert(text.includes(phrase), `missing help section ${phrase}`);
  }
});

await test("/data-lab lists exactly three actions; prepare page preflight passes live and phrase gate enables Run", async () => {
  await goto(page, "/data-lab");
  let text = await bodyText(page);
  assert(text.includes("Preparation only — Data Lab never performs the behaviour under test."), "Data Lab banner missing");
  const ids: string[] = await page.evaluate(() => Array.from(document.querySelectorAll("[data-action-id]")).map((e) => e.getAttribute("data-action-id") || ""));
  assert(JSON.stringify([...ids].sort()) === JSON.stringify(["find-case-b", "prepare-case-a", "reset-case-a"]), `action cards=${JSON.stringify(ids)}`);
  await goto(page, "/data-lab/actions/prepare-case-a");
  text = await bodyText(page);
  assert(text.includes("Type PREPARE CASE A to enable Run."), "confirmation hint missing");
  const preflight = page.getByRole("button", { name: /^Preflight$/ }).first();
  assert((await preflight.count()) === 1, "Preflight button missing");
  const run = page.getByRole("button", { name: /^Run$/ }).first();
  assert((await run.count()) === 1, "Run button missing");
  assert(await run.isDisabled(), "Run should be disabled before preflight + phrase");
  await preflight.click();
  await page.waitForTimeout(5000);
  text = await bodyText(page);
  assert(text.includes("Preflight result"), "Preflight result card missing after click");
  for (const code of ["CREDENTIALS_PRESENT", "ADMIN_LOGIN", "SANDBOX_PLANE", "FAKE_RAILS_REACHABLE", "API_CONTRACT"]) {
    assert(text.includes(code), `preflight check row missing ${code}`);
  }
  assert(text.includes("Preflight passed — ready to run."), "healthy deployment preflight was not all green");
  assert(!text.includes("Preflight failed — Run is disabled"), "healthy deployment preflight showed failure line");
  const html = await page.content();
  assert(!/pg_test_[A-Za-z0-9_-]{4,}|"testToken"\s*:/.test(html), "page contains a secret/test token");
  const phraseInput = page.locator("input").filter({ hasNot: page.locator("[type=checkbox]") }).last();
  await phraseInput.fill("WRONG PHRASE");
  await page.waitForTimeout(150);
  assert(await run.isDisabled(), "Run enabled with wrong phrase");
  await phraseInput.fill("PREPARE CASE A");
  await page.waitForTimeout(150);
  assert(!(await run.isDisabled()), "Run did not become enabled after passing live preflight and exact phrase");
  await goto(page, "/data-lab/actions/reset-case-a");
  assert((await bodyText(page)).includes("Type RESET CASE A to enable Run."), "reset phrase hint missing");
  await goto(page, "/data-lab/actions/find-case-b");
  const findText = await bodyText(page);
  assert(findText.includes("Read-only"), "find-case-b read-only badge missing");
  for (const code of ["CREDENTIALS_PRESENT", "AML_READ", "OPERATOR_ACCOUNT", "MERCHANT_ACCOUNT"]) {
    assert(findText.includes(code), `find-case-b preflight row missing ${code}`);
  }
});

await test("Data Lab failed preflight shows failure and keeps Run disabled even with exact phrase (mocked negative)", async () => {
  const negCtx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const negPage = await makePage(negCtx, "data-lab-negative");
  await negPage.route("**/api/datalab/actions/prepare-case-a/preflight", async (route: any) => {
    await route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        actionId: "prepare-case-a",
        ok: false,
        checkedAt: new Date().toISOString(),
        checks: [
          { code: "CREDENTIALS_PRESENT", label: "Data Lab service credential is present on this server", ok: false, detail: "Missing server credential: UAT_DATA_LAB_PASSWORD (systemd LoadCredential uat_data_lab_password). Ask the operator to redeploy the UAT service with the credential." },
          { code: "ADMIN_LOGIN", label: "Data Lab admin session signs in at the Admin edge", ok: false, detail: "Admin login failed for uat.datalab@pg.dev (HTTP 401 AUTH_INVALID). Check the credential value and that the Admin edge is reachable on 127.0.0.1:4101." },
          { code: "SANDBOX_PLANE", label: "Sandbox core reports plane SANDBOX", ok: false, detail: "The admin sandbox overview did not report plane SANDBOX. Stop; do not run preparation against another plane." },
          { code: "FAKE_RAILS_REACHABLE", label: "Sandbox Fake Rails control answers through the core", ok: false, detail: "The Sandbox overview reports fakeRails.ok=false: blocked. Check pg-fake-rails-back service." },
          { code: "API_CONTRACT", label: "Reset, seed and preset endpoints are reachable (read-only probe)", ok: false, detail: "The Sandbox scenarios API check failed: HTTP 401 AUTH_INVALID. Check the Sandbox control endpoints and press Preflight again." },
        ],
      }),
    });
  });
  try {
    await goto(negPage, "/data-lab/actions/prepare-case-a");
    const preflight = negPage.getByRole("button", { name: /^Preflight$/ }).first();
    const run = negPage.getByRole("button", { name: /^Run$/ }).first();
    await preflight.click();
    await negPage.waitForTimeout(500);
    const failedText = await bodyText(negPage);
    assert(failedText.includes("Preflight failed — Run is disabled until the failed check is fixed."), "failed preflight red line missing");
    assert(failedText.includes("Missing server credential: UAT_DATA_LAB_PASSWORD (systemd LoadCredential uat_data_lab_password). Ask the operator to redeploy the UAT service with the credential."), "failed preflight exact missing-credential detail missing");
    assert(failedText.includes("Admin login failed for uat.datalab@pg.dev (HTTP 401 AUTH_INVALID). Check the credential value and that the Admin edge is reachable on 127.0.0.1:4101."), "failed preflight exact admin-login detail missing");
    const phraseInput = negPage.locator("input").filter({ hasNot: negPage.locator("[type=checkbox]") }).last();
    await phraseInput.fill("PREPARE CASE A");
    await negPage.waitForTimeout(150);
    assert(await run.isDisabled(), "Run enabled after failed preflight with exact phrase");
  } finally {
    await negCtx.close();
  }
});

await test("/reset clears visit marks only, updates progress line and shows success line", async () => {
  await goto(page, "/reset");
  const before = await bodyText(page);
  assert(/0 of 42 screens visited|Progress/.test(before), "progress line missing");
  const btn = page.getByRole("button", { name: "Reset my progress" });
  assert((await btn.count()) === 1, "Reset my progress button missing");
  await btn.click();
  await page.waitForTimeout(400);
  const after = await bodyText(page);
  assert(after.includes("Progress reset. Only visit marks were cleared."), "success line missing after reset");
  assert(after.includes("0 of 42 screens visited"), "progress count did not reset to 0 of 42");
});

await test("Back to top appears after scroll, scrolls up and focuses H1", async () => {
  await goto(page, "/help");
  await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
  await page.waitForTimeout(300);
  const top = page.locator("button, a").filter({ hasText: /^Back to top$/ }).first();
  assert((await top.count()) === 1 && (await top.isVisible()), "Back to top control not visible after scroll");
  await top.click();
  await page.waitForTimeout(400);
  const y = await page.evaluate(() => window.scrollY);
  const focusTag = await page.evaluate(() => document.activeElement?.tagName ?? "");
  assert(y < 80 || focusTag === "H1", `after Back to top scrollY=${y} focus=${focusTag}`);
});

await test("Unknown route renders authored Not found and Back to Home link", async () => {
  await goto(page, "/no-such-screen-here");
  const title = await page.title();
  assert(title === "The Part Wall — UAT for the payment gateway", `unknown route title='${title}'`);
  const text = await bodyText(page);
  assert(text.includes("Not found"), "Not found heading missing");
  assert(text.includes("This address does not match a screen."), "Not found body missing");
  const back = page.locator('a[href="/"]').filter({ hasText: "Back to Home" }).first();
  assert((await back.count()) === 1, "Back to Home link missing");
  await back.click();
  await page.waitForTimeout(250);
  assert(new URL(page.url()).pathname === "/", "Back to Home did not navigate home");
});

await test("Arabic chrome switches html to rtl, Arabic labels, English body LTR, reset line, then back", async () => {
  await goto(page, "/");
  const toggle = page.locator("[data-uat-locale-toggle]").first();
  assert((await toggle.count()) === 1, "language button missing [data-uat-locale-toggle]");
  assert((await norm(await toggle.innerText())) === "العربية", "EN language button should show العربية");
  await toggle.click();
  await page.waitForTimeout(400);
  await page.waitForLoadState("domcontentloaded").catch(() => {});
  const lang = await page.evaluate(() => document.documentElement.lang);
  const dir = await page.evaluate(() => document.documentElement.dir);
  assert(lang === "ar" && dir === "rtl", `after toggle lang=${lang} dir=${dir}`);
  const text = await bodyText(page);
  for (const ar of ["الرئيسية", "مختبر البيانات", "مساعدة", "إذا حدث خطأ", "ملاحظات وحدود"]) {
    assert(text.includes(ar), `Arabic chrome label missing: ${ar}`);
  }
  assert((await heading(page)) === "Grow the Machine — The Part Wall", "English H1 body changed in Arabic mode");
  const ltrBlocks = await page.evaluate(() => Array.from(document.querySelectorAll('[dir="ltr"]')).filter((e) => (e.textContent || "").includes("Grow the Machine")).length);
  assert(ltrBlocks > 0, "body content block not dir=ltr in Arabic mode");
  await assertNoHorizontalOverflow(page, "home-ar-1440");
  await goto(page, "/reset");
  const arToggle = page.locator("[data-uat-locale-toggle]").first();
  assert((await norm(await arToggle.innerText())) === "English", "AR language button should show English");
  const resetBtn = page.getByRole("button", { name: /إعادة ضبط تقدمي|Reset my progress/ }).first();
  assert((await resetBtn.count()) === 1, "reset button missing in Arabic");
  await resetBtn.click();
  await page.waitForTimeout(300);
  assert((await bodyText(page)).includes("تمت إعادة ضبط التقدم. مسح علامات الزيارة فقط."), "Arabic reset success line missing");
  await arToggle.click();
  await page.waitForTimeout(400);
  await page.waitForLoadState("domcontentloaded").catch(() => {});
  assert((await page.evaluate(() => document.documentElement.dir)) === "ltr", "did not switch back to ltr");
});

await test("Checkout portal /pay/status loads JSON with ?format=json and renders the settled status page", async () => {
  const statusCtx = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  const statusPage = await makePage(statusCtx, "checkout-status");
  let sawFormatJson = false;
  await statusPage.route(/\/api\/v1\/return\//, async (route: any) => {
    const url = String(route.request().url());
    if (/[?&]format=json(?:&|$)/i.test(url)) {
      sawFormatJson = true;
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify({ data: { attemptId: "gate09-attempt", reference: "PA-GATE09", status: "SUCCEEDED" } }),
      });
    } else {
      await route.abort();
    }
  });
  try {
    const resp = await statusPage.goto(`${checkoutBase}/pay/status?attempt_token=PA-GATE09&reference=PA-GATE09`, { waitUntil: "domcontentloaded", timeout: 10000 });
    assert(resp && resp.status() === 200, `checkout /pay/status HTTP ${resp?.status()}`);
    await statusPage.waitForFunction(() => (document.body.innerText || "").includes("Payment Complete"), null, { timeout: 7000 }).catch(() => {});
    const text = norm(await statusPage.evaluate(() => document.body.innerText || ""));
    assert(sawFormatJson, "status page did not request the return endpoint with ?format=json");
    assert(text.includes("Payment Complete"), "status page missing Payment Complete");
    assert(text.includes("Payment Reference"), "status page missing Payment Reference");
    assert(text.includes("PA-GATE09"), "status page missing the reference value");
    assert(/Succeeded/i.test(text), "status page missing the Succeeded status badge");
    assert(text.includes("You can close this page and return to the merchant."), "status page missing the close line");
    assert(/Check status now/.test(text), "status page missing Check status now");
  } finally {
    await statusCtx.close();
  }
});

const mobile = await browser.newContext({ viewport: { width: 390, height: 844 } });
const mpage = await makePage(mobile, "mobile");
await test("Mobile 390 Home: H1+CTA first screen, topbar <=96, no overflow, All areas control", async () => {
  await goto(mpage, "/");
  assert((await mpage.title()) === "The Part Wall — UAT for the payment gateway", `title='${await mpage.title()}'`);
  const hbox = await mpage.locator("h1").first().boundingBox();
  assert(hbox && hbox.y <= 200 && hbox.y + hbox.height <= 844, `H1 outside mobile first screen y=${hbox?.y}`);
  const cta2 = mpage.locator('a[href="/case-a"]').filter({ hasText: "Start here: Case A" }).first();
  const box = await cta2.boundingBox();
  assert(box && box.y + box.height <= 844, `CTA below mobile fold y=${box?.y}`);
  const bar = mpage.locator("[data-uat-topbar]").first();
  const bbox = await bar.boundingBox();
  assert(bbox && bbox.height <= 96, `mobile topbar height=${bbox?.height}`);
  const text = await bodyText(mpage);
  assert(text.includes("All areas"), "mobile All areas disclosure missing");
  await assertNoHorizontalOverflow(mpage, "home-390");
});
await test("Mobile 390 direct routes have no horizontal overflow and keep six facts", async () => {
  for (const path of ["/case-a/3", "/case-b/1", "/areas/A13", "/areas/A01", "/notes", "/help", "/data-lab/actions/prepare-case-a"]) {
    await goto(mpage, path);
    await assertNoHorizontalOverflow(mpage, `${path}-390`);
  }
  await goto(mpage, "/case-a/3");
  const text = await bodyText(mpage);
  for (const k of ["Where", "Do", "Enter", "See", "Meaning", "If not"]) assert(text.includes(k), `mobile fact label ${k} missing`);
});

report("no browser console/page errors", errors.length === 0, errors.slice(0, 5).join(" | "));

await browser.close();
if (failures > 0) {
  console.log(`BROWSER CHECK FAILED (${failures} failures)`);
  process.exit(1);
}
console.log("BROWSER CHECK PASSED");
