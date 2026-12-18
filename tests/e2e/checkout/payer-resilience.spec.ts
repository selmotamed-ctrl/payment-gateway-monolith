import { expect, test, type Page } from "@playwright/test";
import { noHorizontalOverflow } from "../fixtures";

const json = (status: number, body: unknown) => ({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
});

const summary = {
    summary: {
        linkKey: "test-key",
        merchantTradeName: "Acme Store",
        merchantName: "Acme Store",
        title: "Invoice 1001",
        description: "Test payment",
        amount: "10.0000",
        currency: "LYD",
        feeBearerMode: "MERCHANT_ABSORBS",
        baseAmount: "10.0000",
        feeAmount: "0.0000",
        totalAmount: "10.0000",
        merchantAmount: "10.0000",
        splitPercent: null,
        status: "ACTIVE",
        expiresAt: new Date(Date.now() + 3_600_000).toISOString(),
        visibleRails: [
            {
                code: "EDFALI",
                displayNameEn: "Edfali",
                displayNameAr: "إدفالي",
                collectionMode: "OTP",
                currency: "LYD",
                fields: [
                    {
                        key: "phone",
                        labelEn: "Mobile Number",
                        labelAr: "رقم الهاتف",
                        inputType: "phone",
                        required: true,
                        placeholderEn: "0912345678",
                        placeholderAr: "0912345678",
                    },
                ],
                helpGuide: null,
            },
        ],
        supportConfig: { enabled: false },
        allowlistedRedirectHosts: [],
    },
};

let lastInitiate: Record<string, unknown> | null = null;
let initiateCount = 0;
const initiateKeys: unknown[] = [];

const mockPayer = async (page: Page) => {
    lastInitiate = null;
    initiateCount = 0;
    initiateKeys.length = 0;
    await page.route("**/api/v1/pay/**", async (route) => {
        const request = route.request();
        const url = new URL(request.url());
        const path = url.pathname.replace(/^.*\/api\/v1\/pay/, "");

        if (request.method() === "POST" && path === "/test-key/initiate") {
            initiateCount += 1;
            lastInitiate = request.postDataJSON() as Record<string, unknown>;
            initiateKeys.push((lastInitiate as Record<string, unknown>).idempotencyKey);
            await route.fulfill(json(200, {
                attemptId: "attempt-1",
                reference: "REF-1001",
                status: "AWAITING_CUSTOMER",
                clientAction: {
                    kind: "SHOW_OTP_FORM",
                    otp_length: 6,
                    max_attempts: 3,
                    resend_cooldown_seconds: 0,
                    expires_at: new Date(Date.now() + 120_000).toISOString(),
                    masked_phone: "••• 6789",
                },
            }));
            return;
        }
        if (path === "/test-key/logs/attempt-1") {
            await route.fulfill(json(200, {
                attemptId: "attempt-1",
                reference: "REF-1001",
                status: "CANCELLED",
                clientAction: null,
            }));
            return;
        }
        if (path === "/test-key") return route.fulfill(json(200, summary));
        return route.fulfill(json(200, {}));
    });
};

test.beforeEach(async ({ page }) => {
    await page.addInitScript(() => {
        // The payer page falls back to deterministic status polling instead of
        // EventSource, which cannot be driven reliably through mocked routes.
        Object.defineProperty(window, "EventSource", { value: undefined, configurable: true });
    });
    await mockPayer(page);
});

const useLocale = async (page: Page, locale: "en" | "ar") => {
    await page.addInitScript((value) => window.localStorage.setItem("locale-name", value), locale);
};

test("Try Another Method resets a cancelled attempt to a clean form and normalizes 00218", async ({ page }) => {
    await useLocale(page, "en");
    await page.goto("/pay/test-key");
    await expect(page.getByText("Choose Payment Method")).toBeVisible();
    await page.getByRole("radio", { name: /Edfali/ }).click();

    const phone = page.getByRole("textbox", { name: "Mobile Number" });
    await phone.fill("00218912345678");
    await expect(phone).toHaveValue("0912345678");

    await page.getByRole("button", { name: "Pay Now" }).click();
    await expect(page.getByText("Payment Cancelled")).toBeVisible();

    await expect.poll(() => lastInitiate).not.toBeNull();
    expect((lastInitiate as Record<string, unknown>).formData).toMatchObject({ phone: "0912345678" });

    await page.getByRole("button", { name: "Try Another Method" }).click();
    await expect(page.getByText("You cancelled this payment. You can try another method.")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Pay Now" })).toBeVisible();
    await expect(page.getByRole("textbox", { name: "Mobile Number" })).toBeEditable();
    const errorAlerts = page.locator(".pg-alert--danger, .pg-alert");
    await expect(errorAlerts.filter({ hasText: "Payment Cancelled" })).toHaveCount(0);

    // The reset clears the attempt, so the next click is a brand-new payment intent.
    await page.getByRole("button", { name: "Pay Now" }).click();
    await expect.poll(() => initiateCount).toBe(2);
    expect((lastInitiate as Record<string, unknown>).formData).toMatchObject({ phone: "0912345678" });
    expect(initiateKeys[0]).not.toEqual(initiateKeys[1]);
});

test("the hosted return page renders the outcome from attempt_token", async ({ page }) => {
    await useLocale(page, "en");
    await page.route("**/api/v1/return/**", (route) =>
        route.fulfill(json(200, {
            data: {
                attemptId: "attempt-1",
                reference: "REF-STATUS-7788",
                status: "SUCCEEDED",
            },
        })),
    );

    await page.goto("/pay/status?attempt_token=tok_status_1&reference=REF-STATUS-7788");
    await expect(page.getByText("Payment Complete")).toBeVisible();
    await expect(page.getByText("Succeeded", { exact: true })).toBeVisible();
    await expect(page.getByText("REF-STATUS-7788")).toBeVisible();
    await expect(page.getByText("You can close this page and return to the merchant.")).toBeVisible();
    expect(await noHorizontalOverflow(page)).toBe(true);
});

test("the Arabic payer surface has no corrupted strings", async ({ page }) => {
    await useLocale(page, "ar");
    await page.goto("/pay/test-key");

    await expect(page.getByText("اختر طريقة الدفع")).toBeVisible();
    await expect(page.getByRole("button", { name: "ادفع الآن" })).toBeVisible();

    const body = await page.locator("body").innerText();
    expect(body).not.toContain("\uFFFD");
    expect(body).not.toMatch(/\?{3,}/);
    expect(body).not.toMatch(/(?:Ã|Â|Ø|Ù)[\u0080-\u00FF]/);
});

test("the payer surface keeps no horizontal overflow on a phone", async ({ page }) => {
    await useLocale(page, "en");
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/pay/test-key");
    await expect(page.getByText("Choose Payment Method")).toBeVisible();
    expect(await noHorizontalOverflow(page)).toBe(true);
});
