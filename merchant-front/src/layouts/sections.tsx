import { computed } from "vue";
import { hasOneOfAuthorities } from "@/state/user";
import type { UserAuthorityType } from "@/utils/authorities";
import { useLocale } from "@/utils/vael-compat";
import { localeVersion } from "@/plugins/localization";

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
    Applications: ["applications.read"],
    Links: ["links.read"],
    PosTerminals: ["pos.manage", "pos.operate"],
    PosScreen: ["pos.manage", "pos.operate"],
    Payments: ["payments.read"],
    Disputes: ["payments.read"],
    Cashouts: ["cashout.read", "cashout.request"],
    DeveloperTokens: ["tokens.read"],
    Webhooks: ["applications.read"],
    Credentials: ["credentials.manage"],
    Team: ["users.manage"],
    MerchantReports: ["reports.run"],
    MerchantReportsStudio: ["reports.studio"],
    MerchantReportsChrome: ["reports.studio"],
    MerchantReportsChromeNeedsMigration: ["reports.studio"],
    MerchantReportsNeedsMigration: ["reports.studio"],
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
                    if: () => hasOneOfAuthorities(["wallets.read", "statements.read"]),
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
                    if: () => hasOneOfAuthorities(["links.read", "links.create"]),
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
            routes: [
                { label: t("Sandbox Overview & Seeder"), name: "SandboxOverview", icon: "mdi-view-dashboard-outline" },
                { label: t("Sandbox Wallets"), name: "SandboxWallets", icon: "mdi-wallet-outline" },
                { label: t("Sandbox Applications"), name: "SandboxApplications", icon: "mdi-apps" },
                { label: t("Sandbox Checkout Links"), name: "SandboxLinks", icon: "mdi-link-variant" },
                { label: t("Sandbox Payments & Ledger"), name: "SandboxPayments", icon: "mdi-credit-card-outline" },
                { label: t("Fake Rails Test Accounts"), name: "SandboxAccounts", icon: "mdi-bank-outline" },
                { label: t("Sandbox API Keys & Webhooks"), name: "SandboxTokens", icon: "mdi-key-variant" },
            ],
        },
        {
            title: t("Sandbox Live Mirror"),
            icon: "mdi-monitor-multiple",
            routes: [
                { label: t("Sandbox Cash-Outs"), name: "SandboxMirrorCashouts", icon: "mdi-cash-fast" },
                { label: t("Sandbox Disputes"), name: "SandboxMirrorDisputes", icon: "mdi-scale-balance" },
                { label: t("Sandbox POS"), name: "SandboxMirrorPos", icon: "mdi-point-of-sale" },
                { label: t("Sandbox Credential Sets"), name: "SandboxMirrorCredentials", icon: "mdi-key-chain-variant" },
                { label: t("Sandbox Team & Roles"), name: "SandboxMirrorTeam", icon: "mdi-account-group-outline" },
                { label: t("Sandbox Webhooks"), name: "SandboxMirrorWebhooks", icon: "mdi-webhook" },
                { label: t("Sandbox Reports"), name: "SandboxMirrorReports", icon: "mdi-file-chart-outline" },
                { label: t("Sandbox Statements"), name: "SandboxMirrorStatements", icon: "mdi-file-document-outline" },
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
                    if: () => hasOneOfAuthorities(["applications.read"]),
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
                routes: section.routes.filter((route) => !route.if || route.if()),
            }))
            // A section whose every route is hidden must not render an empty header.
            .filter((section) => section.routes.length > 0);
    });
};
