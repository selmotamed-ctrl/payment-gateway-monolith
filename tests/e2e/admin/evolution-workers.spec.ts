import { expect, test } from "@playwright/test";
import { ADMIN_KEY, adminSession, seedSession } from "../fixtures";

const json = (status: number, body: unknown) => ({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
});

const WORKER = "PaymentPosterWorker";

const worker = {
    name: WORKER,
    enabled: true,
    paused: false,
    isMoneyCritical: true,
    intervalMs: 5000,
    batchSize: 100,
    concurrency: 1,
    dryRun: false,
    pausedUntil: null,
    version: 4,
    updatedAt: "2026-12-01T09:00:00.000Z",
    runtime: { running: true, ticks: 812, failures: 0, backlog: 0 },
};

const metrics = {
    summary: {
        totalWorkers: 24,
        runningWorkers: 23,
        failingWorkers: 0,
        totalBacklog: 0,
        degraded: false,
        replicaLags: [],
        expiringCerts: [],
    },
    queues: {
        outboxPending: 0,
        jobsQueued: 2,
        jobsFailed: 0,
        inboundPending: 0,
        failedNotifications: 0,
    },
};

const session = {
    ...adminSession,
    userInfo: {
        ...adminSession.userInfo,
        authoritiesMap: {
            ...adminSession.userInfo.authoritiesMap,
            "settings:read": true,
            "settings:write": true,
            "system:write": true,
        },
    },
};

let lastWorkerPut: Record<string, unknown> | null = null;
let putMode: "approval" | "blocked" = "approval";

const openWorkerEditor = async (page: import("@playwright/test").Page) => {
    await page.goto("/system/jobs-outbox?tab=workers");
    await expect(page.getByText("Runtime worker controls")).toBeVisible();
    await page.getByRole("button", { name: "Configure" }).click();
    const dialog = page.getByRole("dialog");
    await expect(dialog.getByText(`Worker · ${WORKER}`)).toBeVisible();
    return dialog;
};

test.beforeEach(async ({ page }) => {
    lastWorkerPut = null;
    putMode = "approval";
    await seedSession(page, ADMIN_KEY, session);
    await page.route("**/api/v1/admin/**", async (route) => {
        const request = route.request();
        const url = new URL(request.url());
        const path = url.pathname.replace(/^.*\/api\/v1\/admin/, "");

        if (request.method() === "PUT" && path === `/workers/v1/${WORKER}`) {
            lastWorkerPut = request.postDataJSON() as Record<string, unknown>;
            if (putMode === "blocked") {
                await route.fulfill(json(409, {
                    code: "WORKER_APPROVAL_REQUIRED",
                    message: `Disabling, pausing, or setting dry-run on money-critical worker '${WORKER}' requires maker-checker approval (set proposeApproval: true)`,
                }));
                return;
            }
            await route.fulfill(json(202, {
                pendingApproval: true,
                approvalRequestId: "apr-worker-1",
                worker: WORKER,
            }));
            return;
        }
        if (path === "/auth/me") return route.fulfill(json(200, session.userInfo));
        if (path === "/workers/v1") return route.fulfill(json(200, { workers: [worker] }));
        if (path === "/operations/metrics") return route.fulfill(json(200, metrics));
        if (path === "/system/jobs-outbox/summary") {
            return route.fulfill(json(200, {
                unpublishedOutbox: 0,
                oldestUnpublishedOutboxAt: null,
                auditOutboxQueued: 0,
                oldestAuditOutboxAt: null,
                jobs24h: { queued: 0, running: 0, succeeded: 0, failed: 0 },
                failedNotifications: 0,
                ledger: { shardsBehind: 0, maxPendingLines: "0", failedShards: 0 },
            }));
        }
        if (path === "/sandbox/sync") {
            return route.fulfill(json(200, { audits: [], safeTables: ["platform_settings", "config_definitions"] }));
        }
        return route.fulfill(json(200, {}));
    });
});

test("pause window, batch, concurrency and dry-run are submitted as an approval", async ({ page }) => {
    const dialog = await openWorkerEditor(page);

    await dialog.getByLabel("Batch size").fill("250");
    await dialog.getByLabel("Concurrency").fill("4");
    await dialog.getByRole("switch", { name: "Dry run" }).click();
    await dialog.getByRole("textbox", { name: "Pause until (UTC, optional)" }).fill("2026-12-03");
    await dialog.getByRole("textbox", { name: "Pause until (UTC, optional)" }).press("Enter");
    await dialog.getByRole("combobox", { name: "Time (UTC)" }).click();
    await page.getByRole("option", { name: "10:00" }).click();
    await dialog.getByRole("checkbox", { name: /Submit as maker-checker approval/ }).check();

    await dialog.getByRole("button", { name: "Save" }).click();

    await expect.poll(() => lastWorkerPut).not.toBeNull();
    expect(lastWorkerPut).toMatchObject({
        enabled: true,
        intervalMs: 5000,
        batchSize: 250,
        concurrency: 4,
        dryRun: true,
        pausedUntil: "2026-12-03T10:00:00.000Z",
        proposeApproval: true,
    });
    await expect(page.getByText(/Approval request created for money-critical worker change/)).toBeVisible();
    await expect(dialog).toBeHidden();
});

test("a money-critical change without approval shows the 409 WORKER_APPROVAL_REQUIRED error", async ({ page }) => {
    putMode = "blocked";
    const dialog = await openWorkerEditor(page);

    await dialog.getByRole("switch", { name: "Dry run" }).click();
    await dialog.getByRole("button", { name: "Save" }).click();

    await expect.poll(() => lastWorkerPut).not.toBeNull();
    expect(lastWorkerPut).toMatchObject({ dryRun: true, proposeApproval: false });
    await expect(dialog.getByText(/requires maker-checker approval/)).toBeVisible();
    await expect(dialog).toBeVisible();
});
