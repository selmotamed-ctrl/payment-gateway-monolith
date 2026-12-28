import { PgTableFooter } from "@pg/ui";
import { shardPage, SHARDS_PER_PAGE } from "@/components/ledger/shardPage";
import { dc } from "@/utils/dc";
import { computed, reactive, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import {PgAlert, PgButton, PgStack} from "@pg/ui";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {StateView} from "@pg/ui";
import {SegmentedTabs} from "@pg/ui";
import {DescriptionList} from "@pg/ui";
import {MetricStrip, type MetricItem} from "@pg/ui";
import {MonoRef} from "@pg/ui";
import {MoneyDisplay} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import {EmptyState} from "@pg/ui";
import {SurfaceCard} from "@pg/ui";
import type { TableHeader } from "@pg/ui";
import type { TableFilter } from "@pg/ui";
import { AccountLinesTable } from "@/components/ledger/AccountLinesTable";
import { GlAccountDrawer } from "@/components/ledger/GlAccountDrawer";
import { flipToNatural } from "@/components/ledger/journalModel";
import { api } from "@/state/api";
import { hasOneOfAuthorities } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiError, extractApiErrorMessage } from "@/utils/errors/extractor";
import { isRestricted } from "@/pages/merchants/commerceGovernance";
import { notifyOutcome, reportCommerceError, runGoverned } from "@/pages/merchants/governedRequest";
import MerchantResourceTable from "@/pages/merchants/components/MerchantResourceTable";
import ReasonModal from "@/pages/merchants/components/ReasonModal";
import {FormChecklist} from "@pg/ui";
import { showSnackBar } from "@/utils/snackBar";
import { areChecklistsVisible } from "@/constants/env";
import {
    ApprovalSubmittedNotice,
    MiniTable,
    PendingApprovalsList,
    RestrictedValue,
    formatDateTime,
    toBadgeTone,
} from "@/pages/merchants/components/commerceBits";
import { walletActionsFor, type WalletAction } from "./walletActions";
import { WALLET_TABS, parseWalletTab, postedSinceCheckpoint, shardIntegrity, shardTotalNatural, statusChangeOf, type WalletTab } from "./walletModel";
import type { WalletAuditEvent, WalletDetail } from "./types";

const WALLET_ACTION_CHECKS = [
    { key: "WALLET_SCOPE_VERIFIED", label: "Wallet and merchant scope verified" },
    { key: "BALANCE_AND_CASHOUT_REVIEWED", label: "Balance and pending cash-outs reviewed" },
    { key: "REASON_CONFIRMED", label: "Reason confirmed" },
    { key: "AUTHORITY_CONFIRMED", label: "Authority to change containment confirmed" },
] as const;

const AUDIT_ACTIONS = ["WALLET_FROZEN", "WALLET_UNFROZEN"];

const SECTION_TITLE = { margin: 0, fontSize: "13px", fontWeight: 600 } as const;

/**
 * Wallet details: balance, the paginated statement, shards, assigned applications, cash-outs and
 * the status history of one wallet. Freezing is immediate (reason, audited); unfreezing is
 * submitted for four-eyes approval (HTTP 202). Tab and statement paging survive a refresh.
 */
const WalletDetailPage = dc(() => {
    const { t } = useLocale();
    const route = useRoute();
    const router = useRouter();

    const walletId = computed(() => String(route.params.id ?? ""));
    const wallet = ref<WalletDetail | null>(null);
    /**
     * Stable reactive view of the loaded wallet. JSX/prop expressions read
     * these fields directly, so the page updates fine-grained without a
     * DynamicFragment remount (which would lose the provider context).
     */
    const current = reactive<Partial<WalletDetail>>({}) as WalletDetail;
    watch(
        wallet,
        (value) => {
            if (value) {
                Object.assign(current, value);
            } else {
                for (const key of Object.keys(current)) delete (current as any)[key];
            }
        },
        { immediate: true, deep: true },
    );
    const loading = ref(true);
    const error = ref<string | null>(null);
    const errorStatus = ref<number | null>(null);
    const isSandboxMirror = computed(() => route.meta.sandboxMirror === true);
    const notice = ref<{ approvalRequestId: string | null } | null>(null);
    const pendingAction = ref<WalletAction | null>(null);
    const showChecklists = areChecklistsVisible();
    const actionChecklist = ref<Record<string, boolean>>({});
    const actionChecklistComplete = computed(() => !showChecklists || WALLET_ACTION_CHECKS.every((check) => actionChecklist.value[check.key] === true));
    const submitting = ref(false);
    const modalError = ref("");
    const shardNumber = ref(1);
    const statement = ref<{ refresh: () => void } | null>(null);
    let sequence = 0;

    const canWrite = computed(() => hasOneOfAuthorities(["merchant:write"]));
    const tab = computed<WalletTab>(() => parseWalletTab(route.query.tab));
    const setTab = (value: string) => {
        const { tab: _previous, ...rest } = route.query;
        void router.replace({ query: value === "overview" ? rest : { ...rest, tab: value } });
    };

    const load = async (id: string, silent = false) => {
        const current = ++sequence;
        if (!silent) loading.value = true;
        error.value = null;
        errorStatus.value = null;
        try {
            const response = await api.get(urlsMap.walletDetail(id));
            if (current !== sequence) return;
            const payload = response.data?.data ?? response.data ?? {};
            wallet.value = (payload.wallet ?? payload) as WalletDetail;
        } catch (cause) {
            if (current !== sequence) return;
            errorStatus.value = extractApiError(cause)?.status ?? (cause as { response?: { status?: number } })?.response?.status ?? null;
            error.value = extractApiErrorMessage(cause);
            wallet.value = null;
        } finally {
            if (current === sequence) loading.value = false;
        }
    };

    watch(
        [walletId, isSandboxMirror],
        ([id]) => {
            shardNumber.value = 1;
            notice.value = null;
            pendingAction.value = null;
            wallet.value = null;
            error.value = null;
            errorStatus.value = null;
            if (id) void load(id);
        },
        { immediate: true },
    );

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

    const refreshAll = () => {
        void load(walletId.value, true);
        statement.value?.refresh();
    };

    const actions = computed(() =>
        wallet.value
            ? walletActionsFor(wallet.value.status, { canWrite: canWrite.value, hasPendingApproval: wallet.value.pendingApprovals.length > 0 })
            : [],
    );

    const submit = async (reason: string) => {
        const action = pendingAction.value;
        const current = wallet.value;
        if (!action || !current) return;
        if (!actionChecklistComplete.value) {
            modalError.value = t("Complete all wallet action checklist items before submitting");
            return;
        }
        submitting.value = true;
        modalError.value = "";
        try {
            const outcome = await runGoverned(() => api.post(urlsMap.walletStatus(current.id), {
                status: action.targetStatus,
                reason,
                checklist: WALLET_ACTION_CHECKS.filter((check) => actionChecklist.value[check.key]).map((check) => check.key),
            }));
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

    const merchantName = (current: WalletDetail) => current.merchant.tradeName || current.merchant.legalName;
    const moneyRestricted = (current: WalletDetail) => isRestricted(current.redactedFields, "liveBalance", current.liveBalance);
    const statementRestricted = (current: WalletDetail) => isRestricted(current.redactedFields, "statementLines");

    const metrics = (current: WalletDetail): MetricItem[] => {
        const restricted = moneyRestricted(current);
        const since = postedSinceCheckpoint(current.liveBalance, current.checkpointBalance);
        const money = (key: string, label: string, amount: string | null, extra: Partial<MetricItem> = {}): MetricItem =>
            restricted || amount === null
                ? { key, label, value: t("Restricted"), subLabel: t("Hidden for your role"), ...extra }
                : { key, label, moneyAmount: amount, currency: current.currency, ...extra };
        return [
            money("live", t("Live balance"), current.liveBalance, { subLabel: t("Owed to the merchant") }),
            money("checkpoint", t("Checkpoint balance"), current.checkpointBalance, {
                subLabel: current.glAccount.checkpointAt ? `${t("Taken")} ${formatDateTime(current.glAccount.checkpointAt)}` : t("No checkpoint yet"),
            }),
            money("since", t("Posted since checkpoint"), since),
            {
                key: "cashouts",
                label: t("Pending cash-outs"),
                value: String(current.pendingCashoutCount),
                badge: current.pendingCashoutCount > 0 ? t("Pending") : t("Clear"),
                badgeTone: current.pendingCashoutCount > 0 ? "warning" : "success",
            },
        ];
    };

    const th = (label: string, align: "start" | "end" = "start") => <th style={{ textAlign: align }}>{label}</th>;

    const renderShards = (current: WalletDetail) => {
        if (isRestricted(current.redactedFields, "shards")) return <RestrictedValue />;
        const integrity = shardIntegrity(current.glAccount.accountType, current.shards, current.liveBalance);
        const natural = (stored: string) => flipToNatural(current.glAccount.accountType, stored);
        const total = shardTotalNatural(current.glAccount.accountType, current.shards);
        return (
            <SurfaceCard
                title={t("Shards")}
                subtitle={t("A busy account is split into parts so many payments can post at once; the parts add up to the live balance.")}
                noPadding
            >
                {current.shards.length === 0 ? (
                    <EmptyState title={t("No shards recorded")} description={t("This wallet has no shard rows; its balance derives from the journal since the last checkpoint.")} />
                ) : (
                    <>
                        {integrity && (
                            <div style={{ padding: "10px 20px", borderBottom: "1px solid var(--pg-border-subtle)" }}>
                                {integrity.matches ? (
                                    <StatusBadge status="SUCCESS" label={t("Shards agree with the live balance")} toneOverride="success" />
                                ) : (
                                    <StatusBadge status="DRIFT" label={`${t("Shards differ from the live balance")} · ${t("Drift")}: ${integrity.drift}`} toneOverride="danger" />
                                )}
                            </div>
                        )}
                        <div class="pg-unified-table" style={{ overflowX: "auto" }}>
                            <table style={{ width: "100%", borderCollapse: "collapse" }} aria-label={t("Shard distribution")}>
                                <thead>
                                    <tr>
                                        {th(t("Shard"))}
                                        {th(t("Balance"), "end")}
                                        {th(t("Updated"))}
                                    </tr>
                                </thead>
                                <tbody>
                                    {shardPage(current.shards, shardNumber.value).rows.map((shard) => (
                                        <tr key={String(shard.shardId)}>
                                            <td class="pg-tabular">#{String(shard.shardId)}</td>
                                            <td style={{ textAlign: "end" }}>
                                                <MoneyDisplay amount={natural(shard.currentBalance)} currency={current.currency} size="sm" showCurrency={false} />
                                            </td>
                                            <td>{formatDateTime(shard.updatedAt)}</td>
                                        </tr>
                                    ))}
                                </tbody>
                                <tfoot>
                                    <tr>
                                        <td>{t("All shards")}</td>
                                        <td style={{ textAlign: "end" }}>
                                            <MoneyDisplay amount={total} currency={current.currency} size="sm" showCurrency={false} />
                                        </td>
                                        <td />
                                    </tr>
                                </tfoot>
                            </table>
                        </div>
                        <PgTableFooter total={current.shards.length} pageSize={SHARDS_PER_PAGE} page={shardPage(current.shards, shardNumber.value).page} numberOfItemsPerPageChoices={false} goToPage={(page: number) => (shardNumber.value = page)} />
                    </>
                )}
            </SurfaceCard>
        );
    };

    const renderOverview = (current: WalletDetail) => (
        <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(min(340px, 100%), 1fr))", gap: "18px", alignItems: "start" }}>
            <SurfaceCard title={t("Wallet")} noPadding>
                <div style={{ padding: "4px 20px 16px" }}>
                    <DescriptionList
                        items={[
                            { label: t("Wallet ID"), value: <MonoRef value={current.id} /> },
                            {
                                label: t("Merchant"),
                                value: (
                                    <PgButton
                                        size="small"
                                        variant="text"
                                        style={{ paddingInline: "4px", textTransform: "none" }}
                                        onClick={() => void router.push({ name: "MerchantDetail", params: { id: current.merchantId } })}
                                    >
                                        {merchantName(current)}
                                    </PgButton>
                                ),
                            },
                            { label: t("Currency"), value: current.currency },
                            { label: t("Status"), value: <StatusBadge status={current.status} toneOverride={toBadgeTone(current.status)} /> },
                            {
                                label: t("GL account"),
                                value: (
                                    <span style={{ display: "inline-flex", alignItems: "center", gap: "4px" }}>
                                        <MonoRef value={current.glAccountId} truncate={18} />
                                        <PgButton size="x-small" variant="text" icon="mdi-open-in-new" aria-label={t("Inspect GL account")} onClick={() => setTab("gl")} />
                                    </span>
                                ),
                            },
                            { label: t("Shard width"), value: current.glAccount.shardCount === undefined ? "—" : String(current.glAccount.shardCount) },
                            { label: t("Applications"), value: String(current.applicationCount) },
                            { label: t("Payment links"), value: <PgButton variant="text" size="small" onClick={() => void router.push({ name: "PaymentLinks", query: { walletId: current.id } })}>{current.paymentLinkCount}</PgButton> },
                            { label: t("Created"), value: formatDateTime(current.createdAt) },
                        ]}
                    />
                </div>
            </SurfaceCard>
        </div>
    );

    const renderStatement = (current: WalletDetail) =>
        statementRestricted(current) ? (
            <SurfaceCard>
                <EmptyState icon="mdi-lock-outline" title={t("Restricted")} description={t("The ledger statement is hidden for your role.")} />
            </SurfaceCard>
        ) : (
            <SurfaceCard title={t("Statement")} subtitle={t("Every posting to this wallet's ledger account, newest first.")} noPadding>
                <AccountLinesTable
                    ref={statement}
                    key={current.id}
                    url={urlsMap.walletStatement(current.id)}
                    currency={current.currency}
                    accountType={current.glAccount.accountType}
                    pageSize={25}
                    noElevation
                    onOpenEntry={(id: string) => void router.push({ name: "JournalEntryDetail", params: { id } })}
                />
            </SurfaceCard>
        );

    const renderApplications = (current: WalletDetail) => (
            <SurfaceCard bodyPadding="16px">
            <section style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                <h3 style={SECTION_TITLE}>{t("Assigned applications")}</h3>
                <MiniTable
                    ariaLabel={t("Assigned applications")}
                    emptyLabel={t("No application is assigned to this wallet")}
                    rows={current.applications}
                    rowKey={(row: WalletDetail["applications"][number]) => row.id}
                    columns={[
                        {
                            key: "name",
                            label: t("Application"),
                            render: (row: WalletDetail["applications"][number]) => (
                                <PgButton size="small" variant="text" style={{ textTransform: "none", paddingInline: "4px" }} onClick={() => void router.push({ name: "ApplicationDetail", params: { id: row.id } })}>
                                    {row.name}
                                </PgButton>
                            ),
                        },
                        { key: "status", label: t("Status"), render: (row: WalletDetail["applications"][number]) => <StatusBadge status={row.status} toneOverride={toBadgeTone(row.status)} /> },
                    ]}
                />
            </section>
            </SurfaceCard>
    );

    const renderCashouts = (current: WalletDetail) => (
            <SurfaceCard bodyPadding="16px">
            <section style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: "8px" }}>
                    <h3 style={SECTION_TITLE}>{t("Recent cash-outs")}</h3>
                    <PgButton size="small" variant="text" prependIcon="mdi-open-in-new" onClick={() => void router.push({ name: "CashOuts", query: { walletId: current.id } })}>{t("Open cash-outs")}</PgButton>
                </div>
                {isRestricted(current.redactedFields, "cashouts") ? (
                    <RestrictedValue />
                ) : (
                    <MiniTable
                        ariaLabel={t("Recent cash-outs")}
                        emptyLabel={t("No cash-outs yet")}
                        rows={current.cashouts}
                        rowKey={(row: WalletDetail["cashouts"][number]) => row.id}
                        columns={[
                            { key: "id", label: t("Cash-out"), render: (row: WalletDetail["cashouts"][number]) => <MonoRef value={row.id} truncate={10} /> },
                            { key: "state", label: t("State"), render: (row: WalletDetail["cashouts"][number]) => <StatusBadge status={row.state} toneOverride={toBadgeTone(row.state)} /> },
                            { key: "amount", label: t("Amount"), align: "end", render: (row: WalletDetail["cashouts"][number]) => <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" /> },
                            { key: "createdAt", label: t("Created"), render: (row: WalletDetail["cashouts"][number]) => formatDateTime(row.createdAt) },
                        ]}
                    />
                )}
            </section>
            </SurfaceCard>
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

    const activityHeaders = (): TableHeader<WalletAuditEvent>[] => [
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
            Value: ({ row }: { row: WalletAuditEvent }) => <StatusBadge status={row.action} label={row.action.replaceAll("_", " ")} toneOverride={row.action === "WALLET_FROZEN" ? "danger" : "success"} />,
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
                    <span style={{ display: "inline-flex", alignItems: "center", gap: "6px" }}>
                        <StatusBadge status={change.from ?? "UNKNOWN"} label={change.from ?? "—"} toneOverride={toBadgeTone(change.from ?? "")} showDot={false} />
                        <span aria-hidden="true">→</span>
                        <StatusBadge status={change.to ?? "UNKNOWN"} label={change.to ?? "—"} toneOverride={toBadgeTone(change.to ?? "")} showDot={false} />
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
                        <span title={reason} style={{ display: "inline-block", maxWidth: "360px", overflow: "hidden", textOverflow: "ellipsis", verticalAlign: "bottom" }}>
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
                    <span style={{ fontSize: "11px", color: "var(--pg-ink-muted)" }}>{row.role.replaceAll("_", " ")}</span>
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
                    <PgButton size="x-small" variant="text" style={{ textTransform: "none" }} onClick={() => void router.push({ name: "Approvals", query: { open: row.approvalRequestId! } })}>
                        {t("Open in Approvals")}
                    </PgButton>
                ) : (
                    <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                ),
        },
    ];

    const renderActivity = (current: WalletDetail) => (
        <MerchantResourceTable<WalletAuditEvent>
            key={current.id}
            title="Status history"
            url={urlsMap.walletAuditEvents(current.id)}
            listKey="auditEvents"
            headers={activityHeaders()}
            filters={activityFilters}
            pageSize={10}
        />
    );

    const frozenBanner = (current: WalletDetail) => {
        if (current.status !== "FROZEN") return null;
        const waiting = current.pendingApprovals.length > 0;
        return (
            <PgAlert tone="warning" density="comfortable" icon="mdi-snowflake">
                {t("This wallet is frozen. Cash-outs cannot debit it until it is restored.")}{" "}
                {waiting ? t("A request to restore it is waiting for approval.") : t("Restoring it needs an independent checker.")}
            </PgAlert>
        );
    };

    return () => (
            <ScreenContainer>
                <PgStack gap="lg">
                    <PageHeader title={wallet.value ? merchantName(wallet.value) : t("Wallet")} subtitle={wallet.value ? `${t("Wallet")} · ${wallet.value.currency}` : ""} badge={wallet.value ? wallet.value.status.replaceAll("_", " ") : ""} badgeTone={wallet.value ? toBadgeTone(wallet.value.status) : "neutral"}>
                            <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap" }}>
                                {actions.value.map((action) => (
                                    <PgButton
                                        key={action.key}
                                        variant="tonal"
                                        color={action.danger ? "error" : "primary"}
                                        prependIcon={action.icon}
                                        disabled={action.disabled}
                                        {...{ title: action.disabledReason ? t(action.disabledReason) : undefined }}
                                        onClick={() => {
                                            modalError.value = "";
                                            actionChecklist.value = {};
                                            pendingAction.value = action;
                                        }}
                                    >
                                        {t(action.label)}
                                    </PgButton>
                                ))}
                                <PgButton variant="text" prependIcon="mdi-arrow-left" onClick={() => void router.push({ name: "Wallets" })}>{t("Back to wallets")}</PgButton>
                                <PgButton variant="tonal" prependIcon="mdi-refresh" loading={loading.value} onClick={refreshAll}>{t("Refresh")}</PgButton>
                                <PgButton variant="tonal" prependIcon="mdi-content-copy" disabled={!wallet.value} onClick={() => void copyWalletSummary()}>{t("Copy summary")}</PgButton>
                            </ThemedView>
                    </PageHeader>

                    {error.value ? (
                        isSandboxMirror.value && errorStatus.value === 404 ? (
                            <PgStack gap="md">
                                <PgAlert tone="warning">
                                    {t("This wallet was not found in Sandbox. If this ID belongs to a Live wallet, open it on the Live plane.")}
                                </PgAlert>
                                <div class="d-flex flex-wrap ga-2">
                                    <PgButton
                                        color="primary"
                                        prependIcon="mdi-open-in-new"
                                        onClick={() => void router.push({ name: "WalletDetail", params: { id: walletId.value }, query: { live: "1" } })}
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
                                </div>
                            </PgStack>
                        ) : (
                            <StateView error={error.value} onRetry={() => void load(walletId.value)} />
                        )
                    ) : loading.value && !wallet.value ? (
                        <StateView loading />
                    ) : wallet.value ? (
                        <>
                            {notice.value && <ApprovalSubmittedNotice approvalRequestId={notice.value.approvalRequestId} onDismiss={() => (notice.value = null)} />}
                            {frozenBanner(current)}
                            {current.pendingApprovals.length > 0 && (
                                <section style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                                    <h3 style={SECTION_TITLE}>{t("Pending approvals")}</h3>
                                    <PendingApprovalsList approvals={current.pendingApprovals} />
                                </section>
                            )}
                            <MetricStrip items={metrics(current)} />
                            <SegmentedTabs
                                modelValue={tab.value}
                                ariaLabel={t("Wallet sections")}
                                tabs={WALLET_TABS.map((value) => ({
                                    value,
                                    label: {
                                        overview: t("Overview"),
                                        statement: t("Statement"),
                                        gl: t("GL account"),
                                        applications: t("Applications"),
                                        cashouts: t("Cash-Outs"),
                                        activity: t("Status history"),
                                    }[value],
                                }))}
                                onUpdate:modelValue={setTab}
                            />
                            {tab.value === "overview" && renderOverview(current)}
                            {tab.value === "statement" && renderStatement(current)}
                            {tab.value === "gl" && (hasOneOfAuthorities(["profit.read", "liquidity.read", "finance:read"]) && !isRestricted(current.redactedFields, "shards")
                                ? <GlAccountDrawer embedded accountId={current.glAccountId} onChanged={refreshAll} />
                                : renderShards(current))}
                            {tab.value === "applications" && renderApplications(current)}
                            {tab.value === "cashouts" && renderCashouts(current)}
                            {tab.value === "activity" && renderActivity(current)}
                        </>
                    ) : null}
                </PgStack>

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

            </ScreenContainer>
        );
    },
);

export default WalletDetailPage;
