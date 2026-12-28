import { readFile } from "node:fs/promises";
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

for (const plane of ["LIVE", "SANDBOX"]) {
    test(`${plane} keeps OTP resumable until the same attempt is confirmed`, async ({ page }) => {
        await useLocale(page, "en");
        let started = false;
        let confirmed = false;
        const action = {
            kind: "SHOW_OTP_FORM", otp_length: 4, max_attempts: 3, resend_cooldown_seconds: 60,
            expires_at: new Date(Date.now() + 600_000).toISOString(),
        };
        const snapshot = () => ({
            attemptId: "challenge", reference: "REF-OTP", amount: "10.0000", currency: "LYD",
            status: confirmed ? "SUCCEEDED" : "AWAITING_CUSTOMER", clientAction: confirmed ? null : action,
        });
        await page.route("**/api/v1/pay/test-key", route => route.fulfill(json(200, { summary: {
            ...summary.summary, env: plane, executionPlane: plane, testMode: plane === "SANDBOX",
            canPay: !started, unavailabilityReason: started ? "PAYMENT_IN_PROGRESS" : null,
        } })));
        await page.route("**/test-key/initiate", route => {
            expect(started).toBe(false);
            started = true;
            // Exercise the old, contradictory INITIATE response as well as the fixed contract.
            return route.fulfill(json(200, { ...snapshot(), status: plane === "LIVE" ? "SUCCEEDED" : "AWAITING_CUSTOMER" }));
        });
        await page.route("**/test-key/logs/challenge", route => route.fulfill(json(200, snapshot())));
        await page.route("**/test-key/logs/challenge/confirm", route => {
            if (route.request().postDataJSON().otp === "0000") {
                return route.fulfill(json(200, { ...snapshot(), canonicalError: "RETRYABLE_OTP", otpAttempts: 1 }));
            }
            expect(route.request().postDataJSON().otp).toBe("1234");
            confirmed = true;
            return route.fulfill(json(200, snapshot()));
        });
        await page.goto("/pay/test-key");
        await page.getByRole("radio").first().click();
        await page.getByRole("textbox").fill("0912345678");
        await page.locator(".payer-entry > button").first().click();
        const code = page.locator('[autocomplete="one-time-code"]');
        await expect(code).toBeVisible();
        await expect(page.locator(".payer-success")).toHaveCount(0);
        await page.reload();
        await expect(code).toBeVisible();
        await expect(page.getByRole("button", { name: /PDF/ })).toHaveCount(0);
        await code.fill("0000");
        await code.press("Enter");
        await expect(page.getByText("Invalid Code").first()).toBeVisible();
        await expect(page.getByText(/Attempts Remaining.*2/)).toBeVisible();
        await expect(page.locator(".payer-success")).toHaveCount(0);
        await code.fill("1234");
        await code.press("Enter");
        await expect(page.locator(".payer-success")).toBeVisible();
        expect(confirmed).toBe(true);
        await expect(page.getByRole("button", { name: /PDF/ })).toBeVisible();
    });
}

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
    await page.getByRole("radio").first().click();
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

for (const locale of ["en", "ar"] as const) {
    test(`continuous typing retains the original input and caret in ${locale}`, async ({ page }) => {
        await page.setViewportSize({ width: 360, height: 640 });
        await useLocale(page, locale);
        await page.goto("/pay/test-key");
        await page.getByRole("radio").first().click();
        const field = page.getByRole("textbox").first();
        await field.click();
        const node = await field.elementHandle();
        for (const digit of "0912345678") {
            await page.keyboard.type(digit);
            await page.evaluate(() => new Promise(resolve => requestAnimationFrame(resolve)));
            expect(await node!.evaluate(el => el.isConnected && el === document.activeElement)).toBe(true);
        }
        await field.evaluate((el: HTMLInputElement) => el.setSelectionRange(3, 5));
        await page.keyboard.type("56");
        await expect(field).toHaveValue("0915645678");
        expect(await field.evaluate((el: HTMLInputElement) => el.selectionStart)).toBe(5);
    });
}

test("a lost initiation response keeps payment locked across reloads", async ({ page }) => {
    await useLocale(page, "en");
    await page.route("**/test-key/initiate", route => route.abort("failed"));
    await page.goto("/pay/test-key");
    await page.getByRole("radio").click();
    await page.getByRole("textbox").fill("0912345678");
    await page.getByRole("button", { name: /Pay Now/ }).click();
    await expect(page.getByText(/Payment status is uncertain/)).toBeVisible();
    await page.reload();
    await expect(page.getByText(/Payment status is uncertain/)).toBeVisible();
    await expect(page.getByRole("radio")).toHaveCount(0);
});

test("last method reveals the field and protects the draft across language and method changes", async ({ page }) => {
    await useLocale(page, "en");
    await page.setViewportSize({ width: 320, height: 568 });
    const visibleRails = Array.from({ length: 10 }, (_, i) => ({
        ...summary.summary.visibleRails[0], code: "method" + i, displayNameEn: "Wallet " + i,
    }));
    await page.route("**/api/v1/pay/test-key", route => route.fulfill(json(200, { summary: { ...summary.summary, visibleRails } })));
    await page.goto("/pay/test-key");
    await page.getByRole("radio").last().click();
    const input = page.getByRole("textbox");
    await expect(input).toBeInViewport({ ratio: 1 });
    await expect(input).not.toBeFocused();
    await input.fill("0912345678");
    await page.getByRole("button", { name: "العربية" }).click();
    await expect(input).toHaveValue("0912345678");
    await expect(input).toHaveAccessibleName("رقم الهاتف");
    await page.getByRole("button", { name: "English" }).click();
    const change = page.getByRole("button", { name: "Change payment method" });
    await change.click();
    await page.getByRole("button", { name: "Keep method" }).click();
    await expect(input).toHaveValue("0912345678");
    await change.click();
    await change.click();
    await page.getByRole("radio").first().click();
    await expect(input).toHaveValue("");
    expect(await noHorizontalOverflow(page)).toBe(true);
});

test("invalid submission guides focus to the first invalid control", async ({ page }) => {
    await useLocale(page, "en");
    await page.goto("/pay/test-key");
    await page.getByRole("radio").click();
    await page.getByRole("button", { name: /Pay Now/ }).click();
    await expect(page.getByRole("textbox")).toBeFocused();
    expect(initiateCount).toBe(0);
});

test("selected method uses its own charge and payer share, and resumed logs override estimates", async ({ page }) => {
    await useLocale(page, "en");
    const visibleRails = ["10.1000", "10.5000"].map((totalCharged, i) => ({
        ...summary.summary.visibleRails[0], code: "rail" + i,
        fee: { totalCharged, payerSurcharge: i ? "0.5000" : "0.1000" },
    }));
    await page.route("**/api/v1/pay/test-key", route => route.fulfill(json(200, { summary: {
        ...summary.summary, visibleRails, feeBearerMode: "SPLIT", splitPercent: "50", totalAmount: "10.1000",
    } })));
    await page.goto("/pay/test-key");
    await expect(page.getByText("Amount before fees")).toBeVisible();
    await page.getByRole("radio").last().click();
    await expect(page.locator(".payer-total")).toContainText("10.500 LYD");
    await expect(page.locator(".payer-summary")).toContainText("0.500");
    await expect(page.getByRole("button", { name: /Pay Now/ })).toContainText("10.500 LYD");
    await page.evaluate(() => sessionStorage.setItem("PG:CHECKOUT:ATTEMPT:test-key", "saved"));
    await page.route("**/logs/saved", route => route.fulfill(json(200, {
        attemptId: "saved", status: "SUCCEEDED", amount: "10.3500", currency: "LYD", reference: "REF-1",
    })));
    await page.reload();
    await expect(page.locator(".payer-paid")).toHaveText("10.350 LYD");
});

// Set CHECKOUT_CAPTURES to an output directory to collect the 32 review images.
for (const locale of ["en", "ar"] as const) {
    for (const width of [360, 1280]) {
        test(`payer journey review · ${locale} · ${width}`, async ({ page }) => {
            test.setTimeout(30000);
            await page.setViewportSize({ width, height: 800 });
            await page.emulateMedia({ reducedMotion: "reduce" });
            await useLocale(page, locale);
            const capture = async (state: string) => {
                await page.evaluate(() => document.fonts.ready.then(() => true));
                expect(await noHorizontalOverflow(page)).toBe(true);
                if (process.env.CHECKOUT_CAPTURES) {
                    await page.screenshot({
                        path: `${process.env.CHECKOUT_CAPTURES}/${locale}-${width}-${state}.png`,
                        fullPage: true, animations: "disabled",
                    });
                }
            };
            const expires_at = new Date(Date.now() + 600000).toISOString();
            const otp = { kind: "SHOW_OTP_FORM", otp_length: 6, max_attempts: 3, expires_at, resend_cooldown_seconds: 0 };
            const qr = { kind: "SHOW_QR_OR_CODE", qr_payload: "fixture", pay_code: "123456", expires_at,
                instructions_ar: "امسح الرمز باستخدام تطبيق المصرف.", instructions_en: "Scan with your banking app." };
            let clientAction: typeof otp | typeof qr = otp;
            const snapshot = () => ({ attemptId: "review", status: "AWAITING_CUSTOMER", reference: "REF-482", clientAction });
            await page.route("**/api/v1/pay/test-key/initiate", route => route.fulfill(json(200, snapshot())));
            await page.route("**/api/v1/pay/test-key/logs/review", route => route.fulfill(json(200, snapshot())));
            await page.goto("/pay/test-key");
            const method = page.getByRole("radio").first();
            await expect(method).toBeVisible();
            await capture("initial");
            await method.click();
            const pay = page.locator(".payer-entry > button").first();
            await expect(pay).toBeVisible();
            await capture("details");
            await pay.click();
            await expect(page.locator('[aria-invalid="true"]').first()).toBeVisible();
            await capture("validation");
            await page.getByRole("textbox").fill("0912345678");
            await pay.click();
            const code = page.locator('[autocomplete="one-time-code"]');
            await expect(code).toBeVisible();
            await capture("otp");
            await code.fill("١٢٣٤٥٦");
            await expect(code).toHaveValue("123456");
            clientAction = qr;
            await page.reload();
            await expect(page.locator(".payer-task img")).toBeVisible();
            await capture("qr");
            await page.route("**/api/v1/pay/test-key/logs/review", route => route.abort());
            await page.reload();
            await expect(page.locator(".payer-task .pg-alert")).toBeVisible();
            await capture("interrupted");
            await page.route("**/api/v1/pay/test-key/logs/review", route => route.fulfill(json(200, {
                ...snapshot(), status: "SUCCEEDED", amount: "10.0000", clientAction: null,
            })));
            await page.reload();
            await expect(page.locator(".payer-success")).toBeVisible();
            await capture("receipt");
            await page.route("**/api/v1/pay/test-key", route => route.fulfill(json(200, { summary: {
                ...summary.summary, env: "SANDBOX", executionPlane: "SANDBOX", testMode: true,
                providerSource: "EMULATED_FAKE_RAILS", providerEnvironment: "EMULATOR",
                sandboxInspector: { enabled: true, mode: "OPEN_IN_SANDBOX", unlocked: true, railAccounts: [] },
            } })));
            await page.reload();
            await expect(method).toBeVisible();
            await expect(page.locator(".payer .payer-test-ribbon").first()).toBeVisible();
            await capture("sandbox");
        });
    }
}

test("a provider success racing a cancellation shows a receipt without offering another payment", async ({ page }) => {
    await useLocale(page, "en");
    const snapshot = {
        attemptId: "push", reference: "REF-482", status: "AWAITING_CUSTOMER",
        clientAction: {
            kind: "SHOW_PUSH_OR_TRANSFER", cancel_supported: true, payment_reference: "REF-482",
            wallet_hint: "Wallet", destination_account: "Demo", instructions_en: "Approve in the app",
            instructions_ar: "وافق في التطبيق", proof_upload_allowed: false,
            expires_at: new Date(Date.now() + 600000).toISOString(),
        },
    };
    await page.route("**/test-key/initiate", route => route.fulfill(json(200, snapshot)));
    await page.route("**/logs/push", route => route.fulfill(json(200, snapshot)));
    await page.route("**/logs/push/cancel", route => route.fulfill(json(200, { attemptId: "push", status: "SUCCEEDED" })));
    await page.goto("/pay/test-key");
    await page.getByRole("radio").click();
    await page.getByRole("textbox").fill("0912345678");
    await page.getByRole("button", { name: /Pay Now/ }).click();
    await page.getByRole("button", { name: "Cancel" }).click();
    await expect(page.locator(".payer-success")).toBeVisible();
    await expect(page.getByRole("button", { name: "Try Another Method" })).toHaveCount(0);
});

test("method search matches either language and code, clears and navigates the filtered rows", async ({ page }) => {
    await useLocale(page, "en");
    const visibleRails = [
        summary.summary.visibleRails[0],
        { ...summary.summary.visibleRails[0], code: "LOCAL_2", displayNameEn: "Wallet 2", displayNameAr: "محفظة ٢" },
        { ...summary.summary.visibleRails[0], code: "LOCAL_3", displayNameEn: "Wallet 3", displayNameAr: "محفظة ٣" },
    ];
    await page.route("**/api/v1/pay/test-key", route => route.fulfill(json(200, { summary: { ...summary.summary, visibleRails } })));
    await page.goto("/pay/test-key");
    const search = page.getByRole("searchbox");
    await search.pressSequentially("ادفالي");
    await expect(search).toBeFocused();
    await expect(page.getByRole("radio")).toHaveCount(1);
    await search.fill("local ٢");
    await expect(page.getByRole("radio")).toHaveAccessibleName(/Wallet 2/);
    await search.fill("unavailable");
    await expect(page.getByText(/No matching methods/)).toBeVisible();
    await search.press("Escape");
    await expect(page.getByRole("radio")).toHaveCount(3);
    await search.fill("wallet");
    await page.getByRole("radio").first().press("ArrowDown");
    await expect(page.getByRole("radio").last()).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.getByRole("radio")).toHaveAccessibleName(/Wallet 3/);
    await expect(search).toHaveCount(0);
});

for (const sandbox of [false, true]) {
    test(`verified PDF receipt for ${sandbox ? "Arabic sandbox" : "English live"}`, async ({ page }) => {
        await useLocale(page, sandbox ? "ar" : "en");
        await page.addInitScript(() => sessionStorage.setItem("PG:CHECKOUT:ATTEMPT:test-key", "paid"));
        await page.route("**/api/v1/pay/test-key", route => route.fulfill(json(200, { summary: {
            ...summary.summary, testMode: sandbox, merchantTradeName: sandbox ? "مكتبة الزيتون" : "Olive Books",
        } })));
        const payment = { status: "SUCCEEDED", attemptId: "paid", amount: "11.2500", reference: "REF-482", currency: "LYD" };
        await page.route("**/logs/paid", route => route.fulfill(json(200, payment)));
        if (sandbox) {
            await page.route("**/api/v1/return/**", route => route.fulfill(json(200, payment)));
            await page.goto("/pay/status?attempt_token=fixture");
        } else {
            await page.goto("/pay/test-key");
        }
        const button = page.getByRole("button", { name: /PDF/ });
        const pending = page.waitForEvent("download");
        await button.click();
        const download = await pending;
        expect(download.suggestedFilename()).toBe(sandbox ? "test-payment-receipt.pdf" : "payment-receipt.pdf");
        const path = await download.path();
        const data = await readFile(path);
        const source = data.toString("latin1");
        expect(source.startsWith("%PDF-1.4")).toBe(true);
        const offset = Number(source.match(/startxref\n(\d+)\n%%EOF/)?.[1]);
        expect(source.slice(offset, offset + 4)).toBe("xref");
        const start = data.indexOf(Buffer.from([255, 216, 255]));
        const end = data.indexOf(Buffer.from([255, 217]), start);
        expect(start).toBeGreaterThan(0);
        expect(end).toBeGreaterThan(start);
        if (process.env.CHECKOUT_CAPTURES) await download.saveAs(`${process.env.CHECKOUT_CAPTURES}/${download.suggestedFilename()}`);
        await page.route("**/logs/paid", route => route.fulfill(json(200, { ...payment, status: "REFUNDED" })));
        const unexpected: string[] = [];
        page.on("download", event => unexpected.push(event.suggestedFilename()));
        await button.click();
        await expect(page.getByText(/Could not download|تعذّر تنزيل/).first()).toBeVisible();
        expect(unexpected).toEqual([]);
    });
}

test("unavailable link states hide payment rails and show calm guidance", async ({ page }) => {
    await useLocale(page, "en");
    const cases: Array<[string, string, RegExp]> = [
        ["PAYMENT_IN_PROGRESS", "ACTIVE", /A payment is currently in progress/],
        ["UNKNOWN_IN_PROGRESS", "ACTIVE", /A payment is being confirmed/],
        ["LINK_COMPLETED", "COMPLETED", /This link has already been paid/],
        ["WALLET_FROZEN", "FROZEN", /Payments are temporarily paused/],
        ["MERCHANT_SUSPENDED", "SUSPENDED", /Payments are paused for this store/],
        ["APPLICATION_SUSPENDED", "SUSPENDED", /This checkout is temporarily unavailable/],
    ];
    for (const [reason, entityStatus, expected] of cases) {
        await page.route("**/api/v1/pay/test-key", route =>
            route.fulfill(json(200, {
                summary: {
                    ...summary.summary,
                    canPay: false,
                    unavailabilityReason: reason,
                    entityStatus,
                    visibleRails: [],
                },
            })),
        );
        await page.goto("/pay/test-key");
        await expect(page.getByText(expected)).toBeVisible();
        await expect(page.getByRole("radio")).toHaveCount(0);
        await expect(page.getByText(/Payment status is uncertain/)).toHaveCount(0);
    }
});

test("409 PAYMENT_IN_PROGRESS on initiate shows calm in-progress screen, not uncertain error", async ({ page }) => {
    await useLocale(page, "en");
    await page.route("**/api/v1/pay/test-key/initiate", route =>
        route.fulfill(json(409, {
            code: "PAYMENT_IN_PROGRESS",
            message: "Another payment is currently in progress for this link",
            reference: "PA-MY5WKHBR-D2F4A46F5A",
            details: { reason: "ACTIVE_IN_PROGRESS" },
        })),
    );
    await page.goto("/pay/test-key");
    await page.getByRole("radio", { name: /Edfali/ }).click();
    await page.getByRole("textbox", { name: "Mobile Number" }).fill("0912345678");
    await page.getByRole("button", { name: /Pay Now/ }).click();
    await expect(page.getByText("A payment is currently in progress")).toBeVisible();
    await expect(page.getByText("PA-MY5WKHBR-D2F4A46F5A")).toBeVisible();
    await expect(page.getByText(/Payment status is uncertain/)).toHaveCount(0);
});

test("provider INSUFFICIENT_FUNDS failure and UNKNOWN status render tailored screens", async ({ page }) => {
    await useLocale(page, "en");
    await page.route("**/api/v1/pay/test-key/initiate", route =>
        route.fulfill(json(201, {
            attemptId: "att-declined",
            reference: "REF-DECLINE-1",
            status: "FAILED",
            canonicalError: "INSUFFICIENT_FUNDS",
            clientAction: null,
        })),
    );
    await page.goto("/pay/test-key");
    await page.getByRole("radio", { name: /Edfali/ }).click();
    await page.getByRole("textbox", { name: "Mobile Number" }).fill("0912345678");
    await page.getByRole("button", { name: /Pay Now/ }).click();
    await expect(page.getByText(/doesn't have enough balance/)).toBeVisible();

    await page.route("**/api/v1/pay/test-key/initiate", route =>
        route.fulfill(json(201, {
            attemptId: "att-unknown",
            reference: "REF-UNK-1",
            status: "UNKNOWN",
            clientAction: null,
        })),
    );
    await page.route("**/api/v1/pay/test-key/logs/att-unknown", route =>
        route.fulfill(json(200, {
            attemptId: "att-unknown",
            reference: "REF-UNK-1",
            status: "UNKNOWN",
            clientAction: null,
        })),
    );
    await page.getByRole("button", { name: "Try Another Method" }).click();
    await page.getByRole("button", { name: /Pay Now/ }).click();
    await expect(page.getByText("Confirming your payment")).toBeVisible();
    await expect(page.getByText("REF-UNK-1")).toBeVisible();
});

test("leaving a waiting OTP form sends one close with the registered view key", async ({ page }) => {
    await page.route("**/logs/attempt-1", route => route.fulfill(json(200, { attemptId: "attempt-1", status: "AWAITING_CUSTOMER" })));
    const events: Array<{ windowEvent: string; idempotencyKey: string }> = [];
    await page.route("**/logs/attempt-1/cancel", route => {
        events.push(route.request().postDataJSON());
        return route.fulfill(json(200, { attemptId: "attempt-1", status: "AWAITING_CUSTOMER" }));
    });
    await page.goto("/pay/test-key");
    await page.getByRole("radio").first().click();
    await page.getByRole("textbox").fill("0912345678");
    await page.locator(".payer-entry > button").first().click();
    await expect(page.locator('[autocomplete="one-time-code"]')).toBeVisible();
    await expect.poll(() => events.length).toBe(1);
    await page.evaluate(() => {
        window.dispatchEvent(new PageTransitionEvent("pagehide"));
        window.dispatchEvent(new PageTransitionEvent("pagehide"));
    });
    await expect.poll(() => events.map(event => event.windowEvent)).toEqual(["OPEN", "CLOSE"]);
    expect(events[1].idempotencyKey).toBe(events[0].idempotencyKey);
});

test("rejected OTP keeps the same window view key across transient AUTHORIZING state", async ({ page }) => {
    await page.addInitScript(() => {
        class FakeEventSource extends EventTarget {
            onopen: (() => void) | null = null;
            onmessage: ((event: MessageEvent) => void) | null = null;
            onerror: (() => void) | null = null;
            constructor() {
                super();
                (window as unknown as { __emitAttemptStatus?: (data: unknown) => void }).__emitAttemptStatus = (data) => {
                    this.dispatchEvent(new MessageEvent("status", { data: JSON.stringify(data) }));
                };
                queueMicrotask(() => this.onopen?.());
            }
            close() {}
        }
        Object.defineProperty(window, "EventSource", { value: FakeEventSource, configurable: true });
    });
    const action = {
        kind: "SHOW_OTP_FORM",
        otp_length: 4,
        max_attempts: 3,
        resend_cooldown_seconds: 60,
        expires_at: new Date(Date.now() + 600_000).toISOString(),
    };
    const events: Array<{ windowEvent: string; idempotencyKey: string }> = [];
    await page.route("**/api/v1/pay/test-key/initiate", route =>
        route.fulfill(json(200, { attemptId: "attempt-1", reference: "REF-1001", status: "AWAITING_CUSTOMER", clientAction: action })),
    );
    await page.route("**/logs/attempt-1", route =>
        route.fulfill(json(200, { attemptId: "attempt-1", reference: "REF-1001", status: "AWAITING_CUSTOMER", clientAction: action })),
    );
    await page.route("**/logs/attempt-1/confirm", async route => {
        await page.evaluate(() => {
            (window as unknown as { __emitAttemptStatus?: (data: unknown) => void }).__emitAttemptStatus?.({
                attemptId: "attempt-1",
                status: "AUTHORIZING",
            });
        });
        return route.fulfill(json(200, {
            attemptId: "attempt-1",
            reference: "REF-1001",
            status: "AWAITING_CUSTOMER",
            canonicalError: "RETRYABLE_OTP",
            otpAttempts: 1,
            clientAction: action,
        }));
    });
    await page.route("**/logs/attempt-1/cancel", route => {
        events.push(route.request().postDataJSON());
        return route.fulfill(json(200, { attemptId: "attempt-1", status: "AWAITING_CUSTOMER" }));
    });
    await page.goto("/pay/test-key");
    await page.getByRole("radio").first().click();
    await page.getByRole("textbox").fill("0912345678");
    await page.locator(".payer-entry > button").first().click();
    const code = page.locator('[autocomplete="one-time-code"]');
    await expect(code).toBeVisible();
    await expect.poll(() => events.map(event => event.windowEvent)).toEqual(["OPEN"]);
    await code.fill("0000");
    await code.press("Enter");
    await expect(page.getByText("Invalid Code").first()).toBeVisible();
    await expect(code).toBeVisible();
    expect(events.map(event => event.windowEvent)).toEqual(["OPEN"]);
    await page.evaluate(() => window.dispatchEvent(new PageTransitionEvent("pagehide")));
    await expect.poll(() => events.map(event => event.windowEvent)).toEqual(["OPEN", "CLOSE"]);
    expect(events[1].idempotencyKey).toBe(events[0].idempotencyKey);
});
