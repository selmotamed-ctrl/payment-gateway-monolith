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
        if (path.endsWith("/inbound-events/event-1")) {
            return route.fulfill(json(200, { id: "event-1", gateway: GATEWAY, channelId: "channel-1", env: "LIVE", verified: true, attemptId: ATTEMPT_ID, receivedAt: row.createdAt }));
        }
        const link = {
            ...detail.attempt.link,
            title: null,
            description: null,
            application: { ...APPLICATION, status: "ACTIVE" },
            merchant: MERCHANT,
            walletId: "wallet-1",
            wallet: { id: "wallet-1", currency: "LYD", status: "ACTIVE" },
            amount: "25.0000",
            currency: "LYD",
            feeBearer: "MERCHANT_ABSORBS",
            infiniteUse: false,
            railWhitelist: null,
            splitRatio: null,
            env: "LIVE",
            redirectUrl: null,
            state: "COMPLETED",
            useCount: 1,
            confirmedCount: 1,
            activeLockedCount: 0,
            expiresAt: null,
            createdAt: row.createdAt,
            updatedAt: row.createdAt,
        };
        if (path.endsWith("/payment-links/link-1")) {
            return route.fulfill(json(200, { paymentLink: link }));
        }
        if (path.endsWith("/payment-links")) {
            const search = new URL(route.request().url()).searchParams.get("search");
            const matchedAttempt = search === row.reference ? { id: row.id, reference: row.reference } : undefined;
            return route.fulfill(json(200, { paymentLinks: [{ ...link, matchedAttempt }], total: 1 }));
        }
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

test("a payment attempt opens a reloadable detail with its payment link", async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.goto("/transactions");
    await page.getByRole("button", { name: "Inspect" }).first().click();
    await expect(page).toHaveURL(new RegExp("/transactions/" + ATTEMPT_ID));
    await page.reload();
    await expect(page.getByText("Acme Store").first()).toBeVisible();
    await page.getByRole("button", { name: "pl_inspect" }).click();
    await expect(page).toHaveURL(/payment-links\/link-1/);
    await page.getByRole("button", { name: "PAY-INSPECT-1" }).click();
    await expect(page).toHaveURL(new RegExp("/transactions/" + ATTEMPT_ID));
    expect(errors).toEqual([]);
});

test("reference search and legacy webhook links use separate pages", async ({ page }) => {
    const lookup = page.waitForRequest(request => request.url().includes("/payment-links?") && request.url().includes("search=PAY-INSPECT-1"));
    await page.goto("/payment-links");
    await page.getByPlaceholder("Search", { exact: true }).first().fill(row.reference);
    await expect(page.getByRole("button", { name: "pl_inspect" })).toBeVisible();
    await lookup;
    await page.getByRole("button", { name: /Payment attempt.*PAY-INSPECT-1/ }).click();
    await expect(page).toHaveURL(new RegExp("/transactions/" + ATTEMPT_ID));
    await page.goto("/transactions?tab=inbound");
    await expect(page).toHaveURL(/inbound-webhooks$/);
    await expect(page.getByRole("heading", { level: 1, name: "Inbound webhooks" })).toBeVisible();
});

test("a webhook opens its matched attempt and preserves browser history", async ({ page }) => {
    await page.goto("/inbound-webhooks/event-1");
    await page.getByRole("button", { name: "Open payment attempt" }).first().click();
    await expect(page).toHaveURL(new RegExp("/transactions/" + ATTEMPT_ID));
    await page.goBack();
    await expect(page.getByText("Signature verified")).toBeVisible();
});

test("restricted attempts keep amounts and provider references hidden", async ({ page }) => {
    await page.route("**/attempts/" + ATTEMPT_ID, route => route.fulfill(json(200, {
        ...detail, redactedFields: ["amounts", "providerReference", "gatewayReference", "networkReference", "ledgerEntryId"],
    })));
    await page.goto("/transactions?open=" + ATTEMPT_ID);
    await expect(page.getByText("Restricted", { exact: true }).first()).toBeVisible();
    await expect(page.getByText("PRV-1")).toHaveCount(0);
    await expect(page.getByText("25.000", { exact: true })).toHaveCount(0);
});

test("an unknown payment link never displays the first unrelated row", async ({ page }) => {
    await page.goto("/payment-links/missing");
    await expect(page.getByText("Payment link not found")).toBeVisible();
    await expect(page.getByText("pl_inspect")).toHaveCount(0);
});

test("financials show four-place net revenue and separate confirmation rates", async ({ page }) => {
    await page.route("**/api/v1/admin/attempts/*", route => route.fulfill(json(200, {
        ...detail,
        attempt: {
            ...detail.attempt, gatewayFeeAmount: "0.3000", platformCommissionAmount: "0.7500",
            confirmationIncome: "0.7500", confirmationCost: "0.3000", currentNetRevenue: "0.4500",
        },
    })));
    await page.goto(`/transactions/${ATTEMPT_ID}?tab=financials`);
    await expect(page.getByText("Platform earnings", { exact: true })).toBeVisible();
    await expect(page.getByText("60.00%", { exact: true })).toBeVisible();
    await expect(page.getByText("1.80%", { exact: true })).toBeVisible();
    await expect(page.locator(".pg-money").filter({ hasText: "0.4500" }).first()).toBeVisible();
});

test("profitability separates period revenue from all-time income and flags journal drift", async ({ page }) => {
    await page.route("**/api/v1/admin/finance/profitability**", route => route.fulfill(json(200, {
        currency: "LYD", periodNetRevenue: "0.4500", allTimePlatformIncome: "123.4123",
        netRevenue: "100.1234", journalNetRevenue: "101.2345", earningsMismatch: true,
    })));
    await page.goto("/finance/profitability");
    await expect(page.getByText("All-time platform income", { exact: true })).toBeVisible();
    await expect(page.getByText(/Sandbox balances differ/)).toBeVisible();
    for (const amount of ["0.4500", "123.4123", "100.1234", "101.2345"]) {
        await expect(page.locator(".pg-money").filter({ hasText: amount }).first()).toBeVisible();
    }
});
