import { computed } from "vue";
import { hasOneOfAuthorities } from "@/state/user";
import type { UserAuthorityType } from "@/utils/authorities";
import { useLocale } from "@/utils/vael-compat";
import { localeVersion } from "@/plugins/localization";
import { isSandboxEnabled } from "@/constants/env";

export type Route = {
    name: string;
    icon?: string;
    label: string;
    description?: string;
    if?: () => boolean;
};

export type Section = {
    title: string;
    icon?: string;
    routes: Route[];
    if?: () => boolean;
};

export const routesAuthorities: {
    [key: string]: undefined | null | UserAuthorityType[];
} = {
    Dashboard: ["stats.read"],
    Onboarding: [],
    Wallets: ["wallets.read"],
    WalletDetail: ["wallets.read"],
    Applications: ["applications.read"],
    ApplicationDetail: ["applications.read"],
    Links: ["links.read"],
    LinkDetail: ["links.read"],
    PosTerminals: ["pos.manage", "pos.operate"],
    PosScreen: ["pos.manage", "pos.operate"],
    Payments: ["payments.read"],
    PaymentDetail: ["payments.read"],
    Disputes: ["payments.read"],
    DisputeDetail: ["payments.read"],
    Cashouts: ["cashout.read", "cashout.request"],
    Statements: ["statements.read", "statements.export"],
    DeveloperTokens: ["tokens.read"],
    Webhooks: ["applications.read", "webhook:manage"],
    DeveloperEvents: ["applications.read", "tokens.read"],
    Credentials: ["credentials.manage"],
    Team: ["users.manage"],
    MerchantReports: ["reports.run"],
    MerchantReportsStudio: ["reports.studio"],
    MerchantReportsChrome: ["reports.studio"],
    MerchantReportsChromeNeedsMigration: ["reports.studio"],
    MerchantReportsNeedsMigration: ["reports.studio"],
    // Sandbox Studio and its Live mirror use the same authorities as the Live page.
    SandboxOverview: ["stats.read"],
    SandboxWallets: ["wallets.read"],
    SandboxWalletDetail: ["wallets.read"],
    SandboxApplications: ["applications.read"],
    SandboxApplicationDetail: ["applications.read"],
    SandboxLinks: ["links.read"],
    SandboxLinkDetail: ["links.read"],
    SandboxPayments: ["payments.read"],
    SandboxPaymentDetail: ["payments.read"],
    SandboxAccounts: ["wallets.read", "applications.read"],
    SandboxTokens: ["tokens.read"],
    SandboxMirrorCashouts: ["cashout.read", "cashout.request"],
    SandboxMirrorDisputes: ["payments.read"],
    SandboxMirrorDisputeDetail: ["payments.read"],
    SandboxMirrorPos: ["pos.manage", "pos.operate"],
    SandboxMirrorPosScreen: ["pos.manage", "pos.operate"],
    SandboxMirrorCredentials: ["credentials.manage"],
    SandboxMirrorTeam: ["users.manage"],
    SandboxMirrorWebhooks: ["applications.read", "webhook:manage"],
    SandboxMirrorTokens: ["tokens.read"],
    SandboxMirrorDeveloperEvents: ["applications.read", "tokens.read"],
    SandboxMirrorStatements: ["statements.read", "statements.export"],
    SandboxMirrorReports: ["reports.run"],
    SandboxMirrorReportsStudio: ["reports.studio"],
    SandboxMirrorReportsChrome: ["reports.studio"],
    SandboxMirrorReportsChromeNeedsMigration: ["reports.studio"],
    SandboxMirrorReportsNeedsMigration: ["reports.studio"],
};

const canAccessRoute = (routeName: string): boolean => {
    const required = routesAuthorities[routeName];
    return !required?.length || hasOneOfAuthorities(required);
};

export const useSections = () => {
    const { t, current } = useLocale();
    // A computed so the labels are re-translated when the locale changes; the
    // `current.value` read registers the dependency explicitly.
    return computed<Section[]>(() => {
        void current.value;
        void localeVersion.value;
        const sections: Section[] = [
        {
            title: t("Overview"),
            icon: "mdi-view-dashboard-outline",
            routes: [
                {
                    label: t("Dashboard"),
                    name: "Dashboard",
                    icon: "mdi-view-dashboard-outline",
                    if: () => hasOneOfAuthorities(["stats.read"]),
                },
                {
                    label: t("Merchant Onboarding"),
                    name: "Onboarding",
                    icon: "mdi-clipboard-account-outline",
                },
                {
                    label: t("Merchant Guide"),
                    name: "MerchantGuide",
                    icon: "mdi-book-open-variant",
                },
                {
                    label: t("Developer API Guide"),
                    name: "MerchantDeveloperGuide",
                    icon: "mdi-code-braces",
                },
            ],
        },
        {
            title: t("Money"),
            icon: "mdi-wallet-outline",
            routes: [
                {
                    label: t("Wallets"),
                    name: "Wallets",
                    icon: "mdi-wallet-outline",
                    if: () => canAccessRoute("Wallets"),
                },
                {
                    label: t("Cash-Outs"),
                    name: "Cashouts",
                    icon: "mdi-cash-fast",
                    if: () => hasOneOfAuthorities(["cashout.read", "cashout.request"]),
                },
                {
                    label: t("Statements"),
                    name: "Statements",
                    icon: "mdi-file-table-outline",
                    if: () => hasOneOfAuthorities(["statements.read", "statements.export"]),
                },
            ],
        },
        {
            title: t("Commerce"),
            icon: "mdi-storefront-outline",
            routes: [
                {
                    label: t("Payment Links"),
                    name: "Links",
                    icon: "mdi-link-variant",
                    if: () => canAccessRoute("Links"),
                },
                {
                    label: t("Applications"),
                    name: "Applications",
                    icon: "mdi-apps",
                    if: () => hasOneOfAuthorities(["applications.read"]),
                },
                {
                    label: t("POS Terminals"),
                    name: "PosTerminals",
                    icon: "mdi-point-of-sale",
                    if: () => hasOneOfAuthorities(["pos.manage", "pos.operate"]),
                },
                {
                    label: t("Payments"),
                    name: "Payments",
                    icon: "mdi-credit-card-outline",
                    if: () => hasOneOfAuthorities(["payments.read"]),
                },
                {
                    label: t("Disputes"),
                    name: "Disputes",
                    icon: "mdi-scale-unbalanced",
                    if: () => hasOneOfAuthorities(["payments.read"]),
                },
            ],
        },
        {
            title: t("Sandbox Studio (Testing & Training)"),
            icon: "mdi-flask-outline",
            if: () => isSandboxEnabled(),
            routes: [
                { label: t("Sandbox Overview & Seeder"), name: "SandboxOverview", icon: "mdi-view-dashboard-outline", if: () => hasOneOfAuthorities(["stats.read"]) },
                { label: t("Sandbox Wallets"), name: "SandboxWallets", icon: "mdi-wallet-outline", if: () => hasOneOfAuthorities(["wallets.read"]) },
                { label: t("Sandbox Applications"), name: "SandboxApplications", icon: "mdi-apps", if: () => hasOneOfAuthorities(["applications.read"]) },
                { label: t("Sandbox Checkout Links"), name: "SandboxLinks", icon: "mdi-link-variant", if: () => hasOneOfAuthorities(["links.read"]) },
                { label: t("Sandbox Payments & Ledger"), name: "SandboxPayments", icon: "mdi-credit-card-outline", if: () => hasOneOfAuthorities(["payments.read"]) },
                { label: t("Fake Rails Test Accounts"), name: "SandboxAccounts", icon: "mdi-bank-outline", if: () => hasOneOfAuthorities(["wallets.read", "applications.read"]) },
                { label: t("Sandbox API Keys & Webhooks"), name: "SandboxTokens", icon: "mdi-key-variant", if: () => hasOneOfAuthorities(["tokens.read"]) },
            ],
        },
        {
            title: t("Sandbox Live Mirror"),
            icon: "mdi-monitor-multiple",
            if: () => isSandboxEnabled(),
            routes: [
                { label: t("Sandbox Cash-Outs"), name: "SandboxMirrorCashouts", icon: "mdi-cash-fast", if: () => hasOneOfAuthorities(["cashout.read", "cashout.request"]) },
                { label: t("Sandbox Disputes"), name: "SandboxMirrorDisputes", icon: "mdi-scale-balance", if: () => hasOneOfAuthorities(["payments.read"]) },
                { label: t("Sandbox POS"), name: "SandboxMirrorPos", icon: "mdi-point-of-sale", if: () => hasOneOfAuthorities(["pos.manage", "pos.operate"]) },
                { label: t("Sandbox Credential Sets"), name: "SandboxMirrorCredentials", icon: "mdi-key-chain-variant", if: () => hasOneOfAuthorities(["credentials.manage"]) },
                { label: t("Sandbox Team & Roles"), name: "SandboxMirrorTeam", icon: "mdi-account-group-outline", if: () => hasOneOfAuthorities(["users.manage"]) },
                { label: t("Sandbox Webhooks"), name: "SandboxMirrorWebhooks", icon: "mdi-webhook", if: () => hasOneOfAuthorities(["applications.read", "webhook:manage"]) },
                { label: t("Sandbox API Tokens"), name: "SandboxMirrorTokens", icon: "mdi-key-variant", if: () => hasOneOfAuthorities(["tokens.read"]) },
                { label: t("Sandbox Reports"), name: "SandboxMirrorReports", icon: "mdi-file-chart-outline", if: () => hasOneOfAuthorities(["reports.run"]) },
                { label: t("Sandbox Report Studio"), name: "SandboxMirrorReportsStudio", icon: "mdi-file-edit-outline", if: () => hasOneOfAuthorities(["reports.studio"]) },
                { label: t("Sandbox Report Chrome"), name: "SandboxMirrorReportsChrome", icon: "mdi-page-layout-header-footer", if: () => hasOneOfAuthorities(["reports.studio"]) },
                { label: t("Sandbox Report Migration"), name: "SandboxMirrorReportsNeedsMigration", icon: "mdi-file-refresh-outline", if: () => hasOneOfAuthorities(["reports.studio"]) },
                { label: t("Sandbox Report Chrome Migration"), name: "SandboxMirrorReportsChromeNeedsMigration", icon: "mdi-file-refresh-outline", if: () => hasOneOfAuthorities(["reports.studio"]) },
                { label: t("Sandbox Statements"), name: "SandboxMirrorStatements", icon: "mdi-file-document-outline", if: () => hasOneOfAuthorities(["statements.read", "statements.export"]) },
                { label: t("Sandbox Events & OpenAPI"), name: "SandboxMirrorDeveloperEvents", icon: "mdi-code-braces", if: () => hasOneOfAuthorities(["applications.read", "tokens.read"]) },
            ],
        },
        {
            title: t("Developer"),
            icon: "mdi-code-braces",
            routes: [
                {
                    label: t("Developer Tokens"),
                    name: "DeveloperTokens",
                    icon: "mdi-key-variant",
                    if: () => hasOneOfAuthorities(["tokens.read"]),
                },
                {
                    label: t("Webhooks"),
                    name: "Webhooks",
                    icon: "mdi-webhook",
                    if: () => canAccessRoute("Webhooks"),
                },
                {
                    label: t("Events & OpenAPI"),
                    name: "DeveloperEvents",
                    icon: "mdi-code-braces",
                    if: () => hasOneOfAuthorities(["applications.read", "tokens.read"]),
                },
                {
                    label: t("Reports"),
                    name: "MerchantReports",
                    icon: "mdi-file-chart-outline",
                    if: () => hasOneOfAuthorities(["reports.run"]),
                },
                {
                    label: t("Report Branding"),
                    name: "MerchantReportsChrome",
                    icon: "mdi-palette-outline",
                    if: () => hasOneOfAuthorities(["reports.studio"]),
                },
                {
                    label: t("Needs Migration"),
                    name: "MerchantReportsNeedsMigration",
                    icon: "mdi-alert-decagram-outline",
                    if: () => hasOneOfAuthorities(["reports.studio"]),
                },
                {
                    label: t("Report Studio"),
                    name: "MerchantReportsStudio",
                    icon: "mdi-robot-outline",
                    if: () => hasOneOfAuthorities(["reports.studio"]),
                },
                {
                    label: t("Merchant Credentials"),
                    name: "Credentials",
                    icon: "mdi-key-chain",
                    if: () => hasOneOfAuthorities(["credentials.manage"]),
                },
                {
                    label: t("Team & Roles"),
                    name: "Team",
                    icon: "mdi-account-group",
                    if: () => hasOneOfAuthorities(["users.manage"]),
                },
            ],
        },
    ];
        return sections
            .filter((section) => !section.if || section.if())
            .map((section) => ({
                ...section,
                routes: section.routes.filter((route) => (!route.if || route.if()) && canAccessRoute(route.name)),
            }))
            // A section whose every route is hidden must not render an empty header.
            .filter((section) => section.routes.length > 0);
    });
};
