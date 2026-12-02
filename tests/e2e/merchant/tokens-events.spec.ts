import { expect, test, type Page } from "@playwright/test";
import { MERCHANT_KEY, merchantSession, seedSession } from "../fixtures";

const json = (status: number, body: unknown) => ({
    status,
    contentType: "application/json",
    body: JSON.stringify(body),
});

const APP_ID = "0198a000-0000-7000-8000-0000000a0001";
const TOKEN_ID = "0198a000-0000-7000-8000-0000000b0001";
const DELIVERY_ID = "del-1";

const session = {
    ...merchantSession,
    userInfo: {
        ...merchantSession.userInfo,
        authoritiesMap: {
            ...merchantSession.userInfo.authoritiesMap,
            "token:manage": true,
            "tokens.manage": true,
            "webhook:manage": true,
            "webhooks.manage": true,
            "event:read": true,
        },
    },
};

const application = { id: APP_ID, name: "Acme web shop" };

const token = {
    id: TOKEN_ID,
    name: "CI deploy key",
    tokenPrefix: "pg_live_ci",
    tokenVersion: 2,
    publicId: "ci-deploy",
    scopes: ["link:read", "payment:read"],
    ipWhitelistEnabled: true,
    ipAllowlist: ["10.0.0.0/8", "192.168.1.0/24"],
    lastUsedAt: null,
    expiresAt: null,
    revokedAt: null,
    createdAt: "2026-12-01T09:00:00.000Z",
};

const endpoint = {
    id: "wh-1",
    applicationId: APP_ID,
    url: "https://merchant.example.ly/webhooks/payment-gateway",
    description: "Production receiver",
    eventTypes: ["payment.succeeded", "dispute.opened"],
    status: "ACTIVE",
    disabledReason: null,
    rotationOverlapActive: false,
    lastSuccessAt: "2026-12-02T08:55:00.000Z",
    lastFailureAt: null,
    createdAt: "2026-11-20T10:00:00.000Z",
};

const delivery = {
    id: DELIVERY_ID,
    endpointId: "wh-1",
    eventId: "evt-1",
    eventType: "payment.succeeded",
    status: "PARKED",
    attempts: 3,
    nextAttemptAt: null,
    lastStatusCode: 500,
    lastError: "HTTP 500",
    parkReason: "MAX_ATTEMPTS",
    createdAt: "2026-12-02T08:50:00.000Z",
};

const mockApi = async (page: Page) => {
    const calls = {
        createToken: null as Record<string, unknown> | null,
        redeliver: null as Record<string, unknown> | null,
    };
    await seedSession(page, MERCHANT_KEY, session);
    await page.route("**/api/v1/merchant/**", async (route) => {
        const request = route.request();
        const url = new URL(request.url());
        const path = url.pathname.replace(/^.*\/api\/v1\/merchant/, "");

        if (request.method() === "POST" && path === "/tokens") {
            calls.createToken = request.postDataJSON() as Record<string, unknown>;
            await route.fulfill(json(201, { token: "pg_live_ci_deadbeefsecret", tokenRecord: token }));
            return;
        }
        if (path === "/tokens") return route.fulfill(json(200, { tokens: [token], total: 1 }));
        if (path === "/applications") {
            return route.fulfill(json(200, { applications: [application], total: 1, page: 1, pageSize: 200 }));
        }
        if (path === "/events") {
            return route.fulfill(json(200, {
                events: [
                    {
                        id: "evt-1",
                        applicationId: APP_ID,
                        eventType: "payment.succeeded",
                        schemaVersion: "1.0",
                        payload: { reference: "REF-1", status: "SUCCEEDED" },
                        createdAt: "2026-12-02T08:50:00.000Z",
                    },
                ],
                nextCursor: null,
                hasMore: false,
            }));
            return;
        }
        if (path === "/webhooks/endpoints") {
            return route.fulfill(json(200, { endpoints: [endpoint] }));
        }
        if (path === "/webhooks/event-types") {
            return route.fulfill(json(200, { eventTypes: ["payment.succeeded", "dispute.opened"] }));
        }
        if (path === "/webhooks/deliveries") {
            return route.fulfill(json(200, { deliveries: [delivery] }));
        }
        if (path === `/webhooks/deliveries/${DELIVERY_ID}/attempts`) {
            return route.fulfill(json(200, {
                attempts: [
                    { id: "att-3", attemptNo: 3, startedAt: "2026-12-02T08:52:00.000Z", durationMs: 240, statusCode: 500, errorClass: "HTTP_500" },
                    { id: "att-2", attemptNo: 2, startedAt: "2026-12-02T08:51:00.000Z", durationMs: 180, statusCode: 500, errorClass: "HTTP_500" },
                ],
            }));
            return;
        }
        if (request.method() === "POST" && path === `/webhooks/deliveries/${DELIVERY_ID}/redeliver`) {
            calls.redeliver = request.postDataJSON() as Record<string, unknown> | null;
            await route.fulfill(json(202, { queued: true }));
            return;
        }
        return route.fulfill(json(200, {}));
    });
    // Public edge catalogue routes used by the events page are outside /merchant.
    await page.route("**/api/v1/external/**", async (route) => {
        const url = new URL(route.request().url());
        if (url.pathname.endsWith("/events/schema")) {
            return route.fulfill(json(200, {
                events: [
                    {
                        type: "payment.succeeded",
                        schemaVersion: "1.0",
                        required: ["id", "eventType", "payload"],
                        properties: { id: { type: "string" }, eventType: { type: "string" }, payload: { type: "object" } },
                    },
                ],
            }));
        }
        if (url.pathname.endsWith("/openapi.json")) {
            return route.fulfill(json(200, { openapi: "3.1.0", info: { title: "Payment Gateway API", version: "1.0.0" } }));
        }
        return route.fulfill(json(200, {}));
    });
    return calls;
};

test("a v2 token is created with its application and IP allowlist", async ({ page }) => {
    const calls = await mockApi(page);
    await page.goto("/portal/developers/tokens");
    await expect(page.getByRole("heading", { name: "Developer Tokens" }).first()).toBeVisible();
    await expect(page.getByText("CI deploy key").first()).toBeVisible();

    await page.getByRole("button", { name: "Create Token" }).click();
    const dialog = page.getByRole("dialog");
    await expect(dialog.getByRole("heading", { name: "Create Token" })).toBeVisible();
    await dialog.getByLabel("Token Name").fill("CI deploy key");
    await dialog.getByRole("combobox", { name: "Application (optional)" }).click();
    await page.getByRole("option", { name: "Acme web shop" }).click();

    await dialog.getByRole("switch", { name: "Enable IP allowlist" }).click();
    await dialog.getByLabel("IP Whitelist").fill("10.0.0.0/8, 192.168.1.0/24");
    // A multi-select autocomplete keeps its native input empty while the chips hold
    // the selection; mirror one chosen scope so the modal's required-field check passes.
    await dialog.getByRole("combobox", { name: "Scopes" }).evaluate((element) => {
        (element as HTMLInputElement).value = "link:read";
    });
    await dialog.getByRole("button", { name: "Create Token" }).click();

    await expect.poll(() => calls.createToken).not.toBeNull();
    expect(calls.createToken).toMatchObject({
        name: "CI deploy key",
        applicationId: APP_ID,
        tokenVersion: 2,
        scopes: ["link:read", "payment:read"],
        allowedCidrs: ["10.0.0.0/8", "192.168.1.0/24"],
    });
    await expect(page.getByText("pg_live_ci_deadbeefsecret")).toBeVisible();
    await expect(page.getByText("This secret is shown once. Store it securely.")).toBeVisible();
});

test("the event feed, published schemas and OpenAPI links are available", async ({ page }) => {
    await mockApi(page);
    await page.goto("/portal/developers/events");
    await expect(page.getByRole("heading", { name: "Events & OpenAPI" })).toBeVisible();
    await expect(page.getByText("payment.succeeded").first()).toBeVisible();
    await expect(page.getByText("REF-1", { exact: false })).toBeVisible();
    await expect(page.getByRole("button", { name: "Event schema reference" })).toBeVisible();
    await expect(page.getByRole("button", { name: "OpenAPI reference" })).toBeVisible();

    await page.getByRole("tab", { name: "Event Schemas" }).click();
    await expect(page.getByRole("table", { name: "Published Event Schemas" })).toBeVisible();
    await expect(page.getByText("/api/v1/external/events/schema")).toBeVisible();
    await expect(page.getByRole("row").filter({ hasText: "payment.succeeded" })).toBeVisible();

    await page.getByRole("tab", { name: "OpenAPI Contract" }).click();
    await expect(page.getByText("/api/v1/external/openapi.json")).toBeVisible();
    await expect(page.getByText(/"openapi": "3\.1\.0"/)).toBeVisible();
});

test("webhook delivery attempts can be inspected and redelivered", async ({ page }) => {
    const calls = await mockApi(page);
    await page.goto("/portal/developers/webhooks");
    await expect(page.getByRole("heading", { name: "Webhooks" }).first()).toBeVisible();

    const deliveryRow = page.getByRole("row").filter({ hasText: "payment.succeeded" }).last();
    await deliveryRow.getByRole("button", { name: "Attempts" }).click();

    const dialog = page.getByRole("dialog");
    await expect(dialog.getByText("Delivery Attempts · del-1")).toBeVisible();
    await expect(dialog.getByText("240 ms")).toBeVisible();
    await expect(dialog.getByText("HTTP_500").first()).toBeVisible();

    await dialog.getByRole("button", { name: "Redeliver" }).click();
    await expect.poll(() => calls.redeliver).not.toBeNull();
    await expect(dialog).toBeHidden();
    await expect(page.getByText("Queued for delivery")).toBeVisible();
});
