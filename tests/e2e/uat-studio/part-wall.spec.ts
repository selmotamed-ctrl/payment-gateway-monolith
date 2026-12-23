import { expect, test, type Page } from "@playwright/test";

const CHECKOUT_PORTAL_BASE = process.env.CHECKOUT_PORTAL_BASE || "http://127.0.0.1:8083";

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

const norm = (value: string): string => value.replace(/\s+/g, " ").trim();

const pageErrors = new WeakMap<Page, string[]>();

function watchErrors(page: Page): string[] {
    const errors: string[] = [];
    page.on("pageerror", (err) => errors.push(`pageerror: ${String(err?.message ?? err).slice(0, 160)}`));
    page.on("console", (msg) => {
        if (msg.type() !== "error") return;
        const text = String(msg.text());
        if (/favicon\.ico/i.test(text)) return;
        errors.push(`console.error: ${text.slice(0, 160)}`);
    });
    pageErrors.set(page, errors);
    return errors;
}

test.beforeEach(async ({ page }) => {
    watchErrors(page);
});

test.afterEach(async ({ page }, testInfo) => {
    const errors = pageErrors.get(page) ?? [];
    expect(errors, `browser console/page errors in ${testInfo.title}`).toEqual([]);
});

async function goto(page: Page, path: string) {
    const response = await page.goto(path, { waitUntil: "domcontentloaded", timeout: 15_000 });
    await page.waitForTimeout(250);
    return response;
}

async function bodyText(page: Page): Promise<string> {
    return norm(await page.evaluate(() => document.body.innerText || ""));
}

async function heading(page: Page): Promise<string> {
    return norm(await page.locator("h1").first().innerText().catch(() => ""));
}

async function assertNoHorizontalOverflow(page: Page, label: string) {
    const dims = await page.evaluate(() => ({
        sw: document.documentElement.scrollWidth,
        iw: window.innerWidth,
    }));
    expect(dims.sw, `${label} horizontal overflow scrollWidth=${dims.sw} innerWidth=${dims.iw}`).toBeLessThanOrEqual(dims.iw + 1);
}

async function assertNoMutationControls(page: Page, label: string) {
    const items = await page.evaluate(() => {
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
                tag,
                role: (html.getAttribute("role") || "").trim(),
                type,
                text: labelText.replace(/\s+/g, " ").trim(),
                aria,
                title,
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
        expect(item.tag, `${label} has a <form> element outside Data Lab`).not.toBe("form");
        expect(["select", "textarea"], `${label} has a raw ${item.tag} control outside Data Lab`).not.toContain(item.tag);
        if (item.tag === "input") {
            if (item.type === "radio" || item.type === "checkbox") {
                expect(item.inPrediction, `${label} has an input[type=${item.type}] outside [data-prediction]`).toBe(true);
                expect(item.hasName, `${label} has an unlabeled prediction ${item.type}`).toBe(true);
                continue;
            }
            // Only the authored read-only verification card may contain a labelled text input.
            if (item.type === "text" && item.inVerifyCard && item.hasName) continue;
            throw new Error(`${label} has a non-verification/non-prediction <input type=${item.type || "text"}> control outside Data Lab`);
        }
        if (item.onclick && !exemptTerm) throw new Error(`${label} has an inline onclick handler outside Data Lab`);
        if (item.tag === "a") {
            expect(item.hasName, `${label} has an unlabeled link`).toBe(true);
            expect(/^(?:\/(?!\/)|#)/.test(item.href), `${label} has a non-internal link href='${item.href}'`).toBe(true);
            expect(BANNED_BUTTON_RE.test(labelText), `${label} has forbidden mutation link '${labelText}'`).toBe(false);
            continue;
        }
        if (item.tag === "summary") {
            expect(item.hasName, `${label} has an unlabeled summary`).toBe(true);
            expect(BANNED_BUTTON_RE.test(labelText), `${label} has forbidden mutation summary '${labelText}'`).toBe(false);
            continue;
        }
        const interactive = item.tag === "button" || ["button", "link", "tab", "radio", "checkbox"].includes(item.role);
        if (!interactive) continue;
        expect(item.hasName, `${label} has an unlabeled interactive control ${where}`).toBe(true);
        if (exemptTerm) continue;
        expect(BANNED_BUTTON_RE.test(labelText), `${label} has forbidden mutation control '${labelText}'`).toBe(false);
        expect(labelText === "Use last lookup" && !item.inVerifyCard, `${label} has Use last lookup outside [data-verify-card]`).toBe(false);
        if (labelText === "By hand" || labelText === "Data Lab (quick)") {
            const allowed = (label === "/case-a" || label === "/case-b") && (item.tag === "button" || item.role === "tab");
            expect(allowed, `${label} has preparation switch control '${labelText}' outside the two prep screens (button/tab only)`).toBe(true);
        }
        if (ALLOWED_BUTTONS.has(labelText)) continue;
        if (item.inPrediction && labelText === "Show answer") continue;
        if (SAFE_RESET_LABEL_RE.test(labelText)) continue;
        expect(MUTATION_WORD_RE.test(labelText), `${label} has mutation-like control '${labelText}'`).toBe(false);
        throw new Error(`${label} has an interactive control not in the authored safe set ${where}`);
    }
}

test("Home exact title, H1, lead and first-screen CTA/legend", async ({ page }) => {
    await goto(page, "/");
    await expect(page).toHaveTitle("The Part Wall — UAT for the payment gateway");
    expect(await heading(page)).toBe("Grow the Machine — The Part Wall");
    const text = await bodyText(page);
    expect(text).toContain("Start with three things: a shop, a payment gateway and a bank.");
    const cta = page.locator('a[href="/case-a"]').filter({ hasText: "Start here: Case A — the bank goes quiet" }).first();
    await expect(cta).toBeVisible();
    const box = await cta.boundingBox();
    expect(box && box.y + box.height).toBeLessThanOrEqual(900);
    const hbox = await page.locator("h1").first().boundingBox();
    expect(hbox && hbox.y + hbox.height).toBeLessThanOrEqual(900);
    for (const label of [
        "Solid plaque: a part that exists and does its job.",
        "Dashed outline with a red tag",
        "Brass pin: you are here.",
        "Nothing is locked. The order is reading order only.",
    ]) {
        expect(text).toContain(label);
    }
    const bar = page.locator("[data-uat-topbar]").first();
    await expect(bar).toHaveCount(1);
    const bbox = await bar.boundingBox();
    expect(bbox && bbox.height).toBeLessThanOrEqual(96);
    const position = await bar.evaluate((el) => getComputedStyle(el).position);
    expect(["sticky", "fixed"]).toContain(position);
});

test("Home shows chrome labels, six promises, 18 area links and wall visuals", async ({ page }) => {
    await goto(page, "/");
    const allText = norm(await page.evaluate(() => document.body.textContent || ""));
    for (const label of [
        "THE PART WALL", "Skip to content", "Home", "Case A", "Case B", "All areas", "Data Lab",
        "If something goes wrong", "Help", "Reset progress", "Notes and limits", "Jump to a screen",
    ]) {
        expect(allText, `missing chrome label '${label}'`).toContain(label);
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
    ]) {
        expect(text).toContain(phrase);
    }
    const hrefs = await page.evaluate(() => Array.from(document.querySelectorAll("a[href]")).map((a) => a.getAttribute("href") || ""));
    for (let i = 1; i <= 18; i += 1) {
        const path = `/areas/A${String(i).padStart(2, "0")}`;
        const count = hrefs.filter((h) => h === path).length;
        expect(count, `wall outline + strip links for ${path}`).toBeGreaterThanOrEqual(2);
    }
    await expect(page.locator("[data-wall-area]")).toHaveCount(18);
    await expect(page.locator("[data-wall-band]")).toHaveCount(1);
    expect(await page.locator("[data-brass-pin]").count()).toBeGreaterThanOrEqual(1);
});

test("Home term chips stay outside links and open a panel on click, Escape restores focus", async ({ page }) => {
    await goto(page, "/");
    expect(await page.locator("[data-term]").count()).toBeGreaterThan(0);
    const insideLinks = await page.evaluate(() => document.querySelectorAll("a [data-term], a[data-term]").length);
    expect(insideLinks).toBe(0);
    await page.locator("[data-term]").first().click();
    await page.waitForTimeout(150);
    const panel = page.locator("[data-term-panel]").first();
    await expect(panel).toBeVisible();
    expect(new URL(page.url()).pathname).toBe("/");
    await page.keyboard.press("Escape");
    await page.waitForTimeout(150);
    await expect(panel).toBeHidden();
    const focusTerm = await page.evaluate(() => (document.activeElement as HTMLElement | null)?.hasAttribute("data-term") ?? false);
    expect(focusTerm).toBe(true);
});

test("Jump to a screen menu opens and navigates", async ({ page }) => {
    await goto(page, "/");
    const menu = page.locator("[data-jump-menu]").first();
    await expect(menu).toHaveCount(1);
    const summary = menu.locator("summary").first();
    expect(norm(await summary.innerText())).toBe("Jump to a screen");
    await summary.click();
    await page.waitForTimeout(150);
    const link = menu.locator('a[href="/help"]').first();
    await expect(link).toHaveCount(1);
    await link.click();
    await page.waitForTimeout(300);
    expect(new URL(page.url()).pathname).toBe("/help");
    expect(await heading(page)).toBe("How to read this wall");
});

test("Every route direct-loads its exact H1 with no overflow and no forbidden controls", async ({ page }) => {
    test.setTimeout(180_000);
    const bad: string[] = [];
    for (const [path, expectedH1] of ROUTES) {
        await goto(page, path);
        const title = await page.title();
        if (title !== "The Part Wall — UAT for the payment gateway") {
            bad.push(`${path} title='${title}'`);
            continue;
        }
        const h1 = await heading(page);
        if (h1 !== expectedH1) {
            bad.push(`${path} h1='${h1}' expected='${expectedH1}'`);
            continue;
        }
        const text = await bodyText(page);
        if (/This address does not match a screen/i.test(text)) {
            bad.push(`${path} rendered Not found`);
            continue;
        }
        const dims = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, iw: window.innerWidth }));
        if (dims.sw > dims.iw + 1) {
            bad.push(`${path} overflow ${dims.sw}>${dims.iw}`);
            continue;
        }
        if (!path.startsWith("/data-lab")) {
            try {
                await assertNoMutationControls(page, path);
            } catch (error) {
                bad.push(String((error as Error)?.message ?? error));
            }
        }
    }
    expect(bad).toEqual([]);
});

test("Step screens keep six facts visible and Case A prediction/switch work", async ({ page }) => {
    await goto(page, "/case-a");
    const textBefore = await bodyText(page);
    expect(textBefore).not.toContain("B. A timeout is not a refusal");
    expect(await page.locator("[data-prediction]").count()).toBeGreaterThanOrEqual(1);
    expect(await page.locator("[data-verify-card]").count()).toBeGreaterThanOrEqual(1);
    expect(await page.locator("[data-verify-card] input[type=text]").count()).toBeGreaterThanOrEqual(1);
    const labelsOk = await page.evaluate(() =>
        Array.from(document.querySelectorAll("[data-verify-card] input[type=text]")).every((el) => {
            const input = el as HTMLInputElement;
            return Boolean((input.getAttribute("aria-label") || "").trim() || (input.labels && input.labels.length > 0));
        }),
    );
    expect(labelsOk).toBe(true);
    await expect(page.getByRole("button", { name: /^By hand$/ }).first()).toBeVisible();
    await page.getByRole("button", { name: /^Show answer$/ }).first().click();
    await page.waitForTimeout(150);
    const textAfter = await bodyText(page);
    expect(textAfter).toContain("B. A timeout is not a refusal");
    expect(textAfter).toContain("Prediction only; nothing is recorded as a product result.");
    const quick = page.getByRole("button", { name: /Data Lab \(quick\)/ }).first()
        .or(page.getByRole("tab", { name: /Data Lab \(quick\)/ }).first())
        .or(page.getByRole("radio", { name: /Data Lab \(quick\)/ }).first());
    await expect(quick).toBeVisible();
    await quick.click();
    await page.waitForTimeout(200);
    const quickText = await bodyText(page);
    const anchorPresent = (await page.locator('a[href="/data-lab/actions/prepare-case-a"]').count()) > 0;
    expect(quickText.includes("/data-lab/actions/prepare-case-a") || anchorPresent).toBe(true);

    await goto(page, "/case-a/3");
    const stepText = await bodyText(page);
    expect(stepText).toContain("You are here:");
    expect(stepText).toContain("Prove nobody has been charged yet");
    for (const key of ["Where", "Do", "Enter", "See", "Meaning", "If not"]) {
        expect(stepText, `fact label ${key}`).toContain(key);
    }
});

test("Case A Action 3 Check now calls the server and renders a real result status", async ({ page }) => {
    await goto(page, "/case-a/3");
    const check = page.getByRole("button", { name: /^Check now$/ }).first();
    await expect(check).toBeVisible();
    await check.click();
    await page.waitForTimeout(5000);
    const after = await bodyText(page);
    expect(after).toMatch(/Passed\.|Failed\.|Blocked\.|NOT VERIFIED\./);
    expect(after).toContain("Checked at");
    expect(after).not.toContain("Checking the real server state…");
});

test("Case B prediction, B1 Governance → AML Cases, reviewer_notes and Use last lookup disabled", async ({ page }) => {
    await goto(page, "/case-b");
    expect(await page.locator("[data-prediction]").count()).toBeGreaterThanOrEqual(1);
    await page.getByRole("button", { name: /^Show answer$/ }).first().click();
    await page.waitForTimeout(150);
    expect(await bodyText(page)).toContain("B. The lock is enforced twice");
    await goto(page, "/case-b/1");
    const text = await bodyText(page);
    expect(text).toContain("Governance → AML Cases");
    expect(text).toContain("reviewer_notes");
    expect(text).toContain("AML-00021565");
    expect(await page.locator("[data-verify-card]").count()).toBeGreaterThanOrEqual(2);
    expect(await page.locator("[data-verify-card] input[type=text]").count()).toBeGreaterThanOrEqual(2);
    const useLookup = page.getByRole("button", { name: /^Use last lookup$/ }).first();
    await expect(useLookup).toBeVisible();
    await expect(useLookup).toBeDisabled();
});

test("A13 shows six actions, corrected labels, prediction and no orphan-sweep claim", async ({ page }) => {
    await goto(page, "/areas/A13");
    const text = await bodyText(page);
    expect(text).toContain("A13 — Fireproof vault & time machine");
    expect(text).toContain("Operations → Backups");
    expect(text).toContain("Operations → Object & Asset Storage");
    expect(text).toContain("NOT VERIFIED");
    for (let i = 1; i <= 6; i += 1) expect(new RegExp(`Action\\s+${i}\\b`).test(text)).toBe(true);
    expect(/orphan[- ]sweep/i.test(text)).toBe(false);
    await page.getByRole("button", { name: /^Show answer$/ }).first().click();
    await page.waitForTimeout(150);
    expect(await bodyText(page)).toContain("B. Each execution plane gets its own key");
});

test("/states, /notes and /help render authored content", async ({ page }) => {
    await goto(page, "/states");
    const statesText = await bodyText(page);
    for (const phrase of [
        "Passed. The server read the real state and every expected fact matched.",
        "NOT VERIFIED. This cannot be checked from this seat on this test server. It is not a pass.",
        "Money-defect stop rule",
    ]) {
        expect(statesText).toContain(phrase);
    }
    await goto(page, "/notes");
    const notesText = await bodyText(page);
    for (const phrase of ["XLSX_PARSER_UNAVAILABLE", "SERVER_PDF_NOT_CONFIGURED", "REPORT_SCHEMA_NOT_CONFIRMED", "NOT VERIFIED"]) {
        expect(notesText).toContain(phrase);
    }
    await goto(page, "/help");
    expect(await heading(page)).toBe("How to read this wall");
    const helpText = await bodyText(page);
    for (const phrase of ["The wall", "Terms", "Action blocks", "Folds", "By hand and Data Lab", "Read-only verification", "Secrets"]) {
        expect(helpText).toContain(phrase);
    }
});

test("Data Lab shows its banner, exactly three actions, healthy preflight all-green line and Run gate", async ({ page }) => {
    await goto(page, "/data-lab");
    let text = await bodyText(page);
    expect(text).toContain("Preparation only — Data Lab never performs the behaviour under test.");
    const ids = await page.evaluate(() => Array.from(document.querySelectorAll("[data-action-id]")).map((e) => e.getAttribute("data-action-id") || ""));
    expect([...ids].sort()).toEqual(["find-case-b", "prepare-case-a", "reset-case-a"]);

    await goto(page, "/data-lab/actions/prepare-case-a");
    text = await bodyText(page);
    expect(text).toContain("Type PREPARE CASE A to enable Run.");
    await expect(page.getByRole("button", { name: /^Preflight$/ }).first()).toBeVisible();
    const run = page.getByRole("button", { name: /^Run$/ }).first();
    await expect(run).toBeVisible();
    await expect(run).toBeDisabled();
    await page.getByRole("button", { name: /^Preflight$/ }).first().click();
    await page.waitForTimeout(5000);
    text = await bodyText(page);
    expect(text).toContain("Preflight result");
    for (const code of ["CREDENTIALS_PRESENT", "ADMIN_LOGIN", "SANDBOX_PLANE", "FAKE_RAILS_REACHABLE", "API_CONTRACT"]) {
        expect(text).toContain(code);
    }
    expect(text).toContain("Preflight passed — ready to run.");
    expect(text).not.toContain("Preflight failed — Run is disabled");
    const html = await page.content();
    expect(html).not.toMatch(/pg_test_[A-Za-z0-9_-]{4,}|"testToken"\s*:/);

    const phraseInput = page.locator("input").filter({ hasNot: page.locator("[type=checkbox]") }).last();
    await phraseInput.fill("WRONG PHRASE");
    await page.waitForTimeout(150);
    await expect(run).toBeDisabled();
    await phraseInput.fill("PREPARE CASE A");
    await page.waitForTimeout(150);
    await expect(run).toBeEnabled();

    await goto(page, "/data-lab/actions/reset-case-a");
    expect(await bodyText(page)).toContain("Type RESET CASE A to enable Run.");
    await goto(page, "/data-lab/actions/find-case-b");
    const findText = await bodyText(page);
    expect(findText).toContain("Read-only");
    for (const code of ["CREDENTIALS_PRESENT", "AML_READ", "OPERATOR_ACCOUNT", "MERCHANT_ACCOUNT"]) {
        expect(findText).toContain(code);
    }
});

test("Data Lab failed preflight shows exact failure detail and keeps Run disabled with exact phrase (mocked)", async ({ page }) => {
    await page.route("**/api/datalab/actions/prepare-case-a/preflight", async (route) => {
        await route.fulfill({
            status: 200,
            contentType: "application/json",
            body: JSON.stringify({
                actionId: "prepare-case-a",
                ok: false,
                checkedAt: new Date().toISOString(),
                checks: [
                    {
                        code: "CREDENTIALS_PRESENT",
                        label: "Data Lab service credential is present on this server",
                        ok: false,
                        detail: "Missing server credential: UAT_DATA_LAB_PASSWORD (systemd LoadCredential uat_data_lab_password). Ask the operator to redeploy the UAT service with the credential.",
                    },
                    {
                        code: "ADMIN_LOGIN",
                        label: "Data Lab admin session signs in at the Admin edge",
                        ok: false,
                        detail: "Admin login failed for uat.datalab@pg.dev (HTTP 401 AUTH_INVALID). Check the credential value and that the Admin edge is reachable on 127.0.0.1:4101.",
                    },
                    {
                        code: "SANDBOX_PLANE",
                        label: "Sandbox core reports plane SANDBOX",
                        ok: false,
                        detail: "The admin sandbox overview did not report plane SANDBOX. Stop; do not run preparation against another plane.",
                    },
                    {
                        code: "FAKE_RAILS_REACHABLE",
                        label: "Sandbox Fake Rails control answers through the core",
                        ok: false,
                        detail: "The Sandbox overview reports fakeRails.ok=false: blocked. Check pg-fake-rails-back service.",
                    },
                    {
                        code: "API_CONTRACT",
                        label: "Reset, seed and preset endpoints are reachable (read-only probe)",
                        ok: false,
                        detail: "The Sandbox scenarios API check failed: HTTP 401 AUTH_INVALID. Check the Sandbox control endpoints and press Preflight again.",
                    },
                ],
            }),
        });
    });
    await goto(page, "/data-lab/actions/prepare-case-a");
    const preflight = page.getByRole("button", { name: /^Preflight$/ }).first();
    const run = page.getByRole("button", { name: /^Run$/ }).first();
    await preflight.click();
    await page.waitForTimeout(500);
    const failedText = await bodyText(page);
    expect(failedText).toContain("Preflight failed — Run is disabled until the failed check is fixed.");
    expect(failedText).toContain("Missing server credential: UAT_DATA_LAB_PASSWORD (systemd LoadCredential uat_data_lab_password). Ask the operator to redeploy the UAT service with the credential.");
    expect(failedText).toContain("Admin login failed for uat.datalab@pg.dev (HTTP 401 AUTH_INVALID). Check the credential value and that the Admin edge is reachable on 127.0.0.1:4101.");
    const phraseInput = page.locator("input").filter({ hasNot: page.locator("[type=checkbox]") }).last();
    await phraseInput.fill("PREPARE CASE A");
    await page.waitForTimeout(150);
    await expect(run).toBeDisabled();
});

test("/reset clears visit marks only, updates the progress line and shows the success line", async ({ page }) => {
    await goto(page, "/reset");
    const before = await bodyText(page);
    expect(/0 of 42 screens visited|Progress/.test(before)).toBe(true);
    const button = page.getByRole("button", { name: "Reset my progress" }).first();
    await expect(button).toHaveCount(1);
    await button.click();
    await page.waitForTimeout(400);
    const after = await bodyText(page);
    expect(after).toContain("Progress reset. Only visit marks were cleared.");
    expect(after).toContain("0 of 42 screens visited");
});

test("Back to top appears after scrolling, scrolls up and focuses H1", async ({ page }) => {
    await goto(page, "/help");
    await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
    await page.waitForTimeout(300);
    const top = page.locator("button, a").filter({ hasText: /^Back to top$/ }).first();
    await expect(top).toBeVisible();
    await top.click();
    await page.waitForTimeout(400);
    const y = await page.evaluate(() => window.scrollY);
    const focusTag = await page.evaluate(() => document.activeElement?.tagName ?? "");
    expect(y < 80 || focusTag === "H1").toBe(true);
});

test("Unknown route renders the authored Not found block and Back to Home link", async ({ page }) => {
    await goto(page, "/no-such-screen-here");
    await expect(page).toHaveTitle("The Part Wall — UAT for the payment gateway");
    const text = await bodyText(page);
    expect(text).toContain("Not found");
    expect(text).toContain("This address does not match a screen.");
    const back = page.locator('a[href="/"]').filter({ hasText: "Back to Home" }).first();
    await expect(back).toHaveCount(1);
    await back.click();
    await page.waitForTimeout(250);
    expect(new URL(page.url()).pathname).toBe("/");
});

test("Arabic chrome switches html to RTL with Arabic labels while English body stays LTR", async ({ page }) => {
    await goto(page, "/");
    const toggle = page.locator("[data-uat-locale-toggle]").first();
    await expect(toggle).toHaveCount(1);
    expect(norm(await toggle.innerText())).toBe("العربية");
    await toggle.click();
    await page.waitForTimeout(400);
    const { lang, dir } = await page.evaluate(() => ({
        lang: document.documentElement.lang,
        dir: document.documentElement.dir,
    }));
    expect(lang).toBe("ar");
    expect(dir).toBe("rtl");
    const text = await bodyText(page);
    for (const label of ["الرئيسية", "مختبر البيانات", "مساعدة", "إذا حدث خطأ", "ملاحظات وحدود"]) {
        expect(text, `Arabic chrome label missing: ${label}`).toContain(label);
    }
    expect(await heading(page)).toBe("Grow the Machine — The Part Wall");
    const ltrBlocks = await page.evaluate(() =>
        Array.from(document.querySelectorAll('[dir="ltr"]')).filter((el) => (el.textContent || "").includes("Grow the Machine")).length,
    );
    expect(ltrBlocks).toBeGreaterThan(0);
    await assertNoHorizontalOverflow(page, "home-ar-1440");

    await goto(page, "/reset");
    const arToggle = page.locator("[data-uat-locale-toggle]").first();
    expect(norm(await arToggle.innerText())).toBe("English");
    const resetButton = page.getByRole("button", { name: /إعادة ضبط تقدمي|Reset my progress/ }).first();
    await expect(resetButton).toHaveCount(1);
    await resetButton.click();
    await page.waitForTimeout(300);
    expect(await bodyText(page)).toContain("تمت إعادة ضبط التقدم. مسح علامات الزيارة فقط.");
    await arToggle.click();
    await page.waitForTimeout(400);
    expect(await page.evaluate(() => document.documentElement.dir)).toBe("ltr");
});

test("Mobile 390 Home first screen shows H1/CTA and All areas without overflow", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await goto(page, "/");
    await expect(page).toHaveTitle("The Part Wall — UAT for the payment gateway");
    const hbox = await page.locator("h1").first().boundingBox();
    expect(hbox && hbox.y <= 200 && hbox.y + hbox.height <= 844).toBe(true);
    const cta = page.locator('a[href="/case-a"]').filter({ hasText: "Start here: Case A" }).first();
    const box = await cta.boundingBox();
    expect(box && box.y + box.height <= 844).toBe(true);
    const bar = page.locator("[data-uat-topbar]").first();
    const bbox = await bar.boundingBox();
    expect(bbox && bbox.height <= 96).toBe(true);
    expect(await bodyText(page)).toContain("All areas");
    await assertNoHorizontalOverflow(page, "home-390");
});

test("Mobile 390 direct routes have no horizontal overflow and keep six facts", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    for (const path of ["/case-a/3", "/case-b/1", "/areas/A13", "/areas/A01", "/notes", "/help", "/data-lab/actions/prepare-case-a"]) {
        await goto(page, path);
        await assertNoHorizontalOverflow(page, `${path}-390`);
    }
    await goto(page, "/case-a/3");
    const text = await bodyText(page);
    for (const key of ["Where", "Do", "Enter", "See", "Meaning", "If not"]) {
        expect(text).toContain(key);
    }
});

test("Checkout portal /pay/status loads JSON with ?format=json and renders settled status", async ({ page }) => {
    let sawFormatJson = false;
    await page.route(/\/api\/v1\/return\//, async (route) => {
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
    const response = await page.goto(
        `${CHECKOUT_PORTAL_BASE}/pay/status?attempt_token=PA-GATE09&reference=PA-GATE09`,
        { waitUntil: "domcontentloaded", timeout: 15_000 },
    );
    expect(response && response.status()).toBe(200);
    await page.waitForFunction(() => (document.body.innerText || "").includes("Payment Complete"), null, { timeout: 8_000 }).catch(() => {});
    const text = norm(await page.evaluate(() => document.body.innerText || ""));
    expect(sawFormatJson).toBe(true);
    expect(text).toContain("Payment Complete");
    expect(text).toContain("Payment Reference");
    expect(text).toContain("PA-GATE09");
    expect(/Succeeded/i.test(text)).toBe(true);
    expect(text).toContain("You can close this page and return to the merchant.");
    expect(/Check status now/.test(text)).toBe(true);
});
