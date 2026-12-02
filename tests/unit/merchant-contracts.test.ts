import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const read = (rel: string): string => readFileSync(join(REPO_ROOT, rel), "utf8");
const readJson = <T>(rel: string): T => JSON.parse(read(rel)) as T;

interface PolicyRoute {
    method: string;
    path: string;
    channel: string;
    authn: string;
}

const ROUTE_KEYS = new Set(
    readJson<PolicyRoute[]>("backend-rs/bins/core-rs/routes-policy.json").map(
        (route) => `${route.method} ${route.path}`,
    ),
);

describe("Merchant API and portal contracts", () => {
    test("the external refund resolves the public `pa.reference` and refunds the attempt wallet snapshot", () => {
        const evolution = read("backend-rs/bins/core-rs/src/routes/merchant_evolution.rs");

        // Resolution order is reference first, with the internal id / idempotency key as fallbacks.
        expect(evolution).toContain("pa.reference = $2");
        expect(evolution).toContain("ORDER BY (pa.reference = $2) DESC, pa.created_at DESC");
        expect(evolution).toContain("pa.id = $3::uuid");
        expect(evolution).toContain("pa.idempotency_key = $2");

        // The refund target is the attempt's settlement wallet, never the link's current wallet.
        expect(evolution).toContain("pa.wallet_gl_account_id");
        expect(evolution).toContain("The refund moves money back to the wallet the attempt settled into");
        expect(evolution).toContain("FOR UPDATE");

        // Replay and audit are part of the contract.
        expect(evolution).toContain("idempotentReplay");
        expect(evolution).toContain("provider_refund_ref");
        expect(evolution).toContain("REFUND_TARGET_UNAVAILABLE");
    });

    test("every external merchant route derives its scope from `application_scope` (API tokens included)", () => {
        const evolution = read("backend-rs/bins/core-rs/src/routes/merchant_evolution.rs");
        expect(evolution).toContain("application_scope, assert_application_in_scope");
        expect(evolution.match(/application_scope\(principal\)/g)?.length ?? 0).toBeGreaterThanOrEqual(4);
        expect(evolution.match(/assert_application_in_scope\(/g)?.length ?? 0).toBeGreaterThanOrEqual(5);

        // The portable helper maps an API token's issued application to a one-element scope.
        const merchant = read("backend-rs/bins/core-rs/src/routes/merchant.rs");
        expect(merchant).toContain("pub fn application_scope(principal: &Principal)");
        expect(merchant).toContain("PrincipalKind::ApiToken");
        expect(merchant).toMatch(/principal[\s\S]{0,40}application_id/);
        expect(merchant).toContain("pub fn assert_application_in_scope");

        // The webhook list/delete handlers are scoped too (no cross-application leakage).
        expect(evolution).toContain("query_merchant_events(");
        expect(evolution).toContain("application_scope: Option<&[Uuid]>");
    });

    test("signed report downloads are forced attachments with nosniff and a strict CSP", () => {
        const evolution = read("backend-rs/bins/core-rs/src/routes/merchant_evolution.rs");
        expect(evolution).toContain("fn download_signed_report_asset");
        expect(evolution).toContain('"x-content-type-options", "nosniff"');
        expect(evolution).toContain('"content-security-policy", "default-src \'none\'; sandbox"');
        expect(evolution).toContain('"content-disposition"');
        expect(evolution).toContain("attachment; filename=");
        expect(evolution).toContain("verify_report_asset_signature");

        // A nested bundle key (`images/logo.svg`) travels URL-encoded and the query parameter wins.
        expect(evolution).toContain('non_empty("assetKey")');
        expect(evolution).toContain('non_empty("key")');
        expect(evolution).toContain("decode_component");
        expect(evolution).toContain("encode_component(&asset_key)");
        expect(evolution).toContain(":bundleId/assets/:assetKey/signed-url");
    });

    test("POS cashier cancel is a core route and an edge forward; the screen frame/status routes exist", () => {
        expect(ROUTE_KEYS.has("POST /internal/merchant/pos/screens/:screenCode/cancel")).toBe(true);
        expect(ROUTE_KEYS.has("GET /internal/merchant/pos/screens/:screenCode/stream")).toBe(true);
        expect(ROUTE_KEYS.has("PATCH /internal/merchant/pos/terminals/:id")).toBe(true);

        const edge = read("backend-rs/bins/merchant-edge/src/routes.rs");
        expect(edge).toContain('"/api/v1/merchant/pos/screens/:screenCode/cancel"');
        expect(edge).toContain('"/internal/merchant/pos/screens/:screenCode/cancel"');

        const app = read("backend-rs/bins/merchant-edge/src/app.rs");
        expect(app).toContain("pos_cancel_forwards_the_screen_code");
    });

    test("sandbox account summary is a merchant-scoped core route that walks every Fake Rails page", () => {
        expect(ROUTE_KEYS.has("GET /internal/sandbox/fake-rails/accounts/summary")).toBe(true);

        const account = read("backend-rs/bins/core-rs/src/routes/merchant/account.rs");
        const start = account.indexOf("pub fn sandbox_account_summary");
        const body = account.slice(start, start + 3_500);
        expect(start).toBeGreaterThan(-1);
        expect(body).toContain("accounts_page");
        expect(body).toContain('"pageSize", "200"');
        expect(body).toContain("merchantId");
        expect(body).toContain("merchant_accounts");
        expect(body).toContain("global_accounts");
        expect(body).toContain('"available_balance_lyd"');
        expect(body).toContain('"reserved_balance_lyd"');
        expect(body).toContain("page >= 50");

        // The edge forwards the sandbox wildcard (the route cannot be enumerated statically).
        const merchantEdge = read("backend-rs/bins/merchant-edge/src/routes.rs");
        expect(merchantEdge).toContain('"/api/v1/merchant/sandbox/{*rest}"');
        const app = read("backend-rs/bins/merchant-edge/src/app.rs");
        expect(app).toContain("the_sandbox_account_summary_forwards_to_the_control_path");
    });

    test("both session channels expose refresh rotation and the edges forward it", () => {
        expect(ROUTE_KEYS.has("POST /internal/admin/auth/refresh")).toBe(true);
        expect(ROUTE_KEYS.has("POST /internal/merchant/auth/refresh")).toBe(true);

        const authV2 = read("backend-rs/bins/core-rs/src/routes/auth_v2.rs");
        expect(authV2).toContain('"/internal/merchant/auth/refresh"');
        expect(authV2).toContain('"/internal/admin/auth/refresh"');
        expect(authV2).toContain("refresh_token_families");
        expect(authV2).toContain("mfa_completed");
        expect(authV2).toContain("reuse");
        expect(authV2).toContain("revoke");

        const merchantEdge = read("backend-rs/bins/merchant-edge/src/routes.rs");
        expect(merchantEdge).toContain('"/api/v1/merchant/auth/refresh"');
        expect(merchantEdge).toContain('"/internal/merchant/auth/refresh"');

        const adminEdge = read("backend-rs/bins/admin-edge/src/routes.rs");
        expect(adminEdge).toContain('"/auth/refresh"');
        expect(adminEdge).toContain('"/internal/admin/auth/refresh"');
    });

    test("tokens.read is a projected portal authority for token/event screens", () => {
        const authorities = read("backend-rs/crates/pg-domain-auth/src/authorities.rs");
        const readStart = authorities.indexOf("const UI_MERCHANT_READ");
        const readEnd = authorities.indexOf("const UI_MERCHANT_WRITE");
        expect(readStart).toBeGreaterThan(-1);
        expect(authorities.slice(readStart, readEnd)).toContain('"tokens.read"');
        expect(authorities).toContain("MERCHANT_UI_PROJECTION");
        expect(authorities).toContain('("merchant:read", UI_MERCHANT_READ)');

        const sections = read("merchant-front/src/layouts/sections.tsx");
        expect(sections).toContain('DeveloperTokens: ["tokens.read"]');
        expect(sections).toContain('SandboxTokens: ["tokens.read"]');
        expect(sections).toContain('hasOneOfAuthorities(["tokens.read"])');
    });

    test("merchant_events producers commit link/cash-out events and the fan-out derives payment.initiated", () => {
        const writes = read("backend-rs/bins/core-rs/src/routes/merchant/commerce_writes.rs");
        expect(writes).toContain('"link.created"');
        expect(writes).toContain("The link row and its `link.created` event commit together");
        expect(writes).toContain('"link.cancelled"');
        expect(writes).toContain('"cashout.requested"');
        expect(writes).toContain("enqueue_outbox_on(");

        const fanout = read("backend-rs/crates/pg-workers/src/webhook_fanout.rs");
        expect(fanout).toContain('"payment.initiated"');
        expect(fanout).toContain("attempt_status_event");
        expect(fanout).toContain('Some("created")');
        expect(fanout).toContain("MERCHANT_DOMAIN_EVENT_TYPES");
        for (const event of ["payment.initiated", "cashout.requested", "link.created", "link.cancelled"]) {
            expect(fanout).toContain(`"${event}"`);
        }
        expect(fanout).toContain("INSERT INTO merchant_events");

        // The outbox relay registers the fan-out; merchant events are pullable and pushable.
        const runtime = read("backend-rs/bins/core-rs/src/worker_runtime.rs");
        expect(runtime).toContain("merchant_events");
        expect(runtime).toContain('"link.created"');
        expect(runtime).toContain('"cashout.requested"');
    });
});
