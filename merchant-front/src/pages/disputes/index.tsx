import { dc } from "@/utils/dc";
import { computed, ref } from "vue";
import { useRouter } from "vue-router";
import { hasOneOfAuthorities } from "@/state/user";
import { portalRouteName } from "@/state/sandbox";
import { useLocale } from "@/utils/vael-compat";
import {
    FormField,
    FormModal,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgButton,
    PgFileUpload,
    PgPage as ScreenContainer,
    PgStack,
    PgText as ThemedText,
    PgTextarea,
    SectionFields,
    StatusBadge,
    TableRowActions,
    ThemedView,
    type TableHeader,
} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { copyToClipboard } from "@/utils/common";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";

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

type Dispute = {
    id: string;
    disputeRef?: string | null;
    externalDisputeRef?: string | null;
    attemptId?: string | null;
    source?: string | null;
    state?: string | null;
    status?: string | null;
    amount?: string | null;
    currency?: string | null;
    reasonCode?: string | null;
    evidenceDueAt?: string | null;
    evidenceSubmitted?: boolean | null;
    evidenceJson?: Record<string, unknown> | string | null;
    openedAt?: string | null;
};

const textOrDash = (value: unknown): string =>
    typeof value === "string" && value.trim().length > 0 ? value : "—";

const disputeState = (row: Dispute): string => row.state ?? row.status ?? "";
const disputeReference = (row: Dispute): string =>
    textOrDash(row.disputeRef ?? row.externalDisputeRef ?? row.id);
const disputeCurrency = (row: Dispute): string =>
    typeof row.currency === "string" && row.currency.trim().length > 0 ? row.currency : "LYD";
const hasSubmittedEvidence = (row: Dispute): boolean => {
    if (row.evidenceSubmitted === true) return true;
    if (row.evidenceSubmitted === false) return false;
    const evidence = row.evidenceJson;
    if (typeof evidence === "string") return evidence.trim().length > 0;
    return !!evidence && Object.keys(evidence).length > 0;
};

const DisputesPage = dc(() => {
    const { t } = useLocale();
    const router = useRouter();
    // Core enforces `dispute:respond` (implied by `merchant:write`); the portal only projects it.
    const canRespond = computed(() => hasOneOfAuthorities(["dispute:respond", "merchant:write"]));
    const refreshKey = ref(0);

    const dialogOpen = ref(false);
    const selected = ref<Dispute | null>(null);
    const note = ref<string>("");
    const file = ref<File | null>(null);
    const actionLoading = ref(false);
    const formError = ref("");
    const attachments = ref<Attachment[]>([]);
    const attachmentsLoading = ref(false);

    const openDetail = (row: Dispute) => {
        void router.push({ name: portalRouteName("DisputeDetail"), params: { id: row.id } });
    };

    const loadAttachments = async (disputeId: string) => {
        attachmentsLoading.value = true;
        try {
            const response = await api.get(urlsMap.disputeAttachments(disputeId));
            const payload = response.data?.data ?? response.data ?? {};
            attachments.value = (payload.attachments ?? []) as Attachment[];
        } catch (e) {
            attachments.value = [];
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            attachmentsLoading.value = false;
        }
    };

    const submitEvidence = async () => {
        if (!selected.value) return;
        if (!file.value) {
            formError.value = t("Choose an evidence file");
            return;
        }
        actionLoading.value = true;
        formError.value = "";
        try {
            const body = new FormData();
            body.append("file", file.value);
            body.append("label", note.value.trim() || file.value.name);
            await api.post(urlsMap.disputeAttachments(selected.value.id), body, {
                headers: { "Content-Type": "multipart/form-data" },
            });
            showSnackBar({ type: "success", message: t("Evidence uploaded") });
            file.value = null;
            note.value = "";
            await loadAttachments(selected.value.id);
            refreshKey.value += 1;
        } catch (e) {
            const message = extractApiErrorMessage(e);
            formError.value = message;
            showSnackBar({ type: "error", message });
        } finally {
            actionLoading.value = false;
        }
    };

    const downloadAttachment = async (attachment: Attachment) => {
        if (!selected.value) return;
        try {
            const response = await api.get(urlsMap.disputeAttachmentContent(selected.value.id, attachment.id), { responseType: "blob" });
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
        if (!selected.value || !window.confirm(t("Delete this evidence file?"))) return;
        try {
            await api.delete(urlsMap.disputeAttachmentDelete(selected.value.id, attachment.id));
            await loadAttachments(selected.value.id);
            showSnackBar({ type: "success", message: t("Evidence deleted") });
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        }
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

    const headers: TableHeader<Dispute>[] = [
        {
            key: "disputeRef",
            label: "Reference",
            sortKey: "disputeRef",
            value: (row) => disputeReference(row),
            Value: ({ row }: { row: Dispute }) => (
                <PgButton size="small" variant="text" onClick={() => openDetail(row)}>
                    <span class="pg-mono" dir="ltr">
                        {disputeReference(row).length > 18 ? `${disputeReference(row).slice(0, 18)}…` : disputeReference(row)}
                    </span>
                </PgButton>
            ),
        },
        {
            key: "attemptId",
            label: "Payment",
            value: (row) => textOrDash(row.attemptId),
            Value: ({ row }: { row: Dispute }) =>
                row.attemptId ? (
                    <PgButton
                        size="small"
                        variant="text"
                        onClick={() =>
                            void router.push({
                                name: portalRouteName("PaymentDetail"),
                                params: { id: row.attemptId! },
                            })
                        }
                    >
                        <span class="pg-mono" dir="ltr">{`${row.attemptId.slice(0, 8)}…`}</span>
                    </PgButton>
                ) : (
                    <>—</>
                ),
        },
        { key: "source", label: "Dispute Source", value: (row) => textOrDash(row.source) },
        {
            key: "status",
            label: "Status",
            sortKey: "status",
            Value: ({ row }: { row: Dispute }) => (
                <StatusBadge status={textOrDash(disputeState(row))} toneOverride={stateTone(disputeState(row))} />
            ),
        },
        {
            key: "amount",
            label: "Amount",
            sortKey: "amount",
            value: (row) => textOrDash(row.amount),
            Value: ({ row }: { row: Dispute }) => (
                <MoneyDisplay amount={row.amount} currency={disputeCurrency(row)} size="sm" />
            ),
        },
        { key: "reasonCode", label: "Reason Code Label", value: (row) => textOrDash(row.reasonCode) },
        { key: "evidenceDueAt", label: "Evidence Deadline", sortKey: "evidenceDueAt", value: (row) => textOrDash(row.evidenceDueAt) },
        {
            key: "evidenceSubmitted",
            label: "Evidence",
            Value: ({ row }: { row: Dispute }) => (
                <StatusBadge
                    status={hasSubmittedEvidence(row) ? "SUBMITTED" : "PENDING"}
                    label={hasSubmittedEvidence(row) ? t("Submitted") : t("Pending")}
                    toneOverride={hasSubmittedEvidence(row) ? "success" : "warning"}
                />
            ),
        },
        {
            key: "actions",
            label: "Actions Column",
            sortable: false,
            Value: ({ row }: { row: Dispute }) => (
                <TableRowActions
                    primaryAction={{
                        label: t("Open"),
                        icon: "mdi-text-search",
                        onClick: () => openDetail(row),
                    }}
                    items={[
                        {
                            key: "respond",
                            label: t("Respond"),
                            icon: "mdi-file-document-edit-outline",
                            disabled: !canRespond.value,
                            onClick: () => {
                                if (!canRespond.value) return;
                                selected.value = row;
                                note.value = "";
                                file.value = null;
                                formError.value = "";
                                attachments.value = [];
                                dialogOpen.value = true;
                                void loadAttachments(row.id);
                            },
                        },
                        {
                            key: "payment",
                            label: t("Open payment"),
                            icon: "mdi-credit-card-outline",
                            hidden: !row.attemptId,
                            onClick: () => {
                                if (row.attemptId) {
                                    void router.push({
                                        name: portalRouteName("PaymentDetail"),
                                        params: { id: row.attemptId },
                                    });
                                }
                            },
                        },
                        {
                            key: "copy",
                            label: t("Copy reference"),
                            icon: "mdi-content-copy",
                            onClick: () => {
                                copyToClipboard(disputeReference(row));
                                showSnackBar({ type: "success", message: t("Copied") });
                            },
                        },
                    ]}
                />
            ),
        },
    ];

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader
                    title={t("Disputes")}
                    subtitle={t("Chargeback cases, evidence, and resolution status.")}
                />

                {/* Server-driven via tableRegistry.Disputes */}
                <DataTable
                    title={t("Disputes")}
                    data={[]}
                    headers={headers}
                    loading={false}
                    showNumber={true}
                    xlsx={true}
                    noElevation={true}
                    refreshKey={refreshKey.value}
                />
            </PgStack>

            <FormModal
                modelValue={dialogOpen.value}
                onUpdate:modelValue={(v: any) => (dialogOpen.value = v)}
                title={selected.value ? disputeReference(selected.value) : t("Dispute")}
                size="md"
                loading={actionLoading.value}
                errorMessage={formError.value}
                submitLabel={t("Submit")}
                onSubmit={() => void submitEvidence()}
            >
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
                <SectionFields title={t("Uploaded evidence")}>
                    {attachmentsLoading.value ? (
                        <ThemedText>{t("Loading…")}</ThemedText>
                    ) : attachments.value.length === 0 ? (
                        <ThemedText class="text-medium-emphasis">{t("No evidence uploaded yet.")}</ThemedText>
                    ) : attachments.value.map((attachment) => (
                        <ThemedView key={attachment.id} style={{ display: "flex", flexDirection: "column", gap: "4px", padding: "8px 0", borderBottom: "1px solid var(--pg-border-subtle)" }}>
                            <ThemedView style={{ display: "flex", gap: "8px", alignItems: "center", flexWrap: "wrap" }}>
                                <ThemedText>{attachment.label}</ThemedText>
                                <StatusBadge status={attachment.avScanStatus ?? "PENDING"} />
                                <MonoRef value={attachment.sha256 ?? ""} truncate={12} />
                                {attachment.byteSize && <ThemedText class="text-medium-emphasis">{attachment.byteSize} B</ThemedText>}
                            </ThemedView>
                            <ThemedView style={{ display: "flex", gap: "6px" }}>
                                <PgButton size="small" variant="text" disabled={attachment.status !== "ACTIVE"} onClick={() => void downloadAttachment(attachment)}>{t("Download")}</PgButton>
                                <PgButton size="small" variant="text" color="error" disabled={!canRespond.value} onClick={() => void deleteAttachment(attachment)}>{t("Delete")}</PgButton>
                            </ThemedView>
                        </ThemedView>
                    ))}
                </SectionFields>
            </FormModal>
        </ScreenContainer>
    );
});

export default DisputesPage;
