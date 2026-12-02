import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, test } from "vitest";

import { GOVERNANCE_RULES } from "../../packages/ui/src/testing/governanceAudit";

const REPO_ROOT = resolve(import.meta.dirname, "..", "..");
const read = (rel: string): string => readFileSync(join(REPO_ROOT, rel), "utf8");

const walk = (dir: string): string[] => {
    const out: string[] = [];
    for (const entry of readdirSync(dir)) {
        const path = join(dir, entry);
        if (statSync(path).isDirectory()) out.push(...walk(path));
        else if (/\.(ts|tsx)$/.test(entry)) out.push(path);
    }
    return out;
};

describe("Finalized frontend contracts", () => {
    test("the POS screen cancels through urlsMap.posScreenCancel", () => {
        const urls = read("merchant-front/src/constants/urlsMap/index.ts");
        expect(urls).toContain("posScreenCancel:");
        expect(urls).toContain("v1/merchant/pos/screens/${encodeURIComponent(code)}/cancel");

        const screen = read("merchant-front/src/pages/pos/screen/[code].tsx");
        expect(screen).toContain("urlsMap.posScreenCancel(code)");
        expect(screen).toContain("api.post(posScreenCancelPath(code()), {})");
        expect(screen).toContain("Cancel payment");
    });

    test("the checkout payer resets stale attempt state, uses the absolute status route and configures SDK drivers", () => {
        const page = read("checkout-front/src/pages/pay/[linkKey]/index.tsx");
        // A new link key must not inherit the previous attempt.
        expect(page).toMatch(/watch\(linkKey,\s*\(\)\s*=>\s*\{[\s\S]{0,80}resetAttemptState\(\)/);
        expect(page).toContain("clearAttemptId(linkKey.value)");
        expect(page).toContain('clearIdempotencyKey("initiate", linkKey.value)');
        expect(page).toContain("startStatusPolling");

        const urls = read("checkout-front/src/constants/urlsMap/index.ts");
        expect(urls).toContain("payStatusStream:");
        expect(urls).toContain("${getBaseUrl()}/v1/pay/");
        expect(urls).toContain("/status");

        const poller = read("checkout-front/src/utils/security/statusPolling.ts");
        expect(poller).toContain("nextPollDelay");
        expect(poller).toContain("isTerminalStatus");

        // Embedded widget SDKs expose configure/open/showLightbox; configure wins.
        const widget = read("checkout-front/src/components/renderers/EmbeddedWidgetRenderer.tsx");
        expect(widget).toContain("driver.configure ?? driver.open ?? driver.showLightbox");
        expect(widget).toContain("completeCallback");
        expect(widget).toContain("errorCallback");
        expect(widget).toContain("cancelCallback");

        // The edge owns the SSE status route.
        const edge = read("backend-rs/bins/checkout-edge/src/routes.rs");
        expect(edge).toContain('"/api/v1/pay/:linkKey/logs/:attemptId/status"');
    });

    test("client-event hints reject monetary labels (price/currency) at any depth", () => {
        const page = read("checkout-front/src/pages/pay/[linkKey]/index.tsx");
        const keysStart = page.indexOf("const FORBIDDEN_MONETARY_KEYS");
        const keysEnd = page.indexOf("]);", keysStart);
        const keys = page.slice(keysStart, keysEnd);
        for (const key of ["amount", "currency", "price", "total", "fee", "commission", "netamount", "grossamount"]) {
            expect(keys.toLowerCase()).toContain(`"${key}"`);
        }
        expect(page).toContain("normalizeFieldName");
        expect(page).toContain("stripMonetaryFields");
        expect(page).toContain("depth > 8");
    });

    test("approval rows deep-link into the tabbed settings/ops screens and the user menu exposes change-password", () => {
        const approvals = read("admin-front/src/pages/approvals/index.tsx");
        expect(approvals).toContain("const subjectRoute");
        expect(approvals).toContain('case "WORKER_CONTROL":');
        expect(approvals).toContain('{ name: "JobsOutbox", query: { tab: "workers", worker: row.subjectId } }');
        expect(approvals).toContain('case "FEATURE_FLAG":');
        expect(approvals).toContain('{ name: "AdminPlatformSettings", query: { tab: "flags-policies", flag: row.subjectId } }');
        expect(approvals).toContain('case "CONFIG_DEFINITION_OVERRIDE":');
        expect(approvals).toContain('{ name: "AdminPlatformSettings", query: { tab: "config-v1", key: row.subjectId } }');
        expect(approvals).toContain('case "CASHOUT_REQUEST":');
        expect(approvals).toContain('push(t("Currency"), context.currency ?? cashout?.currency)');

        // The target pages understand those tab values.
        const jobs = read("admin-front/src/pages/system/jobs-outbox/index.tsx");
        expect(jobs).toContain("route.query.tab");
        const settings = read("admin-front/src/pages/settings/platform/index.tsx");
        expect(settings).toContain('route.query.tab === "config-v1"');
        expect(settings).toContain('route.query.tab === "flags-policies"');

        const layout = read("admin-front/src/layouts/default.tsx");
        expect(layout).toContain('t("Change password")');
        expect(layout).toContain("urlsMap.authChangePassword");
        expect(layout).toContain("currentPassword");
        expect(layout).toContain("newPassword");
        expect(layout).toContain("loginRequired");

        const urls = read("admin-front/src/constants/urlsMap/index.ts");
        expect(urls).toContain('authChangePassword: "v1/admin/auth/change-password"');
    });

    test("pages consume the @pg/ui token system: no raw hex colours and no shim imports", () => {
        const hexRule = GOVERNANCE_RULES.find((rule) => rule.id === "UI-06");
        expect(hexRule).toBeDefined();
        expect(hexRule?.pagesOnly).toBe(true);
        const hex = new RegExp(hexRule!.regex.source, "g");

        for (const portal of ["admin-front", "merchant-front", "checkout-front", "fake-rails-front"]) {
            const pages = walk(join(REPO_ROOT, portal, "src/pages"));
            expect(pages.length).toBeGreaterThan(0);
            for (const file of pages) {
                const content = readFileSync(file, "utf8");
                const matches = [...content.matchAll(hex)].filter((match) => {
                    const before = content.slice(Math.max(0, (match.index ?? 0) - 8), match.index ?? 0);
                    return !before.endsWith('href="#') && !before.endsWith("url(#");
                });
                expect(matches, `${file} hardcodes a hex colour`).toHaveLength(0);
                expect(content, `${file} imports the Vuetify shim`).not.toContain("VuetifyShim");
                expect(content.toLowerCase()).not.toContain("from \"vael-ui");
            }
        }

        // The token layer is the single source of colour/spacing.
        const tokens = read("packages/ui/src/tokens/fintech-2026.css");
        for (const token of [
            "--pg-ink-primary",
            "--pg-bg-surface",
            "--pg-border-subtle",
            "--pg-space-page-desktop",
            "--pg-radius-md",
        ]) {
            expect(tokens).toContain(token);
        }
        const entry = read("packages/ui/src/tokens/index.css");
        expect(entry).toContain('@import "./fintech-2026.css"');
    });
});
