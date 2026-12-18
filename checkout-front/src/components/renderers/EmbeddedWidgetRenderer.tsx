import { dc } from "@/utils/dc";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {PgAlert, PgButton, PgSpinner} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {ThemedText} from "@pg/ui";
import type { EmbeddedClientAction } from "./types";
import {
    createBridgeHandler,
    getEmbedAllowlist,
    isAllowedEmbedUrl,
    isNonProductionBuild,
    normalizeOrigins,
    planEmbedScripts,
    sanitizeSandbox,
} from "@/utils/security/embedPolicy";

export type EmbeddedWidgetRendererProps = {
    action: EmbeddedClientAction;
    error?: string | null;
    /** Payer context used to fill the provider's `config_template` placeholders. */
    amount?: string | null;
    currency?: string | null;
    reference?: string | null;
    language?: "ar" | "en";
    onReady?: () => void;
    onCallback?: (payload: { event: string; data: Record<string, unknown> }) => void;
    onError?: (message: string) => void;
};

type EmbeddedSdk = {
    configure?: (config: Record<string, unknown>) => void;
    open?: (config: Record<string, unknown>) => void;
    showLightbox?: (config: Record<string, unknown>) => void;
};

const embedAllowlist = getEmbedAllowlist(isNonProductionBuild());

const SCRIPT_TIMEOUT_MS = 12_000;

/** The global entry points the seeded widget drivers expose (Fake Rails and the real providers). */
const SDK_GLOBALS: Record<string, () => EmbeddedSdk | null> = {
    MOAMALAT_LIGHTBOX_V2: () => {
        const lightbox = (window as unknown as { Lightbox?: { Checkout?: EmbeddedSdk } }).Lightbox;
        return lightbox?.Checkout ?? null;
    },
    MOAMALAT_LIGHTBOX: () => {
        const lightbox = (window as unknown as { Lightbox?: { Checkout?: EmbeddedSdk } }).Lightbox;
        return lightbox?.Checkout ?? null;
    },
    MPGS_HOSTED_SESSION: () => {
        const session = (window as unknown as { PaymentSession?: EmbeddedSdk }).PaymentSession;
        return session ?? null;
    },
    MPGS_HOSTED: () => {
        const session = (window as unknown as { PaymentSession?: EmbeddedSdk }).PaymentSession;
        return session ?? null;
    },
};

/**
 * Resolve a server-provided SDK driver. Built-ins cover the legacy global names; with a generic
 * driver the server names the global or a dotted path (for example `ProviderWidget.Checkout`),
 * so official providers are not tied to this hard-coded list.
 */
const resolveSdkDriver = (driverName: string): EmbeddedSdk | null => {
    if (SDK_GLOBALS[driverName]) {
        return SDK_GLOBALS[driverName]?.() ?? null;
    }
    const scope = window as unknown as Record<string, unknown>;
    const direct = scope[driverName];
    if (direct && typeof direct === "object") {
        const candidate = direct as EmbeddedSdk;
        if (typeof candidate.configure === "function" || typeof candidate.open === "function" || typeof candidate.showLightbox === "function") {
            return candidate;
        }
    }
    if (driverName.includes(".")) {
        const resolved = driverName.split(".").reduce<unknown>((target, segment) => {
            if (!target || typeof target !== "object") return undefined;
            return (target as Record<string, unknown>)[segment];
        }, scope);
        if (resolved && typeof resolved === "object") {
            return resolved as EmbeddedSdk;
        }
    }
    return null;
};

/** Provider-neutral callback event names (never Fake Rails branded for official providers). */
export const EMBED_EVENT_COMPLETE = "complete_callback";
export const EMBED_EVENT_ERROR = "error_callback";
export const EMBED_EVENT_CANCEL = "cancel_callback";

type LoadState = "LOADING" | "READY" | "ERROR";

const resolveConfigIframe = (action: EmbeddedClientAction, allowlist: ReadonlySet<string>): string | null => {
    const config = (action.config ?? {}) as Record<string, unknown>;
    const candidates = [
        action.iframe_src,
        config.iframe_src,
        config.iframeSrc,
        config.widget_url,
        config.widgetUrl,
        config.hosted_url,
        config.hostedUrl,
    ];
    for (const candidate of candidates) {
        if (isAllowedEmbedUrl(candidate, allowlist)) {
            return candidate as string;
        }
    }
    return null;
};

const tram = (date: Date): string => {
    const pad = (value: number) => String(value).padStart(2, "0");
    return `${date.getFullYear()}${pad(date.getMonth() + 1)}${pad(date.getDate())}${pad(date.getHours())}${pad(date.getMinutes())}${pad(date.getSeconds())}`;
};

export const EmbeddedWidgetRenderer = dc(
    (props: EmbeddedWidgetRendererProps) => {
        const { t } = useLocale();
        const state = ref<LoadState>("LOADING");
        const localError = ref<string | null>(null);
        const iframeRef = ref<HTMLIFrameElement | null>(null);
        const containerRef = ref<HTMLElement | null>(null);
        const containerId = `checkout-embed-${props.action.sdk_driver || "widget"}`;

        let disposed = false;
        let configured = false;
        let timer: number | null = null;
        let scriptNodes: HTMLScriptElement[] = [];

        // The server-configured widget origins extend (never replace) the
        // built-in provider allow-list.
        const widgetAllowlist = computed(
            () => new Set([...embedAllowlist, ...normalizeOrigins(props.action.allowed_origins)]),
        );
        const scriptPlan = computed(() =>
            planEmbedScripts(props.action.script_urls, props.action.script_sri_hashes, widgetAllowlist.value),
        );
        const iframeSrc = computed(() => resolveConfigIframe(props.action, widgetAllowlist.value));

        /** `config_template` placeholders the payer page can safely resolve itself. */
        const runtimeValues = computed<Record<string, string>>(() => {
            const now = new Date();
            return {
                amount: props.amount ?? "",
                currency: props.currency ?? "",
                merchantReference: props.reference ?? "",
                reference: props.reference ?? "",
                sessionId: props.reference ?? "",
                trxDateTime: tram(now),
                language: props.language ?? "en",
            };
        });

        const interpolateConfig = (): Record<string, unknown> => {
            const source = (props.action.config ?? {}) as Record<string, unknown>;
            const values = runtimeValues.value;
            const output: Record<string, unknown> = {};
            for (const [key, value] of Object.entries(source)) {
                if (typeof value !== "string") {
                    output[key] = value;
                    continue;
                }
                if (!value.includes("{{")) {
                    output[key] = value;
                    continue;
                }
                let unresolved = false;
                const rendered = value.replace(/\{\{\s*([A-Za-z0-9_]+)\s*\}\}/g, (_match, name: string) => {
                    const replacement = values[name];
                    if (replacement === undefined || replacement === "") {
                        unresolved = true;
                        return "";
                    }
                    return replacement;
                });
                // Never hand the provider a literal `{{secureHash}}`: an unresolved
                // placeholder is dropped rather than sent as data.
                if (!unresolved) {
                    output[key] = rendered;
                }
            }
            return output;
        };

        const clearTimer = () => {
            if (timer !== null) {
                window.clearTimeout(timer);
                timer = null;
            }
        };

        const cleanupScripts = () => {
            for (const node of scriptNodes) {
                node.remove();
            }
            scriptNodes = [];
        };

        const fail = (message: string) => {
            clearTimer();
            if (disposed) {
                return;
            }
            state.value = "ERROR";
            localError.value = message;
            props.onError?.(message);
        };

        let lastForward: { signature: string; at: number } | null = null;

        const forward = (payload: { event: string; data: Record<string, unknown> }) => {
            // A provider SDK and our window bridge can both observe the same
            // postMessage (the SDK's callback plus our listener). Forward it once.
            const signature = `${payload.event}|${Object.keys(payload.data)
                .sort()
                .map((key) => `${key}=${String(payload.data[key])}`)
                .join("&")}`;
            const now = Date.now();
            if (lastForward && lastForward.signature === signature && now - lastForward.at < 750) {
                return;
            }
            lastForward = { signature, at: now };
            props.onCallback?.(payload);
        };

        const emitCallback = (event: string, payload: unknown) => {
            const data =
                payload && typeof payload === "object" && !Array.isArray(payload)
                    ? { ...(payload as Record<string, unknown>) }
                    : { value: payload };
            forward({ event, data });
        };

        const markReady = () => {
            if (disposed || configured) {
                return;
            }
            configured = true;
            clearTimer();
            state.value = "READY";
            props.onReady?.();
        };

        const configureDriver = () => {
            if (disposed || configured || state.value === "ERROR") {
                return;
            }
            const driver = resolveSdkDriver(props.action.sdk_driver);
            if (!driver) {
                fail(t("The secure payment window is not available. Choose another payment method."));
                return;
            }
            const entry = driver.configure ?? driver.open ?? driver.showLightbox;
            if (typeof entry !== "function") {
                fail(t("The secure payment window could not be opened."));
                return;
            }
            try {
                entry.call(driver, {
                    ...interpolateConfig(),
                    containerId,
                    completeCallback: (payload: unknown) => emitCallback(EMBED_EVENT_COMPLETE, payload),
                    errorCallback: (payload: unknown) => emitCallback(EMBED_EVENT_ERROR, payload),
                    cancelCallback: (payload: unknown) => emitCallback(EMBED_EVENT_CANCEL, payload),
                });
                markReady();
            } catch {
                fail(t("The secure payment window could not be opened."));
            }
        };

        const mount = () => {
            if (disposed) {
                return;
            }
            clearTimer();
            cleanupScripts();
            configured = false;
            localError.value = null;
            props.onError?.("");
            state.value = "LOADING";

            // An explicit (or config-supplied) iframe is complete on its own.
            if (iframeSrc.value) {
                markReady();
                return;
            }

            const plan = scriptPlan.value;
            if (!plan.length) {
                // No script to load: either the merchant already injected the SDK
                // globally or this rail cannot render.
                configureDriver();
                return;
            }

            timer = window.setTimeout(() => {
                fail(t("The secure payment window could not be loaded. Check your connection and try again."));
            }, SCRIPT_TIMEOUT_MS);

            let pending = plan.length;
            plan.forEach(({ url, integrity }) => {
                const script = document.createElement("script");
                script.src = url;
                script.async = true;
                script.referrerPolicy = "no-referrer";
                script.integrity = integrity;
                script.crossOrigin = "anonymous";
                script.setAttribute("data-checkout-embed", "1");
                const settle = (ok: boolean) => {
                    if (disposed) {
                        return;
                    }
                    pending -= 1;
                    if (!ok) {
                        fail(t("The secure payment window could not be loaded. Check your connection and try again."));
                        return;
                    }
                    if (pending === 0) {
                        configureDriver();
                    }
                };
                script.addEventListener("load", () => settle(true), { once: true });
                script.addEventListener("error", () => settle(false), { once: true });
                scriptNodes.push(script);
                document.head.appendChild(script);
            });
        };

        const bridgeHandler = (event: MessageEvent) => {
            // A same-origin `iframe_src` (the local Fake Rails widget, or a
            // merchant-hosted page) posts back to its own origin. The provider
            // allow-list does not contain the checkout origin, so add it only for
            // the frame we own and still require `event.source === iframe`.
            const src = iframeSrc.value;
            const sameOriginFrame = Boolean(src) && new URL(src as string).origin === window.location.origin;
            const allowedOrigins = sameOriginFrame
                ? [...(props.action.allowed_origins ?? []), window.location.origin]
                : props.action.allowed_origins;
            return createBridgeHandler({
                allowedOrigins,
                getIframeWindow: () => iframeRef.value?.contentWindow ?? null,
                onCallback: (payload) => forward(payload),
            })(event);
        };

        watch(
            () =>
                `${props.action.sdk_driver}|${props.action.iframe_src ?? ""}|${
                    props.reference ?? ""
                }|${(props.action.script_urls ?? []).join(",")}`,
            () => mount(),
        );

        onBeforeUnmount(() => {
            disposed = true;
            clearTimer();
            cleanupScripts();
            window.removeEventListener("message", bridgeHandler);
        });

        onMounted(() => {
            window.addEventListener("message", bridgeHandler);
            mount();
        });

        const showIframe = computed(() => state.value !== "ERROR" && Boolean(iframeSrc.value));

        return () => {
            const iframeAllowed = Boolean(iframeSrc.value);
            return (
                <ThemedView style={{ gap: "14px", width: "100%" }}>
                    <ThemedText
                        type="defaultSemiBold"
                        style={{ fontSize: "17px", color: "var(--pg-ink-primary)" }}
                    >
                        {t("Embedded Widget")}
                    </ThemedText>

                    {(props.error || localError.value) && (
                        <PgAlert tone="danger" density="compact">
                            {props.error || localError.value}
                        </PgAlert>
                    )}

                    {state.value === "LOADING" && (
                        <div
                            style={{
                                display: "flex",
                                alignItems: "center",
                                justifyContent: "center",
                                gap: "10px",
                                minHeight: "120px",
                                color: "var(--pg-ink-muted)",
                                fontSize: "13px",
                            }}
                        >
                            <PgSpinner indeterminate size={22} color="primary" />
                            <span>{t("Loading secure payment")}</span>
                        </div>
                    )}

                    {showIframe.value && (
                        <iframe
                            ref={iframeRef}
                            src={iframeSrc.value ?? ""}
                            sandbox={sanitizeSandbox(props.action.iframe_sandbox)}
                            referrerpolicy="no-referrer"
                            title={t("Embedded Widget")}
                            style={{
                                width: "100%",
                                minHeight: "420px",
                                border: "1px solid var(--pg-border-subtle)",
                                borderRadius: "var(--pg-radius-md)",
                                backgroundColor: "var(--pg-bg-surface)",
                            }}
                        ></iframe>
                    )}

                    {!iframeAllowed && (
                        <div
                            ref={containerRef}
                            id={containerId}
                            data-sdk-driver={props.action.sdk_driver}
                            style={{
                                width: "100%",
                                color: "var(--pg-ink-muted)",
                                fontSize: "12px",
                            }}
                        ></div>
                    )}

                    {state.value === "ERROR" && (
                        <PgButton variant="tonal" onClick={mount}>
                            {t("Retry")}
                        </PgButton>
                    )}
                </ThemedView>
            );
        };
    },
    {
        props: ["action", "error", "amount", "currency", "reference", "language", "onReady", "onCallback", "onError"],
    },
);

export default EmbeddedWidgetRenderer;
