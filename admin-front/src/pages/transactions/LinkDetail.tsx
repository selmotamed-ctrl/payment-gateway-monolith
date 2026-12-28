import { computed, ref, watch, type VNodeChild } from "vue";
import { useRoute, useRouter } from "vue-router";
import {
    DescriptionList,
    FormChecklist,
    MetricStrip,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgApiTable,
    PgButton,
    PgMenu,
    PgPage,
    PgProviderBadge,
    PgStack,
    StateView,
    StatusBadge,
    SurfaceCard,
    TableRowActions,
    formatHumanStatus,
    JsonValueList,
    type MetricItem,
    type TableHeader,
} from "@pg/ui";
import { defineComponent } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import { api } from "@/state/api";
import { hasOneOfAuthorities } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { areChecklistsVisible } from "@/constants/env";
import { goBack, relatedRouteName } from "@/utils/navigation";
import { paymentLinkActionsFor, type EntityAction } from "@/pages/applications/applicationActions";
import { reportCommerceError, runGoverned } from "@/pages/merchants/governedRequest";
import ReasonModal from "@/pages/merchants/components/ReasonModal";
import { PillList, RestrictedValue, formatDateTime, toBadgeTone } from "@/pages/merchants/components/commerceBits";
import { transactionFilters } from "@/tables/registry/ledgerOps";
import type { TransactionRow } from "./types";

export type PaymentLinkDetailRow = {
    id: string;
    key: string;
    title: string | null;
    description: string | null;
    applicationId: string;
    application: { id: string; name: string; status?: string | null };
    merchant: { id: string; legalName: string; tradeName: string };
    walletId: string;
    wallet?: { id: string; currency: string | null; status: string | null } | null;
    amount: string;
    currency: string;
    feeBearer: string;
    infiniteUse: boolean;
    useCount: number;
    confirmedCount: number;
    activeLockedCount: number;
    state: string;
    redirectUrl: string | null;
    env?: string | null;
    railWhitelist?: string[] | null;
    splitRatio?: unknown;
    expiresAt: string | null;
    createdAt: string;
    updatedAt?: string | null;
};

const CANCEL_CHECKS = [
    { key: "ENTITY_SCOPE_VERIFIED", label: "Payment link scope verified" },
    { key: "ACCESS_IMPACT_REVIEWED", label: "Payer and in-flight payment impact reviewed" },
    { key: "REASON_CONFIRMED", label: "Reason confirmed" },
    { key: "AUTHORITY_CONFIRMED", label: "Authority to cancel confirmed" },
] as const;

const remainingUses = (row: PaymentLinkDetailRow): number | null => {
    if (row.infiniteUse) return null;
    return Math.max(0, row.useCount - row.confirmedCount - row.activeLockedCount);
};

/** Payment link investigation page: identity, settlement/usage configuration and server-backed attempts. */
export default defineComponent({
    name: "PaymentLinkDetailPage",
    rerender: true,
    setup() {
        const { t } = useLocale();
        const route = useRoute();
        const router = useRouter();
        const linkId = computed(() => String(route.params.id ?? ""));
        const isSandboxMirror = computed(() => route.meta.sandboxMirror === true);
        const link = ref<PaymentLinkDetailRow | null>(null);
        const loading = ref(false);
        const refreshing = ref(false);
        const error = ref("");
        const notFound = ref(false);
        const cancelOpen = ref(false);
        const cancelChecklist = ref<Record<string, boolean>>({});
        const cancelSubmitting = ref(false);
        const cancelError = ref("");
        const showChecklists = areChecklistsVisible();
        const tableRefresh = ref<(() => void) | null>(null);
        let sequence = 0;

        const canWrite = computed(() => hasOneOfAuthorities(["merchant:write"]));
        const actions = computed(() =>
            link.value ? paymentLinkActionsFor(link.value.state, canWrite.value) : [],
        );
        const cancelChecklistComplete = computed(
            () => !showChecklists || CANCEL_CHECKS.every((check) => cancelChecklist.value[check.key] === true),
        );

        const load = async (id: string, silent = false) => {
            const mine = ++sequence;
            if (!silent) loading.value = true;
            else refreshing.value = true;
            error.value = "";
            notFound.value = false;
            try {
                const response = await api.get(urlsMap.paymentLinkDetail(id));
                if (mine !== sequence) return;
                const payload = response.data?.data ?? response.data ?? {};
                const candidate = (payload.paymentLink ?? payload) as Partial<PaymentLinkDetailRow> | null;
                if (!candidate || typeof candidate.id !== "string" || !candidate.id) {
                    notFound.value = true;
                    error.value = t("Payment link not found");
                    link.value = null;
                    return;
                }
                link.value = candidate as PaymentLinkDetailRow;
            } catch (cause) {
                if (mine !== sequence) return;
                const status = (cause as { response?: { status?: number } })?.response?.status;
                notFound.value = status === 404;
                error.value = status === 404 ? t("Payment link not found") : extractApiErrorMessage(cause);
                link.value = null;
            } finally {
                if (mine === sequence) {
                    loading.value = false;
                    refreshing.value = false;
                }
            }
        };

        watch(
            [linkId, isSandboxMirror],
            ([id], previous) => {
                const previousId = previous?.[0] ? String(previous[0]) : "";
                cancelOpen.value = false;
                cancelError.value = "";
                cancelChecklist.value = {};
                if (id) {
                    link.value = null;
                    error.value = "";
                    notFound.value = false;
                    if (previousId && previousId !== id) void router.replace({ query: {} });
                    void load(id);
                } else {
                    sequence += 1;
                    link.value = null;
                    error.value = "";
                    loading.value = false;
                }
            },
            { immediate: true },
        );

        const refreshAll = () => {
            if (!linkId.value) return;
            void load(linkId.value, true);
            tableRefresh.value?.();
        };

        const go = (name: string, params?: Record<string, string>) =>
            void router.push({ name: relatedRouteName(route, name), params });

        const openAction = (action: EntityAction) => {
            if (action.key === "cancel") {
                cancelChecklist.value = {};
                cancelError.value = "";
                cancelOpen.value = true;
            }
        };

        const submitCancel = async (reason: string) => {
            const current = link.value;
            if (!current) return;
            if (!cancelChecklistComplete.value) {
                cancelError.value = t("Complete all cancellation checklist items before submitting");
                return;
            }
            cancelSubmitting.value = true;
            cancelError.value = "";
            try {
                const checklist = CANCEL_CHECKS.filter((check) => cancelChecklist.value[check.key]).map((check) => check.key);
                await runGoverned(() =>
                    api.post(urlsMap.paymentLinkState(current.id), { state: "CANCELLED", reason, checklist }),
                );
                cancelOpen.value = false;
                refreshAll();
            } catch (cause) {
                cancelError.value = reportCommerceError(cause);
            } finally {
                cancelSubmitting.value = false;
            }
        };

        const metrics = computed<MetricItem[]>(() => {
            const row = link.value;
            if (!row) return [];
            const remaining = remainingUses(row);
            return [
                {
                    key: "amount",
                    label: t("Amount"),
                    moneyAmount: row.amount,
                    currency: row.currency,
                    subLabel: `${t("Fee bearer")}: ${t(formatHumanStatus(row.feeBearer))}`,
                },
                {
                    key: "confirmed",
                    label: t("Confirmed payments"),
                    value: `${row.confirmedCount} / ${row.infiniteUse ? "∞" : row.useCount}`,
                    subLabel: row.infiniteUse ? t("Reusable link") : t("Used out of allowed payments"),
                },
                {
                    key: "reservations",
                    label: t("Active reservations"),
                    value: String(row.activeLockedCount),
                    subLabel: t("Slots currently held by in-progress payments"),
                },
                {
                    key: "remaining",
                    label: t("Remaining uses"),
                    value: remaining === null ? t("Unlimited") : String(remaining),
                    subLabel: remaining === null ? t("Reusable until expiry or cancellation") : t("Available slots"),
                    badge: row.state === "PENDING" ? undefined : formatHumanStatus(row.state),
                    badgeTone: row.state === "PENDING" ? undefined : (toBadgeTone(row.state) as any),
                },
            ];
        });

        const merchantName = computed(() =>
            link.value ? link.value.merchant.tradeName || link.value.merchant.legalName : "",
        );

        const attemptHeaders = computed<TableHeader<TransactionRow>[]>(() => [
            {
                key: "reference",
                label: "Reference",
                value: (row) => row.reference,
                Value: ({ row }: { row: TransactionRow }) => (
                    <PgButton size="small" variant="text" onClick={() => go("PaymentAttemptDetail", { id: row.id })}>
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
                label: "Requested",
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
                                executionPlane={isSandboxMirror.value ? "SANDBOX" : "LIVE"}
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

        const attemptFilters = computed(() =>
            transactionFilters.filter((filter) => !["merchantId", "applicationId", "date"].includes(filter.key)),
        );

        const renderContent = (row: PaymentLinkDetailRow): VNodeChild => {
            const remaining = remainingUses(row);
            const wallet = row.wallet ?? { id: row.walletId, currency: row.currency, status: null };
            const usePolicy = row.infiniteUse
                ? t("Reusable - no fixed limit")
                : row.useCount === 1
                  ? t("Single use")
                  : `${t("Reusable")} · ${row.useCount} ${t("allowed payments")}`;
            return (
                <PgStack gap="lg">
                    {metrics.value.length > 0 && <MetricStrip items={metrics.value} ariaLabel={t("Payment link metrics")} />}
                    <div
                        style={{
                            display: "grid",
                            gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))",
                            gap: "var(--pg-space-section)",
                            alignItems: "start",
                        }}
                    >
                        <SurfaceCard title={t("Link identity")}>
                            <DescriptionList
                                items={[
                                    { label: t("Link key"), value: <MonoRef value={row.key} /> },
                                    { label: t("Title"), value: row.title || "—" },
                                    { label: t("Description"), value: row.description || "—" },
                                    {
                                        label: t("State"),
                                        value: (
                                            <StatusBadge
                                                status={row.state}
                                                label={formatHumanStatus(row.state)}
                                                toneOverride={toBadgeTone(row.state)}
                                            />
                                        ),
                                    },
                                    {
                                        label: t("Environment"),
                                        value: (
                                            <StatusBadge
                                                status={row.env ?? (isSandboxMirror.value ? "SANDBOX" : "LIVE")}
                                                label={row.env ?? (isSandboxMirror.value ? "SANDBOX" : "LIVE")}
                                                toneOverride={row.env === "SANDBOX" || isSandboxMirror.value ? "warning" : "info"}
                                                showDot={false}
                                            />
                                        ),
                                    },
                                    { label: t("Created"), value: formatDateTime(row.createdAt) },
                                    { label: t("Last updated"), value: formatDateTime(row.updatedAt ?? row.createdAt) },
                                    { label: t("Expires"), value: row.expiresAt ? formatDateTime(row.expiresAt) : t("No expiry") },
                                    {
                                        label: t("Cancellation"),
                                        value:
                                            row.state === "CANCELLED"
                                                ? `${t("Cancelled")} · ${t("Last updated")}: ${formatDateTime(row.updatedAt ?? row.createdAt)}`
                                                : t("Not cancelled"),
                                    },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Ownership and settlement")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Merchant"),
                                        value: (
                                            <PgButton size="small" variant="text" onClick={() => go("MerchantDetail", { id: row.merchant.id })}>
                                                {merchantName.value}
                                            </PgButton>
                                        ),
                                    },
                                    {
                                        label: t("Merchant application"),
                                        value: (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <PgButton
                                                    size="small"
                                                    variant="text"
                                                    onClick={() => go("ApplicationDetail", { id: row.application.id })}
                                                >
                                                    {row.application.name}
                                                </PgButton>
                                                {row.application.status && (
                                                    <StatusBadge
                                                        status={row.application.status}
                                                        label={formatHumanStatus(row.application.status)}
                                                        toneOverride={toBadgeTone(row.application.status)}
                                                        showDot={false}
                                                    />
                                                )}
                                            </span>
                                        ),
                                    },
                                    {
                                        label: t("Settlement wallet"),
                                        value: (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <PgButton
                                                    size="small"
                                                    variant="text"
                                                    onClick={() => go("WalletDetail", { id: row.walletId })}
                                                >
                                                    {t("Open wallet")}
                                                </PgButton>
                                                <MonoRef value={row.walletId} truncate={14} />
                                                {wallet.status && (
                                                    <StatusBadge
                                                        status={wallet.status}
                                                        label={formatHumanStatus(wallet.status)}
                                                        toneOverride={toBadgeTone(wallet.status)}
                                                    />
                                                )}
                                            </span>
                                        ),
                                    },
                                    { label: t("Wallet currency"), value: wallet.currency || row.currency },
                                    { label: t("Fee bearer"), value: t(formatHumanStatus(row.feeBearer)) },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Amount and usage")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Amount"),
                                        value: <MoneyDisplay amount={row.amount} currency={row.currency} size="lg" colorSign />,
                                    },
                                    { label: t("Use policy"), value: usePolicy },
                                    { label: t("Total allowed uses"), value: row.infiniteUse ? "∞" : String(row.useCount) },
                                    { label: t("Confirmed payments"), value: String(row.confirmedCount) },
                                    { label: t("Active reservations"), value: String(row.activeLockedCount) },
                                    {
                                        label: t("Remaining uses"),
                                        value: remaining === null ? t("Unlimited") : String(remaining),
                                    },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Payment configuration")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Redirect URL"),
                                        value: row.redirectUrl ? (
                                            <span dir="ltr" class="pg-mono" style={{ overflowWrap: "anywhere" }}>
                                                {row.redirectUrl}
                                            </span>
                                        ) : (
                                            t("No redirect configured")
                                        ),
                                    },
                                    {
                                        label: t("Allowed rails"),
                                        value:
                                            row.railWhitelist === null || row.railWhitelist === undefined ? (
                                                <span>{t("Inherits all rails from the application")}</span>
                                            ) : row.railWhitelist.length === 0 ? (
                                                <StatusBadge status="BLOCKED" label={t("No rails allowed")} toneOverride="warning" />
                                            ) : (
                                                <PillList items={row.railWhitelist} max={6} />
                                            ),
                                    },
                                    ...(row.splitRatio
                                        ? [
                                              {
                                                  label: t("Split configuration"),
                                                  value: (
                                                      <JsonValueList
                                                          value={row.splitRatio}
                                                          maxDepth={3}
                                                          maxLength={80}
                                                          ariaLabel={t("Split configuration")}
                                                      />
                                                  ),
                                              },
                                          ]
                                        : []),
                                ]}
                            />
                        </SurfaceCard>
                    </div>

                    <PgApiTable<TransactionRow>
                        key={`link-attempts-${row.id}`}
                        title={t("Payment attempts")}
                        endpoint={urlsMap.transactionsList}
                        params={{ linkId: row.id }}
                        headers={attemptHeaders.value}
                        filters={attemptFilters.value}
                        defaultSort={{ key: "createdAt", direction: "desc" }}
                        defaultPageSize={25}
                        apiDataExtractor={(payload: any) => (payload?.transactions ?? []) as TransactionRow[]}
                        apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                        rowKey={(attempt) => attempt.id}
                        exportFilename={`payment-link-${row.key}-attempts`}
                        emptyTitle={t("No payment attempts yet")}
                        emptyDescription={t("Payments made on this link will appear here, including failed retries.")}
                        setRefreshHook={(hook: any) => {
                            tableRefresh.value = () => hook.refreshAsIs?.();
                        }}
                        clearRefreshHook={() => {
                            tableRefresh.value = null;
                        }}
                    />
                </PgStack>
            );
        };

        return (): VNodeChild => {
            const row = link.value;
            return (
                <>
                    <PgPage>
                        <PgStack gap="lg">
                            <PageHeader
                                title={row ? row.title || row.key : t("Payment link")}
                                subtitle={row ? merchantName.value : ""}
                                badge={row ? row.state : undefined}
                                badgeLabel={row ? formatHumanStatus(row.state) : undefined}
                                badgeTone={row ? toBadgeTone(row.state) : "neutral"}
                                breadcrumbs={[
                                    { label: t("Payment links"), to: { name: relatedRouteName(route, "PaymentLinks") } },
                                    { label: row?.key || t("Payment link") },
                                ]}
                                v-slots={{
                                    meta: () =>
                                        row ? (
                                            <>
                                                <MonoRef value={row.key} truncate={26} />
                                                <StatusBadge
                                                    status={row.env ?? (isSandboxMirror.value ? "SANDBOX" : "LIVE")}
                                                    label={row.env ?? (isSandboxMirror.value ? "SANDBOX" : "LIVE")}
                                                    toneOverride={row.env === "SANDBOX" || isSandboxMirror.value ? "warning" : "info"}
                                                    showDot={false}
                                                />
                                                <PgButton
                                                    size="x-small"
                                                    variant="text"
                                                    prependIcon="mdi-storefront-outline"
                                                    onClick={() => go("MerchantDetail", { id: row.merchant.id })}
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
                                    onClick={() => goBack(router, { name: relatedRouteName(route, "PaymentLinks") })}
                                >
                                    {t("Payment links")}
                                </PgButton>
                                <PgButton
                                    variant="tonal"
                                    prependIcon="mdi-refresh"
                                    loading={refreshing.value}
                                    disabled={!row}
                                    onClick={refreshAll}
                                >
                                    {t("Refresh")}
                                </PgButton>
                                {actions.value.length > 0 && (
                                    <PgMenu
                                        v-slots={{
                                            activator: () => (
                                                <PgButton variant="tonal" prependIcon="mdi-dots-horizontal" ariaLabel={t("More actions")}>
                                                    {t("More actions")}
                                                </PgButton>
                                            ),
                                            default: () => (
                                                <div class="pg-menu-list" role="menu" aria-label={t("Actions")}>
                                                    {actions.value.map((action) => (
                                                        <button
                                                            key={action.key}
                                                            type="button"
                                                            role="menuitem"
                                                            class="pg-menu-item"
                                                            style={{ color: "var(--pg-status-danger-text)" }}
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

                            {loading.value && !row ? (
                                <StateView loading />
                            ) : error.value ? (
                                <StateView
                                    error={error.value}
                                    onRetry={notFound.value ? undefined : () => linkId.value && void load(linkId.value)}
                                />
                            ) : row ? (
                                renderContent(row)
                            ) : null}
                        </PgStack>
                    </PgPage>

                    <ReasonModal
                        modelValue={cancelOpen.value}
                        onUpdate:modelValue={(value: boolean) => {
                            if (!value) cancelOpen.value = false;
                        }}
                        title={t("Cancel payment link")}
                        description={t("A cancelled payment link can no longer be paid and cannot be reactivated.")}
                        mode="immediate"
                        danger={true}
                        submitLabel={t("Cancel link")}
                        loading={cancelSubmitting.value}
                        errorMessage={cancelError.value}
                        onSubmit={(reason: string) => void submitCancel(reason)}
                    >
                        <FormChecklist
                            checks={[...CANCEL_CHECKS]}
                            modelValue={cancelChecklist.value}
                            onUpdate:modelValue={(value: Record<string, boolean>) => (cancelChecklist.value = value)}
                            show={showChecklists}
                            title={t("Link cancellation checklist")}
                            complete={cancelChecklistComplete.value}
                            incompleteMessage={t("Complete all cancellation checklist items before submitting")}
                        />
                    </ReasonModal>
                </>
            );
        };
    },
});
