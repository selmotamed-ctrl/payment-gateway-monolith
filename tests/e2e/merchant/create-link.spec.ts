import { expect, test } from "@playwright/test";
import { MERCHANT_KEY, merchantSession, mockApi, seedSession } from "../fixtures";

for (const sandbox of [false, true]) {
  test(`${sandbox ? "sandbox" : "live"} links inherit wallet currency and narrow application rails`, async ({ page }) => {
    await seedSession(page, MERCHANT_KEY, merchantSession);
    await page.route("**/runtime-config.js", route => route.fulfill({
      contentType: "application/javascript", body: "window.__PG_RUNTIME_CONFIG__ = { sandboxEnabled: true };",
    }));
    await mockApi(page, {
      "/links/summary": { summary: {} },
      "/applications": { applications: [
        { id: "first", name: "First shop", assignedWallet: { currency: "USD" } },
        { id: "second", name: "Second shop", assignedWallet: { currency: "LYD" } },
      ] },
      "/links": { total: 0, links: [] },
    });
    const prefix = sandbox ? "merchant/sandbox" : "merchant";
    await page.route(`**/${prefix}/options/link-rails**`, route => {
      const id = new URL(route.request().url()).searchParams.get("applicationId");
      const codes = id === "first" ? ["CARD", "BANK"] : ["LOCAL"];
      return route.fulfill({ json: { data: { items: codes.map(value => ({ title: value, value })) } } });
    });
    const bodies: Record<string, unknown>[] = [];
    await page.route(`**/${prefix}/links`, route => {
      if (route.request().method() !== "POST") return route.fallback();
      bodies.push(route.request().postDataJSON());
      return route.fulfill({ json: { data: {} } });
    });
    await page.goto(sandbox ? "/portal/sandbox/links" : "/portal/links");
    const open = page.getByRole("button", { name: sandbox ? "Create link" : "Create", exact: true }).first();
    const dialog = page.getByRole("dialog");
    const rails = dialog.getByRole("combobox").last();
    const expiry = dialog.locator('input[type="datetime-local"]');
    const redirect = dialog.getByPlaceholder("https://shop.example/return");
    for (const timed of [false, true]) {
      await open.click();
      if (timed && sandbox) {
        await dialog.getByRole("combobox").first().click();
        await page.getByRole("option", { name: "First shop" }).click();
      }
      await expect(dialog).toContainText("USD");
      await expect(dialog).toContainText("Expires at (optional)");
      await expect(dialog).toContainText("Redirect URL (optional)");
      await expect(expiry).toHaveValue("");
      await expect(redirect).toHaveValue("");
      if (!sandbox) {
        await dialog.getByRole("textbox").first().fill("Test link");
        await dialog.locator('input[inputmode="decimal"]').fill("10.50");
      }
      await rails.click();
      await page.getByRole("option", { name: /CARD/ }).click();
      if (timed) {
        await page.getByRole("option", { name: /BANK/ }).click();
        await expiry.fill("2099-01-01T12:30");
        await redirect.fill("  https://shop.example/return  ");
      } else {
        await dialog.getByRole("combobox").first().click();
        await page.getByRole("option", { name: "Second shop" }).click();
        await expect(dialog).toContainText("LYD");
        await rails.click();
        await expect(page.getByRole("option", { name: /LOCAL/ })).toBeVisible();
        await expect(page.getByRole("option", { name: /CARD/ })).toHaveCount(0);
      }
      await dialog.getByRole("textbox").first().click();
      await dialog.getByRole("button", { name: "Create", exact: true }).click();
      await expect(dialog).toBeHidden();
    }
    expect(bodies[0]).toMatchObject({ applicationId: "second", currency: "LYD" });
    expect(bodies[0]).not.toHaveProperty("expiresAt");
    expect(bodies[0]).not.toHaveProperty("redirectUrl");
    expect(bodies[0]).not.toHaveProperty("allowedRails");
    expect(bodies[1]).toMatchObject({
      currency: "USD", allowedRails: ["CARD", "BANK"],
      redirectUrl: "https://shop.example/return",
      expiresAt: await page.evaluate(() => new Date("2099-01-01T12:30").toISOString()),
    });
  });
}
