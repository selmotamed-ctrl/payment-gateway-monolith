import { expect, test, type Page } from "@playwright/test";
import { ADMIN_KEY, adminSession, seedSession } from "../fixtures";

const json = (status: number, body: unknown) => ({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
});

const ADJUSTMENT_ID = "0198a000-0000-7000-8000-0000000a0001";

const adjustment = {
    id: ADJUSTMENT_ID,
    type: "MANUAL_CREDIT",
    state: "EXECUTED",
    amount: "250.0000",
    currency: "LYD",
    merchantId: "mer-1",
    merchantName: "Acme Store",
    reason: "Goodwill credit for a delayed settlement",
    sourceAttemptId: null,
    sourceAttemptReference: null,
    sourceAttemptStatus: null,
    disputeId: null,
    disputeReference: null,
    disputeStatus: null,
    disputeAmount: null,
    externalDisputeRef: null,
    providerRefundRef: null,
    targetAccountType: "MERCHANT_WALLET",
    targetAccountId: "gl-1",
    reversalOfAdjustmentId: null,
    reversesAdjustmentId: null,
    reversedByAdjustmentId: null,
    approvalRequestId: "apr-old",
    approvalState: "EXECUTED",
    journalEntryId: "je-1",
    journalEntry: { refType: "ADJUSTMENT", refId: ADJUSTMENT_ID },
    draftedBySystem: false,
    reverseCommission: true,
    checkerUserId: "admin-2",
    approval: { checkerUserId: "admin-2", rejectionReason: null },
    createdAt: "2026-11-20T09:00:00.000Z",
    updatedAt: "2026-11-20T09:05:00.000Z",
    executedAt: "2026-11-20T09:05:00.000Z",
};

const REVERSE_CHECKS = [
    "Executed journal entry verified",
    "Merchant wallet impact reviewed",
    "Reversal reason documented",
    "Four-eyes reversal confirmed",
];

const summary = {
    summary: {
        totalOpen: 0,
        openAmount: "0.0000",
        executedCount: 1,
        executedAmount: "250.0000",
        byState: { EXECUTED: 1 },
        amountByState: { EXECUTED: "250.0000" },
        byType: { MANUAL_CREDIT: 1 },
        amountByType: { MANUAL_CREDIT: "250.0000" },
    },
};

const session = {
    ...adminSession,
    userInfo: {
        ...adminSession.userInfo,
        authoritiesMap: {
            ...adminSession.userInfo.authoritiesMap,
            "finance:read": true,
            "finance:write": true,
            "adjustments.propose": true,
        },
    },
};

const mockApi = async (page: Page) => {
    const calls: { reverse: Record<string, unknown> | null } = { reverse: null };
    await seedSession(page, ADMIN_KEY, session);
    await page.route("**/api/v1/admin/**", async (route) => {
        const request = route.request();
        const url = new URL(request.url());
        const path = url.pathname.replace(/^.*\/api\/v1\/admin/, "");

        if (request.method() === "POST" && path === `/adjustments/${ADJUSTMENT_ID}/reverse`) {
            calls.reverse = request.postDataJSON() as Record<string, unknown>;
            await route.fulfill(json(201, {
                approvalRequestId: "apr-reversal-1",
                adjustment: { id: "adj-reversal-1", state: "DRAFT", type: "MANUAL_DEBIT" },
            }));
            return;
        }
        if (path === `/adjustments/${ADJUSTMENT_ID}`) {
            return route.fulfill(json(200, { adjustment }));
        }
        if (path === "/adjustments/summary") return route.fulfill(json(200, summary));
        if (path === "/adjustments") {
            return route.fulfill(json(200, { adjustments: [adjustment], total: 1, page: 1, pageSize: 20 }));
        }
        return route.fulfill(json(200, {}));
    });
    return calls;
};

const confirmSafeguardIfShown = async (page: import("@playwright/test").Page) => {
    const dialog = page.getByRole("dialog").filter({ hasText: "Safety check before you continue" });
    try {
        await dialog.waitFor({ state: "visible", timeout: 1500 });
    } catch {
        return;
    }
    for (const checkbox of await dialog.getByRole("checkbox").all()) {
        await checkbox.check();
    }
    await dialog.getByRole("button", { name: "Continue" }).click();
};

test("reverses an executed adjustment through the checklist and the approval queue", async ({ page }) => {
    const calls = await mockApi(page);
    await page.goto(`/adjustments?open=${ADJUSTMENT_ID}`);

    await expect(page).toHaveURL(new RegExp(`/adjustments/${ADJUSTMENT_ID}$`));
    await expect(page.getByRole("heading", { name: /MANUAL_CREDIT/ })).toBeVisible();
    await expect(page.getByText("Acme Store").first()).toBeVisible();
    await expect(page.getByText("Executed", { exact: true }).first()).toBeVisible();
    await page.getByRole("button", { name: "Reverse adjustment" }).click();

    const dialog = page.getByRole("dialog");
    await expect(dialog.getByText("Reverse executed adjustment")).toBeVisible();
    await expect(dialog.getByText("This creates an offsetting adjustment draft and sends it to the four-eyes approval queue.")).toBeVisible();

    await dialog.getByRole("textbox", { name: "Reversal reason", exact: true }).fill("Executed against the wrong merchant wallet");
    for (const label of REVERSE_CHECKS) {
        await dialog.getByRole("checkbox", { name: label }).check();
    }
    await dialog.getByRole("button", { name: "Propose reversal" }).click();
    await confirmSafeguardIfShown(page);

    await expect.poll(() => calls.reverse).not.toBeNull();
    expect(calls.reverse).toMatchObject({
        reason: "Executed against the wrong merchant wallet",
        checklist: [
            "ORIGINAL_ENTRY_VERIFIED",
            "WALLET_BALANCE_REVIEWED",
            "REASON_DOCUMENTED",
            "REVERSAL_AUTHORIZED",
        ],
    });
    await expect(page.getByText(/Adjustment reversal proposed · apr-rev/)).toBeVisible();
    await expect(dialog).toBeHidden();
    await expect(page).toHaveURL(new RegExp(`/adjustments/${ADJUSTMENT_ID}$`));
});
