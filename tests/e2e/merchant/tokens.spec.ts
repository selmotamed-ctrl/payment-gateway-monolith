import { expect, test } from "@playwright/test";
import { MERCHANT_KEY, merchantSession, mockApi, seedSession } from "../fixtures";

for (const explicit of [false, true]) {
  test(`merchant token creation with ${explicit ? "a selected" : "the default"} application`, async ({ page }) => {
    await seedSession(page, MERCHANT_KEY, {
      ...merchantSession,
      userInfo: {
        ...merchantSession.userInfo,
        authoritiesMap: { ...merchantSession.userInfo.authoritiesMap, "token:manage": true },
      },
    });
    const applicationId = "10000000-0000-4000-8000-000000000001";
    await mockApi(page, { "/applications": { applications: [{ id: applicationId, name: "Store API" }] } });
    const requests: unknown[] = [];
    await page.route("**/api/v1/merchant/tokens", async (route) => {
      if (route.request().method() === "POST") {
        requests.push(route.request().postDataJSON());
        await route.fulfill({ status: 201, json: { token: "mock-token-for-browser-test" } });
      } else {
        await route.fulfill({ json: { tokens: [] } });
      }
    });
    await page.goto("/portal/developers/tokens");
    await page.getByRole("button", { name: "Create Token" }).click();
    const dialog = page.getByRole("dialog");
    const name = dialog.getByRole("textbox", { name: "Token Name" });
    const submit = dialog.getByRole("button", { name: "Create Token" });
    await expect(dialog.getByText(/oldest application you can access/)).toBeVisible();
    await name.fill("x");
    await submit.click();
    await expect(dialog.getByText(/2 to 120 characters/)).toBeVisible();
    expect(requests).toHaveLength(0);
    if (explicit) {
      await dialog.getByRole("combobox", { name: "Application (optional)" }).click();
      await page.getByRole("option", { name: "Store API" }).click();
    }
    await name.fill("  Store  ");
    await submit.click();
    await expect(dialog).toBeHidden();
    expect(requests).toEqual([{ name: "Store", scopes: ["link:read", "payment:read"], tokenVersion: 2, ...(explicit ? { applicationId } : {}) }]);
    await expect(page.getByText("mock-token-for-browser-test")).toBeVisible();
    await page.getByRole("button", { name: "Create Token" }).click();
    await name.fill("No scopes");
    for (const scope of ["link:read", "payment:read"]) {
      await dialog.getByRole("button", { name: `Remove ${scope}` }).click();
    }
    await submit.click();
    await expect(dialog.getByText("Select at least one scope.")).toBeVisible();
    expect(requests).toHaveLength(1);
  });
}
