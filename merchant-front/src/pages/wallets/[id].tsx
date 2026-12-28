import { dc } from "@/utils/dc";
import { computed, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useLocale } from "@/utils/vael-compat";
import {
    DescriptionList,
    EmptyState,
    MoneyDisplay,
    MonoRef,
    PageHeader,
    PgAlert,
    PgButton,
    PgMetricStrip,
    PgPage as ScreenContainer,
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
import { hasOneOfAuthorities } from "@/state/user";
import { urlsMap } from "@/constants/urlsMap";
import { copyToClipboard } from "@/utils/common";
import { extractApiErrorMessage } from "@/utils/errors/extractor";
import { showSnackBar } from "@/utils/snackBar";
import { formatTimestamp } from "@/features/links/linkTypes";

type Tab = "OVERVIEW" | "APPLICATIONS" | "LINKS" | "CASHOUTS";

type WalletDetail = {
    id: string;
    name?: string | null;
    currency: string;
    status: string;
    balance?: string | null;
    pendingBalance?: string | null;
    negativeBalance?: string | null;
    negativeBalanceCeiling?: string | null;
    lastTransactionAt?: string | null;
    createdAt?: string | null;
    updatedAt?: string | null;
};

type WalletApplication = {
    id: string;
    name: string;
    status: string;
    expectedMonthlyVolume?: string | null;
    createdAt?: string | null;
};

type WalletLink = {
    id: string;
    key: string;
    title?: string | null;
    amount: string;
    currency: string;
    state: string;
    confirmedCount?: number;
    useCount?: number;
    createdAt?: string | null;
};

type WalletCashout = {
    id: string;
    state: string;
    amount: string;
    currency?: string | null;
    requestedAt?: string | null;
    createdAt?: string | null;
    completedAt?: string | null;
};

const WalletDetailPage = dc(() => {
    const { t, current } = useLocale();
    const route = useRoute();
    const router = useRouter();
    const canReadStatements = computed(() => hasOneOfAuthorities(["statements.read", "statements.export"]));
    const wallet = ref<WalletDetail | null>(null);
    const applications = ref<WalletApplication[]>([]);
    const links = ref<WalletLink[]>([]);
    const cashouts = ref<WalletCashout[]>([]);
    const loading = ref(true);
    const error = ref<string | null>(null);
    const tab = ref<Tab>("OVERVIEW");
    const refreshingBalance = ref(false);

    const locale = computed<"ar" | "en">(() => (current.value === "ar" ? "ar" : "en"));
    const walletId = () => String(route.params.id ?? "");

    const load = async () => {
        const id = walletId();
        if (!id) return;
        loading.value = true;
        error.value = null;
        try {
            const walletRes = await api.get(urlsMap.walletDetail(id));
            const payload = walletRes.data?.data ?? walletRes.data ?? {};
            wallet.value = (payload.wallet ?? payload) as WalletDetail;

            const [appsRes, linksRes, cashoutsRes] = await Promise.allSettled([
                api.get(urlsMap.applicationsList, { params: { assignedWalletId: id, pageSize: 50 } }),
                api.get(urlsMap.linksList, { params: { walletId: id, pageSize: 50 } }),
                api.get(urlsMap.cashoutsList, { params: { walletId: id, pageSize: 50 } }),
            ]);
            if (appsRes.status === "fulfilled") {
                const p = appsRes.value.data?.data ?? appsRes.value.data ?? {};
                applications.value = (p.applications ?? p.rows ?? p.items ?? []) as WalletApplication[];
            } else {
                applications.value = [];
            }
            if (linksRes.status === "fulfilled") {
                const p = linksRes.value.data?.data ?? linksRes.value.data ?? {};
                links.value = (p.links ?? p.rows ?? p.items ?? []) as WalletLink[];
            } else {
                links.value = [];
            }
            if (cashoutsRes.status === "fulfilled") {
                const p = cashoutsRes.value.data?.data ?? cashoutsRes.value.data ?? {};
                cashouts.value = (p.cashouts ?? p.rows ?? p.items ?? []) as WalletCashout[];
            } else {
                cashouts.value = [];
            }
        } catch (e) {
            error.value = extractApiErrorMessage(e);
            wallet.value = null;
        } finally {
            loading.value = false;
        }
    };

    void load();
    watch(() => route.params.id, () => void load());

    const refreshBalance = async () => {
        if (!wallet.value?.id || refreshingBalance.value) return;
        refreshingBalance.value = true;
        try {
            const response = await api.get(urlsMap.walletBalance(wallet.value.id));
            const payload = response.data?.data ?? response.data ?? {};
            if (payload.balance !== undefined && wallet.value) {
                wallet.value = { ...wallet.value, balance: String(payload.balance) };
            }
            showSnackBar({
                type: "primary",
                message: `${payload.balance ?? wallet.value.balance ?? "—"} ${payload.currency ?? wallet.value.currency}`,
            });
        } catch (e) {
            showSnackBar({ type: "error", message: extractApiErrorMessage(e) });
        } finally {
            refreshingBalance.value = false;
        }
    };

    const walletLabel = computed(() => {
        const w = wallet.value;
        if (!w) return walletId();
        return w.name?.trim() || w.id.slice(0, 8);
    });

    const pendingCashoutCount = computed(
        () => cashouts.value.filter((c) => ["PENDING", "PROCESSING"].includes(String(c.state))).length,
    );

    const metrics = computed<MetricItem[]>(() => {
        const w = wallet.value;
        if (!w) return [];
        return [
            { key: "balance", label: t("Wallet Balance"), moneyAmount: w.balance ?? "0.0000", currency: w.currency },
            { key: "pending", label: t("Pending"), moneyAmount: w.pendingBalance ?? "0.0000", currency: w.currency },
            { key: "due", label: t("Amount Due"), moneyAmount: w.negativeBalance ?? "0.0000", currency: w.currency },
            { key: "limit", label: t("Amount Due Limit"), moneyAmount: w.negativeBalanceCeiling ?? "0.0000", currency: w.currency },
            { key: "apps", label: t("Applications"), value: String(applications.value.length) },
            { key: "links", label: t("Payment Links"), value: String(links.value.length) },
            {
                key: "cashouts",
                label: t("Cash-Outs"),
                value: String(pendingCashoutCount.value),
                badge: pendingCashoutCount.value ? t("Pending") : t("Clear"),
                badgeTone: pendingCashoutCount.value ? "warning" : "success",
            },
        ];
    });

    const tabs = computed(() => [
        { value: "OVERVIEW", label: t("Overview") },
        { value: "APPLICATIONS", label: `${t("Applications")} (${applications.value.length})` },
        { value: "LINKS", label: `${t("Payment Links")} (${links.value.length})` },
        { value: "CASHOUTS", label: `${t("Cash-Outs")} (${cashouts.value.length})` },
    ]);

    const applicationHeaders = computed<TableHeader<WalletApplication>[]>(() => [
        {
            key: "name",
            label: "Application Name",
            value: (row) => row.name,
            Value: ({ row }) => (
                <PgButton size="small" variant="text" onClick={() => void router.push({ name: "ApplicationDetail", params: { id: row.id } })}>
                    {row.name}
                </PgButton>
            ),
        },
        {
            key: "expectedMonthlyVolume",
            label: "Expected Monthly Volume",
            Value: ({ row }) => <MoneyDisplay amount={row.expectedMonthlyVolume} currency={wallet.value?.currency ?? "LYD"} size="sm" />,
        },
        { key: "status", label: "Status", Value: ({ row }) => <StatusBadge status={row.status} /> },
        { key: "createdAt", label: "Created At", value: (row) => formatTimestamp(row.createdAt, locale.value) },
        {
            key: "actions",
            label: "Actions Column",
            sortable: false,
            Value: ({ row }) => (
                <PgButton size="small" variant="tonal" onClick={() => void router.push({ name: "ApplicationDetail", params: { id: row.id } })}>
                    {t("Open")}
                </PgButton>
            ),
        },
    ]);

    const linkHeaders = computed<TableHeader<WalletLink>[]>(() => [
        {
            key: "key",
            label: "Link Key",
            Value: ({ row }) => (
                <PgButton size="small" variant="text" onClick={() => void router.push({ name: "LinkDetail", params: { id: row.id } })}>
                    <span class="pg-mono" dir="ltr">{row.key}</span>
                </PgButton>
            ),
        },
        { key: "title", label: "Title", value: (row) => row.title || "—" },
        { key: "amount", label: "Amount", Value: ({ row }) => <MoneyDisplay amount={row.amount} currency={row.currency} size="sm" /> },
        { key: "state", label: "Status", Value: ({ row }) => <StatusBadge status={row.state} /> },
        { key: "uses", label: "Use Count", value: (row) => `${row.confirmedCount ?? 0}/${row.useCount ?? 0}` },
        { key: "createdAt", label: "Created At", value: (row) => formatTimestamp(row.createdAt, locale.value) },
        {
            key: "actions",
            label: "Actions Column",
            sortable: false,
            Value: ({ row }) => (
                <PgButton size="small" variant="tonal" onClick={() => void router.push({ name: "LinkDetail", params: { id: row.id } })}>
                    {t("Open")}
                </PgButton>
            ),
        },
    ]);

    const cashoutHeaders = computed<TableHeader<WalletCashout>[]>(() => [
        { key: "state", label: "Cash-Out State", Value: ({ row }) => <StatusBadge status={row.state} /> },
        {
            key: "amount",
            label: "Amount",
            Value: ({ row }) => <MoneyDisplay amount={row.amount} currency={row.currency || wallet.value?.currency || "LYD"} size="sm" />,
        },
        { key: "requestedAt", label: "Submitted At", value: (row) => formatTimestamp(row.requestedAt ?? row.createdAt, locale.value) },
        { key: "completedAt", label: "Complete", value: (row) => formatTimestamp(row.completedAt, locale.value) },
    ]);

    return () => (
        <ScreenContainer>
            <PgStack gap="lg">
                <PageHeader
                    title={walletLabel.value}
                    subtitle={wallet.value?.id ?? walletId()}
                    badge="LIVE"
                    badgeTone="info"
                    breadcrumbs={[{ label: t("Wallets"), to: "/portal/wallets" }, { label: walletLabel.value }]}
                >
                    <div class="d-flex flex-wrap ga-2">
                        <PgButton variant="tonal" prependIcon="mdi-refresh" onClick={() => void load()}>
                            {t("Refresh")}
                        </PgButton>
                        <PgButton
                            variant="tonal"
                            prependIcon="mdi-scale-balance"
                            loading={refreshingBalance.value}
                            disabled={!wallet.value?.id}
                            onClick={() => void refreshBalance()}
                        >
                            {t("Refresh balance")}
                        </PgButton>
                        {canReadStatements.value && wallet.value?.id ? (
                            <PgButton
                                color="primary"
                                prependIcon="mdi-file-document-outline"
                                onClick={() => void router.push({ name: "Statements", query: { walletId: wallet.value!.id } })}
                            >
                                {t("Statements")}
                            </PgButton>
                        ) : null}
                        {wallet.value?.id ? (
                            <PgButton
                                variant="tonal"
                                prependIcon="mdi-content-copy"
                                onClick={() => {
                                    copyToClipboard(wallet.value!.id);
                                    showSnackBar({ type: "success", message: t("Copied") });
                                }}
                            >
                                {t("Copy wallet ID")}
                            </PgButton>
                        ) : null}
                    </div>
                </PageHeader>

                {error.value ? <PgAlert tone="danger">{error.value}</PgAlert> : null}

                <StateView loading={loading.value} minHeight="220px">
                    {wallet.value ? (
                        <PgStack gap="md">
                            <PgMetricStrip items={metrics.value} />

                            <SegmentedTabs
                                modelValue={tab.value}
                                tabs={tabs.value}
                                onUpdate:modelValue={(value: string) => (tab.value = value as Tab)}
                            />

                            {tab.value === "OVERVIEW" ? (
                                <SurfaceCard title={t("Wallet details")}>
                                    <DescriptionList
                                        columns={2}
                                        items={[
                                            { label: t("Wallet ID"), value: <MonoRef value={wallet.value.id} /> },
                                            { label: t("Wallet Name"), value: walletLabel.value },
                                            { label: t("Status"), value: <StatusBadge status={wallet.value.status} toneOverride={wallet.value.status === "ACTIVE" ? "success" : "warning"} /> },
                                            { label: t("Currency"), value: wallet.value.currency },
                                            { label: t("Wallet Balance"), value: <MoneyDisplay amount={wallet.value.balance} currency={wallet.value.currency} size="sm" /> },
                                            { label: t("Pending"), value: <MoneyDisplay amount={wallet.value.pendingBalance} currency={wallet.value.currency} size="sm" /> },
                                            { label: t("Amount Due"), value: <MoneyDisplay amount={wallet.value.negativeBalance} currency={wallet.value.currency} size="sm" colorSign /> },
                                            { label: t("Amount Due Limit"), value: <MoneyDisplay amount={wallet.value.negativeBalanceCeiling} currency={wallet.value.currency} size="sm" /> },
                                            { label: t("Last Used"), value: formatTimestamp(wallet.value.lastTransactionAt, locale.value) },
                                            { label: t("Created At"), value: formatTimestamp(wallet.value.createdAt, locale.value) },
                                            { label: t("Updated At"), value: formatTimestamp(wallet.value.updatedAt, locale.value) },
                                        ]}
                                    />
                                </SurfaceCard>
                            ) : null}

                            {tab.value === "APPLICATIONS" ? (
                                applications.value.length === 0 ? (
                                    <EmptyState title={t("No applications linked to this wallet")} />
                                ) : (
                                    <DataTable
                                        title={t("Applications")}
                                        data={applications.value}
                                        headers={applicationHeaders.value}
                                        loading={false}
                                        showNumber={true}
                                        xlsx={false}
                                        noElevation={true}
                                    />
                                )
                            ) : null}

                            {tab.value === "LINKS" ? (
                                links.value.length === 0 ? (
                                    <EmptyState title={t("No payment links for this wallet")} />
                                ) : (
                                    <DataTable
                                        title={t("Payment Links")}
                                        data={links.value}
                                        headers={linkHeaders.value}
                                        loading={false}
                                        showNumber={true}
                                        xlsx={false}
                                        noElevation={true}
                                    />
                                )
                            ) : null}

                            {tab.value === "CASHOUTS" ? (
                                cashouts.value.length === 0 ? (
                                    <EmptyState title={t("No cash-outs for this wallet")} />
                                ) : (
                                    <DataTable
                                        title={t("Cash-Outs")}
                                        data={cashouts.value}
                                        headers={cashoutHeaders.value}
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

export default WalletDetailPage;
