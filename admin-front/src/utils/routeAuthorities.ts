/**
 * Route -> authority table for the admin router guard (pure TS, unit-tested).
 *
 * The core/edge enforce the real authorities; this table is advisory UI gating.
 * The server projects its coarse `resource:action` names into portal `resource.action`
 * keys and always keeps the raw names in `authoritiesMap` (core-back/lib/auth/uiAuthorities.ts),
 * so entries may use either vocabulary. `AUTHORITY_ALIASES` normalises the raw colon names to
 * their portal equivalents so the guard accepts both without renaming anything server-side.
 *
 * Default-deny: an authenticated route name that is neither in `routesAuthorities` nor in
 * `PUBLIC_FOR_AUTHENTICATED` is refused by the guard.
 */
export const routesAuthorities: Record<string, string[]> = {
    JoinRequests: ["joinrequests.review"],
    JoinRequestNew: ["joinrequests.review"],
    JoinRequestDetail: ["joinrequests.review"],
    KybReview: ["kyb.review"],
    KybReviewDetail: ["kyb.review"],
    Merchants: ["merchants.read", "support.read_merchant"],
    MerchantDetail: ["merchants.read", "support.read_merchant"],
    Wallets: ["merchants.read", "support.read_merchant"],
    PaymentLinkDetail: ["merchants.read", "support.read_merchant"],
    PaymentLinks: ["merchants.read", "support.read_merchant"],
    WalletDetail: ["merchants.read", "support.read_merchant"],
    Applications: ["merchants.read", "support.read_merchant"],
    ApplicationDetail: ["merchants.read", "support.read_merchant"],
    Transactions: ["merchants.read", "support.read_merchant", "attempt:read"],
    InboundWebhooks: ["merchants.read", "support.read_merchant", "attempt:read"],
    InboundWebhookDetail: ["merchants.read", "support.read_merchant", "attempt:read"],
    PaymentAttemptDetail: ["merchants.read", "support.read_merchant", "attempt:read"],
    Approvals: ["approvals.approve", "approvals.reject"],
    AdminUsers: ["security:read", "user:read", "user:write", "security:write", "users_admin.propose"],
    AdminUserDetail: ["security:read", "user:read", "user:write", "security:write", "users_admin.propose"],
    AdminRoles: ["role:read", "role:write", "security:read", "security:write", "user:read"],
    AdminRoleCreate: ["role:write", "security:write"],
    AdminRoleDetail: ["role:read", "role:write", "security:read", "security:write", "user:read"],
    AuditLog: ["security:read"],
    AmlCases: ["aml.read_confidential", "aml:read", "aml:write"],
    AmlScreenings: ["aml.read_confidential", "aml:read", "aml:write"],
    AmlRules: ["aml.read_confidential", "aml:read", "aml:write"],
    AmlReports: ["aml.read_confidential", "aml:read", "aml:write"],
    AmlReportingStudio: ["aml.read_confidential", "aml:read", "aml:write"],
    Incidents: ["aml.read_confidential", "aml:read", "aml:write"],
    FilingAdapters: ["aml.read_confidential", "aml:read", "aml:write"],
    OperatorCases: ["case:read", "operator:read"],
    OperatorCaseDetail: ["case:read", "operator:read"],
    GatewayInquirySchedules: ["case:read", "operator:read"],
    Disputes: ["dispute:read"],
    DisputeDetail: ["dispute:read"],
    Adjustments: ["adjustments.propose"],
    AdjustmentDetail: ["adjustments.propose"],
    CashOuts: ["cashout.process"],
    CashoutDetail: ["cashout.process"],
    Reconciliation: ["reconciliation.run", "reconciliation.resolve"],
    PricingControls: ["commission.propose", "velocity.propose", "profit.read", "liquidity.read"],
    Profitability: ["profit.read"],
    Liquidity: ["liquidity.read"],
    Invariant: ["profit.read", "liquidity.read"],
    FinancialIntegrity: ["profit.read", "liquidity.read"],
    JournalEntries: ["profit.read", "liquidity.read"],
    JournalEntryDetail: ["profit.read", "liquidity.read"],
    GlAccountDetail: ["profit.read", "liquidity.read", "finance:read"],
    CredentialSets: ["credentials.manage", "gateways.edit"],
    JobsOutbox: ["security:read"],
    Gateways: ["gateways.edit"],
    GatewayDetail: ["gateways.edit"],
    GatewayAiImport: ["gateways.edit"],
    GatewayWizard: ["gateways.edit"],
    Rails: ["gateways.edit"],
    GatewayRoutes: ["gateways.edit"],
    AdminPlatformSettings: ["settings:read", "settings:write", "security:read", "security:write"],
    AdminCheckoutHelp: ["settings:read", "settings:write", "gateways.edit", "security:write"],
    SystemBackups: ["security:read", "gateway:read"],
    SystemObjectStorage: ["system:storage:read", "system:storage:admin", "system:storage:legal-hold"],
    ReportsCatalog: ["reports.draft", "report_engine:run", "report_engine:author", "report:review", "report:approve", "security:write"],
    ReportsStudio: ["reports.studio", "reports.draft", "report_engine:author", "report:review", "report:approve", "security:write"],
    ReportsChrome: ["reports.studio", "report:approve", "security:write"],
    ReportsNeedsMigration: ["reports.studio", "reports.draft", "report_engine:author", "report:review", "report:approve", "security:read", "security:write"],
    ReportsChromeNeedsMigration: ["reports.studio", "report_engine:author", "report:approve", "security:read", "security:write"],
    ReportsMerchantReports: ["report:review", "report:approve", "security:read", "security:write"],
    SandboxOverview: ["sandbox.read"],
    SandboxMerchants: ["sandbox.read"],
    SandboxMerchantDetail: ["sandbox.read"],
    SandboxFakeRails: ["sandbox.read"],
};

/** Authenticated routes that intentionally need login only (content has its own role checks). */
export const PUBLIC_FOR_AUTHENTICATED: readonly string[] = [
    "Dashboard",
    "AdminGuide",
    "AdminGuideBook",
    "AdminGuideArticle",
    "AdminGuideGlossary",
    "AdminGuideTools",
    "AdminGuidePlaybook",
    "AdminGuideCards",
    "AdminGuideEdgeCases",
    // Employee Academy: every signed-in staff member (tracks, lessons, labs, exam, help).
    // AdminAcademyTeam is listed so it passes this guard; it is still limited to
    // SECURITY_ADMIN by `routesRoles` in layouts/sections.tsx.
    "AdminAcademy",
    "AdminAcademyTracks",
    "AdminAcademyTrack",
    "AdminAcademyModule",
    "AdminAcademyLesson",
    "AdminAcademyLab",
    "AdminAcademyExam",
    "AdminAcademyCertificate",
    "AdminAcademyTeam",
    "AdminAcademyHelp",
];

/** Raw backend (colon) authority -> equivalent portal (dotted) keys. Mirrors the server projection. */
export const AUTHORITY_ALIASES: Record<string, string[]> = {
    "aml:read": ["aml.review"],
    "aml:write": ["aml.review", "aml.propose"],
    "gateway:read": ["gateways.edit"],
    "gateway:write": ["gateways.edit"],
    "case:read": ["support.read_merchant"],
    "operator:read": ["support.read_merchant"],
    "user:write": ["users_admin.propose"],
    "user:read": ["users_admin.read"],
    "role:read": ["roles.read"],
    "role:write": ["roles.write"],
    "role:assign": ["roles.assign"],
    "settings:read": ["settings.read"],
    "settings:write": ["settings.write"],
    // `attempt:read` has no portal equivalent: the Transactions route also lists the portal keys.
    "attempt:read": [],
    "security:read": [],
    "security:write": [],
    "dispute:read": [],
    "finance:read": [],
    "report_engine:author": ["reports.draft", "reports.studio"],
    "report_engine:run": ["reports.draft", "reports.run"],
    "report:review": ["reports.draft"],
    "report:approve": ["reports.draft"],
    "system:storage:read": ["system.storage"],
    "system:storage:admin": ["system.storage"],
    "system:storage:legal-hold": ["system.storage"],
    "sandbox:read": ["sandbox.read"],
    "sandbox:write": ["sandbox.write"],
    "sandbox:secrets": ["sandbox.secrets"],
    "sandbox:global_reset": ["sandbox.global_reset"],
};

export const normalizeAuthorities = (list: readonly string[]): string[] => {
    const out = new Set<string>();
    for (const authority of list) {
        out.add(authority);
        for (const alias of AUTHORITY_ALIASES[authority] ?? []) {
            out.add(alias);
        }
    }
    return [...out];
};

export type RouteRequirement = { allowed: boolean; authorities: string[]; allAuthorities?: string[] };

/// Mirror route -> underlying Live page route. A mirror page requires the underlying page's
/// authority (so existing role guards stay identical in Sandbox) plus `sandbox:read`.
export const SANDBOX_MIRROR_UNDERLYING: Record<string, string> = {
    SandboxMirrorDashboard: "Dashboard",
    SandboxMirrorMerchants: "Merchants",
    SandboxMirrorMerchantDetail: "MerchantDetail",
    SandboxMirrorWallets: "Wallets",
    SandboxMirrorWalletDetail: "WalletDetail",
    SandboxMirrorApplications: "Applications",
    SandboxMirrorPaymentLinks: "PaymentLinks",
    SandboxMirrorPaymentLinkDetail: "PaymentLinkDetail",
    SandboxMirrorPaymentAttemptDetail: "PaymentAttemptDetail",
    SandboxMirrorInboundWebhooks: "InboundWebhooks",
    SandboxMirrorJournalEntryDetail: "JournalEntryDetail",
    SandboxMirrorApplicationDetail: "ApplicationDetail",
    SandboxMirrorInboundWebhookDetail: "InboundWebhookDetail",
    SandboxMirrorTransactions: "Transactions",
    SandboxMirrorApprovals: "Approvals",
    SandboxMirrorAuditLog: "AuditLog",
    SandboxMirrorOperatorCases: "OperatorCases",
    SandboxMirrorOperatorCaseDetail: "OperatorCaseDetail",
    SandboxMirrorDisputes: "Disputes",
    SandboxMirrorDisputeDetail: "DisputeDetail",
    SandboxMirrorAdjustments: "Adjustments",
    SandboxMirrorAdjustmentDetail: "AdjustmentDetail",
    SandboxMirrorCashOuts: "CashOuts",
    SandboxMirrorCashoutDetail: "CashoutDetail",
    SandboxMirrorReconciliation: "Reconciliation",
    SandboxMirrorPricing: "PricingControls",
    SandboxMirrorProfitability: "Profitability",
    SandboxMirrorLiquidity: "Liquidity",
    SandboxMirrorJournalEntries: "JournalEntries",
    SandboxMirrorGlAccountDetail: "GlAccountDetail",
    SandboxMirrorInvariant: "Invariant",
    SandboxMirrorFinancialIntegrity: "FinancialIntegrity",
    SandboxMirrorCredentialSets: "CredentialSets",
    SandboxMirrorGateways: "Gateways",
    SandboxMirrorGatewayDetail: "GatewayDetail",
    SandboxMirrorGatewayWizard: "GatewayWizard",
    SandboxMirrorRails: "Rails",
    SandboxMirrorGatewayRoutes: "GatewayRoutes",
    SandboxMirrorReportsCatalog: "ReportsCatalog",
    SandboxMirrorReportsStudio: "ReportsStudio",
    SandboxMirrorReportsChrome: "ReportsChrome",
    SandboxMirrorReportsNeedsMigration: "ReportsNeedsMigration",
    SandboxMirrorReportsChromeNeedsMigration: "ReportsChromeNeedsMigration",
    SandboxMirrorReportsMerchantReports: "ReportsMerchantReports",
    SandboxMirrorPlatformSettings: "AdminPlatformSettings",
    SandboxMirrorJobsOutbox: "JobsOutbox",
    SandboxMirrorObjectStorage: "SystemObjectStorage",
};

// Every mirror route is listed explicitly so default-deny coverage checks and authority tables
// see it; `resolveRouteRequirement` adds the underlying page requirement and `sandbox:read`.
for (const mirror of Object.keys(SANDBOX_MIRROR_UNDERLYING)) {
    routesAuthorities[mirror] = ["sandbox:read"];
}

/** Resolves what the guard must check for a named route (default-deny when unlisted). */
export const resolveRouteRequirement = (routeName: string): RouteRequirement => {
    const mirrorUnderlying = SANDBOX_MIRROR_UNDERLYING[routeName];
    if (mirrorUnderlying) {
        const underlying = resolveRouteRequirement(mirrorUnderlying);
        if (!underlying.allowed) {
            return { allowed: false, authorities: [] };
        }
        return {
            allowed: true,
            authorities: underlying.authorities,
            allAuthorities: normalizeAuthorities(["sandbox:read", ...(underlying.allAuthorities ?? [])]),
        };
    }
    if (PUBLIC_FOR_AUTHENTICATED.includes(routeName)) {
        return { allowed: true, authorities: [] };
    }
    const listed = routesAuthorities[routeName];
    if (!listed || !listed.length) {
        return { allowed: false, authorities: [] };
    }
    return { allowed: true, authorities: normalizeAuthorities(listed) };
};
