import { dc } from "@/utils/dc";
import { computed, onBeforeUnmount, ref } from "vue";
import { useLocale } from "@/utils/vael-compat";
import { useRouter } from "vue-router";
import {PgAlert, PgButton, PgTextField} from "@pg/ui";
import {PgPage as ScreenContainer} from "@pg/ui";
import {PageHeader} from "@pg/ui";
import {SummaryExportCard} from "@pg/ui";
import type { MetricItem } from "@pg/ui";
import {StateView} from "@pg/ui";
import { SandboxBanner } from "@/features/sandbox/SandboxBanner";
import {ApiTable} from "@pg/ui";
import {TableFilters} from "@pg/ui";
import {buildFilterQuery, type FilterValues, type TableFilter} from "@pg/ui";
import {TableRowActions} from "@pg/ui";
import type { TableHeader } from "@pg/ui";
import {StatusBadge} from "@pg/ui";
import {MoneyDisplay} from "@pg/ui";
import {MonoRef} from "@pg/ui";
import {FormModal} from "@pg/ui";
import {FormField} from "@pg/ui";
import {FormChecklist} from "@pg/ui";
import { areChecklistsVisible } from "@/constants/env";
import {SectionFields} from "@pg/ui";
import { adminSandbox, type AdminSandboxMerchantRow } from "@/api/sandbox";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { auditClientExport } from "@/utils/audit/clientExport";
import { showSnackBar } from "@/utils/snackBar";
import { copyToClipboard } from "@/utils/common";
import { xlsxUIPipeline } from "@/utils/xlsx";

const STATUSES = ["PENDING", "ACTIVE", "SUSPENDED", "REJECTED", "CLOSED"];

const RESET_CHECKS = [
    { key: "MERCHANT_SCOPE_VERIFIED", label: "Sandbox merchant verified" },
    { key: "LIVE_ISOLATION_CONFIRMED", label: "Live data isolation confirmed" },
    { key: "RESET_IMPACT_ACKNOWLEDGED", label: "Sandbox-only destructive impact acknowledged" },
    { key: "AUTHORITY_CONFIRMED", label: "Sandbox admin authority confirmed" },
] as const;

const EXPORT_CHECKS = [
    { key: "SANDBOX_SCOPE_VERIFIED", label: "Sandbox merchant scope verified" },
    { key: "PORTFOLIO_REVIEWED", label: "Portfolio and balances reviewed" },
    { key: "EXPORT_APPROVAL_CONFIRMED", label: "Export approval confirmed" },
] as const;

const SEED_CHECKS = [
    { key: "MERCHANT_SCOPE_VERIFIED", label: "Sandbox merchant scope verified" },
    { key: "DEMO_DATA_UNDERSTOOD", label: "Demo data behavior understood" },
    { key: "NO_LIVE_IMPACT_CONFIRMED", label: "No Live-data impact confirmed" },
] as const;

const AdminSandboxMerchantsPage = dc(() => {
    const { t } = useLocale();
    const router = useRouter();
    const summary = ref<Record<string, unknown> | null>(null);
    const total = ref(0);
    const filters = ref<FilterValues>({});
    const search = ref<string | null>(null);
    const pageSize = ref(20);
    const hook = ref<{ reset: () => void; refreshAsIs: () => void } | null>(null);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const busy = ref<string | null>(null);
    const resetTarget = ref<AdminSandboxMerchantRow | null>(null);
    const resetConfirm = ref("");
    const seedTarget = ref<{ row: AdminSandboxMerchantRow; history: boolean } | null>(null);
    const seedChecklist = ref<Record<string, boolean>>({});
    const exportLoading = ref(false);
    const showChecklists = areChecklistsVisible();
    const seedChecklistComplete = computed(() => !showChecklists || SEED_CHECKS.every((check) => seedChecklist.value[check.key] === true));
    const resetChecklist = ref<Record<string, boolean>>({});
    const resetChecklistComplete = computed(() => !showChecklists || RESET_CHECKS.every((check) => resetChecklist.value[check.key] === true));
    const exportChecklist = ref<Record<string, boolean>>({});
    const exportChecklistComplete = computed(() => !showChecklists || EXPORT_CHECKS.every((check) => exportChecklist.value[check.key] === true));
    let timer: ReturnType<typeof setTimeout> | undefined;

    const filterDefs = computed<TableFilter[]>(() => [
        { key: "merchantId", label: t("Merchant ID"), type: "text", placeholder: t("Full or partial merchant ID") },
        { key: "status", label: t("Status"), type: "data-autocomplete", options: STATUSES.map((value) => ({ title: value, value })), multiple: true },
        { key: "created", label: t("Created"), type: "date", queryFrom: "from", queryTo: "to" },
    ]);

    const loadSummary = async () => {
        loading.value = true;
        error.value = null;
        try {
            const data = await adminSandbox.merchantsSummary();
            summary.value = data.summary;
        } catch (e) {
            error.value = extractApiErrorMessage(e);
        } finally {
            loading.value = false;
        }
    };
    void loadSummary();

    const onFilter = (key: string, value: unknown) => {
        filters.value = { ...filters.value, [key]: value };
        if (timer) clearTimeout(timer);
        timer = setTimeout(() => hook.value?.reset(), 300);
    };
    onBeforeUnmount(() => clearTimeout(timer));
    const clearFilters = () => {
        clearTimeout(timer);
        filters.value = {};
        hook.value?.reset();
    };

    const metrics = computed<MetricItem[]>(() => {
        const data = summary.value ?? {};
        const status = (data.status ?? {}) as Record<string, number>;
        const byCurrency = (data.byCurrency ?? {}) as Record<string, string>;
        return [
            { key: "total", label: t("Sandbox merchants"), value: String(data.total ?? 0) },
            { key: "active", label: t("Active"), value: String(status.ACTIVE ?? 0), badge: t("Active"), badgeTone: "success" },
            { key: "wallets", label: t("Wallets"), value: String(data.wallets ?? 0) },
            { key: "attempts", label: t("Payments"), value: String(data.attempts ?? 0) },
            { key: "cashouts", label: t("Pending cash-outs"), value: String(data.pendingCashouts ?? 0), badge: Number(data.pendingCashouts ?? 0) ? t("Pending") : t("Clear"), badgeTone: Number(data.pendingCashouts ?? 0) ? "warning" : "success" },
            { key: "disputes", label: t("Open disputes"), value: String(data.openDisputes ?? 0), badge: Number(data.openDisputes ?? 0) ? t("Review") : t("Clear"), badgeTone: Number(data.openDisputes ?? 0) ? "danger" : "success" },
            { key: "accounts", label: t("Fake Rails accounts"), value: String(data.fakeAccounts ?? 0) },
            ...Object.entries(byCurrency).map(([currency, amount]) => ({ key: `balance-${currency}`, label: `${t("Available")} · ${currency}`, moneyAmount: amount, currency })),
        ];
    });

    const openSeed = (row: AdminSandboxMerchantRow, history: boolean) => {
        seedTarget.value = { row, history };
        seedChecklist.value = {};
    };

    const seed = async () => {
        const target = seedTarget.value;
        if (!target) return;
        if (!seedChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all seed checklist items before continuing") });
            return;
        }
        const { row, history } = target;
        const checklist = SEED_CHECKS.filter((check) => seedChecklist.value[check.key]).map((check) => check.key);
        busy.value = row.id;
        try {
            if (history) await adminSandbox.seedHistory(row.id, 20, checklist);
            else await adminSandbox.seedMerchant(row.id, checklist);
            seedTarget.value = null;
            showSnackBar({ type: "success", message: history ? t("Sandbox history created") : t("Sandbox demo workspace ready") });
            hook.value?.refreshAsIs();
            await loadSummary();
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            busy.value = null;
        }
    };

    const reset = async () => {
        if (!resetTarget.value || resetConfirm.value !== "RESET") return;
        if (!resetChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all reset checklist items before continuing") });
            return;
        }
        busy.value = resetTarget.value.id;
        try {
            await adminSandbox.resetMerchant(
                resetTarget.value.id,
                RESET_CHECKS.filter((check) => resetChecklist.value[check.key]).map((check) => check.key),
            );
            resetTarget.value = null;
            resetConfirm.value = "";
            showSnackBar({ type: "success", message: t("Merchant sandbox reset") });
            hook.value?.refreshAsIs();
            await loadSummary();
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            busy.value = null;
        }
    };

    const headers: TableHeader<AdminSandboxMerchantRow>[] = [
        { key: "merchant", label: "Merchant", Value: ({ row }) => <div class="d-flex flex-column"><span class="font-weight-medium">{row.tradeName || row.legalName}</span><span class="text-caption text-medium-emphasis">{row.displayName ?? row.legalName}</span><MonoRef value={row.id} /></div> },
        { key: "status", label: "Status", Value: ({ row }) => <StatusBadge status={row.status} /> },
        { key: "wallets", label: "Wallets", value: (row) => String(row.wallets) },
        { key: "applications", label: "Applications", value: (row) => String(row.applications) },
        { key: "payments", label: "Payments", value: (row) => String(row.payments) },
        { key: "cashouts", label: "Cash-outs", value: (row) => String(row.cashouts) },
        { key: "availableBalance", label: "Available", Value: ({ row }) => <MoneyDisplay amount={row.availableBalance} currency="LYD" size="sm" /> },
        { key: "createdAt", label: "Created", value: (row) => row.createdAt },
        { key: "actions", label: "Actions", Value: ({ row }) => (
            <TableRowActions
                primaryAction={{ label: t("Open"), icon: "mdi-open-in-new", onClick: () => void router.push(`/sandbox/merchants/${row.id}`) }}
                items={[
                    { key: "seed", label: t("Seed demo workspace"), icon: "mdi-play", onClick: () => openSeed(row, false) },
                    { key: "history", label: t("Seed 20 payments"), icon: "mdi-history", onClick: () => openSeed(row, true) },
                    { key: "reset", label: t("Reset sandbox"), icon: "mdi-restore", danger: true, onClick: () => { resetTarget.value = row; resetConfirm.value = ""; resetChecklist.value = {}; } },
                    { key: "copy", label: t("Copy merchant ID"), icon: "mdi-content-copy", onClick: () => { copyToClipboard(row.id); showSnackBar({ type: "success", message: t("Copied") }); } },
                    {
                        key: "copy-summary",
                        label: t("Copy summary"),
                        icon: "mdi-content-copy",
                        onClick: () => {
                            copyToClipboard(JSON.stringify({
                                id: row.id,
                                tradeName: row.tradeName,
                                legalName: row.legalName,
                                displayName: row.displayName ?? null,
                                status: row.status,
                                onboardingChannel: row.onboardingChannel,
                                country: row.country,
                                createdAt: row.createdAt,
                                wallets: row.wallets,
                                applications: row.applications,
                                payments: row.payments,
                                cashouts: row.cashouts,
                                availableBalance: row.availableBalance,
                            }, null, 2));
                            void auditClientExport({
                                surface: "SANDBOX_SUMMARY",
                                entityType: "SANDBOX_MERCHANT",
                                entityId: row.id,
                                format: "COPY",
                                recordCount: 1,
                            });
                            showSnackBar({ type: "success", message: t("Sandbox merchant summary copied") });
                        },
                    },
                ]}
            />
        ) },
    ];

    const exportSummary = async () => {
        if (exportLoading.value) return;
        if (!exportChecklistComplete.value) {
            showSnackBar({ type: "warning", message: t("Complete all export checklist items before exporting") });
            return;
        }
        exportLoading.value = true;
        try {
            const escape = (value: unknown) => `"${String(value ?? "").replaceAll('"', '""')}"`;
            await xlsxUIPipeline.downloadXlsxFromCsvLines({ title: `sandbox-merchants-summary-${new Date().toISOString().slice(0, 10)}.xlsx`, lines: ["metric,value", ...metrics.value.map((item) => `${escape(item.label)},${escape(item.value ?? item.moneyAmount ?? "")}`)] });
            showSnackBar({ type: "success", message: t("Summary exported") });
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            exportLoading.value = false;
        }
    };

    return () => (
        <ScreenContainer>
            <PageHeader title={t("Sandbox Merchants")} subtitle={t("Search sandbox merchants by name or by all or part of a merchant ID.")} badge="SANDBOX" badgeTone="warning"><div class="d-flex flex-wrap ga-2"><PgButton variant="tonal" prependIcon="mdi-refresh" onClick={() => { hook.value?.refreshAsIs(); void loadSummary(); }}>{t("Refresh")}</PgButton><PgButton variant="tonal" prependIcon="mdi-download" loading={exportLoading.value} onClick={() => void exportSummary()}>{t("Export summary")}</PgButton></div></PageHeader>
            <SandboxBanner />
            {error.value ? <PgAlert tone="danger" class="mb-4">{error.value}</PgAlert> : null}
            <StateView loading={loading.value && !summary.value} minHeight="180px">
                <div class="d-flex flex-column ga-4">
                    <SummaryExportCard title={t("Sandbox merchant health")} metrics={metrics.value} checks={[...EXPORT_CHECKS]} checklist={exportChecklist.value} onUpdate:checklist={(value: Record<string, boolean>) => (exportChecklist.value = value)} showChecklists={showChecklists} checklistComplete={exportChecklistComplete.value} exportLoading={exportLoading.value} exportDisabled={!exportChecklistComplete.value} exportLabel={t("Export summary")} onExport={() => void exportSummary()} />
                    <ApiTable<AdminSandboxMerchantRow>
                        title={t("Sandbox merchants")}
                        url="/v1/admin/sandbox/merchants"
                        localSearch={false}
                        xlsx={true}
                        noElevation={true}
                        showNumber={true}
                        numberOfItemsPerPage={pageSize.value}
                        setNumberOfItemsPerPage={(value) => (pageSize.value = value)}
                        searchValue={search.value}
                        setSearchValue={(value) => (search.value = value)}
                        headers={headers}
                        apiDataExtractor={(data) => (data as { merchants?: AdminSandboxMerchantRow[] }).merchants ?? []}
                        apiTotalExtractor={(data) => Number((data as { total?: number }).total ?? 0)}
                        onData={(_, nextTotal) => (total.value = nextTotal)}
                        setRefreshHook={(next) => (hook.value = next as typeof hook.value)}
                        onRefresh={(table, refresh) => {
                            void refresh({ queryParams: { page: table.page, pageSize: pageSize.value, ...(search.value?.trim() ? { search: search.value.trim() } : {}), ...buildFilterQuery(filterDefs.value, filters.value), ...(table.sortKey ? { sortKey: table.sortKey, sortDirection: table.sortDirection } : {}) } });
                        }}
                        TopSlot={() => <TableFilters filters={filterDefs.value} values={filters.value} total={total.value} onChange={onFilter} onClear={clearFilters} />}
                    />
                </div>
            </StateView>
            <FormModal
                modelValue={Boolean(seedTarget.value)}
                onUpdate:modelValue={(v: any) => { if (!v) seedTarget.value = null; }}
                title={seedTarget.value?.history ? t("Seed sandbox payment history") : t("Seed sandbox demo workspace")}
                size="sm"
                loading={Boolean(busy.value)}
                submitLabel={seedTarget.value?.history ? t("Seed history") : t("Seed demo")}
                onSubmit={() => void seed()}
            >
                <FormChecklist
                    checks={[...SEED_CHECKS]}
                    modelValue={seedChecklist.value}
                    onUpdate:modelValue={(value: Record<string, boolean>) => (seedChecklist.value = value)}
                    show={showChecklists}
                    title={t("Seed checklist")}
                    complete={seedChecklistComplete.value}
                    incompleteMessage={t("Complete all seed checklist items before continuing")}
                />
            </FormModal>
            <FormModal modelValue={Boolean(resetTarget.value)} onUpdate:modelValue={(v: any) => { if (!v) resetTarget.value = null; }} title={t("Reset merchant sandbox")} size="sm" loading={Boolean(busy.value)} submitLabel={t("Reset sandbox")} onSubmit={() => void reset()}>
                <SectionFields title={t("Confirmation")}>
                    <FormField label={t("Type RESET to confirm")} required><PgTextField modelValue={resetConfirm.value} onUpdate:modelValue={(v: string) => (resetConfirm.value = v)} hideDetails /></FormField>
                    <p class="text-caption text-medium-emphasis">{t("This resets")} {resetTarget.value?.tradeName}. {t("Live data is never touched.")}</p>
                </SectionFields>
                <FormChecklist
                    checks={[...RESET_CHECKS]}
                    modelValue={resetChecklist.value}
                    onUpdate:modelValue={(value: Record<string, boolean>) => (resetChecklist.value = value)}
                    show={showChecklists}
                    title={t("Merchant reset checklist")}
                    complete={resetChecklistComplete.value}
                    incompleteMessage={t("Complete all reset checklist items before continuing")}
                />
            </FormModal>
        </ScreenContainer>
    );
});

export default AdminSandboxMerchantsPage;
