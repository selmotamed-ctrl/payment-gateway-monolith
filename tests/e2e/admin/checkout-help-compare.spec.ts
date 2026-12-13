import { expect, test } from "@playwright/test";
import { ADMIN_KEY, adminSession, seedSession } from "../fixtures";

const json = (status: number, body: unknown) => ({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
});

const faq = (index: number) => ({
    q_ar: `سؤال ${index}`,
    a_ar: `جواب ${index}`,
    q_en: `Question ${index}`,
    a_en: `Answer ${index}`,
});

const value = (count: number) => ({
    enabled: true,
    show_platform_contact: true,
    show_merchant_contact: false,
    support_phone: "+218910000000",
    support_whatsapp: "",
    support_email: "support@example.com",
    working_hours_ar: "9-5",
    working_hours_en: "9-5",
    faq_items: Array.from({ length: count }, (_, index) => faq(index + 1)),
});

test.beforeEach(async ({ page }) => {
    await seedSession(page, ADMIN_KEY, adminSession);
    // The router probes `/auth/me` before mounting a protected page; answer it (and anything else)
    // so the stored test session is not treated as expired by the real backend.
    await page.route("**/api/v1/admin/**", async (route) => {
        await route.fulfill(json(200, {}));
    });
    await page.route("**/api/v1/admin/settings/checkout-support", async (route) => {
        if (route.request().method() !== "GET") return route.fulfill(json(200, { ok: true }));
        await route.fulfill(json(200, {
            key: "checkout_support",
            value: value(3),
            version: 3,
            updatedAt: "2026-12-13T09:00:00.000Z",
        }));
    });
    await page.route("**/api/v1/admin/settings/checkout-support/history", async (route) => {
        await route.fulfill(json(200, {
            versions: [
                {
                    id: "version-3",
                    version: 3,
                    valueJson: value(3),
                    effectiveFrom: "2026-12-13T09:00:00.000Z",
                    createdAt: "2026-12-13T09:00:00.000Z",
                    updatedAt: "2026-12-13T09:00:00.000Z",
                },
                {
                    id: "version-2",
                    version: 2,
                    valueJson: value(2),
                    effectiveFrom: "2026-12-12T09:00:00.000Z",
                    createdAt: "2026-12-12T09:00:00.000Z",
                    updatedAt: "2026-12-12T09:00:00.000Z",
                },
            ],
        }));
    });
    await page.route("**/api/v1/admin/settings/checkout-support/summary", async (route) => {
        await route.fulfill(json(200, {
            summary: {
                enabled: true,
                showPlatformContact: true,
                showMerchantContact: false,
                faqItems: 3,
                channelCount: 2,
                channels: ["PHONE", "EMAIL"],
                versions: 2,
                currentVersion: 3,
                updatedAt: "2026-12-13T09:00:00.000Z",
                effectiveFrom: "2026-12-13T09:00:00.000Z",
                futureEffective: false,
            },
        }));
    });
});

test("compare with current shows the added FAQ as diff rows, never raw JSON", async ({ page }) => {
    await page.goto("/settings/checkout-help");
    await expect(page.getByRole("heading", { name: "Checkout Help" })).toBeVisible();

    await page.getByRole("button", { name: "Compare with current" }).click();

    const compare = page.locator(".pg-json-diff").first();
    await expect(compare).toBeVisible();
    // The third FAQ exists only in the current version: every leaf is an added row.
    await expect(compare.getByText("Added").first()).toBeVisible();
    await expect(compare.getByText("Faq Items · #3 · Q En")).toBeVisible();
    await expect(compare.getByText("Question 3")).toBeVisible();
    // The previous implementation flattened the array into a JSON string.
    await expect(page.locator("body")).not.toContainText('[{"q_ar"');
});
