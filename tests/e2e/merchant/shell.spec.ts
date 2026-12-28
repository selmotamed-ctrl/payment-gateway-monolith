import { expect, test } from "@playwright/test";
import { MERCHANT_KEY, geometry, merchantSession, mockApi, noHorizontalOverflow, seedSession } from "../fixtures";

test.describe("merchant shell", () => {
  test.beforeEach(async ({ page }) => {
    await page.route("**/runtime-config.js", (route) =>
      route.fulfill({
        status: 200,
        contentType: "application/javascript",
        body: "window.__PG_RUNTIME_CONFIG__ = { sandboxEnabled: true };",
      }),
    );
    await seedSession(page, MERCHANT_KEY, merchantSession);
    await mockApi(page);
  });

  test("the app bar never overlaps the page content", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/portal/dashboard");
    await expect(page.locator(".pg-page")).toBeVisible();
    const { bar, content } = await geometry(page);
    expect(content!.y).toBeGreaterThanOrEqual(bar!.y + bar!.height - 1);
    expect(await noHorizontalOverflow(page)).toBe(true);
  });

  test("the drawer is permanent on desktop and bound to the hamburger", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/portal/dashboard");
    const before = await page.locator(".pg-drawer").boundingBox();
    expect(before).not.toBeNull();

    await page.getByRole("button", { name: "Toggle navigation" }).click();
    await page.waitForTimeout(400);
    const collapsed = await page.locator(".pg-drawer").boundingBox();
    expect(collapsed === null || collapsed.x <= -240).toBe(true);

    await page.getByRole("button", { name: "Toggle navigation" }).click();
    await page.waitForTimeout(400);
    expect((await page.locator(".pg-drawer").boundingBox())!.x).toBeLessThanOrEqual(2);
  });

  test("drawer sections collapse and expand", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/portal/dashboard");
    const overview = page.locator(".pg-nav__section", { hasText: "Overview" });
    const dashboard = page.locator(".pg-drawer a", { hasText: "Dashboard" });

    await expect(dashboard).toBeVisible();
    await overview.click();
    await expect(dashboard).toBeHidden();
    await overview.click();
    await expect(dashboard).toBeVisible();
  });

  test("the drawer environment badge follows the sandbox route", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/portal/dashboard");
    const badge = page.locator(".pg-drawer .pg-status-badge").first();
    await expect(badge).toHaveText("LIVE");

    await page.goto("/portal/sandbox/overview");
    await expect(page.locator(".pg-drawer .pg-status-badge").first()).toHaveText("SANDBOX");
  });

  test("the drawer brand title stays on a single line in live and sandbox", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    const measureTitle = () =>
      page.locator(".pg-drawer__title").evaluate((element) => {
        const style = getComputedStyle(element);
        return {
          height: element.getBoundingClientRect().height,
          lineHeight: Number.parseFloat(style.lineHeight),
          scrollWidth: element.scrollWidth,
          clientWidth: element.clientWidth,
          text: element.textContent?.trim(),
        };
      });

    for (const path of ["/portal/dashboard", "/portal/sandbox/overview"]) {
      await page.goto(path);
      await expect(page.locator(".pg-drawer__title")).toBeVisible();
      const title = await measureTitle();
      expect(title.text).toBe("Payment Gateway");
      expect(title.height).toBeLessThanOrEqual(title.lineHeight * 1.5);
      expect(title.scrollWidth).toBeLessThanOrEqual(title.clientWidth + 1);
    }
  });

  test("a sandbox mirror page calls only sandbox API paths", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    const paths: string[] = [];
    page.on("request", (request) => {
      const path = new URL(request.url()).pathname;
      if (path.startsWith("/api/v1/merchant/")) paths.push(path);
    });

    await page.goto("/portal/sandbox/mirror/cashouts");
    await expect(page.locator(".pg-page")).toBeVisible();
    await expect.poll(() => paths.some((path) => path.startsWith("/api/v1/merchant/sandbox/"))).toBe(true);
    // The protected-layout mount validates the stored session once against Live; every
    // sandbox mirror data request must still stay on the sandbox path.
    expect(
      paths.filter(
        (path) =>
          path.match(/^\/api\/v1\/merchant\/(?!sandbox\/)/) &&
          path !== "/api/v1/merchant/onboarding/join-request",
      ),
    ).toEqual([]);
  });

  test("the drawer navigation scrolls when its content exceeds the viewport", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 420 });
    await page.goto("/portal/dashboard");
    const metrics = await page.locator(".pg-nav").evaluate((element) => ({
      scrollHeight: element.scrollHeight,
      clientHeight: element.clientHeight,
      overflowY: getComputedStyle(element).overflowY,
    }));
    expect(metrics.overflowY).toBe("auto");
    expect(metrics.scrollHeight).toBeGreaterThan(metrics.clientHeight);

    const scrolled = await page.locator(".pg-nav").evaluate((element) => {
      element.scrollTop = element.scrollHeight;
      return element.scrollTop;
    });
    expect(scrolled).toBeGreaterThan(0);
  });

  test("mobile drawer starts closed and closes after navigation", async ({ page }) => {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/portal/dashboard");
    const closed = await page.locator(".pg-drawer").boundingBox();
    expect(closed === null || closed.x <= -240).toBe(true);

    await page.getByRole("button", { name: "Toggle navigation" }).click();
    await page.waitForTimeout(400);
    expect((await page.locator(".pg-drawer").boundingBox())!.x).toBeGreaterThanOrEqual(0);

    await page.locator(".pg-drawer a", { hasText: "Wallets" }).first().click();
    await page.waitForTimeout(500);
    const after = await page.locator(".pg-drawer").boundingBox();
    expect(after === null || after.x <= -240).toBe(true);
  });

  test("every navigation destination renders", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/portal/dashboard");
    const items = page.locator(".pg-drawer a");
    await expect(items.first()).toBeVisible();
    const count = await items.count();
    expect(count).toBeGreaterThan(4);
    for (let index = 0; index < count; index += 1) {
      const name = (await items.nth(index).innerText()).trim();
      await items.nth(index).click();
      await page.waitForTimeout(150);
      await expect(page.locator(".pg-page"), `page for "${name}"`).toBeVisible();
    }
  });

  test("has no horizontal overflow at every breakpoint", async ({ page }) => {
    for (const width of [1440, 1024, 768, 390]) {
      await page.setViewportSize({ width, height: 900 });
      await page.goto("/portal/dashboard");
      await expect(page.locator(".pg-page")).toBeVisible();
      expect(await noHorizontalOverflow(page), `overflow at ${width}px`).toBe(true);
    }
  });

  test("the navigation labels re-translate when the locale changes", async ({ page }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/portal/dashboard");
    await expect(page.locator(".pg-drawer").getByText("Dashboard", { exact: true })).toBeVisible();
    await page.getByRole("button", { name: "العربية" }).click();
    await page.waitForTimeout(500);
    await expect(page.locator(".pg-drawer").getByText("لوحة التحكم", { exact: true })).toBeVisible();
  });

  test("no global scaling transform remains", async ({ page }) => {
    await page.goto("/portal/dashboard");
    const transform = await page.evaluate(() => getComputedStyle(document.getElementById("app")!).transform);
    expect(transform).toBe("none");
  });
});
