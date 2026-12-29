import { routesRoles } from "@/layouts/sections";
import { isSandboxPath, SANDBOX_ROUTE_ALIASES, sandboxMode, setSandboxMode } from "@/state/sandbox";
import { resolveRouteRequirement } from "@/utils/routeAuthorities";
import { hasAllAuthorities, hasOneOfAuthorities, isAuthenticated, setUserState, user, validateLiveSession } from "@/state/user";
import { showSnackBar } from "@/utils/snackBar";
import { isSandboxEnabled } from "@/constants/env";
import { createRouter, createWebHistory } from "vue-router";
import { routeError, routeLoading } from "@/state/route";

const router = createRouter({
    history: createWebHistory(import.meta.env.BASE_URL),
    routes: [
        {
            path: "/",
            component: () => import("@/layouts/default"),
            children: [
                {
                    path: "",
                    redirect: { name: "Dashboard" },
                },
                {
                    path: "dashboard",
                    name: "Dashboard",
                    component: () => import("@/pages/dashboard/index"),
                },
                {
                    path: "join-requests",
                    name: "JoinRequests",
                    component: () => import("@/pages/join-requests/index"),
                },
                {
                    path: "join-requests/new",
                    name: "JoinRequestNew",
                    component: () => import("@/pages/join-requests/new"),
                    meta: { parentName: "JoinRequests" },
                },
                {
                    path: "join-requests/:id",
                    name: "JoinRequestDetail",
                    component: () => import("@/pages/join-requests/[id]"),
                    meta: { parentName: "JoinRequests" },
                },
                {
                    path: "kyb",
                    name: "KybReview",
                    component: () => import("@/pages/kyb/index"),
                },
                {
                    path: "kyb/:id",
                    name: "KybReviewDetail",
                    component: () => import("@/pages/kyb/[id]"),
                    meta: { parentName: "KybReview" },
                },
                {
                    path: "merchants",
                    name: "Merchants",
                    component: () => import("@/pages/merchants/index"),
                },
                {
                    path: "merchants/:id",
                    name: "MerchantDetail",
                    component: () => import("@/pages/merchants/[id]"),
                    meta: { parentName: "Merchants" },
                },
                {
                    path: "sandbox/overview",
                    name: "SandboxOverview",
                    component: () => import("@/pages/sandbox/overview/index"),
                },
                {
                    path: "sandbox/merchants",
                    name: "SandboxMerchants",
                    component: () => import("@/pages/sandbox/merchants/index"),
                },
                {
                    path: "sandbox/merchants/:id",
                    name: "SandboxMerchantDetail",
                    component: () => import("@/pages/sandbox/merchants/[id]"),
                    meta: { parentName: "SandboxMerchants" },
                },
                {
                    path: "sandbox/fake-rails",
                    name: "SandboxFakeRails",
                    component: () => import("@/pages/sandbox/fake-rails/index"),
                },
                {
                    path: "sandbox/mirror/dashboard",
                    name: "SandboxMirrorDashboard",
                    component: () => import("@/pages/dashboard/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/merchants",
                    name: "SandboxMirrorMerchants",
                    component: () => import("@/pages/merchants/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/merchants/:id",
                    name: "SandboxMirrorMerchantDetail",
                    component: () => import("@/pages/merchants/[id]"),
                    meta: { sandboxMirror: true, parentName: "Merchant"},
                },
                {
                    path: "sandbox/mirror/wallets",
                    name: "SandboxMirrorWallets",
                    component: () => import("@/pages/wallets/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/wallets/:id",
                    name: "SandboxMirrorWalletDetail",
                    component: () => import("@/pages/wallets/[id]"),
                    meta: { sandboxMirror: true, parentName: "Wallet"},
                },
                {
                    path: "sandbox/mirror/applications",
                    name: "SandboxMirrorApplications",
                    component: () => import("@/pages/applications/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/payment-links",
                    name: "SandboxMirrorPaymentLinks",
                    component: () => import("@/pages/applications/links"),
                    meta: { sandboxMirror: true },
                },
                {
                    path: "sandbox/mirror/payment-links/:id",
                    name: "SandboxMirrorPaymentLinkDetail",
                    component: () => import("@/pages/transactions/LinkDetail"),
                    meta: { sandboxMirror: true },
                },
                {
                    path: "sandbox/mirror/transactions/:id",
                    name: "SandboxMirrorPaymentAttemptDetail",
                    component: () => import("@/pages/transactions/AttemptDetail"),
                    meta: { sandboxMirror: true },
                },
                {
                    path: "sandbox/mirror/inbound-webhooks",
                    name: "SandboxMirrorInboundWebhooks",
                    component: () => import("@/pages/transactions/inbound"),
                    meta: { sandboxMirror: true },
                },
                {
                    path: "sandbox/mirror/finance/journal-entries/:id",
                    name: "SandboxMirrorJournalEntryDetail",
                    component: () => import("@/pages/finance/journal-entries/detail"),
                    meta: { sandboxMirror: true },
                },
                {
                    path: "sandbox/mirror/applications/:id",
                    name: "SandboxMirrorApplicationDetail",
                    component: () => import("@/pages/applications/detail"),
                    meta: { sandboxMirror: true },
                },
                {
                    path: "sandbox/mirror/inbound-webhooks/:id",
                    name: "SandboxMirrorInboundWebhookDetail",
                    component: () => import("@/pages/transactions/WebhookDetail"),
                    meta: { sandboxMirror: true },
                },
                {
                    path: "sandbox/mirror/transactions",
                    name: "SandboxMirrorTransactions",
                    component: () => import("@/pages/transactions/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/approvals",
                    name: "SandboxMirrorApprovals",
                    component: () => import("@/pages/approvals/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/audit-logs",
                    name: "SandboxMirrorAuditLog",
                    component: () => import("@/pages/audit-logs/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/operator-cases",
                    name: "SandboxMirrorOperatorCases",
                    component: () => import("@/pages/operator-cases/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/operator-cases/:id",
                    name: "SandboxMirrorOperatorCaseDetail",
                    component: () => import("@/pages/operator-cases/[id]"),
                    meta: { sandboxMirror: true, parentName: "OperatorCase"},
                },
                {
                    path: "sandbox/mirror/disputes",
                    name: "SandboxMirrorDisputes",
                    component: () => import("@/pages/disputes/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/disputes/:id",
                    name: "SandboxMirrorDisputeDetail",
                    component: () => import("@/pages/disputes/detail"),
                    meta: { sandboxMirror: true, parentName: "Disputes" },
                },
                {
                    path: "sandbox/mirror/adjustments",
                    name: "SandboxMirrorAdjustments",
                    component: () => import("@/pages/adjustments/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/adjustments/:id",
                    name: "SandboxMirrorAdjustmentDetail",
                    component: () => import("@/pages/adjustments/detail"),
                    meta: { sandboxMirror: true, parentName: "Adjustments" },
                },
                {
                    path: "sandbox/mirror/cashouts",
                    name: "SandboxMirrorCashOuts",
                    component: () => import("@/pages/cashouts/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/cashouts/:id",
                    name: "SandboxMirrorCashoutDetail",
                    component: () => import("@/pages/cashouts/detail"),
                    meta: { sandboxMirror: true, parentName: "CashOuts" },
                },
                {
                    path: "sandbox/mirror/reconciliation",
                    name: "SandboxMirrorReconciliation",
                    component: () => import("@/pages/reconciliation/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/finance/pricing",
                    name: "SandboxMirrorPricing",
                    component: () => import("@/pages/finance/pricing/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/finance/profitability",
                    name: "SandboxMirrorProfitability",
                    component: () => import("@/pages/finance/profitability/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/finance/liquidity",
                    name: "SandboxMirrorLiquidity",
                    component: () => import("@/pages/finance/liquidity/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/finance/integrity",
                    name: "SandboxMirrorFinancialIntegrity",
                    component: () => import("@/pages/finance/integrity/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/finance/journal-entries",
                    name: "SandboxMirrorJournalEntries",
                    component: () => import("@/pages/finance/journal-entries/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/finance/gl-accounts/:id",
                    name: "SandboxMirrorGlAccountDetail",
                    component: () => import("@/pages/finance/gl-accounts/[id]"),
                    meta: { sandboxMirror: true, parentName: "Invariant" },
                },
                {
                    path: "sandbox/mirror/finance/invariant",
                    name: "SandboxMirrorInvariant",
                    component: () => import("@/pages/finance/invariant/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/credential-sets",
                    name: "SandboxMirrorCredentialSets",
                    component: () => import("@/pages/credential-sets/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/gateways",
                    name: "SandboxMirrorGateways",
                    component: () => import("@/pages/gateways/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/gateways/:id",
                    name: "SandboxMirrorGatewayDetail",
                    component: () => import("@/pages/gateways/[id]"),
                    meta: { sandboxMirror: true, parentName: "Gateways" },
                },
                {
                    path: "sandbox/mirror/gateways/wizard/:id",
                    name: "SandboxMirrorGatewayWizard",
                    component: () => import("@/pages/gateways/wizard/[id]"),
                    meta: { sandboxMirror: true, parentName: "GatewayWizard"},
                },
                {
                    path: "sandbox/mirror/rails",
                    name: "SandboxMirrorRails",
                    component: () => import("@/pages/rails/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/routes",
                    name: "SandboxMirrorGatewayRoutes",
                    component: () => import("@/pages/routes/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/reports/catalog",
                    name: "SandboxMirrorReportsCatalog",
                    component: () => import("@/pages/reports/catalog/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/reports/studio",
                    name: "SandboxMirrorReportsStudio",
                    component: () => import("@/pages/reports/studio/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/reports/chrome",
                    name: "SandboxMirrorReportsChrome",
                    component: () => import("@/pages/reports/chrome/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/reports/needs-migration",
                    name: "SandboxMirrorReportsNeedsMigration",
                    component: () => import("@/pages/reports/needs-migration/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/reports/chrome/needs-migration",
                    name: "SandboxMirrorReportsChromeNeedsMigration",
                    component: () => import("@/pages/reports/chrome/needs-migration/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/reports/merchant-reports",
                    name: "SandboxMirrorReportsMerchantReports",
                    component: () => import("@/pages/reports/merchant-reports/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/settings/platform",
                    name: "SandboxMirrorPlatformSettings",
                    component: () => import("@/pages/settings/platform/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/system/jobs-outbox",
                    name: "SandboxMirrorJobsOutbox",
                    component: () => import("@/pages/system/jobs-outbox/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "sandbox/mirror/system/object-storage",
                    name: "SandboxMirrorObjectStorage",
                    component: () => import("@/pages/system/object-storage/index"),
                    meta: { sandboxMirror: true},
                },
                {
                    path: "wallets",
                    name: "Wallets",
                    component: () => import("@/pages/wallets/index"),
                },
                {
                    path: "wallets/:id",
                    name: "WalletDetail",
                    component: () => import("@/pages/wallets/[id]"),
                    meta: { parentName: "Wallets" },
                },
                {
                    path: "applications",
                    name: "Applications",
                    component: () => import("@/pages/applications/index"),
                },
                {
                    path: "payment-links",
                    name: "PaymentLinks",
                    component: () => import("@/pages/applications/links"),
                },
                {
                    path: "payment-links/:id",
                    name: "PaymentLinkDetail",
                    component: () => import("@/pages/transactions/LinkDetail"),
                },
                {
                    path: "transactions/:id",
                    name: "PaymentAttemptDetail",
                    component: () => import("@/pages/transactions/AttemptDetail"),
                },
                {
                    path: "inbound-webhooks",
                    name: "InboundWebhooks",
                    component: () => import("@/pages/transactions/inbound"),
                },
                {
                    path: "finance/journal-entries/:id",
                    name: "JournalEntryDetail",
                    component: () => import("@/pages/finance/journal-entries/detail"),
                },
                {
                    path: "applications/:id",
                    name: "ApplicationDetail",
                    component: () => import("@/pages/applications/detail"),
                },
                {
                    path: "inbound-webhooks/:id",
                    name: "InboundWebhookDetail",
                    component: () => import("@/pages/transactions/WebhookDetail"),
                },
                {
                    path: "transactions",
                    name: "Transactions",
                    component: () => import("@/pages/transactions/index"),
                },
                {
                    path: "approvals",
                    name: "Approvals",
                    component: () => import("@/pages/approvals/index"),
                },
                {
                    path: "users",
                    name: "AdminUsers",
                    component: () => import("@/pages/users/index"),
                },
                {
                    path: "users/:id",
                    name: "AdminUserDetail",
                    component: () => import("@/pages/users/[id]"),
                    meta: { parentName: "AdminUsers" },
                },
                {
                    path: "roles",
                    name: "AdminRoles",
                    component: () => import("@/pages/roles/index"),
                },
                {
                    path: "roles/new",
                    name: "AdminRoleCreate",
                    component: () => import("@/pages/roles/new"),
                    meta: { parentName: "AdminRoles" },
                },
                {
                    path: "roles/:id",
                    name: "AdminRoleDetail",
                    component: () => import("@/pages/roles/[id]"),
                    meta: { parentName: "AdminRoles" },
                },
                {
                    path: "audit-logs",
                    name: "AuditLog",
                    component: () => import("@/pages/audit-logs/index"),
                },
                {
                    path: "aml/cases",
                    name: "AmlCases",
                    component: () => import("@/pages/aml/cases/index"),
                },
                {
                    path: "aml/screenings",
                    name: "AmlScreenings",
                    component: () => import("@/pages/aml/screenings/index"),
                },
                {
                    path: "aml/rules",
                    name: "AmlRules",
                    component: () => import("@/pages/aml/rules/index"),
                },
                {
                    path: "aml/reports",
                    name: "AmlReports",
                    component: () => import("@/pages/aml/reports/index"),
                },
                {
                    path: "aml/reporting-studio",
                    name: "AmlReportingStudio",
                    component: () => import("@/pages/aml/reporting-studio/index"),
                },
                {
                    path: "incidents",
                    name: "Incidents",
                    component: () => import("@/pages/incidents/index"),
                },
                {
                    path: "filing-adapters",
                    name: "FilingAdapters",
                    component: () => import("@/pages/filing-adapters/index"),
                },
                {
                    path: "operator-cases",
                    name: "OperatorCases",
                    component: () => import("@/pages/operator-cases/index"),
                },
                {
                    path: "operator-cases/inquiries",
                    name: "GatewayInquirySchedules",
                    component: () => import("@/pages/operator-cases/inquiries/index"),
                    meta: { parentName: "OperatorCases" },
                },
                {
                    path: "operator-cases/:id",
                    name: "OperatorCaseDetail",
                    component: () => import("@/pages/operator-cases/[id]"),
                    meta: { parentName: "OperatorCases" },
                },
                {
                    path: "disputes",
                    name: "Disputes",
                    component: () => import("@/pages/disputes/index"),
                },
                {
                    path: "disputes/:id",
                    name: "DisputeDetail",
                    component: () => import("@/pages/disputes/detail"),
                    meta: { parentName: "Disputes" },
                },
                {
                    path: "adjustments",
                    name: "Adjustments",
                    component: () => import("@/pages/adjustments/index"),
                },
                {
                    path: "adjustments/:id",
                    name: "AdjustmentDetail",
                    component: () => import("@/pages/adjustments/detail"),
                    meta: { parentName: "Adjustments" },
                },
                {
                    path: "cashouts",
                    name: "CashOuts",
                    component: () => import("@/pages/cashouts/index"),
                },
                {
                    path: "cashouts/:id",
                    name: "CashoutDetail",
                    component: () => import("@/pages/cashouts/detail"),
                    meta: { parentName: "CashOuts" },
                },
                {
                    path: "reconciliation",
                    name: "Reconciliation",
                    component: () => import("@/pages/reconciliation/index"),
                },
                {
                    path: "finance/pricing",
                    name: "PricingControls",
                    component: () => import("@/pages/finance/pricing/index"),
                },
                {
                    path: "finance/profitability",
                    name: "Profitability",
                    component: () => import("@/pages/finance/profitability/index"),
                },
                {
                    path: "finance/liquidity",
                    name: "Liquidity",
                    component: () => import("@/pages/finance/liquidity/index"),
                },
                {
                    path: "finance/journal-entries",
                    name: "JournalEntries",
                    component: () => import("@/pages/finance/journal-entries/index"),
                },
                {
                    path: "finance/gl-accounts/:id",
                    name: "GlAccountDetail",
                    component: () => import("@/pages/finance/gl-accounts/[id]"),
                    meta: { parentName: "Invariant" },
                },
                {
                    path: "finance/invariant",
                    name: "Invariant",
                    component: () => import("@/pages/finance/invariant/index"),
                },
                {
                    path: "finance/integrity",
                    name: "FinancialIntegrity",
                    component: () => import("@/pages/finance/integrity/index"),
                },
                {
                    path: "credential-sets",
                    name: "CredentialSets",
                    component: () => import("@/pages/credential-sets/index"),
                },
                {
                    path: "gateways",
                    name: "Gateways",
                    component: () => import("@/pages/gateways/index"),
                },
                {
                    path: "gateways/ai-import",
                    name: "GatewayAiImport",
                    component: () => import("@/pages/gateways/ai-import/index"),
                },
                {
                    path: "gateways/:id",
                    name: "GatewayDetail",
                    component: () => import("@/pages/gateways/[id]"),
                    meta: { parentName: "Gateways" },
                },
                {
                    path: "gateways/wizard/:id",
                    name: "GatewayWizard",
                    component: () => import("@/pages/gateways/wizard/[id]"),
                },
                {
                    path: "rails",
                    name: "Rails",
                    component: () => import("@/pages/rails/index"),
                },
                {
                    path: "routes",
                    name: "GatewayRoutes",
                    component: () => import("@/pages/routes/index"),
                },
                {
                    path: "reports/catalog",
                    name: "ReportsCatalog",
                    component: () => import("@/pages/reports/catalog/index"),
                },
                {
                    path: "reports/studio",
                    name: "ReportsStudio",
                    component: () => import("@/pages/reports/studio/index"),
                },
                {
                    path: "reports/chrome",
                    name: "ReportsChrome",
                    component: () => import("@/pages/reports/chrome/index"),
                },
                {
                    path: "reports/needs-migration",
                    name: "ReportsNeedsMigration",
                    component: () => import("@/pages/reports/needs-migration/index"),
                },
                {
                    path: "reports/chrome/needs-migration",
                    name: "ReportsChromeNeedsMigration",
                    component: () => import("@/pages/reports/chrome/needs-migration/index"),
                },
                {
                    path: "reports/merchant-reports",
                    name: "ReportsMerchantReports",
                    component: () => import("@/pages/reports/merchant-reports/index"),
                },
                {
                    path: "guide",
                    name: "AdminGuide",
                    component: () => import("@/pages/guide/index"),
                },
                {
                    path: "guide/book/:bookId",
                    name: "AdminGuideBook",
                    component: () => import("@/pages/guide/book"),
                },
                {
                    path: "guide/a/:articleId",
                    name: "AdminGuideArticle",
                    component: () => import("@/pages/guide/article"),
                },
                {
                    path: "guide/glossary/:slug?",
                    name: "AdminGuideGlossary",
                    component: () => import("@/pages/guide/glossary"),
                },
                {
                    path: "guide/tools/:tool?",
                    name: "AdminGuideTools",
                    component: () => import("@/pages/guide/tools"),
                },
                {
                    path: "guide/playbook/:id?",
                    name: "AdminGuidePlaybook",
                    component: () => import("@/pages/guide/playbook"),
                },
                {
                    path: "guide/cards/:id?",
                    name: "AdminGuideCards",
                    component: () => import("@/pages/guide/cards"),
                },
                {
                    path: "guide/edge-cases",
                    name: "AdminGuideEdgeCases",
                    component: () => import("@/pages/guide/edge-cases"),
                },
                {
                    path: "academy",
                    name: "AdminAcademy",
                    component: () => import("@/pages/academy/index"),
                },
                {
                    path: "academy/tracks",
                    name: "AdminAcademyTracks",
                    component: () => import("@/pages/academy/tracks"),
                    meta: { parentName: "AdminAcademy" },
                },
                {
                    path: "academy/track/:trackId",
                    name: "AdminAcademyTrack",
                    component: () => import("@/pages/academy/track"),
                    meta: { parentName: "AdminAcademy" },
                },
                {
                    path: "academy/module/:moduleId",
                    name: "AdminAcademyModule",
                    component: () => import("@/pages/academy/module"),
                    meta: { parentName: "AdminAcademy" },
                },
                {
                    path: "academy/lesson/:lessonId",
                    name: "AdminAcademyLesson",
                    component: () => import("@/pages/academy/lesson"),
                    meta: { parentName: "AdminAcademy" },
                },
                {
                    path: "academy/lab/:labId",
                    name: "AdminAcademyLab",
                    component: () => import("@/pages/academy/lab"),
                    meta: { parentName: "AdminAcademy" },
                },
                {
                    path: "academy/exam/:examId",
                    name: "AdminAcademyExam",
                    component: () => import("@/pages/academy/exam"),
                    meta: { parentName: "AdminAcademy" },
                },
                {
                    path: "academy/certificate/:badgeId",
                    name: "AdminAcademyCertificate",
                    component: () => import("@/pages/academy/certificate"),
                    meta: { parentName: "AdminAcademy" },
                },
                {
                    path: "academy/team",
                    name: "AdminAcademyTeam",
                    component: () => import("@/pages/academy/team"),
                    meta: { parentName: "AdminAcademy" },
                },
                {
                    path: "academy/help",
                    name: "AdminAcademyHelp",
                    component: () => import("@/pages/academy/help"),
                    meta: { parentName: "AdminAcademy" },
                },
                {
                    path: "settings/platform",
                    name: "AdminPlatformSettings",
                    component: () => import("@/pages/settings/platform/index"),
                },
                {
                    path: "settings/checkout-help",
                    name: "AdminCheckoutHelp",
                    component: () => import("@/pages/settings/checkout-help/index"),
                },
                {
                    path: "system/backups",
                    name: "SystemBackups",
                    component: () => import("@/pages/system/backups/index"),
                },
                {
                    path: "system/jobs-outbox",
                    name: "JobsOutbox",
                    component: () => import("@/pages/system/jobs-outbox/index"),
                },
                {
                    path: "system/object-storage",
                    name: "SystemObjectStorage",
                    component: () => import("@/pages/system/object-storage/index"),
                },
            ],
            meta: {
                requiresAuth: true,
            },
        },
        {
            path: "/login",
            name: "Login",
            component: () => import("@/pages/public/auth/login"),
            meta: {
                requiresVisitor: true,
            },
        },
        {
            path: "/accept-invitation",
            name: "AcceptInvitation",
            component: () => import("@/pages/public/auth/accept-invitation"),
            meta: {
                requiresVisitor: true,
            },
        },
        {
            path: "/forgot-password",
            name: "ForgotPassword",
            component: () => import("@/pages/public/auth/forgot-password"),
            meta: { requiresVisitor: true },
        },
        {
            path: "/reset-password",
            name: "ResetPassword",
            component: () => import("@/pages/public/auth/reset-password"),
            meta: { requiresVisitor: true },
        },
        {
            path: "/:pathMatch(.*)*",
            name: "NotFound",
            component: () => import("@/pages/public/not-found/index"),
        },
    ],
});

export const defaultRoute = {
    name: "Dashboard",
};

router.beforeEach(async (to, from) => {
    const wasSandbox = sandboxMode.value;
    setSandboxMode(isSandboxPath(to.path));
    if (wasSandbox && !isSandboxPath(to.path) && to.name) {
        // An explicit Exit sandbox link always wins over the Live->mirror alias
        // map; otherwise Exit redirected straight back into the mirror.
        if (String(to.query.live ?? "") === "1") {
            const { live: _live, ...query } = to.query;
            return { path: to.path, query };
        }
        const alias = SANDBOX_ROUTE_ALIASES[String(to.name)];
        if (alias && alias !== to.name) {
            return { name: alias, params: to.params, query: to.query };
        }
        const publicRoute = ["Login", "AcceptInvitation", "ForgotPassword", "ResetPassword", "NotFound", "Landing"].includes(String(to.name));
        if (!publicRoute) {
            showSnackBar({ type: "primary", message: "This screen is not available in Sandbox. Use Exit sandbox to return to Live." });
            return false;
        }
    }
    const prefix = to.meta.sandboxMirror ? "SandboxMirror" : "";
    const screen = String(to.name).slice(prefix.length);
    if (screen === "Applications" && typeof to.query.open === "string" && to.query.open) {
        return { name: prefix + "ApplicationDetail", params: { id: to.query.open } };
    }
    if (screen === "Applications" && to.query.tab === "links") {
        const { tab: _tab, ...query } = to.query;
        return { name: prefix + "PaymentLinks", query };
    }
    if (screen === "Transactions" && to.query.tab === "inbound") return { name: prefix + "InboundWebhooks" };
    if ((screen === "Transactions" || screen === "JournalEntries") && typeof to.query.open === "string" && to.query.open) {
        return { name: prefix + (screen === "Transactions" ? "PaymentAttemptDetail" : "JournalEntryDetail"), params: { id: to.query.open } };
    }
    if (screen === "CashOuts" && typeof to.query.open === "string" && to.query.open) {
        return { name: prefix + "CashoutDetail", params: { id: to.query.open } };
    }
    if (screen === "Adjustments" && typeof to.query.open === "string" && to.query.open) {
        return { name: prefix + "AdjustmentDetail", params: { id: to.query.open } };
    }
    if (screen === "Disputes" && typeof to.query.open === "string" && to.query.open) {
        return { name: prefix + "DisputeDetail", params: { id: to.query.open } };
    }
    const authenticated = isAuthenticated();

    // A fresh deployment can invalidate the stored token (the user table and signing material are
    // replaced). Validate once per token before any protected component mounts, so a stale session
    // produces one redirect instead of a burst of 401s from every page-level request.
    if (authenticated) {
        const token = user.value?.token ?? "";
        if (token && !(await validateLiveSession(token))) {
            setUserState(null);
            showSnackBar({ type: "warning", message: "Your session expired. Please sign in again." });
            if (to.matched.some((record) => record.meta?.requiresVisitor)) {
                return true;
            }
            return {
                name: "Login",
                ...(to.fullPath && to.fullPath !== "/" ? { query: { redirect: to.fullPath } } : {}),
            };
        }
    }

    if (to.fullPath !== from.fullPath) {
        routeLoading.value = true;
    }

    const forceRedirect = (props: { path?: string; name: string }) => {
        if (from.name == props.name) {
            return false;
        }
        if (props.path) {
            return { path: props.path };
        }
        return { name: props.name };
    };

    if (!authenticated && to.matched.some((r) => r.meta?.requiresAuth)) {
        const redirect = to.fullPath && to.fullPath !== "/" ? to.fullPath : undefined;
        return {
            name: "Login",
            ...(redirect ? { query: { redirect } } : {}),
        };
    }

    if (to.matched.some((r) => r.meta?.requiresVisitor) && authenticated) {
        return forceRedirect(defaultRoute);
    }

    // The Sandbox is a separate execution plane. A deployment without it must not mount the
    // Sandbox pages: they would fire `/sandbox/*` requests that can only answer 503.
    if (isSandboxPath(to.path) && !isSandboxEnabled()) {
        setSandboxMode(false);
        showSnackBar({ type: "warning", message: "The Sandbox environment is not enabled on this deployment." });
        return forceRedirect(defaultRoute);
    }

    const routeName = String(to.name ?? "");
    // Public routes (Login/NotFound) have no matched requiresAuth record and are not gated here.
    const gated = to.matched.some((r) => r.meta?.requiresAuth);
    const requirement = resolveRouteRequirement(routeName);
    if (
        gated &&
        routeName &&
        (!requirement.allowed ||
            !hasOneOfAuthorities(requirement.authorities) ||
            (requirement.allAuthorities?.length ? !hasAllAuthorities(requirement.allAuthorities) : false))
    ) {
        showSnackBar({
            message: "you are not allowed to access this resource",
            type: "error",
        });
        return forceRedirect(defaultRoute);
    }

    const allowedRoles = routesRoles[routeName];
    if (allowedRoles?.length) {
        const role = String(user.value?.userInfo?.role ?? "");
        if (!allowedRoles.includes(role)) {
            showSnackBar({
                message: "you are not allowed to access this resource",
                type: "error",
            });
            return forceRedirect(defaultRoute);
        }
    }

    return true;
});

router.afterEach(() => {
    routeLoading.value = false;
    routeError.value = null;
    sessionStorage.removeItem("vuetify:dynamic-import-attempts");
});

router.onError((err, to) => {
    routeLoading.value = false;
    const message = String(err?.message ?? "");
    if (message.includes("Failed to fetch dynamically imported module")) {
        const attempts = Number(sessionStorage.getItem("vuetify:dynamic-import-attempts") ?? "0");
        if (attempts < 1) {
            sessionStorage.setItem("vuetify:dynamic-import-attempts", String(attempts + 1));
            location.assign(to.fullPath);
            return;
        }
        sessionStorage.removeItem("vuetify:dynamic-import-attempts");
        routeError.value = {
            path: to.fullPath,
            message: "The page module failed to load. Check your connection and try again.",
        };
    } else {
        routeError.value = {
            path: to.fullPath,
            message: message || "The page could not be loaded.",
        };
    }
    console.error(err);
});

router.isReady().then(() => {
    sessionStorage.removeItem("vuetify:dynamic-import-attempts");
});

export default router;
