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
    PgAutocomplete,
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
import { LedgerRefLink } from "@/components/ledger/LedgerRefLink";
import { SectionFields } from "@pg/ui";
import { formatDateTime, toBadgeTone } from "@/pages/merchants/components/commerceBits";

type CashoutDetailRow = {
    id: string;
    merchantId: string;
    merchantName: string;
    legalName?: string;
    merchantLegalName?: string;
    walletId: string;
    currency: string;
    amount: string;
    state: string;
    destination: Record<string, unknown> | null;
    adjustmentId: string | null;
    adjustmentState: string | null;
    adjustmentJournalEntryId: string | null;
    adjustmentReason?: string | null;
    adjustmentAmount?: string | null;
    walletStatus?: string | null;
    walletBalance?: string | null;
    requestedAt: string;
    createdAt: string;
    updatedAt: string;
    ageHours: number;
    canProcess?: boolean;
    processBlockedReason?: string | null;
};

const PROCESS_CHECKS = [
    { key: "BANK_DETAILS_VERIFIED", label: "Bank details snapshot verified" },
    { key: "WALLET_BALANCE_VERIFIED", label: "Wallet balance and holds verified" },
    { key: "MERCHANT_ACTIVE", label: "Merchant is active and not suspended" },
    { key: "NO_AML_RESTRICTIONS", label: "No AML restriction blocks the payout" },
] as const;

const destinationText = (destination: Record<string, unknown> | null | undefined): string => {
    if (!destination) return "—";
    const bank = String(destination.bank ?? destination.bankName ?? "");
    const account = String(destination.account ?? destination.accountNumber ?? destination.iban ?? "");
    return [bank, account].filter(Boolean).join(" · ") || "—";
};

const formatAge = (hours: number): string => (hours < 24 ? `${hours}h` : `${Math.round(hours / 24)}d`);

/** Cash-out investigation page with focused maker-checker processing dialog. */
export default defineComponent({
    name: "CashoutDetailPage",
    rerender: true,
    setup() {
        const { t } = useLocale();
        const route = useRoute();
        const router = useRouter();
        const cashoutId = computed(() => String(route.params.id ?? ""));
        const detail = ref<CashoutDetailRow | null>(null);
        const loading = ref(true);
        const refreshing = ref(false);
        const error = ref("");
        const processOpen = ref(false);
        const decision = ref<"APPROVE" | "REJECT">("APPROVE");
        const reason = ref("");
        const checklist = ref<Record<string, boolean>>({});
        const actionLoading = ref(false);
        const actionError = ref("");
        const showChecklists = areChecklistsVisible();
        const processSafeguard = useSafeguard("sg-process-cashout");
        const rejectSafeguard = useSafeguard("sg-reject-cashout");
        let sequence = 0;

        const canProcessPermission = computed(() => hasOneOfAuthorities(["cashout.process", "cashout:review"]));
        const canProcess = computed(() => detail.value?.canProcess === true && canProcessPermission.value);
        const checklistComplete = computed(
            () => !showChecklists || PROCESS_CHECKS.every((check) => checklist.value[check.key] === true),
        );

        const load = async (id: string, silent = false) => {
            const mine = ++sequence;
            if (!silent) loading.value = true;
            else refreshing.value = true;
            error.value = "";
            try {
                const response = await api.get(urlsMap.cashoutDetail(id));
                if (mine !== sequence) return;
                const payload = response.data?.data ?? response.data ?? {};
                detail.value = (payload.cashout ?? payload) as CashoutDetailRow;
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
            cashoutId,
            (id) => {
                processOpen.value = false;
                actionError.value = "";
                detail.value = null;
                if (id) void load(id);
            },
            { immediate: true },
        );

        const go = (name: string, params?: Record<string, string>, query?: Record<string, string>) =>
            void router.push({ name: relatedRouteName(route, name), params, query });

        const openProcess = () => {
            decision.value = "APPROVE";
            reason.value = "";
            checklist.value = {};
            actionError.value = "";
            processOpen.value = true;
        };

        const process = async () => {
            const current = detail.value;
            if (!current) return;
            if (!canProcess.value) return;
            actionError.value = "";
            if (!checklistComplete.value) {
                actionError.value = t("Complete all checklist items before processing");
                return;
            }
            if (decision.value === "REJECT" && reason.value.trim().length < 3) {
                actionError.value = t("A rejection reason is required");
                return;
            }
            if (!(await (decision.value === "APPROVE" ? processSafeguard : rejectSafeguard).confirm())) return;
            actionLoading.value = true;
            try {
                await api.post(urlsMap.cashoutProcess(current.id), {
                    decision: decision.value,
                    reason: reason.value.trim() || undefined,
                    checklist: PROCESS_CHECKS.filter((check) => checklist.value[check.key]).map((check) => check.key),
                });
                showSnackBar({
                    type: "success",
                    message: decision.value === "APPROVE" ? t("Cash-out approved") : t("Cash-out rejected"),
                });
                processOpen.value = false;
                await load(current.id, true);
            } catch (cause) {
                actionError.value = extractApiErrorMessage(cause);
                showSnackBar({ type: "error", message: extractApiErrorMessage(cause) });
            } finally {
                actionLoading.value = false;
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
                            amount: row.amount,
                            currency: row.currency,
                            state: row.state,
                            merchantId: row.merchantId,
                            merchantName: row.merchantName,
                            walletId: row.walletId,
                            requestedAt: row.requestedAt,
                            updatedAt: row.updatedAt,
                            adjustmentId: row.adjustmentId,
                            adjustmentState: row.adjustmentState,
                            url: window.location.href,
                        },
                        null,
                        2,
                    ),
                );
                showSnackBar({ type: "success", message: t("Cash-out summary copied") });
            } catch {
                showSnackBar({ type: "error", message: t("Could not copy to the clipboard") });
            }
        };

        const metrics = computed<MetricItem[]>(() => {
            const row = detail.value;
            if (!row) return [];
            return [
                { key: "amount", label: t("Amount"), moneyAmount: row.amount, currency: row.currency },
                {
                    key: "walletBalance",
                    label: t("Wallet balance"),
                    ...(row.walletBalance ? { moneyAmount: row.walletBalance, currency: row.currency } : { value: t("Unavailable") }),
                },
                {
                    key: "age",
                    label: t("Age since request"),
                    value: formatAge(row.ageHours),
                    subLabel: formatDateTime(row.requestedAt),
                    badge: row.ageHours >= 72 && ["PENDING", "PROCESSING"].includes(row.state) ? t("Overdue") : undefined,
                    badgeTone: row.ageHours >= 72 ? "danger" : undefined,
                },
            ];
        });

        const body = (): VNodeChild => {
            const row = detail.value;
            if (!row) return null;
            return (
                <PgStack gap="lg">
                    {!row.canProcess && row.state !== "PENDING" && (
                        <PgAlert tone="neutral" density="compact">
                            {t("Only a PENDING cash-out can be processed. This request is read-only.")}
                        </PgAlert>
                    )}
                    {row.processBlockedReason && row.state === "PENDING" && (
                        <PgAlert tone="warning" density="compact">
                            {formatHumanStatus(row.processBlockedReason)}
                        </PgAlert>
                    )}
                    <MetricStrip items={metrics.value} ariaLabel={t("Cash-out summary")} />
                    <div
                        style={{
                            display: "grid",
                            gridTemplateColumns: "repeat(auto-fit, minmax(min(360px, 100%), 1fr))",
                            gap: "var(--pg-space-section)",
                            alignItems: "start",
                        }}
                    >
                        <SurfaceCard title={t("Request context")}>
                            <DescriptionList
                                items={[
                                    { label: t("Cash-out ID"), value: <MonoRef value={row.id} /> },
                                    {
                                        label: t("Merchant"),
                                        value: (
                                            <PgButton size="small" variant="text" onClick={() => go("MerchantDetail", { id: row.merchantId })}>
                                                {row.merchantName || row.merchantLegalName || row.merchantId}
                                            </PgButton>
                                        ),
                                    },
                                    { label: t("Legal name"), value: row.merchantLegalName || row.legalName || "—" },
                                    {
                                        label: t("Wallet"),
                                        value: (
                                            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                <PgButton size="small" variant="text" onClick={() => go("WalletDetail", { id: row.walletId })}>
                                                    {t("Open wallet")}
                                                </PgButton>
                                                <MonoRef value={row.walletId} truncate={16} />
                                                {row.walletStatus && (
                                                    <StatusBadge
                                                        status={row.walletStatus}
                                                        label={formatHumanStatus(row.walletStatus)}
                                                        toneOverride={toBadgeTone(row.walletStatus)}
                                                    />
                                                )}
                                            </span>
                                        ),
                                    },
                                    { label: t("Destination"), value: destinationText(row.destination) },
                                    { label: t("Requested"), value: formatDateTime(row.requestedAt) },
                                    { label: t("Last updated"), value: formatDateTime(row.updatedAt) },
                                    { label: t("Age"), value: formatAge(row.ageHours) },
                                ]}
                            />
                        </SurfaceCard>

                        <SurfaceCard title={t("Adjustment and ledger")}>
                            {row.adjustmentId ? (
                                <DescriptionList
                                    items={[
                                        {
                                            label: t("Adjustment"),
                                            value: (
                                                <span style={{ display: "inline-flex", alignItems: "center", gap: "6px", flexWrap: "wrap" }}>
                                                    <PgButton size="small" variant="text" onClick={() => go("AdjustmentDetail", { id: row.adjustmentId! })}>
                                                        {t("Open adjustment")}
                                                    </PgButton>
                                                    {row.adjustmentState && (
                                                        <StatusBadge
                                                            status={row.adjustmentState}
                                                            label={formatHumanStatus(row.adjustmentState)}
                                                            toneOverride={toBadgeTone(row.adjustmentState)}
                                                        />
                                                    )}
                                                </span>
                                            ),
                                        },
                                        {
                                            label: t("Adjustment amount"),
                                            value:
                                                row.adjustmentAmount !== null && row.adjustmentAmount !== undefined ? (
                                                    <MoneyDisplay amount={row.adjustmentAmount} currency={row.currency} size="sm" colorSign />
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
                                    ]}
                                />
                            ) : (
                                <PgAlert tone="info" density="compact">
                                    {t("No adjustment has been created yet. Approving this cash-out debits the wallet and creates a subtraction adjustment.")}
                                </PgAlert>
                            )}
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
                            title={row ? row.merchantName || row.merchantLegalName || t("Cash-out") : t("Cash-out")}
                            subtitle={row ? `${t("Cash-out")} · ${row.currency}` : ""}
                            badge={row ? row.state : undefined}
                            badgeLabel={row ? formatHumanStatus(row.state) : undefined}
                            badgeTone={row ? toBadgeTone(row.state) : "neutral"}
                            breadcrumbs={[
                                { label: t("Cash-Outs"), to: { name: relatedRouteName(route, "CashOuts") } },
                                { label: row ? row.id.slice(0, 8) + "…" : t("Cash-out") },
                            ]}
                            v-slots={{
                                meta: () =>
                                    row ? (
                                        <>
                                            <MonoRef value={row.id} truncate={26} />
                                            {row.adjustmentState && (
                                                <StatusBadge
                                                    status={row.adjustmentState}
                                                    label={formatHumanStatus(row.adjustmentState)}
                                                    toneOverride={toBadgeTone(row.adjustmentState)}
                                                    showDot={false}
                                                />
                                            )}
                                            <span>{formatDateTime(row.requestedAt)}</span>
                                        </>
                                    ) : null,
                            }}
                        >
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-arrow-left"
                                onClick={() => goBack(router, { name: relatedRouteName(route, "CashOuts") })}
                            >
                                {t("Cash-Outs")}
                            </PgButton>
                            <PgButton variant="tonal" prependIcon="mdi-refresh" loading={refreshing.value} disabled={!row} onClick={() => cashoutId.value && void load(cashoutId.value, true)}>
                                {t("Refresh")}
                            </PgButton>
                            <PgButton variant="tonal" prependIcon="mdi-content-copy" disabled={!row} onClick={() => void copySummary()}>
                                {t("Copy summary")}
                            </PgButton>
                            {canProcess.value && (
                                <PgButton variant="primary" prependIcon="mdi-cash-fast" onClick={openProcess}>
                                    {t("Process")}
                                </PgButton>
                            )}
                        </PageHeader>

                        {loading.value && !row ? (
                            <StateView loading />
                        ) : error.value ? (
                            <StateView error={error.value} onRetry={() => cashoutId.value && void load(cashoutId.value)} />
                        ) : row ? (
                            body()
                        ) : null}
                    </PgStack>

                    <FormModal
                        modelValue={processOpen.value}
                        onUpdate:modelValue={(value: boolean) => (processOpen.value = value)}
                        title={t("Finance decision")}
                        size="md"
                        loading={actionLoading.value}
                        danger={decision.value === "REJECT"}
                        errorMessage={actionError.value}
                        submitLabel={decision.value === "APPROVE" ? t("Approve cash-out") : t("Reject cash-out")}
                        cancelLabel={t("Close")}
                        onSubmit={() => void process()}
                    >
                        <FormChecklist
                            checks={[...PROCESS_CHECKS]}
                            modelValue={checklist.value}
                            onUpdate:modelValue={(value: Record<string, boolean>) => (checklist.value = value)}
                            show={showChecklists}
                            title={t("Process checklist")}
                            complete={checklistComplete.value}
                            incompleteMessage={t("Complete all checklist items before processing")}
                        />
                        <SectionFields title={t("Finance decision")}>
                            <FormField label={t("Decision")} required sensitiveMakerChecker>
                                <PgAutocomplete
                                    items={[
                                        { title: t("Approve and execute"), value: "APPROVE" },
                                        { title: t("Reject and release"), value: "REJECT" },
                                    ]}
                                    modelValue={decision.value}
                                    onUpdate:modelValue={(value: string) => (decision.value = value as "APPROVE" | "REJECT")}
                                    hideDetails
                                />
                            </FormField>
                            <FormField label={t("Decision reason")} hint={t("Required for rejection.")} sensitiveMakerChecker>
                                <PgTextarea
                                    rows={3}
                                    modelValue={reason.value}
                                    onUpdate:modelValue={(value: string) => (reason.value = value)}
                                    hideDetails
                                />
                            </FormField>
                        </SectionFields>
                    </FormModal>
                </PgPage>
            );
        };
    },
});
