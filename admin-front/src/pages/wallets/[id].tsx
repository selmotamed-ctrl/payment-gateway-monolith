import {
    DescriptionList,
    EmptyState,
    FormChecklist,
    MetricStrip,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgApiTable,
    PgButton,
    PgPage,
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
import { computed, reactive, ref, watch, type VNodeChild } from "vue";
import { defineComponent } from "@/utils/dc";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import { api } from "@/state/api";
import { hasOneOfAuthorities } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiError, extractApiErrorMessage } from "@/utils/errors/extractor";
import { isRestricted } from "@/pages/merchants/commerceGovernance";
import { notifyOutcome, reportCommerceError, runGoverned } from "@/pages/merchants/governedRequest";
import ReasonModal from "@/pages/merchants/components/ReasonModal";
import { showSnackBar } from "@/utils/snackBar";
import { areChecklistsVisible } from "@/constants/env";
import { goBack, relatedRouteName } from "@/utils/navigation";
import {
    ApprovalSubmittedNotice,
    PendingApprovalsList,
    RestrictedValue,
    formatDateTime,
    toBadgeTone,
} from "@/pages/merchants/components/commerceBits";
import { AccountLinesTable } from "@/components/ledger/AccountLinesTable";
import { GlAccountPanel } from "@/components/ledger/GlAccountPanel";
import { tableRegistry } from "@/tables/tableRegistry";
import { walletActionsFor, type WalletAction } from "./walletActions";
import { parseWalletTab, postedSinceCheckpoint, statusChangeOf, type WalletTab } from "./walletModel";
import type { WalletAuditEvent, WalletDetail } from "./types";

const WALLET_ACTION_CHECKS = [
    { key: "WALLET_SCOPE_VERIFIED", label: "Wallet and merchant scope verified" },
    { key: "BALANCE_AND_CASHOUT_REVIEWED", label: "Balance and pending cash-outs reviewed" },
    { key: "REASON_CONFIRMED", label: "Reason confirmed" },
    { key: "AUTHORITY_CONFIRMED", label: "Authority to change containment confirmed" },
] as const;

const AUDIT_ACTIONS = ["WALLET_FROZEN", "WALLET_UNFROZEN"];

type WalletTabKey =
    | "overview"
    | "statement"
    | "gl"
    | "applications"
    | "payment-links"
    | "cashouts"
    | "adjustments"
    | "activity";

type WalletApplicationRow = {
    id: string;
    name: string;
    status: string;
    expectedMonthlyVolume: string | null;
    assignedWallet?: { currency: string };
    accessTokenCount?: number;
    paymentLinkCount?: number;
    posTerminalCount?: number;
    redactedFields?: string[];
    createdAt: string;
};

type WalletLinkRow = {
    id: string;
    key: string;
    title: string | null;
    application: { id: string; name: string };
    amount: string;
    currency: string;
    feeBearer: string;
    infiniteUse: boolean;
    useCount: number;
    confirmedCount: number;
    activeLockedCount: number;
    state: string;
    expiresAt: string | null;
    createdAt: string;
};

type WalletCashoutRow = {
    id: string;
    state: string;
    amount: string;
    currency: string;
    destination: Record<string, unknown> | null;
    adjustmentId: string | null;
    adjustmentState: string | null;
    requestedAt: string;
    createdAt: string;
    ageHours: number;
    merchantName: string;
};

type WalletAdjustmentRow = {
    id: string;
    type: string;
    state: string;
    amount: string;
    currency: string;
    reason: string;
    sourceAttemptId: string | null;
    sourceAttemptReference: string | null;
    disputeId: string | null;
    disputeReference: string | null;
    approvalState: string | null;
    journalEntryId: string | null;
    createdAt: string;
};

const scoped = (filters: TableFilter[], exclude: string[]): TableFilter[] =>
    filters.filter((filter) => !exclude.includes(filter.key));

const destinationText = (destination: Record<string, unknown> | null | undefined): string => {
    if (!destination) return "—";
    const bank = String(destination.bank ?? destination.bankName ?? "");
    const account = String(destination.account ?? destination.accountNumber ?? destination.iban ?? "");
    return [bank, account].filter(Boolean).join(" · ") || "—";
};

const formatAge = (hours: number): string => (hours < 24 ? `${hours}h` : `${Math.round(hours / 24)}d`);

/**
 * Wallet investigation page: overview, server-paginated statement, native GL account section,
 * and server-backed applications, payment links, cash-outs, adjustments and status history.
 */
const WalletDetailPage = defineComponent({
    name: "WalletDetailPage",
    rerender: true,
    setup() {
        const { t } = useLocale();
        const route = useRoute();
        const router = useRouter();
        const walletId = computed(() => String(route.params.id ?? ""));
        const isSandboxMirror = computed(() => route.meta.sandboxMirror === true);
        const wallet = ref<WalletDetail | null>(null);
        const current = reactive<Partial<WalletDetail>>({}) as WalletDetail;
        watch(
            wallet,
            (value) => {
                if (value) Object.assign(current, value);
                else for (const key of Object.keys(current)) delete (current as any)[key];
            },
            { immediate: true, deep: true },
        );
        const loading = ref(true);
        const refreshing = ref(false);
        const error = ref<string | null>(null);
        const errorStatus = ref<number | null>(null);
        const notice = ref<{ approvalRequestId: string | null } | null>(null);
        const pendingAction = ref<WalletAction | null>(null);
        const showChecklists = areChecklistsVisible();
        const actionChecklist = ref<Record<string, boolean>>({});
        const actionChecklistComplete = computed(
            () => !showChecklists || WALLET_ACTION_CHECKS.every((check) => actionChecklist.value[check.key] === true),
        );
        const submitting = ref(false);
        const modalError = ref("");
        const statement = ref<{ refresh: () => void } | null>(null);
        const tableRefreshers = new Map<string, (() => void) | null>();
        let sequence = 0;

        const canWrite = computed(() => hasOneOfAuthorities(["merchant:write"]));
        const canReadCashouts = computed(() =>
            hasOneOfAuthorities(["cashout.process", "cashout:read", "finance:read"]),
        );
        const canReadAdjustments = computed(() =>
            hasOneOfAuthorities(["finance:read", "profit.read", "liquidity.read", "adjustments.propose"]),
        );
        const canReadGl = computed(() =>
            hasOneOfAuthorities(["profit.read", "liquidity.read", "finance:read"]),
        );

        const requestedTab = computed<WalletTabKey>(() => parseWalletTab(route.query.tab) as WalletTabKey);
        const allowedTabs = computed<WalletTabKey[]>(() => {
            const tabs: WalletTabKey[] = ["overview", "statement"];
            if (canReadGl.value) tabs.push("gl");
            tabs.push("applications", "payment-links");
            if (canReadCashouts.value) tabs.push("cashouts");
            if (canReadAdjustments.value) tabs.push("adjustments");
            tabs.push("activity");
            return tabs;
        });
        const activeTab = computed<WalletTabKey>(() =>
            allowedTabs.value.includes(requestedTab.value) ? requestedTab.value : "overview",
        );

        const setTab = (value: string) => {
            const next = parseWalletTab(value) as WalletTabKey;
            const query = next === "overview" ? {} : { tab: next };
            void router.replace({ query });
        };

        const load = async (id: string, silent = false) => {
            const mine = ++sequence;
            if (!silent) loading.value = true;
            else refreshing.value = true;
            error.value = null;
            errorStatus.value = null;
            try {
                const response = await api.get(urlsMap.walletDetail(id));
                if (mine !== sequence) return;
                const payload = response.data?.data ?? response.data ?? {};
                wallet.value = (payload.wallet ?? payload) as WalletDetail;
            } catch (cause) {
                if (mine !== sequence) return;
                errorStatus.value = extractApiError(cause)?.status ?? (cause as { response?: { status?: number } })?.response?.status ?? null;
                error.value = extractApiErrorMessage(cause);
                wallet.value = null;
            } finally {
                if (mine === sequence) {
                    loading.value = false;
                    refreshing.value = false;
                }
            }
        };

        watch(
            [walletId, isSandboxMirror],
            ([id], previous) => {
                const previousId = previous?.[0] ? String(previous[0]) : "";
                notice.value = null;
                pendingAction.value = null;
                wallet.value = null;
                error.value = null;
                errorStatus.value = null;
                if (id) {
                    if (previousId && previousId !== id) {
                        const query = activeTab.value === "overview" ? {} : { tab: activeTab.value };
                        void router.replace({ query });
                    }
                    void load(id);
                } else {
                    sequence += 1;
                    loading.value = false;
                }
            },
            { immediate: true },
        );

        const registerTableRefresh = (key: string) => ({
            setRefreshHook: (hook: any) => {
                tableRefreshers.set(key, () => hook.refreshAsIs?.());
            },
            clearRefreshHook: () => {
                tableRefreshers.set(key, null);
            },
        });

        const refreshAll = () => {
            if (walletId.value) void load(walletId.value, true);
            statement.value?.refresh();
            tableRefreshers.get(activeTab.value)?.();
        };

        const go = (name: string, params?: Record<string, string>, query?: Record<string, string>) =>
            void router.push({ name: relatedRouteName(route, name), params, query });

        const copyWalletSummary = async () => {
            const entry = wallet.value;
            if (!entry) return;
            const summary = {
                walletId: entry.id,
                merchantId: entry.merchantId,
                merchant: entry.merchant,
                currency: entry.currency,
                status: entry.status,
                liveBalance: entry.liveBalance,
                checkpointBalance: entry.checkpointBalance,
                checkpointAt: entry.glAccount.checkpointAt,
                shardCount: entry.glAccount.shardCount ?? entry.shards.length,
                pendingCashouts: entry.pendingCashoutCount,
                applications: entry.applicationCount,
                paymentLinks: entry.paymentLinkCount,
                pendingApprovals: entry.pendingApprovals.length,
                redactedFields: entry.redactedFields,
                url: window.location.href,
            };
            try {
                await navigator.clipboard.writeText(JSON.stringify(summary, null, 2));
                showSnackBar({ type: "success", message: t("Wallet summary copied") });
            } catch {
                showSnackBar({ type: "error", message: t("Could not copy to the clipboard") });
            }
        };

        const actions = computed(() =>
            wallet.value
                ? walletActionsFor(wallet.value.status, {
                      canWrite: canWrite.value,
                      hasPendingApproval: wallet.value.pendingApprovals.length > 0,
                  })
                : [],
        );

        const submit = async (reason: string) => {
            const action = pendingAction.value;
            const entry = wallet.value;
            if (!action || !entry) return;
            if (!actionChecklistComplete.value) {
                modalError.value = t("Complete all wallet action checklist items before submitting");
                return;
            }
            submitting.value = true;
            modalError.value = "";
            try {
                const outcome = await runGoverned(() =>
                    api.post(urlsMap.walletStatus(entry.id), {
                        status: action.targetStatus,
                        reason,
                        checklist: WALLET_ACTION_CHECKS.filter((check) => actionChecklist.value[check.key]).map((check) => check.key),
                    }),
                );
                notifyOutcome(outcome, "Wallet frozen");
                notice.value = outcome.kind === "approval" ? { approvalRequestId: outcome.approvalRequestId } : null;
                pendingAction.value = null;
                refreshAll();
            } catch (cause) {
                modalError.value = reportCommerceError(cause);
            } finally {
                submitting.value = false;
            }
        };

        const merchantName = (entry: WalletDetail) => entry.merchant.tradeName || entry.merchant.legalName;
        const moneyRestricted = (entry: WalletDetail) => isRestricted(entry.redactedFields, "liveBalance", entry.liveBalance);
        const statementRestricted = (entry: WalletDetail) => isRestricted(entry.redactedFields, "statementLines");

        const metrics = (entry: WalletDetail): MetricItem[] => {
            const restricted = moneyRestricted(entry);
            const since = postedSinceCheckpoint(entry.liveBalance, entry.checkpointBalance);
            const money = (key: string, label: string, amount: string | null, extra: Partial<MetricItem> = {}): MetricItem =>
                restricted || amount === null
                    ? { key, label, value: t("Restricted"), subLabel: t("Hidden for your role"), ...extra }
                    : { key, label, moneyAmount: amount, currency: entry.currency, ...extra };
            return [
                money("live", t("Live balance"), entry.liveBalance, { subLabel: t("Owed to the merchant") }),
                money("checkpoint", t("Checkpoint balance"), entry.checkpointBalance, {
                    subLabel: entry.glAccount.checkpointAt
                        ? `${t("Taken")} ${formatDateTime(entry.glAccount.checkpointAt)}`
                        : t("No checkpoint yet"),
                }),
                money("since", t("Posted since checkpoint"), since, { subLabel: t("Since the last checkpoint") }),
                {
                    key: "cashouts",
                    label: t("Pending cash-outs"),
                    value: String(entry.pendingCashoutCount),
                    badge: entry.pendingCashoutCount > 0 ? t("Pending") : t("Clear"),
                    badgeTone: entry.pendingCashoutCount > 0 ? "warning" : "success",
                },
            ];
        };

        const renderOverview = (entry: WalletDetail): VNodeChild => (
            <PgStack gap="lg">
                <div
                    style={{
                        display: "grid",
                        gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))",
                        gap: "var(--pg-space-section)",
                        alignItems: "start",
                    }}
                >
                    <SurfaceCard title={t("Wallet identity")}>
                        <DescriptionList
                            items={[
                                { label: t("Wallet ID"), value: <MonoRef value={entry.id} /> },
                                {
                                    label: t("Merchant"),
                                    value: (
                                        <PgButton
                                            size="small"
                                            variant="text"
                                            onClick={() => go("MerchantDetail", { id: entry.merchantId })}
                                        >
                                            {merchantName(entry)}
                                        </PgButton>
                                    ),
                                },
                                {
                                    label: t("Status"),
                                    value: <StatusBadge status={entry.status} toneOverride={toBadgeTone(entry.status)} />,
                                },
                                { label: t("Currency"), value: entry.currency },
                                {
                                    label: t("GL account"),
                                    value: (
                                        <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                            <MonoRef value={entry.glAccountId} truncate={18} />
                                            {canReadGl.value && (
                                                <PgButton
                                                    size="x-small"
                                                    variant="text"
                                                    prependIcon="mdi-open-in-new"
                                                    onClick={() => setTab("gl")}
                                                >
                                                    {t("Open GL account")}
                                                </PgButton>
                                            )}
                                        </span>
                                    ),
                                },
                                {
                                    label: t("Shard width"),
                                    value: entry.glAccount.shardCount === undefined ? "—" : String(entry.glAccount.shardCount),
                                },
                                { label: t("Created"), value: formatDateTime(entry.createdAt) },
                            ]}
                        />
                    </SurfaceCard>

                    <SurfaceCard title={t("Linked resources")}>
                        <DescriptionList
                            items={[
                                {
                                    label: t("Applications"),
                                    value: (
                                        <PgButton size="small" variant="text" onClick={() => setTab("applications")}>
                                            {entry.applicationCount} {t("applications")}
                                        </PgButton>
                                    ),
                                },
                                {
                                    label: t("Payment links"),
                                    value: (
                                        <PgButton size="small" variant="text" onClick={() => setTab("payment-links")}>
                                            {entry.paymentLinkCount} {t("payment links")}
                                        </PgButton>
                                    ),
                                },
                                {
                                    label: t("Pending cash-outs"),
                                    value: canReadCashouts.value ? (
                                        <PgButton size="small" variant="text" onClick={() => setTab("cashouts")}>
                                            {entry.pendingCashoutCount} {t("pending")}
                                        </PgButton>
                                    ) : (
                                        String(entry.pendingCashoutCount)
                                    ),
                                },
                                {
                                    label: t("Pending approvals"),
                                    value: entry.pendingApprovals.length > 0 ? String(entry.pendingApprovals.length) : t("None"),
                                },
                            ]}
                        />
                    </SurfaceCard>

                    {entry.integrity && (
                        <SurfaceCard title={t("Financial integrity")}>
                            {entry.integrity.status === "RESTRICTED" ? (
                                <RestrictedValue />
                            ) : (
                                <PgStack gap="sm">
                                    <DescriptionList
                                        items={[
                                            {
                                                label: t("Integrity status"),
                                                value: (
                                                    <StatusBadge
                                                        status={entry.integrity.status}
                                                        label={formatHumanStatus(entry.integrity.status)}
                                                        toneOverride={
                                                            entry.integrity.status === "VERIFIED"
                                                                ? "success"
                                                                : entry.integrity.status === "NEEDS_REVIEW"
                                                                    ? "danger"
                                                                    : "warning"
                                                        }
                                                    />
                                                ),
                                            },
                                            {
                                                label: t("GL lifecycle"),
                                                value: (
                                                    <StatusBadge
                                                        status={entry.integrity.lifecycleStatus ?? "ACTIVE"}
                                                        label={formatHumanStatus(entry.integrity.lifecycleStatus ?? "ACTIVE")}
                                                        toneOverride={entry.integrity.lifecycleStatus === "ARCHIVED" ? "warning" : "neutral"}
                                                        showDot={false}
                                                    />
                                                ),
                                            },
                                            {
                                                label: t("Open exceptions"),
                                                value: String(entry.integrity.openExceptions ?? 0),
                                            },
                                            {
                                                label: t("Last reconciled"),
                                                value: entry.integrity.lastReconciledAt
                                                    ? formatDateTime(entry.integrity.lastReconciledAt)
                                                    : t("Not yet audited"),
                                            },
                                        ]}
                                    />
                                    {(entry.integrity.openExceptions ?? 0) > 0 && (
                                        <PgAlert tone="warning" density="compact">
                                            {t("Open financial integrity findings reference this wallet or its GL account. Review them before relying on the balance.")}
                                        </PgAlert>
                                    )}
                                    {(entry.integrity.relatedCorrections?.length ?? 0) > 0 && (
                                        <DescriptionList
                                            items={entry.integrity.relatedCorrections!.map((c) => ({
                                                label: `${formatHumanStatus(c.type)} · ${formatHumanStatus(c.state)}`,
                                                value: (
                                                    <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                        <MoneyDisplay amount={c.amount} currency={entry.currency} decimals={4} size="sm" />
                                                        <PgButton size="x-small" variant="text" onClick={() => go("AdjustmentDetail", { id: c.id })}>
                                                            {t("Open")}
                                                        </PgButton>
                                                    </span>
                                                ),
                                            }))}
                                        />
                                    )}
                                    <div>
                                        <PgButton
                                            size="small"
                                            variant="tonal"
                                            prependIcon="mdi-shield-check-outline"
                                            onClick={() => go("FinancialIntegrity")}
                                        >
                                            {t("Open Financial Integrity")}
                                        </PgButton>
                                    </div>
                                </PgStack>
                            )}
                        </SurfaceCard>
                    )}
                </div>
                {entry.pendingApprovals.length > 0 && (
                    <PgSection title={t("Pending approvals")}>
                        <PendingApprovalsList approvals={entry.pendingApprovals} />
                    </PgSection>
                )}
            </PgStack>
        );

        const renderStatement = (entry: WalletDetail): VNodeChild =>
            statementRestricted(entry) ? (
                <SurfaceCard>
                    <EmptyState
                        icon="mdi-lock-outline"
                        title={t("Restricted")}
                        description={t("The ledger statement is hidden for your role.")}
                    />
                </SurfaceCard>
            ) : (
                <SurfaceCard
                    title={t("Statement")}
                    subtitle={t("Every posting to this wallet's ledger account, newest first. Totals cover the full filtered set.")}
                    noPadding
                >
                    <AccountLinesTable
                        ref={statement}
                        key={entry.id}
                        url={urlsMap.walletStatement(entry.id)}
                        currency={entry.currency}
                        accountType={entry.glAccount.accountType}
                        pageSize={25}
                        noElevation
                        onOpenEntry={(id: string) => go("JournalEntryDetail", { id })}
                    />
                </SurfaceCard>
            );

        const renderGl = (entry: WalletDetail): VNodeChild => {
            if (!canReadGl.value || isRestricted(entry.redactedFields, "shards")) {
                return (
                    <SurfaceCard>
                        <EmptyState
                            icon="mdi-lock-outline"
                            title={t("Restricted")}
                            description={t("GL account details and shard health are available to finance and ledger roles.")}
                        />
                    </SurfaceCard>
                );
            }
            return (
                <GlAccountPanel
                    accountId={entry.glAccountId}
                    showLines={false}
                    onChanged={() => refreshAll()}
                />
            );
        };

        const applicationHeaders = computed<TableHeader<WalletApplicationRow>[]>(() => [
            {
                key: "name",
                label: "Application",
                sortKey: "name",
                value: (row) => row.name,
                Value: ({ row }: { row: WalletApplicationRow }) => (
                    <span style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        <PgButton size="small" variant="text" onClick={() => go("ApplicationDetail", { id: row.id })}>
                            {row.name}
                        </PgButton>
                        <MonoRef value={row.id} truncate={14} />
                    </span>
                ),
            },
            {
                key: "status",
                label: "Status",
                sortKey: "status",
                value: (row) => row.status,
                Value: ({ row }: { row: WalletApplicationRow }) => (
                    <StatusBadge status={row.status} label={formatHumanStatus(row.status)} toneOverride={toBadgeTone(row.status)} />
                ),
            },
            {
                key: "expectedMonthlyVolume",
                label: "Expected monthly volume",
                sortKey: "expectedMonthlyVolume",
                money: true,
                value: (row) => row.expectedMonthlyVolume ?? "",
                Value: ({ row }: { row: WalletApplicationRow }) =>
                    row.expectedMonthlyVolume === null || isRestricted(row.redactedFields ?? [], "expectedMonthlyVolume", row.expectedMonthlyVolume) ? (
                        <RestrictedValue />
                    ) : (
                        <MoneyDisplay
                            amount={row.expectedMonthlyVolume}
                            currency={row.assignedWallet?.currency ?? current.currency}
                            size="sm"
                        />
                    ),
            },
            { key: "paymentLinkCount", label: "Payment links", value: (row) => String(row.paymentLinkCount ?? 0) },
            { key: "posTerminalCount", label: "POS terminals", value: (row) => String(row.posTerminalCount ?? 0) },
            {
                key: "createdAt",
                label: "Created",
                sortKey: "createdAt",
                value: (row) => row.createdAt,
                Value: ({ row }: { row: WalletApplicationRow }) => <span class="pg-tabular">{formatDateTime(row.createdAt)}</span>,
            },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }: { row: WalletApplicationRow }) => (
                    <TableRowActions
                        primaryAction={{
                            label: t("Inspect"),
                            icon: "mdi-application-outline",
                            onClick: () => go("ApplicationDetail", { id: row.id }),
                        }}
                        items={[]}
                    />
                ),
            },
        ]);

        const renderApplications = (entry: WalletDetail): VNodeChild => (
            <PgApiTable<WalletApplicationRow>
                key={`wallet-applications-${entry.id}`}
                title={t("Assigned applications")}
                endpoint={urlsMap.applicationsList}
                params={{ walletId: entry.id }}
                headers={applicationHeaders.value}
                filters={scoped(tableRegistry.Applications?.filters ?? [], ["merchantId"])}
                defaultSort={{ key: "createdAt", direction: "desc" }}
                defaultPageSize={25}
                apiDataExtractor={(payload: any) => (payload?.applications ?? []) as WalletApplicationRow[]}
                apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                rowKey={(row) => row.id}
                exportFilename={`wallet-applications-${entry.id.slice(0, 8)}`}
                emptyTitle={t("No application is assigned to this wallet")}
                emptyDescription={t("Applications that settle into this wallet will appear here.")}
                {...registerTableRefresh("applications")}
            />
        );

        const linkHeaders = computed<TableHeader<WalletLinkRow>[]>(() => [
            {
                key: "key",
                label: "Link",
                value: (row) => row.key,
                Value: ({ row }: { row: WalletLinkRow }) => (
                    <span style={{ display: "flex", flexDirection: "column", gap: "2px", alignItems: "flex-start" }}>
                        <PgButton size="small" variant="text" onClick={() => go("PaymentLinkDetail", { id: row.id })}>
                            {row.title || row.key}
                        </PgButton>
                        {row.title && (
                            <span dir="ltr" class="pg-mono" style={{ fontSize: "11px", color: "var(--pg-ink-muted)" }}>
                                {row.key}
                            </span>
                        )}
                    </span>
                ),
            },
            {
                key: "application",
                label: "Application",
                value: (row) => row.application.name,
                Value: ({ row }: { row: WalletLinkRow }) => (
                    <PgButton size="small" variant="text" onClick={() => go("ApplicationDetail", { id: row.application.id })}>
                        {row.application.name}
                    </PgButton>
                ),
            },
            {
                key: "amount",
                label: "Amount",
                sortKey: "amount",
                money: true,
                value: (row) => row.amount,
                Value: ({ row }: { row: WalletLinkRow }) => (
                    <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" />
                ),
            },
            {
                key: "uses",
                label: "Usage",
                value: (row) => `${row.confirmedCount}/${row.infiniteUse ? "∞" : row.useCount}`,
                Value: ({ row }: { row: WalletLinkRow }) => (
                    <span class="pg-tabular">
                        {row.confirmedCount} / {row.infiniteUse ? "∞" : row.useCount}
                    </span>
                ),
            },
            {
                key: "state",
                label: "State",
                sortKey: "state",
                value: (row) => row.state,
                Value: ({ row }: { row: WalletLinkRow }) => (
                    <StatusBadge status={row.state} label={formatHumanStatus(row.state)} toneOverride={toBadgeTone(row.state)} />
                ),
            },
            {
                key: "expiresAt",
                label: "Expires",
                sortKey: "expiresAt",
                value: (row) => row.expiresAt ?? "",
                Value: ({ row }: { row: WalletLinkRow }) =>
                    row.expiresAt ? formatDateTime(row.expiresAt) : <span style={{ color: "var(--pg-ink-muted)" }}>{t("No expiry")}</span>,
            },
            {
                key: "createdAt",
                label: "Created",
                sortKey: "createdAt",
                value: (row) => row.createdAt,
                Value: ({ row }: { row: WalletLinkRow }) => <span class="pg-tabular">{formatDateTime(row.createdAt)}</span>,
            },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }: { row: WalletLinkRow }) => (
                    <TableRowActions
                        primaryAction={{
                            label: t("Inspect"),
                            icon: "mdi-link-variant",
                            onClick: () => go("PaymentLinkDetail", { id: row.id }),
                        }}
                        items={[
                            {
                                key: "application",
                                label: t("Open application"),
                                icon: "mdi-application-outline",
                                onClick: () => go("ApplicationDetail", { id: row.application.id }),
                            },
                        ]}
                    />
                ),
            },
        ]);

        const renderLinks = (entry: WalletDetail): VNodeChild => (
            <PgApiTable<WalletLinkRow>
                key={`wallet-links-${entry.id}`}
                title={t("Payment links")}
                endpoint={urlsMap.paymentLinksList}
                params={{ walletId: entry.id }}
                headers={linkHeaders.value}
                filters={scoped(tableRegistry.ApplicationPaymentLinks?.filters ?? [], ["merchantId", "applicationId"])}
                defaultSort={{ key: "createdAt", direction: "desc" }}
                defaultPageSize={25}
                apiDataExtractor={(payload: any) => (payload?.paymentLinks ?? []) as WalletLinkRow[]}
                apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                rowKey={(row) => row.id}
                exportFilename={`wallet-links-${entry.id.slice(0, 8)}`}
                emptyTitle={t("No payment links for this wallet")}
                emptyDescription={t("Payment links settling into this wallet will appear here.")}
                {...registerTableRefresh("links")}
            />
        );

        const cashoutHeaders = computed<TableHeader<WalletCashoutRow>[]>(() => [
            {
                key: "id",
                label: "Cash-out",
                value: (row) => row.id,
                Value: ({ row }: { row: WalletCashoutRow }) => (
                    <PgButton size="small" variant="text" onClick={() => go("CashoutDetail", { id: row.id })}>
                        <span class="pg-mono">{row.id.slice(0, 8)}…</span>
                    </PgButton>
                ),
            },
            {
                key: "state",
                label: "State",
                sortKey: "state",
                value: (row) => row.state,
                Value: ({ row }: { row: WalletCashoutRow }) => (
                    <StatusBadge status={row.state} label={formatHumanStatus(row.state)} toneOverride={toBadgeTone(row.state)} />
                ),
            },
            {
                key: "amount",
                label: "Amount",
                sortKey: "amount",
                money: true,
                value: (row) => row.amount,
                Value: ({ row }: { row: WalletCashoutRow }) => (
                    <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" />
                ),
            },
            {
                key: "destination",
                label: "Destination",
                value: (row) => destinationText(row.destination),
            },
            {
                key: "adjustment",
                label: "Adjustment",
                value: (row) => row.adjustmentState ?? "",
                Value: ({ row }: { row: WalletCashoutRow }) =>
                    row.adjustmentId ? (
                        <PgButton size="small" variant="text" onClick={() => go("AdjustmentDetail", { id: row.adjustmentId! })}>
                            {row.adjustmentState ? formatHumanStatus(row.adjustmentState) : t("Open adjustment")}
                        </PgButton>
                    ) : (
                        <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                    ),
            },
            {
                key: "requestedAt",
                label: "Requested",
                sortKey: "requestedAt",
                value: (row) => row.requestedAt,
                Value: ({ row }: { row: WalletCashoutRow }) => <span class="pg-tabular">{formatDateTime(row.requestedAt)}</span>,
            },
            {
                key: "age",
                label: "Age",
                value: (row) => String(row.ageHours),
                Value: ({ row }: { row: WalletCashoutRow }) => <span class="pg-tabular">{formatAge(row.ageHours)}</span>,
            },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }: { row: WalletCashoutRow }) => (
                    <TableRowActions
                        primaryAction={{
                            label: t("Inspect"),
                            icon: "mdi-cash-fast",
                            onClick: () => go("CashoutDetail", { id: row.id }),
                        }}
                        items={[]}
                    />
                ),
            },
        ]);

        const renderCashouts = (entry: WalletDetail): VNodeChild => (
            <PgApiTable<WalletCashoutRow>
                key={`wallet-cashouts-${entry.id}`}
                title={t("Cash-outs")}
                endpoint={urlsMap.cashoutsList}
                params={{ walletId: entry.id }}
                headers={cashoutHeaders.value}
                filters={scoped(tableRegistry.CashOuts?.filters ?? [], ["merchantId", "walletId"])}
                defaultSort={{ key: "requestedAt", direction: "desc" }}
                defaultPageSize={25}
                apiDataExtractor={(payload: any) => (payload?.cashouts ?? []) as WalletCashoutRow[]}
                apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                rowKey={(row) => row.id}
                exportFilename={`wallet-cashouts-${entry.id.slice(0, 8)}`}
                emptyTitle={t("No cash-outs yet")}
                emptyDescription={t("Cash-out requests from this wallet will appear here.")}
                {...registerTableRefresh("cashouts")}
            />
        );

        const adjustmentHeaders = computed<TableHeader<WalletAdjustmentRow>[]>(() => [
            {
                key: "type",
                label: "Type",
                sortKey: "type",
                value: (row) => row.type,
                Value: ({ row }: { row: WalletAdjustmentRow }) => (
                    <span style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        <StatusBadge status={row.type} label={formatHumanStatus(row.type)} showDot={false} />
                        <PgButton size="x-small" variant="text" onClick={() => go("AdjustmentDetail", { id: row.id })}>
                            <span class="pg-mono">{row.id.slice(0, 8)}…</span>
                        </PgButton>
                    </span>
                ),
            },
            {
                key: "state",
                label: "State",
                sortKey: "state",
                value: (row) => row.state,
                Value: ({ row }: { row: WalletAdjustmentRow }) => (
                    <StatusBadge status={row.state} label={formatHumanStatus(row.state)} toneOverride={toBadgeTone(row.state)} />
                ),
            },
            {
                key: "amount",
                label: "Amount",
                sortKey: "amount",
                money: true,
                value: (row) => row.amount,
                Value: ({ row }: { row: WalletAdjustmentRow }) => (
                    <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" colorSign />
                ),
            },
            {
                key: "reason",
                label: "Reason",
                value: (row) => row.reason,
                Value: ({ row }: { row: WalletAdjustmentRow }) => (
                    <span
                        title={row.reason}
                        style={{ display: "inline-block", maxWidth: "320px", overflow: "hidden", textOverflow: "ellipsis", verticalAlign: "bottom" }}
                    >
                        {row.reason || "—"}
                    </span>
                ),
            },
            {
                key: "source",
                label: "Source",
                value: (row) => row.sourceAttemptReference ?? row.disputeReference ?? "",
                Value: ({ row }: { row: WalletAdjustmentRow }) =>
                    row.sourceAttemptId ? (
                        <PgButton size="small" variant="text" onClick={() => go("PaymentAttemptDetail", { id: row.sourceAttemptId! })}>
                            {row.sourceAttemptReference || `${row.sourceAttemptId.slice(0, 8)}…`}
                        </PgButton>
                    ) : row.disputeId ? (
                        <PgButton size="small" variant="text" onClick={() => go("DisputeDetail", { id: row.disputeId! })}>
                            {row.disputeReference || t("Dispute")}
                        </PgButton>
                    ) : (
                        <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                    ),
            },
            {
                key: "createdAt",
                label: "Created",
                sortKey: "createdAt",
                value: (row) => row.createdAt,
                Value: ({ row }: { row: WalletAdjustmentRow }) => <span class="pg-tabular">{formatDateTime(row.createdAt)}</span>,
            },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }: { row: WalletAdjustmentRow }) => (
                    <TableRowActions
                        primaryAction={{
                            label: t("Inspect"),
                            icon: "mdi-tune-variant",
                            onClick: () => go("AdjustmentDetail", { id: row.id }),
                        }}
                        items={[]}
                    />
                ),
            },
        ]);

        const renderAdjustments = (entry: WalletDetail): VNodeChild => (
            <PgApiTable<WalletAdjustmentRow>
                key={`wallet-adjustments-${entry.id}`}
                title={t("Adjustments")}
                endpoint={urlsMap.adjustmentsList}
                params={{ walletId: entry.id }}
                headers={adjustmentHeaders.value}
                filters={scoped(tableRegistry.Adjustments?.filters ?? [], ["merchantId"])}
                defaultSort={{ key: "createdAt", direction: "desc" }}
                defaultPageSize={25}
                apiDataExtractor={(payload: any) => (payload?.adjustments ?? []) as WalletAdjustmentRow[]}
                apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                rowKey={(row) => row.id}
                exportFilename={`wallet-adjustments-${entry.id.slice(0, 8)}`}
                emptyTitle={t("No adjustments for this wallet")}
                emptyDescription={t("Refunds, chargebacks and manual adjustments targeting this wallet will appear here.")}
                {...registerTableRefresh("adjustments")}
            />
        );

        const activityFilters: TableFilter[] = [
            {
                key: "action",
                label: "Action",
                type: "data-autocomplete",
                multiple: true,
                options: AUDIT_ACTIONS.map((value) => ({ title: value.replaceAll("_", " "), value })),
            },
            { key: "date", label: "When", type: "date", queryFrom: "from", queryTo: "to" },
        ];

        const activityHeaders = computed<TableHeader<WalletAuditEvent>[]>(() => [
            {
                key: "createdAt",
                label: "When",
                sortKey: "createdAt",
                value: (row) => row.createdAt,
                Value: ({ row }: { row: WalletAuditEvent }) => <span class="pg-tabular">{formatDateTime(row.createdAt)}</span>,
            },
            {
                key: "action",
                label: "Action",
                sortKey: "action",
                value: (row) => row.action,
                Value: ({ row }: { row: WalletAuditEvent }) => (
                    <StatusBadge
                        status={row.action}
                        label={formatHumanStatus(row.action)}
                        toneOverride={row.action === "WALLET_FROZEN" ? "danger" : "success"}
                    />
                ),
            },
            {
                key: "change",
                label: "Change",
                sortable: false,
                value: (row) => {
                    const change = statusChangeOf(row);
                    return change.from || change.to ? `${change.from ?? "—"} → ${change.to ?? "—"}` : "";
                },
                Value: ({ row }: { row: WalletAuditEvent }) => {
                    const change = statusChangeOf(row);
                    if (row.redacted && !change.from && !change.to) return <RestrictedValue />;
                    return (
                        <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                            <StatusBadge
                                status={change.from ?? "UNKNOWN"}
                                label={change.from ? formatHumanStatus(change.from) : "—"}
                                toneOverride={toBadgeTone(change.from ?? "")}
                                showDot={false}
                            />
                            <span aria-hidden="true">→</span>
                            <StatusBadge
                                status={change.to ?? "UNKNOWN"}
                                label={change.to ? formatHumanStatus(change.to) : "—"}
                                toneOverride={toBadgeTone(change.to ?? "")}
                                showDot={false}
                            />
                        </span>
                    );
                },
            },
            {
                key: "reason",
                label: "Reason",
                sortable: false,
                value: (row) => statusChangeOf(row).reason ?? "",
                Value: ({ row }: { row: WalletAuditEvent }) => {
                    const reason = statusChangeOf(row).reason;
                    if (reason) {
                        return (
                            <span
                                title={reason}
                                style={{ display: "inline-block", maxWidth: "360px", overflow: "hidden", textOverflow: "ellipsis", verticalAlign: "bottom" }}
                            >
                                {reason}
                            </span>
                        );
                    }
                    return row.redacted ? <RestrictedValue /> : <span style={{ color: "var(--pg-ink-faint)" }}>—</span>;
                },
            },
            {
                key: "actor",
                label: "By",
                sortable: false,
                value: (row) => row.actorEmail,
                Value: ({ row }: { row: WalletAuditEvent }) => (
                    <span style={{ display: "inline-flex", flexDirection: "column", lineHeight: 1.25 }}>
                        <span>{row.actorEmail}</span>
                        <span style={{ fontSize: "11px", color: "var(--pg-ink-muted)" }}>{formatHumanStatus(row.role)}</span>
                    </span>
                ),
            },
            {
                key: "approval",
                label: "Approval",
                sortable: false,
                value: (row) => row.approvalRequestId ?? "",
                Value: ({ row }: { row: WalletAuditEvent }) =>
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

        const renderActivity = (entry: WalletDetail): VNodeChild => (
            <PgApiTable<WalletAuditEvent>
                key={`wallet-activity-${entry.id}`}
                title={t("Status history")}
                endpoint={urlsMap.walletAuditEvents(entry.id)}
                headers={activityHeaders.value}
                filters={activityFilters}
                defaultSort={{ key: "createdAt", direction: "desc" }}
                defaultPageSize={25}
                searchable={false}
                xlsx={false}
                apiDataExtractor={(payload: any) => (payload?.auditEvents ?? []) as WalletAuditEvent[]}
                apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                rowKey={(row) => row.id}
                emptyTitle={t("No status changes recorded")}
                emptyDescription={t("Freeze and restore actions on this wallet will appear here.")}
                {...registerTableRefresh("activity")}
            />
        );

        const frozenBanner = (entry: WalletDetail) => {
            if (entry.status !== "FROZEN") return null;
            const waiting = entry.pendingApprovals.length > 0;
            return (
                <PgAlert tone="warning" density="comfortable" icon="mdi-snowflake">
                    {t("This wallet is frozen. Cash-outs cannot debit it until it is restored.")}{" "}
                    {waiting ? t("A request to restore it is waiting for approval.") : t("Restoring it needs an independent checker.")}
                </PgAlert>
            );
        };

        return (): VNodeChild => {
            const entry = wallet.value;
            const tabCounts: Partial<Record<WalletTabKey, number | undefined>> = {
                applications: entry?.applicationCount,
                "payment-links": entry?.paymentLinkCount,
            };
            return (
                <>
                    <PgPage>
                        <PgStack gap="lg">
                            <PageHeader
                                title={entry ? merchantName(entry) : t("Wallet")}
                                subtitle={entry ? `${t("Wallet")} · ${entry.currency}` : ""}
                                badge={entry ? entry.status : undefined}
                                badgeLabel={entry ? formatHumanStatus(entry.status) : undefined}
                                badgeTone={entry ? toBadgeTone(entry.status) : "neutral"}
                                breadcrumbs={[
                                    { label: t("Wallets"), to: { name: relatedRouteName(route, "Wallets") } },
                                    { label: t("Wallet") },
                                ]}
                                v-slots={{
                                    meta: () =>
                                        entry ? (
                                            <>
                                                <MonoRef value={entry.id} truncate={26} />
                                                <StatusBadge
                                                    status={isSandboxMirror.value ? "SANDBOX" : "LIVE"}
                                                    label={isSandboxMirror.value ? "SANDBOX" : "LIVE"}
                                                    toneOverride={isSandboxMirror.value ? "warning" : "info"}
                                                    showDot={false}
                                                />
                                                <PgButton
                                                    size="x-small"
                                                    variant="text"
                                                    prependIcon="mdi-storefront-outline"
                                                    onClick={() => go("MerchantDetail", { id: entry.merchantId })}
                                                >
                                                    {merchantName(entry)}
                                                </PgButton>
                                            </>
                                        ) : null,
                                }}
                            >
                                <PgButton
                                    variant="tonal"
                                    prependIcon="mdi-arrow-left"
                                    onClick={() => goBack(router, { name: relatedRouteName(route, "Wallets") })}
                                >
                                    {t("Wallets")}
                                </PgButton>
                                <PgButton variant="tonal" prependIcon="mdi-refresh" loading={refreshing.value} onClick={refreshAll}>
                                    {t("Refresh")}
                                </PgButton>
                                <PgButton
                                    variant="tonal"
                                    prependIcon="mdi-content-copy"
                                    disabled={!entry}
                                    onClick={() => void copyWalletSummary()}
                                >
                                    {t("Copy summary")}
                                </PgButton>
                                {actions.value.map((action) => (
                                    <PgButton
                                        key={action.key}
                                        variant="tonal"
                                        color={action.danger ? "error" : "primary"}
                                        prependIcon={action.icon}
                                        disabled={action.disabled}
                                        title={action.disabledReason ? t(action.disabledReason) : undefined}
                                        onClick={() => {
                                            modalError.value = "";
                                            actionChecklist.value = {};
                                            pendingAction.value = action;
                                        }}
                                    >
                                        {t(action.label)}
                                    </PgButton>
                                ))}
                            </PageHeader>

                            {error.value ? (
                                isSandboxMirror.value && errorStatus.value === 404 ? (
                                    <PgStack gap="md">
                                        <PgAlert tone="warning">
                                            {t("This wallet was not found in Sandbox. If this ID belongs to a Live wallet, open it on the Live plane.")}
                                        </PgAlert>
                                        <PgStack direction="row" gap="sm" wrap>
                                            <PgButton
                                                color="primary"
                                                prependIcon="mdi-open-in-new"
                                                onClick={() =>
                                                    void router.push({
                                                        name: "WalletDetail",
                                                        params: { id: walletId.value },
                                                        query: { live: "1" },
                                                    })
                                                }
                                            >
                                                {t("Open in Live")}
                                            </PgButton>
                                            <PgButton
                                                variant="tonal"
                                                prependIcon="mdi-arrow-left"
                                                onClick={() => void router.push({ name: "SandboxMirrorWallets" })}
                                            >
                                                {t("Back to Sandbox wallets")}
                                            </PgButton>
                                        </PgStack>
                                    </PgStack>
                                ) : (
                                    <StateView error={error.value} onRetry={() => void load(walletId.value)} />
                                )
                            ) : loading.value && !entry ? (
                                <StateView loading />
                            ) : entry ? (
                                <PgStack gap="lg">
                                    {notice.value && (
                                        <ApprovalSubmittedNotice
                                            approvalRequestId={notice.value.approvalRequestId}
                                            onDismiss={() => (notice.value = null)}
                                        />
                                    )}
                                    {frozenBanner(current)}
                                    <MetricStrip items={metrics(current)} />
                                    <SegmentedTabs
                                        modelValue={activeTab.value}
                                        ariaLabel={t("Wallet sections")}
                                        tabs={allowedTabs.value.map((value) => ({
                                            value,
                                            label: {
                                                overview: t("Overview"),
                                                statement: t("Statement"),
                                                gl: t("GL account"),
                                                applications: t("Applications"),
                                                "payment-links": t("Payment links"),
                                                cashouts: t("Cash-Outs"),
                                                adjustments: t("Adjustments"),
                                                activity: t("Status history"),
                                            }[value],
                                            count: tabCounts[value],
                                        }))}
                                        onUpdate:modelValue={setTab}
                                    />
                                    {activeTab.value === "overview" && renderOverview(entry)}
                                    {activeTab.value === "statement" && renderStatement(entry)}
                                    {activeTab.value === "gl" && renderGl(entry)}
                                    {activeTab.value === "applications" && renderApplications(entry)}
                                    {activeTab.value === "payment-links" && renderLinks(entry)}
                                    {activeTab.value === "cashouts" && renderCashouts(entry)}
                                    {activeTab.value === "adjustments" && renderAdjustments(entry)}
                                    {activeTab.value === "activity" && renderActivity(entry)}
                                </PgStack>
                            ) : null}
                        </PgStack>
                    </PgPage>

                    <ReasonModal
                        modelValue={pendingAction.value !== null}
                        onUpdate:modelValue={(value: boolean) => {
                            if (!value) pendingAction.value = null;
                        }}
                        title={pendingAction.value ? t(pendingAction.value.label) : ""}
                        description={
                            pendingAction.value?.mode === "approval"
                                ? t("Restoring a frozen wallet needs an independent checker.")
                                : t("A frozen wallet cannot be debited by cash-outs until it is restored.")
                        }
                        mode={pendingAction.value?.mode ?? "immediate"}
                        danger={pendingAction.value?.danger ?? false}
                        submitLabel={pendingAction.value ? t(pendingAction.value.label) : ""}
                        loading={submitting.value}
                        errorMessage={modalError.value}
                        onSubmit={(reason: string) => void submit(reason)}
                    >
                        <FormChecklist
                            checks={[...WALLET_ACTION_CHECKS]}
                            modelValue={actionChecklist.value}
                            onUpdate:modelValue={(value: Record<string, boolean>) => (actionChecklist.value = value)}
                            show={showChecklists}
                            title={t("Wallet action checklist")}
                            complete={actionChecklistComplete.value}
                            incompleteMessage={t("Complete all wallet action checklist items before submitting")}
                        />
                    </ReasonModal>
                </>
            );
        };
    },
});

export default WalletDetailPage;
