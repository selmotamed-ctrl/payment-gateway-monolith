import { dc } from "@/utils/dc";
import { computed, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { useRouter } from "vue-router";
import {PgAlert, PgButton, PgDialog, PgProviderBadge} from "@pg/ui";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {SurfaceCard} from "@pg/ui";
import {SummaryExportCard} from "@pg/ui";
import {MetricStrip, type MetricItem} from "@pg/ui";
import {DescriptionList} from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import {MoneyDisplay} from "@pg/ui";
import {MonoRef} from "@pg/ui";
import {EmptyState} from "@pg/ui";
import { DataTable } from "@/tables/DataTable";
import type { TableHeader } from "@pg/ui";
import {StateView} from "@pg/ui";
import { SandboxBanner } from "@/features/sandbox/SandboxBanner";
import { sandboxGet, sandboxPost, type SandboxStudioOverview } from "@/api/sandbox";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showConfirm } from "@/utils/confirm";
import { showSnackBar } from "@/utils/snackBar";
import { xlsxUIPipeline } from "@/utils/xlsx";

type RecentPayment = SandboxStudioOverview["recentPayments"][number];
type Audit = SandboxStudioOverview["syncAudits"][number];

const SandboxOverviewPage = dc(() => {
    const { t } = useLocale();
    const router = useRouter();
    const overview = ref<SandboxStudioOverview | null>(null);
    const loading = ref(true);
    const busy = ref<string | null>(null);
    const error = ref<string | null>(null);

    const load = async () => {
        loading.value = true;
        error.value = null;
        try {
            overview.value = await sandboxGet<SandboxStudioOverview>("/studio/overview");
        } catch (e) {
            error.value = extractApiErrorMessage(e);
        } finally {
            loading.value = false;
        }
    };
    void load();

    const seedResult = ref<{ testToken: string | null } | null>(null);

    const seed = async () => {
        busy.value = "seed";
        try {
            seedResult.value = await sandboxPost<{ testToken: string | null }>("/seed-demo");
            await load();
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            busy.value = null;
        }
    };

    const seedHistory = async () => {
        busy.value = "history";
        try {
            const result = await sandboxPost<{ created: number }>("/seed-history", { count: 20 });
            showSnackBar({ type: "success", message: `${t("Created")} ${result.created} ${t("sandbox payment history rows")}` });
            await load();
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            busy.value = null;
        }
    };

    const reset = async () => {
        const confirmed = await showConfirm({
            title: t("Reset my sandbox data?"),
            message: t("This deletes your sandbox wallets, applications, links, payments and Fake Rails test accounts. Sandbox journal entries and GL history are retained; Live data is never touched."),
            submitButtonLabel: t("Reset"),
            type: "warning",
        });
        if (!confirmed) return;
        busy.value = "reset";
        try {
            await sandboxPost("/reset", { confirm: "RESET" });
            showSnackBar({ type: "success", message: t("Sandbox data reset") });
            await load();
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            busy.value = null;
        }
    };

    const metricItems = computed<MetricItem[]>(() => {
        const data = overview.value;
        if (!data) return [];
        return [
            { key: "wallets", label: t("Wallets"), value: String(data.counts.wallets) },
            { key: "applications", label: t("Applications"), value: String(data.counts.applications) },
            { key: "links", label: t("Payment links"), value: String(data.counts.links) },
            { key: "payments", label: t("Payments"), value: String(data.counts.payments) },
            { key: "available", label: t("Available balance"), moneyAmount: data.money.available, currency: "LYD" },
            { key: "settled", label: t("Settled"), moneyAmount: data.money.settled, currency: "LYD" },
            { key: "fees", label: t("Gateway fees"), moneyAmount: data.money.fees, currency: "LYD" },
            { key: "net", label: t("Net to merchant"), moneyAmount: data.money.net, currency: "LYD" },
            { key: "cashouts", label: t("Pending cash-outs"), value: String(data.counts.pendingCashouts), badge: data.counts.pendingCashouts ? t("Pending") : t("Clear"), badgeTone: data.counts.pendingCashouts ? "warning" : "success" },
            { key: "disputes", label: t("Open disputes"), value: String(data.counts.disputes), badge: data.counts.disputes ? t("Review") : t("Clear"), badgeTone: data.counts.disputes ? "danger" : "success" },
            { key: "tokens", label: t("Active test tokens"), value: String(data.counts.activeTestTokens) },
            { key: "accounts", label: t("Fake Rails accounts"), value: String(data.counts.fakeCustomerAccounts) },
        ];
    });

    const paymentHeaders: TableHeader<RecentPayment>[] = [
        { key: "reference", label: "Reference", Value: ({ row }) => <MonoRef value={row.reference} truncate={20} /> },
        { key: "status", label: "Status", Value: ({ row }) => <StatusBadge status={row.status} /> },
        { key: "amount", label: "Amount", Value: ({ row }) => <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" /> },
        { key: "net", label: "Net", Value: ({ row }) => <MoneyDisplay amount={row.net} currency={row.currency} size="sm" colorSign /> },
        { key: "railCode", label: "Rail", value: (row) => row.railCode },
        { key: "provider", label: "Provider", Value: ({ row }) => row.providerSource || row.providerEnvironment ? <PgProviderBadge providerSource={row.providerSource ?? undefined} providerEnvironment={row.providerEnvironment ?? undefined} executionPlane="SANDBOX" showEnvironment={true} showPlane={true} size="sm" /> : "—" },
        { key: "createdAt", label: "Created", value: (row) => row.createdAt },
    ];
    const auditHeaders: TableHeader<Audit>[] = [
        { key: "syncType", label: "Event", value: (row) => row.syncType },
        { key: "actorRole", label: "Actor", value: (row) => row.actorRole ?? "SYSTEM" },
        { key: "createdAt", label: "Date", value: (row) => row.createdAt },
    ];

    const exportSummary = async () => {
        const data = overview.value;
        if (!data) return;
        try {
            const rows: Array<[string, unknown]> = [
                ...metricItems.value.map((item) => [item.label, item.value ?? item.moneyAmount ?? ""] as [string, unknown]),
                ...Object.entries(data.statusCounts).map(([status, count]) => [`status.${status}`, count] as [string, unknown]),
            ];
            const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
            await xlsxUIPipeline.downloadXlsxFromCsvLines({
                title: `sandbox-overview-${new Date().toISOString().slice(0, 10)}.xlsx`,
                lines: ["metric,value", ...rows.map(([key, value]) => `${escape(key)},${escape(value)}`)],
            });
            showSnackBar({ type: "success", message: t("Summary exported") });
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        }
    };

    return () => (
        <ScreenContainer>
            <PageHeader title={t("Sandbox Overview")} subtitle={t("A separate database, a separate core node, and zero real money.")} badge="SANDBOX" badgeTone="warning">
                    <div class="d-flex flex-wrap ga-2 align-center">
                        <StatusBadge status="SANDBOX" label={`${overview.value?.counts.payments ?? 0} ${t("payments")}`} toneOverride="info" showDot={false} />
                        <PgButton variant="tonal" prependIcon="mdi-refresh" onClick={() => void load()}>{t("Refresh")}</PgButton>
                    </div>
            </PageHeader>
            <SandboxBanner />
            {error.value ? <PgAlert tone="danger" class="mb-4">{error.value}</PgAlert> : null}
            <StateView loading={loading.value} minHeight="220px">
                <div class="d-flex flex-column ga-4">
                    <SummaryExportCard
                        title={t("Sandbox workspace health")}
                        metrics={metricItems.value}
                        exportLabel={t("Export summary")}
                        onExport={() => void exportSummary()}
                    >
                        <div class="d-flex flex-wrap ga-2">
                            {Object.entries(overview.value?.statusCounts ?? {}).map(([status, count]) => (
                                <StatusBadge key={status} status={status} label={`${status}: ${count}`} toneOverride="info" showDot={false} />
                            ))}
                        </div>
                    </SummaryExportCard>
                    <div class="d-flex flex-wrap ga-4 align-start">
                        <SurfaceCard title={t("Environment")} style={{ flex: "1 1 360px" }}>
                            <DescriptionList
                                columns={2}
                                items={[
                                    { label: t("Plane"), value: <StatusBadge status="SANDBOX" toneOverride="warning" /> },
                                    { label: t("Merchant"), value: overview.value?.merchantName ?? "—" },
                                    { label: t("Fake Rails"), value: overview.value?.fakeRails.ok ? t("Reachable") : t("Unavailable") },
                                    { label: t("Reference catalog"), value: overview.value?.reference.ready ? t("Ready") : t("Incomplete") },
                                    { label: t("Rails"), value: String(overview.value?.reference.rails ?? 0) },
                                    { label: t("Gateways"), value: String(overview.value?.reference.gateways ?? 0) },
                                    { label: t("Routes"), value: String(overview.value?.reference.routes ?? 0) },
                                    { label: t("Commission profiles"), value: String(overview.value?.reference.commissionProfiles ?? 0) },
                                ]}
                            />
                        </SurfaceCard>
                        <SurfaceCard title={t("Provider inventory")} style={{ flex: "1 1 360px" }}>
                            <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
                                <DescriptionList
                                    columns={2}
                                    items={[
                                        { label: t("Fake Rails"), value: overview.value?.fakeRails?.ok ? t("Reachable") : (overview.value?.fakeRails?.message ?? t("Unavailable")) },
                                        { label: t("Fake Rails accounts"), value: String(overview.value?.fakeRails?.accounts ?? overview.value?.counts.fakeCustomerAccounts ?? 0) },
                                        { label: t("Reference catalog"), value: overview.value?.reference?.ready ? t("Ready") : t("Incomplete") },
                                        { label: t("Gateways"), value: String(overview.value?.reference?.gateways ?? 0) },
                                    ]}
                                />
                                <p class="text-caption text-medium-emphasis" style={{ margin: 0 }}>
                                    {t("Values above are reported by the Sandbox core. Fake Rails controls apply only to emulated providers; official sandbox provider tools are not shown here yet.")}
                                </p>
                            </div>
                        </SurfaceCard>
                        <SurfaceCard title={t("Demo workspace")} style={{ flex: "1 1 360px" }}>
                            <div class="d-flex flex-wrap ga-2">
                                <PgButton color="primary" prependIcon="mdi-play" loading={busy.value === "seed"} onClick={() => void seed()}>{t("Seed demo workspace")}</PgButton>
                                <PgButton color="primary" variant="tonal" prependIcon="mdi-history" loading={busy.value === "history"} onClick={() => void seedHistory()}>{t("Seed 20 historical payments")}</PgButton>
                                <PgButton color="error" variant="outlined" prependIcon="mdi-restore" loading={busy.value === "reset"} onClick={() => void reset()}>{t("Reset my sandbox data")}</PgButton>
                                <PgButton variant="tonal" prependIcon="mdi-bank-outline" onClick={() => void router.push("/portal/sandbox/accounts")}>{t("Fake Rails accounts")}</PgButton>
                                <PgButton variant="tonal" prependIcon="mdi-wallet-outline" onClick={() => void router.push("/portal/sandbox/wallets")}>{t("Wallets")}</PgButton>
                            </div>
                            <p class="text-caption text-medium-emphasis mt-3">
                                {t("The seeder creates a funded LYD wallet, an application, a POS terminal, links and a pg_test_ API token. Reset removes only sandbox data.")}
                            </p>
                            <p class="text-caption text-medium-emphasis mt-1">
                                {t("Seeded payment history is synthetic and is not proof of a provider test payment.")}
                            </p>
                        </SurfaceCard>
                    </div>
                    <div class="d-flex flex-column ga-4">
                        <DataTable title={t("Recent sandbox payments")} data={overview.value?.recentPayments ?? []} headers={paymentHeaders} loading={false} showNumber={false} xlsx={false} noElevation={true} numberOfItemsPerPage={8} />
                        <DataTable title={t("Recent sandbox activity")} data={overview.value?.syncAudits ?? []} headers={auditHeaders} loading={false} showNumber={false} xlsx={false} noElevation={true} numberOfItemsPerPage={8} />
                    </div>
                    {(overview.value?.recentPayments ?? []).length === 0 ? <EmptyState title={t("No sandbox payments yet")} description={t("Seed the demo workspace or create a checkout link to start testing.")} /> : null}
                </div>
            </StateView>
            <PgDialog
                modelValue={seedResult.value !== null}
                title={t("Sandbox demo workspace is ready")}
                persistent={!!seedResult.value?.testToken}
                onUpdate:modelValue={(open: boolean) => { if (!open) seedResult.value = null; }}
            >
                {seedResult.value?.testToken ? (
                    <div class="d-flex flex-column ga-3">
                        <strong>{t("Test token (shown once)")}</strong>
                        <MonoRef value={seedResult.value.testToken} />
                        <p>{t("This secret is shown once. Store it securely.")}</p>
                    </div>
                ) : (
                    <div class="d-flex flex-column ga-3">
                        <p>{t("An active sandbox token already exists. Its secret cannot be shown again. Create a new sandbox token if you need one.")}</p>
                        <PgButton onClick={() => {
                            seedResult.value = null;
                            void router.push({ name: "SandboxMirrorTokens" });
                        }}>{t("Manage sandbox tokens")}</PgButton>
                    </div>
                )}
                <PgButton variant="tonal" onClick={() => { seedResult.value = null; }}>{t("Close")}</PgButton>
            </PgDialog>
        </ScreenContainer>
    );
});

export default SandboxOverviewPage;
