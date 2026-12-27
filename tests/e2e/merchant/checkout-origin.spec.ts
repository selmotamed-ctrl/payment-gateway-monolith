import { expect, test } from "@playwright/test";
import { MERCHANT_KEY, merchantSession, mockApi, seedSession } from "../fixtures";

for (const sandbox of [false, true]) {
  test(`${sandbox ? "sandbox" : "live"} links use the configured checkout portal`, async ({ page }) => {
    const base = "https://pay.example.test:8443/shop";
    const key = sandbox ? "sbx_test" : "pl_GPGoaWr6Qn6ZaokR";
    const expected = `${base}/pay/${key}`;
    await seedSession(page, MERCHANT_KEY, merchantSession);
    await page.route("**/runtime-config.js", route => route.fulfill({
      contentType: "application/javascript",
      body: `window.__PG_RUNTIME_CONFIG__ = { sandboxEnabled: true, checkoutBaseUrl: "${base}/" };`,
    }));
    await page.addInitScript(() => {
      Object.defineProperty(navigator, "clipboard", {
        value: { writeText: async (value: string) => { document.body.dataset.copied = value; } },
      });
      window.open = url => { document.body.dataset.opened = String(url); return null; };
    });
    await mockApi(page, {
      "/links/summary": { summary: {} },
      "/applications": { applications: [] },
      "/links": { total: 1, links: [{
        id: "internal-id", key, title: "Store payment", amount: "10.0000", currency: "LYD",
        state: "PENDING", status: "PENDING", walletName: "Store", applicationName: "App",
        useCount: 1, confirmedCount: 0, createdAt: "2026-12-27T12:00:00Z",
      }] },
    });
    await page.goto(sandbox ? "/portal/sandbox/links" : "/portal/links");
    const row = page.locator("tbody tr").filter({ hasText: "Store payment" });
    if (sandbox) {
      await row.getByRole("button", { name: "Open checkout" }).click();
      await expect(page.locator("body")).toHaveAttribute("data-opened", expected);
      await row.getByRole("button", { name: "Row actions" }).click();
      await page.getByText("Copy checkout URL", { exact: true }).click();
    } else {
      await row.getByRole("button", { name: "Copy", exact: true }).click();
    }
    await expect(page.locator("body")).toHaveAttribute("data-copied", expected);
  });
}
