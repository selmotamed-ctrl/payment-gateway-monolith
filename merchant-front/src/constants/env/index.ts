export const isDev = () => {
    return !!import.meta.env.DEV;
};

export const isSendNotFoundTranslations = () => {
    return isDev() && import.meta.env.VITE_SEND_NOT_FOUND_TRANSLATIONS === "YES";
};

/** Whether the deployment provisioned the parallel Sandbox core (`runtime-config.js`). */
export const isSandboxEnabled = (): boolean => {
    const runtimeConfig = typeof window === "undefined" ? undefined : window.__PG_RUNTIME_CONFIG__;
    if (typeof runtimeConfig?.sandboxEnabled === "boolean") return runtimeConfig.sandboxEnabled;
    return ["true", "1", "yes", "on"].includes(String(import.meta.env.VITE_SANDBOX_ENABLED ?? "").trim().toLowerCase());
};
