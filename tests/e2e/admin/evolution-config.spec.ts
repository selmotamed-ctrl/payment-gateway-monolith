import { expect, test } from "@playwright/test";
import { ADMIN_KEY, adminSession, seedSession } from "../fixtures";

const json = (status: number, body: unknown) => ({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
});

const CONFIG_KEY = "sla.payment.default";

const definitions = [
    {
        key: CONFIG_KEY,
        schemaJson: {
            type: "object",
            properties: {
                hours: { type: "integer" },
                businessHours: { type: "boolean" },
            },
        },
        scopes: ["PLATFORM", "MERCHANT", "JURISDICTION"],
        defaultJson: { hours: 4, businessHours: true },
        sensitivity: "INTERNAL",
        requiresApproval: "COMPLIANCE",
        reloadMode: "live",
        ownerTeam: "Risk",
        labelsJson: { en: "Payment SLA policy", ar: "سياسة اتفاقية مستوى الخدمة" },
        definitionVersion: 3,
    },
];

const values = [
    {
        id: "cfg-1",
        key: CONFIG_KEY,
        scopeType: "PLATFORM",
        scopeId: "",
        version: 2,
        valueJson: { hours: 4, businessHours: true },
        effectiveFrom: "2026-11-20T00:00:00.000Z",
        effectiveTo: null,
        updatedAt: "2026-11-20T00:00:00.000Z",
    },
];

const resolved = {
    [CONFIG_KEY]: {
        value: { hours: 4, businessHours: true },
        sourceScope: "PLATFORM",
        sourceScopeId: null,
        version: 2,
    },
};

const policies = {
    slaPolicies: [
        { domain: "PAYMENT", severityOrPriority: "P1", hours: 4, businessHours: true },
        { domain: "CASH_OUT", severityOrPriority: "P2", hours: 24, businessHours: false },
    ],
    jurisdictions: [
        {
            code: "LY",
            nameJson: { en: "Libya", ar: "ليبيا" },
            timezone: "Africa/Tripoli",
            businessWeekdays: [0, 1, 2, 3, 4],
            baseCurrency: "LYD",
            regulatorCode: "CBL",
            active: true,
        },
    ],
    regulatorProfiles: [
        { code: "CBL", nameJson: { en: "Central Bank of Libya" }, status: "ACTIVE", reportTypesJson: ["PSP-M", "AML-Q"] },
    ],
};

const settings = [
    {
        id: "route_health.policy-1",
        key: "route_health.policy",
        scope: "PLATFORM",
        version: 1,
        valueJson: { enabled: true, mode: "SHADOW" },
        effectiveFrom: "2026-11-01T00:00:00.000Z",
        createdAt: "2026-11-01T00:00:00.000Z",
        updatedAt: "2026-11-01T00:00:00.000Z",
    },
];

const settingsSummary = {
    summary: {
        keys: 1,
        versions: 1,
        scopes: { PLATFORM: 1 },
        futureEffective: 0,
        updatedLast24h: 1,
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
            "settings.read": true,
            "settings.write": true,
        },
    },
};

let lastConfigPut: Record<string, unknown> | null = null;

test.beforeEach(async ({ page }) => {
    lastConfigPut = null;
    await seedSession(page, ADMIN_KEY, session);
    await page.route("**/api/v1/admin/**", async (route) => {
        const request = route.request();
        const url = new URL(request.url());
        const path = url.pathname.replace(/^.*\/api\/v1\/admin/, "");

        if (request.method() === "PUT" && path === "/config/v1/values") {
            lastConfigPut = request.postDataJSON() as Record<string, unknown>;
            await route.fulfill(json(202, {
                pendingApproval: true,
                approvalRequestId: "apr-config-1",
                key: CONFIG_KEY,
                scopeType: "PLATFORM",
                scopeId: "",
            }));
            return;
        }
        if (path === "/config/v1/definitions") return route.fulfill(json(200, { definitions }));
        if (path === "/config/v1/values") return route.fulfill(json(200, { values, resolved }));
        if (path === "/config/v1/history") {
            return route.fulfill(json(200, { history: values }));
        }
        if (path === "/policies/v1") return route.fulfill(json(200, policies));
        if (path === "/settings/summary") return route.fulfill(json(200, settingsSummary));
        if (path === "/settings") return route.fulfill(json(200, { settings }));
        if (path === "/settings/communication/status") {
            return route.fulfill(json(200, { status: {} }));
        }
        return route.fulfill(json(200, {}));
    });
});

test("the dynamic configuration tab lists SLA, jurisdiction and regulator policies", async ({ page }) => {
    await page.goto("/settings/platform");
    await page.getByRole("tab", { name: "Dynamic Configuration" }).click();

    await expect(page.getByRole("table", { name: "SLA policies" })).toBeVisible();
    await expect(page.getByRole("table", { name: "Jurisdictions" })).toBeVisible();
    await expect(page.getByRole("table", { name: "Regulator profiles" })).toBeVisible();
    await expect(page.getByRole("table", { name: "Configuration registry" })).toBeVisible();

    await expect(page.getByText("Payment SLA policy")).toBeVisible();
    await expect(page.getByText("PAYMENT", { exact: true })).toBeVisible();
    await expect(page.getByText("Africa/Tripoli")).toBeVisible();
    await expect(page.getByText("Central Bank of Libya")).toBeVisible();
    await expect(page.getByText("PSP-M, AML-Q")).toBeVisible();
});

test("editing a value sends the effective window and proposes checker approval", async ({ page }) => {
    await page.goto("/settings/platform");
    await page.getByRole("tab", { name: "Dynamic Configuration" }).click();

    await page.getByRole("button", { name: "Edit" }).first().click();
    const dialog = page.getByRole("dialog");
    await expect(dialog).toBeVisible();
    await expect(dialog.getByText(`Edit · ${CONFIG_KEY}`)).toBeVisible();

    const hours = dialog.getByRole("spinbutton", { name: "hours", exact: true });
    await hours.fill("6");

    await dialog.getByRole("textbox", { name: "Effective from (optional)" }).fill("2026-12-05");
    await dialog.getByRole("textbox", { name: "Effective from (optional)" }).press("Enter");
    await dialog.getByRole("textbox", { name: "Effective to (optional)" }).fill("2027-01-05");
    await dialog.getByRole("textbox", { name: "Effective to (optional)" }).press("Enter");

    // The definition names an approver role, so the switch is locked on.
    const propose = dialog.getByRole("switch", { name: "Propose for checker approval" });
    await expect(propose).toBeChecked();
    await expect(propose).toBeDisabled();

    await dialog.getByRole("button", { name: "Save" }).click();

    await expect.poll(() => lastConfigPut).not.toBeNull();
    expect(lastConfigPut).toMatchObject({
        key: CONFIG_KEY,
        scopeType: "PLATFORM",
        scopeId: "",
        value: { hours: 6, businessHours: true },
        effectiveFrom: "2026-12-05T00:00:00.000Z",
        effectiveTo: "2027-01-05T23:59:00.000Z",
        proposeApproval: true,
    });
    await expect(page.getByText(/Configuration override submitted for checker approval/)).toBeVisible();
    await expect(dialog).toBeHidden();
});
