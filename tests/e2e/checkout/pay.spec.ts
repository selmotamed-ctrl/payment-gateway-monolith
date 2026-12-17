import { expect, test } from "@playwright/test";
import { noHorizontalOverflow } from "../fixtures";

const summary = {
  summary: {
    linkKey: "test-key",
    merchantName: "Acme Store",
    merchantTradeName: "Acme Store",
    amount: "10.0000",
    currency: "LYD",
    description: "Test payment",
    status: "ACTIVE",
    expiresAt: new Date(Date.now() + 3_600_000).toISOString(),
    visibleRails: [],
    supportConfig: { enabled: false },
  },
};

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => window.localStorage.setItem("locale-name", "en"));
  await page.route("**/api/v1/pay/**", (route) =>
    route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify(summary) }),
  );
});

test("the payer surface renders and is not transformed", async ({ page }) => {
  await page.goto("/pay/test-key");
  await expect(page.locator(".pg-checkout")).toBeVisible();
  const transform = await page.evaluate(() => getComputedStyle(document.getElementById("app")!).transform);
  expect(transform).toBe("none");
});

test("the payer surface has no horizontal overflow on a phone", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/pay/test-key");
  await expect(page.locator(".pg-checkout")).toBeVisible();
  expect(await noHorizontalOverflow(page)).toBe(true);
});

test("the payer surface has no horizontal overflow on desktop", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/pay/test-key");
  await expect(page.locator(".pg-checkout")).toBeVisible();
  expect(await noHorizontalOverflow(page)).toBe(true);
});

test("a Sandbox pay summary shows the localized test-mode notice and provider identity", async ({ page }) => {
  await page.route("**/api/v1/pay/**", (route) =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        summary: {
          env: "SANDBOX",
          executionPlane: "SANDBOX",
          providerSource: "EMULATED_FAKE_RAILS",
          providerEnvironment: "EMULATOR",
          testMode: true,
          sandboxInspector: { enabled: true, mode: "OPEN_IN_SANDBOX", unlocked: true, railAccounts: [], activeAttemptSecrets: null },
          linkKey: "sbx_test",
          merchantTradeName: "Acme Store",
          amount: "10.0000",
          currency: "LYD",
          status: "ACTIVE",
          visibleRails: [],
          supportConfig: { enabled: false },
        },
      }),
    }),
  );
  await page.goto("/pay/sbx_test");
  await expect(page.locator(".pg-checkout")).toBeVisible();
  await expect(page.getByText("Test mode — no real money will be charged")).toBeVisible();
  await expect(page.locator(".pg-provider-badge").first()).toBeVisible();
  await expect(page.getByText("Fake Rails Secret & Account Balance Inspector")).toBeVisible();
});

test("the Sandbox help drawer shows provider identity and test-mode notice", async ({ page }) => {
  await page.route("**/api/v1/pay/**", (route) =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        summary: {
          env: "SANDBOX",
          executionPlane: "SANDBOX",
          providerSource: "EMULATED_FAKE_RAILS",
          providerEnvironment: "EMULATOR",
          testMode: true,
          linkKey: "sbx_help",
          merchantTradeName: "Acme Store",
          amount: "10.0000",
          currency: "LYD",
          status: "ACTIVE",
          visibleRails: [],
          supportConfig: { enabled: false },
        },
      }),
    }),
  );
  await page.goto("/pay/sbx_help");
  await expect(page.locator(".pg-checkout")).toBeVisible();
  await page.getByRole("button", { name: "Help & Support" }).click();
  const drawer = page.locator(".pg-slideover");
  await expect(drawer).toBeVisible();
  await expect(drawer.locator(".pg-provider-badge")).toBeVisible();
  await expect(drawer.getByText("This is a test payment. No real money will be charged.")).toBeVisible();
});

test("server denial hides the test helper even on an sbx_ link", async ({ page }) => {
  await page.route("**/api/v1/pay/**", (route) =>
    route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({
        summary: {
          env: "SANDBOX",
          executionPlane: "SANDBOX",
          testMode: true,
          sandboxInspector: { enabled: false, mode: "NONE", unlocked: false, railAccounts: [], activeAttemptSecrets: null },
          linkKey: "sbx_denied",
          merchantTradeName: "Acme Store",
          amount: "10.0000",
          currency: "LYD",
          status: "ACTIVE",
          visibleRails: [],
          supportConfig: { enabled: false },
        },
      }),
    }),
  );
  await page.goto("/pay/sbx_denied");
  await expect(page.locator(".pg-checkout")).toBeVisible();
  await expect(page.getByText("Fake Rails Secret & Account Balance Inspector")).toHaveCount(0);
});
