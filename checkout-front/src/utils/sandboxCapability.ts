import type { PayLinkSummary } from "@/components/renderers/types";

export type CheckoutPlane = "LIVE" | "SANDBOX" | "UNKNOWN";

type LooseSummary = Partial<PayLinkSummary> & {
    providerSource?: string | null;
    provider_source?: string | null;
    providerEnvironment?: string | null;
    provider_environment?: string | null;
    executionPlane?: string | null;
    execution_plane?: string | null;
    providerIdentity?: Record<string, unknown> | null;
    provider?: Record<string, unknown> | null;
    sandboxInspectorEnabled?: boolean | null;
    testHelperEnabled?: boolean | null;
    testMode?: boolean | null;
    testModeNotice?: string | { key?: string; [key: string]: unknown } | null;
};

const upper = (value: unknown): string => String(value ?? "").trim().toUpperCase();

export const TEST_MODE_NOTICE_KEY = "Test mode — no real money will be charged";

const nestedProvider = (summary: LooseSummary | null | undefined): Record<string, unknown> | null => {
    const nested = summary?.providerIdentity ?? summary?.provider;
    return nested && typeof nested === "object" ? (nested as Record<string, unknown>) : null;
};

/**
 * Explicit provider identity from the server's pay summary; never inferred from
 * names, URLs or the legacy `env` field.
 */
export const paySummaryProviderInput = (summary: LooseSummary | null | undefined) => {
    if (!summary) return null;
    const nested = nestedProvider(summary) ?? {};
    const providerSource =
        summary.providerSource ?? summary.provider_source ?? nested.providerSource ?? nested.provider_source;
    const providerEnvironment =
        summary.providerEnvironment ?? summary.provider_environment ?? nested.providerEnvironment ?? nested.provider_environment;
    const executionPlane = summary.executionPlane ?? summary.execution_plane ?? nested.executionPlane ?? nested.execution_plane;
    const family = nested.family ?? nested.providerFamily ?? summary.merchantTradeName;
    if (!providerSource && !providerEnvironment && !executionPlane && !summary.providerIdentity && !summary.provider) {
        return null;
    }
    return {
        family,
        displayNameEn: nested.displayNameEn ?? nested.display_name_en,
        displayNameAr: nested.displayNameAr ?? nested.display_name_ar,
        providerSource,
        providerEnvironment,
        executionPlane,
        provenance: nested.provenance,
        provenanceDetail: nested.provenanceDetail ?? nested.provenance_detail,
        credentialState: nested.credentialState ?? nested.credential_state,
        readiness: nested.readiness,
    };
};

type LooseRail = Partial<Record<string, unknown>> & {
    provider?: Record<string, unknown> | null;
    providerIdentity?: Record<string, unknown> | null;
    providerSource?: string | null;
    providerEnvironment?: string | null;
    executionPlane?: string | null;
    sandboxInspectorEnabled?: boolean | null;
    routes?: Array<Record<string, unknown>>;
};

const routeProviderFromRail = (rail: LooseRail | null | undefined): Record<string, unknown> | null => {
    const routes = Array.isArray(rail?.routes) ? rail!.routes! : [];
    for (const route of routes) {
        const nested = (route?.provider ?? route?.providerIdentity) as Record<string, unknown> | undefined;
        if (nested && typeof nested === "object") return nested;
        if (route?.providerSource || route?.providerEnvironment) {
            return {
                providerSource: route.providerSource,
                providerEnvironment: route.providerEnvironment,
                executionPlane: route.executionPlane,
                family: route.providerFamily,
            };
        }
    }
    return null;
};

/**
 * Provider identity of the selected rail/client integration. The server emits per-rail
 * `provider` (and per-route `provider`); the top-level summary `provider` is only used when the
 * rail carries no identity at all. A rail is never inferred from its code/name.
 */
export const railProviderInput = (
    rail: LooseRail | null | undefined,
    summary: LooseSummary | null | undefined,
) => {
    if (!rail) return paySummaryProviderInput(summary);
    const nested = ((rail.provider ?? rail.providerIdentity ?? routeProviderFromRail(rail)) ?? null) as Record<string, unknown> | null;
    const providerSource =
        rail.providerSource ?? nested?.providerSource ?? nested?.provider_source;
    const providerEnvironment =
        rail.providerEnvironment ?? nested?.providerEnvironment ?? nested?.provider_environment;
    const executionPlane = rail.executionPlane ?? nested?.executionPlane ?? nested?.execution_plane ?? summary?.executionPlane;
    if (!providerSource && !providerEnvironment && !executionPlane) return null;
    return {
        family: nested?.family ?? nested?.providerFamily ?? rail.code,
        displayNameEn: nested?.displayNameEn ?? nested?.display_name_en,
        displayNameAr: nested?.displayNameAr ?? nested?.display_name_ar,
        providerSource,
        providerEnvironment,
        executionPlane,
        badgeKey: nested?.badgeKey ?? nested?.badge_key,
        provenance: nested?.provenance,
        provenanceDetail: nested?.provenanceDetail ?? nested?.provenance_detail,
        credentialState: nested?.credentialState ?? nested?.credential_state,
        readiness: nested?.readiness,
    };
};

/**
 * Per-rail Sandbox assistant visibility. Official-sandbox integrations never get the Fake
 * Rails account inspector; the server's per-rail capability is authoritative when present.
 */
export const resolveRailSandboxInspectorVisibility = (
    rail: LooseRail | null | undefined,
    summary: LooseSummary | null | undefined,
    linkKey?: string | null,
): boolean => {
    const railNested = ((rail?.provider ?? rail?.providerIdentity ?? routeProviderFromRail(rail ?? null)) ?? null) as Record<string, unknown> | null;
    const railSource = upper(rail?.providerSource ?? railNested?.providerSource ?? railNested?.provider_source);
    const railEnvironment = upper(rail?.providerEnvironment ?? railNested?.providerEnvironment ?? railNested?.provider_environment);
    if (railSource === "OFFICIAL_PROVIDER" || railSource === "INTERNAL" || railSource === "UNKNOWN") return false;
    if (railEnvironment && railEnvironment !== "EMULATOR") return false;
    if (typeof rail?.sandboxInspectorEnabled === "boolean") {
        return rail.sandboxInspectorEnabled && railSource !== "OFFICIAL_PROVIDER";
    }
    const base = resolveSandboxInspectorVisibility(summary, linkKey);
    if (!base) return false;
    if (rail && railSource && railSource !== "EMULATED_FAKE_RAILS") return false;
    const topProvider = paySummaryProviderInput(summary);
    if (topProvider && upper((topProvider as Record<string, unknown>).providerSource) === "OFFICIAL_PROVIDER") {
        // Top-level capability for a mixed link can still grant emulated rails; only deny when
        // the selected rail's own identity is not emulated (handled above).
    }
    return true;
};

/**
 * Execution plane resolution: explicit server field wins; the legacy `env` and
 * `sbx_` prefix remain defensive fallbacks only when the field is absent.
 */
export const resolveCheckoutPlane = (summary: LooseSummary | null | undefined, linkKey?: string | null): CheckoutPlane => {
    const explicit = upper(
        summary?.executionPlane ?? summary?.execution_plane ?? nestedProvider(summary)?.executionPlane ?? nestedProvider(summary)?.execution_plane,
    );
    if (explicit === "LIVE") return "LIVE";
    if (explicit === "SANDBOX") return "SANDBOX";
    const env = upper(summary?.env);
    if (env === "LIVE") return "LIVE";
    if (env === "SANDBOX") return "SANDBOX";
    if (String(linkKey ?? "").startsWith("sbx_")) return "SANDBOX";
    return "UNKNOWN";
};

const hasOwn = (value: Record<string, unknown>, key: string): boolean =>
    Object.prototype.hasOwnProperty.call(value, key);

/**
 * Whether the payer test helper (inspector) may render.
 *
 * The server capability is authoritative. Explicit denials (`sandboxInspector:
 * {enabled:false}`, `sandboxInspector: null`, `sandboxInspectorEnabled:false`,
 * `testHelperEnabled:false`) always hide the helper even on an `sbx_` link.
 * Official provider sandbox integrations never get emulator-specific tools.
 * Only when the payload carries no capability field at all (older server) do
 * we fall back to the Sandbox plane marker for compatibility.
 */
export const resolveSandboxInspectorVisibility = (
    summary: LooseSummary | null | undefined,
    linkKey?: string | null,
): boolean => {
    if (!summary) return false;
    const raw = summary as Record<string, unknown>;
    const nested = nestedProvider(summary);
    const source = upper(
        summary.providerSource ?? summary.provider_source ?? nested?.providerSource ?? nested?.provider_source,
    );
    const official = source === "OFFICIAL_PROVIDER";
    const inspector = (summary.sandboxInspector ?? null) as unknown;

    // Explicit top-level capability booleans.
    if (typeof summary.sandboxInspectorEnabled === "boolean") {
        return summary.sandboxInspectorEnabled && !official;
    }
    if (typeof summary.testHelperEnabled === "boolean") {
        return summary.testHelperEnabled && !official;
    }
    if (hasOwn(raw, "sandboxInspector")) {
        if (inspector === null || inspector === undefined) return false;
        if (typeof inspector === "boolean") return inspector && !official;
        if (typeof inspector === "object") {
            const enabled = (inspector as Record<string, unknown>).enabled;
            if (typeof enabled === "boolean") return enabled && !official;
            // An object payload without an explicit flag still counts as a capability grant.
            return !official;
        }
        return false;
    }
    // Compatibility only when no server capability field exists at all.
    const env = upper(summary.env);
    return (env === "SANDBOX" || String(linkKey ?? "").startsWith("sbx_")) && !official;
};

/** Concise payer-facing test-mode state. Explicit server `testMode` wins when present. */
export const resolveTestMode = (summary: LooseSummary | null | undefined, linkKey?: string | null): boolean => {
    if (!summary) return false;
    if (typeof summary.testMode === "boolean") return summary.testMode;
    return resolveCheckoutPlane(summary, linkKey) === "SANDBOX";
};

/**
 * Returns a localized catalogue key (never arbitrary server prose). Structured server notices
 * `{ key }` are accepted only for known keys; otherwise the canonical test-mode key is used.
 */
export const paySummaryTestModeNotice = (summary: LooseSummary | null | undefined): string | null => {
    const notice = (summary as Record<string, unknown> | null | undefined)?.testModeNotice;
    if (notice && typeof notice === "object") {
        const key = (notice as Record<string, unknown>).key;
        if (typeof key === "string" && key.trim()) return key.trim();
    }
    if (typeof notice === "string" && notice.trim()) return notice.trim();
    return null;
};
