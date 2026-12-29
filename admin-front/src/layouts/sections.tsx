import { computed } from "vue";
import { hasAllAuthorities, hasOneOfAuthorities } from "@/state/user";
import { resolveRouteRequirement } from "@/utils/routeAuthorities";
import { isSandboxEnabled } from "@/constants/env";

const canOpenRoute = (name: string): boolean => {
    const requirement = resolveRouteRequirement(name);
    return (
        requirement.allowed &&
        hasOneOfAuthorities(requirement.authorities) &&
        (requirement.allAuthorities?.length ? hasAllAuthorities(requirement.allAuthorities) : true)
    );
};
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

export { routesAuthorities } from "@/utils/routeAuthorities";

export const routesRoles: {
    [key: string]: undefined | null | string[];
} = {
    AmlCases: ["COMPLIANCE", "MLRO"],
    AmlScreenings: ["COMPLIANCE", "MLRO"],
    AmlRules: ["COMPLIANCE", "MLRO"],
    AmlReports: ["COMPLIANCE", "MLRO"],
    AmlReportingStudio: ["COMPLIANCE", "MLRO"],
    Incidents: ["COMPLIANCE", "MLRO"],
    FilingAdapters: ["COMPLIANCE", "MLRO"],
    AdminAcademyTeam: ["SECURITY_ADMIN"],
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
                },
            ],
        },
        {
            title: t("Reporting"),
            icon: "mdi-file-chart-outline",
            routes: [
                {
                    label: t("Report Catalog"),
                    name: "ReportsCatalog",
                    icon: "mdi-file-chart-outline",
                    if: () => hasOneOfAuthorities(["reports.draft", "report_engine:run", "report_engine:author", "report:review", "report:approve", "security:write"]),
                },
                {
                    label: t("Report Studio"),
                    name: "ReportsStudio",
                    icon: "mdi-robot-outline",
                    if: () => hasOneOfAuthorities(["reports.studio", "reports.draft", "report_engine:author", "report:review", "report:approve", "security:write"]),
                },
                {
                    label: t("Report Headers & Footers"),
                    name: "ReportsChrome",
                    icon: "mdi-page-layout-header-footer",
                    if: () => hasOneOfAuthorities(["reports.studio", "security:write"]),
                },
                {
                    label: t("Needs Migration"),
                    name: "ReportsNeedsMigration",
                    icon: "mdi-alert-decagram-outline",
                    if: () => hasOneOfAuthorities(["reports.studio", "reports.draft", "report_engine:author", "report:review", "report:approve", "security:read", "security:write"]),
                },
                {
                    label: t("Merchant Reports"),
                    name: "ReportsMerchantReports",
                    icon: "mdi-account-file-text-outline",
                    if: () => hasOneOfAuthorities(["report:review", "report:approve", "security:read", "security:write"]),
                },
            ],
        },
        {
            title: t("Onboarding"),
            icon: "mdi-account-convert-outline",
            routes: [
                {
                    label: t("Join Requests"),
                    name: "JoinRequests",
                    icon: "mdi-clipboard-account-outline",
                    if: () => hasOneOfAuthorities(["joinrequests.review"]),
                },
                {
                    label: t("KYB Review"),
                    name: "KybReview",
                    icon: "mdi-file-certificate-outline",
                    if: () => hasOneOfAuthorities(["kyb.review"]),
                },
                {
                    label: t("Merchants"),
                    name: "Merchants",
                    icon: "mdi-storefront-outline",
                    if: () => hasOneOfAuthorities(["merchants.read", "support.read_merchant"]),
                },
                {
                    label: t("Wallets"),
                    name: "Wallets",
                    icon: "mdi-wallet-outline",
                    if: () => canOpenRoute("Wallets"),
                },
                {
                    label: t("Applications & Channels"),
                    name: "Applications",
                    icon: "mdi-application-cog-outline",
                    if: () => canOpenRoute("Applications"),
                },
            ],
        },
        {
            title: t("Governance"),
            icon: "mdi-shield-check-outline",
            routes: [
                {
                    label: t("Approvals"),
                    name: "Approvals",
                    icon: "mdi-clipboard-check-outline",
                    if: () => hasOneOfAuthorities(["approvals.approve", "approvals.reject"]),
                },
                {
                    label: t("Audit Log"),
                    name: "AuditLog",
                    icon: "mdi-history",
                    if: () => hasOneOfAuthorities(["security:read"]),
                },
                {
                    label: t("Admin Users"),
                    name: "AdminUsers",
                    icon: "mdi-account-cog-outline",
                    if: () => canOpenRoute("AdminUsers"),
                },
                {
                    label: t("Roles"),
                    name: "AdminRoles",
                    icon: "mdi-shield-key-outline",
                    if: () => canOpenRoute("AdminRoles"),
                },
                {
                    label: t("AML Cases"),
                    name: "AmlCases",
                    icon: "mdi-scale-balance",
                    if: () => hasOneOfAuthorities(["aml.read_confidential"]),
                },
                {
                    label: t("AML Screenings"),
                    name: "AmlScreenings",
                    icon: "mdi-magnify-scan",
                    if: () => hasOneOfAuthorities(["aml.read_confidential"]),
                },
                {
                    label: t("AML Rules"),
                    name: "AmlRules",
                    icon: "mdi-tune-variant",
                    if: () => hasOneOfAuthorities(["aml.read_confidential"]),
                },
                {
                    label: t("AML Reports"),
                    name: "AmlReports",
                    icon: "mdi-file-report-outline",
                    if: () => hasOneOfAuthorities(["aml.read_confidential"]),
                },
                {
                    label: t("Reporting Studio"),
                    name: "AmlReportingStudio",
                    icon: "mdi-xml",
                    if: () => hasOneOfAuthorities(["aml.read_confidential"]),
                },
                {
                    label: t("Incidents"),
                    name: "Incidents",
                    icon: "mdi-alert-decagram-outline",
                    if: () => hasOneOfAuthorities(["aml.read_confidential"]),
                },
                {
                    label: t("Filing Adapters"),
                    name: "FilingAdapters",
                    icon: "mdi-send-check-outline",
                    if: () => hasOneOfAuthorities(["aml.read_confidential"]),
                },
            ],
        },
        {
            title: t("Operations"),
            icon: "mdi-cog-outline",
            routes: [
                {
                    label: t("Payment links"), name: "PaymentLinks", icon: "mdi-link-variant", if: () => canOpenRoute("PaymentLinks"),
                },
                {
                    label: t("Payment attempts"),
                    name: "Transactions",
                    icon: "mdi-swap-horizontal-circle-outline",
                    if: () => canOpenRoute("Transactions"),
                },
                {
                    label: t("Operator Cases"),
                    name: "OperatorCases",
                    icon: "mdi-lifebuoy",
                    if: () => hasOneOfAuthorities(["case:read", "operator:read"]),
                },
                {
                    label: t("Inquiry Schedule"),
                    name: "GatewayInquirySchedules",
                    icon: "mdi-radar",
                    if: () => hasOneOfAuthorities(["case:read", "operator:read"]),
                },
                {
                    label: t("Disputes"),
                    name: "Disputes",
                    icon: "mdi-scale-unbalanced",
                    if: () => hasOneOfAuthorities(["dispute:read"]),
                },
                {
                    label: t("Adjustments"),
                    name: "Adjustments",
                    icon: "mdi-swap-horizontal-bold",
                    if: () => hasOneOfAuthorities(["adjustments.propose"]),
                },
                {
                    label: t("Cash-Outs"),
                    name: "CashOuts",
                    icon: "mdi-cash-fast",
                    if: () => hasOneOfAuthorities(["cashout.process"]),
                },
                {
                    label: t("Reconciliation"),
                    name: "Reconciliation",
                    icon: "mdi-file-table-outline",
                    if: () => hasOneOfAuthorities(["reconciliation.run", "reconciliation.resolve"]),
                },
                {
                    label: t("Backups"),
                    name: "SystemBackups",
                    icon: "mdi-backup-restore",
                    if: () => hasOneOfAuthorities(["security:read", "gateway:read"]),
                },
                {
                    label: t("Object & Asset Storage"),
                    name: "SystemObjectStorage",
                    icon: "mdi-database-lock-outline",
                    if: () => hasOneOfAuthorities(["system:storage:read", "system:storage:admin", "system:storage:legal-hold"]),
                },
                { label: t("Inbound webhooks"), name: "InboundWebhooks", icon: "mdi-webhook", if: () => canOpenRoute("InboundWebhooks") },
                {
                    label: t("Jobs & Outbox"),
                    name: "JobsOutbox",
                    icon: "mdi-tray-full",
                    if: () => canOpenRoute("JobsOutbox"),
                },
                {
                    label: t("Platform Settings"),
                    name: "AdminPlatformSettings",
                    icon: "mdi-cog-transfer-outline",
                    if: () => canOpenRoute("AdminPlatformSettings"),
                },
                {
                    label: t("Checkout Help"),
                    name: "AdminCheckoutHelp",
                    icon: "mdi-help-circle-outline",
                    if: () => canOpenRoute("AdminCheckoutHelp"),
                },
            ],
        },
        {
            title: t("Finance"),
            icon: "mdi-finance",
            routes: [
                {
                    label: t("Pricing & Limits"),
                    name: "PricingControls",
                    icon: "mdi-tune-variant",
                    if: () => canOpenRoute("PricingControls"),
                },
                {
                    label: t("Profitability"),
                    name: "Profitability",
                    icon: "mdi-chart-line",
                    if: () => hasOneOfAuthorities(["profit.read"]),
                },
                {
                    label: t("Liquidity"),
                    name: "Liquidity",
                    icon: "mdi-water",
                    if: () => hasOneOfAuthorities(["liquidity.read"]),
                },
                {
                    label: t("Journal Entries"),
                    name: "JournalEntries",
                    icon: "mdi-book-open-page-variant-outline",
                    if: () => canOpenRoute("JournalEntries"),
                },
                {
                    label: t("Ledger Audit & Invariant"),
                    name: "Invariant",
                    icon: "mdi-scale-balance",
                    if: () => hasOneOfAuthorities(["profit.read", "liquidity.read"]),
                },
                {
                    label: t("Financial Integrity"),
                    name: "FinancialIntegrity",
                    icon: "mdi-shield-check-outline",
                    if: () => hasOneOfAuthorities(["profit.read", "liquidity.read"]),
                },
            ],
        },
        {
            title: t("Gateways"),
            icon: "mdi-connection",
            routes: [
                {
                    label: t("Gateways"),
                    name: "Gateways",
                    icon: "mdi-router",
                    if: () => hasOneOfAuthorities(["gateways.edit"]),
                },
                {
                    label: t("Credential Sets"),
                    name: "CredentialSets",
                    icon: "mdi-key-chain-variant",
                    if: () => canOpenRoute("CredentialSets"),
                },
                {
                    label: t("Rails"),
                    name: "Rails",
                    icon: "mdi-transit-connection-variant",
                    if: () => hasOneOfAuthorities(["gateways.edit"]),
                },
                {
                    label: t("Routes"),
                    name: "GatewayRoutes",
                    icon: "mdi-map-marker-path",
                    if: () => hasOneOfAuthorities(["gateways.edit"]),
                },
            ],
        },
        {
            title: t("Sandbox & Fake Rails"),
            icon: "mdi-flask-outline",
            if: () => isSandboxEnabled(),
            routes: [
                {
                    label: t("Sandbox Overview"),
                    name: "SandboxOverview",
                    icon: "mdi-view-dashboard-outline",
                    if: () => canOpenRoute("SandboxOverview"),
                },
                {
                    label: t("Sandbox Merchants"),
                    name: "SandboxMerchants",
                    icon: "mdi-storefront-outline",
                    if: () => canOpenRoute("SandboxMerchants"),
                },
                {
                    label: t("Fake Rails Accounts & Clearing"),
                    name: "SandboxFakeRails",
                    icon: "mdi-bank-outline",
                    if: () => canOpenRoute("SandboxFakeRails"),
                },
            ],
        },
        {
            title: t("Sandbox Live Mirror"),
            icon: "mdi-monitor-multiple",
            if: () => isSandboxEnabled(),
            routes: [
                { label: t("Sandbox Dashboard"), name: "SandboxMirrorDashboard", icon: "mdi-view-dashboard-outline", if: () => canOpenRoute("SandboxMirrorDashboard") },
                { label: t("Sandbox Merchants"), name: "SandboxMirrorMerchants", icon: "mdi-storefront-outline", if: () => canOpenRoute("SandboxMirrorMerchants") },
                { label: t("Sandbox Wallets"), name: "SandboxMirrorWallets", icon: "mdi-wallet-outline", if: () => canOpenRoute("SandboxMirrorWallets") },
                { label: t("Sandbox Applications"), name: "SandboxMirrorApplications", icon: "mdi-apps", if: () => canOpenRoute("SandboxMirrorApplications") },
                { label: t("Payment links"), name: "SandboxMirrorPaymentLinks", icon: "mdi-link-variant", if: () => canOpenRoute("SandboxMirrorPaymentLinks") },
                { label: t("Inbound webhooks"), name: "SandboxMirrorInboundWebhooks", icon: "mdi-webhook", if: () => canOpenRoute("SandboxMirrorInboundWebhooks") },
                { label: t("Payment attempts"), name: "SandboxMirrorTransactions", icon: "mdi-credit-card-outline", if: () => canOpenRoute("SandboxMirrorTransactions") },
                { label: t("Sandbox Approvals"), name: "SandboxMirrorApprovals", icon: "mdi-check-decagram-outline", if: () => canOpenRoute("SandboxMirrorApprovals") },
                { label: t("Sandbox Disputes"), name: "SandboxMirrorDisputes", icon: "mdi-scale-balance", if: () => canOpenRoute("SandboxMirrorDisputes") },
                { label: t("Sandbox Cash-Outs"), name: "SandboxMirrorCashOuts", icon: "mdi-cash-fast", if: () => canOpenRoute("SandboxMirrorCashOuts") },
                { label: t("Sandbox Adjustments"), name: "SandboxMirrorAdjustments", icon: "mdi-tune-variant", if: () => canOpenRoute("SandboxMirrorAdjustments") },
                { label: t("Sandbox Reconciliation"), name: "SandboxMirrorReconciliation", icon: "mdi-clipboard-check-outline", if: () => canOpenRoute("SandboxMirrorReconciliation") },
                { label: t("Sandbox Operator Cases"), name: "SandboxMirrorOperatorCases", icon: "mdi-clipboard-account-outline", if: () => canOpenRoute("SandboxMirrorOperatorCases") },
                { label: t("Sandbox Pricing"), name: "SandboxMirrorPricing", icon: "mdi-finance", if: () => canOpenRoute("SandboxMirrorPricing") },
                { label: t("Sandbox Profitability"), name: "SandboxMirrorProfitability", icon: "mdi-chart-line", if: () => canOpenRoute("SandboxMirrorProfitability") },
                { label: t("Sandbox Liquidity"), name: "SandboxMirrorLiquidity", icon: "mdi-water", if: () => canOpenRoute("SandboxMirrorLiquidity") },
                { label: t("Sandbox Journal Entries"), name: "SandboxMirrorJournalEntries", icon: "mdi-book-open-variant", if: () => canOpenRoute("SandboxMirrorJournalEntries") },
                { label: t("Sandbox Invariant"), name: "SandboxMirrorInvariant", icon: "mdi-scale-balance", if: () => canOpenRoute("SandboxMirrorInvariant") },
                { label: t("Sandbox Financial Integrity"), name: "SandboxMirrorFinancialIntegrity", icon: "mdi-shield-check-outline", if: () => canOpenRoute("SandboxMirrorFinancialIntegrity") },
                { label: t("Sandbox Credential Sets"), name: "SandboxMirrorCredentialSets", icon: "mdi-key-chain-variant", if: () => canOpenRoute("SandboxMirrorCredentialSets") },
                { label: t("Sandbox Gateways & Routes"), name: "SandboxMirrorGateways", icon: "mdi-connection", if: () => canOpenRoute("SandboxMirrorGateways") },
                { label: t("Sandbox Rails"), name: "SandboxMirrorRails", icon: "mdi-transit-connection-variant", if: () => canOpenRoute("SandboxMirrorRails") },
                { label: t("Sandbox Routes"), name: "SandboxMirrorGatewayRoutes", icon: "mdi-map-marker-path", if: () => canOpenRoute("SandboxMirrorGatewayRoutes") },
                { label: t("Sandbox Audit Logs"), name: "SandboxMirrorAuditLog", icon: "mdi-history", if: () => canOpenRoute("SandboxMirrorAuditLog") },
                { label: t("Sandbox Platform Settings"), name: "SandboxMirrorPlatformSettings", icon: "mdi-cog-outline", if: () => canOpenRoute("SandboxMirrorPlatformSettings") },
                { label: t("Sandbox Jobs & Outbox"), name: "SandboxMirrorJobsOutbox", icon: "mdi-cog-sync-outline", if: () => canOpenRoute("SandboxMirrorJobsOutbox") },
                { label: t("Sandbox Object Storage"), name: "SandboxMirrorObjectStorage", icon: "mdi-database-outline", if: () => canOpenRoute("SandboxMirrorObjectStorage") },
                { label: t("Sandbox Reports"), name: "SandboxMirrorReportsCatalog", icon: "mdi-file-chart-outline", if: () => canOpenRoute("SandboxMirrorReportsCatalog") },
                { label: t("Sandbox Report Studio"), name: "SandboxMirrorReportsStudio", icon: "mdi-file-edit-outline", if: () => canOpenRoute("SandboxMirrorReportsStudio") },
                { label: t("Sandbox Report Chrome"), name: "SandboxMirrorReportsChrome", icon: "mdi-page-layout-header-footer", if: () => canOpenRoute("SandboxMirrorReportsChrome") },
                { label: t("Sandbox Report Migration"), name: "SandboxMirrorReportsNeedsMigration", icon: "mdi-file-refresh-outline", if: () => canOpenRoute("SandboxMirrorReportsNeedsMigration") },
                { label: t("Sandbox Report Chrome Migration"), name: "SandboxMirrorReportsChromeNeedsMigration", icon: "mdi-file-refresh-outline", if: () => canOpenRoute("SandboxMirrorReportsChromeNeedsMigration") },
                { label: t("Sandbox Merchant Reports"), name: "SandboxMirrorReportsMerchantReports", icon: "mdi-file-document-outline", if: () => canOpenRoute("SandboxMirrorReportsMerchantReports") },
            ],
        },
        {
            title: t("Learning"),
            icon: "mdi-school-outline",
            routes: [
                {
                    label: t("Interactive Guide"),
                    name: "AdminGuide",
                    icon: "mdi-book-open-variant",
                },
                {
                    label: t("Employee Academy"),
                    name: "AdminAcademy",
                    icon: "mdi-school-outline",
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
