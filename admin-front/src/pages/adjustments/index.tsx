import { dc } from "@/utils/dc";
import { computed, onMounted, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { areChecklistsVisible } from "@/constants/env";
import { useRoute, useRouter } from "vue-router";
import {PgAlert, PgAutocomplete, PgButton, PgSpinner, PgSwitch, PgTextField, PgTextarea, PgStack} from "@pg/ui";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {ThemedText} from "@pg/ui";
import {statusTone} from "@pg/ui";
import {ApiTable} from "@pg/ui";
import {TableRowActions} from "@pg/ui";
import {TableFilters} from "@pg/ui";
import {buildFilterQuery, type FilterValues} from "@pg/ui";
import { tableRegistry } from "@/tables/tableRegistry";
import type { TableHeader } from "@pg/ui";
import { api } from "@/state/api";
import { hasOneOfAuthorities } from "@/state/user";
import { useOpenQuery } from "@/composables/useOpenQuery";
import { urlsMap } from "@/constants/urlsMap";
import { xlsxUIPipeline } from "@/utils/xlsx";
import Decimal from "decimal.js";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { formatMoney as formatDecimalMoney } from "@/utils/money";
import { showSnackBar } from "@/utils/snackBar";
import { useSafeguard } from "@/components/guide/useSafeguard";
import { loadCards } from "@/content/guide";

import {FormModal} from "@pg/ui";
import {FormField} from "@pg/ui";
import {FormChecklist} from "@pg/ui";
import {SummaryExportCard} from "@pg/ui";
import {MoneyDisplay} from "@pg/ui";
import type { MetricItem } from "@pg/ui";
import {SegmentedTabs} from "@pg/ui";
import {SlideOverDrawer} from "@pg/ui";
import {MonoRef} from "@pg/ui";
import {DescriptionList} from "@pg/ui";
import {StatusBadge, type BadgeTone} from "@pg/ui";
import {SectionFields} from "@pg/ui";
import { LedgerRefLink } from "@/components/ledger/LedgerRefLink";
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

type AdjustmentDetail = Adjustment & {
    disputeAmount: string | null;
    disputeOpenedAt: string | null;
    journalEntry: { id: string; refType: string; refId: string; description: string } | null;
    approval: {
        id: string;
        state: string;
        makerUserId: string;
        checkerUserId: string | null;
        rejectionReason: string | null;
        createdAt: string;
    } | null;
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

const REVERSE_CHECKS = [
    { key: "ORIGINAL_ENTRY_VERIFIED", label: "Executed journal entry verified" },
    { key: "WALLET_BALANCE_REVIEWED", label: "Merchant wallet impact reviewed" },
    { key: "REASON_DOCUMENTED", label: "Reversal reason documented" },
    { key: "REVERSAL_AUTHORIZED", label: "Four-eyes reversal confirmed" },
] as const;

const OPEN_STATES = ["DRAFT", "PENDING_REVIEW", "APPROVED", "EXECUTING"];
const EXECUTED_STATES = ["EXECUTED"];

const badgeTone = (value: string): BadgeTone => {
    const tone = statusTone(value);
    return tone === "error" ? "danger" : tone === "primary" ? "info" : tone;
};
const formatDateTime = (value: string | null | undefined): string => {
    if (!value) return "—";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return "—";
    return new Intl.DateTimeFormat(undefined, { year: "numeric", month: "short", day: "2-digit", hour: "2-digit", minute: "2-digit" }).format(date);
};

const formatMoney = (value: string | null | undefined, currency = "LYD"): string => {
    if (value === null || value === undefined || value === "") return "—";
    try {
        return formatDecimalMoney(new Decimal(value), { currency, precision: 4 });
    } catch {
        return String(value);
    }
};

/** Safeguard cards are optional content: only open the dialog when the card exists. */
const hasSafeguardCard = async (id: string): Promise<boolean> => {
    const cards = await loadCards().catch(() => []);
    return cards.some((card) => card.id === id);
};

const REVERSIBLE_TYPES = ["MANUAL_CREDIT", "MANUAL_DEBIT", "CASHOUT_SUBTRACTION", "CHARGEBACK", "REFUND"];

const emptyForm = () => ({
    type: "MANUAL_CREDIT",
    amount: "",
    merchantId: "",
    targetGlAccountId: "",
    reason: "",
    sourceAttemptId: "",
    disputeId: "",
    externalDisputeRef: "",
    reverseCommission: true,
});

const AdjustmentsPage = dc(() => {
    const { t } = useLocale();
    const showChecklists = areChecklistsVisible();
    const router = useRouter();
    const rows = ref<Adjustment[]>([]);
    const total = ref(0);
    const summary = ref<AdjustmentSummary | null>(null);
    const search = ref<string | null>(null);
    const activeView = ref<AdjustmentView>("open");
    const filters = ref<FilterValues>({ state: [...OPEN_STATES] });
    const pageSize = ref(20);
    const refreshHook = ref<{
        reset: () => void;
        refresh: (props: { queryParams?: Record<string, unknown>; nextSkip?: number }) => Promise<void>;
        refreshAsIs: () => void;
    } | null>(null);
    let filterTimer: ReturnType<typeof setTimeout> | undefined;

    const detailsOpen = ref(false);
    const selected = ref<AdjustmentDetail | null>(null);
    const detailLoading = ref(false);

    const createOpen = ref(false);
    const form = ref(emptyForm());
    const actionLoading = ref(false);
    const createError = ref("");
    const proposalChecklist = ref<Record<string, boolean>>({});
    const reverseOpen = ref(false);
    const reverseReason = ref("");
    const reverseError = ref("");
    const reverseChecklist = ref<Record<string, boolean>>({});
    const reverseSaving = ref(false);
    const canWriteFinance = computed(() => hasOneOfAuthorities(["finance:write"]));
    // Mirrors the core reversal guard: unsupported types (and CORRECTION outside a merchant wallet) return 409.
    const canReverseSelected = computed(() => {
        const row = selected.value;
        if (!row || row.state !== "EXECUTED") return false;
        if (row.type === "CORRECTION") return row.targetAccountType === "MERCHANT_WALLET";
        return REVERSIBLE_TYPES.includes(row.type);
    });
    const exportLoading = ref(false);
    const exportOpen = ref(false);
    const exportChecklist = ref<Record<string, boolean>>({});
    const exportChecklistComplete = computed(() => !showChecklists || EXPORT_CHECKS.every((check) => exportChecklist.value[check.key] === true));
    const summaryExportLoading = ref(false);
    const summaryExportChecklist = ref<Record<string, boolean>>({});
    const merchantOptions = ref<{ title: string; value: string; subtitle?: string }[]>([]);
    const glAccountOptions = ref<{ title: string; value: string; subtitle?: string }[]>([]);

    const filterDefinitions = computed(() => tableRegistry.Adjustments?.filters ?? []);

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
            const response = await api.get(urlsMap.options("gl-accounts"), { params: { ownerId: merchantId, limit: 100 } });
            const payload = response.data?.data ?? response.data ?? {};
            glAccountOptions.value = payload.items ?? [];
        } catch {
            glAccountOptions.value = [];
        }
    };

    void loadSummary();
    void loadMerchants();

    const onFiltersChanged = (key: string, value: unknown) => {
        filters.value = { ...filters.value, [key]: value };
        if (filterTimer) clearTimeout(filterTimer);
        filterTimer = setTimeout(() => refreshHook.value?.reset(), 300);
    };

    const onFiltersCleared = () => {
        filters.value = activeView.value === "open"
            ? { state: [...OPEN_STATES] }
            : activeView.value === "executed"
              ? { state: [...EXECUTED_STATES] }
              : {};
        refreshHook.value?.reset();
    };

    const setView = (view: AdjustmentView) => {
        activeView.value = view;
        filters.value = view === "open"
            ? { state: [...OPEN_STATES] }
            : view === "executed"
              ? { state: [...EXECUTED_STATES] }
              : {};
        refreshHook.value?.reset();
    };

    const copyAdjustmentSummary = async () => {
        const row = selected.value;
        if (!row) return;
        const summary = {
            id: row.id,
            type: row.type,
            state: row.state,
            amount: row.amount,
            currency: row.currency,
            merchantId: row.merchantId,
            merchantName: row.merchantName,
            reason: row.reason,
            sourceAttemptId: row.sourceAttemptId,
            sourceAttemptReference: row.sourceAttemptReference,
            disputeId: row.disputeId,
            disputeReference: row.disputeReference,
            approvalRequestId: row.approvalRequestId,
            approvalState: row.approvalState,
            journalEntryId: row.journalEntryId,
            createdAt: row.createdAt,
            executedAt: row.executedAt,
        };
        try {
            await navigator.clipboard.writeText(JSON.stringify(summary, null, 2));
            showSnackBar({ type: "success", message: t("Adjustment summary copied") });
        } catch {
            showSnackBar({ type: "error", message: t("Could not copy to the clipboard") });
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
            const response = await api.get(urlsMap.adjustmentsExport, {
                params: {
                    ...(search.value ? { search: search.value } : {}),
                    ...buildFilterQuery(filterDefinitions.value, filters.value),
                    checklist: EXPORT_CHECKS.filter((check) => exportChecklist.value[check.key]).map((check) => check.key).join(","),
                },
            });
            const payload = response.data?.data ?? response.data ?? {};
            const rowsData = (payload.adjustments ?? []) as Adjustment[];
            if (rowsData.length === 0) {
                showSnackBar({ type: "warning", message: t("No adjustments match the current filters.") });
                return;
            }
            const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
            const columns = ["id", "type", "state", "amount", "currency", "merchant", "reason", "sourceAttemptReference", "disputeReference", "approvalState", "journalEntryId", "createdAt"];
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

    const refreshAll = () => {
        refreshHook.value?.refreshAsIs();
        void loadSummary();
    };

    const presentAdjustmentDetail = (detail: AdjustmentDetail) => {
        selected.value = detail;
        detailsOpen.value = true;
        detailLoading.value = false;
    };

    const fetchAdjustmentDetail = async (id: string): Promise<AdjustmentDetail | null> => {
        const response = await api.get(urlsMap.adjustmentDetail(id));
        const payload = response.data?.data ?? response.data ?? {};
        return (payload.adjustment ?? payload) as AdjustmentDetail;
    };

    const openDetails = async (row: Adjustment) => {
        selected.value = {
            ...row,
            disputeAmount: null,
            disputeOpenedAt: null,
            journalEntry: null,
            approval: null,
        };
        detailsOpen.value = true;
        detailLoading.value = true;
        try {
            const detail = await fetchAdjustmentDetail(row.id);
            if (detail) presentAdjustmentDetail(detail);
        } catch (error) {
            detailsOpen.value = false;
            selected.value = null;
            showSnackBar({ type: "error", message: extractApiErrorMessage(error) });
        } finally {
            detailLoading.value = false;
        }
    };

    const { clearOpenQueryParam } = useOpenQuery<AdjustmentDetail>({
        alwaysFetchDetail: true,
        fetchById: fetchAdjustmentDetail,
        onOpenRecord: presentAdjustmentDetail,
        onNotFound: () => showSnackBar({ type: "error", message: t("Adjustment not found.") }),
    });

    const closeDetails = () => {
        detailsOpen.value = false;
        void clearOpenQueryParam();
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

    const route = useRoute();
    onMounted(() => {
        // The Transaction drawer opens this page with the payment already
        // selected. Prefill the create form instead of opening an empty page.
        const attemptId = typeof route.query.attemptId === "string" ? route.query.attemptId.trim() : "";
        const merchantId = typeof route.query.merchantId === "string" ? route.query.merchantId.trim() : "";
        if (!attemptId && !merchantId) return;
        openCreate();
        if (merchantId) {
            form.value.merchantId = merchantId;
            void loadGlAccounts(merchantId);
        }
        if (attemptId) form.value.sourceAttemptId = attemptId;
    });

    const proposalChecklistComplete = computed(() => !showChecklists || ADJUSTMENT_CHECKS.every((check) => proposalChecklist.value[check.key] === true));
    const proposeSafeguard = useSafeguard("sg-propose-adjustment");
    const reverseChecklistComplete = computed(() => !showChecklists || REVERSE_CHECKS.every((check) => reverseChecklist.value[check.key] === true));
    const reverseSafeguard = useSafeguard("sg-reverse-adjustment");

    const openReverseModal = () => {
        reverseReason.value = "";
        reverseError.value = "";
        reverseChecklist.value = {};
        reverseOpen.value = true;
    };

    const submitReverse = async () => {
        if (!selected.value || reverseSaving.value) return;
        reverseError.value = "";
        if (reverseReason.value.trim().length < 2) {
            reverseError.value = t("Reversal reason is required");
            return;
        }
        if (!reverseChecklistComplete.value) {
            reverseError.value = t("Complete all reversal checklist items before submitting");
            return;
        }
        // The Guide card may not be deployed yet: the inline checklist stays the fallback.
        if (showChecklists && (await hasSafeguardCard("sg-reverse-adjustment")) && !(await reverseSafeguard.confirm())) return;
        reverseSaving.value = true;
        try {
            const response = await api.post(urlsMap.adjustmentReverse(selected.value.id), {
                reason: reverseReason.value.trim(),
                checklist: REVERSE_CHECKS.filter((check) => reverseChecklist.value[check.key]).map((check) => check.key),
            });
            const payload = response.data?.data ?? response.data ?? {};
            reverseOpen.value = false;
            closeDetails();
            showSnackBar({
                type: "success",
                message: payload.approvalRequestId
                    ? `${t("Adjustment reversal proposed")} · ${String(payload.approvalRequestId).slice(0, 8)}`
                    : t("Adjustment reversal proposed"),
            });
            refreshAll();
        } catch (error) {
            reverseError.value = extractApiErrorMessage(error);
        } finally {
            reverseSaving.value = false;
        }
    };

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
                ...(form.value.externalDisputeRef.trim() ? { externalDisputeRef: form.value.externalDisputeRef.trim() } : {}),
                checklist: ADJUSTMENT_CHECKS.filter((check) => proposalChecklist.value[check.key]).map((check) => check.key),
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

    const summaryExportChecklistComplete = computed(() => !showChecklists || SUMMARY_EXPORT_CHECKS.every((check) => summaryExportChecklist.value[check.key] === true));

    const exportSummary = async () => {
        if (summaryExportLoading.value) return;
        if (!summaryExportChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all summary export checklist items before exporting") });
            return;
        }
        summaryExportLoading.value = true;
        try {
            const response = await api.get(urlsMap.adjustmentsSummaryExport, {
                params: { checklist: SUMMARY_EXPORT_CHECKS.filter((check) => summaryExportChecklist.value[check.key]).map((check) => check.key).join(",") },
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
            { key: "open", label: t("Open adjustments"), value: String(data.totalOpen), badge: data.totalOpen > 0 ? t("Open") : t("Clear"), badgeTone: data.totalOpen > 0 ? "warning" : "success" },
            { key: "openAmount", label: t("Open amount"), moneyAmount: data.openAmount, currency: "LYD" },
            { key: "executed", label: t("Executed"), value: String(data.executedCount), badge: t("Executed"), badgeTone: "success" },
            { key: "executedAmount", label: t("Executed amount"), moneyAmount: data.executedAmount, currency: "LYD" },
        ];
    });

    const headers = computed<TableHeader<Adjustment>[]>(() => [
        {
            key: "type",
            label: "Type",
            sortKey: "type",
            value: (row) => row.type,
            Value: ({ row }: { row: Adjustment }) => (
                <ThemedView style={{ gap: "2px" }}>
                    <ThemedText style={{ fontSize: "12px", fontWeight: 600 }}>{row.type}</ThemedText>
                    <ThemedText style={{ fontSize: "10px", opacity: 0.55 }}>{row.draftedBySystem ? t("System draft") : t("Manual draft")}</ThemedText>
                </ThemedView>
            ),
        },
        {
            key: "state",
            label: "State",
            sortKey: "state",
            value: (row) => row.state,
            Value: ({ row }: { row: Adjustment }) => <StatusBadge status={row.state} toneOverride={badgeTone(row.state)} />,
        },
        {
            key: "amount",
            label: "Amount",
            sortKey: "amount",
            value: (row) => row.amount,
            Value: ({ row }: { row: Adjustment }) => <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" />,
        },
        {
            key: "merchant",
            label: "Merchant",
            value: (row) => row.merchantName,
            Value: ({ row }: { row: Adjustment }) => (
                <ThemedView style={{ gap: "2px" }}>
                    <ThemedText style={{ fontSize: "12px" }}>{row.merchantName || "—"}</ThemedText>
                    <MonoRef value={row.merchantId ?? ""} />
                </ThemedView>
            ),
        },
        {
            key: "source",
            label: "Source",
            value: (row) => `${row.sourceAttemptReference ?? ""} ${row.disputeReference ?? ""}`,
            Value: ({ row }: { row: Adjustment }) => (
                <ThemedView style={{ gap: "2px" }}>
                    {row.sourceAttemptReference ? <MonoRef value={row.sourceAttemptReference} /> : <ThemedText style={{ fontSize: "10px", opacity: 0.55 }}>—</ThemedText>}
                    {row.disputeReference ? <MonoRef value={row.disputeReference} /> : <ThemedText style={{ fontSize: "10px", opacity: 0.55 }}>—</ThemedText>}
                </ThemedView>
            ),
        },
        {
            key: "reason",
            label: "Reason",
            value: (row) => row.reason,
        },
        {
            key: "approval",
            label: "Approval",
            headerTooltip: "The maker-checker request that must approve this adjustment before money moves.",
            value: (row) => row.approvalState ?? "",
            Value: ({ row }: { row: Adjustment }) => row.approvalState
                ? <StatusBadge status={row.approvalState} toneOverride={badgeTone(row.approvalState)} />
                : <ThemedText style={{ opacity: 0.55 }}>—</ThemedText>,
        },
        {
            key: "createdAt",
            label: "Created",
            sortKey: "createdAt",
            value: (row) => row.createdAt,
            Value: ({ row }: { row: Adjustment }) => <ThemedText style={{ fontSize: "11px" }}>{formatDateTime(row.createdAt)}</ThemedText>,
        },
        {
            key: "actions",
            label: "Review",
            sortable: false,
            Value: ({ row }: { row: Adjustment }) => (
                <TableRowActions
                    primaryAction={{
                        label: t("Review"),
                        icon: "mdi-cash-check",
                        onClick: () => void openDetails(row),
                    }}
                />
            ),
        },
    ]);

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("Adjustments")} subtitle={t("Draft and review adjustments under maker-checker governance. Every adjustment requires independent finance approval before execution.")} badge={t("Four-Eyes Required")} badgeTone="warning">
                        <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap" }}>
                            <PgButton variant="tonal" prependIcon="mdi-refresh" onClick={refreshAll}>{t("Refresh")}</PgButton>
                            <PgButton variant="tonal" prependIcon="mdi-download" loading={exportLoading.value} onClick={() => { exportChecklist.value = {}; exportOpen.value = true; }}>{t("Export Excel")}</PgButton>
                            <PgButton color="primary" prependIcon="mdi-plus" onClick={openCreate}>{t("Propose")}</PgButton>
                        </ThemedView>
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
                        showChecklists={showChecklists}
                        checklistComplete={summaryExportChecklistComplete.value}
                        exportLoading={summaryExportLoading.value}
                        exportDisabled={!summaryExportChecklistComplete.value}
                        exportLabel={t("Export summary")}
                        onExport={() => void exportSummary()}
                    >
                        <ThemedView style={{ flexDirection: "row", gap: "6px", flexWrap: "wrap" }}>
                            {Object.entries(summary.value.byState ?? {}).map(([state, count]) => (
                                <StatusBadge key={state} status={state} label={`${state}: ${count}`} toneOverride={badgeTone(state)} />
                            ))}
                            {Object.entries(summary.value.byType ?? {}).map(([type, count]) => (
                                <StatusBadge key={type} status={type} label={`${type}: ${count}`} toneOverride="neutral" />
                            ))}
                        </ThemedView>
                    </SummaryExportCard>
                )}

                <SegmentedTabs
                    modelValue={activeView.value}
                    onUpdate:modelValue={(value: string) => setView(value as AdjustmentView)}
                    tabs={[
                        { value: "open", label: t("Open") },
                        { value: "executed", label: t("Executed") },
                        { value: "all", label: t("All") },
                    ]}
                />

                <ApiTable<Adjustment>
                    title={t("Adjustment queue")}
                    url={urlsMap.adjustmentsList}
                    localSearch={false}
                    xlsx={false}
                    showNumber={true}
                    numberOfItemsPerPage={pageSize.value}
                    numberOfItemsPerPageChoices={[
                        { label: "10", value: 10 },
                        { label: "20", value: 20 },
                        { label: "50", value: 50 },
                    ]}
                    setNumberOfItemsPerPage={(value) => (pageSize.value = value)}
                    searchValue={search.value}
                    setSearchValue={(value) => (search.value = value)}
                    headers={headers.value}
                    rowColor={(row) => (row.state === "PENDING_REVIEW" ? "var(--pg-status-warning-dot)" : row.state === "EXECUTING" ? "var(--pg-status-info-dot)" : row.state === "REJECTED" ? "var(--pg-status-danger-dot)" : undefined)}
                    apiDataExtractor={(data) => {
                        const payload = data as { adjustments?: Adjustment[]; rows?: Adjustment[] };
                        return payload.adjustments ?? payload.rows ?? [];
                    }}
                    apiTotalExtractor={(data) => Number((data as { total?: number }).total ?? 0)}
                    onData={(nextRows, nextTotal) => {
                        rows.value = nextRows;
                        total.value = nextTotal;
                    }}
                    setRefreshHook={(hook) => {
                        refreshHook.value = hook as typeof refreshHook.value;
                    }}
                    clearRefreshHook={() => {
                        refreshHook.value = null;
                    }}
                    onRefresh={(table, refresh) => {
                        void refresh({
                            queryParams: {
                                page: table.page,
                                pageSize: pageSize.value,
                                ...(search.value ? { search: search.value } : {}),
                                ...buildFilterQuery(filterDefinitions.value, filters.value),
                                ...(table.sortKey ? { sortKey: table.sortKey, sortDirection: table.sortDirection } : {}),
                            },
                        });
                    }}
                    TopSlot={() => (
                        <TableFilters
                            filters={filterDefinitions.value}
                            values={filters.value}
                            total={total.value}
                            onChange={onFiltersChanged}
                            onClear={onFiltersCleared}
                        />
                    )}
                />
            </PgStack>

            <SlideOverDrawer
                modelValue={detailsOpen.value}
                onUpdate:modelValue={(value: boolean) => {
                    detailsOpen.value = value;
                    if (!value) void clearOpenQueryParam();
                }}
                title={[selected.value?.type, "·", formatMoney(selected.value?.amount, selected.value?.currency)].filter(Boolean).join(" · ")}
                subtitle={selected.value ? selected.value.merchantName || selected.value.merchantId || "" : ""}
                width={880}
                v-slots={{
                    footer: () => (
                        <>
                            {selected.value && canWriteFinance.value && canReverseSelected.value && (
                                <PgButton color="warning" variant="tonal" prependIcon="mdi-restore" onClick={openReverseModal}>
                                    {t("Reverse adjustment")}
                                </PgButton>
                            )}
                            {selected.value && <PgButton variant="tonal" prependIcon="mdi-content-copy" onClick={() => void copyAdjustmentSummary()}>{t("Copy summary")}</PgButton>}
                            <PgButton variant="text" onClick={closeDetails}>{t("Close")}</PgButton>
                        </>
                    ),
                }}
            >
                {detailLoading.value || !selected.value ? (
                    <ThemedView style={{ alignItems: "center", justifyContent: "center", minHeight: "280px", gap: "12px" }}>
                        <PgSpinner indeterminate size={52} color="primary" />
                        <ThemedText style={{ opacity: 0.65 }}>{t("Loading adjustment")}</ThemedText>
                    </ThemedView>
                ) : (
                    <>
                        <ThemedView style={{ flexDirection: "row", justifyContent: "space-between", gap: "10px", flexWrap: "wrap", marginBottom: "16px" }}>
                            <MoneyDisplay amount={selected.value.amount} currency={selected.value.currency} size="lg" colorSign />
                            <ThemedView style={{ flexDirection: "row", gap: "6px", alignItems: "center", flexWrap: "wrap" }}>
                                <StatusBadge status={selected.value.state} toneOverride={badgeTone(selected.value.state)} />
                                {selected.value.approvalState && <StatusBadge status={selected.value.approvalState} label={`approval ${selected.value.approvalState}`} toneOverride={badgeTone(selected.value.approvalState)} />}
                                {selected.value.draftedBySystem && <StatusBadge status="SYSTEM_DRAFT" label={t("System draft")} toneOverride="info" />}
                            </ThemedView>
                        </ThemedView>

                        <ThemedView style={{ display: "flex", flexDirection: "column", gap: "18px" }}>
                            <ThemedView style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
                                <ThemedText type="defaultSemiBold" style={{ fontSize: "13px" }}>{t("Adjustment context")}</ThemedText>
                                <DescriptionList items={[
                                    { label: t("Merchant"), value: selected.value.merchantName || "—" },
                                    { label: t("Source attempt"), value: selected.value.sourceAttemptId ? <PgButton variant="text" size="small" onClick={() => selected.value?.sourceAttemptId && void router.push({ name: "PaymentAttemptDetail", params: { id: selected.value.sourceAttemptId } })}>{selected.value.sourceAttemptReference || selected.value.sourceAttemptId}</PgButton> : selected.value.sourceAttemptReference || "—" },
                                    { label: t("Attempt status"), value: selected.value.sourceAttemptStatus || "—" },
                                    { label: t("Dispute"), value: <MonoRef value={selected.value.disputeReference || selected.value.disputeId || ""} /> },
                                    { label: t("Dispute status"), value: selected.value.disputeStatus || "—" },
                                    { label: t("Dispute amount"), value: <MoneyDisplay amount={selected.value.disputeAmount} currency={selected.value.currency} size="sm" colorSign /> },
                                    { label: t("Target account"), value: `${selected.value.targetAccountType || "—"} · ${selected.value.currency}` },
                                    { label: t("Reverse commission"), value: selected.value.reverseCommission ? t("Yes") : t("No") },
                                    { label: t("Reason"), value: selected.value.reason },
                                    { label: t("Created"), value: formatDateTime(selected.value.createdAt) },
                                    { label: t("Executed"), value: formatDateTime(selected.value.executedAt) },
                                ]} />
                                {selected.value.merchantId && (
                                    <PgButton size="small" variant="text" prependIcon="mdi-open-in-new" onClick={() => void router.push({ name: "MerchantDetail", params: { id: selected.value?.merchantId ?? "" } })}>{t("Open merchant")}</PgButton>
                                )}
                            </ThemedView>

                            <ThemedView style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
                                <ThemedText type="defaultSemiBold" style={{ fontSize: "13px" }}>{t("Approval and ledger")}</ThemedText>
                                <DescriptionList items={[
                                    { label: t("Approval request"), value: <MonoRef value={selected.value.approvalRequestId ?? ""} /> },
                                    { label: t("Approval state"), value: selected.value.approvalState || "—" },
                                    { label: t("Checker"), value: selected.value.approval?.checkerUserId || selected.value.checkerUserId || "—" },
                                    { label: t("Rejection reason"), value: selected.value.approval?.rejectionReason || "—" },
                                    { label: t("Journal entry"), value: <LedgerRefLink value={selected.value.journalEntryId ?? ""} truncate={22} label={t("Open journal entry")} onOpen={(id: string) => void router.push({ name: "JournalEntryDetail", params: { id } })} /> },
                                    { label: t("Journal type"), value: selected.value.journalEntry?.refType || "—" },
                                    { label: t("Journal reference"), value: <MonoRef value={selected.value.journalEntry?.refId ?? ""} /> },
                                    { label: t("External dispute ref"), value: <MonoRef value={selected.value.externalDisputeRef ?? ""} /> },
                                    { label: t("Provider refund ref"), value: <MonoRef value={selected.value.providerRefundRef ?? ""} /> },
                                ]} />
                                {selected.value.approvalRequestId && (
                                    <PgButton size="small" variant="text" prependIcon="mdi-open-in-new" onClick={() => void router.push({ name: "Approvals" })}>{t("Open approvals")}</PgButton>
                                )}
                            </ThemedView>
                        </ThemedView>
                    </>
                )}
            </SlideOverDrawer>

            <FormModal
                modelValue={exportOpen.value}
                onUpdate:modelValue={(value: boolean) => (exportOpen.value = value)}
                title={t("Export adjustments")}
                size="md"
                loading={exportLoading.value}
                submitLabel={t("Export")}
                onSubmit={() => void exportExcel()}
            >
                <PgAlert tone="warning">{t("The export contains adjustment amounts, approval states and dispute links. Handle it as confidential financial evidence.")}</PgAlert>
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
                        hint={form.value.merchantId ? t("Select the merchant wallet GL account") : t("Choose a merchant first")}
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

            <FormModal
                modelValue={reverseOpen.value}
                onUpdate:modelValue={(value: boolean) => (reverseOpen.value = value)}
                title={t("Reverse executed adjustment")}
                size="md"
                loading={reverseSaving.value}
                errorMessage={reverseError.value}
                submitLabel={t("Propose reversal")}
                onSubmit={() => void submitReverse()}
            >
                <PgAlert tone="warning">
                    {t("This creates an offsetting adjustment draft and sends it to the four-eyes approval queue.")}
                </PgAlert>
                <FormField label={t("Reversal reason")} required sensitiveMakerChecker>
                    <PgTextarea
                        modelValue={reverseReason.value}
                        onUpdate:modelValue={(value: string) => (reverseReason.value = value)}
                        rows={3}
                        hideDetails
                    />
                </FormField>
                <FormChecklist
                    checks={[...REVERSE_CHECKS]}
                    modelValue={reverseChecklist.value}
                    onUpdate:modelValue={(value: Record<string, boolean>) => (reverseChecklist.value = value)}
                    show={showChecklists}
                    title={t("Reversal checklist")}
                    complete={reverseChecklistComplete.value}
                    incompleteMessage={t("Complete all reversal checklist items before submitting")}
                />
            </FormModal>
        </ScreenContainer>
    );
});

export default AdjustmentsPage;
