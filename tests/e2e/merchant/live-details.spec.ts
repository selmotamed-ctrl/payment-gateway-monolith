import { expect, test } from "@playwright/test";
import { MERCHANT_KEY, merchantSession, mockApi, seedSession } from "../fixtures";

const PAYMENT_ID = "00000000-0000-4000-8000-000000000101";
const LINK_ID = "00000000-0000-4000-8000-000000000201";
const APP_ID = "00000000-0000-4000-8000-000000000301";
const WALLET_ID = "00000000-0000-4000-8000-000000000401";
const DISPUTE_ID = "00000000-0000-4000-8000-000000000501";
const CASHOUT_ID = "00000000-0000-4000-8000-000000000601";
const CREDENTIAL_ID = "00000000-0000-4000-8000-000000000701";

async function setupCommon(page: import("@playwright/test").Page) {
  await seedSession(page, MERCHANT_KEY, merchantSession);
  await page.route("**/runtime-config.js", (route) =>
    route.fulfill({
      contentType: "application/javascript",
      body: "window.__PG_RUNTIME_CONFIG__ = { sandboxEnabled: true };",
    }),
  );
  await mockApi(page, {
    [`/payments/${PAYMENT_ID}`]: {
      attempt: {
        id: PAYMENT_ID,
        reference: "PAY-LIVE-001",
        linkId: LINK_ID,
        applicationId: APP_ID,
        railCode: "SADAD",
        status: "SUCCEEDED",
        amount: "100.0000",
        totalChargedAmount: "100.0000",
        settledAmount: "100.0000",
        surchargeAmount: "1.0000",
        platformCommissionAmount: "2.0000",
        netMerchantAmount: "98.0000",
        currency: "LYD",
        providerSource: "OFFICIAL_PROVIDER",
        providerEnvironment: "PRODUCTION",
        customerLabel: "Test Payer",
        providerReference: "PROV-999",
        createdAt: "2026-12-28T10:00:00Z",
        confirmedAt: "2026-12-28T10:01:00Z",
      },
      rail: { code: "SADAD", nameEn: "Sadad", nameAr: "سداد" },
      gateway: { code: "SADAD_GW", name: "Sadad Live", providerSource: "OFFICIAL_PROVIDER", providerEnvironment: "PRODUCTION" },
      link: { id: LINK_ID, key: "pl_live_001", title: "Invoice 1" },
      application: { id: APP_ID, name: "Live Storefront", status: "ACTIVE" },
      wallet: { id: WALLET_ID, name: "Main LYD", currency: "LYD", status: "ACTIVE" },
      adjustments: [],
      refundedAmount: "0.0000",
      refundableAmount: "100.0000",
      disputes: [
        { id: DISPUTE_ID, externalDisputeRef: "DSP-1", source: "MANUAL", reasonCode: "FRAUD", amount: "10.0000", currency: "LYD", status: "OPENED", evidenceDueAt: "2027-01-05T00:00:00Z" },
      ],
      timeline: [
        { createdAt: "2026-12-28T10:00:10Z", phase: "AUTHORIZE", stepOrder: 1, httpStatus: 200, durationMs: 320, outcome: "OK" },
      ],
    },
    "/payments": {
      total: 1,
      payments: [
        {
          id: PAYMENT_ID,
          reference: "PAY-LIVE-001",
          linkId: LINK_ID,
          applicationId: APP_ID,
          railCode: "SADAD",
          status: "SUCCEEDED",
          amount: "100.0000",
          commission: "2.0000",
          net: "98.0000",
          currency: "LYD",
          providerSource: "OFFICIAL_PROVIDER",
          providerEnvironment: "PRODUCTION",
          customerLabel: "Test Payer",
          createdAt: "2026-12-28T10:00:00Z",
          confirmedAt: "2026-12-28T10:01:00Z",
        },
      ],
    },
    [`/wallets/${WALLET_ID}`]: {
      wallet: {
        id: WALLET_ID,
        name: "Main LYD",
        currency: "LYD",
        status: "ACTIVE",
        balance: "500.0000",
        pendingBalance: "20.0000",
        negativeBalance: "0.0000",
        negativeBalanceCeiling: "100.0000",
        createdAt: "2026-12-01T00:00:00Z",
      },
    },
    "/wallets": {
      total: 1,
      wallets: [
        {
          id: WALLET_ID,
          name: "Main LYD",
          currency: "LYD",
          status: "ACTIVE",
          balance: "500.0000",
          pendingBalance: "20.0000",
          negativeBalance: "0.0000",
          negativeBalanceCeiling: "100.0000",
        },
      ],
    },
    [`/applications/${APP_ID}`]: {
      application: {
        id: APP_ID,
        name: "Live Storefront",
        status: "ACTIVE",
        assignedWalletId: WALLET_ID,
        expectedMonthlyVolume: "10000.0000",
        railWhitelist: ["SADAD"],
        redirectDomainAllowlist: ["shop.example"],
        pendingChange: false,
        businessUseDescription: "Primary online store",
        createdAt: "2026-12-01T00:00:00Z",
      },
    },
    "/applications": {
      total: 1,
      applications: [
        {
          id: APP_ID,
          name: "Live Storefront",
          status: "ACTIVE",
          assignedWalletId: WALLET_ID,
          currency: "LYD",
          expectedMonthlyVolume: "10000.0000",
          railWhitelist: ["SADAD"],
          redirectDomainAllowlist: ["shop.example"],
          pendingChange: false,
          businessUseDescription: "Primary online store",
          createdAt: "2026-12-01T00:00:00Z",
        },
      ],
    },
    "/links": { total: 0, links: [] },
    "/cashouts": {
      total: 1,
      cashouts: [
        { id: CASHOUT_ID, walletId: WALLET_ID, state: "PENDING", amount: "50.0000", currency: "LYD", requestedAt: "2026-12-28T09:00:00Z" },
      ],
    },
    [`/disputes/${DISPUTE_ID}/attachments`]: { attachments: [] },
    [`/disputes/${DISPUTE_ID}`]: {
      dispute: {
        id: DISPUTE_ID,
        externalDisputeRef: "DSP-1",
        attemptId: PAYMENT_ID,
        source: "MANUAL",
        status: "OPENED",
        amount: "10.0000",
        currency: "LYD",
        reasonCode: "FRAUD",
        openedAt: "2026-12-28T11:00:00Z",
        evidenceDueAt: "2027-01-05T00:00:00Z",
      },
    },
    "/disputes": {
      total: 1,
      disputes: [
        {
          id: DISPUTE_ID,
          externalDisputeRef: "DSP-1",
          attemptId: PAYMENT_ID,
          source: "MANUAL",
          status: "OPENED",
          amount: "10.0000",
          currency: "LYD",
          reasonCode: "FRAUD",
          evidenceDueAt: "2027-01-05T00:00:00Z",
        },
      ],
    },
    [`/credential-sets/${CREDENTIAL_ID}`]: {
      id: CREDENTIAL_ID,
      gatewayCode: "SADAD_GW",
      env: "LIVE",
      status: "VERIFIED",
      settlementTarget: "MERCHANT_DIRECT",
      lastVerifiedAt: "2026-12-28T08:00:00Z",
      entries: [{ key: "apiKey", type: "HEADER", isSecret: true, value: "[REDACTED]" }],
    },
    "/credential-sets": {
      total: 1,
      credentialSets: [
        { id: CREDENTIAL_ID, label: "Sadad Live Key", gatewayCode: "SADAD_GW", env: "LIVE", status: "VERIFIED", settlementTarget: "MERCHANT_DIRECT", hasSecret: true },
      ],
    },
  });
}

test("live payments table opens merchant-safe payment detail without sandbox controls", async ({ page }) => {
  await setupCommon(page);
  await page.goto("/portal/payments");
  await expect(page.getByText("PAY-LIVE-001")).toBeVisible();
  await page.getByRole("button", { name: "Open", exact: true }).first().click();
  await expect(page).toHaveURL(`/portal/payments/${PAYMENT_ID}`);
  await expect(page.getByText("Payment Details")).toBeVisible();
  await expect(page.getByText("PROV-999")).toBeVisible();
  await expect(page.getByRole("button", { name: "Simulate dispute" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Refund" })).toHaveCount(0);
  await expect(page.getByRole("tab", { name: /Inspector/i })).toHaveCount(0);
  await page.getByRole("tab", { name: /Timeline/i }).click();
  await expect(page.getByText("AUTHORIZE")).toBeVisible();
  await page.getByRole("tab", { name: /Disputes/i }).click();
  await expect(page.getByText("DSP-1")).toBeVisible();
});

test("live wallets and applications open read-only detail views with cross-links", async ({ page }) => {
  await setupCommon(page);
  await page.goto("/portal/wallets");
  await page.getByRole("button", { name: "Open", exact: true }).first().click();
  await expect(page).toHaveURL(`/portal/wallets/${WALLET_ID}`);
  await expect(page.getByText("Wallet details")).toBeVisible();
  await expect(page.getByRole("button", { name: "Top up" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Freeze" })).toHaveCount(0);

  await page.goto("/portal/applications");
  await page.getByRole("button", { name: "Open", exact: true }).first().click();
  await expect(page).toHaveURL(`/portal/applications/${APP_ID}`);
  await expect(page.getByText("shop.example")).toBeVisible();
  await expect(page.getByRole("button", { name: "Create payment link" })).toBeVisible();
});

test("live disputes, cashouts, and credentials expose read-only detail views", async ({ page }) => {
  await setupCommon(page);
  await page.goto("/portal/disputes");
  await page.getByRole("button", { name: "Open", exact: true }).first().click();
  await expect(page).toHaveURL(`/portal/disputes/${DISPUTE_ID}`);
  await expect(page.getByText("Dispute Details")).toBeVisible();
  await expect(page.getByRole("button", { name: "Open payment" })).toBeVisible();

  await page.goto("/portal/cashouts");
  await page.getByRole("button", { name: "Details", exact: true }).first().click();
  await expect(page.getByRole("dialog")).toContainText("Cash-Out Details");
  await expect(page.getByRole("dialog")).toContainText(CASHOUT_ID);

  await page.goto("/portal/credentials");
  await page.getByRole("button", { name: "Details", exact: true }).first().click();
  await expect(page.getByRole("dialog")).toContainText("[REDACTED]");
});
