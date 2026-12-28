import { expect, test, type Page } from "@playwright/test";
import { ADMIN_KEY, adminSession, seedSession } from "../fixtures";

const json = (status: number, body: unknown) => ({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
});

const now = "2026-12-02T09:00:00.000Z";

const baseRow = (overrides: Record<string, unknown>) => ({
    id: "apr-1",
    subjectType: "WORKER_CONTROL",
    subjectId: "PaymentPosterWorker",
    domain: "OPERATIONS",
    kind: "WORKER_CONTROL_UPDATE",
    state: "PENDING_REVIEW",
    mode: "STANDARD",
    baseVersion: 4,
    makerUserId: "admin-1",
    makerName: "Deploy Admin",
    checkerName: "",
    makerReason: "Pause while the ledger index rebuilds",
    rejectionReason: null,
    riskAcceptanceNote: null,
    payloadDiff: {},
    createdAt: "2026-12-02T08:00:00.000Z",
    updatedAt: "2026-12-02T08:00:00.000Z",
    expiresAt: "2026-12-03T08:00:00.000Z",
    ratifyDueAt: null,
    expired: false,
    ageHours: 1,
    expiresInHours: 23,
    ...overrides,
});

const approvals = [
    baseRow({}),
    baseRow({
        id: "apr-flag",
        subjectType: "FEATURE_FLAG",
        subjectId: "checkout.evolution",
        domain: "PLATFORM",
        kind: "FEATURE_FLAG_UPDATE",
        makerUserId: "other-maker",
        makerName: "Another Maker",
        payloadDiff: { key: "checkout.evolution", enabled: true },
    }),
    baseRow({
        id: "apr-config",
        subjectType: "CONFIG_DEFINITION_OVERRIDE",
        subjectId: "PLATFORM:",
        domain: "PLATFORM",
        kind: "CONFIG_DEFINITION_OVERRIDE",
        payloadDiff: { key: "sla.payment.default", scopeType: "PLATFORM", value: { hours: 6 } },
    }),
    baseRow({
        id: "apr-cashout",
        subjectType: "CASHOUT_REQUEST",
        subjectId: "co-1",
        domain: "FINANCE",
        kind: "CASHOUT_REQUEST",
        payloadDiff: { decision: "APPROVE", amount: "500.0000", currency: "LYD" },
    }),
    baseRow({
        id: "apr-user",
        subjectType: "USER",
        subjectId: "01a255b3-2b0e-7b00-8a00-000000000001",
        domain: "SECURITY",
        kind: "USER_UPDATE",
        makerUserId: "security-1",
        makerName: "security@pg.dev",
        makerReason: "activate an accepted staff invitation",
        payloadDiff: {
            status: "ACTIVE",
            checklist: ["SELECTION_REVIEWED", "STATUS_IMPACT_REVIEWED"],
        },
        subjectContext: {
            contextType: "USER",
            email: "o@pg.dev",
            role: "OPERATOR",
            status: "INVITED",
            isMaker: false,
            isChecker: false,
            mfaRequired: true,
            passwordSet: true,
            invitationAccepted: true,
            authoritiesMap: { "user:read": true, "merchant:read": true },
        },
    }),
];

const detailFor = (row: Record<string, unknown>) => {
    switch (row.subjectType) {
        case "WORKER_CONTROL":
            return {
                ...row,
                canCheck: true,
                canApprove: false,
                checkBlockedReason: "SAME_MAKER",
                subjectContext: {
                    contextType: "WORKER_CONTROL",
                    id: "PaymentPosterWorker",
                    workerName: "PaymentPosterWorker",
                    enabled: true,
                    dryRun: true,
                    intervalMs: 5000,
                    batchSize: 250,
                    concurrency: 4,
                    pausedUntil: "2026-12-03T10:00:00.000Z",
                },
            };
        case "FEATURE_FLAG":
            return {
                ...row,
                canCheck: true,
                canApprove: true,
                checkBlockedReason: null,
                subjectContext: {
                    contextType: "FEATURE_FLAG",
                    id: "checkout.evolution",
                    flagKey: "checkout.evolution",
                    enabled: true,
                    description: "Evolution checkout surface",
                },
            };
        case "CONFIG_DEFINITION_OVERRIDE":
            return {
                ...row,
                canCheck: true,
                canApprove: true,
                checkBlockedReason: null,
                subjectContext: {
                    contextType: "CONFIG_DEFINITION_OVERRIDE",
                    id: "PLATFORM:",
                    configKey: "sla.payment.default",
                    scopeType: "PLATFORM",
                    scopeId: "MERCHANT-1",
                },
            };
        case "CASHOUT_REQUEST":
            return {
                ...row,
                canCheck: true,
                canApprove: true,
                checkBlockedReason: null,
                subjectContext: {
                    contextType: "CASHOUT_REQUEST",
                    id: "co-1",
                    amount: "500.0000",
                    currency: "LYD",
                    state: "PENDING",
                    walletId: "wal-1",
                    merchant: { id: "mer-1", tradeName: "Acme Store", legalName: "Acme Trading LLC" },
                },
            };
        case "USER":
            return {
                ...row,
                canCheck: true,
                canApprove: true,
                checkBlockedReason: null,
                subjectContext: {
                    contextType: "USER",
                    id: "01a255b3-2b0e-7b00-8a00-000000000001",
                    email: "o@pg.dev",
                    role: "OPERATOR",
                    status: "INVITED",
                    isMaker: false,
                    isChecker: false,
                    mfaRequired: true,
                    passwordSet: true,
                    invitationAccepted: true,
                    authoritiesMap: { "user:read": true, "merchant:read": true },
                    invitedByEmail: "security@pg.dev",
                },
            };
        default:
            return { ...row, canCheck: false, canApprove: false, checkBlockedReason: null, subjectContext: null };
    }
};

const summary = {
    summary: {
        totalPending: 5,
        byState: { PENDING_REVIEW: 5 },
        bySubjectType: [
            { subjectType: "WORKER_CONTROL", count: 1 },
            { subjectType: "FEATURE_FLAG", count: 1 },
            { subjectType: "CONFIG_DEFINITION_OVERRIDE", count: 1 },
            { subjectType: "CASHOUT_REQUEST", count: 1 },
            { subjectType: "USER", count: 1 },
        ],
        byDomain: [
            { domain: "OPERATIONS", count: 1 },
            { domain: "PLATFORM", count: 2 },
            { domain: "FINANCE", count: 1 },
            { domain: "SECURITY", count: 1 },
        ],
        expired: 0,
        expiringSoon: 0,
        emergencyDue: 0,
        oldestAgeHours: 1,
    },
};

const worker = {
    name: "PaymentPosterWorker",
    enabled: true,
    paused: false,
    isMoneyCritical: true,
    intervalMs: 5000,
    batchSize: 250,
    concurrency: 4,
    dryRun: true,
    pausedUntil: "2026-12-03T10:00:00.000Z",
    version: 4,
    updatedAt: now,
};

const flag = {
    key: "checkout.evolution",
    description: "Evolution checkout surface",
    enabled: true,
    version: 2,
    rules: { rollout_percent: 100 },
    evaluation: { enabled: true, reason: "enabled" },
};

const configDefinition = {
    key: "sla.payment.default",
    schemaJson: { type: "object", properties: { hours: { type: "integer" } } },
    scopes: ["PLATFORM", "MERCHANT"],
    defaultJson: { hours: 4 },
    sensitivity: "INTERNAL",
    requiresApproval: "COMPLIANCE",
    reloadMode: "live",
    ownerTeam: "Risk",
    labelsJson: { en: "Payment SLA policy" },
    definitionVersion: 3,
};

const cashout = {
    id: "co-1",
    merchantId: "mer-1",
    merchantName: "Acme Store",
    walletId: "wal-1",
    currency: "LYD",
    amount: "500.0000",
    state: "PENDING",
    destination: { bank: "Bank of Libya", account: "LY12 0000 0000" },
    adjustmentId: null,
    adjustmentState: null,
    adjustmentJournalEntryId: null,
    requestedAt: now,
    createdAt: now,
    updatedAt: now,
    ageHours: 2,
    merchantLegalName: "Acme Trading LLC",
    walletStatus: "ACTIVE",
    walletBalance: "1200.0000",
    adjustmentReason: null,
    adjustmentAmount: null,
    canProcess: true,
    processBlockedReason: null,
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

const mockApi = async (page: Page) => {
    await seedSession(page, ADMIN_KEY, session);
    await page.route("**/api/v1/admin/**", async (route) => {
        const url = new URL(route.request().url());
        const path = url.pathname.replace(/^.*\/api\/v1\/admin/, "");
        const approval = approvals.find((row) => path === `/approvals/${row.id}`);
        if (approval) return route.fulfill(json(200, { approval: detailFor(approval) }));
        if (path === "/approvals/summary") return route.fulfill(json(200, summary));
        if (path === "/approvals") {
            const items = approvals.map((row) => ({ ...row, subjectContext: detailFor(row).subjectContext }));
            return route.fulfill(json(200, { approvals: items, total: items.length, page: 1, pageSize: 20 }));
        }
        if (path === "/workers/v1") return route.fulfill(json(200, { workers: [worker] }));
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
        if (path === "/operations/metrics") {
            return route.fulfill(json(200, {
                summary: { totalWorkers: 1, runningWorkers: 1, failingWorkers: 0, degraded: false },
                queues: { outboxPending: 0, jobsQueued: 0, jobsFailed: 0, inboundPending: 0, failedNotifications: 0 },
            }));
        }
        if (path === "/sandbox/sync") return route.fulfill(json(200, { audits: [], safeTables: [] }));
        if (path === "/feature-flags") return route.fulfill(json(200, { flags: [flag] }));
        if (path === "/policies/v1") {
            return route.fulfill(json(200, { slaPolicies: [], jurisdictions: [], retryPolicies: [], calendar: [] }));
        }
        if (path === "/config/v1/definitions") return route.fulfill(json(200, { definitions: [configDefinition] }));
        if (path === "/config/v1/values") {
            return route.fulfill(json(200, {
                values: [],
                resolved: { [configDefinition.key]: { value: { hours: 4 }, sourceScope: "PLATFORM", sourceScopeId: null, version: 1 } },
            }));
        }
        if (path === "/config/v1/history") {
            return route.fulfill(json(200, {
                history: [{
                    id: "cfg-1",
                    key: configDefinition.key,
                    scopeType: "PLATFORM",
                    scopeId: "",
                    version: 1,
                    valueJson: { hours: 4 },
                    effectiveFrom: now,
                    effectiveTo: null,
                    updatedAt: now,
                }],
            }));
        }
        if (path === "/settings") return route.fulfill(json(200, { settings: [] }));
        if (path === "/settings/summary") {
            return route.fulfill(json(200, { summary: { keys: 0, versions: 0, scopes: {}, futureEffective: 0, updatedLast24h: 0 } }));
        }
        if (path === "/cashouts/summary") {
            return route.fulfill(json(200, {
                summary: {
                    totalOpen: 1,
                    openAmount: "500.0000",
                    pendingCount: 1,
                    processingCount: 0,
                    completedCount: 0,
                    subtractedCount: 0,
                    rejectedCount: 0,
                    oldestPendingAgeHours: 2,
                    byState: { PENDING: 1 },
                    amountByState: { PENDING: "500.0000" },
                },
            }));
        }
        if (path === "/cashouts") {
            return route.fulfill(json(200, { cashouts: [cashout], total: 1, page: 1, pageSize: 20 }));
        }
        if (path === "/cashouts/co-1") return route.fulfill(json(200, { cashout }));
        return route.fulfill(json(200, {}));
    });
};

const openSubjectDetail = async (page: Page, subjectId: string, title: string) => {
    // Long subject ids are truncated in the cell, so match on a short prefix.
    const row = page
        .getByRole("row")
        .filter({ hasText: subjectId.slice(0, 15) })
        .filter({ has: page.getByRole("button", { name: "Review" }) })
        .first();
    await row.getByRole("button", { name: "Review" }).click();
    const drawer = page.getByRole("complementary", { name: title });
    await expect(drawer).toBeVisible();
    return drawer;
};

test.beforeEach(async ({ page }) => {
    await mockApi(page);
});

test("approval details render the subject context and only a maker can withdraw", async ({ page }) => {
    await page.goto("/approvals");
    await expect(page.getByRole("heading", { name: "Approvals" })).toBeVisible();

    const workerDrawer = await openSubjectDetail(page, "PaymentPosterWorker", "Update worker");
    await expect(workerDrawer.getByText("Worker name", { exact: true })).toBeVisible();
    await expect(workerDrawer.getByText("PaymentPosterWorker", { exact: true }).first()).toBeVisible();
    await expect(workerDrawer.getByText("Dry run", { exact: true })).toBeVisible();
    await expect(workerDrawer.getByText("Yes", { exact: true }).first()).toBeVisible();
    await expect(workerDrawer.getByText("Paused until", { exact: true })).toBeVisible();
    await expect(workerDrawer.getByRole("button", { name: "Withdraw" })).toBeVisible();
    await page.keyboard.press("Escape");

    const flagDrawer = await openSubjectDetail(page, "checkout.evolution", "Enable feature flag");
    await expect(flagDrawer.getByText("Feature flag", { exact: true })).toBeVisible();
    await expect(flagDrawer.getByText("checkout.evolution", { exact: true }).first()).toBeVisible();
    await expect(flagDrawer.getByText("Evolution checkout surface")).toBeVisible();
    await expect(flagDrawer.getByRole("button", { name: "Withdraw" })).toHaveCount(0);
    await page.keyboard.press("Escape");

    const configDrawer = await openSubjectDetail(page, "sla.payment.default", "Change platform setting");
    await expect(configDrawer.getByText("Config key", { exact: true })).toBeVisible();
    await expect(configDrawer.getByText("sla.payment.default", { exact: true }).first()).toBeVisible();
    await expect(configDrawer.getByText("MERCHANT-1")).toBeVisible();
    await page.keyboard.press("Escape");

    const cashoutDrawer = await openSubjectDetail(page, "Acme Store", "Process cash-out");
    await expect(cashoutDrawer.getByText("Amount", { exact: true }).first()).toBeVisible();
    await expect(cashoutDrawer.getByText("500.0000").first()).toBeVisible();
    await expect(cashoutDrawer.getByText("LYD", { exact: true }).first()).toBeVisible();
    await expect(cashoutDrawer.getByText("PENDING", { exact: true }).first()).toBeVisible();
    await expect(cashoutDrawer.getByText("wal-1")).toBeVisible();
});

test("a staff activation reads as a human request, not a UUID", async ({ page }) => {
    await page.goto("/approvals");
    const row = page
        .getByRole("row")
        .filter({ hasText: "Activate staff user" })
        .filter({ has: page.getByRole("button", { name: "Review" }) })
        .first();
    await expect(row.getByText("o@pg.dev", { exact: true })).toBeVisible();
    await expect(row.getByText("INVITED", { exact: true })).toBeVisible();
    await expect(row.getByText("ACTIVE", { exact: true })).toBeVisible();
    await expect(row.getByText("01a255b3-2b0e-7b00-8a00-000000000001")).toHaveCount(0);

    await row.getByRole("button", { name: "Review" }).click();
    const drawer = page.getByRole("complementary", { name: "Activate staff user" });
    await expect(drawer).toBeVisible();
    await expect(drawer.getByText("You are reviewing", { exact: false })).toBeVisible();
    await expect(drawer.getByText("What will change", { exact: true })).toBeVisible();
    await expect(drawer.getByText("Invitation accepted", { exact: true }).first()).toBeVisible();
    await expect(drawer.getByText("Password set", { exact: true }).first()).toBeVisible();
    await expect(drawer.getByText("Authority keys", { exact: true })).toBeVisible();
    const width = await drawer.evaluate((element) => element.getBoundingClientRect().width);
    expect(width).toBeGreaterThanOrEqual(900);
    const bodyPadding = await drawer.locator(".pg-slideover__body").evaluate((element) => getComputedStyle(element).padding);
    expect(bodyPadding).toBe("20px");
    const cards = await drawer.locator(".pg-card").evaluateAll((elements) =>
        elements.map((element) => {
            const box = element.getBoundingClientRect();
            return { left: Math.round(box.left), top: Math.round(box.top), width: Math.round(box.width) };
        }),
    );
    expect(cards.length).toBeGreaterThanOrEqual(2);
    expect(new Set(cards.map((card) => card.left)).size).toBe(1);
    expect(new Set(cards.map((card) => card.width)).size).toBe(1);
    expect(new Set(cards.map((card) => card.top)).size).toBe(cards.length);

    const technical = drawer.locator("details.pg-approval-technical");
    await expect(technical).toBeVisible();
    expect(await technical.evaluate((element) => element.hasAttribute("open"))).toBe(false);
    await technical.getByText("Technical payload and identifiers", { exact: true }).click();
    await expect(technical.getByText("Approval request ID", { exact: true })).toBeVisible();
    await page.keyboard.press("Escape");
});

test("approval subject deep links open the matching tab or editor", async ({ page }) => {
    await page.goto("/system/jobs-outbox?tab=workers&worker=PaymentPosterWorker");
    await expect(page.getByRole("dialog").getByText("Worker · PaymentPosterWorker")).toBeVisible();
    await page.keyboard.press("Escape");

    await page.goto("/settings/platform?tab=flags-policies&flag=checkout.evolution");
    await expect(page.getByRole("tab", { name: "Flags & Policies" })).toHaveAttribute("aria-selected", "true");
    await expect(page.getByRole("dialog").getByText("checkout.evolution")).toBeVisible();
    await page.keyboard.press("Escape");

    await page.goto("/settings/platform?tab=config-v1&key=sla.payment.default");
    await expect(page.getByRole("tab", { name: "Dynamic Configuration" })).toHaveAttribute("aria-selected", "true");
    await expect(page.getByRole("dialog").getByText("History · sla.payment.default")).toBeVisible();
    await page.keyboard.press("Escape");

    await page.goto("/cashouts?open=co-1");
    await expect(page).toHaveURL(/\/cashouts\/co-1$/);
    await expect(page.getByRole("heading", { name: "Acme Store" })).toBeVisible();
    await expect(page.getByText(/500\.000/).first()).toBeVisible();
    await expect(page.getByText("Pending", { exact: true }).first()).toBeVisible();
});
