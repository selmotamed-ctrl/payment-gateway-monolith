import { computed, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { defineComponent } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import {
    DescriptionList,
    EmptyState,
    FormField,
    FormModal,
    MetricStrip,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgAutocomplete,
    PgButton,
    PgPage,
    PgStack,
    PgTable,
    PgTextField,
    PgTextarea,
    StateView,
    StatusBadge,
    SurfaceCard,
    formatHumanStatus,
    type MetricItem,
    type TableHeader,
} from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { hasOneOfAuthorities } from "@/state/user";
import { relatedRouteName } from "@/utils/navigation";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { xlsxUIPipeline } from "@/utils/xlsx";
import { formatDateTime } from "@/components/ledger/format";

type ExposureRow = {
    currency: string;
    openCount: number;
    economicExposure: string;
    projectionDrift: string;
};

type AuditSummary = {
    id: string;
    mode: string;
    status: string;
    complete: boolean;
    cutoffAt: string;
    completedAt: string | null;
    ageSeconds: number;
    paymentsChecked: number;
    journalsChecked: number;
    shardsChecked: number;
    findingsCount: number;
    criticalCount: number;
};

type IntegritySummary = {
    executionPlane: string;
    latestAudit: AuditSummary | null;
    auditFresh: boolean;
    auditComplete: boolean;
    openTotal: number;
    wrongWallets: number;
    missingCredits: number;
    duplicateCredits: number;
    projectionMismatches: number;
    sequenceIssues: number;
    checkpointIssues: number;
    orphanAccounts: number;
    unresolvedHistorical: number;
    pendingCorrections: number;
    corrected: number;
    countsByCode: Record<string, number>;
    exposureByCurrency: ExposureRow[];
};

type IntegrityFinding = {
    id: string;
    findingKey: string;
    code: string;
    severity: string;
    status: string;
    executionPlane: string;
    currency: string | null;
    merchantId: string | null;
    applicationId: string | null;
    walletId: string | null;
    sourceEntityType: string;
    sourceEntityId: string | null;
    sourceReference: string | null;
    journalEntryId: string | null;
    expectedAccountId: string | null;
    actualAccountId: string | null;
    expectedAmount: string | null;
    actualAmount: string | null;
    differenceAmount: string | null;
    confidence: string;
    remediationCategory: string;
    requiresMakerChecker: boolean;
    autoRepairSafe: boolean;
    economicCorrectionRequired: boolean;
    evidenceBlocked: boolean;
    approvalRequestId: string | null;
    correctionJournalEntryId: string | null;
    firstDetectedAt: string | null;
    lastDetectedAt: string | null;
    resolvedAt: string | null;
};

const STATUS_OPTIONS = [
    { title: "All statuses", value: "" },
    { title: "OPEN", value: "OPEN" },
    { title: "CORRECTION_PENDING", value: "CORRECTION_PENDING" },
    { title: "CORRECTED", value: "CORRECTED" },
    { title: "UNRESOLVED", value: "UNRESOLVED" },
    { title: "RESOLVED", value: "RESOLVED" },
];

const SEVERITY_OPTIONS = [
    { title: "All severities", value: "" },
    { title: "P0", value: "P0" },
    { title: "P1", value: "P1" },
    { title: "P2", value: "P2" },
    { title: "INFO", value: "INFO" },
];

const severityTone = (severity: string): "danger" | "warning" | "info" | "neutral" => {
    if (severity === "P0") return "danger";
    if (severity === "P1") return "warning";
    if (severity === "P2") return "info";
    return "neutral";
};

const statusTone = (status: string): "danger" | "warning" | "success" | "neutral" => {
    if (status === "OPEN") return "danger";
    if (status === "CORRECTION_PENDING" || status === "UNRESOLVED") return "warning";
    if (status === "CORRECTED" || status === "RESOLVED") return "success";
    return "neutral";
};

export default defineComponent({
    name: "FinancialIntegrityPage",
    rerender: true,
    setup() {
        const route = useRoute();
        const router = useRouter();
        const { t } = useLocale();
        const canWrite = computed(() => hasOneOfAuthorities(["finance:write"]));

        const summary = ref<IntegritySummary | null>(null);
        const findings = ref<IntegrityFinding[]>([]);
        const total = ref(0);
        const page = ref(1);
        const pageSize = 25;
        const loading = ref(true);
        const error = ref<string | null>(null);
        const auditing = ref(false);
        const exporting = ref(false);

        const statusFilter = ref("OPEN");
        const severityFilter = ref("");
        const currencyFilter = ref("");
        const referenceFilter = ref("");

        const proposeTarget = ref<IntegrityFinding | null>(null);
        const proposeOpen = ref(false);
        const proposeReason = ref("");
        const proposeError = ref("");
        const proposing = ref(false);

        let seq = 0;
        const load = async () => {
            const id = ++seq;
            loading.value = true;
            error.value = null;
            try {
                const params: Record<string, string | number> = {
                    page: page.value,
                    pageSize,
                };
                if (statusFilter.value) params.status = statusFilter.value;
                if (severityFilter.value) params.severity = severityFilter.value;
                if (currencyFilter.value.trim()) params.currency = currencyFilter.value.trim().toUpperCase();
                if (referenceFilter.value.trim()) params.reference = referenceFilter.value.trim();

                const [sumRes, listRes] = await Promise.all([
                    api.get(urlsMap.financeIntegritySummary),
                    api.get(urlsMap.financeIntegrityFindings, { params }),
                ]);
                if (id !== seq) return;
                summary.value = (sumRes.data?.data ?? sumRes.data) as IntegritySummary;
                const listData = (listRes.data?.data ?? listRes.data ?? {}) as {
                    findings?: IntegrityFinding[];
                    total?: number;
                };
                findings.value = listData.findings ?? [];
                total.value = listData.total ?? 0;
            } catch (e) {
                if (id !== seq) return;
                error.value = extractApiErrorMessage(e);
            } finally {
                if (id === seq) loading.value = false;
            }
        };

        watch(
            () => [statusFilter.value, severityFilter.value, route.meta.sandboxMirror],
            () => {
                page.value = 1;
                void load();
            },
            { immediate: true },
        );

        const runAudit = async () => {
            if (!canWrite.value || auditing.value) return;
            auditing.value = true;
            try {
                await api.post(urlsMap.financeIntegrityAudit, { mode: "FULL" });
                showSnackBar({ type: "success", message: t("Read-only audit completed") });
                await load();
            } catch (e) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
            } finally {
                auditing.value = false;
            }
        };

        const openPropose = (finding: IntegrityFinding) => {
            proposeTarget.value = finding;
            proposeReason.value = "";
            proposeError.value = "";
            proposeOpen.value = true;
        };

        const submitProposal = async () => {
            const target = proposeTarget.value;
            if (!target || proposing.value) return;
            const trimmed = proposeReason.value.trim();
            if (trimmed.length < 5) {
                proposeError.value = t("Provide a correction reason of at least 5 characters.");
                return;
            }
            proposing.value = true;
            proposeError.value = "";
            try {
                await api.post(urlsMap.financeIntegrityProposeCorrection(target.id), { reason: trimmed });
                showSnackBar({ type: "success", message: t("Correction proposal submitted for checker approval") });
                proposeOpen.value = false;
                proposeTarget.value = null;
                await load();
            } catch (e) {
                proposeError.value = extractApiErrorMessage(e);
            } finally {
                proposing.value = false;
            }
        };

        const exportFindings = async () => {
            if (exporting.value) return;
            exporting.value = true;
            try {
                const escape = (v: unknown) => `"${String(v ?? "").replaceAll('"', '""')}"`;
                const header = [
                    "severity",
                    "status",
                    "code",
                    "currency",
                    "source_reference",
                    "wallet_id",
                    "journal_entry_id",
                    "expected_account_id",
                    "actual_account_id",
                    "expected_amount",
                    "actual_amount",
                    "difference_amount",
                    "remediation_category",
                    "approval_request_id",
                    "correction_journal_entry_id",
                    "last_detected_at",
                ].join(",");
                const lines = [
                    header,
                    ...findings.value.map((f) =>
                        [
                            f.severity,
                            f.status,
                            f.code,
                            f.currency ?? "",
                            f.sourceReference ?? "",
                            f.walletId ?? "",
                            f.journalEntryId ?? "",
                            f.expectedAccountId ?? "",
                            f.actualAccountId ?? "",
                            f.expectedAmount ?? "",
                            f.actualAmount ?? "",
                            f.differenceAmount ?? "",
                            f.remediationCategory,
                            f.approvalRequestId ?? "",
                            f.correctionJournalEntryId ?? "",
                            f.lastDetectedAt ?? "",
                        ]
                            .map(escape)
                            .join(","),
                    ),
                ];
                await xlsxUIPipeline.downloadXlsxFromCsvLines({
                    title: `financial-integrity-findings-${new Date().toISOString().slice(0, 10)}.xlsx`,
                    lines,
                });
                showSnackBar({ type: "success", message: t("Financial integrity findings exported") });
            } catch (e) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
            } finally {
                exporting.value = false;
            }
        };

        const metricItems = computed<MetricItem[]>(() => {
            const s = summary.value;
            return [
                { key: "wrong", label: t("Wrong wallets"), value: String(s?.wrongWallets ?? 0) },
                { key: "missing", label: t("Missing credits"), value: String(s?.missingCredits ?? 0) },
                { key: "dup", label: t("Duplicate credits"), value: String(s?.duplicateCredits ?? 0) },
                { key: "proj", label: t("Projection mismatches"), value: String(s?.projectionMismatches ?? 0) },
                { key: "seq", label: t("Sequence issues"), value: String(s?.sequenceIssues ?? 0) },
                { key: "cp", label: t("Checkpoint issues"), value: String(s?.checkpointIssues ?? 0) },
                { key: "orphan", label: t("Orphan accounts"), value: String(s?.orphanAccounts ?? 0) },
                { key: "pending", label: t("Pending corrections"), value: String(s?.pendingCorrections ?? 0) },
                { key: "unresolved", label: t("Unresolved historical"), value: String(s?.unresolvedHistorical ?? 0) },
                { key: "corrected", label: t("Corrected"), value: String(s?.corrected ?? 0) },
            ];
        });

        const exposureHeaders = computed<TableHeader<ExposureRow>[]>(() => [
            { key: "currency", label: "Currency", value: (r) => r.currency },
            { key: "openCount", label: "Open exceptions", value: (r) => String(r.openCount) },
            {
                key: "economicExposure",
                label: "Economic exposure",
                money: true,
                value: (r) => r.economicExposure,
                Value: ({ row }) => <MoneyDisplay amount={row.economicExposure} currency={row.currency} decimals={4} size="sm" />,
            },
            {
                key: "projectionDrift",
                label: "Projection drift",
                money: true,
                value: (r) => r.projectionDrift,
                Value: ({ row }) => <MoneyDisplay amount={row.projectionDrift} currency={row.currency} decimals={4} size="sm" />,
            },
        ]);

        const findingHeaders = computed<TableHeader<IntegrityFinding>[]>(() => [
            {
                key: "severity",
                label: "Severity",
                value: (r) => r.severity,
                Value: ({ row }) => <StatusBadge status={row.severity} label={row.severity} toneOverride={severityTone(row.severity)} showDot={false} />,
            },
            {
                key: "status",
                label: "Status",
                value: (r) => r.status,
                Value: ({ row }) => (
                    <StatusBadge status={row.status} label={formatHumanStatus(row.status)} toneOverride={statusTone(row.status)} />
                ),
            },
            {
                key: "code",
                label: "Code",
                value: (r) => r.code,
                Value: ({ row }) => <MonoRef value={row.code} copyable={false} />,
            },
            {
                key: "reference",
                label: "Reference",
                value: (r) => r.sourceReference ?? r.sourceEntityId ?? "",
                Value: ({ row }) =>
                    row.sourceReference ? (
                        row.sourceEntityType === "PAYMENT_ATTEMPT" && row.sourceEntityId ? (
                            <PgButton
                                size="x-small"
                                variant="text"
                                onClick={() =>
                                    void router.push({
                                        name: relatedRouteName(route, "AttemptDetail"),
                                        params: { id: row.sourceEntityId! },
                                        query: { tab: "financials" },
                                    })
                                }
                            >
                                <span class="pg-mono">{row.sourceReference}</span>
                            </PgButton>
                        ) : (
                            <MonoRef value={row.sourceReference} truncate={22} />
                        )
                    ) : row.journalEntryId ? (
                        <PgButton
                            size="x-small"
                            variant="text"
                            onClick={() =>
                                void router.push({
                                    name: relatedRouteName(route, "JournalEntryDetail"),
                                    params: { id: row.journalEntryId! },
                                })
                            }
                        >
                            {t("Open journal entry")}
                        </PgButton>
                    ) : (
                        "—"
                    ),
            },
            {
                key: "currency",
                label: "Currency",
                value: (r) => r.currency ?? "—",
            },
            {
                key: "difference",
                label: "Difference",
                money: true,
                value: (r) => r.differenceAmount ?? "",
                Value: ({ row }) =>
                    row.differenceAmount && row.currency ? (
                        <MoneyDisplay amount={row.differenceAmount} currency={row.currency} decimals={4} size="sm" colorSign />
                    ) : (
                        "—"
                    ),
            },
            {
                key: "accounts",
                label: "Accounts",
                sortable: false,
                value: (r) => r.actualAccountId ?? r.expectedAccountId ?? "",
                Value: ({ row }) => (
                    <div style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                        {row.expectedAccountId && (
                            <span style={{ fontSize: "11px" }}>
                                {t("Intended")}: <MonoRef value={row.expectedAccountId} truncate={10} />
                            </span>
                        )}
                        {row.actualAccountId && (
                            <span style={{ fontSize: "11px" }}>
                                {t("Actual")}: <MonoRef value={row.actualAccountId} truncate={10} />
                            </span>
                        )}
                    </div>
                ),
            },
            {
                key: "actions",
                label: "",
                sortable: false,
                Value: ({ row }) => (
                    <div style={{ display: "inline-flex", gap: "6px", flexWrap: "wrap" }}>
                        {row.status === "OPEN" &&
                            row.code === "PAYMENT_WALLET_ACCOUNT_MISMATCH" &&
                            !row.evidenceBlocked &&
                            canWrite.value && (
                                <PgButton
                                    size="x-small"
                                    variant="tonal"
                                    prependIcon="mdi-file-document-edit-outline"
                                    onClick={() => openPropose(row)}
                                >
                                    {t("Propose correction")}
                                </PgButton>
                            )}
                        {row.correctionJournalEntryId && (
                            <PgButton
                                size="x-small"
                                variant="text"
                                prependIcon="mdi-open-in-new"
                                onClick={() =>
                                    void router.push({
                                        name: relatedRouteName(route, "JournalEntryDetail"),
                                        params: { id: row.correctionJournalEntryId! },
                                    })
                                }
                            >
                                {t("Correction journal")}
                            </PgButton>
                        )}
                    </div>
                ),
            },
        ]);

        const totalPages = computed(() => Math.max(1, Math.ceil(total.value / pageSize)));

        return () => (
            <PgPage>
                <PgStack gap="lg">
                    <PageHeader
                        title={t("Financial Integrity")}
                        subtitle={t("Monitor wallet posting verification, ledger drift, orphan GL accounts, and maker-checker reclassifications.")}
                        badge={summary.value?.executionPlane || "—"}
                        badgeTone={summary.value?.executionPlane === "SANDBOX" ? "warning" : "info"}
                    >
                        <div style={{ display: "inline-flex", gap: "8px", flexWrap: "wrap" }}>
                            {canWrite.value && (
                                <PgButton
                                    variant="flat"
                                    prependIcon="mdi-play-circle-outline"
                                    loading={auditing.value}
                                    onClick={() => void runAudit()}
                                >
                                    {t("Run read-only audit")}
                                </PgButton>
                            )}
                            <PgButton variant="tonal" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void load()}>
                                {t("Refresh")}
                            </PgButton>
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-download"
                                loading={exporting.value}
                                disabled={findings.value.length === 0}
                                onClick={() => void exportFindings()}
                            >
                                {t("Export")}
                            </PgButton>
                        </div>
                    </PageHeader>

                    {error.value ? (
                        <StateView error={error.value} onRetry={() => void load()} />
                    ) : loading.value && !summary.value ? (
                        <StateView loading={true} />
                    ) : (
                        <>
                            {!summary.value?.latestAudit ? (
                                <PgAlert tone="warning">
                                    {t("No full audit has completed yet for this execution plane. Results below may be incomplete.")}
                                </PgAlert>
                            ) : !summary.value.auditFresh || !summary.value.auditComplete ? (
                                <PgAlert tone="warning">
                                    {t("The latest full audit is incomplete or stale. Run a fresh read-only audit before relying on zero open findings.")}
                                    {" · "}
                                    {t("Audit cutoff")}: <bdi dir="ltr">{formatDateTime(summary.value.latestAudit.cutoffAt)}</bdi>
                                </PgAlert>
                            ) : null}

                            <MetricStrip items={metricItems.value} ariaLabel={t("Financial Integrity")} />

                            <SurfaceCard
                                title={t("Exposure by currency")}
                                subtitle={t("Amounts are separated by currency and never summed across different currencies.")}
                                noPadding
                            >
                                {(summary.value?.exposureByCurrency ?? []).length === 0 ? (
                                    <EmptyState title={t("No Data Found")} description={t("No open exposure recorded.")} />
                                ) : (
                                    <PgTable<ExposureRow>
                                        headers={exposureHeaders.value}
                                        data={summary.value?.exposureByCurrency ?? []}
                                        rowKey={(r) => r.currency}
                                        searchable={false}
                                    />
                                )}
                            </SurfaceCard>

                            <SurfaceCard title={t("Integrity findings")} subtitle={`${total.value} ${t("findings")}`}>
                                <PgStack gap="md">
                                    <div
                                        style={{
                                            display: "grid",
                                            gridTemplateColumns: "repeat(auto-fit, minmax(min(180px, 100%), 1fr))",
                                            gap: "12px",
                                            alignItems: "end",
                                        }}
                                    >
                                        <PgAutocomplete
                                            label={t("Status")}
                                            items={STATUS_OPTIONS}
                                            itemTitle="title"
                                            itemValue="value"
                                            modelValue={statusFilter.value}
                                            onUpdate:modelValue={(v: string | null) => (statusFilter.value = v ?? "")}
                                            hideDetails
                                        />
                                        <PgAutocomplete
                                            label={t("Severity")}
                                            items={SEVERITY_OPTIONS}
                                            itemTitle="title"
                                            itemValue="value"
                                            modelValue={severityFilter.value}
                                            onUpdate:modelValue={(v: string | null) => (severityFilter.value = v ?? "")}
                                            hideDetails
                                        />
                                        <PgTextField
                                            label={t("Currency")}
                                            modelValue={currencyFilter.value}
                                            onUpdate:modelValue={(v: string) => (currencyFilter.value = v)}
                                            placeholder="LYD"
                                            hideDetails
                                        />
                                        <PgTextField
                                            label={t("Reference")}
                                            modelValue={referenceFilter.value}
                                            onUpdate:modelValue={(v: string) => (referenceFilter.value = v)}
                                            hideDetails
                                        />
                                        <PgButton
                                            variant="tonal"
                                            onClick={() => {
                                                page.value = 1;
                                                void load();
                                            }}
                                        >
                                            {t("Apply filters")}
                                        </PgButton>
                                    </div>

                                    {findings.value.length === 0 ? (
                                        <EmptyState title={t("No Data Found")} description={t("No integrity findings match the current filters.")} />
                                    ) : (
                                        <PgTable<IntegrityFinding>
                                            headers={findingHeaders.value}
                                            data={findings.value}
                                            rowKey={(r) => r.id}
                                            searchable={false}
                                        />
                                    )}

                                    {totalPages.value > 1 && (
                                        <div style={{ display: "inline-flex", alignItems: "center", gap: "8px", justifyContent: "flex-end" }}>
                                            <PgButton
                                                size="small"
                                                variant="tonal"
                                                disabled={page.value <= 1}
                                                onClick={() => {
                                                    page.value -= 1;
                                                    void load();
                                                }}
                                            >
                                                {t("Previous")}
                                            </PgButton>
                                            <span class="pg-tabular" style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                                                {page.value} / {totalPages.value}
                                            </span>
                                            <PgButton
                                                size="small"
                                                variant="tonal"
                                                disabled={page.value >= totalPages.value}
                                                onClick={() => {
                                                    page.value += 1;
                                                    void load();
                                                }}
                                            >
                                                {t("Next")}
                                            </PgButton>
                                        </div>
                                    )}
                                </PgStack>
                            </SurfaceCard>
                        </>
                    )}
                </PgStack>

                <FormModal
                    modelValue={proposeOpen.value}
                    onUpdate:modelValue={(v: boolean) => (proposeOpen.value = v)}
                    title={t("Propose wallet reclassification")}
                    size="md"
                    loading={proposing.value}
                    submitLabel={t("Submit for approval")}
                    onSubmit={() => void submitProposal()}
                >
                    <PgStack gap="md">
                        <PgAlert tone="warning">
                            {t("This action creates a maker-checker WALLET_RECLASSIFICATION proposal. It never edits historical journals or balances directly, and requires an independent checker to execute.")}
                        </PgAlert>
                        {proposeTarget.value && (
                            <DescriptionList
                                items={[
                                    { label: t("Reference"), value: proposeTarget.value.sourceReference ?? proposeTarget.value.findingKey },
                                    { label: t("Source GL account"), value: <MonoRef value={proposeTarget.value.actualAccountId ?? "—"} /> },
                                    { label: t("Target GL account"), value: <MonoRef value={proposeTarget.value.expectedAccountId ?? "—"} /> },
                                    {
                                        label: t("Amount"),
                                        value: proposeTarget.value.actualAmount && proposeTarget.value.currency ? (
                                            <MoneyDisplay amount={proposeTarget.value.actualAmount} currency={proposeTarget.value.currency} decimals={4} />
                                        ) : "—",
                                    },
                                ]}
                            />
                        )}
                        <FormField label={t("Reason")} required error={proposeError.value}>
                            <PgTextarea
                                modelValue={proposeReason.value}
                                onUpdate:modelValue={(v: string) => (proposeReason.value = v)}
                                rows={3}
                            />
                        </FormField>
                    </PgStack>
                </FormModal>
            </PgPage>
        );
    },
});
