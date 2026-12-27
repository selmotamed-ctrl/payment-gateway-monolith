/** Deployment config takes precedence over the optional standalone Vite setting. */
export const resolveCheckoutBase = (runtime: unknown, merchantOrigin: string, vite?: unknown): string => {
    for (const candidate of [runtime, vite]) {
        if (typeof candidate !== "string" || !candidate.trim()) continue;
        try {
            const url = new URL(candidate.trim());
            if (["https:", "http:"].includes(url.protocol) && !url.username && !url.password) {
                return url.origin + url.pathname.replace(/\/+$/, "");
            }
        } catch {
            // Try the next source when a standalone build has incomplete configuration.
        }
    }

    // Older local deployments and Vite previews may lack runtime-config.js.
    const origin = new URL(merchantOrigin);
    if (["localhost", "127.0.0.1", "[::1]"].includes(origin.hostname)) {
        if (origin.port === "8085" || origin.port === "8082") origin.port = "8083";
        else if (origin.port === "5102") origin.port = "5103";
    }
    return origin.origin;
};

// index.html loads the immutable runtime config before the application bundle.
const checkoutBase = typeof window === "undefined" ? "" : resolveCheckoutBase(
    window.__PG_RUNTIME_CONFIG__?.checkoutBaseUrl,
    window.location.origin,
    import.meta.env.VITE_CHECKOUT_BASE_URL,
);

export const buildCheckoutUrl = (linkKey: string): string =>
    `${checkoutBase}/pay/${encodeURIComponent(linkKey)}`;
