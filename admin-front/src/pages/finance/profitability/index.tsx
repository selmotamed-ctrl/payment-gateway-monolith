import { dc } from "@/utils/dc";
import { computed, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import {PgAlert, PgButton, PgStack} from "@pg/ui";
import { areChecklistsVisible } from "@/constants/env";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {ThemedView} from "@pg/ui";
import {ThemedText} from "@pg/ui";
import {StateView} from "@pg/ui";
import { PgChart as EChart, CHART_TEXT, CHART_GRID, CHART_INDIGO, CHART_EMERALD, CHART_SLATE } from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import { api } from "@/state/api";
import { urlsMap } from "@/constants/urlsMap";
import { xlsxUIPipeline } from "@/utils/xlsx";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { formatMoney, formatPlainNumber, toDecimal } from "@/utils/money";
import { showSnackBar } from "@/utils/snackBar";

import {SurfaceCard} from "@pg/ui";
import {MoneyDisplay} from "@pg/ui";
import {MetricStrip} from "@pg/ui";
import {SegmentedTabs} from "@pg/ui";
import {MonoRef} from "@pg/ui";
import {EmptyState} from "@pg/ui";
import {DescriptionList} from "@pg/ui";
import {FormModal} from "@pg/ui";
import {FormChecklist} from "@pg/ui";
const EXPORT_CHECKS = [
    { key: "PROFITABILITY_SCOPE_VERIFIED", label: "Profitability period and scope verified" },
    { key: "MARGIN_AND_COST_REVIEWED", label: "Margin, gateway cost and chargeback figures reviewed" },
    { key: "EXPORT_APPROVAL_CONFIRMED", label: "Export approval confirmed" },
] as const;

type Profitability = {
    period?: string;
    currency?: string;
    windowDays?: number;
    windowStart?: string;
    windowEnd?: string;
    succeededAttempts?: number;
    grossVolume?: string;
    grossCommissionRevenue?: string;
    netMerchantAmount?: string;
    gatewayCostRealized?: string;
    gatewayCostAccrued?: string;
    gatewayCostPeriod?: string;
    allTimePlatformIncome?: string;
    journalNetRevenue?: string | null;
    earningsMismatch?: boolean;
    auditRunId?: string | null;
    auditCutoffAt?: string | null;
    auditComplete?: boolean;
    auditFresh?: boolean;
    openEarningsFindings?: number;
    netRevenue?: string;
    periodNetRevenue?: string;
    chargebackLosses?: string;
    chargebackLossesPeriod?: string;
    periodNetContribution?: string;
    refundCommissionReversed?: string;
    netContribution?: string;
    commissionReceivable?: string;
    commissionMargin?: string;
    gatewayCostRatio?: string;
    netMargin?: string;
    averageTicket?: string;
    averageCommission?: string;
    byRail?: { railCode: string; volume: string; gross: string; cost: string; net: string }[];
    byGateway?: { gatewayCode: string; volume: string; gross: string; cost: string; net: string }[];
    byDay?: { day: string; volume: string; gross: string; cost: string; net: string }[];
};

const ProfitabilityPage = dc(() => {
    const { t } = useLocale();
    const data = ref<Profitability | null>(null);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const period = ref<string>("last_30d");
    const exportLoading = ref(false);
    const exportOpen = ref(false);
    const showChecklists = areChecklistsVisible();
    const exportChecklist = ref<Record<string, boolean>>({});
    const exportChecklistComplete = computed(() => !showChecklists || EXPORT_CHECKS.every((check) => exportChecklist.value[check.key] === true));

    let requestId = 0;
    const load = async () => {
        const id = ++requestId;
        loading.value = true;
        error.value = null;
        try {
            const response = await api.get(urlsMap.financeProfitability, { params: { period: period.value } });
            if (id !== requestId) return;
            data.value = (response.data?.data ?? response.data ?? {}) as Profitability;
        } catch (e) {
            if (id !== requestId) return;
            error.value = extractApiErrorMessage(e);
        } finally {
            if (id === requestId) loading.value = false;
        }
    };

    void load();

    const copyProfitabilitySummary = async () => {
        const snapshot = data.value;
        if (!snapshot) return;
        const summary = {
            period: period.value,
            currency: snapshot.currency ?? "LYD",
            window: { start: snapshot.windowStart ?? null, end: snapshot.windowEnd ?? null, days: snapshot.windowDays ?? null },
            grossCommissionRevenue: snapshot.grossCommissionRevenue ?? null,
            periodNetRevenue: snapshot.periodNetRevenue ?? null,
            allTimePlatformIncome: snapshot.allTimePlatformIncome ?? null,
            allTimeNetRevenue: snapshot.netRevenue ?? null,
            journalNetRevenue: snapshot.journalNetRevenue ?? null,
            earningsMismatch: snapshot.earningsMismatch ?? null,
            gatewayCostPeriod: snapshot.gatewayCostPeriod ?? null,
            periodNetContribution: snapshot.periodNetContribution ?? null,
            netMargin: snapshot.netMargin ?? null,
            averageCommission: snapshot.averageCommission ?? null,
            byRail: snapshot.byRail ?? [],
            byGateway: snapshot.byGateway ?? [],
            url: window.location.href,
        };
        try {
            await navigator.clipboard.writeText(JSON.stringify(summary, null, 2));
            showSnackBar({ type: "success", message: t("Profitability summary copied") });
        } catch {
            showSnackBar({ type: "error", message: t("Could not copy to the clipboard") });
        }
    };

    const exportSnapshot = async () => {
        if (exportLoading.value) return;
        if (!exportChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all export checklist items before exporting") });
            return;
        }
        exportLoading.value = true;
        try {
            const response = await api.get(urlsMap.financeProfitabilityExport, {
                params: {
                    period: period.value,
                    checklist: EXPORT_CHECKS.filter((check) => exportChecklist.value[check.key]).map((check) => check.key).join(","),
                },
            });
            const snapshot = (response.data?.data ?? response.data ?? {}) as Profitability;
            const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
            const rows: Array<[string, unknown]> = [
                ["period", snapshot.period ?? period.value],
                ["currency", snapshot.currency ?? "LYD"],
                ["window_days", snapshot.windowDays ?? ""],
                ["window_start", snapshot.windowStart ?? ""],
                ["window_end", snapshot.windowEnd ?? ""],
                ["succeeded_attempts", snapshot.succeededAttempts ?? 0],
                ["gross_volume", snapshot.grossVolume ?? "0"],
                ["gross_commission_revenue", snapshot.grossCommissionRevenue ?? "0"],
                ["net_merchant_amount", snapshot.netMerchantAmount ?? "0"],
                ["gateway_cost_period", snapshot.gatewayCostPeriod ?? "0"],
                ["all_time_platform_income", snapshot.allTimePlatformIncome ?? ""],
                ["all_time_net_revenue", snapshot.netRevenue ?? ""],
                ["all_time_net_contribution", snapshot.netContribution ?? ""],
                ["journal_net_revenue", snapshot.journalNetRevenue ?? ""],
                ["earnings_mismatch", snapshot.earningsMismatch ?? ""],
                ["gateway_cost_realized", snapshot.gatewayCostRealized ?? "0"],
                ["gateway_cost_accrued", snapshot.gatewayCostAccrued ?? "0"],
                ["period_net_revenue", snapshot.periodNetRevenue ?? "0"],
                ["chargeback_losses_period", snapshot.chargebackLossesPeriod ?? "0"],
                ["period_net_contribution", snapshot.periodNetContribution ?? "0"],
                ["refund_commission_reversed", snapshot.refundCommissionReversed ?? "0"],
                ["commission_receivable", snapshot.commissionReceivable ?? "0"],
                ["commission_margin_percent", snapshot.commissionMargin ?? "0"],
                ["gateway_cost_ratio_percent", snapshot.gatewayCostRatio ?? "0"],
                ["net_margin_percent", snapshot.netMargin ?? "0"],
                ["average_ticket", snapshot.averageTicket ?? "0"],
                ["average_commission", snapshot.averageCommission ?? "0"],
            ];
            for (const row of snapshot.byRail ?? []) {
                rows.push([`rail.${row.railCode}.volume`, row.volume]);
                rows.push([`rail.${row.railCode}.gross`, row.gross]);
                rows.push([`rail.${row.railCode}.cost`, row.cost]);
                rows.push([`rail.${row.railCode}.net`, row.net]);
            }
            for (const row of snapshot.byGateway ?? []) {
                rows.push([`gateway.${row.gatewayCode}.volume`, row.volume]);
                rows.push([`gateway.${row.gatewayCode}.gross`, row.gross]);
                rows.push([`gateway.${row.gatewayCode}.cost`, row.cost]);
                rows.push([`gateway.${row.gatewayCode}.net`, row.net]);
            }
            for (const row of snapshot.byDay ?? []) {
                rows.push([`day.${row.day}.volume`, row.volume]);
                rows.push([`day.${row.day}.gross`, row.gross]);
                rows.push([`day.${row.day}.cost`, row.cost]);
                rows.push([`day.${row.day}.net`, row.net]);
            }
            const lines = ["metric,value", ...rows.map(([key, value]) => `${escape(key)},${escape(value)}`)];
            await xlsxUIPipeline.downloadXlsxFromCsvLines({
                title: `profitability-${period.value}-${new Date().toISOString().slice(0, 10)}.xlsx`,
                lines,
            });
            exportOpen.value = false;
            exportChecklist.value = {};
            showSnackBar({ type: "success", message: t("Profitability snapshot exported") });
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            exportLoading.value = false;
        }
    };

    const currency = () => data.value?.currency ?? "LYD";

    const railChartOption = () => {
        const rows = data.value?.byRail ?? [];
        return {
            color: [CHART_INDIGO, CHART_SLATE],
            tooltip: { trigger: "axis" },
            legend: { textStyle: { color: CHART_TEXT } },
            grid: { left: "8%", right: "4%", top: "12%", bottom: "12%" },
            xAxis: {
                type: "category",
                data: rows.map((row) => row.railCode),
                axisLabel: { color: CHART_TEXT },
                axisLine: { lineStyle: { color: CHART_GRID } },
            },
            yAxis: {
                type: "value",
                axisLabel: { color: CHART_TEXT },
                splitLine: { lineStyle: { color: CHART_GRID } },
            },
            series: [
                { name: t("Gross"), type: "bar", data: rows.map((row) => toDecimal(row.gross).toNumber()), itemStyle: { color: CHART_INDIGO, borderRadius: [4, 4, 0, 0] } },
                { name: t("Gateway cost"), type: "bar", data: rows.map((row) => toDecimal(row.cost).toNumber()), itemStyle: { color: CHART_SLATE } },
            ],
        };
    };

    const dayChartOption = () => {
        const rows = data.value?.byDay ?? [];
        return {
            color: [CHART_EMERALD, CHART_INDIGO],
            tooltip: { trigger: "axis" },
            legend: { textStyle: { color: CHART_TEXT } },
            grid: { left: "8%", right: "4%", top: "12%", bottom: "12%" },
            xAxis: {
                type: "category",
                data: rows.map((row) => row.day),
                axisLabel: { color: CHART_TEXT },
                axisLine: { lineStyle: { color: CHART_GRID } },
            },
            yAxis: {
                type: "value",
                axisLabel: { color: CHART_TEXT },
                splitLine: { lineStyle: { color: CHART_GRID } },
            },
            series: [
                { name: t("Gross commission"), type: "line", smooth: true, data: rows.map((row) => toDecimal(row.gross).toNumber()), itemStyle: { color: CHART_EMERALD } },
                { name: t("Net"), type: "line", smooth: true, data: rows.map((row) => toDecimal(row.net).toNumber()), itemStyle: { color: CHART_INDIGO } },
            ],
        };
    };

    const breakdownTable = (
        title: string,
        rows: Array<{ key: string; volume: string; gross: string; cost: string; net: string }>,
        monoKey = false,
    ) => (
        <SurfaceCard title={t(title)} noPadding>
            {rows.length === 0 ? (
                <EmptyState title={t("No Data Found")} description={t("No rows match the selected period.")} />
            ) : (
                <div class="pg-unified-table" style={{ overflowX: "auto" }}>
                    <table style={{ width: "100%", borderCollapse: "collapse" }}>
                        <thead>
                            <tr>
                                <th style={{ textAlign: "start" }}>{t("Name")}</th>
                                <th style={{ textAlign: "end" }}>{t("Volume")}</th>
                                <th style={{ textAlign: "end" }}>{t("Gross")}</th>
                                <th style={{ textAlign: "end" }}>{t("Cost")}</th>
                                <th style={{ textAlign: "end" }}>{t("Net")}</th>
                            </tr>
                        </thead>
                        <tbody>
                            {rows.map((row) => (
                                <tr key={row.key}>
                                    <td>{monoKey ? <MonoRef value={row.key} copyable={false} /> : row.key}</td>
                                    <td style={{ textAlign: "end" }}><MoneyDisplay amount={row.volume} currency={currency()} size="sm" showCurrency={false} /></td>
                                    <td style={{ textAlign: "end" }}><MoneyDisplay amount={row.gross} currency={currency()} size="sm" showCurrency={false} /></td>
                                    <td style={{ textAlign: "end" }}><MoneyDisplay amount={row.cost} currency={currency()} size="sm" showCurrency={false} /></td>
                                    <td style={{ textAlign: "end" }}><MoneyDisplay amount={row.net} currency={currency()} size="sm" showCurrency={false} colorSign /></td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}
        </SurfaceCard>
    );

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader title={t("Profitability")} subtitle={t("Review gross commission, gateway cost, and net contribution across rails and gateways.")} badge={t("Margin control")} badgeTone="info">
                        <ThemedView style={{ flexDirection: "row", gap: "8px", alignItems: "center", flexWrap: "wrap" }}>
                            <SegmentedTabs
                                modelValue={period.value}
                                onUpdate:modelValue={(value: string) => {
                                    if (period.value === value) return;
                                    period.value = value;
                                    void load();
                                }}
                                tabs={[
                                    { value: "today", label: t("Today") },
                                    { value: "last_7d", label: t("Last 7 days") },
                                    { value: "last_30d", label: t("Last 30 days") },
                                    { value: "last_90d", label: t("Last 90 days") },
                                ]}
                            />
                            <PgButton variant="tonal" prependIcon="mdi-refresh" loading={loading.value} onClick={() => void load()}>{t("Refresh")}</PgButton>
                            <PgButton variant="tonal" prependIcon="mdi-content-copy" disabled={!data.value || loading.value || !!error.value} onClick={() => void copyProfitabilitySummary()}>{t("Copy summary")}</PgButton>
                            <PgButton variant="tonal" prependIcon="mdi-download" loading={exportLoading.value} onClick={() => { exportChecklist.value = {}; exportOpen.value = true; }}>{t("Export snapshot")}</PgButton>
                        </ThemedView>
                </PageHeader>

                {error.value ? (
                    <StateView error={error.value} onRetry={() => void load()} />
                ) : loading.value ? (
                    <StateView loading={true} />
                ) : (
                    <>
                        <PgAlert tone="info">
                            {t("Period revenue uses successful payments. Contribution also deducts chargebacks and reversed commissions. Ledger balances cover all dates.")}
                        </PgAlert>

                        <MetricStrip items={[
                            { key: "volume", label: t("Gross volume"), moneyAmount: data.value?.grossVolume ?? "0", currency: currency(), subLabel: `${t("Net to merchants")}: ${formatMoney(data.value?.netMerchantAmount, { currency: currency() })}` },
                            { key: "commission", label: t("Gross commission"), moneyAmount: data.value?.grossCommissionRevenue ?? "0", currency: currency() },
                            { key: "gatewayCost", label: t("Gateway cost"), moneyAmount: data.value?.gatewayCostPeriod ?? "0", currency: currency() },
                            { key: "revenue", label: t("Period net revenue"), moneyAmount: data.value?.periodNetRevenue ?? "0", currency: currency(), subLabel: `${formatPlainNumber(data.value?.commissionMargin, 2)}% ${t("Commission margin")}` },
                            { key: "chargeback", label: t("Chargeback losses"), moneyAmount: data.value?.chargebackLossesPeriod ?? "0", currency: currency() },
                            { key: "netContribution", label: t("Net Contribution"), moneyAmount: data.value?.periodNetContribution ?? "0", currency: currency(), subLabel: `${formatPlainNumber(data.value?.netMargin, 2)}% ${t("Net margin")}` },
                        ]} />

                        <ThemedView style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(min(340px, 100%), 1fr))", gap: "18px" }}>
                            <SurfaceCard title={t("Period P&L")}>
                                <ThemedView style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                    <ThemedView style={{ display: "flex", justifyContent: "flex-end" }}>
                                        <StatusBadge status="WINDOW" label={`${data.value?.windowDays ?? 0} ${t("days")}`} toneOverride="neutral" showDot={false} />
                                    </ThemedView>
                                    <DescriptionList
                                        items={[
                                            { label: t("Gross commission"), value: <MoneyDisplay amount={data.value?.grossCommissionRevenue} currency={currency()} decimals={4} /> },
                                            { label: t("Gateway cost (period)"), value: <MoneyDisplay amount={data.value?.gatewayCostPeriod} currency={currency()} decimals={4} /> },
                                            { label: t("Period net revenue"), value: <MoneyDisplay amount={data.value?.periodNetRevenue} currency={currency()} decimals={4} /> },
                                            { label: t("Chargeback losses (period)"), value: <MoneyDisplay amount={data.value?.chargebackLossesPeriod} currency={currency()} decimals={4} /> },
                                            { label: t("Commission reversed (refunds)"), value: <MoneyDisplay amount={data.value?.refundCommissionReversed} currency={currency()} decimals={4} /> },
                                            {
                                                label: t("Period net contribution"),
                                                value: <MoneyDisplay amount={data.value?.periodNetContribution ?? "0"} currency={currency()} decimals={4} size="md" colorSign />,
                                            },
                                        ]}
                                    />
                                    <ThemedText style={{ fontSize: "10px", color: "var(--pg-ink-muted)" }}>
                                        {t("Gateway cost ratio")} {formatPlainNumber(data.value?.gatewayCostRatio, 2)}% · {t("Net margin")} {formatPlainNumber(data.value?.netMargin, 2)}%
                                    </ThemedText>
                                    <ThemedText style={{ fontSize: "10px", color: "var(--pg-ink-muted)" }}>
                                        {data.value?.succeededAttempts ?? 0} {t("succeeded attempts")} · {t("Average commission")} {formatMoney(data.value?.averageCommission, { currency: currency() })} · {t("Average ticket")} {formatMoney(data.value?.averageTicket, { currency: currency() })}
                                    </ThemedText>
                                </ThemedView>
                            </SurfaceCard>

                            <SurfaceCard title={t("Current ledger position")}>
                                <ThemedView style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                    <DescriptionList
                                        items={[
                                            { label: t("All-time platform income"), value: <MoneyDisplay amount={data.value?.allTimePlatformIncome} currency={currency()} decimals={4} /> },
                                            { label: t("Gateway cost realized"), value: <MoneyDisplay amount={data.value?.gatewayCostRealized} currency={currency()} decimals={4} /> },
                                            { label: t("Gateway cost accrued"), value: <MoneyDisplay amount={data.value?.gatewayCostAccrued} currency={currency()} decimals={4} /> },
                                            { label: t("Chargeback reserve"), value: <MoneyDisplay amount={data.value?.chargebackLosses} currency={currency()} decimals={4} /> },
                                            { label: t("All-time net revenue"), value: <MoneyDisplay amount={data.value?.netRevenue} currency={currency()} decimals={4} /> },
                                            {
                                                label: t("All-time net contribution"),
                                                value: <MoneyDisplay amount={data.value?.netContribution ?? "0"} currency={currency()} decimals={4} size="md" colorSign />,
                                            },
                                            { label: t("Commission receivable"), value: <MoneyDisplay amount={data.value?.commissionReceivable} currency={currency()} decimals={4} /> },
                                        ]}
                                    />
                                    {(data.value?.earningsMismatch || data.value?.auditFresh === false || data.value?.auditComplete === false || (data.value?.openEarningsFindings ?? 0) > 0) && (
                                        <PgAlert tone={data.value?.earningsMismatch || (data.value?.openEarningsFindings ?? 0) > 0 ? "warning" : "info"}>
                                            {data.value?.earningsMismatch
                                                ? t("Posted ledger balances differ from audited earnings. Check Financial Integrity before relying on all-time totals.")
                                                : data.value?.auditFresh === false || data.value?.auditComplete === false
                                                    ? t("The latest full integrity audit is missing, incomplete, or stale. Run a fresh audit on Financial Integrity to confirm all-time earnings.")
                                                    : t("Open earnings integrity findings require review before relying on all-time totals.")}
                                            {data.value?.journalNetRevenue != null && (
                                                <>
                                                    {" "}{t("Journal net revenue")}: <MoneyDisplay amount={data.value.journalNetRevenue} currency={currency()} decimals={4} />
                                                </>
                                            )}
                                            {data.value?.auditCutoffAt && (
                                                <>
                                                    {" · "}{t("Audit cutoff")}: <bdi dir="ltr">{data.value.auditCutoffAt}</bdi>
                                                </>
                                            )}
                                            {(data.value?.openEarningsFindings ?? 0) > 0 && (
                                                <>
                                                    {" · "}{t("Open earnings findings")}: {data.value?.openEarningsFindings}
                                                </>
                                            )}
                                        </PgAlert>
                                    )}
                                </ThemedView>
                            </SurfaceCard>
                        </ThemedView>

                        <ThemedView style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(min(340px, 100%), 1fr))", gap: "18px" }}>
                            <SurfaceCard title={t("By rail")}>
                                {(data.value?.byRail ?? []).length === 0 ? (
                                    <EmptyState title={t("No Data Found")} description={t("No rows match the selected period.")} />
                                ) : (
                                    <EChart option={railChartOption()} height="300px" />
                                )}
                            </SurfaceCard>
                            <SurfaceCard title={t("By day")}>
                                {(data.value?.byDay ?? []).length === 0 ? (
                                    <EmptyState title={t("No Data Found")} description={t("No rows match the selected period.")} />
                                ) : (
                                    <EChart option={dayChartOption()} height="300px" />
                                )}
                            </SurfaceCard>
                        </ThemedView>

                        {breakdownTable("By rail", (data.value?.byRail ?? []).map((row) => ({ key: row.railCode, ...row })), true)}
                        {breakdownTable("By gateway", (data.value?.byGateway ?? []).map((row) => ({ key: row.gatewayCode, ...row })), true)}
                    </>
                )}
            </PgStack>
            <FormModal
                modelValue={exportOpen.value}
                onUpdate:modelValue={(value: boolean) => (exportOpen.value = value)}
                title={t("Export profitability snapshot")}
                size="md"
                loading={exportLoading.value}
                submitLabel={t("Export")}
                onSubmit={() => void exportSnapshot()}
            >
                <PgAlert tone="warning">{t("The export contains revenue, gateway cost and margin figures. Handle it as confidential financial evidence.")}</PgAlert>
                <FormChecklist
                    checks={[...EXPORT_CHECKS]}
                    modelValue={exportChecklist.value}
                    onUpdate:modelValue={(value: Record<string, boolean>) => (exportChecklist.value = value)}
                    show={showChecklists}
                    title={t("Profitability export checklist")}
                    complete={exportChecklistComplete.value}
                    incompleteMessage={t("Complete all export checklist items before exporting")}
                />
            </FormModal>

        </ScreenContainer>
    );
});

export default ProfitabilityPage;
