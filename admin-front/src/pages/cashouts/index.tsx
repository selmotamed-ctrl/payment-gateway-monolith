import { computed, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { defineComponent } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import {
    FormChecklist,
    FormModal,
    MetricStrip,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgApiTable,
    PgButton,
    PgPage,
    PgStack,
    SegmentedTabs,
    StatusBadge,
    SummaryExportCard,
    TableRowActions,
    buildFilterQuery,
    formatHumanStatus,
    type FilterValues,
    type MetricItem,
    type TableFilter,
    type TableHeader,
} from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { areChecklistsVisible } from "@/constants/env";
import { showSnackBar } from "@/utils/snackBar";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { xlsxUIPipeline } from "@/utils/xlsx";
import { relatedRouteName } from "@/utils/navigation";
import { tableRegistry } from "@/tables/tableRegistry";
import { formatDateTime, toBadgeTone } from "@/pages/merchants/components/commerceBits";

type Cashout = {
    id: string;
    merchantId: string;
    merchantName: string;
    walletId: string;
    currency: string;
    amount: string;
    state: string;
    destination: Record<string, unknown>;
    adjustmentId: string | null;
    adjustmentState: string | null;
    adjustmentJournalEntryId: string | null;
    requestedAt: string;
    createdAt: string;
    updatedAt: string;
    ageHours: number;
};

type CashoutSummary = {
    totalOpen: number;
    openAmount: string;
    pendingCount: number;
    processingCount: number;
    completedCount: number;
    subtractedCount: number;
    rejectedCount: number;
    oldestPendingAgeHours: number;
    byState: Record<string, number>;
    amountByState: Record<string, string>;
};

type CashoutView = "open" | "history" | "all";

const EXPORT_CHECKS = [
    { key: "CASHOUT_SCOPE_VERIFIED", label: "Cash-out scope verified" },
    { key: "BALANCE_AND_HOLDS_REVIEWED", label: "Wallet balances and holds reviewed" },
    { key: "EXPORT_APPROVAL_CONFIRMED", label: "Export approval confirmed" },
] as const;

const SUMMARY_EXPORT_CHECKS = [
    { key: "OPEN_SCOPE_VERIFIED", label: "Open cash-out scope verified" },
    { key: "AMOUNT_TOTALS_REVIEWED", label: "Amount totals reviewed" },
    { key: "STATE_BREAKDOWN_REVIEWED", label: "State breakdown reviewed" },
    { key: "EXPORT_APPROVAL_CONFIRMED", label: "Export approval confirmed" },
] as const;

const OPEN_STATES = ["PENDING", "PROCESSING"];
const HISTORY_STATES = ["COMPLETE", "SUBTRACTED", "REJECTED"];

const viewFilters = (view: CashoutView): FilterValues =>
    view === "open"
        ? { state: [...OPEN_STATES] }
        : view === "history"
          ? { state: [...HISTORY_STATES] }
          : {};

const destinationText = (destination: Record<string, unknown> | null | undefined): string => {
    if (!destination) return "—";
    const bank = String(destination.bank ?? destination.bankName ?? "");
    const account = String(destination.account ?? destination.accountNumber ?? destination.iban ?? "");
    return [bank, account].filter(Boolean).join(" · ") || "—";
};

const formatHours = (hours: number): string => (hours < 24 ? `${hours}h` : `${Math.round(hours / 24)}d`);

const queryValue = (value: unknown): string => {
    if (Array.isArray(value)) return value.filter((entry) => typeof entry === "string").join(",");
    return typeof value === "string" ? value : "";
};

const CashoutsPage = defineComponent({
    name: "CashoutsPage",
    rerender: true,
    setup() {
        const { t } = useLocale();
        const route = useRoute();
        const router = useRouter();
        const showChecklists = areChecklistsVisible();

        const stateParam = queryValue(route.query.state);
        const initialView: CashoutView = route.query.walletId
            ? "all"
            : stateParam
              ? stateParam
                    .split(",")
                    .some((entry) => HISTORY_STATES.includes(entry.trim()))
                  ? "history"
                  : stateParam
                          .split(",")
                          .some((entry) => OPEN_STATES.includes(entry.trim()))
                    ? "open"
                    : "all"
              : "open";

        const activeView = ref<CashoutView>(initialView);
        const currentFilters = ref<FilterValues>({
            ...(route.query.walletId && typeof route.query.walletId === "string" ? { walletId: route.query.walletId } : {}),
            ...viewFilters(initialView),
        });
        const summary = ref<CashoutSummary | null>(null);
        const total = ref(0);
        const exportLoading = ref(false);
        const exportOpen = ref(false);
        const exportChecklist = ref<Record<string, boolean>>({});
        const exportChecklistComplete = computed(
            () => !showChecklists || EXPORT_CHECKS.every((check) => exportChecklist.value[check.key] === true),
        );
        const summaryExportLoading = ref(false);
        const summaryExportChecklist = ref<Record<string, boolean>>({});
        const summaryExportChecklistComplete = computed(
            () => !showChecklists || SUMMARY_EXPORT_CHECKS.every((check) => summaryExportChecklist.value[check.key] === true),
        );
        const refreshHook = ref<{ refreshAsIs: () => void } | null>(null);

        const filterDefinitions = computed<TableFilter[]>(() => tableRegistry.CashOuts?.filters ?? []);

        const loadSummary = async () => {
            try {
                const response = await api.get(urlsMap.cashoutsSummary);
                const payload = response.data?.data ?? response.data ?? {};
                summary.value = (payload.summary ?? payload) as CashoutSummary;
            } catch {
                summary.value = null;
            }
        };
        void loadSummary();

        const refreshAll = () => {
            refreshHook.value?.refreshAsIs();
            void loadSummary();
        };

        const setView = async (view: CashoutView) => {
            const query = { ...route.query };
            for (const filter of filterDefinitions.value) {
                delete query[filter.query ?? filter.key];
                if (filter.type === "number-range") {
                    delete query[filter.queryMin ?? `${filter.key}Min`];
                    delete query[filter.queryMax ?? `${filter.key}Max`];
                }
                if (filter.type === "date") {
                    delete query[filter.queryFrom ?? "from"];
                    delete query[filter.queryTo ?? "to"];
                }
            }
            delete query.search;
            delete query.page;
            delete query.pageSize;
            delete query.sortKey;
            delete query.sortDirection;
            delete query.walletId;
            await router.replace({ query });
            currentFilters.value = viewFilters(view);
            activeView.value = view;
        };

        const exportExcel = async () => {
            if (exportLoading.value) return;
            if (!exportChecklistComplete.value) {
                showSnackBar({ type: "warning", message: t("Complete all export checklist items before exporting") });
                return;
            }
            exportLoading.value = true;
            try {
                const params = new URLSearchParams(window.location.search);
                const search = params.get("search") ?? "";
                const sortKey = params.get("sortKey") ?? "";
                const sortDirection = params.get("sortDirection") ?? "";
                const response = await api.get(urlsMap.cashoutsExport, {
                    params: {
                        ...(search ? { search } : {}),
                        ...buildFilterQuery(filterDefinitions.value, currentFilters.value),
                        ...(sortKey ? { sortKey, sortDirection } : {}),
                        checklist: EXPORT_CHECKS.filter((check) => exportChecklist.value[check.key])
                            .map((check) => check.key)
                            .join(","),
                    },
                });
                const payload = response.data?.data ?? response.data ?? {};
                const rowsData = (payload.cashouts ?? []) as Cashout[];
                if (rowsData.length === 0) {
                    showSnackBar({ type: "warning", message: t("No cash-outs match the current filters.") });
                    return;
                }
                const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
                const columns = [
                    "id",
                    "merchant",
                    "walletId",
                    "currency",
                    "amount",
                    "state",
                    "adjustmentId",
                    "adjustmentState",
                    "requestedAt",
                    "ageHours",
                ];
                const lines = [
                    columns.map(escape).join(","),
                    ...rowsData.map((row) =>
                        [
                            row.id,
                            row.merchantName || row.merchantId,
                            row.walletId,
                            row.currency,
                            row.amount,
                            row.state,
                            row.adjustmentId ?? "",
                            row.adjustmentState ?? "",
                            row.requestedAt,
                            row.ageHours,
                        ]
                            .map(escape)
                            .join(","),
                    ),
                ];
                await xlsxUIPipeline.downloadXlsxFromCsvLines({
                    title: `cashouts-${new Date().toISOString().slice(0, 10)}.xlsx`,
                    lines,
                });
                exportOpen.value = false;
                exportChecklist.value = {};
                showSnackBar({
                    type: payload.truncated ? "warning" : "success",
                    message: payload.truncated
                        ? `${t("Exported")} ${rowsData.length} / ${payload.total}`
                        : `${t("Exported")} ${rowsData.length}`,
                });
            } catch (error) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(error) });
            } finally {
                exportLoading.value = false;
            }
        };

        const exportSummary = async () => {
            if (summaryExportLoading.value) return;
            if (!summaryExportChecklistComplete.value) {
                showSnackBar({ type: "warning", message: t("Complete all summary export checklist items before exporting") });
                return;
            }
            summaryExportLoading.value = true;
            try {
                const response = await api.get(urlsMap.cashoutsSummaryExport, {
                    params: {
                        checklist: SUMMARY_EXPORT_CHECKS.filter((check) => summaryExportChecklist.value[check.key])
                            .map((check) => check.key)
                            .join(","),
                    },
                });
                const snapshot = (response.data?.data ?? response.data ?? {}) as CashoutSummary;
                const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
                const rows: Array<[string, unknown]> = [
                    ["total_open", snapshot.totalOpen],
                    ["open_amount", snapshot.openAmount],
                    ["pending_count", snapshot.pendingCount],
                    ["processing_count", snapshot.processingCount],
                    ["completed_count", snapshot.completedCount],
                    ["subtracted_count", snapshot.subtractedCount],
                    ["rejected_count", snapshot.rejectedCount],
                    ["oldest_pending_age_hours", snapshot.oldestPendingAgeHours],
                ];
                for (const [state, count] of Object.entries(snapshot.byState ?? {})) {
                    rows.push([`state.${state}.count`, count]);
                    rows.push([`state.${state}.amount`, snapshot.amountByState?.[state] ?? "0"]);
                }
                const lines = ["metric,value", ...rows.map(([key, value]) => `${escape(key)},${escape(value)}`)];
                await xlsxUIPipeline.downloadXlsxFromCsvLines({
                    title: `cashout-summary-${new Date().toISOString().slice(0, 10)}.xlsx`,
                    lines,
                });
                showSnackBar({ type: "success", message: t("Cash-out summary exported") });
            } catch (error) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(error) });
            } finally {
                summaryExportLoading.value = false;
            }
        };

        const summaryMetrics = computed<MetricItem[]>(() => {
            const data = summary.value;
            if (!data) return [];
            return [
                {
                    key: "open",
                    label: t("Open cash-outs"),
                    value: String(data.totalOpen),
                    badge: data.totalOpen > 0 ? t("Pending") : t("Clear"),
                    badgeTone: data.totalOpen > 0 ? "warning" : "success",
                },
                { key: "openAmount", label: t("Open amount"), moneyAmount: data.openAmount, currency: "LYD" },
                {
                    key: "pending",
                    label: t("Pending"),
                    value: String(data.pendingCount),
                    badge: data.pendingCount > 0 ? t("Pending") : t("Clear"),
                    badgeTone: data.pendingCount > 0 ? "warning" : "success",
                },
                {
                    key: "processing",
                    label: t("Processing"),
                    value: String(data.processingCount),
                    badge: t("Processing"),
                    badgeTone: "info",
                },
                {
                    key: "oldest",
                    label: t("Oldest pending"),
                    value: formatHours(data.oldestPendingAgeHours),
                    badge: data.oldestPendingAgeHours >= 72 ? t("Overdue") : undefined,
                    badgeTone: data.oldestPendingAgeHours >= 72 ? "danger" : "success",
                },
            ];
        });

        const headers = computed<TableHeader<Cashout>[]>(() => [
            {
                key: "merchant",
                label: "Merchant",
                headerTooltip: "Merchant that requested this cash-out.",
                value: (row) => row.merchantName,
                Value: ({ row }) => (
                    <div style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        <span style={{ fontSize: "12.5px", fontWeight: 600 }}>{row.merchantName || "—"}</span>
                        <MonoRef value={row.merchantId} truncate={14} />
                    </div>
                ),
            },
            {
                key: "amount",
                label: "Amount",
                sortKey: "amount",
                money: true,
                value: (row) => row.amount,
                Value: ({ row }) => <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" />,
            },
            {
                key: "state",
                label: "State",
                sortKey: "state",
                value: (row) => row.state,
                Value: ({ row }) => (
                    <StatusBadge status={row.state} label={formatHumanStatus(row.state)} toneOverride={toBadgeTone(row.state)} />
                ),
            },
            {
                key: "destination",
                label: "Destination",
                headerTooltip: "Masked destination bank details. The full account remains in the finance record.",
                value: (row) => destinationText(row.destination),
            },
            {
                key: "wallet",
                label: "Wallet",
                value: (row) => row.walletId,
                Value: ({ row }) => <MonoRef value={row.walletId} truncate={12} />,
            },
            {
                key: "requestedAt",
                label: "Requested",
                sortKey: "requestedAt",
                value: (row) => row.requestedAt,
                Value: ({ row }) => <span class="pg-tabular">{formatDateTime(row.requestedAt)}</span>,
            },
            {
                key: "age",
                label: "Age",
                value: (row) => String(row.ageHours),
                Value: ({ row }) => (
                    <StatusBadge
                        status={row.ageHours >= 72 ? "OVERDUE" : row.ageHours >= 24 ? "PENDING" : "CLEAR"}
                        label={formatHours(row.ageHours)}
                        toneOverride={row.ageHours >= 72 ? "danger" : row.ageHours >= 24 ? "warning" : "neutral"}
                    />
                ),
            },
            {
                key: "adjustment",
                label: "Adjustment",
                headerTooltip: "The subtraction adjustment created when the cash-out is completed.",
                value: (row) => row.adjustmentState ?? "",
                Value: ({ row }) =>
                    row.adjustmentState ? (
                        <StatusBadge
                            status={row.adjustmentState}
                            label={formatHumanStatus(row.adjustmentState)}
                            toneOverride={toBadgeTone(row.adjustmentState)}
                        />
                    ) : (
                        <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                    ),
            },
            {
                key: "actions",
                label: "Action",
                sortable: false,
                Value: ({ row }) => (
                    <TableRowActions
                        primaryAction={{
                            label: row.state === "PENDING" ? t("Process") : t("Review"),
                            icon: row.state === "PENDING" ? "mdi-cash-fast" : "mdi-file-document-search-outline",
                            onClick: () =>
                                void router.push({
                                    name: relatedRouteName(route, "CashoutDetail"),
                                    params: { id: row.id },
                                }),
                        }}
                    />
                ),
            },
        ]);

        return () => (
            <PgPage>
                <PgStack gap="lg">
                    <PageHeader
                        title={t("Cash-Outs")}
                        subtitle={t("Review and process merchant cash-out requests with wallet, destination, and AML checks.")}
                        badge={t("Payouts")}
                        badgeTone="info"
                    >
                        <PgButton variant="tonal" prependIcon="mdi-refresh" onClick={refreshAll}>
                            {t("Refresh")}
                        </PgButton>
                        <PgButton
                            variant="tonal"
                            prependIcon="mdi-download"
                            loading={exportLoading.value}
                            onClick={() => {
                                exportChecklist.value = {};
                                exportOpen.value = true;
                            }}
                        >
                            {t("Export Excel")}
                        </PgButton>
                    </PageHeader>

                    <PgAlert tone="info">
                        {t("A cash-out moves money only when a finance checker approves it. Pending requests show the current wallet balance and the masked destination.")}
                    </PgAlert>

                    {summary.value && (
                        <SummaryExportCard
                            title={t("Cash-out health")}
                            metrics={summaryMetrics.value}
                            checks={[...SUMMARY_EXPORT_CHECKS]}
                            checklist={summaryExportChecklist.value}
                            onUpdate:checklist={(value: Record<string, boolean>) => (summaryExportChecklist.value = value)}
                            showChecklists={showChecklists}
                            checklistComplete={summaryExportChecklistComplete.value}
                            exportLoading={summaryExportLoading.value}
                            exportDisabled={!summaryExportChecklistComplete.value}
                            exportLabel={t("Export summary")}
                            onExport={() => void exportSummary()}
                        >
                            <div style={{ display: "flex", flexDirection: "row", gap: "6px", flexWrap: "wrap" }}>
                                {Object.entries(summary.value.byState ?? {}).map(([state, count]) => (
                                    <StatusBadge
                                        key={state}
                                        status={state}
                                        label={`${state}: ${count}`}
                                        toneOverride={toBadgeTone(state)}
                                    />
                                ))}
                            </div>
                        </SummaryExportCard>
                    )}

                    <SegmentedTabs
                        modelValue={activeView.value}
                        ariaLabel={t("Cash-out views")}
                        onUpdate:modelValue={(value: string) => void setView(value as CashoutView)}
                        tabs={[
                            { value: "open", label: t("Open") },
                            { value: "history", label: t("History") },
                            { value: "all", label: t("All") },
                        ]}
                    />

                    <PgApiTable<Cashout>
                        key={`cashouts-${activeView.value}`}
                        title={t("Cash-out queue")}
                        endpoint={urlsMap.cashoutsList}
                        headers={headers.value}
                        filters={filterDefinitions.value}
                        filterValues={viewFilters(activeView.value)}
                        filterTotal={total.value}
                        defaultSort={{ key: "requestedAt", direction: "desc" }}
                        defaultPageSize={20}
                        pageSizeOptions={[10, 20, 50]}
                        xlsx={false}
                        apiDataExtractor={(payload: any) => (payload?.cashouts ?? payload?.rows ?? []) as Cashout[]}
                        apiTotalExtractor={(payload: any) => Number(payload?.total ?? 0)}
                        rowKey={(row) => row.id}
                        onData={(_rows, nextTotal) => {
                            total.value = nextTotal;
                        }}
                        onFilterChange={(key: string, value: unknown) => {
                            currentFilters.value = { ...currentFilters.value, [key]: value };
                        }}
                        onFilterClear={() => {
                            currentFilters.value = {};
                        }}
                        setRefreshHook={(hook: any) => {
                            refreshHook.value = hook;
                        }}
                        clearRefreshHook={() => {
                            refreshHook.value = null;
                        }}
                        emptyTitle={t("No cash-outs found")}
                        emptyDescription={t("Adjust the filters or switch views to see cash-out requests.")}
                    />
                </PgStack>

                <FormModal
                    modelValue={exportOpen.value}
                    onUpdate:modelValue={(value: boolean) => (exportOpen.value = value)}
                    title={t("Export cash-outs")}
                    size="md"
                    loading={exportLoading.value}
                    submitLabel={t("Export")}
                    onSubmit={() => void exportExcel()}
                >
                    <PgAlert tone="warning">
                        {t("The export contains merchant, wallet, amount and approval-state details. Handle it as confidential financial evidence.")}
                    </PgAlert>
                    <FormChecklist
                        checks={[...EXPORT_CHECKS]}
                        modelValue={exportChecklist.value}
                        onUpdate:modelValue={(value: Record<string, boolean>) => (exportChecklist.value = value)}
                        show={showChecklists}
                        title={t("Cash-out export checklist")}
                        complete={exportChecklistComplete.value}
                        incompleteMessage={t("Complete all export checklist items before exporting")}
                    />
                </FormModal>
            </PgPage>
        );
    },
});

export default CashoutsPage;
