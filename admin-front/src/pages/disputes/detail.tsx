import { computed, ref, watch, type VNodeChild } from "vue";
import { useRoute, useRouter } from "vue-router";
import { defineComponent } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import {
    DescriptionList,
    FormChecklist,
    FormField,
    FormModal,
    JsonValueList,
    MetricStrip,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgButton,
    PgFileUpload,
    PgPage,
    PgStack,
    PgTextarea,
    PgTextField,
    SectionFields,
    StateView,
    StatusBadge,
    SurfaceCard,
    formatHumanStatus,
    type MetricItem,
} from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { areChecklistsVisible } from "@/constants/env";
import { goBack, relatedRouteName } from "@/utils/navigation";
import { LedgerRefLink } from "@/components/ledger/LedgerRefLink";
import { formatDateTime, toBadgeTone } from "@/pages/merchants/components/commerceBits";
import {
    EVIDENCE_FIELD_LIMIT,
    EVIDENCE_LABELS,
    EVIDENCE_ORDER,
    buildEvidenceSubmission,
    emptyEvidenceForm,
    evidenceDocumentLinks,
    evidenceHiddenKeys,
    validateEvidenceForm,
    type EvidenceError,
    type EvidenceForm,
} from "./evidenceModel";

type DisputeDetail = {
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
    attemptSettledAmount: string;
    adjustmentReason: string | null;
    evidenceJson: unknown;
    canSubmitEvidence: boolean;
    evidenceBlockedReason: string | null;
};

type DisputeAttachment = {
    id: string;
    label: string;
    fileName: string | null;
    mimeType: string | null;
    byteSize: string | null;
    sha256: string | null;
    status: string | null;
    avScanStatus: string | null;
    createdAt: string;
};

const EVIDENCE_CHECKS = [
    { key: "EVIDENCE_REFERENCE_VERIFIED", label: "Evidence reference verified" },
    { key: "SUPPORTING_DOCUMENTS_ATTACHED", label: "Supporting documents attached" },
    { key: "EVIDENCE_WINDOW_VERIFIED", label: "Evidence deadline and window verified" },
    { key: "SUMMARY_REVIEWED", label: "Evidence summary reviewed" },
] as const;

const formatHours = (hours: number | null): string => {
    if (hours === null) return "—";
    if (hours < 0) return `${Math.abs(hours)}h ago`;
    if (hours < 48) return `${hours}h`;
    return `${Math.round(hours / 24)}d`;
};

/** Dispute investigation page with focused evidence, attachments and bookmarkable state. */
export default defineComponent({
    name: "DisputeDetailPage",
    rerender: true,
    setup() {
        const { t } = useLocale();
        const route = useRoute();
        const router = useRouter();
        const disputeId = computed(() => String(route.params.id ?? ""));
        const detail = ref<DisputeDetail | null>(null);
        const loading = ref(true);
        const refreshing = ref(false);
        const error = ref("");
        const attachments = ref<DisputeAttachment[]>([]);
        const attachmentsLoading = ref(false);
        const attachmentFile = ref<File | null>(null);
        const attachmentLabel = ref("");
        const attachmentUploading = ref(false);
        const evidenceOpen = ref(false);
        const evidenceForm = ref<EvidenceForm>(emptyEvidenceForm());
        const evidenceChecklist = ref<Record<string, boolean>>({});
        const actionLoading = ref(false);
        const actionError = ref("");
        const showChecklists = areChecklistsVisible();
        let sequence = 0;

        const evidenceChecklistComplete = computed(
            () => !showChecklists || EVIDENCE_CHECKS.every((check) => evidenceChecklist.value[check.key] === true),
        );

        const loadAttachments = async (id: string) => {
            attachmentsLoading.value = true;
            try {
                const response = await api.get(urlsMap.disputeAttachments(id));
                const payload = response.data?.data ?? response.data ?? {};
                attachments.value = (payload.attachments ?? []) as DisputeAttachment[];
            } catch (cause) {
                attachments.value = [];
                showSnackBar({ type: "error", message: extractApiErrorMessage(cause) });
            } finally {
                attachmentsLoading.value = false;
            }
        };

        const load = async (id: string, silent = false) => {
            const mine = ++sequence;
            if (!silent) loading.value = true;
            else refreshing.value = true;
            error.value = "";
            try {
                const response = await api.get(urlsMap.disputeDetail(id));
                if (mine !== sequence) return;
                const payload = response.data?.data ?? response.data ?? {};
                detail.value = (payload.dispute ?? payload) as DisputeDetail;
                void loadAttachments(id);
            } catch (cause) {
                if (mine !== sequence) return;
                error.value = extractApiErrorMessage(cause);
                if (!silent) detail.value = null;
            } finally {
                if (mine === sequence) {
                    loading.value = false;
                    refreshing.value = false;
                }
            }
        };

        watch(
            disputeId,
            (id) => {
                evidenceOpen.value = false;
                actionError.value = "";
                attachmentFile.value = null;
                attachmentLabel.value = "";
                attachments.value = [];
                detail.value = null;
                if (id) void load(id);
            },
            { immediate: true },
        );

        const go = (name: string, params?: Record<string, string>, query?: Record<string, string>) =>
            void router.push({ name: relatedRouteName(route, name), params, query });

        const copySummary = async () => {
            const row = detail.value;
            if (!row) return;
            try {
                await navigator.clipboard.writeText(
                    JSON.stringify(
                        {
                            id: row.id,
                            disputeRef: row.disputeRef,
                            externalDisputeRef: row.externalDisputeRef,
                            status: row.status,
                            source: row.source,
                            amount: row.amount,
                            currency: row.currency,
                            merchantId: row.merchantId,
                            attemptReference: row.attemptReference,
                            railCode: row.railCode,
                            gatewayCode: row.gatewayCode,
                            openedAt: row.openedAt,
                            evidenceDueAt: row.evidenceDueAt,
                            evidenceSubmittedAt: row.evidenceSubmittedAt,
                            evidenceOverdue: row.evidenceOverdue,
                            evidenceBlockedReason: row.evidenceBlockedReason,
                            attachments: attachments.value.map((attachment) => ({
                                id: attachment.id,
                                label: attachment.label,
                                status: attachment.status,
                                avScanStatus: attachment.avScanStatus,
                            })),
                            url: window.location.href,
                        },
                        null,
                        2,
                    ),
                );
                showSnackBar({ type: "success", message: t("Dispute summary copied") });
            } catch {
                showSnackBar({ type: "error", message: t("Could not copy to the clipboard") });
            }
        };

        const uploadAttachment = async () => {
            const row = detail.value;
            if (!row || !attachmentFile.value || attachmentUploading.value) return;
            attachmentUploading.value = true;
            try {
                const body = new FormData();
                body.append("file", attachmentFile.value);
                body.append("label", attachmentLabel.value.trim() || attachmentFile.value.name);
                await api.post(urlsMap.disputeAttachments(row.id), body, {
                    headers: { "Content-Type": "multipart/form-data" },
                });
                attachmentFile.value = null;
                attachmentLabel.value = "";
                await loadAttachments(row.id);
                showSnackBar({ type: "success", message: t("Evidence uploaded") });
            } catch (cause) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(cause) });
            } finally {
                attachmentUploading.value = false;
            }
        };

        const downloadAttachment = async (attachment: DisputeAttachment) => {
            const row = detail.value;
            if (!row) return;
            try {
                const response = await api.get(urlsMap.disputeAttachmentContent(row.id, attachment.id), {
                    responseType: "blob",
                });
                const blob = new Blob([response.data], { type: attachment.mimeType ?? "application/octet-stream" });
                const url = URL.createObjectURL(blob);
                const anchor = document.createElement("a");
                anchor.href = url;
                anchor.download = attachment.fileName ?? attachment.label;
                anchor.click();
                URL.revokeObjectURL(url);
            } catch (cause) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(cause) });
            }
        };

        const deleteAttachment = async (attachment: DisputeAttachment) => {
            const row = detail.value;
            if (!row || !window.confirm(t("Delete this evidence file?"))) return;
            try {
                await api.delete(urlsMap.disputeAttachmentDelete(row.id, attachment.id));
                await loadAttachments(row.id);
                showSnackBar({ type: "success", message: t("Evidence deleted") });
            } catch (cause) {
                showSnackBar({ type: "error", message: extractApiErrorMessage(cause) });
            }
        };

        const openEvidence = () => {
            actionError.value = "";
            evidenceForm.value = emptyEvidenceForm();
            evidenceChecklist.value = {};
            evidenceOpen.value = true;
        };

        const evidenceProblemMessage = (problem: EvidenceError): string => {
            switch (problem.code) {
                case "EMPTY":
                    return t("Add at least one evidence field");
                case "TOO_LONG":
                    return t("An evidence field is too long.");
                case "TOO_MANY_URLS":
                    return t("Add at most 10 supporting document links.");
                case "INVALID_URL":
                    return `${t("Supporting document links must be valid http or https URLs.")} ${problem.value ?? ""}`.trim();
            }
        };

        const submitEvidence = async () => {
            const row = detail.value;
            if (!row) return;
            actionError.value = "";
            const problems = validateEvidenceForm(evidenceForm.value);
            if (problems.length > 0) {
                showSnackBar({ type: "warning", message: evidenceProblemMessage(problems[0]!) });
                return;
            }
            if (!evidenceChecklistComplete.value) {
                showSnackBar({ type: "warning", message: t("Complete all evidence checklist items before submitting") });
                return;
            }
            actionLoading.value = true;
            try {
                await api.post(urlsMap.disputeEvidence(row.id), {
                    ...buildEvidenceSubmission(evidenceForm.value),
                    checklist: EVIDENCE_CHECKS.filter((check) => evidenceChecklist.value[check.key]).map((check) => check.key),
                });
                showSnackBar({ type: "success", message: t("Evidence submitted") });
                evidenceOpen.value = false;
                await load(row.id, true);
            } catch (cause) {
                actionError.value = extractApiErrorMessage(cause);
                showSnackBar({ type: "error", message: extractApiErrorMessage(cause) });
            } finally {
                actionLoading.value = false;
            }
        };

        const metrics = computed<MetricItem[]>(() => {
            const row = detail.value;
            if (!row) return [];
            const due = row.evidenceDueAt
                ? formatDateTime(row.evidenceDueAt).split(",")[0] ?? t("Set")
                : t("Not set");
            return [
                { key: "amount", label: t("Disputed amount"), moneyAmount: row.amount, currency: row.currency },
                {
                    key: "evidenceDue",
                    label: t("Evidence due"),
                    value: due,
                    subLabel: row.evidenceDueAt ? formatDateTime(row.evidenceDueAt) : undefined,
                    badge: row.evidenceOverdue ? t("Overdue") : undefined,
                    badgeTone: row.evidenceOverdue ? "danger" : undefined,
                },
                { key: "age", label: t("Age"), value: formatHours(row.ageHours), subLabel: formatDateTime(row.openedAt) },
                {
                    key: "attachments",
                    label: t("Attachments"),
                    value: String(attachments.value.length),
                    subLabel: attachmentsLoading.value ? t("Loading…") : t("Vault evidence files"),
                },
            ];
        });

        const body = (): VNodeChild => {
            const row = detail.value;
            if (!row) return null;
            const links = row.evidenceJson ? evidenceDocumentLinks(row.evidenceJson) : [];
            return (
                <PgStack gap="lg">
                    {row.evidenceBlockedReason && (
                        <PgAlert tone="warning" density="compact">
                            {row.evidenceBlockedReason === "EVIDENCE_ALREADY_SUBMITTED"
                                ? t("Evidence has already been submitted for this dispute.")
                                : row.evidenceBlockedReason === "EVIDENCE_WINDOW_CLOSED"
                                  ? t("The evidence window has closed.")
                                  : t("This dispute is not open for evidence submission.")}
                        </PgAlert>
                    )}
                    <MetricStrip items={metrics.value} ariaLabel={t("Dispute summary")} />
                    <div
                        style={{
                            display: "grid",
                            gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))",
                            gap: "var(--pg-space-section)",
                            alignItems: "start",
                        }}
                    >
                        <SurfaceCard title={t("Dispute context")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Merchant"),
                                        value: row.merchantId ? (
                                            <PgButton size="small" variant="text" onClick={() => go("MerchantDetail", { id: row.merchantId! })}>
                                                {row.merchantName || row.merchantId}
                                            </PgButton>
                                        ) : (
                                            row.merchantName || "—"
                                        ),
                                    },
                                    {
                                        label: t("Attempt"),
                                        value: row.attemptId ? (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <PgButton size="small" variant="text" onClick={() => go("PaymentAttemptDetail", { id: row.attemptId })}>
                                                    {t("Open payment attempt")}
                                                </PgButton>
                                                <MonoRef value={row.attemptReference || row.attemptId} truncate={20} />
                                                {row.attemptStatus && (
                                                    <StatusBadge
                                                        status={row.attemptStatus}
                                                        label={formatHumanStatus(row.attemptStatus)}
                                                        toneOverride={toBadgeTone(row.attemptStatus)}
                                                        showDot={false}
                                                    />
                                                )}
                                            </span>
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    {
                                        label: t("Settled amount"),
                                        value: <MoneyDisplay amount={row.attemptSettledAmount} currency={row.currency} size="sm" />,
                                    },
                                    { label: t("Rail"), value: `${row.railCode || "—"} ${row.railName || ""}`.trim() },
                                    { label: t("Gateway"), value: `${row.gatewayCode || "—"} ${row.gatewayName || ""}`.trim() },
                                    { label: t("Reason"), value: row.reasonCode ? formatHumanStatus(row.reasonCode) : "—" },
                                    { label: t("Opened"), value: formatDateTime(row.openedAt) },
                                    {
                                        label: t("Evidence due"),
                                        value: row.evidenceOverdue ? t("Overdue") : formatDateTime(row.evidenceDueAt),
                                    },
                                    { label: t("Outcome"), value: formatDateTime(row.outcomeAt) },
                                    { label: t("Dispute reference"), value: <MonoRef value={row.disputeRef} truncate={24} /> },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Adjustment and ledger")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Adjustment"),
                                        value: row.adjustmentId ? (
                                            <PgButton size="small" variant="text" onClick={() => go("AdjustmentDetail", { id: row.adjustmentId! })}>
                                                {t("Open adjustment")}
                                            </PgButton>
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    {
                                        label: t("Adjustment state"),
                                        value: row.adjustmentState ? (
                                            <StatusBadge
                                                status={row.adjustmentState}
                                                label={formatHumanStatus(row.adjustmentState)}
                                                toneOverride={toBadgeTone(row.adjustmentState)}
                                            />
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    { label: t("Adjustment reason"), value: row.adjustmentReason || "—" },
                                    {
                                        label: t("Journal entry"),
                                        value: row.adjustmentJournalEntryId ? (
                                            <LedgerRefLink
                                                value={row.adjustmentJournalEntryId}
                                                truncate={22}
                                                label={t("Open journal entry")}
                                                onOpen={(id: string) => go("JournalEntryDetail", { id })}
                                            />
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    { label: t("Evidence submitted"), value: formatDateTime(row.evidenceSubmittedAt) },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Submitted evidence")}>
                            {row.evidenceJson ? (
                                <PgStack gap="md">
                                    <JsonValueList
                                        value={row.evidenceJson}
                                        labels={EVIDENCE_LABELS}
                                        order={EVIDENCE_ORDER}
                                        hidden={evidenceHiddenKeys(row.evidenceJson)}
                                        ariaLabel={t("Submitted evidence")}
                                    />
                                    {links.length > 0 && (
                                        <div style={{ display: "flex", flexDirection: "column", gap: "4px" }}>
                                            <span style={{ fontSize: "12.5px", color: "var(--pg-ink-muted)" }}>
                                                {t("Supporting documents")}
                                            </span>
                                            {links.map((url) => (
                                                <a
                                                    key={url}
                                                    href={url}
                                                    target="_blank"
                                                    rel="noopener noreferrer"
                                                    dir="ltr"
                                                    style={{ fontSize: "13px", overflowWrap: "anywhere", color: "var(--pg-accent, inherit)" }}
                                                >
                                                    {url}
                                                </a>
                                            ))}
                                        </div>
                                    )}
                                </PgStack>
                            ) : (
                                <span style={{ color: "var(--pg-ink-muted)", fontSize: "13px" }}>
                                    {t("No evidence has been submitted yet.")}
                                </span>
                            )}
                        </SurfaceCard>

                        <SurfaceCard
                            title={t("Vault attachments")}
                            subtitle={t("Supporting files stored in the encrypted object vault.")}
                        >
                            <PgStack gap="md">
                                {attachmentsLoading.value ? (
                                    <span style={{ color: "var(--pg-ink-muted)", fontSize: "13px" }}>{t("Loading…")}</span>
                                ) : attachments.value.length === 0 ? (
                                    <span style={{ color: "var(--pg-ink-muted)", fontSize: "13px" }}>
                                        {t("No vault attachments.")}
                                    </span>
                                ) : (
                                    <div style={{ display: "flex", flexDirection: "column" }}>
                                        {attachments.value.map((attachment) => (
                                            <div
                                                key={attachment.id}
                                                style={{
                                                    display: "flex",
                                                    flexDirection: "column",
                                                    gap: "4px",
                                                    padding: "8px 0",
                                                    borderBottom: "1px solid var(--pg-border-subtle)",
                                                }}
                                            >
                                                <div style={{ display: "flex", gap: "8px", alignItems: "center", flexWrap: "wrap" }}>
                                                    <span style={{ fontSize: "13px", fontWeight: 600 }}>{attachment.label}</span>
                                                    <StatusBadge status={attachment.avScanStatus ?? "PENDING"} />
                                                    <MonoRef value={attachment.sha256 ?? ""} truncate={12} />
                                                    {attachment.byteSize && (
                                                        <span style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                                                            {attachment.byteSize} B
                                                        </span>
                                                    )}
                                                </div>
                                                <div style={{ display: "flex", gap: "6px" }}>
                                                    <PgButton
                                                        size="small"
                                                        variant="text"
                                                        disabled={attachment.status !== "ACTIVE"}
                                                        onClick={() => void downloadAttachment(attachment)}
                                                    >
                                                        {t("Download")}
                                                    </PgButton>
                                                    <PgButton
                                                        size="small"
                                                        variant="text"
                                                        color="error"
                                                        onClick={() => void deleteAttachment(attachment)}
                                                    >
                                                        {t("Delete")}
                                                    </PgButton>
                                                </div>
                                            </div>
                                        ))}
                                    </div>
                                )}
                                <div style={{ display: "flex", gap: "8px", flexWrap: "wrap", alignItems: "center" }}>
                                    <PgTextField
                                        modelValue={attachmentLabel.value}
                                        onUpdate:modelValue={(value: string) => (attachmentLabel.value = value)}
                                        label={t("Label")}
                                        density="compact"
                                        hideDetails
                                        style={{ maxWidth: "220px" }}
                                    />
                                    <PgFileUpload
                                        modelValue={attachmentFile.value}
                                        onUpdate:modelValue={(value: File | File[] | null) =>
                                            (attachmentFile.value = Array.isArray(value) ? value[0] ?? null : value)
                                        }
                                        density="compact"
                                        hideDetails
                                        style={{ maxWidth: "280px" }}
                                    />
                                    <PgButton
                                        size="small"
                                        variant="tonal"
                                        loading={attachmentUploading.value}
                                        disabled={!attachmentFile.value}
                                        onClick={() => void uploadAttachment()}
                                    >
                                        {t("Upload evidence")}
                                    </PgButton>
                                </div>
                            </PgStack>
                        </SurfaceCard>
                    </div>
                </PgStack>
            );
        };

        return (): VNodeChild => {
            const row = detail.value;
            return (
                <PgPage>
                    <PgStack gap="lg">
                        <PageHeader
                            title={row?.externalDisputeRef || t("Dispute")}
                            subtitle={row ? row.source : ""}
                            badge={row ? row.status : undefined}
                            badgeLabel={row ? formatHumanStatus(row.status) : undefined}
                            badgeTone={row ? toBadgeTone(row.status) : "neutral"}
                            breadcrumbs={[
                                { label: t("Disputes"), to: { name: relatedRouteName(route, "Disputes") } },
                                { label: row?.externalDisputeRef || t("Dispute") },
                            ]}
                            v-slots={{
                                meta: () =>
                                    row ? (
                                        <>
                                            <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" colorSign />
                                            <MonoRef value={row.disputeRef} truncate={22} />
                                            {row.evidenceOverdue && (
                                                <StatusBadge status="OVERDUE" label={t("Evidence overdue")} toneOverride="danger" />
                                            )}
                                            <span>{formatDateTime(row.openedAt)}</span>
                                        </>
                                    ) : null,
                            }}
                        >
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-arrow-left"
                                onClick={() => goBack(router, { name: relatedRouteName(route, "Disputes") })}
                            >
                                {t("Disputes")}
                            </PgButton>
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-refresh"
                                loading={refreshing.value}
                                disabled={!row}
                                onClick={() => disputeId.value && void load(disputeId.value, true)}
                            >
                                {t("Refresh")}
                            </PgButton>
                            <PgButton variant="tonal" prependIcon="mdi-content-copy" disabled={!row} onClick={() => void copySummary()}>
                                {t("Copy summary")}
                            </PgButton>
                            {row?.canSubmitEvidence && (
                                <PgButton variant="primary" prependIcon="mdi-file-document-edit-outline" onClick={openEvidence}>
                                    {t("Submit evidence")}
                                </PgButton>
                            )}
                        </PageHeader>

                        {loading.value && !row ? (
                            <StateView loading />
                        ) : error.value ? (
                            <StateView error={error.value} onRetry={() => disputeId.value && void load(disputeId.value)} />
                        ) : row ? (
                            body()
                        ) : null}
                    </PgStack>

                    <FormModal
                        modelValue={evidenceOpen.value}
                        onUpdate:modelValue={(value: boolean) => (evidenceOpen.value = value)}
                        title={t("Submit evidence")}
                        size="md"
                        loading={actionLoading.value}
                        errorMessage={actionError.value}
                        submitLabel={t("Submit evidence")}
                        cancelLabel={t("Close")}
                        onSubmit={() => void submitEvidence()}
                    >
                        <SectionFields title={t("Evidence details")}>
                            <FormField
                                label={t("Receipt / RRN reference")}
                                hint={t("Gateway portal reference or case number")}
                                sensitiveMakerChecker
                            >
                                <PgTextField
                                    modelValue={evidenceForm.value.receiptRef}
                                    onUpdate:modelValue={(value: string) =>
                                        (evidenceForm.value = { ...evidenceForm.value, receiptRef: value ?? "" })
                                    }
                                    style={{ direction: "ltr" }}
                                    hideDetails
                                />
                            </FormField>
                            <FormField
                                label={t("Customer proof summary")}
                                hint={t("What the payer provided or what the transaction trail proves")}
                                sensitiveMakerChecker
                            >
                                <PgTextarea
                                    modelValue={evidenceForm.value.customerProofSummary}
                                    onUpdate:modelValue={(value: string) =>
                                        (evidenceForm.value = { ...evidenceForm.value, customerProofSummary: value ?? "" })
                                    }
                                    rows={3}
                                    counter={EVIDENCE_FIELD_LIMIT}
                                    hideDetails
                                />
                            </FormField>
                            <FormField
                                label={t("Merchant explanation")}
                                hint={t("The merchant's account of the sale and delivery")}
                                sensitiveMakerChecker
                            >
                                <PgTextarea
                                    modelValue={evidenceForm.value.merchantResponse}
                                    onUpdate:modelValue={(value: string) =>
                                        (evidenceForm.value = { ...evidenceForm.value, merchantResponse: value ?? "" })
                                    }
                                    rows={3}
                                    counter={EVIDENCE_FIELD_LIMIT}
                                    hideDetails
                                />
                            </FormField>
                            <FormField
                                label={t("Supporting document links")}
                                hint={t("One http or https link per line, up to 10")}
                                sensitiveMakerChecker
                            >
                                <PgTextarea
                                    modelValue={evidenceForm.value.documentUrls}
                                    onUpdate:modelValue={(value: string) =>
                                        (evidenceForm.value = { ...evidenceForm.value, documentUrls: value ?? "" })
                                    }
                                    placeholder="https://"
                                    rows={2}
                                    style={{ direction: "ltr" }}
                                    hideDetails
                                />
                            </FormField>
                            <FormField label={t("Evidence notes")} sensitiveMakerChecker>
                                <PgTextarea
                                    modelValue={evidenceForm.value.notes}
                                    onUpdate:modelValue={(value: string) =>
                                        (evidenceForm.value = { ...evidenceForm.value, notes: value ?? "" })
                                    }
                                    rows={2}
                                    counter={EVIDENCE_FIELD_LIMIT}
                                    hideDetails
                                />
                            </FormField>
                        </SectionFields>
                        <FormChecklist
                            checks={[...EVIDENCE_CHECKS]}
                            modelValue={evidenceChecklist.value}
                            onUpdate:modelValue={(value: Record<string, boolean>) => (evidenceChecklist.value = value)}
                            show={showChecklists}
                            title={t("Evidence checklist")}
                            complete={evidenceChecklistComplete.value}
                            incompleteMessage={t("Complete all evidence checklist items before submitting")}
                        />
                    </FormModal>
                </PgPage>
            );
        };
    },
});
