import { dc } from "@/utils/dc";
import { computed, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import {
    DescriptionList,
    EmptyState,
    FormField,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgButton,
    PgFileUpload,
    PgMetricStrip,
    PgPage as ScreenContainer,
    PgStack,
    PgTextarea,
    SectionFields,
    StateView,
    StatusBadge,
    SurfaceCard,
    ThemedText,
    ThemedView,
    type MetricItem,
} from "@pg/ui";
import { api } from "@/state/api";
import { hasOneOfAuthorities } from "@/state/user";
import { portalRouteName, sandboxMode } from "@/state/sandbox";
import { urlsMap } from "@/constants/urlsMap";
import { copyToClipboard } from "@/utils/common";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { formatTimestamp } from "@/features/links/linkTypes";

type DisputeDetail = {
    id: string;
    externalDisputeRef?: string | null;
    disputeRef?: string | null;
    attemptId?: string | null;
    source?: string | null;
    status?: string | null;
    state?: string | null;
    amount?: string | null;
    currency?: string | null;
    reasonCode?: string | null;
    openedAt?: string | null;
    evidenceDueAt?: string | null;
    outcomeAt?: string | null;
    adjustmentId?: string | null;
    evidenceJson?: Record<string, unknown> | string | null;
    createdAt?: string | null;
    updatedAt?: string | null;
};

type Attachment = {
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

const stateTone = (state: string) => {
    switch (state) {
        case "WON":
            return "success" as const;
        case "LOST":
            return "danger" as const;
        case "WITHDRAWN":
            return "neutral" as const;
        case "EVIDENCE_SUBMITTED":
            return "info" as const;
        default:
            return "warning" as const;
    }
};

const DisputeDetailPage = dc(() => {
    const { t, current } = useLocale();
    const route = useRoute();
    const router = useRouter();
    const canRespond = computed(() => hasOneOfAuthorities(["dispute:respond", "merchant:write"]));

    const dispute = ref<DisputeDetail | null>(null);
    const attachments = ref<Attachment[]>([]);
    const loading = ref(true);
    const attachmentsLoading = ref(false);
    const error = ref<string | null>(null);
    const note = ref("");
    const file = ref<File | null>(null);
    const uploading = ref(false);
    const formError = ref("");

    const locale = computed<"ar" | "en">(() => (current.value === "ar" ? "ar" : "en"));
    const disputeId = () => String(route.params.id ?? "");

    const loadAttachments = async (id: string) => {
        attachmentsLoading.value = true;
        try {
            const response = await api.get(urlsMap.disputeAttachments(id));
            const payload = response.data?.data ?? response.data ?? {};
            attachments.value = (payload.attachments ?? []) as Attachment[];
        } catch (e) {
            attachments.value = [];
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            attachmentsLoading.value = false;
        }
    };

    const load = async () => {
        const id = disputeId();
        if (!id) return;
        loading.value = true;
        error.value = null;
        try {
            const response = await api.get(urlsMap.disputeDetail(id));
            const payload = response.data?.data ?? response.data ?? {};
            dispute.value = (payload.dispute ?? payload) as DisputeDetail;
            await loadAttachments(id);
        } catch (e) {
            error.value = extractApiErrorMessage(e);
            dispute.value = null;
        } finally {
            loading.value = false;
        }
    };

    void load();
    watch(() => route.params.id, () => void load());

    const reference = computed(() => {
        const d = dispute.value;
        return d?.externalDisputeRef || d?.disputeRef || d?.id || disputeId();
    });
    const status = computed(() => dispute.value?.status || dispute.value?.state || "—");
    const currency = computed(() => dispute.value?.currency || "LYD");
    const isOpen = computed(() => ["OPENED", "EVIDENCE_REQUESTED"].includes(status.value));
    const listRouteName = computed(() => portalRouteName("Disputes"));
    const listPath = computed(() => (sandboxMode.value ? "/portal/sandbox/mirror/disputes" : "/portal/disputes"));

    const metrics = computed<MetricItem[]>(() => {
        const d = dispute.value;
        if (!d) return [];
        return [
            { key: "amount", label: t("Amount"), moneyAmount: d.amount ?? "0.0000", currency: currency.value },
            { key: "attachments", label: t("Uploaded evidence"), value: String(attachments.value.length) },
            { key: "reason", label: t("Reason Code Label"), value: d.reasonCode || "—" },
        ];
    });

    const uploadEvidence = async () => {
        if (!dispute.value || !canRespond.value) return;
        if (!file.value) {
            formError.value = t("Choose an evidence file");
            return;
        }
        uploading.value = true;
        formError.value = "";
        try {
            const body = new FormData();
            body.append("file", file.value);
            body.append("label", note.value.trim() || file.value.name);
            await api.post(urlsMap.disputeAttachments(dispute.value.id), body, {
                headers: { "Content-Type": "multipart/form-data" },
            });
            showSnackBar({ type: "success", message: t("Evidence uploaded") });
            file.value = null;
            note.value = "";
            await load();
        } catch (e) {
            const message = extractApiErrorMessage(e);
            formError.value = message;
            showSnackBar({ type: "error", message });
        } finally {
            uploading.value = false;
        }
    };

    const downloadAttachment = async (attachment: Attachment) => {
        if (!dispute.value) return;
        try {
            const response = await api.get(
                urlsMap.disputeAttachmentContent(dispute.value.id, attachment.id),
                { responseType: "blob" },
            );
            const blob = new Blob([response.data], { type: attachment.mimeType ?? "application/octet-stream" });
            const url = URL.createObjectURL(blob);
            const anchor = document.createElement("a");
            anchor.href = url;
            anchor.download = attachment.fileName ?? attachment.label;
            anchor.click();
            URL.revokeObjectURL(url);
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        }
    };

    const deleteAttachment = async (attachment: Attachment) => {
        if (!dispute.value || !canRespond.value || !window.confirm(t("Delete this evidence file?"))) return;
        try {
            await api.delete(urlsMap.disputeAttachmentDelete(dispute.value.id, attachment.id));
            showSnackBar({ type: "success", message: t("Evidence deleted") });
            await loadAttachments(dispute.value.id);
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        }
    };

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader
                    title={t("Dispute Details")}
                    subtitle={reference.value}
                    badge={sandboxMode.value ? "SANDBOX" : "LIVE"}
                    badgeTone={sandboxMode.value ? "warning" : "info"}
                    breadcrumbs={[
                        { label: t("Disputes"), to: listPath.value },
                        { label: reference.value },
                    ]}
                >
                    <div class="d-flex flex-wrap ga-2">
                        <PgButton variant="tonal" prependIcon="mdi-refresh" onClick={() => void load()}>
                            {t("Refresh")}
                        </PgButton>
                        {dispute.value?.attemptId ? (
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-credit-card-outline"
                                onClick={() =>
                                    void router.push({
                                        name: portalRouteName("PaymentDetail"),
                                        params: { id: dispute.value!.attemptId! },
                                    })
                                }
                            >
                                {t("Open payment")}
                            </PgButton>
                        ) : null}
                        <PgButton
                            variant="tonal"
                            prependIcon="mdi-content-copy"
                            onClick={() => {
                                copyToClipboard(reference.value);
                                showSnackBar({ type: "success", message: t("Copied") });
                            }}
                        >
                            {t("Copy reference")}
                        </PgButton>
                        <PgButton variant="text" onClick={() => void router.push({ name: listRouteName.value })}>
                            {t("Back")}
                        </PgButton>
                    </div>
                </PageHeader>

                {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}

                <StateView loading={loading.value} minHeight="220px">
                    {dispute.value ? (
                        <PgStack gap="md">
                            {isOpen.value && dispute.value.evidenceDueAt ? (
                                <PgAlert tone="warning">
                                    {`${t("Evidence Deadline")}: ${formatTimestamp(dispute.value.evidenceDueAt, locale.value)}`}
                                </PgAlert>
                            ) : null}

                            <PgMetricStrip items={metrics.value} />

                            <SurfaceCard title={t("Dispute")}>
                                <DescriptionList
                                    columns={2}
                                    items={[
                                        { label: t("Reference"), value: <MonoRef value={reference.value} /> },
                                        { label: t("Status"), value: <StatusBadge status={status.value} toneOverride={stateTone(status.value)} /> },
                                        {
                                            label: t("Payment"),
                                            value: dispute.value.attemptId ? (
                                                <PgButton
                                                    size="small"
                                                    variant="text"
                                                    onClick={() =>
                                                        void router.push({
                                                            name: portalRouteName("PaymentDetail"),
                                                            params: { id: dispute.value!.attemptId! },
                                                        })
                                                    }
                                                >
                                                    <span class="pg-mono" dir="ltr">{`${dispute.value.attemptId.slice(0, 12)}…`}</span>
                                                </PgButton>
                                            ) : "—",
                                        },
                                        { label: t("Dispute Source"), value: dispute.value.source || "—" },
                                        { label: t("Amount"), value: <MoneyDisplay amount={dispute.value.amount} currency={currency.value} size="sm" /> },
                                        { label: t("Reason Code Label"), value: dispute.value.reasonCode || "—" },
                                        { label: t("Opened At"), value: formatTimestamp(dispute.value.openedAt, locale.value) },
                                        { label: t("Evidence Deadline"), value: formatTimestamp(dispute.value.evidenceDueAt, locale.value) },
                                        { label: t("Outcome At"), value: formatTimestamp(dispute.value.outcomeAt, locale.value) },
                                        {
                                            label: t("Adjustment ID"),
                                            value: dispute.value.adjustmentId ? <MonoRef value={dispute.value.adjustmentId} /> : "—",
                                        },
                                    ]}
                                />
                            </SurfaceCard>

                            <SurfaceCard title={t("Uploaded evidence")}>
                                {attachmentsLoading.value ? (
                                    <ThemedText>{t("Loading…")}</ThemedText>
                                ) : attachments.value.length === 0 ? (
                                    <EmptyState title={t("No evidence uploaded yet.")} />
                                ) : (
                                    <PgStack gap="sm">
                                        {attachments.value.map((attachment) => (
                                            <ThemedView
                                                key={attachment.id}
                                                style={{
                                                    display: "flex",
                                                    flexDirection: "column",
                                                    gap: "4px",
                                                    padding: "8px 0",
                                                    borderBottom: "1px solid var(--pg-border-subtle)",
                                                }}
                                            >
                                                <ThemedView style={{ display: "flex", gap: "8px", alignItems: "center", flexWrap: "wrap" }}>
                                                    <ThemedText>{attachment.label}</ThemedText>
                                                    <StatusBadge status={attachment.avScanStatus ?? "PENDING"} />
                                                    {attachment.sha256 ? <MonoRef value={attachment.sha256} truncate={12} /> : null}
                                                    {attachment.byteSize ? (
                                                        <ThemedText class="text-medium-emphasis">{`${attachment.byteSize} B`}</ThemedText>
                                                    ) : null}
                                                </ThemedView>
                                                <ThemedView style={{ display: "flex", gap: "6px" }}>
                                                    <PgButton
                                                        size="small"
                                                        variant="text"
                                                        disabled={attachment.status !== "ACTIVE"}
                                                        onClick={() => void downloadAttachment(attachment)}
                                                    >
                                                        {t("Download")}
                                                    </PgButton>
                                                    {canRespond.value ? (
                                                        <PgButton
                                                            size="small"
                                                            variant="text"
                                                            color="error"
                                                            onClick={() => void deleteAttachment(attachment)}
                                                        >
                                                            {t("Delete")}
                                                        </PgButton>
                                                    ) : null}
                                                </ThemedView>
                                            </ThemedView>
                                        ))}
                                    </PgStack>
                                )}
                            </SurfaceCard>

                            {canRespond.value && isOpen.value ? (
                                <SurfaceCard title={t("Respond")}>
                                    <PgStack gap="md">
                                        {formError.value ? <PgAlert tone="danger">{formError.value}</PgAlert> : null}
                                        <SectionFields title={t("Evidence")}>
                                            <FormField label={t("Label or note")}>
                                                <PgTextarea
                                                    modelValue={note.value}
                                                    onUpdate:modelValue={(v: string) => (note.value = v)}
                                                    rows={2}
                                                    hideDetails
                                                />
                                            </FormField>
                                            <FormField label={t("Evidence file")}>
                                                <PgFileUpload
                                                    modelValue={file.value}
                                                    onUpdate:modelValue={(v: File | File[] | null) => {
                                                        file.value = Array.isArray(v) ? (v[0] ?? null) : v;
                                                    }}
                                                    hideDetails
                                                />
                                            </FormField>
                                        </SectionFields>
                                        <div class="d-flex justify-end">
                                            <PgButton
                                                color="primary"
                                                loading={uploading.value}
                                                onClick={() => void uploadEvidence()}
                                            >
                                                {t("Submit")}
                                            </PgButton>
                                        </div>
                                    </PgStack>
                                </SurfaceCard>
                            ) : null}
                        </PgStack>
                    ) : null}
                </StateView>
            </PgStack>
        </ScreenContainer>
    );
});

export default DisputeDetailPage;
