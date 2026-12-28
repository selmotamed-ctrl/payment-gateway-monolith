import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

import {
    PROVIDER_GLOSSARY_KEYS,
    providerClassOptions,
    normalizeProviderIdentity,
} from "../../packages/ui/src/lib/providerIdentity";
import {
    paySummaryProviderInput,
    resolveCheckoutPlane,
    resolveSandboxInspectorVisibility,
    resolveTestMode,
} from "../../checkout-front/src/utils/sandboxCapability";
import { sandboxMode, setSandboxMode, sandboxMirrorPath, isSandboxPath } from "../../merchant-front/src/state/sandbox";

const ROOT = resolve(import.meta.dirname, "..", "..");
const read = (rel: string): string => readFileSync(join(ROOT, rel), "utf8");

describe("provider identity glossary and portal catalogues", () => {
    test("every shared provider glossary key has a non-placeholder Arabic translation in every portal", async () => {
        const admin = (await import("../../admin-front/src/constants/i18nCatalogue")).appCatalogue;
        const merchant = (await import("../../merchant-front/src/constants/i18nCatalogue")).appCatalogue;
        const checkout = (await import("../../checkout-front/src/constants/i18nCatalogue")).appCatalogue;
        for (const catalogue of [admin, merchant, checkout]) {
            for (const entry of PROVIDER_GLOSSARY_KEYS) {
                const pair = (catalogue as Record<string, [string, string]>)[entry.key];
                expect(pair, entry.key).toBeDefined();
                expect(pair[0], entry.key).toBe(entry.en);
                expect(pair[1], entry.key).toBe(entry.ar);
                expect(pair[1], entry.key).not.toBe(entry.en);
            }
        }
    });

    test("changed sandbox/provider catalogue keys are not identity-equal English placeholders", () => {
        const changed: Array<[string, string[]]> = [
            ["admin-front", [
                "All sandbox workspaces reset",
                "Allow Fake Rails",
                "Inspect the isolated sandbox plane, its reference catalog and recent merchant activity.",
                "Merchant sandbox reset",
                "Sandbox and Fake Rails data are rebuildable test fixtures; backups are authoritative for Live recovery only and are never restored into Live.",
                "This deletes sandbox wallets, applications, links, payments, disputes and Fake Rails test accounts. Live data is never touched.",
                "Type RESET SANDBOX to confirm",
                "Provider readiness",
                "Exit sandbox",
            ]],
            ["merchant-front", [
                "Applications bound to sandbox wallets and Fake Rails routes.",
                "Control the sandbox customer cards, wallets, bank accounts and vouchers.",
                "Every adjustment is a balanced sandbox journal entry; the ledger keeps the resulting history.",
                "Payment attempts, partner references and settlement amounts in the sandbox plane.",
                "pg_test_ tokens reach only the sandbox core; pg_live_ tokens are refused.",
                "Reset my sandbox data",
                "Sandbox API tokens",
                "Sandbox data reset",
                "Provider inventory",
                "Exit sandbox",
            ]],
            ["checkout-front", [
                "Test mode — no real money will be charged",
                "Test helper",
                "Fake Rails Secret & Account Balance Inspector",
                "Select a rail first",
                "This is a test payment. No real money will be charged.",
            ]],
        ];
        for (const [portal, keys] of changed) {
            const source = read(`${portal}/src/constants/i18nCatalogue.ts`);
            for (const key of keys) {
                const escaped = key.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
                const match = source.match(new RegExp(`["']${escaped}["']\\s*:\\s*\\[\\s*["']${escaped}["']\\s*,\\s*["']([^"']+)["']`));
                expect(match, `${portal}: ${key}`).not.toBeNull();
                expect(match![1], `${portal}: ${key}`).not.toBe(key);
            }
        }
    });

    test("provider class options separate Sandbox and Live legal classes", () => {
        expect(providerClassOptions("SANDBOX").map((entry) => entry.badgeKey)).toEqual(["emulated", "official-sandbox"]);
        expect(providerClassOptions("LIVE").map((entry) => entry.badgeKey)).toEqual(["official-live"]);
        expect(providerClassOptions("LIVE", { testingServer: true }).map((entry) => entry.badgeKey)).toEqual([
            "emulated",
            "official-live",
        ]);
    });
});

describe("checkout runtime config and server-gated test helper", () => {
    test("index.html loads runtime-config.js before the app bundle", () => {
        const html = read("checkout-front/index.html");
        expect(html).toContain('<script src="/runtime-config.js"></script>');
        expect(html.indexOf("/runtime-config.js")).toBeLessThan(html.indexOf("/src/main.ts"));
    });

    test("explicit server denial hides the test helper even on an sbx_ link", () => {
        expect(
            resolveSandboxInspectorVisibility(
                { env: "SANDBOX", sandboxInspector: { enabled: false, mode: "OPEN_IN_SANDBOX", unlocked: false, railAccounts: [], activeAttemptSecrets: null } },
                "sbx_abc",
            ),
        ).toBe(false);
        expect(resolveSandboxInspectorVisibility({ env: "SANDBOX", sandboxInspector: null }, "sbx_abc")).toBe(false);
        expect(resolveSandboxInspectorVisibility({ env: "SANDBOX", sandboxInspectorEnabled: false }, "sbx_abc")).toBe(false);
        expect(resolveSandboxInspectorVisibility({ env: "SANDBOX", testHelperEnabled: false }, "sbx_abc")).toBe(false);
    });

    test("server grant enables the helper, and official providers never receive emulator tools", () => {
        expect(
            resolveSandboxInspectorVisibility(
                { env: "SANDBOX", sandboxInspectorEnabled: true, providerSource: "EMULATED_FAKE_RAILS" },
                "pl_test",
            ),
        ).toBe(true);
        expect(
            resolveSandboxInspectorVisibility(
                { env: "SANDBOX", sandboxInspector: { enabled: true, mode: "OPEN_IN_SANDBOX", unlocked: true, railAccounts: [], activeAttemptSecrets: null } },
                "sbx_abc",
            ),
        ).toBe(true);
        expect(
            resolveSandboxInspectorVisibility(
                {
                    env: "SANDBOX",
                    providerSource: "OFFICIAL_PROVIDER",
                    sandboxInspector: { enabled: true, mode: "OPEN_IN_SANDBOX", unlocked: true, railAccounts: [], activeAttemptSecrets: null },
                },
                "sbx_abc",
            ),
        ).toBe(false);
    });

    test("legacy fallback applies only when the capability field is absent", () => {
        expect(resolveSandboxInspectorVisibility({ env: "SANDBOX" }, "pl_test")).toBe(true);
        expect(resolveSandboxInspectorVisibility({ env: "LIVE" }, "sbx_abc")).toBe(true);
        expect(resolveSandboxInspectorVisibility({ env: "LIVE" }, "pl_test")).toBe(false);
        expect(resolveCheckoutPlane({ executionPlane: "LIVE", env: "SANDBOX" }, "sbx_abc")).toBe("LIVE");
        expect(resolveCheckoutPlane({ env: "SANDBOX" }, "pl_test")).toBe("SANDBOX");
        expect(resolveCheckoutPlane({}, "sbx_abc")).toBe("SANDBOX");
        expect(resolveCheckoutPlane({}, "pl_abc")).toBe("UNKNOWN");
    });

    test("test mode follows the server flag when present and never infers provider identity", () => {
        expect(resolveTestMode({ testMode: false, env: "SANDBOX" }, "sbx_abc")).toBe(false);
        expect(resolveTestMode({ testMode: true, env: "LIVE" }, "pl_abc")).toBe(true);
        expect(resolveTestMode({ env: "SANDBOX" }, "pl_abc")).toBe(true);
        expect(paySummaryProviderInput({ merchantTradeName: "Merchant", providerSource: "EMULATED_FAKE_RAILS", providerEnvironment: "EMULATOR", executionPlane: "SANDBOX" })).toMatchObject({
            providerSource: "EMULATED_FAKE_RAILS",
            providerEnvironment: "EMULATOR",
            executionPlane: "SANDBOX",
        });
        expect(paySummaryProviderInput({ merchantTradeName: "Merchant" })).toBeNull();
        const normalized = normalizeProviderIdentity({ family: "Sadad", providerSource: "OFFICIAL_PROVIDER", providerEnvironment: "SANDBOX", executionPlane: "SANDBOX" });
        expect(normalized.badgeKey).toBe("official-sandbox");
    });
});

describe("merchant and admin mirror/provider surfaces", () => {
    test("merchant accounts page uses the server summary endpoint and has no client aggregation loop", () => {
        const page = read("merchant-front/src/pages/sandbox/accounts/index.tsx");
        const api = read("merchant-front/src/api/sandbox.ts");
        expect(api).toContain('fakeRailsAccountsSummary');
        expect(api).toContain('"/fake-rails/accounts/summary"');
        expect(page).toContain("fakeRailsAccountsSummary()");
        expect(page).not.toContain("maxPages = 50");
        expect(page).not.toContain("pageSize = 200");
        expect(page).toContain("PgProviderBadge");
    });

    test("merchant sandbox API paths and mirror rewrites preserve the sandbox namespace", () => {
        expect(sandboxMirrorPath("/v1/merchant/payments")).toBe("/v1/merchant/payments");
        setSandboxMode(true);
        try {
            expect(sandboxMirrorPath("/v1/merchant/payments")).toBe("/v1/merchant/sandbox/mirror/payments");
            expect(sandboxMirrorPath("/v1/merchant/sandbox/fake-rails/accounts/summary")).toBe(
                "/v1/merchant/sandbox/fake-rails/accounts/summary",
            );
            expect(isSandboxPath("/portal/sandbox/overview")).toBe(true);
            expect(isSandboxPath("/portal/dashboard")).toBe(false);
        } finally {
            setSandboxMode(false);
            expect(sandboxMode.value).toBe(false);
        }
    });

    test("admin mirror routes are reachable from the menu and aliases include GatewayDetail", () => {
        const router = read("admin-front/src/router/index.ts");
        const sections = read("admin-front/src/layouts/sections.tsx");
        const aliases = read("admin-front/src/state/sandbox/index.ts");
        const mirrorRoutes = [...router.matchAll(/name:\s*"(SandboxMirror[A-Za-z]+)"/g)].map((match) => match[1]!);
        expect(mirrorRoutes.length).toBeGreaterThanOrEqual(20);
        const detailRoutes = new Set(["SandboxMirrorInboundWebhookDetail", "SandboxMirrorApplicationDetail", "SandboxMirrorPaymentLinkDetail", "SandboxMirrorPaymentAttemptDetail", "SandboxMirrorJournalEntryDetail", "SandboxMirrorGlAccountDetail", "SandboxMirrorMerchantDetail", "SandboxMirrorWalletDetail", "SandboxMirrorGatewayDetail", "SandboxMirrorGatewayWizard", "SandboxMirrorOperatorCaseDetail", "SandboxMirrorDisputeDetail", "SandboxMirrorAdjustmentDetail", "SandboxMirrorCashoutDetail", "SandboxMirrorReportsNeedsMigration", "SandboxMirrorReportsChromeNeedsMigration"]);
        // Some detail/migration routes are reached from their parent screens; every other mirror route is in the menu.
        for (const route of mirrorRoutes) {
            if (detailRoutes.has(route)) continue;
            expect(sections, `${route} missing from admin menu`).toContain(`name: "${route}"`);
        }
        expect(aliases).toContain('GatewayDetail: "SandboxMirrorGatewayDetail"');
    });

    test("admin gateway wizard and routes expose provider classification fields", () => {
        const wizard = read("admin-front/src/pages/gateways/wizard/[id].tsx");
        const environments = read("admin-front/src/components/gateway-wizard/StepEnvironments.tsx");
        const identity = read("admin-front/src/components/gateway-wizard/StepIdentity.tsx");
        const routes = read("admin-front/src/pages/routes/index.tsx");
        const gateways = read("admin-front/src/pages/gateways/index.tsx");
        const credentials = read("admin-front/src/pages/credential-sets/index.tsx");
        const registry = read("admin-front/src/tables/tableRegistry.ts");
        expect(wizard).toContain("buildGatewayAuthPayload");
        expect(wizard).toContain("authByEnv");
        expect(wizard).toContain("credentialIsolationErrors");
        expect(environments).toContain("Auth Method");
        expect(environments).toContain("PgProviderBadge");
        expect(identity).toContain("providerClassItems");
        expect(routes).toContain("buildRouteCreatePayload");
        expect(routes).toContain("routeProviderIdentity");
        expect(routes).toContain('key: "provider"');
        expect(routes).toContain("providerSource");
        expect(gateways).toContain("buildGatewayCreatePayload");
        expect(gateways).toContain('key: "provider"');
        expect(credentials).toContain("Provider identity");
        expect(credentials).toContain("providerEnvironment");
        expect(registry).toContain("providerSource");
        expect(registry).toContain("providerEnvironment");
    });

    test("every portal uses the shared @pg/ui Vapor component factory", () => {
        const entries = [
            "admin-front/src/utils/dc/index.ts",
            "merchant-front/src/utils/dc/index.ts",
            "checkout-front/src/utils/dc/index.ts",
            "fake-rails-front/src/utils/dc.ts",
        ];
        for (const entry of entries) {
            const source = read(entry);
            expect(source, entry).toContain('export { dc, defineComponent } from "@pg/ui"');
            expect(source, entry).not.toContain("computed(() => invokeRender");
        }
    });

    test("the checkout help drawer renders provider identity and test-mode copy", () => {
        const help = read("checkout-front/src/components/help/CheckoutHelpDrawer.tsx");
        expect(help).toContain("PgProviderBadge");
        expect(help).toContain("paySummaryProviderInput");
        expect(help).toContain("paySummaryTestModeNotice");
        expect(help).toContain("resolveTestMode");
        expect(help).toContain("This is a test payment. No real money will be charged.");
    });
});

test("demo seed keeps the one-time token out of notifications and links repeat seeds to sandbox tokens", () => {
    const page = read("merchant-front/src/pages/sandbox/overview/index.tsx");
    expect(page).toContain("persistent={!!seedResult.value?.testToken}");
    expect(page).toContain("<MonoRef value={seedResult.value.testToken}");
    expect(page).toContain("seedResult.value = null");
    expect(page).toContain('router.push({ name: "SandboxMirrorTokens" })');
    expect(page).not.toMatch(/showSnackBar.*testToken/);
});
