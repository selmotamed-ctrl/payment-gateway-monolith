import { expect, test, type Browser, type BrowserContext, type Page } from "@playwright/test";

const ADMIN = process.env.PG_ADMIN_URL ?? "https://127.0.0.12:8443";
const MERCHANT = process.env.PG_MERCHANT_URL ?? "https://127.0.0.12:8081";
const CHECKOUT = process.env.PG_CHECKOUT_URL ?? "https://127.0.0.12:8082";
const FAKE = process.env.PG_FAKE_RAILS_URL ?? "https://127.0.0.12:8444";

const ADMIN_EMAIL = process.env.PG_ADMIN_EMAIL ?? "dev-admin@pg-lab.test";
const CHECKER_EMAIL = process.env.PG_CHECKER_EMAIL ?? "dev-checker@pg-lab.test";
const MERCHANT_EMAIL = process.env.PG_MERCHANT_EMAIL ?? "dev-merchant@pg-lab.test";
const PASSWORD = process.env.PG_PASSWORD ?? "";
const FAKE_USER = process.env.PG_FAKE_USER ?? "tester_admin";
const FAKE_PASSWORD = process.env.PG_FAKE_PASSWORD ?? "";

const VIEWPORTS = [
  { width: 1440, height: 900, label: "desktop" },
  { width: 390, height: 844, label: "mobile" },
] as const;
const LOCALES = ["en", "ar"] as const;
const THEMES = ["light", "dark"] as const;

type Locale = (typeof LOCALES)[number];
type Theme = (typeof THEMES)[number];
type Viewport = (typeof VIEWPORTS)[number];

const noOverflow = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1);

const resolved = new Map<string, string>();
const baseFor = async (page: Page, baseUrl: string): Promise<string> => {
  const key = new URL(baseUrl).host;
  const cached = resolved.get(key);
  if (cached) return cached;
  const host = new URL(baseUrl).host;
  const candidates = baseUrl.startsWith("https://")
    ? [`https://${host}`, `http://${host}`]
    : [`http://${host}`, `https://${host}`];
  for (const candidate of candidates) {
    try {
      const probe = await page.request.get(`${candidate}/`, { timeout: 8_000, ignoreHTTPSErrors: true });
      if (probe.status() < 400) {
        resolved.set(key, candidate);
        return candidate;
      }
    } catch {
      // try the other scheme
    }
  }
  throw new Error(`cannot reach ${baseUrl}`);
};

const gotoAny = async (page: Page, baseUrl: string, path: string) => {
  const base = await baseFor(page, baseUrl);
  const response = await page.goto(`${base}${path}`, {
    timeout: 20_000,
    waitUntil: "domcontentloaded",
  });
  if (response && response.status() >= 400) {
    throw new Error(`unexpected ${response.status()} from ${base}${path}`);
  }
};

const login = async (
  page: Page,
  baseUrl: string,
  loginPath: string,
  username: string,
  password: string,
  expectedPath: RegExp,
) => {
  await gotoAny(page, baseUrl, loginPath);
  const userInput = page
    .locator('input:not([type="password"]):not([type="hidden"]):not([type="checkbox"]):not([type="radio"])')
    .first();
  await expect(userInput).toBeVisible({ timeout: 15_000 });
  await userInput.fill(username);
  await page.locator('input[type="password"]').first().fill(password);
  const button = page
    .locator("button")
    .filter({ hasText: /^(Login|Sign in|تسجيل الدخول|دخول)$/i })
    .first();
  await button.click({ timeout: 15_000 });
  await expect(page).toHaveURL(expectedPath, { timeout: 25_000 });
};

const newBrowserContext = async (browser: Browser, viewport: Viewport): Promise<BrowserContext> => {
  const context = await browser.newContext({
    viewport: { width: viewport.width, height: viewport.height },
    ignoreHTTPSErrors: true,
  });
  return context;
};

const applyPreferencesAndReload = async (
  page: Page,
  viewport: Viewport,
  locale: Locale,
  theme: Theme,
  waitFor: string,
) => {
  await page.setViewportSize({ width: viewport.width, height: viewport.height });
  await page.evaluate(
    ([localeCode, themeName]) => {
      // Keep the authenticated session/token; only switch presentation preferences.
      window.localStorage.setItem("locale-name", localeCode);
      window.localStorage.setItem("theme", themeName);
    },
    [locale, theme] as const,
  );
  await page.reload({ waitUntil: "domcontentloaded", timeout: 20_000 });
  await expect(page.locator(waitFor).first()).toBeVisible({ timeout: 15_000 });
  await assertVisualState(page, locale, theme);
};

const assertVisualState = async (page: Page, locale: Locale, theme: Theme) => {
  await expect
    .poll(
      () =>
        page.evaluate(() => ({
          dataTheme: document.documentElement.getAttribute("data-theme"),
          lang: document.documentElement.getAttribute("lang"),
          dir: document.documentElement.getAttribute("dir"),
          dark: document.documentElement.classList.contains("v-theme--dark"),
          light: document.documentElement.classList.contains("v-theme--light"),
          canvas: getComputedStyle(document.documentElement).getPropertyValue("--pg-bg-canvas").trim(),
        })),
      { timeout: 10_000 },
    )
    .toMatchObject({
      dataTheme: theme,
      lang: locale,
      dir: locale === "ar" ? "rtl" : "ltr",
      dark: theme === "dark",
      light: theme !== "dark",
    });
  const canvas = await page.evaluate(() =>
    getComputedStyle(document.documentElement).getPropertyValue("--pg-bg-canvas").trim(),
  );
  expect(canvas).toMatch(/^#(f8fafc|09090b)$/i);
  expect(await noOverflow(page)).toBe(true);
};

test("admin maker and checker can log in; wrong password is denied then recovery succeeds", async ({
  browser,
}) => {
  test.setTimeout(120_000);
  const context = await newBrowserContext(browser, VIEWPORTS[0]);
  const page = await context.newPage();
  await gotoAny(page, ADMIN, "/login");
  const userInput = page
    .locator('input:not([type="password"]):not([type="hidden"]):not([type="checkbox"]):not([type="radio"])')
    .first();
  await userInput.fill(ADMIN_EMAIL);
  await page.locator('input[type="password"]').first().fill(`${PASSWORD}-wrong`);
  await page.getByRole("button", { name: "Login", exact: true }).click();
  const denied = page.locator(".pg-alert").first();
  await expect(denied).toBeVisible({ timeout: 15_000 });
  await expect(denied).toContainText(/not valid|invalid|incorrect/i);
  await expect(page).toHaveURL(/\/login/);

  // Recovery: correct credentials reach the dashboard.
  await page.locator('input[type="password"]').first().fill(PASSWORD);
  await page.getByRole("button", { name: "Login", exact: true }).click();
  await expect(page).toHaveURL(/\/dashboard/, { timeout: 25_000 });
  await expect(page.locator(".pg-page").first()).toBeVisible();
  expect(await noOverflow(page)).toBe(true);
  await context.close();

  // Separate maker/checker principal in an isolated browser context.
  const checkerContext = await newBrowserContext(browser, VIEWPORTS[0]);
  const checkerPage = await checkerContext.newPage();
  await login(checkerPage, ADMIN, "/login", CHECKER_EMAIL, PASSWORD, /\/dashboard/);
  await expect(checkerPage.locator(".pg-page").first()).toBeVisible();
  expect(await noOverflow(checkerPage)).toBe(true);
  await checkerContext.close();
});

test("admin portal renders EN/AR and light/dark at desktop and mobile without overflow", async ({
  browser,
}) => {
  test.setTimeout(180_000);
  const context = await newBrowserContext(browser, VIEWPORTS[0]);
  const page = await context.newPage();
  await login(page, ADMIN, "/login", ADMIN_EMAIL, PASSWORD, /\/dashboard/);
  const canvasByTheme: Record<Theme, Set<string>> = { light: new Set(), dark: new Set() };
  for (const viewport of VIEWPORTS) {
    for (const locale of LOCALES) {
      for (const theme of THEMES) {
        await applyPreferencesAndReload(page, viewport, locale, theme, ".pg-page");
        const canvas = await page.evaluate(() =>
          getComputedStyle(document.documentElement).getPropertyValue("--pg-bg-canvas").trim(),
        );
        canvasByTheme[theme].add(canvas.toLowerCase());
      }
    }
  }
  expect(canvasByTheme.light.size).toBe(1);
  expect(canvasByTheme.dark.size).toBe(1);
  expect([...canvasByTheme.light][0]).not.toBe([...canvasByTheme.dark][0]);
  await context.close();
});

test("merchant portal renders EN/AR and light/dark at desktop and mobile without overflow", async ({
  browser,
}) => {
  test.setTimeout(180_000);
  const context = await newBrowserContext(browser, VIEWPORTS[0]);
  const page = await context.newPage();
  await login(page, MERCHANT, "/login", MERCHANT_EMAIL, PASSWORD, /\/portal\/dashboard/);
  for (const viewport of VIEWPORTS) {
    for (const locale of LOCALES) {
      for (const theme of THEMES) {
        await applyPreferencesAndReload(page, viewport, locale, theme, ".pg-page");
      }
    }
  }
  await context.close();
});

test("fake-rails tester portal renders EN/AR and light/dark at desktop and mobile without overflow", async ({
  browser,
}) => {
  test.setTimeout(180_000);
  const context = await newBrowserContext(browser, VIEWPORTS[0]);
  const page = await context.newPage();
  await gotoAny(page, FAKE, "/login");
  await expect(page.locator(".pg-hosted")).toBeVisible({ timeout: 15_000 });
  await page
    .locator('input:not([type="password"]):not([type="hidden"]):not([type="checkbox"]):not([type="radio"])')
    .first()
    .fill(FAKE_USER);
  await page.locator('input[type="password"]').first().fill(FAKE_PASSWORD);
  await page
    .locator("button")
    .filter({ hasText: /^(Sign in|Login|تسجيل الدخول|دخول)$/i })
    .first()
    .click({ timeout: 15_000 });
  await expect(page).toHaveURL(/\/dashboard/, { timeout: 25_000 });
  await expect(page.locator(".pg-page, .pg-hosted").first()).toBeVisible({ timeout: 15_000 });
  for (const viewport of VIEWPORTS) {
    for (const locale of LOCALES) {
      for (const theme of THEMES) {
        await applyPreferencesAndReload(page, viewport, locale, theme, ".pg-page, .pg-hosted");
        await page.waitForTimeout(150);
      }
    }
  }
  await context.close();
});

test("checkout payer surface renders EN/AR and light/dark at desktop and mobile without overflow", async ({
  browser,
}) => {
  test.setTimeout(180_000);
  const context = await newBrowserContext(browser, VIEWPORTS[0]);
  const page = await context.newPage();
  await gotoAny(page, CHECKOUT, "/pay/does-not-exist");
  await expect(page.locator(".pg-checkout").first()).toBeVisible({ timeout: 15_000 });
  for (const viewport of VIEWPORTS) {
    for (const locale of LOCALES) {
      for (const theme of THEMES) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
        await page.evaluate(
          ([localeCode, themeName]) => {
            window.localStorage.setItem("locale-name", localeCode);
            window.localStorage.setItem("theme", themeName);
          },
          [locale, theme] as const,
        );
        await page.reload({ waitUntil: "domcontentloaded", timeout: 20_000 });
        await expect(page.locator(".pg-checkout").first()).toBeVisible({ timeout: 15_000 });
        await page.waitForTimeout(100);
        await assertVisualState(page, locale, theme);
      }
    }
  }
  await context.close();
});
