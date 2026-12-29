import { ref } from "vue";

export const sandboxMode = ref(false);

export const setSandboxMode = (value: boolean): void => {
    sandboxMode.value = value;
};

export const SANDBOX_PATH_PREFIX = "/sandbox";

export const isSandboxPath = (path: string): boolean =>
    path === SANDBOX_PATH_PREFIX || path.startsWith(`${SANDBOX_PATH_PREFIX}/`);

export const sandboxMirrorPath = (url: string): string => {
    const raw = String(url ?? "");
    if (!sandboxMode.value) return raw;
    const leading = raw.startsWith("/") ? "/" : "";
    const path = raw.replace(/^\/?/, "");
    if (path.startsWith("v1/admin/sandbox/")) return raw;
    if (path.startsWith("v1/admin/")) return `${leading}v1/admin/sandbox/mirror/${path.slice("v1/admin/".length)}`;
    return raw;
};

export const sandboxMirrorAbsolute = (url: string): string => {
    const raw = String(url ?? "");
    if (!sandboxMode.value) return raw;
    // Already Sandbox-minted/mirrored URLs must never be rewritten twice.
    if (/\/v1\/admin\/sandbox\/mirror\//.test(raw)) return raw;
    return raw.replace(/\/v1\/admin\//, "/v1/admin/sandbox/mirror/");
};


export const SANDBOX_ROUTE_ALIASES: Record<string, string> = {
    Dashboard: "SandboxMirrorDashboard",
    Merchants: "SandboxMirrorMerchants",
    MerchantDetail: "SandboxMirrorMerchantDetail",
    Wallets: "SandboxMirrorWallets",
    WalletDetail: "SandboxMirrorWalletDetail",
    Applications: "SandboxMirrorApplications",
    PaymentLinks: "SandboxMirrorPaymentLinks",
    PaymentLinkDetail: "SandboxMirrorPaymentLinkDetail",
    PaymentAttemptDetail: "SandboxMirrorPaymentAttemptDetail",
    InboundWebhooks: "SandboxMirrorInboundWebhooks",
    JournalEntryDetail: "SandboxMirrorJournalEntryDetail",
    ApplicationDetail: "SandboxMirrorApplicationDetail",
    InboundWebhookDetail: "SandboxMirrorInboundWebhookDetail",
    Transactions: "SandboxMirrorTransactions",
    Approvals: "SandboxMirrorApprovals",
    AuditLog: "SandboxMirrorAuditLog",
    OperatorCases: "SandboxMirrorOperatorCases",
    OperatorCaseDetail: "SandboxMirrorOperatorCaseDetail",
    Disputes: "SandboxMirrorDisputes",
    DisputeDetail: "SandboxMirrorDisputeDetail",
    Adjustments: "SandboxMirrorAdjustments",
    AdjustmentDetail: "SandboxMirrorAdjustmentDetail",
    CashOuts: "SandboxMirrorCashOuts",
    CashoutDetail: "SandboxMirrorCashoutDetail",
    Reconciliation: "SandboxMirrorReconciliation",
    PricingControls: "SandboxMirrorPricing",
    Profitability: "SandboxMirrorProfitability",
    Liquidity: "SandboxMirrorLiquidity",
    JournalEntries: "SandboxMirrorJournalEntries",
    GlAccountDetail: "SandboxMirrorGlAccountDetail",
    Invariant: "SandboxMirrorInvariant",
    FinancialIntegrity: "SandboxMirrorFinancialIntegrity",
    CredentialSets: "SandboxMirrorCredentialSets",
    Gateways: "SandboxMirrorGateways",
    GatewayDetail: "SandboxMirrorGatewayDetail",
    GatewayWizard: "SandboxMirrorGatewayWizard",
    Rails: "SandboxMirrorRails",
    GatewayRoutes: "SandboxMirrorGatewayRoutes",
    ReportsCatalog: "SandboxMirrorReportsCatalog",
    ReportsStudio: "SandboxMirrorReportsStudio",
    ReportsChrome: "SandboxMirrorReportsChrome",
    ReportsNeedsMigration: "SandboxMirrorReportsNeedsMigration",
    ReportsChromeNeedsMigration: "SandboxMirrorReportsChromeNeedsMigration",
    ReportsMerchantReports: "SandboxMirrorReportsMerchantReports",
    AdminPlatformSettings: "SandboxMirrorPlatformSettings",
    JobsOutbox: "SandboxMirrorJobsOutbox",
    SystemObjectStorage: "SandboxMirrorObjectStorage",
};
