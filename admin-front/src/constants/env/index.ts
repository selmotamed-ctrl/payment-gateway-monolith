export const isDev = () => {
    return !!import.meta.env.DEV;
};

export const isSendNotFoundTranslations = () => {
    return isDev() && import.meta.env.VITE_SEND_NOT_FOUND_TRANSLATIONS === "YES";
};

const isEnabled = (value: string | undefined, fallback: boolean): boolean => {
    if (value === undefined || value.trim() === "") return fallback;
    return ["true", "1", "yes", "on"].includes(value.trim().toLowerCase());
};

export const areChecklistsVisible = () => {
    const runtimeConfig = typeof window === "undefined" ? undefined : window.__PG_RUNTIME_CONFIG__;
    if (typeof runtimeConfig?.showChecklists === "boolean") return runtimeConfig.showChecklists;
    if (typeof runtimeConfig?.showSnapshotExportChecklist === "boolean") return runtimeConfig.showSnapshotExportChecklist;
    return isEnabled(
        import.meta.env.VITE_SHOW_CHECKLISTS ?? import.meta.env.VITE_SHOW_SNAPSHOT_EXPORT_CHECKLIST,
        true,
    );
};

/**
 * Whether this deployment has a parallel Sandbox core (`runtime-config.js` `sandboxEnabled`).
 *
 * The Sandbox is a separate execution plane with its own core and database. When the deploy has no
 * sandbox, every `/api/v1/admin/sandbox/*` call answers `503 SANDBOX_NODE_UNAVAILABLE`; the portal
 * must not render the Sandbox menu or fire those requests. Fail closed when the runtime flag is
 * absent (a bare Vite dev server), and let local developers opt in with
 * `VITE_SANDBOX_ENABLED=true`.
 */
export const isSandboxEnabled = (): boolean => {
    const runtimeConfig = typeof window === "undefined" ? undefined : window.__PG_RUNTIME_CONFIG__;
    if (typeof runtimeConfig?.sandboxEnabled === "boolean") return runtimeConfig.sandboxEnabled;
    return isEnabled(import.meta.env.VITE_SANDBOX_ENABLED, false);
};

/** Public checkout URL that hosts `/verify/certificate/<publicId>`; empty when not configured. */
export const academyCertificateVerifyUrl = (): string => {
    const runtimeConfig = typeof window === "undefined" ? undefined : window.__PG_RUNTIME_CONFIG__;
    const configured = runtimeConfig?.academyCertificateVerifyUrl;
    return typeof configured === "string" ? configured.trim().replace(/\/+$/, "") : "";
};

export const areHelpPanelsVisible = () => {
    const runtimeConfig = typeof window === "undefined" ? undefined : window.__PG_RUNTIME_CONFIG__;
    if (typeof runtimeConfig?.showHelpPanels === "boolean") return runtimeConfig.showHelpPanels;
    return isEnabled(import.meta.env.VITE_SHOW_HELP_PANELS, true);
};
