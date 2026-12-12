import { expect, test, type Page } from "@playwright/test";
import { MERCHANT_KEY, merchantSession, seedSession } from "../fixtures";

const json = (status: number, body: unknown) => ({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
});

const SCREEN = "SCR-1";

const sseFrame = (status: string) =>
    `data: ${JSON.stringify({
        screen: {
            screenCode: SCREEN,
            merchantName: "Acme Store",
            linkKey: "pl_pos_live_1",
            amount: "25.0000",
            currency: "LYD",
            railCode: "EDFALI",
            status,
            reference: "REF-POS-1001",
            updatedAt: new Date().toISOString(),
            expiresAt: new Date(Date.now() + 120_000).toISOString(),
        },
    })}\n\n`;

const mockApi = async (page: Page) => {
    const calls: { cancel: Record<string, unknown> | null } = { cancel: null };
    let streamRequests = 0;
    await seedSession(page, MERCHANT_KEY, merchantSession);
    await page.route("**/api/v1/merchant/**", async (route) => {
        const request = route.request();
        const url = new URL(request.url());
        const path = url.pathname.replace(/^.*\/api\/v1\/merchant/, "");

        if (path === `/pos/screens/${SCREEN}/stream`) {
            streamRequests += 1;
            if (streamRequests > 1) {
                // End the reconnect without a frame so a cancelled screen is not overwritten.
                await route.fulfill({ status: 204, body: "" });
                return;
            }
            await route.fulfill({
                status: 200,
                contentType: "text/event-stream",
                headers: { "cache-control": "no-cache" },
                body: sseFrame("AWAITING_CUSTOMER"),
            });
            return;
        }
        if (request.method() === "POST" && path === `/pos/screens/${SCREEN}/cancel`) {
            calls.cancel = (request.postDataJSON() as Record<string, unknown> | null) ?? {};
            await route.fulfill(json(200, { cancelled: true, screenCode: SCREEN }));
            return;
        }
        return route.fulfill(json(200, {}));
    });
    return calls;
};

test("the POS screen renders the live QR, countdown and rail and cancels the payment", async ({ page }) => {
    const calls = await mockApi(page);
    await page.goto(`/portal/pos/screen/${SCREEN}`);

    await expect(page.getByRole("heading", { name: "POS Screen" })).toBeVisible();
    await expect(page.getByText("Acme Store").first()).toBeVisible();
    await expect(page.getByText(/25\.000/).first()).toBeVisible();
    await expect(page.getByText("EDFALI", { exact: true }).first()).toBeVisible();
    await expect(page.getByRole("img", { name: "QR code" })).toBeVisible();
    await expect(page.getByText(/^\d{2}:\d{2}$/).first()).toBeVisible();

    const cancel = page.getByRole("button", { name: "Cancel payment" }).first();
    await expect(cancel).toBeVisible();
    await cancel.click();

    const confirm = page.getByRole("alertdialog");
    await expect(confirm).toBeVisible();
    await confirm.getByRole("button", { name: "Cancel payment" }).click();

    await expect.poll(() => calls.cancel).not.toBeNull();
    await expect(page.getByText("Payment cancelled")).toBeVisible();
    await expect(page.getByText("Cancelled", { exact: true }).first()).toBeVisible();
});
