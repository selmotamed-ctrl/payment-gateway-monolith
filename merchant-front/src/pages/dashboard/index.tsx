import { dc } from "@/utils/dc";
import { computed, ref } from "vue";
import { useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import { useTheme } from "@/utils/vuetify-compat";
import {PgAutocomplete, PgButton, PgStack} from "@pg/ui";

import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {ThemedText} from "@pg/ui";
import {StateView} from "@pg/ui";
import { PgChart as EChart } from "@pg/ui";
import {MetricStrip, type MetricItem} from "@pg/ui";
import {SegmentedTabs} from "@pg/ui";
import {MoneyDisplay} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import {MonoRef} from "@pg/ui";

import { DataTable } from "@/tables/DataTable";
import type { TableHeader } from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { extractApiError, extractApiErrorMessage, isAppScopeRestrictedError } from "@/utils/errors/extractor";
import { formatPlainNumber, toDecimal } from "@/utils/money";

import {SurfaceCard} from "@pg/ui";
type Overview = {
    currency?: string;
    walletBalance?: string;
    volume?: string;
    todayVolume?: string;
    successRate?: string;
    pendingCashouts?: string;
    recentPayments?: {
        id: string;
        reference: string;
        railCode: string;
        amount: string;
        currency: string;
        status: string;
        createdAt: string;
    }[];
    volumeByDay?: { day: string; gross: string; commission: string; net: string }[];
    volumeByRail?: { railCode: string; gross: string; count: number }[];
};

const DashboardPage = dc(() => {
    const { t } = useLocale();
    const router = useRouter();
    const theme = useTheme();
    const chartInk = () => theme.current.value.colors["on-surface-variant"];
    const overview = ref<Overview | null>(null);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const scopedRestricted = ref(false);
    const period = ref("last_30d");
    const selectedCurrency = ref("LYD");
    const currencyOptions = ["LYD", "USD", "EUR"].map((code) => ({ title: code, value: code }));

    const load = async () => {
        loading.value = true;
        error.value = null;
        scopedRestricted.value = false;
        try {
            const response = await api.get(urlsMap.statsOverview, {
                params: { period: period.value, currency: selectedCurrency.value },
            });
            overview.value = (response.data?.data ?? response.data ?? {}) as Overview;
        } catch (e) {
            if (isAppScopeRestrictedError(e) || isAppScopeRestrictedError(extractApiError(e))) {
                overview.value = null;
                scopedRestricted.value = true;
            } else {
                error.value = extractApiErrorMessage(e);
            }
        } finally {
            loading.value = false;
        }
    };

    void load();

    const currency = () => overview.value?.currency ?? "LYD";

    const volumeLabel = computed(() => {
        switch (period.value) {
            case "today":
                return t("Today's Volume");
            case "last_7d":
                return t("7-Day Volume");
            case "last_90d":
                return t("90-Day Volume");
            default:
                return t("Monthly Volume");
        }
    });

    const metricItems = computed<MetricItem[]>(() => [
        {
            key: "balance",
            label: t("Wallet Balance"),
            moneyAmount: overview.value?.walletBalance ?? "0",
            currency: currency(),
        },
        {
            key: "volume",
            label: volumeLabel.value,
            moneyAmount: overview.value?.volume ?? "0",
            currency: currency(),
        },
        {
            key: "success",
            label: t("Success Rate"),
            value: `${overview.value?.successRate ?? "0"}%`,
            badge: Number(overview.value?.successRate ?? 0) >= 90 ? t("Healthy") : t("Watch"),
            badgeTone: Number(overview.value?.successRate ?? 0) >= 90 ? "success" : "warning",
        },
        {
            key: "cashouts",
            label: t("Cash-Outs"),
            value: overview.value?.pendingCashouts ?? "0",
        },
    ]);

    const periodTabs = [
        { value: "today", label: t("Today") },
        { value: "last_7d", label: t("7D") },
        { value: "last_30d", label: t("30D") },
        { value: "last_90d", label: t("90D") },
    ];

    const volumeChart = () => {
        const rows = overview.value?.volumeByDay ?? [];
        return {
            tooltip: { trigger: "axis" },
            legend: { textStyle: { color: chartInk() } },
            grid: { left: "8%", right: "4%", top: "12%", bottom: "12%" },
            xAxis: { type: "category", data: rows.map((row) => row.day), axisLabel: { color: chartInk() } },
            yAxis: { type: "value", axisLabel: { color: chartInk() } },
            series: [
                {
                    name: t("Gross"),
                    type: "bar",
                    data: rows.map((row) => Number(toDecimal(row.gross).toString())),
                    itemStyle: { borderRadius: [4, 4, 0, 0] },
                },
                {
                    name: t("Commission"),
                    type: "bar",
                    data: rows.map((row) => Number(toDecimal(row.commission).toString())),
                },
                {
                    name: t("Net"),
                    type: "line",
                    smooth: true,
                    data: rows.map((row) => Number(toDecimal(row.net).toString())),
                },
            ],
        };
    };

    const railChart = () => {
        const rows = overview.value?.volumeByRail ?? [];
        return {
            tooltip: { trigger: "item" },
            legend: { textStyle: { color: chartInk() } },
            series: [
                {
                    name: t("By Rail"),
                    type: "pie",
                    radius: ["42%", "68%"],
                    data: rows.map((row) => ({
                        name: row.railCode,
                        value: Number(toDecimal(row.gross).toString()),
                    })),
                },
            ],
        };
    };

    const paymentHeaders: TableHeader<any>[] = [
        {
            key: "reference",
            label: "Reference",
            value: (row) => row.reference,
            Value: ({ row }) =>
                row.id ? (
                    <PgButton size="small" variant="text" onClick={() => void router.push({ name: "PaymentDetail", params: { id: row.id } })}>
                        <span class="pg-mono" dir="ltr">
                            {String(row.reference ?? "").length > 18 ? `${String(row.reference).slice(0, 18)}…` : row.reference}
                        </span>
                    </PgButton>
                ) : (
                    <MonoRef value={row.reference} truncate={18} />
                ),
        },
        { key: "railCode", label: "Rail Code", value: (row) => row.railCode },
        { key: "amount", label: "Amount", value: (row) => row.amount, Value: ({ row }) => <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" /> },
        { key: "status", label: "Status", value: (row) => row.status, Value: ({ row }) => <StatusBadge status={row.status} /> },
        { key: "createdAt", label: "Created At", value: (row) => row.createdAt },
        {
            key: "actions",
            label: "Actions Column",
            sortable: false,
            Value: ({ row }) => (
                <PgButton
                    size="small"
                    variant="tonal"
                    disabled={!row.id}
                    onClick={() => row.id && void router.push({ name: "PaymentDetail", params: { id: row.id } })}
                >
                    {t("Open")}
                </PgButton>
            ),
        },
    ];

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("Dashboard")} subtitle={t("Your wallet, payment volume, and settlement posture.")}>
                        <ThemedView style={{ flexDirection: "row", gap: "8px", alignItems: "center", flexWrap: "wrap" }}>
                            <SegmentedTabs
                                modelValue={period.value}
                                tabs={periodTabs}
                                onUpdate:modelValue={(value: string) => {
                                    period.value = value;
                                    void load();
                                }}
                            />
                            <PgAutocomplete
                                modelValue={selectedCurrency.value}
                                onUpdate:modelValue={(value: string) => {
                                    selectedCurrency.value = value;
                                    void load();
                                }}
                                items={currencyOptions}
                                density="compact"
                                variant="outlined"
                                hideDetails
                                style={{ maxWidth: "110px" }}
                            />
                        </ThemedView>
                </PageHeader>

                {scopedRestricted.value ? (
                    <SurfaceCard title={t("Scoped account")}>
                        <ThemedView style={{ display: "flex", flexDirection: "column", gap: "12px" }}>
                            <ThemedText>
                                {t("This merchant user is restricted to specific applications, so the all-applications dashboard overview is not available. Payments, links and Sandbox Studio remain available.")}
                            </ThemedText>
                            <ThemedView style={{ flexDirection: "row", gap: "8px", flexWrap: "wrap" }}>
                                <PgButton variant="outlined" onClick={() => void router.push({ name: "Payments" })}>{t("Open Payments")}</PgButton>
                                <PgButton variant="outlined" onClick={() => void router.push({ name: "SandboxOverview" })}>{t("Open Sandbox Studio")}</PgButton>
                            </ThemedView>
                        </ThemedView>
                    </SurfaceCard>
                ) : error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : (
                    <>
                        <MetricStrip items={metricItems.value} loading={loading.value} />

                        <ThemedView style={{ flexDirection: "row", flexWrap: "wrap", gap: "18px" }}>
                            <SurfaceCard title={volumeLabel.value} style={{ flex: "1 1 440px" }}>
                                <EChart option={volumeChart()} height="300px" empty={!(overview.value?.volumeByDay ?? []).length} emptyText={t("No data for this period")} />
                            </SurfaceCard>
                            <SurfaceCard title={t("By Rail")} style={{ flex: "1 1 340px" }}>
                                <EChart option={railChart()} height="300px" empty={!(overview.value?.volumeByRail ?? []).length} emptyText={t("No data for this period")} />
                            </SurfaceCard>
                        </ThemedView>

                        <DataTable
                            title={t("Recent Payments")}
                            data={overview.value?.recentPayments ?? []}
                            headers={paymentHeaders}
                            loading={loading.value}
                            showNumber={false}
                            xlsx={false}
                            noElevation={true}
                        />

                        <ThemedView style={{ flexDirection: "row", justifyContent: "space-between" }}>
                            <ThemedText style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                                {t("Gross")}: <MoneyDisplay amount={overview.value?.volume ?? "0"} currency={currency()} />
                            </ThemedText>
                            <ThemedText style={{ fontSize: "12px", color: "var(--pg-ink-muted)" }}>
                                {formatPlainNumber(overview.value?.volumeByRail?.length ?? 0)} {t("By Rail")}
                            </ThemedText>
                        </ThemedView>
                    </>
                )}
            </PgStack>
        </ScreenContainer>
    );
});

export default DashboardPage;
