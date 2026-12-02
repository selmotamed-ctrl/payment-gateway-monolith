import { expect, test, type Page } from "@playwright/test";
import { ADMIN_KEY, adminSession, seedSession } from "../fixtures";

const json = (status: number, body: unknown) => ({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
});

const gatewayId = "0198a000-0000-7000-8000-0000000a0001";

const source = (overrides: Record<string, unknown> = {}) => ({
    id: "src-1",
    name: "NCB daily CSV",
    code: "NCB_DAILY_CSV",
    gatewayId,
    gatewayCode: "ncb",
    type: "UPLOAD",
    format: "CSV",
    delimiter: ",",
    currency: "LYD",
    scheduleCron: null,
    settlementLagDays: 1,
    dedupeKeyTemplate: null,
    active: true,
    columnMapping: {},
    parserConfig: {
        format: "CSV",
        encoding: "utf8",
        delimiter: ",",
        headerRow: true,
        columnsMap: { ourReference: "reference", amount: "amount" },
        name: "NCB daily CSV",
        code: "NCB_DAILY_CSV",
        active: true,
    },
    createdAt: "2026-11-01T09:00:00.000Z",
    ...overrides,
});

const summary = {
    sources: 1,
    runs: 1,
    completedRuns: 1,
    processingRuns: 0,
    totalRows: 120,
    matchedRows: 118,
    mismatchedRows: 2,
    matchRate: "98.33",
    resultCounts: { MATCHED: 118, AMOUNT_MISMATCH: 2 },
};

const run = {
    id: "run-1",
    sourceId: "src-1",
    sourceName: "NCB daily CSV",
    fileName: "ncb-2026-12-01.csv",
    fileHash: "sha256:abc",
    storageObjectId: null,
    state: "COMPLETED",
    totalRows: 120,
    matchedRows: 118,
    unmatchedRows: 2,
    amountMismatch: 1,
    missingAtGateway: 1,
    missingLocally: 0,
    duplicates: 0,
    feeVariances: 0,
    matchRate: "98.33",
    drift: 0.0123,
    stats: {},
    startedAt: "2026-12-01T10:00:00.000Z",
    createdAt: "2026-12-01T10:00:00.000Z",
    finishedAt: "2026-12-01T10:01:00.000Z",
    ingestedAt: "2026-12-01T10:01:00.000Z",
    items: [],
};

const SOURCE_CHECKS = [
    "Parser config reviewed",
    "Schedule and settlement lag verified",
    "Dedupe template reviewed",
    "Source impact reviewed",
];

const session = {
    ...adminSession,
    userInfo: {
        ...adminSession.userInfo,
        authoritiesMap: {
            ...adminSession.userInfo.authoritiesMap,
            "reconciliation:read": true,
            "reconciliation:write": true,
            "reconciliation.run": true,
            "reconciliation.resolve": true,
        },
    },
};

const mockApi = async (page: Page) => {
    const sources = [source()];
    const calls = {
        create: null as Record<string, unknown> | null,
        edit: null as Record<string, unknown> | null,
    };
    await seedSession(page, ADMIN_KEY, session);
    await page.route("**/api/v1/admin/**", async (route) => {
        const request = route.request();
        const url = new URL(request.url());
        const path = url.pathname.replace(/^.*\/api\/v1\/admin/, "");

        if (request.method() === "POST" && path === "/reconciliation/sources") {
            calls.create = request.postDataJSON() as Record<string, unknown>;
            const body = calls.create;
            const created = source({
                id: "src-created",
                name: String(body.name),
                code: body.code ?? null,
                type: String(body.type),
                settlementLagDays: Number(body.settlementLagDays),
                parserConfig: body.parserConfig,
            });
            sources.push(created);
            await route.fulfill(json(201, { source: created }));
            return;
        }
        if (request.method() === "PATCH" && path.startsWith("/reconciliation/sources/")) {
            calls.edit = request.postDataJSON() as Record<string, unknown>;
            await route.fulfill(json(200, { source: sources[1] }));
            return;
        }
        if (path === "/reconciliation/sources") {
            return route.fulfill(json(200, { sources, total: sources.length }));
        }
        if (path === "/reconciliation/runs/summary") return route.fulfill(json(200, { summary }));
        if (path === "/reconciliation/runs") {
            return route.fulfill(json(200, { runs: [run], total: 1, nextSkip: null }));
        }
        if (path === "/reconciliation/runs/run-1") {
            return route.fulfill(json(200, { run: { ...run, items: [] } }));
        }
        if (path === "/options/gateways") {
            return route.fulfill(json(200, { items: [{ value: gatewayId, title: "National Commercial Bank" }] }));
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

test("creates a statement source with its checklist and reuses the checklist when editing", async ({ page }) => {
    const calls = await mockApi(page);
    await page.goto("/reconciliation");
    await page.getByRole("tab", { name: "Statement Sources" }).click();
    await expect(page.getByText("NCB_DAILY_CSV").first()).toBeVisible();
    await page.getByRole("button", { name: "Create statement source" }).click();

    const create = page.getByRole("dialog");
    await expect(create.getByText("Create statement source")).toBeVisible();
    await create.getByLabel("Name").fill("NCB daily CSV");
    await create.getByLabel("Code (optional)").fill("NCB_DAILY_CSV");
    await create.getByRole("combobox", { name: "Gateway" }).click();
    await page.getByRole("option", { name: "National Commercial Bank" }).click();
    await create.getByLabel("Our reference").fill("reference");
    await create.getByLabel("Amount").fill("amount");

    for (const label of SOURCE_CHECKS) {
        await create.getByRole("checkbox", { name: label }).check();
    }

    await create.getByRole("button", { name: "Create" }).click();
    await confirmSafeguardIfShown(page);

    await expect.poll(() => calls.create).not.toBeNull();
    expect(calls.create).toMatchObject({
        name: "NCB daily CSV",
        code: "NCB_DAILY_CSV",
        gatewayId,
        type: "UPLOAD",
        settlementLagDays: 1,
        checklist: [
            "PARSER_CONFIG_REVIEWED",
            "SCHEDULE_LAG_VERIFIED",
            "DEDUPE_TEMPLATE_REVIEWED",
            "SOURCE_IMPACT_REVIEWED",
        ],
    });
    expect((calls.create as Record<string, unknown>).parserConfig).toMatchObject({
        name: "NCB daily CSV",
        code: "NCB_DAILY_CSV",
        format: "CSV",
    });
    await expect(page.getByText("Statement source created")).toBeVisible();

    const row = page.getByRole("row").filter({ hasText: "NCB_DAILY_CSV" }).last();
    await row.getByRole("button", { name: "Edit" }).click();
    const edit = page.getByRole("dialog");
    await expect(edit.getByText("Edit statement source")).toBeVisible();
    for (const label of SOURCE_CHECKS) {
        await edit.getByRole("checkbox", { name: label }).check();
    }
    await edit.getByRole("button", { name: "Save" }).click();

    await expect.poll(() => calls.edit).not.toBeNull();
    expect(calls.edit).toMatchObject({
        checklist: [
            "PARSER_CONFIG_REVIEWED",
            "SCHEDULE_LAG_VERIFIED",
            "DEDUPE_TEMPLATE_REVIEWED",
            "SOURCE_IMPACT_REVIEWED",
        ],
        parserConfig: { name: "NCB daily CSV", format: "CSV", active: true },
    });
    await expect(page.getByText("Statement source updated")).toBeVisible();
});

test("the run detail shows the numeric drift badge", async ({ page }) => {
    await mockApi(page);
    await page.goto("/reconciliation?open=run-1");

    const drawer = page.getByRole("complementary").filter({ hasText: "ncb-2026-12-01.csv" }).first();
    await expect(drawer).toBeVisible();
    await expect(drawer.getByText("Drift: 0.0123")).toBeVisible();
    await expect(drawer.getByText("118", { exact: true }).first()).toBeVisible();
    await expect(drawer.getByText("98%", { exact: true })).toBeVisible();
});
