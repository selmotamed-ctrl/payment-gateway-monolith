import { expect, test } from "@playwright/test";
import { ADMIN_KEY, adminSession, seedSession } from "../fixtures";

const json = (status: number, body: unknown) => ({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
});

const ATTEMPT_ID = "01a2667e-55bd-7294-8b37-778a3bb850a1";
const MERCHANT = { id: "merchant-1", tradeName: "Acme Store", legalName: "Acme Store LLC" };
const APPLICATION = { id: "app-1", name: "Acme Store" };
const RAIL = { id: "rail-1", code: "edfali", nameEn: "Edfali", nameAr: null };
const GATEWAY = { id: "gateway-1", code: "edfali", name: "Edfali" };

const row = {
    id: ATTEMPT_ID,
    createdAt: "2026-12-13T09:00:00.000Z",
    status: "SUCCEEDED",
    requestedAmount: "25.0000",
    currency: "LYD",
    merchantId: MERCHANT.id,
    merchant: MERCHANT,
    applicationId: APPLICATION.id,
    application: APPLICATION,
    railId: RAIL.id,
    rail: RAIL,
    gatewayId: GATEWAY.id,
    gateway: GATEWAY,
    reference: "PAY-INSPECT-1",
    gatewayReference: "GW-1",
    providerReference: "PRV-1",
    networkReference: null,
    ledgerEntryId: null,
    hasOpenCase: false,
    inquiryEligible: true,
    redactedFields: [],
};

const detail = {
    gatewaySupportsStatusCheck: true,
    inquiryEligibility: { eligible: false, reason: "terminal" },
    attempt: {
        id: ATTEMPT_ID,
        reference: "PAY-INSPECT-1",
        createdAt: "2026-12-13T09:00:00.000Z",
        updatedAt: "2026-12-13T09:00:05.000Z",
        terminalAt: "2026-12-13T09:00:05.000Z",
        expiresAt: "2026-12-13T09:15:00.000Z",
        nextCheckAt: null,
        status: "SUCCEEDED",
        substatus: null,
        env: "LIVE",
        mode: "REDIRECT",
        subMode: null,
        currency: "LYD",
        feeBearer: "MERCHANT",
        settlementTarget: "WALLET",
        merchantId: MERCHANT.id,
        applicationId: APPLICATION.id,
        ledgerEntryId: null,
        providerReference: "PRV-1",
        networkReference: null,
        gatewayReference: "GW-1",
        requestedAmount: "25.0000",
        surchargeAmount: "0.0000",
        totalChargedAmount: "25.0000",
        settledAmount: "25.0000",
        gatewayFeeAmount: "0.2500",
        platformCommissionAmount: "0.5000",
        netMerchantAmount: "24.2500",
        otpAttempts: 0,
        pointOfNoReturn: true,
        customerFieldsMasked: {},
        link: { id: "link-1", key: "pl_inspect" },
    },
    merchant: MERCHANT,
    application: { ...APPLICATION, status: "ACTIVE" },
    rail: RAIL,
    gateway: GATEWAY,
    stepLogs: [],
    inboundEvents: [],
    attemptGroup: null,
    operatorCases: [],
    disputes: [],
    adjustments: [],
    redactedFields: [],
};

test.beforeEach(async ({ page }) => {
    await seedSession(page, ADMIN_KEY, adminSession);
    await page.route("**/api/v1/admin/**", async (route) => {
        const path = new URL(route.request().url()).pathname;
        if (path.endsWith("/transactions/summary")) {
            return route.fulfill(json(200, { total24h: 1, settled24h: 1, inFlight24h: 0, failed24h: 0, escalated24h: 0 }));
        }
        if (path === "/api/v1/admin/transactions") {
            return route.fulfill(json(200, { transactions: [row], total: 1, page: 1, pageSize: 25 }));
        }
        if (path === `/api/v1/admin/attempts/${ATTEMPT_ID}`) {
            return route.fulfill(json(200, detail));
        }
        return route.fulfill(json(200, {}));
    });
});

test("Inspect on a payment attempt opens the transaction drawer", async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));

    await page.goto("/transactions");
    await expect(page.getByRole("heading", { name: "Transactions" })).toBeVisible();

    await page.getByRole("button", { name: "Inspect" }).first().click();

    // Before the fix the detail request returned 200 but the drawer block was never created.
    const drawer = page.locator(".pg-slideover");
    await expect(drawer).toBeVisible();
    await expect(drawer.getByRole("heading", { name: "Transaction detail" })).toBeVisible();
    await expect(drawer.getByText("PAY-INSPECT-1").first()).toBeVisible();
    await expect(drawer.getByText("Acme Store").first()).toBeVisible();
    expect(errors).toEqual([]);
});
