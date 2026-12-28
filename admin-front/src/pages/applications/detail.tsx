import {
    DescriptionList,
    FormChecklist,
    MetricStrip,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgApiTable,
    PgButton,
    PgMenu,
    PgPage,
    PgProviderBadge,
    PgSection,
    PgStack,
    SegmentedTabs,
    StateView,
    StatusBadge,
    SurfaceCard,
    TableRowActions,
    formatHumanStatus,
    type MetricItem,
    type TableFilter,
    type TableHeader,
} from "@pg/ui";
import { computed, ref, watch, type VNodeChild } from "vue";
import { defineComponent } from "@/utils/dc";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import { api } from "@/state/api";
import { hasOneOfAuthorities } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { areChecklistsVisible } from "@/constants/env";
import { goBack, relatedRouteName } from "@/utils/navigation";
import {
    applicationActionsFor,
    paymentLinkActionsFor,
    posActionsFor,
    railWhitelistModeOf,
    tokenActionsFor,
    tokenAllowlistState,
    type EntityAction,
} from "@/pages/applications/applicationActions";
import { isRestricted } from "@/pages/merchants/commerceGovernance";
import { notifyOutcome, reportCommerceError, runGoverned } from "@/pages/merchants/governedRequest";
import ApplicationPolicyModal, { type PolicyApplication } from "@/pages/merchants/components/ApplicationPolicyModal";
import ReasonModal from "@/pages/merchants/components/ReasonModal";
import {
    ApprovalSubmittedNotice,
    MoneyOrRestricted,
    PendingApprovalsList,
    PillList,
    RestrictedValue,
    formatDateTime,
    toBadgeTone,
    type PendingApprovalRow,
} from "@/pages/merchants/components/commerceBits";
import { AuditChangeChips } from "@/components/AuditChangeChips";
import { summarizeAuditChange } from "@/utils/auditSummary";
import { tableRegistry } from "@/tables/tableRegistry";
import { transactionFilters } from "@/tables/registry/ledgerOps";
import type { TransactionRow } from "@/pages/transactions/types";

export type ApplicationToken = {
    id: string;
    name: string;
    lastFour: string;
    scopes: string[];
    env: "LIVE" | "SANDBOX";
    ipWhitelistEnabled: boolean;
    cidrs: string[];
    ipCount: number;
    lastUsedAt: string | null;
    expiresAt: string | null;
    revokedAt: string | null;
    status: "ACTIVE" | "REVOKED" | "EXPIRED";
    createdAt: string;
};

export type ApplicationLinkRow = {
    matchedAttempt?: { id: string; reference: string };
    id: string;
    key: string;
    title?: string | null;
    description?: string | null;
    amount: string;
    currency: string;
    feeBearer: string;
    infiniteUse: boolean;
    useCount: number;
    confirmedCount: number;
    activeLockedCount: number;
    state: string;
    redirectUrl?: string | null;
    expiresAt: string | null;
    createdAt: string;
};

export type ApplicationPosRow = {
    id: string;
    name: string;
    location: string | null;
    status: string;
    screenCount: number;
    lastActiveAt: string | null;
    createdAt: string;
};

export type ApplicationSummaryMetrics = {
    applicationId: string;
    period: "30d" | string;
    from: string;
    to: string;
    currency: string;
    paymentVolume: string;
    successfulPayments: number;
    countedPayments: number;
    successRate: string | null;
    totalPayments: number;
    lastAttemptAt: string | null;
    activePaymentLinks: number;
    totalPaymentLinks: number;
    activeApiTokens: number;
    totalApiTokens: number;
    activePosTerminals: number;
    totalPosTerminals: number;
    pendingApprovals: number;
    wallet: { id: string; currency: string; status: string };
};

export type ApplicationDetail = {
    id: string;
    name: string;
    businessUseDescription?: string | null;
    merchantId: string;
    merchant: { id: string; legalName: string; tradeName: string };
    status: string;
    assignedWalletId: string;
    assignedWallet: { id: string; currency: string; status: string };
    expectedMonthlyVolume: string | null;
    railWhitelist: string[] | null;
    railWhitelistMode: "ALL" | "NONE" | "LIST";
    railWhitelistCount: number;
    redirectDomains: string[];
    accessTokenCount: number;
    tokenActiveCount: number;
    tokenRevokedCount: number;
    tokenExpiredCount: number;
    tokenIpRestrictedCount: number;
    tokenCidrCount: number;
    paymentLinkCount: number;
    posTerminalCount: number;
    createdAt: string;
    updatedAt: string;
    redactedFields: string[];
    accessTokens: ApplicationToken[];
    paymentLinks: ApplicationLinkRow[];
    posTerminals: ApplicationPosRow[];
    pendingApprovals: PendingApprovalRow[];
};

type AuditLogRow = {
    id: string;
    createdAt: string;
    actorEmail: string;
    actorId: string;
    role: string;
    action: string;
    entityType: string;
    entityId: string;
    beforeJson: Record<string, unknown> | null;
    afterJson: Record<string, unknown> | null;
    approvalRequestId: string | null;
};

export type ApplicationTab =
    | "overview"
    | "attempts"
    | "links"
    | "tokens"
    | "pos"
    | "configuration"
    | "activity";

const TAB_VALUES: readonly ApplicationTab[] = [
    "overview",
    "attempts",
    "links",
    "tokens",
    "pos",
    "configuration",
    "activity",
];

const parseTab = (value: unknown): ApplicationTab => {
    const raw = Array.isArray(value) ? value[0] : value;
    if (raw === "config") return "configuration";
    return (TAB_VALUES as readonly string[]).includes(String(raw)) ? (String(raw) as ApplicationTab) : "overview";
};

type PendingTarget =
    | { kind: "application"; action: EntityAction }
    | { kind: "token"; action: EntityAction; id: string; name: string }
    | { kind: "link"; action: EntityAction; id: string; name: string }
    | { kind: "pos"; action: EntityAction; id: string; name: string };

const APPLIED_MESSAGE: Record<PendingTarget["kind"], string> = {
    application: "Application suspended",
    token: "Access token revoked",
    link: "Payment link cancelled",
    pos: "POS terminal updated",
};

const ACCESS_ACTION_CHECKS = [
    { key: "ENTITY_SCOPE_VERIFIED", label: "Application, link or terminal scope verified" },
    { key: "ACCESS_IMPACT_REVIEWED", label: "Payment and token impact reviewed" },
    { key: "REASON_CONFIRMED", label: "Reason confirmed" },
    { key: "AUTHORITY_CONFIRMED", label: "Authority to change access confirmed" },
] as const;

const scopedFilters = (filters: TableFilter[], exclude: string[]): TableFilter[] =>
    filters.filter((filter) => !exclude.includes(filter.key));

const auditFilters: TableFilter[] = scopedFilters(tableRegistry.AuditLogs?.filters ?? [], ["entityType"]);

/**
 * Application details: overview, server-backed payment attempts, payment links,
 * API tokens, POS terminals, configuration/security and audit. Every collection
 * is scoped to the application on the server and keeps its filters/paging in
 * the URL so browser Back restores the originating view.
 */
export default defineComponent({
    name: "ApplicationDetailPage",
    rerender: true,
    setup() {
        const route = useRoute();
        const router = useRouter();
        const { t } = useLocale();
        const applicationId = computed(() => String(route.params.id ?? ""));
        const isSandboxMirror = computed(() => route.meta.sandboxMirror === true);
        const application = ref<ApplicationDetail | null>(null);
        const summary = ref<ApplicationSummaryMetrics | null>(null);
        const summaryError = ref<string | null>(null);
        const loading = ref(false);
        const refreshing = ref(false);
        const error = ref<string | null>(null);
        const notice = ref<{ approvalRequestId: string | null } | null>(null);
        const pendingTarget = ref<PendingTarget | null>(null);
        const policyOpen = ref(false);
        const showChecklists = areChecklistsVisible();
        const actionChecklist = ref<Record<string, boolean>>({});
        const actionChecklistComplete = computed(
            () => !showChecklists || ACCESS_ACTION_CHECKS.every((check) => actionChecklist.value[check.key] === true),
        );
        const submitting = ref(false);
        const modalError = ref("");
        let sequence = 0;

        const canWrite = computed(() => hasOneOfAuthorities(["merchant:write"]));
        const canReadAudit = computed(() => hasOneOfAuthorities(["security:read"]));

        const allowedTabs = computed<ApplicationTab[]>(() =>
            TAB_VALUES.filter((value) => value !== "activity" || canReadAudit.value),
        );
        const requestedTab = computed<ApplicationTab>(() => parseTab(route.query.tab));
        const activeTab = computed<ApplicationTab>(() =>
            allowedTabs.value.includes(requestedTab.value) ? requestedTab.value : "overview",
        );

        const setTab = (value: string) => {
            const next = parseTab(value);
            void router.replace({ query: next === "overview" ? {} : { tab: next } });
        };

        const load = async (id: string, silent = false) => {
            const current = ++sequence;
            if (!silent) loading.value = true;
            else refreshing.value = true;
            error.value = null;
            summaryError.value = null;
            try {
                const summaryRequest = api.get(urlsMap.applicationSummary(id)).then(
                    (response) => {
                        const payload = response.data?.data ?? response.data ?? {};
                        return (payload.summary ?? payload) as ApplicationSummaryMetrics;
                    },
                    (cause) => {
                        if (current === sequence) summaryError.value = extractApiErrorMessage(cause);
                        return null;
                    },
                );
                const [detailResponse, nextSummary] = await Promise.all([
                    api.get(urlsMap.applicationDetail(id)),
                    summaryRequest,
                ]);
                if (current !== sequence) return;
                const payload = detailResponse.data?.data ?? detailResponse.data ?? {};
                application.value = (payload.application ?? payload) as ApplicationDetail;
                summary.value = nextSummary;
            } catch (cause) {
                if (current !== sequence) return;
                error.value = extractApiErrorMessage(cause);
                application.value = null;
                summary.value = null;
            } finally {
                if (current === sequence) {
                    loading.value = false;
                    refreshing.value = false;
                }
            }
        };

        watch(
            [applicationId, isSandboxMirror],
            ([id], previous) => {
                const previousId = previous?.[0] ? String(previous[0]) : "";
                notice.value = null;
                pendingTarget.value = null;
                policyOpen.value = false;
                actionChecklist.value = {};
                modalError.value = "";
                if (id) {
                    application.value = null;
                    summary.value = null;
                    error.value = null;
                    summaryError.value = null;
                    if (previousId && previousId !== id) {
                        const query = activeTab.value === "overview" ? {} : { tab: activeTab.value };
                        void router.replace({ query });
                    }
                    void load(id);
                } else {
                    sequence += 1;
                    application.value = null;
                    summary.value = null;
                    error.value = null;
                    loading.value = false;
                }
            },
            { immediate: true },
        );

        const tableRefreshers = new Map<string, (() => void) | null>();
        const registerTableRefresh = (key: ApplicationTab) => ({
            setRefreshHook: (hook: any) => {
                tableRefreshers.set(key, () => hook.refreshAsIs?.());
            },
            clearRefreshHook: () => {
                tableRefreshers.set(key, null);
            },
        });

        const refreshAll = () => {
            if (applicationId.value) void load(applicationId.value, true);
            tableRefreshers.get(activeTab.value)?.();
        };

        const hasPending = computed(() => (application.value?.pendingApprovals.length ?? 0) > 0);
        const actions = computed(() =>
            application.value
                ? applicationActionsFor(application.value.status, {
                      canWrite: canWrite.value,
                      hasPendingApproval: hasPending.value,
                  })
                : [],
        );
        const primaryAction = computed(() => actions.value.find((action) => action.key === "editPolicy") ?? null);
        const overflowActions = computed(() =>
            actions.value.filter((action) => action.key !== primaryAction.value?.key),
        );

        const policyApplication = computed<PolicyApplication | null>(() => {
            const current = application.value;
            if (!current) return null;
            return {
                id: current.id,
                merchantId: current.merchantId,
                assignedWalletId: current.assignedWalletId,
                assignedWallet: current.assignedWallet,
                railWhitelist: current.railWhitelist,
                redirectDomains: current.redirectDomains,
                redactedFields: current.redactedFields,
            };
        });

        const openAction = (action: EntityAction) => {
            if (action.key === "editPolicy") {
                policyOpen.value = true;
                return;
            }
            modalError.value = "";
            actionChecklist.value = {};
            pendingTarget.value = { kind: "application", action };
        };

        const afterMutation = async (outcome?: Awaited<ReturnType<typeof runGoverned>>) => {
            if (outcome) {
                notice.value = outcome.kind === "approval" ? { approvalRequestId: outcome.approvalRequestId } : null;
            }
            refreshAll();
        };

        const submit = async (reason: string) => {
            const target = pendingTarget.value;
            const current = application.value;
            if (!target || !current) return;
            if (!actionChecklistComplete.value) {
                modalError.value = t("Complete all access action checklist items before submitting");
                return;
            }
            const checklist = ACCESS_ACTION_CHECKS.filter((check) => actionChecklist.value[check.key]).map((check) => check.key);
            submitting.value = true;
            modalError.value = "";
            try {
                const outcome = await runGoverned(() => {
                    if (target.kind === "application") {
                        return api.patch(urlsMap.applicationDetail(current.id), { status: target.action.target, reason, checklist });
                    }
                    if (target.kind === "token") return api.post(urlsMap.applicationRevokeToken(current.id, target.id), { reason, checklist });
                    if (target.kind === "link") return api.post(urlsMap.paymentLinkState(target.id), { state: "CANCELLED", reason, checklist });
                    return api.post(urlsMap.posTerminalStatus(target.id), { status: target.action.target, reason, checklist });
                });
                notifyOutcome(outcome, APPLIED_MESSAGE[target.kind]);
                pendingTarget.value = null;
                await afterMutation(outcome);
            } catch (cause) {
                modalError.value = reportCommerceError(cause);
            } finally {
                submitting.value = false;
            }
        };

        const beginRowAction = (target: PendingTarget) => {
            modalError.value = "";
            actionChecklist.value = {};
            pendingTarget.value = target;
        };

        const rowActions = (items: EntityAction[], toTarget: (action: EntityAction) => PendingTarget) =>
            items.length === 0 ? (
                <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
            ) : (
                <TableRowActions
                    items={items.map((action) => ({
                        key: action.key,
                        label: t(action.label),
                        icon: action.icon,
                        danger: action.danger,
                        disabled: action.disabled,
                        onClick: () => beginRowAction(toTarget(action)),
                    }))}
                />
            );

        const go = (name: string, params?: Record<string, string>, query?: Record<string, string>) =>
            void router.push({ name: relatedRouteName(route, name), params, query });

        const merchantName = computed(() =>
            application.value ? application.value.merchant.tradeName || application.value.merchant.legalName : "",
        );
        const plane = computed(() => (isSandboxMirror.value ? "SANDBOX" : "LIVE"));

        const metrics = computed<MetricItem[]>(() => {
            const data = summary.value;
            if (!data) return [];
            const currency = data.currency || application.value?.assignedWallet.currency || "LYD";
            const summaryValue = data.successRate !== null ? `${data.successRate}%` : "—";
            return [
                {
                    key: "volume",
                    label: t("Payment volume (30 days)"),
                    moneyAmount: data.paymentVolume,
                    currency,
                    subLabel: t("Successful payments in the application currency"),
                },
                {
                    key: "successRate",
                    label: t("Success rate (30 days)"),
                    value: summaryValue,
                    subLabel:
                        data.countedPayments > 0
                            ? `${data.successfulPayments} / ${data.countedPayments} ${t("counted payments")}`
                            : t("No counted payments yet"),
                },
                {
                    key: "activeLinks",
                    label: t("Active payment links"),
                    value: String(data.activePaymentLinks),
                    subLabel: `${t("Total")}: ${data.totalPaymentLinks}`,
                    badge: data.activePaymentLinks > 0 ? t("Live") : undefined,
                    badgeTone: "success",
                },
                {
                    key: "activeTokens",
                    label: t("Active API tokens"),
                    value: String(data.activeApiTokens),
                    subLabel: `${t("Total")}: ${data.totalApiTokens}`,
                },
                {
                    key: "activePos",
                    label: t("Active POS terminals"),
                    value: String(data.activePosTerminals),
                    subLabel: `${t("Total")}: ${data.totalPosTerminals}`,
                },
                {
                    key: "pendingApprovals",
                    label: t("Pending approvals"),
                    value: String(data.pendingApprovals),
                    badge: data.pendingApprovals > 0 ? t("Pending") : t("Clear"),
                    badgeTone: data.pendingApprovals > 0 ? "warning" : "success",
                },
            ];
        });

        const tabs = computed(() => [
            { value: "overview", label: t("Overview") },
            { value: "attempts", label: t("Payment attempts"), count: summary.value?.totalPayments },
            { value: "links", label: t("Payment links"), count: application.value?.paymentLinkCount },
            { value: "tokens", label: t("API tokens"), count: application.value?.accessTokenCount },
            { value: "pos", label: t("POS terminals"), count: application.value?.posTerminalCount },
            { value: "configuration", label: t("Configuration & security") },
            ...(canReadAudit.value ? [{ value: "activity", label: t("Activity & audit") }] : []),
        ]);

        // ------------------------------------------------------------- overview
        const renderOverview = (current: ApplicationDetail): VNodeChild => {
            const mode = railWhitelistModeOf(current.railWhitelist);
            const walletRestricted = isRestricted(current.redactedFields, "expectedMonthlyVolume", current.expectedMonthlyVolume);
            return (
                <PgStack gap="lg">
                    {current.status === "SUSPENDED" && (
                        <PgAlert tone="warning">
                            {t("This application is suspended and cannot accept new payments until an independent checker approves reactivation.")}
                        </PgAlert>
                    )}
                    {current.status === "CLOSED" && (
                        <PgAlert tone="neutral">{t("This application is closed and permanently unavailable for new payments.")}</PgAlert>
                    )}
                    {summaryError.value && (
                        <PgAlert tone="warning" density="compact">
                            <span>{t("Application metrics are unavailable right now")}: {summaryError.value}</span>{" "}
                            <PgButton size="small" variant="text" onClick={refreshAll}>
                                {t("Retry")}
                            </PgButton>
                        </PgAlert>
                    )}
                    {summary.value && <MetricStrip items={metrics.value} ariaLabel={t("Application metrics")} />}

                    <div
                        style={{
                            display: "grid",
                            gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))",
                            gap: "var(--pg-space-section)",
                            alignItems: "start",
                        }}
                    >
                        <SurfaceCard title={t("Application identity")}>
                            <DescriptionList
                                items={[
                                    { label: t("Application name"), value: current.name },
                                    { label: t("Application ID"), value: <MonoRef value={current.id} truncate={26} /> },
                                    {
                                        label: t("Merchant"),
                                        value: (
                                            <PgButton
                                                size="small"
                                                variant="text"
                                                onClick={() => go("MerchantDetail", { id: current.merchantId })}
                                            >
                                                {merchantName.value}
                                            </PgButton>
                                        ),
                                    },
                                    {
                                        label: t("Status"),
                                        value: <StatusBadge status={current.status} toneOverride={toBadgeTone(current.status)} />,
                                    },
                                    {
                                        label: t("Execution plane"),
                                        value: (
                                            <StatusBadge
                                                status={plane.value}
                                                label={plane.value}
                                                toneOverride={plane.value === "SANDBOX" ? "warning" : "info"}
                                                showDot={false}
                                            />
                                        ),
                                    },
                                    { label: t("Created"), value: formatDateTime(current.createdAt) },
                                    { label: t("Last updated"), value: formatDateTime(current.updatedAt) },
                                    ...(current.businessUseDescription
                                        ? [{ label: t("Business use description"), value: current.businessUseDescription }]
                                        : []),
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Settlement configuration")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Assigned settlement wallet"),
                                        value: (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <PgButton
                                                    size="small"
                                                    variant="text"
                                                    onClick={() => go("WalletDetail", { id: current.assignedWallet.id })}
                                                >
                                                    {t("Open wallet")}
                                                </PgButton>
                                                <MonoRef value={current.assignedWallet.id} truncate={12} />
                                                <StatusBadge
                                                    status={current.assignedWallet.status}
                                                    toneOverride={toBadgeTone(current.assignedWallet.status)}
                                                />
                                            </span>
                                        ),
                                    },
                                    { label: t("Wallet currency"), value: current.assignedWallet.currency },
                                    {
                                        label: t("Expected monthly volume"),
                                        value: (
                                            <MoneyOrRestricted
                                                amount={current.expectedMonthlyVolume}
                                                currency={current.assignedWallet.currency}
                                                restricted={walletRestricted}
                                            />
                                        ),
                                    },
                                    {
                                        label: t("Commission and fees"),
                                        value: (
                                            <PgButton
                                                size="small"
                                                variant="text"
                                                onClick={() => go("PricingControls")}
                                            >
                                                {t("Open pricing controls")}
                                            </PgButton>
                                        ),
                                    },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Payment configuration")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Enabled payment rails"),
                                        value:
                                            mode === "ALL" ? (
                                                <StatusBadge status="ACTIVE" label={t("All active rails allowed")} toneOverride="success" />
                                            ) : mode === "NONE" ? (
                                                <StatusBadge status="BLOCKED" label={t("No rails allowed")} toneOverride="warning" />
                                            ) : (
                                                <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                    <PillList items={current.railWhitelist ?? []} max={6} emptyLabel={t("No rails allowed")} />
                                                    {(current.railWhitelist?.length ?? 0) > 6 && (
                                                        <span style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                                                            +{(current.railWhitelist?.length ?? 0) - 6}
                                                        </span>
                                                    )}
                                                </span>
                                            ),
                                    },
                                    {
                                        label: t("Supported currencies"),
                                        value: <PillList items={[current.assignedWallet.currency]} />,
                                    },
                                    {
                                        label: t("Payment acceptance"),
                                        value:
                                            current.status === "ACTIVE" ? (
                                                <StatusBadge status="ACTIVE" label={t("Accepting payments")} toneOverride="success" />
                                            ) : current.status === "SUSPENDED" ? (
                                                <StatusBadge status="SUSPENDED" label={t("Suspended - no new payments")} toneOverride="danger" />
                                            ) : (
                                                <StatusBadge
                                                    status={current.status}
                                                    label={formatHumanStatus(current.status)}
                                                    toneOverride={toBadgeTone(current.status)}
                                                />
                                            ),
                                    },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Security and access")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Redirect domain policy"),
                                        value: isRestricted(current.redactedFields, "redirectDomains") ? (
                                            <RestrictedValue />
                                        ) : (
                                            <PillList
                                                items={current.redirectDomains}
                                                max={5}
                                                emptyLabel={t("No redirect domains configured")}
                                            />
                                        ),
                                    },
                                    {
                                        label: t("IP allowlists"),
                                        value:
                                            current.tokenIpRestrictedCount > 0
                                                ? `${current.tokenIpRestrictedCount} / ${current.accessTokenCount} ${t("tokens restricted")} · ${current.tokenCidrCount} ${t("CIDRs")}`
                                                : t("No IP allowlist configured"),
                                    },
                                    {
                                        label: t("Token posture"),
                                        value: (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <StatusBadge status="ACTIVE" label={`${current.tokenActiveCount} ${t("active")}`} toneOverride="success" />
                                                {current.tokenRevokedCount > 0 && (
                                                    <StatusBadge status="REVOKED" label={`${current.tokenRevokedCount} ${t("revoked")}`} toneOverride="danger" />
                                                )}
                                                {current.tokenExpiredCount > 0 && (
                                                    <StatusBadge status="EXPIRED" label={`${current.tokenExpiredCount} ${t("expired")}`} toneOverride="warning" />
                                                )}
                                            </span>
                                        ),
                                    },
                                    {
                                        label: t("Pending security changes"),
                                        value:
                                            current.pendingApprovals.length > 0
                                                ? `${current.pendingApprovals.length} ${t("awaiting approval")}`
                                                : t("None"),
                                    },
                                ]}
                            />
                        </SurfaceCard>
                    </div>

                    {current.pendingApprovals.length > 0 && (
                        <PgSection title={t("Pending approvals")}>
                            <PendingApprovalsList approvals={current.pendingApprovals} />
                        </PgSection>
                    )}
                </PgStack>
            );
        };

        // ------------------------------------------------------- config tab
        const renderConfiguration = (current: ApplicationDetail): VNodeChild => {
            const mode = railWhitelistModeOf(current.railWhitelist);
            return (
                <div
                    style={{
                        display: "grid",
                        gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))",
                        gap: "var(--pg-space-section)",
                        alignItems: "start",
                    }}
                >
                    <SurfaceCard
                        title={t("Rail whitelist")}
                        subtitle={t("Controls which active rails can be offered on this application's payment links.")}
                    >
                        {mode === "ALL" && (
                            <StatusBadge status="ACTIVE" label={t("All active rails allowed")} toneOverride="success" />
                        )}
                        {mode === "NONE" && (
                            <StatusBadge status="BLOCKED" label={t("No rails allowed")} toneOverride="warning" />
                        )}
                        {mode === "LIST" && <PillList items={current.railWhitelist ?? []} />}
                    </SurfaceCard>

                    <SurfaceCard
                        title={t("Redirect domain policy")}
                        subtitle={t("Checkout return URLs must match one of these origins.")}
                    >
                        {isRestricted(current.redactedFields, "redirectDomains") ? (
                            <RestrictedValue />
                        ) : (
                            <PillList
                                items={current.redirectDomains}
                                emptyLabel={t("No redirect domains configured")}
                            />
                        )}
                    </SurfaceCard>

                    <SurfaceCard title={t("Settlement and limits")}>
                        <DescriptionList
                            items={[
                                {
                                    label: t("Assigned settlement wallet"),
                                    value: (
                                        <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                            <PgButton
                                                size="small"
                                                variant="text"
                                                onClick={() => go("WalletDetail", { id: current.assignedWallet.id })}
                                            >
                                                {t("Open wallet")}
                                            </PgButton>
                                            <MonoRef value={current.assignedWallet.id} truncate={18} />
                                            <StatusBadge
                                                status={current.assignedWallet.status}
                                                toneOverride={toBadgeTone(current.assignedWallet.status)}
                                            />
                                        </span>
                                    ),
                                },
                                { label: t("Wallet currency"), value: current.assignedWallet.currency },
                                {
                                    label: t("Expected monthly volume"),
                                    value: (
                                        <MoneyOrRestricted
                                            amount={current.expectedMonthlyVolume}
                                            currency={current.assignedWallet.currency}
                                            restricted={isRestricted(
                                                current.redactedFields,
                                                "expectedMonthlyVolume",
                                                current.expectedMonthlyVolume,
                                            )}
                                        />
                                    ),
                                },
                                { label: t("Business use description"), value: current.businessUseDescription || "—" },
                            ]}
                        />
                    </SurfaceCard>

                    <SurfaceCard title={t("Identifiers and lifecycle")}>
                        <DescriptionList
                            items={[
                                { label: t("Application ID"), value: <MonoRef value={current.id} /> },
                                { label: t("Merchant ID"), value: <MonoRef value={current.merchantId} /> },
                                {
                                    label: t("Merchant"),
                                    value: (
                                        <PgButton
                                            size="small"
                                            variant="text"
                                            onClick={() => go("MerchantDetail", { id: current.merchantId })}
                                        >
                                            {merchantName.value}
                                        </PgButton>
                                    ),
                                },
                                { label: t("Status"), value: <StatusBadge status={current.status} toneOverride={toBadgeTone(current.status)} /> },
                                { label: t("Execution plane"), value: plane.value },
                                { label: t("Created"), value: formatDateTime(current.createdAt) },
                                { label: t("Last updated"), value: formatDateTime(current.updatedAt) },
                            ]}
                        />
                    </SurfaceCard>

                    <SurfaceCard title={t("Access posture")}>
                        <DescriptionList
                            items={[
                                {
                                    label: t("API tokens"),
                                    value: (
                                        <PgButton size="small" variant="text" onClick={() => setTab("tokens")}>
                                            {current.accessTokenCount} {t("tokens")} · {current.tokenActiveCount} {t("active")}
                                        </PgButton>
                                    ),
                                },
                                {
                                    label: t("IP allowlists"),
                                    value:
                                        current.tokenIpRestrictedCount > 0
                                            ? `${current.tokenIpRestrictedCount} ${t("tokens restricted")} · ${current.tokenCidrCount} ${t("CIDRs")}`
                                            : t("No IP allowlist configured"),
                                },
                                {
                                    label: t("POS terminals"),
                                    value: (
                                        <PgButton size="small" variant="text" onClick={() => setTab("pos")}>
                                            {current.posTerminalCount} {t("terminals")}
                                        </PgButton>
                                    ),
                                },
                                {
                                    label: t("Pending approvals"),
                                    value:
                                        current.pendingApprovals.length > 0
                                            ? `${current.pendingApprovals.length} ${t("awaiting approval")}`
                                            : t("None"),
                                },
                            ]}
                        />
                    </SurfaceCard>
                </div>
            );
        };

        // ------------------------------------------------------- attempts tab
        const attemptHeaders = computed<TableHeader<TransactionRow>[]>(() => [
            {
                key: "reference",
                label: "Reference",
                value: (row) => row.reference,
                Value: ({ row }: { row: TransactionRow }) => (
                    <PgButton
                        size="small"
                        variant="text"
                        onClick={() => go("PaymentAttemptDetail", { id: row.id })}
                    >
                        {row.reference}
                    </PgButton>
                ),
            },
            {
                key: "status",
                label: "Status",
                sortKey: "status",
                value: (row) => row.status,
                Value: ({ row }: { row: TransactionRow }) => (
                    <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                        <StatusBadge status={row.status} label={formatHumanStatus(row.status)} toneOverride={toBadgeTone(row.status)} />
                        {row.hasOpenCase && <StatusBadge status="CASE" label={t("Case")} toneOverride="warning" showDot={false} />}
                    </span>
                ),
            },
            {
                key: "requestedAmount",
                label: "Amount",
                sortKey: "requestedAmount",
                money: true,
                value: (row) => row.requestedAmount ?? "",
                Value: ({ row }: { row: TransactionRow }) =>
                    row.requestedAmount === null ? (
                        <RestrictedValue />
                    ) : (
                        <MoneyDisplay amount={row.requestedAmount} currency={row.currency} size="sm" />
                    ),
            },
            {
                key: "rail",
                label: "Rail",
                value: (row) => row.rail.nameEn,
                Value: ({ row }: { row: TransactionRow }) => (
                    <span style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        <span>{row.rail.nameEn}</span>
                        <span style={{ fontSize: "11px", color: "var(--pg-ink-muted)" }}>{row.rail.code}</span>
                    </span>
                ),
            },
            {
                key: "gateway",
                label: "Gateway",
                value: (row) => row.gateway.name,
                Value: ({ row }: { row: TransactionRow }) => (
                    <span style={{ display: "flex", flexDirection: "column", gap: "4px" }}>
                        <span>{row.gateway.name}</span>
                        {row.providerSource || row.providerEnvironment ? (
                            <PgProviderBadge
                                providerSource={row.providerSource ?? undefined}
                                providerEnvironment={row.providerEnvironment ?? undefined}
                                executionPlane={plane.value}
                                showEnvironment={true}
                                showPlane={false}
                                size="sm"
                            />
                        ) : null}
                    </span>
                ),
            },
            {
                key: "createdAt",
                label: "Created",
                sortKey: "createdAt",
                value: (row) => row.createdAt,
                Value: ({ row }: { row: TransactionRow }) => <span class="pg-tabular">{formatDateTime(row.createdAt)}</span>,
            },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }: { row: TransactionRow }) => (
                    <TableRowActions
                        primaryAction={{
                            label: t("Inspect"),
                            icon: "mdi-file-search-outline",
                            onClick: () => go("PaymentAttemptDetail", { id: row.id }),
                        }}
                        items={[]}
                    />
                ),
            },
        ]);

        const attemptsFilters = computed(() =>
            scopedFilters(transactionFilters, ["applicationId", "merchantId"]),
        );

        const renderAttempts = (current: ApplicationDetail): VNodeChild => (
            <PgApiTable<TransactionRow>
                key={`attempts-${current.id}`}
                title={t("Payment attempts")}
                endpoint={urlsMap.transactionsList}
                params={{ applicationId: current.id }}
                headers={attemptHeaders.value}
                filters={attemptsFilters.value}
                defaultSort={{ key: "createdAt", direction: "desc" }}
                defaultPageSize={25}
                apiDataExtractor={(payload: any) => (payload?.transactions ?? []) as TransactionRow[]}
                apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                rowKey={(row) => row.id}
                exportFilename={`application-attempts-${current.id.slice(0, 8)}`}
                emptyTitle={t("No payment attempts yet")}
                emptyDescription={t("Payments initiated through this application will appear here.")}
                {...registerTableRefresh("attempts")}
            />
        );

        // ------------------------------------------------------- links tab
        const linkHeaders = computed<TableHeader<ApplicationLinkRow>[]>(() => [
            {
                key: "key",
                label: "Link",
                value: (row) => row.key,
                Value: ({ row }: { row: ApplicationLinkRow }) => (
                    <span style={{ display: "flex", flexDirection: "column", gap: "3px", alignItems: "flex-start" }}>
                        <PgButton size="small" variant="text" onClick={() => go("PaymentLinkDetail", { id: row.id })}>
                            {row.title || row.key}
                        </PgButton>
                        {row.title && (
                            <span style={{ fontSize: "11px", color: "var(--pg-ink-muted)" }} class="pg-mono" dir="ltr">
                                {row.key}
                            </span>
                        )}
                        {row.matchedAttempt && (
                            <PgButton
                                size="small"
                                variant="tonal"
                                onClick={() => go("PaymentAttemptDetail", { id: row.matchedAttempt!.id })}
                            >
                                {t("Payment attempt")} · {row.matchedAttempt.reference}
                            </PgButton>
                        )}
                    </span>
                ),
            },
            {
                key: "amount",
                label: "Amount",
                sortKey: "amount",
                money: true,
                value: (row) => row.amount,
                Value: ({ row }: { row: ApplicationLinkRow }) => (
                    <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" />
                ),
            },
            {
                key: "uses",
                label: "Usage",
                value: (row) => `${row.confirmedCount}/${row.infiniteUse ? "∞" : row.useCount}`,
                Value: ({ row }: { row: ApplicationLinkRow }) => (
                    <span style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        <span class="pg-tabular">
                            {row.confirmedCount} / {row.infiniteUse ? "∞" : row.useCount}
                        </span>
                        <span style={{ fontSize: "11px", color: "var(--pg-ink-muted)" }}>
                            {t("Active reservations")}: {row.activeLockedCount}
                        </span>
                    </span>
                ),
            },
            {
                key: "state",
                label: "State",
                sortKey: "state",
                value: (row) => row.state,
                Value: ({ row }: { row: ApplicationLinkRow }) => (
                    <StatusBadge status={row.state} label={formatHumanStatus(row.state)} toneOverride={toBadgeTone(row.state)} />
                ),
            },
            {
                key: "expiresAt",
                label: "Expires",
                sortKey: "expiresAt",
                value: (row) => row.expiresAt ?? "",
                Value: ({ row }: { row: ApplicationLinkRow }) =>
                    row.expiresAt ? formatDateTime(row.expiresAt) : <span style={{ color: "var(--pg-ink-muted)" }}>{t("No expiry")}</span>,
            },
            {
                key: "createdAt",
                label: "Created",
                sortKey: "createdAt",
                value: (row) => row.createdAt,
                Value: ({ row }: { row: ApplicationLinkRow }) => <span class="pg-tabular">{formatDateTime(row.createdAt)}</span>,
            },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }: { row: ApplicationLinkRow }) =>
                    rowActions(paymentLinkActionsFor(row.state, canWrite.value), (action) => ({
                        kind: "link",
                        action,
                        id: row.id,
                        name: row.title || row.key,
                    })),
            },
        ]);

        const linkFilters = computed(() =>
            scopedFilters(tableRegistry.ApplicationPaymentLinks?.filters ?? [], ["applicationId", "merchantId"]),
        );

        const renderLinks = (current: ApplicationDetail): VNodeChild => (
            <PgApiTable<ApplicationLinkRow>
                key={`links-${current.id}`}
                title={t("Payment links")}
                endpoint={urlsMap.paymentLinksList}
                params={{ applicationId: current.id }}
                headers={linkHeaders.value}
                filters={linkFilters.value}
                defaultSort={{ key: "createdAt", direction: "desc" }}
                defaultPageSize={25}
                apiDataExtractor={(payload: any) => (payload?.paymentLinks ?? []) as ApplicationLinkRow[]}
                apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                rowKey={(row) => row.id}
                exportFilename={`application-links-${current.id.slice(0, 8)}`}
                emptyTitle={t("No payment links yet")}
                emptyDescription={t("Payment links created by this application will appear here.")}
                {...registerTableRefresh("links")}
            />
        );

        // ------------------------------------------------------- tokens tab
        const tokenHeaders = computed<TableHeader<ApplicationToken>[]>(() => [
            {
                key: "name",
                label: "Token",
                sortKey: "name",
                value: (row) => row.name,
                Value: ({ row }: { row: ApplicationToken }) => (
                    <span style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        <strong style={{ fontSize: "12.5px" }}>{row.name}</strong>
                        <span dir="ltr" class="pg-mono" style={{ fontSize: "11px", color: "var(--pg-ink-muted)" }}>
                            ****{row.lastFour}
                        </span>
                    </span>
                ),
            },
            {
                key: "env",
                label: "Environment",
                value: (row) => row.env,
                Value: ({ row }: { row: ApplicationToken }) => (
                    <StatusBadge
                        status={row.env}
                        label={row.env}
                        toneOverride={row.env === "SANDBOX" ? "warning" : "info"}
                        showDot={false}
                    />
                ),
            },
            {
                key: "scopes",
                label: "Scopes",
                value: (row) => row.scopes.join(" "),
                Value: ({ row }: { row: ApplicationToken }) => <PillList items={row.scopes} max={3} emptyLabel="—" />,
            },
            {
                key: "ip",
                label: "IP allowlist",
                value: (row) => (row.ipWhitelistEnabled ? row.cidrs.join(" ") : ""),
                Value: ({ row }: { row: ApplicationToken }) => {
                    const state = tokenAllowlistState(row);
                    if (state === "ACTIVE") return <PillList items={row.cidrs} max={2} />;
                    if (state === "ACTIVE_EMPTY") {
                        return <StatusBadge status="ACTIVE" label={t("Enabled, no CIDR")} toneOverride="warning" />;
                    }
                    if (state === "STORED_OFF") {
                        return (
                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                <StatusBadge status="INACTIVE" label={t("Off")} toneOverride="neutral" />
                                <PillList items={row.cidrs} max={2} />
                            </span>
                        );
                    }
                    return <span style={{ color: "var(--pg-ink-muted)" }}>{t("Not restricted")}</span>;
                },
            },
            {
                key: "lastUsedAt",
                label: "Last used",
                sortKey: "lastUsedAt",
                value: (row) => row.lastUsedAt ?? "",
                Value: ({ row }: { row: ApplicationToken }) =>
                    row.lastUsedAt ? formatDateTime(row.lastUsedAt) : <span style={{ color: "var(--pg-ink-muted)" }}>—</span>,
            },
            {
                key: "expiresAt",
                label: "Expires",
                sortKey: "expiresAt",
                value: (row) => row.expiresAt ?? "",
                Value: ({ row }: { row: ApplicationToken }) =>
                    row.expiresAt ? formatDateTime(row.expiresAt) : <span style={{ color: "var(--pg-ink-muted)" }}>{t("No expiry")}</span>,
            },
            {
                key: "createdAt",
                label: "Created",
                sortKey: "createdAt",
                value: (row) => row.createdAt,
                Value: ({ row }: { row: ApplicationToken }) => <span class="pg-tabular">{formatDateTime(row.createdAt)}</span>,
            },
            {
                key: "status",
                label: "Status",
                value: (row) => row.status,
                Value: ({ row }: { row: ApplicationToken }) => (
                    <StatusBadge status={row.status} toneOverride={toBadgeTone(row.status)} />
                ),
            },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }: { row: ApplicationToken }) =>
                    rowActions(tokenActionsFor(row.status, canWrite.value), (action) => ({
                        kind: "token",
                        action,
                        id: row.id,
                        name: `${row.name} ****${row.lastFour}`,
                    })),
            },
        ]);

        const tokenFilters = computed(() =>
            scopedFilters(tableRegistry.ApplicationTokens?.filters ?? [], ["applicationId", "merchantId"]),
        );

        const renderTokens = (current: ApplicationDetail): VNodeChild => (
            <PgApiTable<ApplicationToken>
                key={`tokens-${current.id}`}
                title={t("API tokens")}
                endpoint={urlsMap.accessTokensList}
                params={{ applicationId: current.id }}
                headers={tokenHeaders.value}
                filters={tokenFilters.value}
                defaultSort={{ key: "createdAt", direction: "desc" }}
                defaultPageSize={25}
                apiDataExtractor={(payload: any) => (payload?.accessTokens ?? []) as ApplicationToken[]}
                apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                rowKey={(row) => row.id}
                exportFilename={`application-tokens-${current.id.slice(0, 8)}`}
                emptyTitle={t("No API tokens yet")}
                emptyDescription={t("Merchant-created access tokens for this application will appear here.")}
                {...registerTableRefresh("tokens")}
            />
        );

        // ------------------------------------------------------- pos tab
        const posHeaders = computed<TableHeader<ApplicationPosRow>[]>(() => [
            {
                key: "name",
                label: "Terminal",
                sortKey: "name",
                value: (row) => row.name,
                Value: ({ row }: { row: ApplicationPosRow }) => (
                    <span style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        <strong style={{ fontSize: "12.5px" }}>{row.name}</strong>
                        <span style={{ fontSize: "11px", color: "var(--pg-ink-muted)" }}>{row.location || "—"}</span>
                    </span>
                ),
            },
            {
                key: "status",
                label: "Status",
                sortKey: "status",
                value: (row) => row.status,
                Value: ({ row }: { row: ApplicationPosRow }) => (
                    <StatusBadge status={row.status} toneOverride={toBadgeTone(row.status)} />
                ),
            },
            {
                key: "screenCount",
                label: "Screens",
                value: (row) => String(row.screenCount),
                Value: ({ row }: { row: ApplicationPosRow }) => <span class="pg-tabular">{row.screenCount}</span>,
            },
            {
                key: "lastActiveAt",
                label: "Last active",
                value: (row) => row.lastActiveAt ?? "",
                Value: ({ row }: { row: ApplicationPosRow }) =>
                    row.lastActiveAt ? formatDateTime(row.lastActiveAt) : <span style={{ color: "var(--pg-ink-muted)" }}>—</span>,
            },
            {
                key: "createdAt",
                label: "Created",
                sortKey: "createdAt",
                value: (row) => row.createdAt,
                Value: ({ row }: { row: ApplicationPosRow }) => <span class="pg-tabular">{formatDateTime(row.createdAt)}</span>,
            },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }: { row: ApplicationPosRow }) =>
                    rowActions(posActionsFor(row.status, canWrite.value), (action) => ({
                        kind: "pos",
                        action,
                        id: row.id,
                        name: row.name,
                    })),
            },
        ]);

        const posFilters = computed(() =>
            scopedFilters(tableRegistry.ApplicationPosTerminals?.filters ?? [], ["applicationId", "merchantId"]),
        );

        const renderPos = (current: ApplicationDetail): VNodeChild => (
            <PgApiTable<ApplicationPosRow>
                key={`pos-${current.id}`}
                title={t("POS terminals")}
                endpoint={urlsMap.posTerminalsList}
                params={{ applicationId: current.id }}
                headers={posHeaders.value}
                filters={posFilters.value}
                defaultSort={{ key: "createdAt", direction: "desc" }}
                defaultPageSize={25}
                apiDataExtractor={(payload: any) => (payload?.posTerminals ?? []) as ApplicationPosRow[]}
                apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                rowKey={(row) => row.id}
                exportFilename={`application-terminals-${current.id.slice(0, 8)}`}
                emptyTitle={t("No POS terminals yet")}
                emptyDescription={t("POS terminals created for this application will appear here.")}
                {...registerTableRefresh("pos")}
            />
        );

        // ------------------------------------------------------- activity tab
        const auditHeaders = computed<TableHeader<AuditLogRow>[]>(() => [
            {
                key: "createdAt",
                label: "When",
                sortKey: "createdAt",
                value: (row) => row.createdAt,
                Value: ({ row }: { row: AuditLogRow }) => <span class="pg-tabular">{formatDateTime(row.createdAt)}</span>,
            },
            {
                key: "action",
                label: "Action",
                sortKey: "action",
                value: (row) => row.action,
                Value: ({ row }: { row: AuditLogRow }) => (
                    <StatusBadge status={row.action} label={formatHumanStatus(row.action)} showDot={false} />
                ),
            },
            {
                key: "actor",
                label: "By",
                value: (row) => row.actorEmail || row.actorId,
                Value: ({ row }: { row: AuditLogRow }) => (
                    <span style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        <span>{row.actorEmail || row.actorId}</span>
                        <span style={{ fontSize: "11px", color: "var(--pg-ink-muted)" }}>{formatHumanStatus(row.role)}</span>
                    </span>
                ),
            },
            {
                key: "change",
                label: "Change",
                sortable: false,
                value: (row) => summarizeAuditChange(row.beforeJson, row.afterJson).join(" "),
                Value: ({ row }: { row: AuditLogRow }) =>
                    row.beforeJson || row.afterJson ? (
                        <AuditChangeChips before={row.beforeJson} after={row.afterJson} />
                    ) : (
                        <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                    ),
            },
            {
                key: "approval",
                label: "Approval",
                sortable: false,
                value: (row) => row.approvalRequestId ?? "",
                Value: ({ row }: { row: AuditLogRow }) =>
                    row.approvalRequestId ? (
                        <PgButton
                            size="x-small"
                            variant="text"
                            onClick={() => void router.push({ name: relatedRouteName(route, "Approvals"), query: { open: row.approvalRequestId! } })}
                        >
                            {t("Open in Approvals")}
                        </PgButton>
                    ) : (
                        <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                    ),
            },
        ]);

        const renderActivity = (current: ApplicationDetail): VNodeChild => (
            <PgApiTable<AuditLogRow>
                key={`activity-${current.id}`}
                title={t("Activity & audit")}
                endpoint={urlsMap.auditLogs}
                params={{ entityType: "APPLICATION", entityId: current.id }}
                headers={auditHeaders.value}
                filters={auditFilters}
                defaultSort={{ key: "createdAt", direction: "desc" }}
                defaultPageSize={25}
                apiDataExtractor={(payload: any) => (payload?.auditLogs ?? []) as AuditLogRow[]}
                apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                rowKey={(row) => row.id}
                emptyTitle={t("No activity recorded yet")}
                emptyDescription={t("Governance and configuration changes for this application will appear here.")}
                xlsx={false}
                {...registerTableRefresh("activity")}
            />
        );

        const targetMode = (): "immediate" | "approval" => pendingTarget.value?.action.mode ?? "immediate";
        const targetTitle = (): string => {
            const target = pendingTarget.value;
            if (!target) return "";
            return target.kind === "application" ? t(target.action.label) : `${t(target.action.label)} · ${target.name}`;
        };
        const targetDescription = (): string => {
            const target = pendingTarget.value;
            if (!target) return "";
            if (target.kind === "token") {
                return t("A revoked token stops working at once and cannot be restored. The merchant must create a new one.");
            }
            if (target.kind === "link") return t("A cancelled payment link can no longer be paid and cannot be reactivated.");
            if (target.action.mode === "approval") return t("Restoring access needs an independent checker.");
            return t("Restricting access takes effect immediately.");
        };

        return (): VNodeChild => {
            const current = application.value;
            return (
                <>
                    <PgPage>
                        <PgStack gap="lg">
                            <PageHeader
                                title={current?.name || t("Application")}
                                subtitle={current ? merchantName.value : ""}
                                badge={current ? current.status : undefined}
                                badgeLabel={current ? formatHumanStatus(current.status) : undefined}
                                badgeTone={current ? toBadgeTone(current.status) : "neutral"}
                                breadcrumbs={[
                                    { label: t("Applications"), to: { name: relatedRouteName(route, "Applications") } },
                                    { label: current?.name || t("Application") },
                                ]}
                                v-slots={{
                                    meta: () =>
                                        current ? (
                                            <>
                                                <MonoRef value={current.id} truncate={26} />
                                                <StatusBadge
                                                    status={plane.value}
                                                    label={plane.value}
                                                    toneOverride={plane.value === "SANDBOX" ? "warning" : "info"}
                                                    showDot={false}
                                                />
                                                <PgButton
                                                    size="x-small"
                                                    variant="text"
                                                    prependIcon="mdi-storefront-outline"
                                                    onClick={() => go("MerchantDetail", { id: current.merchantId })}
                                                >
                                                    {merchantName.value}
                                                </PgButton>
                                            </>
                                        ) : null,
                                }}
                            >
                                <PgButton
                                    variant="tonal"
                                    prependIcon="mdi-arrow-left"
                                    onClick={() => goBack(router, { name: relatedRouteName(route, "Applications") })}
                                >
                                    {t("Applications")}
                                </PgButton>
                                <PgButton
                                    variant="tonal"
                                    prependIcon="mdi-refresh"
                                    loading={refreshing.value}
                                    onClick={refreshAll}
                                >
                                    {t("Refresh")}
                                </PgButton>
                                {primaryAction.value && (
                                    <PgButton
                                        variant="primary"
                                        prependIcon={primaryAction.value.icon}
                                        disabled={primaryAction.value.disabled}
                                        title={primaryAction.value.disabledReason ? t(primaryAction.value.disabledReason) : undefined}
                                        onClick={() => openAction(primaryAction.value!)}
                                    >
                                        {t(primaryAction.value.label)}
                                    </PgButton>
                                )}
                                {overflowActions.value.length > 0 && (
                                    <PgMenu
                                        v-slots={{
                                            activator: () => (
                                                <PgButton variant="tonal" prependIcon="mdi-dots-horizontal" ariaLabel={t("More actions")}>
                                                    {t("More actions")}
                                                </PgButton>
                                            ),
                                            default: () => (
                                                <div class="pg-menu-list" role="menu" aria-label={t("Actions")}>
                                                    {overflowActions.value.map((action) => (
                                                        <button
                                                            key={action.key}
                                                            type="button"
                                                            role="menuitem"
                                                            class="pg-menu-item"
                                                            disabled={action.disabled}
                                                            title={action.disabledReason ? t(action.disabledReason) : undefined}
                                                            style={action.danger ? { color: "var(--pg-status-danger-text)" } : undefined}
                                                            onClick={() => openAction(action)}
                                                        >
                                                            {t(action.label)}
                                                        </button>
                                                    ))}
                                                </div>
                                            ),
                                        }}
                                    />
                                )}
                            </PageHeader>

                            {notice.value && (
                                <ApprovalSubmittedNotice
                                    approvalRequestId={notice.value.approvalRequestId}
                                    onDismiss={() => (notice.value = null)}
                                />
                            )}

                            {loading.value && !current ? (
                                <StateView loading />
                            ) : error.value ? (
                                <StateView error={error.value} onRetry={() => applicationId.value && void load(applicationId.value)} />
                            ) : current ? (
                                <PgStack gap="lg">
                                    <SegmentedTabs
                                        modelValue={activeTab.value}
                                        ariaLabel={t("Application sections")}
                                        tabs={tabs.value}
                                        onUpdate:modelValue={setTab}
                                    />
                                    {activeTab.value === "overview" && renderOverview(current)}
                                    {activeTab.value === "attempts" && renderAttempts(current)}
                                    {activeTab.value === "links" && renderLinks(current)}
                                    {activeTab.value === "tokens" && renderTokens(current)}
                                    {activeTab.value === "pos" && renderPos(current)}
                                    {activeTab.value === "configuration" && renderConfiguration(current)}
                                    {activeTab.value === "activity" && canReadAudit.value && renderActivity(current)}
                                </PgStack>
                            ) : null}
                        </PgStack>
                    </PgPage>

                    <ReasonModal
                        modelValue={pendingTarget.value !== null}
                        onUpdate:modelValue={(value: boolean) => {
                            if (!value) pendingTarget.value = null;
                        }}
                        title={targetTitle()}
                        description={targetDescription()}
                        mode={targetMode()}
                        danger={pendingTarget.value?.action.danger ?? false}
                        submitLabel={pendingTarget.value ? t(pendingTarget.value.action.label) : ""}
                        loading={submitting.value}
                        errorMessage={modalError.value}
                        onSubmit={(reason: string) => void submit(reason)}
                    >
                        <FormChecklist
                            checks={[...ACCESS_ACTION_CHECKS]}
                            modelValue={actionChecklist.value}
                            onUpdate:modelValue={(value: Record<string, boolean>) => (actionChecklist.value = value)}
                            show={showChecklists}
                            title={t("Access action checklist")}
                            complete={actionChecklistComplete.value}
                            incompleteMessage={t("Complete all access action checklist items before submitting")}
                        />
                    </ReasonModal>

                    <ApplicationPolicyModal
                        modelValue={policyOpen.value}
                        application={policyApplication.value}
                        onUpdate:modelValue={(value: boolean) => (policyOpen.value = value)}
                        onSubmitted={(outcome: Awaited<ReturnType<typeof runGoverned>>) => void afterMutation(outcome)}
                    />
                </>
            );
        };
    },
});
