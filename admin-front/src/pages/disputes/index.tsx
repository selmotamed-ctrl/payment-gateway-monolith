import { computed, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { defineComponent } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import {
    FormChecklist,
    FormModal,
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
import { DISPUTE_OPEN_STATES, DISPUTE_RESOLVED_STATES } from "./queryFilters";

type Dispute = {
    id: string;
    externalDisputeRef: string;
    disputeRef: string;
    source: string;
    status: string;
    state: string;
    reasonCode: string | null;
    amount: string;
    currency: string;
    openedAt: string;
    evidenceDueAt: string | null;
    outcomeAt: string | null;
    evidenceDueInHours: number | null;
    evidenceOverdue: boolean;
    evidenceSubmittedAt: string | null;
    ageHours: number;
    merchantId: string | null;
    merchantName: string;
    attemptId: string;
    attemptReference: string | null;
    attemptStatus: string | null;
    railCode: string;
    railName: string;
    gatewayCode: string;
    gatewayName: string;
    adjustmentId: string | null;
    adjustmentState: string | null;
    adjustmentJournalEntryId: string | null;
};

type DisputeSummary = {
    totalOpen: number;
    openAmount: string;
    byStatus: Record<string, number>;
    overdue: number;
    dueSoon: number;
    earliestEvidenceDueAt: string | null;
};

type DisputeView = "open" | "resolved" | "all";

const EXPORT_CHECKS = [
    { key: "DISPUTE_SCOPE_VERIFIED", label: "Dispute scope verified" },
    { key: "EVIDENCE_DEADLINE_REVIEWED", label: "Evidence deadlines reviewed" },
    { key: "EXPORT_APPROVAL_CONFIRMED", label: "Export approval confirmed" },
] as const;

const SUMMARY_EXPORT_CHECKS = [
    { key: "OPEN_SCOPE_VERIFIED", label: "Open dispute scope verified" },
    { key: "DUE_DATE_REVIEWED", label: "Evidence due dates reviewed" },
    { key: "STATUS_BREAKDOWN_REVIEWED", label: "Status breakdown reviewed" },
    { key: "EXPORT_APPROVAL_CONFIRMED", label: "Export approval confirmed" },
] as const;

const formatHours = (hours: number | null): string => {
    if (hours === null) return "—";
    if (hours < 0) return `${Math.abs(hours)}h ago`;
    if (hours < 48) return `${hours}h`;
    return `${Math.round(hours / 24)}d`;
};

const viewFilters = (view: DisputeView): FilterValues =>
    view === "open"
        ? { status: [...DISPUTE_OPEN_STATES] }
        : view === "resolved"
          ? { status: [...DISPUTE_RESOLVED_STATES] }
          : {};

const queryValue = (value: unknown): string => {
    if (Array.isArray(value)) return value.filter((entry) => typeof entry === "string").join(",");
    return typeof value === "string" ? value : "";
};

const filtersFromUrl = (filters: TableFilter[], fallback: FilterValues): FilterValues => {
    if (typeof window === "undefined") return { ...fallback };
    const params = new URLSearchParams(window.location.search);
    const values: FilterValues = { ...fallback };
    for (const filter of filters) {
        if (filter.type === "number-range") {
            const min = params.get(filter.queryMin ?? `${filter.key}Min`);
            const max = params.get(filter.queryMax ?? `${filter.key}Max`);
            if (min !== null || max !== null) values[filter.key] = { min: min ?? "", max: max ?? "" };
            continue;
        }
        if (filter.type === "date") {
            const from = params.get(filter.queryFrom ?? "from");
            const to = params.get(filter.queryTo ?? "to");
            if (from !== null || to !== null) values[filter.key] = { from: from ?? "", to: to ?? "" };
            continue;
        }
        const raw = params.get(filter.query ?? filter.key);
        if (raw === null || raw === "") continue;
        values[filter.key] =
            (filter.type === "data-autocomplete" || filter.type === "api-autocomplete") && filter.multiple
                ? raw.split(",").map((entry) => entry.trim()).filter(Boolean)
                : raw;
    }
    return values;
};

const DisputesPage = defineComponent({
    name: "DisputesPage",
    rerender: true,
    setup() {
        const { t } = useLocale();
        const route = useRoute();
        const router = useRouter();
        const showChecklists = areChecklistsVisible();
        const filterDefinitions = computed<TableFilter[]>(() => tableRegistry.Disputes?.filters ?? []);

        const stateParam = queryValue(route.query.state);
        const initialView: DisputeView = route.query.attemptId
            ? "all"
            : stateParam
              ? stateParam.split(",").some((entry) => DISPUTE_OPEN_STATES.includes(entry.trim()))
                  ? "open"
                  : stateParam.split(",").some((entry) => DISPUTE_RESOLVED_STATES.includes(entry.trim()))
                    ? "resolved"
                    : "all"
              : "open";

        const activeView = ref<DisputeView>(initialView);
        const currentFilters = ref<FilterValues>(filtersFromUrl(filterDefinitions.value, viewFilters(initialView)));
        const summary = ref<DisputeSummary | null>(null);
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

        const loadSummary = async () => {
            try {
                const response = await api.get(urlsMap.disputesSummary);
                const payload = response.data?.data ?? response.data ?? {};
                summary.value = (payload.summary ?? payload) as DisputeSummary;
            } catch {
                summary.value = null;
            }
        };
        void loadSummary();

        const refreshAll = () => {
            refreshHook.value?.refreshAsIs();
            void loadSummary();
        };

        const setView = async (view: DisputeView) => {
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
                const response = await api.get(urlsMap.disputesExport, {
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
                const rowsData = (payload.disputes ?? []) as Dispute[];
                if (rowsData.length === 0) {
                    showSnackBar({ type: "warning", message: t("No disputes match the current filters.") });
                    return;
                }
                const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
                const columns = [
                    "id",
                    "disputeRef",
                    "externalDisputeRef",
                    "status",
                    "source",
                    "amount",
                    "currency",
                    "merchant",
                    "attemptReference",
                    "railCode",
                    "gatewayCode",
                    "openedAt",
                    "evidenceDueAt",
                    "ageHours",
                ];
                const lines = [
                    columns.map(escape).join(","),
                    ...rowsData.map((row) =>
                        [
                            row.id,
                            row.disputeRef,
                            row.externalDisputeRef,
                            row.status,
                            row.source,
                            row.amount,
                            row.currency,
                            row.merchantName || row.merchantId || "",
                            row.attemptReference ?? "",
                            row.railCode,
                            row.gatewayCode,
                            row.openedAt,
                            row.evidenceDueAt ?? "",
                            row.ageHours,
                        ]
                            .map(escape)
                            .join(","),
                    ),
                ];
                await xlsxUIPipeline.downloadXlsxFromCsvLines({
                    title: `disputes-${new Date().toISOString().slice(0, 10)}.xlsx`,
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
                const response = await api.get(urlsMap.disputesSummaryExport, {
                    params: {
                        checklist: SUMMARY_EXPORT_CHECKS.filter((check) => summaryExportChecklist.value[check.key])
                            .map((check) => check.key)
                            .join(","),
                    },
                });
                const snapshot = (response.data?.data ?? response.data ?? {}) as DisputeSummary;
                const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
                const rows: Array<[string, unknown]> = [
                    ["total_open", snapshot.totalOpen],
                    ["open_amount", snapshot.openAmount],
                    ["overdue", snapshot.overdue],
                    ["due_soon", snapshot.dueSoon],
                    ["earliest_evidence_due_at", snapshot.earliestEvidenceDueAt ?? ""],
                ];
                for (const [state, count] of Object.entries(snapshot.byStatus ?? {})) {
                    rows.push([`status.${state}.count`, count]);
                }
                const lines = ["metric,value", ...rows.map(([key, value]) => `${escape(key)},${escape(value)}`)];
                await xlsxUIPipeline.downloadXlsxFromCsvLines({
                    title: `dispute-summary-${new Date().toISOString().slice(0, 10)}.xlsx`,
                    lines,
                });
                showSnackBar({ type: "success", message: t("Dispute summary exported") });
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
                    label: t("Open disputes"),
                    value: String(data.totalOpen),
                    badge: data.totalOpen > 0 ? t("Open") : t("Clear"),
                    badgeTone: data.totalOpen > 0 ? "warning" : "success",
                },
                { key: "openAmount", label: t("Open amount"), moneyAmount: data.openAmount, currency: "LYD" },
                {
                    key: "dueSoon",
                    label: t("Evidence due in 48h"),
                    value: String(data.dueSoon),
                    badge: data.dueSoon > 0 ? t("Pending") : t("Clear"),
                    badgeTone: data.dueSoon > 0 ? "warning" : "success",
                },
                {
                    key: "overdue",
                    label: t("Evidence overdue"),
                    value: String(data.overdue),
                    badge: data.overdue > 0 ? t("Overdue") : t("Clear"),
                    badgeTone: data.overdue > 0 ? "danger" : "success",
                },
                {
                    key: "earliest",
                    label: t("Earliest evidence due"),
                    value: formatDateTime(data.earliestEvidenceDueAt),
                },
            ];
        });

        const headers = computed<TableHeader<Dispute>[]>(() => [
            {
                key: "externalDisputeRef",
                label: "Dispute",
                sortKey: "externalDisputeRef",
                headerTooltip: "The gateway or scheme dispute reference. It is unique per gateway.",
                value: (row) => row.externalDisputeRef,
                Value: ({ row }) => (
                    <span style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        <PgButton
                            size="small"
                            variant="text"
                            onClick={() =>
                                void router.push({
                                    name: relatedRouteName(route, "DisputeDetail"),
                                    params: { id: row.id },
                                })
                            }
                        >
                            {row.externalDisputeRef}
                        </PgButton>
                        <span style={{ fontSize: "10.5px", color: "var(--pg-ink-muted)" }}>{row.source}</span>
                    </span>
                ),
            },
            {
                key: "merchant",
                label: "Merchant",
                headerTooltip: "Merchant whose payment attempt is disputed.",
                value: (row) => row.merchantName,
                Value: ({ row }) => (
                    <div style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        <span style={{ fontSize: "12.5px" }}>{row.merchantName || "—"}</span>
                        <MonoRef value={row.merchantId ?? ""} truncate={14} />
                    </div>
                ),
            },
            {
                key: "attempt",
                label: "Attempt",
                headerTooltip: "The original payment attempt. The dispute amount cannot exceed its settled amount.",
                value: (row) => row.attemptReference ?? "",
                Value: ({ row }) => (
                    <span style={{ display: "flex", flexDirection: "column", gap: "2px", alignItems: "flex-start" }}>
                        <MonoRef value={row.attemptReference || row.attemptId} truncate={16} />
                        {row.attemptStatus && (
                            <StatusBadge
                                status={row.attemptStatus}
                                label={formatHumanStatus(row.attemptStatus)}
                                toneOverride={toBadgeTone(row.attemptStatus)}
                                showDot={false}
                            />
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
                Value: ({ row }) => <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" />,
            },
            {
                key: "status",
                label: "Status",
                sortKey: "status",
                value: (row) => row.status,
                Value: ({ row }) => (
                    <StatusBadge status={row.status} label={formatHumanStatus(row.status)} toneOverride={toBadgeTone(row.status)} />
                ),
            },
            { key: "reason", label: "Reason", value: (row) => row.reasonCode ?? "" },
            {
                key: "openedAt",
                label: "Opened",
                sortKey: "openedAt",
                value: (row) => row.openedAt,
                Value: ({ row }) => <span class="pg-tabular">{formatDateTime(row.openedAt)}</span>,
            },
            {
                key: "evidenceDueAt",
                label: "Evidence due",
                sortKey: "evidenceDueAt",
                value: (row) => row.evidenceDueAt ?? "",
                Value: ({ row }) =>
                    row.evidenceOverdue ? (
                        <StatusBadge status="OVERDUE" label={t("Overdue")} toneOverride="danger" />
                    ) : (
                        <span style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                            <span class="pg-tabular">{formatDateTime(row.evidenceDueAt)}</span>
                            {row.evidenceDueInHours !== null && (
                                <span style={{ fontSize: "10.5px", color: "var(--pg-ink-muted)" }}>
                                    {formatHours(row.evidenceDueInHours)}
                                </span>
                            )}
                        </span>
                    ),
            },
            {
                key: "adjustment",
                label: "Adjustment",
                headerTooltip: "The chargeback adjustment drafted from this dispute. Money moves only after a checker approves it.",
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
                label: "Review",
                sortable: false,
                Value: ({ row }) => (
                    <TableRowActions
                        primaryAction={{
                            label: t("Review"),
                            icon: "mdi-file-document-search-outline",
                            onClick: () =>
                                void router.push({
                                    name: relatedRouteName(route, "DisputeDetail"),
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
                        title={t("Disputes")}
                        subtitle={t("Track chargeback disputes, evidence deadlines, and adjustment linkage. No money moves until a finance checker approves the adjustment.")}
                        badge={t("Chargebacks")}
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
                        {t("A dispute creates a chargeback adjustment draft. No money moves until a finance checker approves it. Submit evidence before the due date.")}
                    </PgAlert>

                    {summary.value && (
                        <SummaryExportCard
                            title={t("Dispute health")}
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
                                {Object.entries(summary.value.byStatus ?? {}).map(([state, count]) => (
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
                        ariaLabel={t("Dispute views")}
                        onUpdate:modelValue={(value: string) => void setView(value as DisputeView)}
                        tabs={[
                            { value: "open", label: t("Open") },
                            { value: "resolved", label: t("Resolved") },
                            { value: "all", label: t("All") },
                        ]}
                    />

                    <PgApiTable<Dispute>
                        key={`disputes-${activeView.value}`}
                        title={t("Dispute queue")}
                        endpoint={urlsMap.disputesList}
                        headers={headers.value}
                        filters={filterDefinitions.value}
                        filterValues={viewFilters(activeView.value)}
                        filterTotal={total.value}
                        defaultSort={{ key: "openedAt", direction: "desc" }}
                        defaultPageSize={20}
                        pageSizeOptions={[10, 20, 50]}
                        xlsx={false}
                        apiDataExtractor={(payload: any) => (payload?.disputes ?? payload?.rows ?? []) as Dispute[]}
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
                        emptyTitle={t("No disputes found")}
                        emptyDescription={t("Adjust the filters or switch views to see dispute records.")}
                    />
                </PgStack>

                <FormModal
                    modelValue={exportOpen.value}
                    onUpdate:modelValue={(value: boolean) => (exportOpen.value = value)}
                    title={t("Export disputes")}
                    size="md"
                    loading={exportLoading.value}
                    submitLabel={t("Export")}
                    onSubmit={() => void exportExcel()}
                >
                    <PgAlert tone="warning">
                        {t("The export contains dispute references, amounts and evidence deadlines. Handle it as confidential operational evidence.")}
                    </PgAlert>
                    <FormChecklist
                        checks={[...EXPORT_CHECKS]}
                        modelValue={exportChecklist.value}
                        onUpdate:modelValue={(value: Record<string, boolean>) => (exportChecklist.value = value)}
                        show={showChecklists}
                        title={t("Dispute export checklist")}
                        complete={exportChecklistComplete.value}
                        incompleteMessage={t("Complete all export checklist items before exporting")}
                    />
                </FormModal>
            </PgPage>
        );
    },
});

export default DisputesPage;
