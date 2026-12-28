import { computed, onMounted, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { defineComponent } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import {
    FormChecklist,
    FormField,
    FormModal,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgApiTable,
    PgAutocomplete,
    PgButton,
    PgPage,
    PgStack,
    PgSwitch,
    PgTextField,
    SectionFields,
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
import { hasOneOfAuthorities } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";
import { areChecklistsVisible } from "@/constants/env";
import { showSnackBar } from "@/utils/snackBar";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { xlsxUIPipeline } from "@/utils/xlsx";
import { relatedRouteName } from "@/utils/navigation";
import { useSafeguard } from "@/components/guide/useSafeguard";
import { tableRegistry } from "@/tables/tableRegistry";
import { formatDateTime, toBadgeTone } from "@/pages/merchants/components/commerceBits";

type Adjustment = {
    id: string;
    type: string;
    state: string;
    amount: string;
    currency: string;
    reverseCommission: boolean;
    reason: string;
    externalDisputeRef: string | null;
    providerRefundRef: string | null;
    draftedBySystem: boolean;
    sourceAttemptId: string | null;
    sourceAttemptReference: string | null;
    sourceAttemptStatus: string | null;
    disputeId: string | null;
    disputeReference: string | null;
    disputeStatus: string | null;
    targetGlAccountId: string;
    targetAccountType: string | null;
    targetAccountOwnerId: string | null;
    merchantId: string | null;
    merchantName: string;
    journalEntryId: string | null;
    approvalRequestId: string | null;
    approvalState: string | null;
    checkerUserId: string | null;
    createdAt: string;
    updatedAt: string;
    executedAt: string | null;
};

type AdjustmentSummary = {
    totalOpen: number;
    openAmount: string;
    executedCount: number;
    executedAmount: string;
    byState: Record<string, number>;
    amountByState: Record<string, string>;
    byType: Record<string, number>;
    amountByType: Record<string, string>;
};

type AdjustmentView = "open" | "executed" | "all";

const ADJUSTMENT_TYPES = ["CHARGEBACK", "REFUND", "MANUAL_CREDIT", "MANUAL_DEBIT", "CORRECTION", "CASHOUT_SUBTRACTION"];
const OPEN_STATES = ["DRAFT", "PENDING_REVIEW", "APPROVED", "EXECUTING"];
const EXECUTED_STATES = ["EXECUTED"];

const EXPORT_CHECKS = [
    { key: "ADJUSTMENT_SCOPE_VERIFIED", label: "Adjustment scope verified" },
    { key: "APPROVAL_STATE_REVIEWED", label: "Approval state and amounts reviewed" },
    { key: "EXPORT_APPROVAL_CONFIRMED", label: "Export approval confirmed" },
] as const;

const SUMMARY_EXPORT_CHECKS = [
    { key: "OPEN_SCOPE_VERIFIED", label: "Open adjustment scope verified" },
    { key: "AMOUNT_TOTALS_REVIEWED", label: "Amount totals reviewed" },
    { key: "STATE_TYPE_BREAKDOWN_REVIEWED", label: "State and type breakdown reviewed" },
    { key: "EXPORT_APPROVAL_CONFIRMED", label: "Export approval confirmed" },
] as const;

const ADJUSTMENT_CHECKS = [
    { key: "TARGET_ACCOUNT_VERIFIED", label: "Target merchant account verified" },
    { key: "AMOUNT_CURRENCY_VERIFIED", label: "Amount and currency verified" },
    { key: "REASON_DOCUMENTED", label: "Reason documented" },
    { key: "SOURCE_LINKAGE_VERIFIED", label: "Payment or dispute linkage verified" },
] as const;

const viewFilters = (view: AdjustmentView): FilterValues =>
    view === "open" ? { state: [...OPEN_STATES] } : view === "executed" ? { state: [...EXECUTED_STATES] } : {};

const emptyForm = () => ({
    type: "REFUND",
    amount: "",
    merchantId: "",
    targetGlAccountId: "",
    reason: "",
    sourceAttemptId: "",
    disputeId: "",
    externalDisputeRef: "",
    reverseCommission: true,
});

const queryValue = (value: unknown): string => {
    if (Array.isArray(value)) return value.filter((entry) => typeof entry === "string").join(",");
    return typeof value === "string" ? value : "";
};

const AdjustmentsPage = defineComponent({
    name: "AdjustmentsPage",
    rerender: true,
    setup() {
        const { t } = useLocale();
        const route = useRoute();
        const router = useRouter();
        const showChecklists = areChecklistsVisible();
        const canWriteFinance = computed(() => hasOneOfAuthorities(["finance:write"]));

        const stateParam = queryValue(route.query.state);
        const initialView: AdjustmentView = stateParam
            ? stateParam
                  .split(",")
                  .some((entry) => EXECUTED_STATES.includes(entry.trim()))
                ? "executed"
                : stateParam
                        .split(",")
                        .some((entry) => OPEN_STATES.includes(entry.trim()))
                  ? "open"
                  : "all"
            : "open";

        const activeView = ref<AdjustmentView>(initialView);
        const currentFilters = ref<FilterValues>(viewFilters(initialView));
        const summary = ref<AdjustmentSummary | null>(null);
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

        const createOpen = ref(false);
        const form = ref(emptyForm());
        const actionLoading = ref(false);
        const createError = ref("");
        const proposalChecklist = ref<Record<string, boolean>>({});
        const merchantOptions = ref<{ title: string; value: string; subtitle?: string }[]>([]);
        const glAccountOptions = ref<{ title: string; value: string; subtitle?: string }[]>([]);
        const proposalChecklistComplete = computed(
            () => !showChecklists || ADJUSTMENT_CHECKS.every((check) => proposalChecklist.value[check.key] === true),
        );
        const proposeSafeguard = useSafeguard("sg-propose-adjustment");

        const filterDefinitions = computed<TableFilter[]>(() => tableRegistry.Adjustments?.filters ?? []);

        const loadSummary = async () => {
            try {
                const response = await api.get(urlsMap.adjustmentsSummary);
                const payload = response.data?.data ?? response.data ?? {};
                summary.value = (payload.summary ?? payload) as AdjustmentSummary;
            } catch {
                summary.value = null;
            }
        };
        const loadMerchants = async () => {
            try {
                const response = await api.get(urlsMap.options("merchants"), { params: { limit: 100 } });
                const payload = response.data?.data ?? response.data ?? {};
                merchantOptions.value = payload.items ?? [];
            } catch {
                merchantOptions.value = [];
            }
        };
        const loadGlAccounts = async (merchantId: string) => {
            if (!merchantId) {
                glAccountOptions.value = [];
                return;
            }
            try {
                const response = await api.get(urlsMap.options("gl-accounts"), {
                    params: { ownerId: merchantId, limit: 100 },
                });
                const payload = response.data?.data ?? response.data ?? {};
                glAccountOptions.value = payload.items ?? [];
            } catch {
                glAccountOptions.value = [];
            }
        };
        void loadSummary();
        void loadMerchants();

        const refreshAll = () => {
            refreshHook.value?.refreshAsIs();
            void loadSummary();
        };

        const setView = async (view: AdjustmentView) => {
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
            delete query.attemptId;
            await router.replace({ query });
            currentFilters.value = viewFilters(view);
            activeView.value = view;
        };

        const openCreate = () => {
            form.value = emptyForm();
            proposalChecklist.value = {};
            createError.value = "";
            glAccountOptions.value = [];
            createOpen.value = true;
            void loadMerchants();
        };

        const onMerchantChanged = (value: string) => {
            form.value.merchantId = value ?? "";
            form.value.targetGlAccountId = "";
            void loadGlAccounts(form.value.merchantId);
        };

        onMounted(() => {
            // Transactions "Create refund / adjustment" deep link prefills the draft.
            const attemptId = typeof route.query.attemptId === "string" ? route.query.attemptId.trim() : "";
            const merchantId = typeof route.query.merchantId === "string" ? route.query.merchantId.trim() : "";
            if (!attemptId) return;
            openCreate();
            if (merchantId) {
                form.value.merchantId = merchantId;
                void loadGlAccounts(merchantId);
            }
            form.value.sourceAttemptId = attemptId;
        });

        const submit = async () => {
            createError.value = "";
            const amount = form.value.amount.trim();
            if (!/^\d{1,14}(\.\d{1,4})?$/.test(amount)) {
                showSnackBar({ type: "warning", message: t("Amount must be a decimal with up to 4 places") });
                return;
            }
            if (form.value.reason.trim().length < 2) {
                showSnackBar({ type: "warning", message: t("Reason is required") });
                return;
            }
            if (!proposalChecklistComplete.value) {
                showSnackBar({ type: "warning", message: t("Complete all proposal checklist items before drafting") });
                return;
            }
            if (!(await proposeSafeguard.confirm())) return;
            actionLoading.value = true;
            try {
                const response = await api.post(urlsMap.adjustmentsList, {
                    type: form.value.type,
                    amount,
                    targetGlAccountId: form.value.targetGlAccountId,
                    reason: form.value.reason.trim(),
                    reverseCommission: form.value.reverseCommission,
                    ...(form.value.sourceAttemptId.trim() ? { attemptId: form.value.sourceAttemptId.trim() } : {}),
                    ...(form.value.disputeId.trim() ? { disputeId: form.value.disputeId.trim() } : {}),
                    ...(form.value.externalDisputeRef.trim()
                        ? { externalDisputeRef: form.value.externalDisputeRef.trim() }
                        : {}),
                    checklist: ADJUSTMENT_CHECKS.filter((check) => proposalChecklist.value[check.key]).map(
                        (check) => check.key,
                    ),
                });
                const payload = response.data?.data ?? response.data ?? {};
                createOpen.value = false;
                showSnackBar({
                    type: "success",
                    message: payload.approvalRequestId
                        ? `${t("Adjustment draft created")} · ${t("Approval request")} ${String(payload.approvalRequestId).slice(0, 8)}`
                        : t("Adjustment draft created"),
                });
                refreshAll();
            } catch (error) {
                createError.value = extractApiErrorMessage(error);
                showSnackBar({ type: "error", message: extractApiErrorMessage(error) });
            } finally {
                actionLoading.value = false;
            }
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
                const response = await api.get(urlsMap.adjustmentsExport, {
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
                const rowsData = (payload.adjustments ?? []) as Adjustment[];
                if (rowsData.length === 0) {
                    showSnackBar({ type: "warning", message: t("No adjustments match the current filters.") });
                    return;
                }
                const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
                const columns = [
                    "id",
                    "type",
                    "state",
                    "amount",
                    "currency",
                    "merchant",
                    "reason",
                    "sourceAttemptReference",
                    "disputeReference",
                    "approvalState",
                    "journalEntryId",
                    "createdAt",
                ];
                const lines = [
                    columns.map(escape).join(","),
                    ...rowsData.map((row) =>
                        [
                            row.id,
                            row.type,
                            row.state,
                            row.amount,
                            row.currency,
                            row.merchantName || row.merchantId || "",
                            row.reason,
                            row.sourceAttemptReference ?? "",
                            row.disputeReference ?? "",
                            row.approvalState ?? "",
                            row.journalEntryId ?? "",
                            row.createdAt,
                        ]
                            .map(escape)
                            .join(","),
                    ),
                ];
                await xlsxUIPipeline.downloadXlsxFromCsvLines({
                    title: `adjustments-${new Date().toISOString().slice(0, 10)}.xlsx`,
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
                const response = await api.get(urlsMap.adjustmentsSummaryExport, {
                    params: {
                        checklist: SUMMARY_EXPORT_CHECKS.filter((check) => summaryExportChecklist.value[check.key])
                            .map((check) => check.key)
                            .join(","),
                    },
                });
                const snapshot = (response.data?.data ?? response.data ?? {}) as AdjustmentSummary;
                const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
                const rows: Array<[string, unknown]> = [
                    ["total_open", snapshot.totalOpen],
                    ["open_amount", snapshot.openAmount],
                    ["executed_count", snapshot.executedCount],
                    ["executed_amount", snapshot.executedAmount],
                ];
                for (const [state, count] of Object.entries(snapshot.byState ?? {})) {
                    rows.push([`state.${state}.count`, count]);
                    rows.push([`state.${state}.amount`, snapshot.amountByState?.[state] ?? "0"]);
                }
                for (const [type, count] of Object.entries(snapshot.byType ?? {})) {
                    rows.push([`type.${type}.count`, count]);
                    rows.push([`type.${type}.amount`, snapshot.amountByType?.[type] ?? "0"]);
                }
                const lines = ["metric,value", ...rows.map(([key, value]) => `${escape(key)},${escape(value)}`)];
                await xlsxUIPipeline.downloadXlsxFromCsvLines({
                    title: `adjustment-summary-${new Date().toISOString().slice(0, 10)}.xlsx`,
                    lines,
                });
                showSnackBar({ type: "success", message: t("Adjustment summary exported") });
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
                    label: t("Open adjustments"),
                    value: String(data.totalOpen),
                    badge: data.totalOpen > 0 ? t("Open") : t("Clear"),
                    badgeTone: data.totalOpen > 0 ? "warning" : "success",
                },
                { key: "openAmount", label: t("Open amount"), moneyAmount: data.openAmount, currency: "LYD" },
                {
                    key: "executed",
                    label: t("Executed"),
                    value: String(data.executedCount),
                    badge: t("Executed"),
                    badgeTone: "success",
                },
                { key: "executedAmount", label: t("Executed amount"), moneyAmount: data.executedAmount, currency: "LYD" },
            ];
        });

        const headers = computed<TableHeader<Adjustment>[]>(() => [
            {
                key: "type",
                label: "Type",
                sortKey: "type",
                value: (row) => row.type,
                Value: ({ row }) => (
                    <div style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        <span style={{ fontSize: "12.5px", fontWeight: 600 }}>{formatHumanStatus(row.type)}</span>
                        <span style={{ fontSize: "10.5px", color: "var(--pg-ink-muted)" }}>
                            {row.draftedBySystem ? t("System draft") : t("Manual draft")}
                        </span>
                    </div>
                ),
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
                key: "amount",
                label: "Amount",
                sortKey: "amount",
                money: true,
                value: (row) => row.amount,
                Value: ({ row }) => <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" />,
            },
            {
                key: "merchant",
                label: "Merchant",
                value: (row) => row.merchantName,
                Value: ({ row }) => (
                    <div style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        <span style={{ fontSize: "12.5px" }}>{row.merchantName || "—"}</span>
                        <MonoRef value={row.merchantId ?? ""} truncate={14} />
                    </div>
                ),
            },
            {
                key: "source",
                label: "Source",
                value: (row) => `${row.sourceAttemptReference ?? ""} ${row.disputeReference ?? ""}`,
                Value: ({ row }) => (
                    <div style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        {row.sourceAttemptReference ? <MonoRef value={row.sourceAttemptReference} truncate={16} /> : null}
                        {row.disputeReference ? <MonoRef value={row.disputeReference} truncate={16} /> : null}
                        {!row.sourceAttemptReference && !row.disputeReference && (
                            <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                        )}
                    </div>
                ),
            },
            {
                key: "reason",
                label: "Reason",
                value: (row) => row.reason,
                Value: ({ row }) => (
                    <span title={row.reason} style={{ display: "inline-block", maxWidth: "240px", overflow: "hidden", textOverflow: "ellipsis", verticalAlign: "bottom" }}>
                        {row.reason || "—"}
                    </span>
                ),
            },
            {
                key: "approval",
                label: "Approval",
                headerTooltip: "The maker-checker request that must approve this adjustment before money moves.",
                value: (row) => row.approvalState ?? "",
                Value: ({ row }) =>
                    row.approvalState ? (
                        <StatusBadge
                            status={row.approvalState}
                            label={formatHumanStatus(row.approvalState)}
                            toneOverride={toBadgeTone(row.approvalState)}
                        />
                    ) : (
                        <span style={{ color: "var(--pg-ink-faint)" }}>—</span>
                    ),
            },
            {
                key: "createdAt",
                label: "Created",
                sortKey: "createdAt",
                value: (row) => row.createdAt,
                Value: ({ row }) => <span class="pg-tabular">{formatDateTime(row.createdAt)}</span>,
            },
            {
                key: "actions",
                label: "Review",
                sortable: false,
                Value: ({ row }) => (
                    <TableRowActions
                        primaryAction={{
                            label: t("Review"),
                            icon: "mdi-cash-check",
                            onClick: () =>
                                void router.push({
                                    name: relatedRouteName(route, "AdjustmentDetail"),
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
                        title={t("Adjustments")}
                        subtitle={t("Draft and review adjustments under maker-checker governance. Every adjustment requires independent finance approval before execution.")}
                        badge={t("Four-Eyes Required")}
                        badgeTone="warning"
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
                        <PgButton variant="primary" prependIcon="mdi-plus" onClick={openCreate}>
                            {t("Propose")}
                        </PgButton>
                    </PageHeader>

                    <PgAlert tone="info">
                        {t("Every adjustment is a draft plus an approval request. Money moves only after a different finance checker approves it.")}
                    </PgAlert>

                    {summary.value && (
                        <SummaryExportCard
                            title={t("Adjustment health")}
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
                                {Object.entries(summary.value.byType ?? {}).map(([type, count]) => (
                                    <StatusBadge key={type} status={type} label={`${type}: ${count}`} toneOverride="neutral" />
                                ))}
                            </div>
                        </SummaryExportCard>
                    )}

                    <SegmentedTabs
                        modelValue={activeView.value}
                        ariaLabel={t("Adjustment views")}
                        onUpdate:modelValue={(value: string) => void setView(value as AdjustmentView)}
                        tabs={[
                            { value: "open", label: t("Open") },
                            { value: "executed", label: t("Executed") },
                            { value: "all", label: t("All") },
                        ]}
                    />

                    <PgApiTable<Adjustment>
                        key={`adjustments-${activeView.value}`}
                        title={t("Adjustment queue")}
                        endpoint={urlsMap.adjustmentsList}
                        headers={headers.value}
                        filters={filterDefinitions.value}
                        filterValues={viewFilters(activeView.value)}
                        filterTotal={total.value}
                        defaultSort={{ key: "createdAt", direction: "desc" }}
                        defaultPageSize={20}
                        pageSizeOptions={[10, 20, 50]}
                        xlsx={false}
                        apiDataExtractor={(payload: any) => (payload?.adjustments ?? payload?.rows ?? []) as Adjustment[]}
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
                        emptyTitle={t("No adjustments found")}
                        emptyDescription={t("Adjust the filters or switch views to see adjustment records.")}
                    />
                </PgStack>

                <FormModal
                    modelValue={exportOpen.value}
                    onUpdate:modelValue={(value: boolean) => (exportOpen.value = value)}
                    title={t("Export adjustments")}
                    size="md"
                    loading={exportLoading.value}
                    submitLabel={t("Export")}
                    onSubmit={() => void exportExcel()}
                >
                    <PgAlert tone="warning">
                        {t("The export contains adjustment amounts, approval states and dispute links. Handle it as confidential financial evidence.")}
                    </PgAlert>
                    <FormChecklist
                        checks={[...EXPORT_CHECKS]}
                        modelValue={exportChecklist.value}
                        onUpdate:modelValue={(value: Record<string, boolean>) => (exportChecklist.value = value)}
                        show={showChecklists}
                        title={t("Adjustment export checklist")}
                        complete={exportChecklistComplete.value}
                        incompleteMessage={t("Complete all export checklist items before exporting")}
                    />
                </FormModal>

                <FormModal
                    modelValue={createOpen.value}
                    onUpdate:modelValue={(value: boolean) => (createOpen.value = value)}
                    title={t("Propose adjustment")}
                    size="md"
                    loading={actionLoading.value}
                    errorMessage={createError.value}
                    submitLabel={t("Create draft")}
                    onSubmit={() => void submit()}
                >
                    <PgAlert tone="info">
                        {t("The draft creates an approval request. The adjustment does not execute until a different finance checker approves it.")}
                    </PgAlert>
                    <SectionFields title={t("Adjustment details")}>
                        <FormField label={t("Adjustment type")} required sensitiveMakerChecker>
                            <PgAutocomplete
                                items={ADJUSTMENT_TYPES.map((value) => ({ title: value, value }))}
                                modelValue={form.value.type}
                                onUpdate:modelValue={(value: string) => (form.value.type = value)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Amount")} required sensitiveMakerChecker>
                            <PgTextField
                                modelValue={form.value.amount}
                                onUpdate:modelValue={(value: string) => (form.value.amount = value)}
                                placeholder="0.0000"
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Merchant")} required sensitiveMakerChecker>
                            <PgAutocomplete
                                items={merchantOptions.value}
                                itemTitle="title"
                                itemValue="value"
                                modelValue={form.value.merchantId}
                                onUpdate:modelValue={(value: string | null) => onMerchantChanged(value ?? "")}
                                hideDetails
                            />
                        </FormField>
                        <FormField
                            label={t("Target merchant wallet account")}
                            hint={
                                form.value.merchantId
                                    ? t("Select the merchant wallet GL account")
                                    : t("Choose a merchant first")
                            }
                            required
                            sensitiveMakerChecker
                        >
                            <PgAutocomplete
                                items={glAccountOptions.value}
                                itemTitle="title"
                                itemValue="value"
                                modelValue={form.value.targetGlAccountId}
                                onUpdate:modelValue={(value: string | null) => (form.value.targetGlAccountId = value ?? "")}
                                disabled={!form.value.merchantId}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Reason")} required sensitiveMakerChecker>
                            <PgTextField
                                modelValue={form.value.reason}
                                onUpdate:modelValue={(value: string) => (form.value.reason = value)}
                                hideDetails
                            />
                        </FormField>
                    </SectionFields>
                    <SectionFields title={t("Source references")}>
                        <FormField label={t("Source attempt ID (optional)")} sensitiveMakerChecker>
                            <PgTextField
                                modelValue={form.value.sourceAttemptId}
                                onUpdate:modelValue={(value: string) => (form.value.sourceAttemptId = value)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("Dispute ID (optional)")} sensitiveMakerChecker>
                            <PgTextField
                                modelValue={form.value.disputeId}
                                onUpdate:modelValue={(value: string) => (form.value.disputeId = value)}
                                hideDetails
                            />
                        </FormField>
                        <FormField label={t("External dispute reference (optional)")} sensitiveMakerChecker>
                            <PgTextField
                                modelValue={form.value.externalDisputeRef}
                                onUpdate:modelValue={(value: string) => (form.value.externalDisputeRef = value)}
                                hideDetails
                            />
                        </FormField>
                    </SectionFields>
                    <FormChecklist
                        checks={[...ADJUSTMENT_CHECKS]}
                        modelValue={proposalChecklist.value}
                        onUpdate:modelValue={(value: Record<string, boolean>) => (proposalChecklist.value = value)}
                        show={showChecklists}
                        title={t("Proposal checklist")}
                        complete={proposalChecklistComplete.value}
                        incompleteMessage={t("Complete all proposal checklist items before drafting")}
                    />
                    <FormField label={t("Reverse commission")} sensitiveMakerChecker>
                        <PgSwitch
                            modelValue={form.value.reverseCommission}
                            onUpdate:modelValue={(value: unknown) => (form.value.reverseCommission = Boolean(value))}
                            hideDetails
                        />
                    </FormField>
                </FormModal>
            </PgPage>
        );
    },
});

export default AdjustmentsPage;
