import { dc } from "@/utils/dc";
import { computed, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import {
    DescriptionList,
    EmptyState,
    MetaPill,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgButton,
    PgMetricStrip,
    PgPage as ScreenContainer,
    PgProviderBadge,
    PgStack,
    SegmentedTabs,
    StateView,
    StatusBadge,
    SurfaceCard,
    type MetricItem,
    type TableHeader,
} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { copyToClipboard } from "@/utils/common";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { formatTimestamp } from "@/features/links/linkTypes";

type Tab = "OVERVIEW" | "TIMELINE" | "ADJUSTMENTS" | "DISPUTES";

type PaymentAttempt = {
    id: string;
    reference: string;
    linkId?: string | null;
    applicationId?: string | null;
    railId?: string | null;
    railCode?: string | null;
    env?: string | null;
    mode?: string | null;
    subMode?: string | null;
    status: string;
    substatus?: string | null;
    canonicalError?: string | null;
    gatewayReference?: string | null;
    providerReference?: string | null;
    networkReference?: string | null;
    providerSource?: string | null;
    providerEnvironment?: string | null;
    providerIdentity?: Record<string, unknown> | null;
    requestedAmount?: string | null;
    surchargeAmount?: string | null;
    totalChargedAmount?: string | null;
    settledAmount?: string | null;
    platformCommissionAmount?: string | null;
    netMerchantAmount?: string | null;
    feeBearer?: string | null;
    settlementTarget?: string | null;
    currency?: string | null;
    customerLabel?: string | null;
    createdAt?: string | null;
    expiresAt?: string | null;
    terminalAt?: string | null;
    confirmedAt?: string | null;
};

type PaymentAdjustment = {
    id: string;
    type: string;
    state: string;
    amount: string;
    reason?: string | null;
    providerRefundRef?: string | null;
    disputeId?: string | null;
    createdAt?: string | null;
    updatedAt?: string | null;
};

type PaymentDispute = {
    id: string;
    externalDisputeRef?: string | null;
    source?: string | null;
    reasonCode?: string | null;
    amount: string;
    currency?: string | null;
    status: string;
    openedAt?: string | null;
    evidenceDueAt?: string | null;
    outcomeAt?: string | null;
};

type TimelineEvent = {
    createdAt?: string | null;
    phase?: string | null;
    stepOrder?: number | null;
    httpStatus?: number | null;
    durationMs?: number | null;
    outcome?: string | null;
};

type PaymentDetailResponse = {
    attempt: PaymentAttempt;
    rail?: { code?: string | null; nameEn?: string | null; nameAr?: string | null } | null;
    gateway?: {
        code?: string | null;
        name?: string | null;
        providerFamily?: string | null;
        providerSource?: string | null;
        providerEnvironment?: string | null;
    } | null;
    link?: { id: string; key: string; title?: string | null; applicationId?: string | null; walletId?: string | null } | null;
    application?: { id: string; name: string; status: string } | null;
    wallet?: { id: string; name?: string | null; currency: string; status: string } | null;
    adjustments?: PaymentAdjustment[];
    refundedAmount?: string | null;
    refundableAmount?: string | null;
    postingStatus?: "SETTLED" | "RECONCILIATION_PENDING" | "PENDING" | null;
    disputes?: PaymentDispute[];
    timeline?: TimelineEvent[];
};

const statusTone = (status: string) => {
    switch (status) {
        case "SUCCEEDED":
            return "success" as const;
        case "FAILED":
        case "BLOCKED":
        case "CANCELLED":
            return "danger" as const;
        case "UNKNOWN":
        case "VERIFYING":
            return "warning" as const;
        default:
            return "info" as const;
    }
};

const PaymentDetailPage = dc(() => {
    const { t, current } = useLocale();
    const route = useRoute();
    const router = useRouter();
    const detail = ref<PaymentDetailResponse | null>(null);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const tab = ref<Tab>("OVERVIEW");

    const locale = computed<"ar" | "en">(() => (current.value === "ar" ? "ar" : "en"));
    const attemptId = () => String(route.params.id ?? "");

    const load = async () => {
        const id = attemptId();
        if (!id) return;
        loading.value = true;
        error.value = null;
        try {
            const response = await api.get(urlsMap.paymentDetail(id));
            detail.value = (response.data?.data ?? response.data ?? null) as PaymentDetailResponse | null;
        } catch (e) {
            error.value = extractApiErrorMessage(e);
            detail.value = null;
        } finally {
            loading.value = false;
        }
    };

    void load();
    watch(() => route.params.id, () => void load());

    const currency = computed(() => detail.value?.attempt.currency || detail.value?.wallet?.currency || "LYD");
    const railLabel = computed(() => {
        const r = detail.value?.rail;
        if (!r) return detail.value?.attempt.railCode || "—";
        const localized = locale.value === "ar" ? r.nameAr : r.nameEn;
        return localized && r.code ? `${localized} (${r.code})` : localized || r.code || "—";
    });
    const gatewayLabel = computed(() => {
        const g = detail.value?.gateway;
        if (!g) return "—";
        return g.name && g.code ? `${g.name} (${g.code})` : g.name || g.code || "—";
    });
    const providerSource = computed(
        () =>
            detail.value?.attempt.providerSource ??
            (detail.value?.attempt.providerIdentity?.providerSource as string | undefined) ??
            detail.value?.gateway?.providerSource ??
            "",
    );
    const providerEnv = computed(
        () =>
            detail.value?.attempt.providerEnvironment ??
            (detail.value?.attempt.providerIdentity?.providerEnvironment as string | undefined) ??
            detail.value?.gateway?.providerEnvironment ??
            "",
    );

    const metrics = computed<MetricItem[]>(() => {
        const a = detail.value?.attempt;
        if (!a) return [];
        return [
            { key: "charged", label: t("Amount"), moneyAmount: a.totalChargedAmount ?? a.requestedAmount ?? "0.0000", currency: currency.value },
            { key: "settled", label: t("Settled"), moneyAmount: a.settledAmount ?? "0.0000", currency: currency.value },
            { key: "surcharge", label: t("Service Fee"), moneyAmount: a.surchargeAmount ?? "0.0000", currency: currency.value },
            { key: "commission", label: t("Commission"), moneyAmount: a.platformCommissionAmount ?? "0.0000", currency: currency.value },
            { key: "net", label: t("Net"), moneyAmount: a.netMerchantAmount ?? "0.0000", currency: currency.value },
            { key: "refunded", label: t("Refunded"), moneyAmount: detail.value?.refundedAmount ?? "0.0000", currency: currency.value },
            { key: "refundable", label: t("Refundable"), moneyAmount: detail.value?.refundableAmount ?? "0.0000", currency: currency.value },
        ];
    });

    const tabs = computed(() => [
        { value: "OVERVIEW", label: t("Overview") },
        { value: "TIMELINE", label: `${t("Timeline")} (${detail.value?.timeline?.length ?? 0})` },
        { value: "ADJUSTMENTS", label: `${t("Adjustments")} (${detail.value?.adjustments?.length ?? 0})` },
        { value: "DISPUTES", label: `${t("Disputes")} (${detail.value?.disputes?.length ?? 0})` },
    ]);

    const timelineHeaders = computed<TableHeader<TimelineEvent>[]>(() => [
        { key: "createdAt", label: "Created At", value: (row) => formatTimestamp(row.createdAt, locale.value) },
        { key: "phase", label: "Phase", value: (row) => row.phase || "—" },
        { key: "stepOrder", label: "Step", value: (row) => (row.stepOrder !== null && row.stepOrder !== undefined ? String(row.stepOrder) : "—") },
        { key: "httpStatus", label: "HTTP", value: (row) => (row.httpStatus !== null && row.httpStatus !== undefined ? String(row.httpStatus) : "—") },
        { key: "durationMs", label: "Duration", value: (row) => (row.durationMs !== null && row.durationMs !== undefined ? `${row.durationMs} ms` : "—") },
        {
            key: "outcome",
            label: "Outcome",
            Value: ({ row }) => (row.outcome ? <StatusBadge status={row.outcome} /> : <>—</>),
        },
    ]);

    const adjustmentHeaders = computed<TableHeader<PaymentAdjustment>[]>(() => [
        { key: "type", label: "Type", value: (row) => row.type || "—" },
        { key: "state", label: "State", Value: ({ row }) => <StatusBadge status={row.state || "—"} /> },
        { key: "amount", label: "Amount", Value: ({ row }) => <MoneyDisplay amount={row.amount} currency={currency.value} size="sm" /> },
        { key: "reason", label: "Reason", value: (row) => row.reason || "—" },
        {
            key: "providerRefundRef",
            label: "Provider Ref",
            Value: ({ row }) => (row.providerRefundRef ? <MonoRef value={row.providerRefundRef} truncate={18} /> : <>—</>),
        },
        { key: "createdAt", label: "Created At", value: (row) => formatTimestamp(row.createdAt, locale.value) },
    ]);

    const disputeHeaders = computed<TableHeader<PaymentDispute>[]>(() => [
        {
            key: "externalDisputeRef",
            label: "Reference",
            Value: ({ row }) => <MonoRef value={row.externalDisputeRef || row.id} truncate={18} />,
        },
        { key: "status", label: "Status", Value: ({ row }) => <StatusBadge status={row.status || "—"} /> },
        { key: "source", label: "Dispute Source", value: (row) => row.source || "—" },
        { key: "reasonCode", label: "Reason Code Label", value: (row) => row.reasonCode || "—" },
        { key: "amount", label: "Amount", Value: ({ row }) => <MoneyDisplay amount={row.amount} currency={row.currency || currency.value} size="sm" /> },
        { key: "evidenceDueAt", label: "Evidence Deadline", value: (row) => formatTimestamp(row.evidenceDueAt, locale.value) },
        {
            key: "actions",
            label: "Actions Column",
            Value: ({ row }) => (
                <PgButton size="small" variant="tonal" onClick={() => void router.push({ name: "DisputeDetail", params: { id: row.id } })}>
                    {t("Open")}
                </PgButton>
            ),
        },
    ]);

    const copyRef = (value: string | null | undefined) => {
        if (!value) return;
        copyToClipboard(value);
        showSnackBar({ type: "success", message: t("Copied") });
    };

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader
                    title={t("Payment Details")}
                    subtitle={detail.value?.attempt.reference ?? attemptId()}
                    badge="LIVE"
                    badgeTone="info"
                    breadcrumbs={[
                        { label: t("Payments"), to: "/portal/payments" },
                        { label: detail.value?.attempt.reference ?? attemptId() },
                    ]}
                >
                    <div class="d-flex flex-wrap ga-2">
                        <PgButton variant="tonal" prependIcon="mdi-refresh" onClick={() => void load()}>
                            {t("Refresh")}
                        </PgButton>
                        {detail.value?.attempt.reference ? (
                            <PgButton variant="tonal" prependIcon="mdi-content-copy" onClick={() => copyRef(detail.value?.attempt.reference)}>
                                {t("Copy reference")}
                            </PgButton>
                        ) : null}
                        {detail.value?.link?.id ? (
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-link-variant"
                                onClick={() => void router.push({ name: "LinkDetail", params: { id: detail.value!.link!.id } })}
                            >
                                {t("Open payment link")}
                            </PgButton>
                        ) : null}
                        {detail.value?.application?.id ? (
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-apps"
                                onClick={() => void router.push({ name: "ApplicationDetail", params: { id: detail.value!.application!.id } })}
                            >
                                {t("Open application")}
                            </PgButton>
                        ) : null}
                    </div>
                </PageHeader>

                {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}

                {detail.value?.postingStatus === "RECONCILIATION_PENDING" ? (
                    <PgAlert tone="warning">
                        {t("Settlement reconciliation is pending for this payment. Your wallet balance is being verified by finance operations.")}
                    </PgAlert>
                ) : null}

                <StateView loading={loading.value} minHeight="220px">
                    {detail.value ? (
                        <PgStack gap="md">
                            <PgMetricStrip items={metrics.value} />

                            <div class="d-flex flex-wrap ga-2 align-center">
                                <StatusBadge
                                    status={detail.value.attempt.status}
                                    toneOverride={statusTone(detail.value.attempt.status)}
                                />
                                {detail.value.attempt.substatus ? (
                                    <MetaPill color="warning">{detail.value.attempt.substatus}</MetaPill>
                                ) : null}
                                {detail.value.attempt.canonicalError ? (
                                    <MetaPill color="danger">{detail.value.attempt.canonicalError}</MetaPill>
                                ) : null}
                                {providerSource.value || providerEnv.value ? (
                                    <PgProviderBadge
                                        providerSource={providerSource.value}
                                        providerEnvironment={providerEnv.value}
                                        executionPlane="LIVE"
                                        showEnvironment={true}
                                        showPlane={true}
                                        size="sm"
                                    />
                                ) : null}
                            </div>

                            <SegmentedTabs
                                modelValue={tab.value}
                                tabs={tabs.value}
                                onUpdate:modelValue={(value: string) => (tab.value = value as Tab)}
                            />

                            {tab.value === "OVERVIEW" ? (
                                <PgStack gap="md">
                                    <SurfaceCard title={t("Payment")}>
                                        <DescriptionList
                                            columns={2}
                                            items={[
                                                { label: t("Reference"), value: <MonoRef value={detail.value.attempt.reference} /> },
                                                { label: t("Status"), value: <StatusBadge status={detail.value.attempt.status} toneOverride={statusTone(detail.value.attempt.status)} /> },
                                                { label: t("Rail"), value: railLabel.value },
                                                { label: t("Gateway"), value: gatewayLabel.value },
                                                { label: t("Mode"), value: detail.value.attempt.mode || "—" },
                                                { label: t("Sub-mode"), value: detail.value.attempt.subMode || "—" },
                                                { label: t("Fee Bearer"), value: detail.value.attempt.feeBearer ? detail.value.attempt.feeBearer.replaceAll("_", " ") : "—" },
                                                { label: t("Settlement Target"), value: detail.value.attempt.settlementTarget ? detail.value.attempt.settlementTarget.replaceAll("_", " ") : "—" },
                                                { label: t("Customer"), value: detail.value.attempt.customerLabel || "—" },
                                                { label: t("Outcome code"), value: detail.value.attempt.canonicalError || "—" },
                                                {
                                                    label: t("Provider Ref"),
                                                    value: detail.value.attempt.providerReference ? <MonoRef value={detail.value.attempt.providerReference} /> : "—",
                                                },
                                                {
                                                    label: t("Gateway Reference"),
                                                    value: detail.value.attempt.gatewayReference ? <MonoRef value={detail.value.attempt.gatewayReference} /> : "—",
                                                },
                                                {
                                                    label: t("Network Reference"),
                                                    value: detail.value.attempt.networkReference ? <MonoRef value={detail.value.attempt.networkReference} /> : "—",
                                                },
                                                { label: t("Created At"), value: formatTimestamp(detail.value.attempt.createdAt, locale.value) },
                                                { label: t("Expires At"), value: formatTimestamp(detail.value.attempt.expiresAt, locale.value) },
                                                { label: t("Completed At"), value: formatTimestamp(detail.value.attempt.confirmedAt ?? detail.value.attempt.terminalAt, locale.value) },
                                            ]}
                                        />
                                    </SurfaceCard>

                                    <SurfaceCard title={t("Payment link, application & settlement wallet")}>
                                        <DescriptionList
                                            columns={2}
                                            items={[
                                                {
                                                    label: t("Payment Link"),
                                                    value: detail.value.link ? (
                                                        <PgButton
                                                            size="small"
                                                            variant="text"
                                                            onClick={() => void router.push({ name: "LinkDetail", params: { id: detail.value!.link!.id } })}
                                                        >
                                                            {detail.value.link.title ? `${detail.value.link.title} (${detail.value.link.key})` : detail.value.link.key}
                                                        </PgButton>
                                                    ) : "—",
                                                },
                                                {
                                                    label: t("Application"),
                                                    value: detail.value.application ? (
                                                        <PgButton
                                                            size="small"
                                                            variant="text"
                                                            onClick={() => void router.push({ name: "ApplicationDetail", params: { id: detail.value!.application!.id } })}
                                                        >
                                                            {detail.value.application.name}
                                                        </PgButton>
                                                    ) : "—",
                                                },
                                                {
                                                    label: t("Application status"),
                                                    value: detail.value.application ? <StatusBadge status={detail.value.application.status} /> : "—",
                                                },
                                                {
                                                    label: t("Wallet"),
                                                    value: detail.value.wallet ? (
                                                        <PgButton
                                                            size="small"
                                                            variant="text"
                                                            onClick={() => void router.push({ name: "WalletDetail", params: { id: detail.value!.wallet!.id } })}
                                                        >
                                                            {`${detail.value.wallet.name || detail.value.wallet.id.slice(0, 8)} (${detail.value.wallet.currency})`}
                                                        </PgButton>
                                                    ) : "—",
                                                },
                                                {
                                                    label: t("Settlement wallet status"),
                                                    value: detail.value.wallet ? <StatusBadge status={detail.value.wallet.status} /> : "—",
                                                },
                                            ]}
                                        />
                                    </SurfaceCard>
                                </PgStack>
                            ) : null}

                            {tab.value === "TIMELINE" ? (
                                (detail.value.timeline ?? []).length === 0 ? (
                                    <EmptyState title={t("No timeline events recorded yet")} />
                                ) : (
                                    <DataTable
                                        title={t("Timeline")}
                                        data={detail.value.timeline ?? []}
                                        headers={timelineHeaders.value}
                                        loading={false}
                                        showNumber={true}
                                        xlsx={false}
                                        noElevation={true}
                                    />
                                )
                            ) : null}

                            {tab.value === "ADJUSTMENTS" ? (
                                (detail.value.adjustments ?? []).length === 0 ? (
                                    <EmptyState title={t("No adjustments recorded")} />
                                ) : (
                                    <DataTable
                                        title={t("Adjustments")}
                                        data={detail.value.adjustments ?? []}
                                        headers={adjustmentHeaders.value}
                                        loading={false}
                                        showNumber={true}
                                        xlsx={true}
                                        noElevation={true}
                                    />
                                )
                            ) : null}

                            {tab.value === "DISPUTES" ? (
                                (detail.value.disputes ?? []).length === 0 ? (
                                    <EmptyState title={t("No disputes on this payment")} />
                                ) : (
                                    <DataTable
                                        title={t("Disputes")}
                                        data={detail.value.disputes ?? []}
                                        headers={disputeHeaders.value}
                                        loading={false}
                                        showNumber={true}
                                        xlsx={false}
                                        noElevation={true}
                                    />
                                )
                            ) : null}
                        </PgStack>
                    ) : null}
                </StateView>
            </PgStack>
        </ScreenContainer>
    );
});

export default PaymentDetailPage;
