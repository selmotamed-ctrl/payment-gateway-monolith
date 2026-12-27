import { expect, test } from "@playwright/test";
import { ADMIN_KEY, adminSession, mockApi, seedSession } from "../fixtures";

test("sandbox merchant refresh updates counts for the same ID and retains search and filters", async ({ page }) => {
  await seedSession(page, ADMIN_KEY, {
    ...adminSession,
    userInfo: {
      ...adminSession.userInfo,
      authoritiesMap: { ...adminSession.userInfo.authoritiesMap, "sandbox.read": true },
    },
  });
  await page.route("**/runtime-config.js", route => route.fulfill({
    contentType: "application/javascript",
    body: "window.__PG_RUNTIME_CONFIG__ = { sandboxEnabled: true };",
  }));
  await mockApi(page, { "/merchants/summary": { summary: {} } });
  const id = "0192f6a0-1111-7111-8111-111111111111";
  let applications = 0;
  const queries: URLSearchParams[] = [];
  await page.route(/\/api\/v1\/admin\/sandbox\/merchants(\?.*)?$/, route => {
    queries.push(new URL(route.request().url()).searchParams);
    return route.fulfill({ json: { total: 1, merchants: [{
      id, tradeName: "Practice Shop", legalName: "Practice Shop", status: "ACTIVE",
      wallets: 0, applications, payments: 0, cashouts: 0, availableBalance: "0.0000",
    }] } });
  });
  await page.goto("/sandbox/merchants");
  await expect(page.getByText(id, { exact: true }).first()).toBeVisible();
  const search = page.locator(".pg-table-card").getByPlaceholder("Search", { exact: true });
  await search.fill(id);
  await expect.poll(() => queries.at(-1)?.get("search")).toBe(id);
  const table = page.locator(".pg-table-card");
  const applicationColumn = await table.locator("thead th").evaluateAll(headers =>
    headers.findIndex(header => header.textContent?.includes("Applications")),
  );
  expect(applicationColumn).toBeGreaterThanOrEqual(0);
  const count = table.locator("tbody tr").filter({ hasText: id }).locator("td").nth(applicationColumn);
  await expect(count).toHaveText("0");
  const before = queries.length;
  applications = 1;
  await table.getByRole("button", { name: "Refresh", exact: true }).click();
  await expect.poll(() => queries.length).toBeGreaterThan(before);
  expect(queries.at(-1)?.get("search")).toBe(id);
  await expect(count).toHaveText("1");
  const field = page.getByPlaceholder("Full or partial merchant ID");
  if (!await field.isVisible()) await page.getByRole("button", { name: /^Filters/ }).first().click();
  await field.fill("0192f6a0");
  await expect.poll(() => queries.at(-1)?.get("merchantId")).toBe("0192f6a0");
  expect(queries.at(-1)?.get("search")).toBe(id);
  applications = 2;
  await page.getByRole("button", { name: "Refresh", exact: true }).first().click();
  await expect(count).toHaveText("2");
  expect(queries.at(-1)?.get("merchantId")).toBe("0192f6a0");
  await field.fill("");
  await expect.poll(() => queries.at(-1)?.has("merchantId")).toBe(false);
});
