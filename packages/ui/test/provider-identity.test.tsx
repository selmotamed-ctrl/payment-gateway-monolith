import { describe, expect, it, vi } from "vitest";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { mount, nextFrame } from "./helpers/render";
import {
    PgExecutionPlaneBanner,
    PgProviderBadge,
    PgProviderSummaryCard,
} from "../src/data/PgProviderIdentity";
import {
    PROVIDER_GLOSSARY,
    PROVIDER_GLOSSARY_KEYS,
    normalizeProviderIdentity,
    parseExecutionPlane,
    parseProviderEnvironment,
    parseProviderSource,
    providerBadgeKey,
    providerBadgeTone,
    providerDisplayName,
    providerIdentitySummary,
    providerLabels,
} from "../src/lib/providerIdentity";

const here = path.dirname(fileURLToPath(import.meta.url));
const providerCss = fs.readFileSync(path.resolve(here, "../src/tokens/parts/provider-identity.css"), "utf-8");

describe("provider identity normalization", () => {
    it("normalizes the three legal provider classes and tolerant spellings", () => {
        expect(parseProviderSource("emulated_fake_rails")).toBe("EMULATED_FAKE_RAILS");
        expect(parseProviderSource("OFFICIAL_PROVIDER")).toBe("OFFICIAL_PROVIDER");
        expect(parseProviderSource("official-provider")).toBe("OFFICIAL_PROVIDER");
        expect(parseProviderEnvironment("emulator")).toBe("EMULATOR");
        expect(parseProviderEnvironment("SANDBOX")).toBe("SANDBOX");
        expect(parseProviderEnvironment("PRODUCTION")).toBe("PRODUCTION");
        expect(parseExecutionPlane("LIVE")).toBe("LIVE");
        expect(parseExecutionPlane("sandbox")).toBe("SANDBOX");
        expect(providerBadgeKey("EMULATED_FAKE_RAILS", "EMULATOR")).toBe("emulated");
        expect(providerBadgeKey("OFFICIAL_PROVIDER", "SANDBOX")).toBe("official-sandbox");
        expect(providerBadgeKey("OFFICIAL_PROVIDER", "PRODUCTION")).toBe("official-live");
    });

    it("never guesses source or environment from a provider name, URL or legacy env", () => {
        expect(parseProviderSource("fake-rails")).toBe("EMULATED_FAKE_RAILS");
        expect(parseProviderSource("sadad")).toBe("UNKNOWN");
        expect(parseProviderEnvironment("LIVE")).toBe("UNKNOWN");
        expect(parseExecutionPlane("PRODUCTION")).toBe("UNKNOWN");
        const identity = normalizeProviderIdentity({
            family: "Sadad",
            providerSource: "",
            providerEnvironment: "",
            executionPlane: "",
        });
        expect(identity.source).toBe("UNKNOWN");
        expect(identity.environment).toBe("UNKNOWN");
        expect(identity.executionPlane).toBe("UNKNOWN");
        expect(identity.badgeKey).toBe("unclassified");
        expect(identity.displayNameEn).toBe("Sadad");
        expect(providerBadgeTone(identity.source, identity.environment)).toBe("neutral");
    });

    it("builds display names from explicit fields and honours explicit locale names", () => {
        const emulator = { family: "Sadad", providerSource: "EMULATED_FAKE_RAILS", providerEnvironment: "EMULATOR", executionPlane: "SANDBOX" };
        const sandbox = { family: "Sadad", providerSource: "OFFICIAL_PROVIDER", providerEnvironment: "SANDBOX", executionPlane: "SANDBOX" };
        const live = { family: "Sadad", providerSource: "OFFICIAL_PROVIDER", providerEnvironment: "PRODUCTION", executionPlane: "LIVE" };
        expect(providerDisplayName(emulator, "en")).toBe("Sadad — Emulator");
        expect(providerDisplayName(emulator, "ar")).toBe("Sadad — المحاكي");
        expect(providerDisplayName(sandbox, "en")).toBe("Sadad — Sandbox");
        expect(providerDisplayName(sandbox, "ar")).toBe("Sadad — بيئة الاختبار الرسمية");
        expect(providerDisplayName(live, "en")).toBe("Sadad — Live");
        expect(providerDisplayName({ ...live, displayNameEn: "Custom", displayNameAr: "مخصص" }, "ar")).toBe("مخصص");
        const labels = providerLabels(sandbox, "ar");
        expect(labels.source).toBe(PROVIDER_GLOSSARY.officialProvider.ar);
        expect(labels.environment).toBe(PROVIDER_GLOSSARY.providerTestApi.ar);
        expect(labels.executionPlane).toBe(PROVIDER_GLOSSARY.sandboxPlane.ar);
        const summary = providerIdentitySummary(emulator, "en");
        expect(summary.accessibleLabel).toContain("Sadad — Emulator");
        expect(summary.accessibleLabel).toContain("Emulated · Fake Rails");
        expect(summary.accessibleLabel).toContain("Emulator");
        expect(summary.accessibleLabel).toContain("Sandbox plane");
    });

    it("keeps every glossary entry Arabic (never an identity placeholder)", () => {
        expect(PROVIDER_GLOSSARY_KEYS.length).toBeGreaterThan(20);
        for (const entry of PROVIDER_GLOSSARY_KEYS) {
            expect(entry.en, entry.key).toBe(entry.key);
            expect(entry.ar.trim().length, entry.key).toBeGreaterThan(0);
            expect(entry.ar, entry.key).not.toBe(entry.en);
        }
    });
});

describe("PgProviderBadge", () => {
    it("renders distinct source and environment badges with identity attributes", async () => {
        const { el, unmount } = mount(PgProviderBadge, {
            provider: {
                family: "Sadad",
                providerSource: "EMULATED_FAKE_RAILS",
                providerEnvironment: "EMULATOR",
                executionPlane: "SANDBOX",
            },
            showPlane: true,
            showDisplayName: true,
        });
        await nextFrame();
        const badge = el.querySelector(".pg-provider-badge") as HTMLElement;
        expect(badge.dataset.providerSource).toBe("EMULATED_FAKE_RAILS");
        expect(badge.dataset.providerEnvironment).toBe("EMULATOR");
        expect(badge.dataset.executionPlane).toBe("SANDBOX");
        expect(badge.dataset.badgeKey).toBe("emulated");
        expect(badge.querySelector(".pg-provider-badge__name")?.textContent).toBe("Sadad — Emulator");
        expect(badge.querySelector('[data-part="source"] .pg-badge__label')?.textContent).toBe("Emulated · Fake Rails");
        expect(badge.querySelector('[data-part="source"]')?.classList.contains("pg-badge--warning")).toBe(true);
        expect(badge.querySelector('[data-part="environment"] .pg-badge__label')?.textContent).toBe("Emulator");
        expect(badge.querySelector('[data-part="plane"] .pg-badge__label')?.textContent).toBe("Sandbox plane");
        expect(badge.querySelector('[data-part="source"] svg.pg-icon')).not.toBeNull();
        unmount();
    });

    it("renders official sandbox and official live with different tones and icons", async () => {
        const sandbox = mount(PgProviderBadge, {
            providerSource: "OFFICIAL_PROVIDER",
            providerEnvironment: "SANDBOX",
            executionPlane: "SANDBOX",
        });
        await nextFrame();
        expect(sandbox.el.querySelector('[data-part="source"]')?.classList.contains("pg-badge--info")).toBe(true);
        expect(sandbox.el.querySelector('[data-part="environment"] .pg-badge__label')?.textContent).toBe("Provider test API");
        sandbox.unmount();

        const live = mount(PgProviderBadge, {
            providerSource: "OFFICIAL_PROVIDER",
            providerEnvironment: "PRODUCTION",
            executionPlane: "LIVE",
        });
        await nextFrame();
        expect(live.el.querySelector('[data-part="source"]')?.classList.contains("pg-badge--success")).toBe(true);
        expect(live.el.querySelector('[data-part="environment"] .pg-badge__label')?.textContent).toBe("Provider live API");
        live.unmount();
    });

    it("renders an explicit unclassified badge when fields are absent", async () => {
        const { el, unmount } = mount(PgProviderBadge, { family: "Legacy" });
        await nextFrame();
        expect(el.textContent).toContain("Unclassified provider");
        expect(el.textContent).toContain("Unclassified environment");
        expect((el.querySelector(".pg-provider-badge") as HTMLElement).dataset.badgeKey).toBe("unclassified");
        unmount();
    });

    it("supports segmented default and subtle checkout variants with semantic plane dot", async () => {
        const segmented = mount(PgProviderBadge, {
            providerSource: "EMULATED_FAKE_RAILS",
            providerEnvironment: "EMULATOR",
            executionPlane: "SANDBOX",
            showPlane: true,
            size: "sm",
        });
        await nextFrame();
        const segEl = segmented.el.querySelector(".pg-provider-badge") as HTMLElement;
        expect(segEl.dataset.variant).toBe("segmented");
        expect(segEl.classList.contains("pg-provider-badge--segmented")).toBe(true);
        expect(segEl.querySelector(".pg-provider-badge__track")).not.toBeNull();
        expect(segEl.querySelector(".pg-provider-badge__dot--warning")).not.toBeNull();
        segmented.unmount();

        const subtle = mount(PgProviderBadge, {
            providerSource: "OFFICIAL_PROVIDER",
            providerEnvironment: "PRODUCTION",
            executionPlane: "LIVE",
            showEnvironment: false,
            showPlane: false,
            variant: "subtle",
            size: "sm",
        });
        await nextFrame();
        const subEl = subtle.el.querySelector(".pg-provider-badge") as HTMLElement;
        expect(subEl.dataset.variant).toBe("subtle");
        expect(subEl.classList.contains("pg-provider-badge--subtle")).toBe(true);
        expect(subEl.querySelector('[data-part="environment"]')).toBeNull();
        expect(subEl.querySelector('[data-part="plane"]')).toBeNull();
        subtle.unmount();
    });

    it("uses tokens only for its additional styles", () => {
        expect(providerCss).toContain(".pg-provider-badge");
        expect(providerCss).toContain("var(--pg-ink-primary)");
        expect(providerCss).not.toMatch(/#[0-9a-fA-F]{3,8}\b/);
    });

    it("keeps segmented capsules single-line inside tables to prevent pill clipping", () => {
        expect(providerCss).toContain("flex-wrap: nowrap;");
        expect(providerCss).toContain(".pg-table-shell .pg-provider-badge--segmented .pg-provider-badge__track");
        expect(providerCss).toContain("max-width: none;");
        expect(providerCss).toContain("border-radius: var(--pg-radius-md);");
    });
});

describe("PgProviderSummaryCard", () => {
    it("shows source, environment, plane, provenance, credential state and readiness", async () => {
        const { el, unmount } = mount(PgProviderSummaryCard, {
            provider: {
                family: "Sadad",
                providerSource: "EMULATED_FAKE_RAILS",
                providerEnvironment: "EMULATOR",
                executionPlane: "SANDBOX",
                provenance: "EMULATOR_FIXTURE",
                provenanceDetail: "v2",
                credentialState: "VERIFIED",
                readiness: "READY",
            },
        });
        await nextFrame();
        const card = el.querySelector(".pg-provider-summary-card") as HTMLElement;
        expect(card.dataset.providerSource).toBe("EMULATED_FAKE_RAILS");
        expect(card.textContent).toContain("Provider identity");
        expect(card.textContent).toContain("Sadad — Emulator");
        expect(card.textContent).toContain("Emulated · Fake Rails");
        expect(card.textContent).toContain("Emulator fixture (v2)");
        expect(card.textContent).toContain("Verified credential");
        expect(card.textContent).toContain("READY");
        expect(card.querySelector(".pg-description-list")).not.toBeNull();
        unmount();
    });

    it("shows a dash for unknown provenance/readiness and unclassified labels", async () => {
        const { el, unmount } = mount(PgProviderSummaryCard, { family: "Unknown" });
        await nextFrame();
        expect(el.textContent).toContain("Unclassified provider");
        expect(el.textContent).toContain("Unknown provenance");
        expect(el.textContent).toContain("Untested credential");
        unmount();
    });
});

describe("PgExecutionPlaneBanner", () => {
    it("renders a warning Sandbox banner with the exit action", async () => {
        const onExit = vi.fn();
        const { el, unmount } = mount(PgExecutionPlaneBanner, {
            plane: "SANDBOX",
            onExit: (() => () => onExit()) as any,
        });
        await nextFrame();
        const alert = el.querySelector(".pg-alert") as HTMLElement;
        expect(alert.classList.contains("pg-alert--warning")).toBe(true);
        expect(alert.getAttribute("role")).toBe("alert");
        expect(alert.textContent).toContain("Sandbox execution plane");
        expect(alert.textContent).toContain("isolated Sandbox plane");
        expect(alert.querySelector('[data-part="plane"]')?.textContent).toContain("Sandbox plane");
        const button = alert.querySelector("button.pg-btn") as HTMLButtonElement;
        expect(button.textContent).toContain("Exit sandbox");
        button.click();
        expect(onExit).toHaveBeenCalledTimes(1);
        unmount();
    });

    it("renders an informational Live banner without Sandbox wording", async () => {
        const { el, unmount } = mount(PgExecutionPlaneBanner, {
            plane: "LIVE",
            providerSource: "OFFICIAL_PROVIDER",
            providerEnvironment: "PRODUCTION",
            family: "Sadad",
        });
        await nextFrame();
        const alert = el.querySelector(".pg-alert") as HTMLElement;
        expect(alert.classList.contains("pg-alert--info")).toBe(true);
        expect(alert.textContent).toContain("Live execution plane");
        expect(alert.textContent).toContain("Provider live API");
        expect(alert.textContent).not.toContain("Exit sandbox");
        unmount();
    });
});
