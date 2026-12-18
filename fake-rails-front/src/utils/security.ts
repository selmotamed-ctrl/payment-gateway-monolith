/** Pure helpers for the fake-rails frontend (postMessage target origin, redirect validation). */

const toOrigin = (value: unknown): string | null => {
    if (typeof value !== "string" || !value.trim()) {
        return null;
    }
    try {
        const u = new URL(value.trim());
        return u.protocol === "https:" || u.protocol === "http:" ? u.origin : null;
    } catch {
        return null;
    }
};

export interface CheckoutOriginConfig {
    /** Explicitly runtime-provided checkout origin (window.__FAKE_RAILS_CONFIG__). */
    checkoutOrigin?: unknown;
    /** Runtime allowlist of checkout origins; the configured origin must be listed here. */
    checkoutOriginAllowlist?: unknown;
    /** Alias accepted for older runtime configs. */
    allowedCheckoutOrigins?: unknown;
}

export interface CheckoutOriginSources {
    /** `window.location.ancestorOrigins?.[0]` (embedding parent origin). */
    ancestorOrigin?: unknown;
    /** `document.referrer` (browser-provided, validated as http/https). */
    referrer?: unknown;
    /** Runtime config object; build-time env origins are never trusted here. */
    runtimeConfig?: CheckoutOriginConfig | null;
}

export const readRuntimeCheckoutConfig = (): CheckoutOriginConfig | null => {
    if (typeof window === "undefined") return null;
    const candidate = (window as unknown as { __FAKE_RAILS_CONFIG__?: unknown }).__FAKE_RAILS_CONFIG__;
    return candidate && typeof candidate === "object" ? (candidate as CheckoutOriginConfig) : null;
};

/**
 * Origin the hosted widget may post messages to. Precedence:
 *   1. runtime embedding parent (`ancestorOrigins[0]`);
 *   2. an explicitly runtime-provided configured origin that is also in the runtime allowlist;
 *   3. validated `document.referrer` origin.
 * Never `"*"`. Build-time env values are not consulted. `null` means "do not post".
 */
export function resolveCheckoutOrigin(sources?: CheckoutOriginSources): string | null;
/** @deprecated legacy positional form retained for compatibility; never used by the widget. */
export function resolveCheckoutOrigin(configured: unknown, ancestorOrigin?: unknown, referrer?: unknown): string | null;
export function resolveCheckoutOrigin(
    inputOrConfigured: unknown,
    ancestorOrigin?: unknown,
    referrer?: unknown,
): string | null {
    if (inputOrConfigured === undefined || inputOrConfigured === null || typeof inputOrConfigured !== "object") {
        // Legacy positional callers (existing regression tests). The hosted widget always uses
        // the object form below, which requires an explicit allowlist for runtime configuration.
        const configured = toOrigin(inputOrConfigured);
        if (configured) return configured;
        return toOrigin(ancestorOrigin) ?? toOrigin(referrer);
    }
    const sources = inputOrConfigured as CheckoutOriginSources;
    const ancestor = toOrigin(sources.ancestorOrigin);
    if (ancestor) return ancestor;
    const config = sources.runtimeConfig ?? {};
    const configured = toOrigin(config.checkoutOrigin);
    const rawAllowlist = Array.isArray(config.checkoutOriginAllowlist)
        ? config.checkoutOriginAllowlist
        : Array.isArray(config.allowedCheckoutOrigins)
          ? config.allowedCheckoutOrigins
          : [];
    const allowlist = rawAllowlist.map(toOrigin).filter((origin): origin is string => Boolean(origin));
    if (configured && allowlist.includes(configured)) return configured;
    return toOrigin(sources.referrer);
}

/** Only absolute http(s) URLs (no credentials) may be navigated to. */
export const isSafeRedirectUrl = (url: unknown): boolean => {
    if (typeof url !== "string") {
        return false;
    }
    try {
        const u = new URL(url);
        return (u.protocol === "https:" || u.protocol === "http:") && !u.username && !u.password;
    } catch {
        return false;
    }
};

/**
 * Only same-origin absolute paths may be used as post-login redirect targets.
 * Rejects protocol-relative (`//host`), backslash variants, control characters
 * and absolute URLs so the login redirect cannot become an open redirect.
 */
export const isSafeInternalRedirect = (url: unknown): string | null => {
    if (typeof url !== "string") return null;
    const trimmed = url.trim();
    if (!trimmed.startsWith("/") || trimmed.startsWith("//") || trimmed.startsWith("/\\")) return null;
    if (/[\u0000-\u001f\u007f\\]/.test(trimmed)) return null;
    return trimmed;
};
