import { computed, ref, watch, type VNodeChild } from "vue";
import { useRoute, useRouter } from "vue-router";
import { defineComponent } from "@/utils/dc";
import { useLocale } from "@/utils/vael-compat";
import {
    DescriptionList,
    FormChecklist,
    FormField,
    FormModal,
    MetricStrip,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgButton,
    PgPage,
    PgStack,
    PgTextarea,
    StateView,
    StatusBadge,
    SurfaceCard,
    formatHumanStatus,
    type MetricItem,
} from "@pg/ui";
import { api } from "@/state/api";
import { hasOneOfAuthorities } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { areChecklistsVisible } from "@/constants/env";
import { goBack, relatedRouteName } from "@/utils/navigation";
import { useSafeguard } from "@/components/guide/useSafeguard";
import { loadCards } from "@/content/guide";
import { LedgerRefLink } from "@/components/ledger/LedgerRefLink";
import { formatDateTime, toBadgeTone } from "@/pages/merchants/components/commerceBits";

type AdjustmentDetail = {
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

const REVERSE_CHECKS = [
    { key: "ORIGINAL_ENTRY_VERIFIED", label: "Executed journal entry verified" },
    { key: "WALLET_BALANCE_REVIEWED", label: "Merchant wallet impact reviewed" },
    { key: "REASON_DOCUMENTED", label: "Reversal reason documented" },
    { key: "REVERSAL_AUTHORIZED", label: "Four-eyes reversal confirmed" },
] as const;

const REVERSIBLE_TYPES = ["MANUAL_CREDIT", "MANUAL_DEBIT", "CASHOUT_SUBTRACTION", "CHARGEBACK", "REFUND"];

/** Safeguard cards are optional content: only open the dialog when the card exists. */
const hasSafeguardCard = async (id: string): Promise<boolean> => {
    const cards = await loadCards().catch(() => []);
    return cards.some((card) => card.id === id);
};

/** Adjustment investigation page with focused four-eyes reversal dialog. */
export default defineComponent({
    name: "AdjustmentDetailPage",
    rerender: true,
    setup() {
        const { t } = useLocale();
        const route = useRoute();
        const router = useRouter();
        const adjustmentId = computed(() => String(route.params.id ?? ""));
        const detail = ref<AdjustmentDetail | null>(null);
        const loading = ref(true);
        const refreshing = ref(false);
        const error = ref("");
        const reverseOpen = ref(false);
        const reverseReason = ref("");
        const reverseError = ref("");
        const reverseChecklist = ref<Record<string, boolean>>({});
        const reverseSaving = ref(false);
        const showChecklists = areChecklistsVisible();
        const reverseSafeguard = useSafeguard("sg-reverse-adjustment");
        let sequence = 0;

        const canWriteFinance = computed(() => hasOneOfAuthorities(["finance:write"]));
        // Mirrors the core reversal guard: unsupported types (and CORRECTION outside a merchant wallet) return 409.
        const canReverse = computed(() => {
            const row = detail.value;
            if (!row || row.state !== "EXECUTED") return false;
            if (row.type === "CORRECTION") return row.targetAccountType === "MERCHANT_WALLET";
            return REVERSIBLE_TYPES.includes(row.type);
        });
        const reverseChecklistComplete = computed(
            () => !showChecklists || REVERSE_CHECKS.every((check) => reverseChecklist.value[check.key] === true),
        );

        const load = async (id: string, silent = false) => {
            const mine = ++sequence;
            if (!silent) loading.value = true;
            else refreshing.value = true;
            error.value = "";
            try {
                const response = await api.get(urlsMap.adjustmentDetail(id));
                if (mine !== sequence) return;
                const payload = response.data?.data ?? response.data ?? {};
                detail.value = (payload.adjustment ?? payload) as AdjustmentDetail;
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
            adjustmentId,
            (id) => {
                reverseOpen.value = false;
                reverseError.value = "";
                detail.value = null;
                if (id) void load(id);
            },
            { immediate: true },
        );

        const go = (name: string, params?: Record<string, string>, query?: Record<string, string>) =>
            void router.push({ name: relatedRouteName(route, name), params, query });

        const openReverseModal = () => {
            reverseReason.value = "";
            reverseError.value = "";
            reverseChecklist.value = {};
            reverseOpen.value = true;
        };

        const submitReverse = async () => {
            const row = detail.value;
            if (!row || reverseSaving.value) return;
            reverseError.value = "";
            if (reverseReason.value.trim().length < 2) {
                reverseError.value = t("Reversal reason is required");
                return;
            }
            if (!reverseChecklistComplete.value) {
                reverseError.value = t("Complete all reversal checklist items before submitting");
                return;
            }
            if (showChecklists && (await hasSafeguardCard("sg-reverse-adjustment")) && !(await reverseSafeguard.confirm())) return;
            reverseSaving.value = true;
            try {
                const response = await api.post(urlsMap.adjustmentReverse(row.id), {
                    reason: reverseReason.value.trim(),
                    checklist: REVERSE_CHECKS.filter((check) => reverseChecklist.value[check.key]).map((check) => check.key),
                });
                const payload = response.data?.data ?? response.data ?? {};
                reverseOpen.value = false;
                showSnackBar({
                    type: "success",
                    message: payload.approvalRequestId
                        ? `${t("Adjustment reversal proposed")} · ${String(payload.approvalRequestId).slice(0, 8)}`
                        : t("Adjustment reversal proposed"),
                });
                await load(row.id, true);
            } catch (cause) {
                reverseError.value = extractApiErrorMessage(cause);
            } finally {
                reverseSaving.value = false;
            }
        };

        const copySummary = async () => {
            const row = detail.value;
            if (!row) return;
            try {
                await navigator.clipboard.writeText(
                    JSON.stringify(
                        {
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
                            url: window.location.href,
                        },
                        null,
                        2,
                    ),
                );
                showSnackBar({ type: "success", message: t("Adjustment summary copied") });
            } catch {
                showSnackBar({ type: "error", message: t("Could not copy to the clipboard") });
            }
        };

        const metrics = computed<MetricItem[]>(() => {
            const row = detail.value;
            if (!row) return [];
            return [
                { key: "amount", label: t("Amount"), moneyAmount: row.amount, currency: row.currency },
                ...(row.disputeAmount
                    ? [
                          {
                              key: "disputeAmount",
                              label: t("Dispute amount"),
                              moneyAmount: row.disputeAmount,
                              currency: row.currency,
                          },
                      ]
                    : []),
                {
                    key: "createdAt",
                    label: t("Created"),
                    value: formatDateTime(row.createdAt).split(",")[0] ?? "—",
                    subLabel: formatDateTime(row.createdAt),
                },
                {
                    key: "executedAt",
                    label: t("Executed"),
                    value: row.executedAt ? (formatDateTime(row.executedAt).split(",")[0] ?? "—") : t("Not executed"),
                    subLabel: row.executedAt ? formatDateTime(row.executedAt) : undefined,
                },
            ];
        });

        const body = (): VNodeChild => {
            const row = detail.value;
            if (!row) return null;
            return (
                <PgStack gap="lg">
                    {row.state !== "EXECUTED" && (
                        <PgAlert tone="info" density="compact">
                            {t("This adjustment has not executed yet. Only executed adjustments can be reversed, and every reversal requires a separate four-eyes approval.")}
                        </PgAlert>
                    )}
                    <MetricStrip items={metrics.value} ariaLabel={t("Adjustment summary")} />
                    <div
                        style={{
                            display: "grid",
                            gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))",
                            gap: "var(--pg-space-section)",
                            alignItems: "start",
                        }}
                    >
                        <SurfaceCard title={t("Adjustment context")}>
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
                                        label: t("Source attempt"),
                                        value: row.sourceAttemptId ? (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <PgButton size="small" variant="text" onClick={() => go("PaymentAttemptDetail", { id: row.sourceAttemptId! })}>
                                                    {t("Open payment attempt")}
                                                </PgButton>
                                                <MonoRef value={row.sourceAttemptReference || row.sourceAttemptId} truncate={20} />
                                            </span>
                                        ) : (
                                            row.sourceAttemptReference || "—"
                                        ),
                                    },
                                    { label: t("Attempt status"), value: row.sourceAttemptStatus ? formatHumanStatus(row.sourceAttemptStatus) : "—" },
                                    {
                                        label: t("Dispute"),
                                        value: row.disputeId ? (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <PgButton size="small" variant="text" onClick={() => go("DisputeDetail", { id: row.disputeId! })}>
                                                    {row.disputeReference || t("Open dispute")}
                                                </PgButton>
                                                {row.disputeStatus && (
                                                    <StatusBadge
                                                        status={row.disputeStatus}
                                                        label={formatHumanStatus(row.disputeStatus)}
                                                        toneOverride={toBadgeTone(row.disputeStatus)}
                                                        showDot={false}
                                                    />
                                                )}
                                            </span>
                                        ) : (
                                            row.disputeReference || "—"
                                        ),
                                    },
                                    {
                                        label: t("Dispute amount"),
                                        value: row.disputeAmount ? (
                                            <MoneyDisplay amount={row.disputeAmount} currency={row.currency} size="sm" colorSign />
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    {
                                        label: t("Target account"),
                                        value: (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <PgButton size="small" variant="text" onClick={() => go("GlAccountDetail", { id: row.targetGlAccountId })}>
                                                    {row.targetAccountType || t("Open GL account")}
                                                </PgButton>
                                                <span>{row.currency}</span>
                                            </span>
                                        ),
                                    },
                                    { label: t("Reverse commission"), value: row.reverseCommission ? t("Yes") : t("No") },
                                    { label: t("Reason"), value: row.reason || "—" },
                                    { label: t("Created"), value: formatDateTime(row.createdAt) },
                                    { label: t("Executed"), value: row.executedAt ? formatDateTime(row.executedAt) : t("Not executed") },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Approval and ledger")}>
                            <DescriptionList
                                items={[
                                    {
                                        label: t("Approval request"),
                                        value: row.approvalRequestId ? (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <PgButton size="small" variant="text" onClick={() => go("Approvals")}>
                                                    {t("Open approvals")}
                                                </PgButton>
                                                <MonoRef value={row.approvalRequestId} truncate={18} />
                                            </span>
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    {
                                        label: t("Approval state"),
                                        value: row.approvalState ? (
                                            <StatusBadge
                                                status={row.approvalState}
                                                label={formatHumanStatus(row.approvalState)}
                                                toneOverride={toBadgeTone(row.approvalState)}
                                            />
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    {
                                        label: t("Checker"),
                                        value: row.approval?.checkerUserId || row.checkerUserId || "—",
                                    },
                                    { label: t("Rejection reason"), value: row.approval?.rejectionReason || "—" },
                                    {
                                        label: t("Journal entry"),
                                        value: row.journalEntryId ? (
                                            <LedgerRefLink
                                                value={row.journalEntryId}
                                                truncate={22}
                                                label={t("Open journal entry")}
                                                onOpen={(id: string) => go("JournalEntryDetail", { id })}
                                            />
                                        ) : (
                                            "—"
                                        ),
                                    },
                                    { label: t("Journal type"), value: row.journalEntry?.refType || "—" },
                                    {
                                        label: t("Journal reference"),
                                        value: row.journalEntry?.refId ? <MonoRef value={row.journalEntry.refId} truncate={22} /> : "—",
                                    },
                                    {
                                        label: t("External dispute ref"),
                                        value: row.externalDisputeRef ? <MonoRef value={row.externalDisputeRef} truncate={22} /> : "—",
                                    },
                                    {
                                        label: t("Provider refund ref"),
                                        value: row.providerRefundRef ? <MonoRef value={row.providerRefundRef} truncate={22} /> : "—",
                                    },
                                    { label: t("Drafted by"), value: row.draftedBySystem ? t("System draft") : t("Manual draft") },
                                ]}
                            />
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
                            title={row ? `${row.type} · ${row.amount} ${row.currency}` : t("Adjustment")}
                            subtitle={row ? row.merchantName || row.merchantId || "" : ""}
                            badge={row ? row.state : undefined}
                            badgeLabel={row ? formatHumanStatus(row.state) : undefined}
                            badgeTone={row ? toBadgeTone(row.state) : "neutral"}
                            breadcrumbs={[
                                { label: t("Adjustments"), to: { name: relatedRouteName(route, "Adjustments") } },
                                { label: row ? row.type : t("Adjustment") },
                            ]}
                            v-slots={{
                                meta: () =>
                                    row ? (
                                        <>
                                            <MonoRef value={row.id} truncate={26} />
                                            {row.approvalState && (
                                                <StatusBadge
                                                    status={row.approvalState}
                                                    label={`${t("Approval")} ${row.approvalState}`}
                                                    toneOverride={toBadgeTone(row.approvalState)}
                                                    showDot={false}
                                                />
                                            )}
                                            {row.draftedBySystem && (
                                                <StatusBadge status="SYSTEM_DRAFT" label={t("System draft")} toneOverride="info" showDot={false} />
                                            )}
                                        </>
                                    ) : null,
                            }}
                        >
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-arrow-left"
                                onClick={() => goBack(router, { name: relatedRouteName(route, "Adjustments") })}
                            >
                                {t("Adjustments")}
                            </PgButton>
                            <PgButton variant="tonal" prependIcon="mdi-refresh" loading={refreshing.value} disabled={!row} onClick={() => adjustmentId.value && void load(adjustmentId.value, true)}>
                                {t("Refresh")}
                            </PgButton>
                            <PgButton variant="tonal" prependIcon="mdi-content-copy" disabled={!row} onClick={() => void copySummary()}>
                                {t("Copy summary")}
                            </PgButton>
                            {row && canWriteFinance.value && canReverse.value && (
                                <PgButton variant="primary" prependIcon="mdi-restore" onClick={openReverseModal}>
                                    {t("Reverse adjustment")}
                                </PgButton>
                            )}
                        </PageHeader>

                        {loading.value && !row ? (
                            <StateView loading />
                        ) : error.value ? (
                            <StateView error={error.value} onRetry={() => adjustmentId.value && void load(adjustmentId.value)} />
                        ) : row ? (
                            body()
                        ) : null}
                    </PgStack>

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
                </PgPage>
            );
        };
    },
});
