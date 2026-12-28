import type { RouteLocationNormalizedLoaded, RouteLocationRaw, Router } from "vue-router";

/**
 * Navigate back to the originating list without discarding its URL state.
 *
 * PgApiTable keeps its page, search, filters and sort in the query string, so
 * `router.back()` restores the exact originating view. When the detail page was
 * opened directly (shared link / refreshed tab) there is no useful history
 * entry and the caller's fallback route is used instead.
 */
export const goBack = (router: Router, fallback: RouteLocationRaw): void => {
    const state = router.options.history.state as { back?: string | null } | undefined;
    const back = typeof state?.back === "string" ? state.back : "";
    if (back && !back.startsWith("/login") && !back.startsWith("/accept-invitation")) {
        router.back();
        return;
    }
    void router.push(fallback);
};

const MIRRORABLE = new Set([
    "Dashboard",
    "Merchants",
    "MerchantDetail",
    "Wallets",
    "WalletDetail",
    "Applications",
    "ApplicationDetail",
    "PaymentLinks",
    "PaymentLinkDetail",
    "Transactions",
    "PaymentAttemptDetail",
    "InboundWebhooks",
    "InboundWebhookDetail",
    "JournalEntries",
    "JournalEntryDetail",
    "GlAccountDetail",
    "Disputes",
    "DisputeDetail",
    "Adjustments",
    "AdjustmentDetail",
    "CashOuts",
    "CashoutDetail",
    "Invariant",
    "PricingControls",
]);

/**
 * Resolve a related entity route inside the current execution plane.
 *
 * On a Sandbox Live Mirror page every relationship link must stay inside the
 * mirror (`SandboxMirror*`); on a Live page the plain route name is kept.
 */
export const relatedRouteName = (route: Pick<RouteLocationNormalizedLoaded, "name" | "meta">, liveName: string): string => {
    const current = String(route.name ?? "");
    if (route.meta?.sandboxMirror === true && current.startsWith("SandboxMirror") && MIRRORABLE.has(liveName)) {
        return `SandboxMirror${liveName}`;
    }
    return liveName;
};
